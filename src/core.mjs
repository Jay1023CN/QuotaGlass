import {primaryAntigravityWindows} from './antigravity-pool.mjs';
export const HOUR=3600000;
const DAY=24*HOUR;
const clamp=(x,a,b)=>Math.max(a,Math.min(b,x));
const finite=x=>typeof x==='number'&&Number.isFinite(x);
export function epochMs(v){if(typeof v==='number'&&Number.isFinite(v))return v<1e12?v*1000:v;if(typeof v==='string'&&/^\d{4}-\d{2}-\d{2}T/.test(v)){const t=Date.parse(v);return Number.isFinite(t)?t:null}return null;}
export function windowOf({id,label,used,reset,duration,at=Date.now()}){const end=epochMs(reset);if(!finite(used)||used<0||used>100||!end||!finite(at))return null;return{id,label,used,remaining:100-used,resetAt:end,durationMinutes:duration??null,observedAt:at};}
const bin=x=>Math.floor(x.observedAt/(15*60000));
// Forecast uses the last sample per quarter, excluding the current observation.
// Keep its predecessor and both sides of corrections even within one quarter.
export function compactHistory(rows,windows=[]){
 const observed=new Map(windows.map(w=>[w.id,w.observedAt]));
 const groups=new Map();
 for(const row of rows){
  if(!groups.has(row.id))groups.set(row.id,[]);
  groups.get(row.id).push(row);
 }
 const kept=[];
 for(const [id,group] of groups){
  group.sort((a,b)=>a.observedAt-b.observedAt);
  const current=observed.get(id)??group.at(-1).observedAt;
  for(let i=0;i<group.length;i++){
   const {used,resetAt,observedAt}=group[i],prev=group[i-1],next=group[i+1];
   if(next?.observedAt<current&&bin(group[i])===bin(next)&&resetAt===next.resetAt&&used<=next.used&&
      (!prev||prev.resetAt===resetAt&&prev.used<=used))continue;
   kept.push({id,used,resetAt,observedAt});
  }
 }
 return kept.sort((a,b)=>a.observedAt-b.observedAt).slice(-2000);
}
// Treat a partial day as one spending day; do not prorate it to local midnight.
const weeklyDayBudget=(remaining,anchorAt,deadline)=>remaining/Math.max(1,Math.ceil((deadline-anchorAt)/DAY));
const weeklyDayReserve=(remaining,anchorAt,deadline,now)=>deadline-now<=DAY?0:remaining-weeklyDayBudget(remaining,anchorAt,deadline);
export function forecast(window,history,now=Date.now()){
 const r=window.remaining, official=window.resetAt;
 if(official<=now)return {state:'awaiting-reset',remaining:r,deadline:official,eta:null,budgetToday:null};
 // Only the provider-returned reset and current balance may determine the budget.
 const deadline=official, until=(deadline-now)/HOUR;
 if(window.durationMinutes===10080&&window.resetUnknown&&r>0)return {state:'measuring',remaining:r,deadline,conditional:false,eta:null,budgetToday:null};
 const today=new Date(now);today.setHours(24,0,0,0);
 const budgetToday=window.durationMinutes===10080?weeklyDayBudget(r,now,deadline):clamp(r*Math.min(1,(today.getTime()-now)/(deadline-now)),0,r);
 if(r===0)return {state:'empty',remaining:r,deadline,conditional:false,eta:now,budgetToday:0,safeRate:0};
 if(window.durationMinutes===10080){
  // Weekly percentage is the provider's actual cumulative consumption for this
  // cycle, not a short burst or an assumed midnight balance. An elapsed partial
  // quota day is one spending day; project future days as their actual duration.
  const observed=window.observedAt, elapsed=(observed-(official-7*DAY))/DAY;
  const measuring={state:'measuring',remaining:r,deadline,conditional:false,eta:null,budgetToday,safeRate:r/until};
  if(window.resetUnknown||!finite(observed)||observed>now||now-observed>=15*60000||
     !finite(elapsed)||elapsed<0||elapsed>=7||!finite(r)||r<0||r>100||
     !finite(window.used)||window.used<0||window.used>100||Math.abs(window.used+r-100)>1e-6)return measuring;
  const dailyRate=window.used/Math.max(1,Math.ceil(elapsed));
  const projectedRemainingAtReset=r-dailyRate*(official-observed)/DAY;
  const eta=projectedRemainingAtReset<0?observed+r/dailyRate*DAY:null;
  return {...measuring,state:projectedRemainingAtReset<0?'depleting':'lasts-to-reset',
    eta,rate:dailyRate/24,dailyRate,projectedRemainingAtReset,
    confidence:elapsed>=1?'medium':'low'};
 }
 const observed=Math.min(now,window.observedAt);const same=history.filter(x=>x.id===window.id&&Math.abs(x.resetAt-official)<=120000&&x.observedAt<observed&&x.observedAt>=observed-6*HOUR&&finite(x.used)).sort((a,b)=>a.observedAt-b.observedAt);
 // Any decrease in reported usage may mark a reset/correction; do not carry its old burn rate forward.
 let start=0;for(let i=1;i<same.length;i++)if(same[i-1].used>same[i].used)start=i;
 if(same.at(-1)?.used>window.used)start=same.length;
 let samples=1,first=window;
 for(let i=start;i<same.length;i++){
  if(i+1<same.length&&bin(same[i])===bin(same[i+1]))continue;
  if(samples===1)first=same[i];
  samples++;
 }
 const span=(observed-first.observedAt)/HOUR,delta=window.used-first.used;
 const reliable=samples>=3&&span>=.5&&delta>=2;const rough=samples===2&&span>=2&&delta>=3;
 if(!reliable&&!rough)return {state:'measuring',remaining:r,deadline,conditional:false,eta:null,budgetToday,safeRate:r/until,samples};
 const rate=delta/span;const eta=observed+r/rate*HOUR;
 return {state:eta<deadline?'depleting':'lasts-to-reset',remaining:r,deadline,conditional:false,eta,rate,budgetToday,safeRate:r/until,confidence:rough?'low':'medium',samples};
}
// One stable, local-day line. The existing forecast's live budget is never
// mistaken for today's consumption. If no midnight observation exists, plan
// from the first observed baseline, not an invented earlier balance.
export function dailyPace(w, old, history, now, scenario, live) {
 if(w.durationMinutes!==10080 || w.resetUnknown)return null;
 const start=new Date(now);start.setHours(0,0,0,0);
 const end=new Date(now);end.setHours(24,0,0,0);
 const dayStart=start.getTime(),dayEnd=end.getTime();
 const previous=old?.dailyPace;
 const sameDay=previous?.dayStart===dayStart&&previous?.dayEnd===dayEnd;
 const sameCycle=Number.isFinite(previous?.resetAt)&&Math.abs(w.resetAt-previous.resetAt)<=120000;
 if(!live || !finite(w.observedAt) || w.observedAt>now || now-w.observedAt>=15*60000 || w.observedAt<dayStart ||
    !finite(w.remaining)||w.remaining<0||w.remaining>100||!finite(w.resetAt)||w.resetAt<=now)
   return sameDay&&sameCycle?previous:null;
 const early=scenario&&!scenario.superseded&&scenario.at>now&&scenario.validUntil>now&&scenario.at<w.resetAt;
 const horizon=early?scenario.at:w.resetAt;
 const sameHorizon=finite(previous?.horizon)&&previous.early===!!early&&Math.abs(previous.horizon-horizon)<=120000;
 const correction=finite(old?.remaining)&&w.remaining>old.remaining&&w.observedAt>old.observedAt;
 if(sameDay&&sameCycle&&sameHorizon&&!correction&&finite(previous.targetReserve)&&
    previous.targetReserve>=0&&previous.targetReserve<=100&&finite(previous.anchorAt)&&previous.anchorAt>=dayStart&&
    previous.anchorAt<=w.observedAt&&finite(previous.anchorRemaining)&&previous.anchorRemaining>=previous.targetReserve&&
    previous.anchorRemaining<=100){
  // Refresh the stored reserve using its existing real anchor (also migrates older hourly plans).
  return {...previous,targetReserve:weeklyDayReserve(previous.anchorRemaining,previous.anchorAt,previous.horizon,now)};
 }
 // Re-plan from current balance if a previously usable announcement was
 // cancelled/late. Otherwise, prefer the first real observation of this day.
 const samples=correction||previous&&!sameHorizon?[]:history.filter(x=>x.id===w.id&&
   Math.abs(x.resetAt-w.resetAt)<=120000&&finite(x.observedAt)&&x.observedAt>=dayStart&&x.observedAt<w.observedAt&&
   finite(x.used)&&x.used>=0&&x.used<=100).sort((a,b)=>a.observedAt-b.observedAt);
 let begin=0;for(let i=1;i<samples.length;i++)if(samples[i].used<samples[i-1].used)begin=i;
 if(samples.at(-1)?.used>100-w.remaining)begin=samples.length;
 const observed=samples[begin];
 const anchorAt=observed?.observedAt??w.observedAt;
 const anchorRemaining=observed?100-observed.used:w.remaining;
 const targetReserve=weeklyDayReserve(anchorRemaining,anchorAt,horizon,now);
 return {dayStart,dayEnd,resetAt:w.resetAt,horizon,early:!!early,anchorAt,anchorRemaining,targetReserve};
}
export function providerPlan(windows,history,now){return windows.map(w=>({...w,plan:forecast(w,history,now)}));}
// History contains compact real observations (used, not always remaining).
// An explicit conflicting legacy group, a future time or expired reading
// is not a usable ordering watermark.
export function antigravityHistoryShape(x){
 return finite(x?.observedAt)&&x.observedAt>0&&finite(x.resetAt)&&x.resetAt>0&&
  finite(x.used)&&x.used>=0&&x.used<=100&&!x.resetUnknown&&
  (x.remaining==null||finite(x.remaining)&&Math.abs(x.used+x.remaining-100)<=1e-6)&&
  (x.group==null||typeof x.group==='string'&&['','gemini','gemini models'].includes(x.group.trim().replace(/\s+/g,' ').toLowerCase()));
}
export function antigravityOrderingEvidence(x,now){
 return antigravityHistoryShape(x)&&x.observedAt<=now&&now-x.observedAt<15*60000&&x.resetAt>now;
}
const antiIds=['antigravity:Gemini Models:5h','antigravity:Gemini Models:7d'];
const conflicting=(a,b)=>Math.abs(a.used-b.used)>1e-6||a.resetAt!==b.resetAt;
function antigravityOrder(provider,old,history,now){
 const marks={}, rows=[...primaryAntigravityWindows(old?.windows),...history].filter(w=>antiIds.includes(w.id)&&antigravityOrderingEvidence(w,now));
 for(const id of antiIds){
  const earlier=old?.antigravityOrder?.[id];
  const valid=finite(earlier?.observedAt)&&earlier.observedAt>0&&earlier.observedAt<=now&&now-earlier.observedAt<15*60000&&
    finite(earlier.resetAt)&&earlier.resetAt>now&&typeof earlier.conflicted==='boolean';
  const matching=rows.filter(w=>w.id===id);
  const at=matching.reduce((t,w)=>Math.max(t,w.observedAt),valid?earlier.observedAt:0);
  if(!at)continue;
  const same=matching.filter(w=>w.observedAt===at), retained=valid&&earlier.observedAt===at?earlier:null;
  const resetAt=retained?.resetAt??same[0].resetAt;
  marks[id]={observedAt:at,resetAt,conflicted:!!retained?.conflicted||same.some(w=>w.resetAt!==resetAt||conflicting(w,same[0]))};
 }
 // Source files cannot prove account identity. The watermark holds only
 // actual times/conflict status, never a balance. Unknown stays unknown
 // even when bounded forecast history loses the comparison sample.
 let windows=provider.windows;
 if(provider.status==='live')windows=windows.filter(w=>{
  if(!antiIds.includes(w.id)||!antigravityOrderingEvidence(w,now))return true;
  const mark=marks[w.id];
  if(!mark||w.observedAt>mark.observedAt){marks[w.id]={observedAt:w.observedAt,resetAt:w.resetAt,conflicted:false};return true;}
  if(w.observedAt<mark.observedAt||mark.conflicted)return false;
  const same=rows.filter(x=>x.id===w.id&&x.observedAt===w.observedAt);
  if(w.resetAt!==mark.resetAt||same.some(x=>conflicting(w,x))){mark.conflicted=true;return false;}
  return same.length>0; // identical evidence is usable; an unknown equal-time value is not
 });
 return {...provider,windows,status:windows.length?provider.status:'unavailable',antigravityOrder:marks};
}
// The actual refresh entry point uses this pure function. Neither announcements nor
// credit redemption reminders can become an input to a spending forecast.
export function enrichProviders(providers,previous,history,now,orderingHistory=history){return providers.map(p=>{
 const anti=p.id==='antigravity'&&p.status!=='demo';
 if(anti){
  const windows=primaryAntigravityWindows(p.windows);
  p={...p,windows,status:!windows.length?'unavailable':p.status==='stale'?'stale':windows.some(w=>now-w.observedAt>=15*60000)?'stale':p.status};
 }
 let what=p;
 const old=anti&&previous?.updatedAt>now?null:previous?.providers?.find(x=>x.id===p.id);
 if(anti&&old?.primaryObservedAt>(p.primaryObservedAt??0)&&!old.windows?.length){
  p={...p,primaryObservedAt:old.primaryObservedAt,windows:[],status:'unavailable'};
  what=p;
 }
 const newest=rows=>rows.reduce((t,w)=>Math.max(t,w.observedAt),0);
 let kept=old?.windows?.filter(w=>w.resetAt>now&&w.observedAt<=now+60000);
 if(anti)kept=primaryAntigravityWindows(kept);
 if(kept?.length&&newest(kept)>Math.max(newest(p.windows),anti?(p.primaryObservedAt??0):0)){
  what={...p,banked:null,status:'stale',windows:kept.map(({plan,...w})=>w)};
 }
 if(anti)what=antigravityOrder(what,old,orderingHistory,now);
 const bank=p.id==='codex'&&what.status==='live'?bankedPlan(what.windows.find(w=>w.durationMinutes===10080),what.banked,history,now):null;
 return {...what,windows:providerPlan(what.windows,history,now),bankPlan:bank};
});}
export function duration(ms){if(!finite(ms)||ms<0)return '—';const m=Math.max(0,Math.round(ms/60000));if(m<60)return `${m}m`;const h=Math.floor(m/60);return h<24?`${h}h ${m%60}m`:`${Math.floor(h/24)}d ${h%24}h`;}
// Nobody redeems a credit asleep, and little is used overnight: wait for morning, or go the evening before if that is too late.
function wakingTime(t,latest,now){
 const d=new Date(t);if(d.getHours()>=8)return t;
 const morning=new Date(t).setHours(8,0,0,0);if(morning<=latest)return morning;
 return Math.max(now,new Date(t).setHours(-1,0,0,0));
}
// A reset credit is not quota until the user redeems it and the account confirms a new window.
export function bankedPlan(weekly,banked,history,now=Date.now()){
 if(!weekly||!banked||!Number.isInteger(banked.availableCount)||banked.availableCount<=0)return null;
 const expiries=(banked.details??[]).map(x=>x.expiresAt).filter(t=>finite(t)&&t>now).sort((a,b)=>a-b);
 const earliest=expiries[0]??null;const normal=weekly.resetAt;
 if(!earliest)return {count:banked.availableCount,expiresAt:null,advice:'expiry-unknown',plannedAt:null};
 const f=forecast(weekly,history,now),buffer=Math.min(2*HOUR,(earliest-now)/2),lastSafe=earliest-buffer;
 if(normal<=lastSafe&&(!f.eta||f.eta>=normal))return {count:banked.availableCount,expiresAt:earliest,advice:'wait-for-natural-reset',plannedAt:lastSafe};
 const target=f.state==='depleting'&&f.eta?Math.min(lastSafe,Math.max(now,f.eta-0.5*HOUR)):lastSafe;
 return {count:banked.availableCount,expiresAt:earliest,advice:earliest-now<2*HOUR?'review-now':'manual-review-before-expiry',plannedAt:wakingTime(target,lastSafe,now)};
}
