// Quota-only guidance. It never estimates task cost, model equivalence or spending of credits.
const FRESH = 15 * 60_000;
export function freshQuota(w, now) {
 return Number.isFinite(w?.observedAt) && w.observedAt <= now && now-w.observedAt < FRESH &&
   Number.isFinite(w.resetAt) && w.resetAt>now && Number.isFinite(w.remaining) && w.remaining>=0 && w.remaining<=100;
}
export function depleting(w, now, trustedOnly=true) {
 const p=w?.plan;
 return !w?.resetUnknown && p?.state==='depleting' && (!trustedOnly || p.confidence==='medium') &&
   (w.durationMinutes!==10080 || Number.isFinite(p.dailyRate)&&p.dailyRate>=0&&p.dailyRate<=100&&Number.isFinite(p.projectedRemainingAtReset)&&p.projectedRemainingAtReset>=-700&&p.projectedRemainingAtReset<0) &&
   p.conditional!==true && p.deadline===w.resetAt && Number.isFinite(p.eta) && p.eta>w.observedAt && (!trustedOnly || p.eta>now) && p.eta<w.resetAt;
}
// Absolute observations take precedence: forecast, low, then empty; do not infer a refill.
export function quotaRisk(w, now) {
 if(!freshQuota(w,now))return 0;
 return w.remaining===0?3:w.remaining<=15?2:depleting(w,now)?1:0;
}
// A confirmed global scenario may make a later forecast-only risk moot; absolute low/empty never disappear.
export function planningRisk(provider, w, now) {
 const risk=quotaRisk(w,now), s=provider.announcementScenario;
 return risk===1 && provider.id==='codex' && w.durationMinutes===10080 && s?.exact===true&&s.global===true && !s.superseded &&
    s.at>now && s.validUntil>now && w.plan.eta>=s.at ? 0 : risk;
}
export function strategyAdvice(providers, now) {
 const eligible=p=>p?.status==='live' && p.windows.length>0 && (!['antigravity','gemini'].includes(p.id)||[300,10080].every(n=>p.windows.some(w=>w.durationMinutes===n))) && p.windows.every(w=>freshQuota(w,now)&&!w.resetUnknown);
 const options=providers.filter(p=>eligible(p)&&p.windows.every(w=>w.remaining>=40&&!depleting(w,now,false)))
  .sort((a,b)=>Math.min(...b.windows.map(w=>w.remaining))-Math.min(...a.windows.map(w=>w.remaining)) ||
    (a.id<b.id?-1:a.id>b.id?1:0));
 return providers.map(p=>{
  if(p.status!=='live')return {...p,suggestion:null};
  const risk=p.windows.filter(w=>freshQuota(w,now)&&!w.resetUnknown&&planningRisk(p,w,now)>0);
  const alternative=options.find(q=>q.id!==p.id);
  if(!risk.length||!alternative)return {...p,suggestion:null};
  const validUntil=Math.min(...[...risk,...alternative.windows].map(w=>Math.min(w.resetAt,w.observedAt+FRESH,
    depleting(w,now)?w.plan.eta:Infinity)));
  return {...p,suggestion:{provider:alternative.id,validUntil}};
 });
}
