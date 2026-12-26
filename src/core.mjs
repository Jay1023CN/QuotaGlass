export const HOUR=3600000;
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
export function forecast(window,history,now=Date.now()){
 const r=window.remaining, official=window.resetAt;
 if(official<=now)return {state:'awaiting-reset',remaining:r,deadline:official,eta:null,budgetToday:null};
 // Only the provider-returned reset and current balance may determine the budget.
 const deadline=official, until=(deadline-now)/HOUR;
 const today=new Date(now);today.setHours(24,0,0,0);
 const budgetToday=clamp(r*Math.min(1,(today.getTime()-now)/(deadline-now)),0,r);
 if(r===0)return {state:'empty',remaining:r,deadline,conditional:false,eta:now,budgetToday:0,safeRate:0};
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
export function providerPlan(windows,history,now){return windows.map(w=>({...w,plan:forecast(w,history,now)}));}
// The actual refresh entry point uses this pure function. Neither announcements nor
// credit redemption reminders can become an input to a spending forecast.
export function enrichProviders(providers,previous,history,now){return providers.map(p=>{
 let what=p;
 const old=previous?.providers?.find(x=>x.id===p.id);
 const newest=rows=>rows.reduce((t,w)=>Math.max(t,w.observedAt),0);
 const kept=old?.windows?.filter(w=>w.resetAt>now&&w.observedAt<=now+60000);
 if(kept?.length&&newest(kept)>newest(p.windows)){
  what={...p,banked:null,status:'stale',windows:kept.map(({plan,...w})=>w)};
 }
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
