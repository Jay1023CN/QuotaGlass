import {primaryAntigravityWindows} from './antigravity-pool.mjs';
export const HOUR=3600000;
const DAY=24*HOUR;
const clamp=(x,a,b)=>Math.max(a,Math.min(b,x));
const finite=x=>typeof x==='number'&&Number.isFinite(x);
// Cached readings bypass windowOf. Check them before comparing source timestamps.
export function validCachedReading(w,now,clockSkew=0){
 return typeof w?.id==='string'&&w.id.length>0&&typeof w.label==='string'&&w.label.length>0&&
  finite(w.used)&&w.used>=0&&w.used<=100&&finite(w.remaining)&&w.remaining>=0&&w.remaining<=100&&
  Math.abs(w.remaining-(100-w.used))<1e-9&&
  finite(w.resetAt)&&w.resetAt>now&&!w.resetUnknown&&
  finite(w.observedAt)&&w.observedAt>0&&w.observedAt<=now+clockSkew;
}
export function budgetPercent(value) {
 if(!finite(value))return "—";
 const tenths=Math.round(Math.max(0,value)*10);
 return tenths%10===0?Math.floor(tenths/10)+'%':Math.floor(tenths/10)+'.'+(tenths%10)+'%';
}

export function epochMs(v){if(typeof v==='number'&&Number.isFinite(v))return v<1e12?v*1000:v;if(typeof v==='string'&&/^\d{4}-\d{2}-\d{2}T/.test(v)){const t=Date.parse(v);return Number.isFinite(t)?t:null}return null;}
export function windowOf({id,label,used,reset,duration,at=Date.now()}){const end=epochMs(reset);if(!finite(used)||used<0||used>100||!(end>0)||!finite(at))return null;return{id,label,used,remaining:100-used,resetAt:end,durationMinutes:duration??null,observedAt:at};}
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
// Count actual local calendar spending dates, not rolling 24h chunks. The
// reset date is a spending date unless the reset is exactly at its midnight.
// Use a UTC ordinal of the *local* date to avoid DST-length days skewing it.
const localDayOrdinal=t=>{const d=new Date(t);return Date.UTC(d.getFullYear(),d.getMonth(),d.getDate())/DAY};
export const weeklyDaySlots=(anchorAt,deadline)=>Math.max(1,localDayOrdinal(deadline-1)-localDayOrdinal(anchorAt)+1);
const weeklyDayBudget=(remaining,anchorAt,deadline)=>deadline-anchorAt<=DAY?remaining:remaining/weeklyDaySlots(anchorAt,deadline);
const weeklyDayReserve=(remaining,anchorAt,deadline,now)=>deadline-now<=DAY?0:remaining-weeklyDayBudget(remaining,anchorAt,deadline);
export function forecast(window,history,now=Date.now()){
 const r=window.remaining, official=window.resetAt;
 if(official<=now)return {state:'awaiting-reset',remaining:r,deadline:official,eta:null,budgetToday:null};
 // Only the provider-returned reset and current balance may determine the budget.
 const deadline=official, until=(deadline-now)/HOUR;
 const validWeeklyBudget=!window.resetUnknown&&finite(official)&&finite(r)&&r>=0&&r<=100&&
   finite(window.observedAt)&&window.observedAt>0&&window.observedAt<=now&&now-window.observedAt<15*60000&&
   localDayOrdinal(window.observedAt)===localDayOrdinal(now);
 if(window.durationMinutes===10080&&!validWeeklyBudget&&r!==0&&window.resetUnknown)
   return {state:'measuring',remaining:r,deadline,conditional:false,eta:null,budgetToday:null};
 const today=new Date(now);today.setHours(24,0,0,0);
 const budgetToday=window.durationMinutes===10080?(validWeeklyBudget?weeklyDayBudget(r,now,deadline):null):clamp(r*Math.min(1,(today.getTime()-now)/(deadline-now)),0,r);
 if(r===0)return {state:'empty',remaining:r,deadline,conditional:false,eta:now,budgetToday:window.durationMinutes===10080?budgetToday:0,safeRate:0};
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
 const early=(scenario?.exact===true||scenario?.estimated===true)&&!scenario.superseded&&scenario.at>now&&scenario.validUntil>now&&scenario.at<w.resetAt;
 const horizon=early?scenario.at:w.resetAt;
 // Gemini timestamps have minute precision. A changed balance can share a
 // timestamp with its predecessor without making the reading any fresher.
 const sameMinute=w.id==='gemini:7d'&&w.observedAt===old?.observedAt;
 const correction=finite(old?.remaining)&&w.remaining>old.remaining&&(w.observedAt>old.observedAt||sameMinute);
 if(sameDay&&sameCycle&&!correction&&finite(previous.targetReserve)&&
    previous.targetReserve>=0&&previous.targetReserve<=100&&finite(previous.anchorAt)&&previous.anchorAt>=dayStart&&
    previous.anchorAt<=w.observedAt&&finite(previous.anchorRemaining)&&previous.anchorRemaining>=previous.targetReserve&&
    previous.anchorRemaining<=100){
  // Refresh the stored reserve using its existing real anchor (also migrates older hourly plans).
  return {...previous,horizon,early:!!early,targetReserve:weeklyDayReserve(previous.anchorRemaining,previous.anchorAt,horizon,now)};
 }
 // Horizon changes preserve the actual day anchor; a real balance correction
 // or new account cycle alone starts a fresh baseline.
 const samples=correction?[]:history.filter(x=>x.id===w.id&&(x.durationMinutes==null||x.durationMinutes===10080)&&
   Math.abs(x.resetAt-w.resetAt)<=120000&&finite(x.observedAt)&&x.observedAt>=dayStart&&x.observedAt<w.observedAt&&
   finite(x.used)&&x.used>=0&&x.used<=100).sort((a,b)=>a.observedAt-b.observedAt);
 let begin=0;for(let i=1;i<samples.length;i++)if(samples[i].used<samples[i-1].used)begin=i;
 if(samples.at(-1)?.used>w.used)begin=samples.length;
 const observed=samples[begin];
 const anchorAt=observed?.observedAt??w.observedAt;
 const anchorRemaining=observed?100-observed.used:w.remaining;
 const targetReserve=weeklyDayReserve(anchorRemaining,anchorAt,horizon,now);
 return {dayStart,dayEnd,resetAt:w.resetAt,horizon,early:!!early,anchorAt,anchorRemaining,targetReserve};
}
export function providerPlan(windows,history,now){return windows.map(w=>({...w,plan:forecast(w,history,now)}));}
// The actual refresh entry point uses this pure function. Neither announcements nor
// credit redemption reminders can become an input to a spending forecast.
export function enrichProviders(providers,previous,history,now){return providers.map(p=>{
 const anti=p.id==='antigravity'&&p.status!=='demo';
 if(anti){
  const windows=primaryAntigravityWindows(p.windows);
  p={...p,windows,status:!windows.length?'unavailable':p.status==='stale'?'stale':windows.some(w=>now-w.observedAt>=15*60000)?'stale':p.status};
 }
 let what=p;
 const old=previous?.providers?.find(x=>x.id===p.id);
 const newest=rows=>rows.reduce((t,w)=>Math.max(t,w.observedAt),0);
 if(anti&&old?.primaryObservedAt<=now+60000&&old.primaryObservedAt>Math.max(newest(p.windows),p.primaryObservedAt??0)&&!old.windows?.length){
  p={...p,primaryObservedAt:old.primaryObservedAt,windows:[],status:'unavailable'};
  what=p;
 }
 let kept=Array.isArray(old?.windows)?old.windows.filter(w=>p.id==='claude'?
  validCachedReading(w,now,60000):w.resetAt>now&&w.observedAt<=now+60000):[];
 if(anti)kept=primaryAntigravityWindows(kept);
 // Gemini's reader owns its permission, observation, and cache lifecycle.
 if(p.id!=='gemini'&&kept?.length&&newest(kept)>Math.max(newest(p.windows),anti?(p.primaryObservedAt??0):0)){
  what={...p,banked:null,status:'stale',windows:kept.map(({plan,...w})=>w)};
 }
 const bank=p.id==='codex'&&what.status==='live'?bankedPlan(what.windows.find(w=>w.durationMinutes===10080),what.banked,history,now):null;
 return {...what,windows:providerPlan(what.windows,history,now),bankPlan:bank};
});}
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
