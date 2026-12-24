export const HOUR=3600000;
const clamp=(x,a,b)=>Math.max(a,Math.min(b,x));
const finite=x=>typeof x==='number'&&Number.isFinite(x);
export function epochMs(v){if(typeof v==='number'&&Number.isFinite(v))return v<1e12?v*1000:v;if(typeof v==='string'&&/^\d{4}-\d{2}-\d{2}T/.test(v)){const t=Date.parse(v);return Number.isFinite(t)?t:null}return null;}
export function windowOf({id,label,used,reset,duration,at=Date.now()}){const end=epochMs(reset);if(!finite(used)||used<0||used>100||!end||!finite(at))return null;return{id,label,used,remaining:100-used,resetAt:end,durationMinutes:duration??null,observedAt:at};}
export function forecast(window,history,now=Date.now(),scheduled=null){
 const r=window.remaining, official=window.resetAt;
 if(official<=now)return {state:'awaiting-reset',remaining:r,deadline:official,eta:null,budgetToday:null};
 // External announcements are conditional and never overwrite account data.
 const announced=scheduled&&scheduled>now&&scheduled<official?scheduled:null;
 const deadline=announced??official, until=(deadline-now)/HOUR;
 const today=new Date(now);today.setHours(24,0,0,0);
 const budgetToday=clamp(r*Math.min(1,(today.getTime()-now)/(deadline-now)),0,r);
 if(r===0)return {state:'empty',remaining:r,deadline,conditional:!!announced,eta:now,budgetToday:0,safeRate:0};
 const observed=Math.min(now,window.observedAt);const same=history.filter(x=>x.id===window.id&&Math.abs(x.resetAt-official)<=120000&&x.observedAt<observed&&x.observedAt>=observed-6*HOUR&&finite(x.used)).sort((a,b)=>a.observedAt-b.observedAt);
 // Ignore older points across correction/reset boundaries even when a reset time did not change.
 let start=0;for(let i=1;i<same.length;i++)if(same[i-1].used-same[i].used>5)start=i;
 const trimmed=same.slice(start);if(trimmed.length&&trimmed.at(-1).used-window.used>5)trimmed.length=0;
 const byBin=new Map(trimmed.map(v=>[Math.floor(v.observedAt/(15*60000)),v]));const points=[...byBin.values(),{...window,observedAt:observed}];
 const first=points[0],span=(observed-first.observedAt)/HOUR,delta=window.used-first.used;
 const reliable=points.length>=3&&span>=.5&&delta>=2;const rough=points.length===2&&span>=2&&delta>=3;
 if(!reliable&&!rough)return {state:'measuring',remaining:r,deadline,conditional:!!announced,eta:null,budgetToday,safeRate:r/until,samples:points.length};
 const rate=delta/span;const eta=observed+r/rate*HOUR;
 return {state:eta<deadline?'depleting':'lasts-to-reset',remaining:r,deadline,conditional:!!announced,eta,rate,budgetToday,safeRate:r/until,confidence:rough?'low':'medium',samples:points.length};
}
export function providerPlan(windows,history,now,scheduled=null){const enriched=windows.map(w=>({...w,plan:forecast(w,history,now,scheduled)}));return enriched;}
export function normalizedResetSignal(body,now=Date.now()){
 const d=body?.data??{};const valid=s=>s?.source?.author?.toLowerCase()==='thsottiaux'&&/^https:\/\/x\.com\/thsottiaux\/status\/\d+$/.test(s?.source?.url??'');
 const s=d.scheduled_reset;const when=epochMs(s?.scheduled_at??s?.expected_at??s?.reset_at);const age=epochMs(s?.announced_at??body?.meta?.generated_at);
 // Only a structured future schedule from a canonical source is actionable, and always conditional.
 const scheduled=valid(s)&&when&&when>now&&when<now+7*24*HOUR&&age&&age<=now&&age>now-7*24*HOUR?{at:when,url:s.source.url}:null;
 const latest=valid(d.latest_reset)?{type:d.latest_reset.reset_type==='banked'?'banked':'regular',at:epochMs(d.latest_reset.announced_at),url:d.latest_reset.source.url}:null;
 return {scheduled,latest,watch:!!d.active_watch,checkedAt:now};
}
export function duration(ms){if(!finite(ms)||ms<0)return '—';const m=Math.max(0,Math.round(ms/60000));if(m<60)return `${m}m`;const h=Math.floor(m/60);return h<24?`${h}h ${m%60}m`:`${Math.floor(h/24)}d ${h%24}h`;}
// Nobody redeems a credit asleep, and little is used overnight: wait for morning, or go the evening before if that is too late.
function wakingTime(t,latest,now){
 const d=new Date(t);if(d.getHours()>=8)return t;
 const morning=new Date(t).setHours(8,0,0,0);if(morning<=latest)return morning;
 return Math.max(now,new Date(t).setHours(-1,0,0,0));
}
// A reset credit is not quota until the user redeems it and the account confirms a new window.
export function bankedPlan(weekly,banked,history,now=Date.now(),publicDeadline=null){
 if(!weekly||!banked||!Number.isInteger(banked.availableCount)||banked.availableCount<=0)return null;
 const expiries=(banked.details??[]).map(x=>x.expiresAt).filter(t=>finite(t)&&t>now).sort((a,b)=>a-b);
 const earliest=expiries[0]??null;const normal=weekly.resetAt;
 if(!earliest)return {count:banked.availableCount,expiresAt:null,advice:'expiry-unknown',plannedAt:null};
 if(publicDeadline&&publicDeadline>now&&publicDeadline<earliest)return {count:banked.availableCount,expiresAt:earliest,advice:'wait-for-public-reset',plannedAt:null};
 const f=forecast(weekly,history,now),buffer=Math.min(2*HOUR,(earliest-now)/2),lastSafe=earliest-buffer;
 if(normal<=lastSafe&&(!f.eta||f.eta>=normal))return {count:banked.availableCount,expiresAt:earliest,advice:'wait-for-natural-reset',plannedAt:null};
 const target=f.state==='depleting'&&f.eta?Math.min(lastSafe,Math.max(now,f.eta-0.5*HOUR)):lastSafe;
 return {count:banked.availableCount,expiresAt:earliest,advice:earliest-now<2*HOUR?'review-now':'manual-review-before-expiry',plannedAt:wakingTime(target,lastSafe,now)};
}
