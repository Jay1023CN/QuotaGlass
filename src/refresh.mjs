import {geminiWindowId,antigravityEventAllowed} from './antigravity-pool.mjs';
import path from 'node:path';import {readProviders} from './local.mjs';import {atomicJSON,readJSON,dataDir,recentCodexHistory} from './adapters.mjs';import {compactHistory,enrichProviders,HOUR,windowOf,dailyPace,antigravityOrderingEvidence,antigravityHistoryShape} from './core.mjs';import {readAnnouncements,detectEvents,announcementScenario} from './resets.mjs';import {strategyAdvice} from './advice.mjs';
const now=Date.now(),dir=dataDir(),demo=process.argv.includes('--demo');
const stateFile=path.join(dir,demo?'demo.json':'state.json'),historyFile=path.join(dir,'history.json');
function sample(){const w=(id,label,used,hours,duration)=>windowOf({id,label,used,reset:now+hours*HOUR,duration,at:now});return [{id:'codex',name:'Codex',status:'demo',windows:[w('codex:10080','7d',62,60,10080)]},{id:'claude',name:'Claude Code',status:'demo',windows:[w('claude:five_hour','5h',22,3.1,300),w('claude:seven_day','7d',51,56,10080)]},{id:'antigravity',name:'Antigravity',status:'demo',windows:[{...w('antigravity:Gemini Models:5h','5h',18,4.4,300),group:'Gemini Models'},{...w('antigravity:Gemini Models:7d','7d',3,164,10080),group:'Gemini Models'}]}];}
const previous=demo?null:readJSON(stateFile);
// A backwards wall clock cannot establish account chronology. Re-seed only
// the Antigravity window baseline; do not compare against a future state.
if(previous?.updatedAt>now&&previous?.baseline?.antigravity)previous.baseline.antigravity.windows={};
const recent=demo?[]:recentCodexHistory(now);
const saved=demo?[]:readJSON(historyFile,[]);
const rows=Array.isArray(saved)?saved:[];
const key=x=>`${x.id}:${x.resetAt}:${x.observedAt}:${x.used}`;
const unique=new Map();
for(const x of rows)if(x?.observedAt>now-12*HOUR&&(!String(x.id).startsWith('antigravity:')||geminiWindowId(x.id)&&antigravityHistoryShape(x)&&x.observedAt<=now))unique.set(key(x),x);
for(const x of recent)unique.set(key(x),x);
// Migration considers legitimate Anti evidence before the global forecast cap.
// The tiny per-window ordering state then survives any later history trim.
const orderingHistory=[...unique.values()].filter(x=>geminiWindowId(x.id)&&antigravityOrderingEvidence(x,now));
const history=[...unique.values()].sort((a,b)=>a.observedAt-b.observedAt).slice(-2000);
const [providers,{announcements,announcedAt}]=demo?[sample(),{announcements:{},announcedAt:0}]:await Promise.all([
 readProviders(now,recent),readAnnouncements(previous?.announcements,previous?.announcedAt,now)]);
const enriched=enrichProviders(providers,previous,history,now,orderingHistory).map(p=>{
 const schedule=announcements[p.id]?.scheduled;
 const old=previous?.providers?.find(x=>x.id===p.id);
 const scenario=announcementScenario(p,schedule,old,now);
 return {...p,scheduledReset:schedule?.at??null,announcementScenario:scenario,
   windows:p.windows.map(w=>({...w,dailyPace:dailyPace(w,old?.windows?.find(x=>x.id===w.id),history,now,scenario,p.status==='live')}))};
});
if(!demo){
 for(const p of enriched)if(p.status==='live')for(const w of p.windows){
  if(p.id==='antigravity'&&(!antigravityHistoryShape(w)||w.observedAt>now))continue;
  const last=history.findLast(x=>x.id===w.id);
  if(!last||last.used!==w.used||last.resetAt!==w.resetAt||w.observedAt-last.observedAt>=14*60000)history.push(w);
 }
 const kept=compactHistory(history,enriched.flatMap(p=>p.windows));
 if(rows.length!==kept.length||kept.some((x,i)=>{
  const old=rows[i];
  return old?.id!==x.id||old.used!==x.used||old.resetAt!==x.resetAt||old.observedAt!==x.observedAt||old.label!==undefined;
 }))atomicJSON(historyFile,kept);
}
const {baseline,events}=demo?{events:[{id:`demo:${now}`,provider:'antigravity',kind:'announced',at:now,durationMinutes:10080,windowId:'antigravity:Gemini Models:7d',windowResetAt:enriched[2].windows[1].resetAt,from:22,to:97,budgetFrom:4,budgetTo:enriched[2].windows[1].plan.budgetToday}]}:detectEvents({providers:enriched,announcements,baseline:previous?.baseline,events:previous?.events?.filter(antigravityEventAllowed),now});
for(const p of enriched)p.publicCard=announcements[p.id]?.card&&baseline[p.id]?.usedCard!==announcements[p.id].card.id?{expiresAt:announcements[p.id].card.expiresAt}:null;
const state={version:1,updatedAt:now,mode:demo?'demo':'live',providers:strategyAdvice(enriched,now),resetSignal:announcements.codex??null,announcements,announcedAt,baseline,events};console.log(atomicJSON(stateFile,state));
