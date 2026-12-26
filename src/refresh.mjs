import path from 'node:path';import {readProviders} from './local.mjs';import {atomicJSON,readJSON,dataDir,recentCodexHistory} from './adapters.mjs';import {compactHistory,enrichProviders,HOUR,windowOf} from './core.mjs';import {readAnnouncements,detectEvents} from './resets.mjs';
const now=Date.now(),dir=dataDir(),demo=process.argv.includes('--demo');
const stateFile=path.join(dir,demo?'demo.json':'state.json'),historyFile=path.join(dir,'history.json');
function sample(){const w=(id,label,used,hours,duration)=>windowOf({id,label,used,reset:now+hours*HOUR,duration,at:now});return [{id:'codex',name:'Codex',status:'demo',windows:[w('codex:10080','7d',62,60,10080)]},{id:'claude',name:'Claude Code',status:'demo',windows:[w('claude:five_hour','5h',22,3.1,300),w('claude:seven_day','7d',51,56,10080)]},{id:'antigravity',name:'Antigravity',status:'demo',windows:[w('anti:5h','5h',18,4.4,300),w('anti:7d','7d',3,164,10080)]}];}
const previous=demo?null:readJSON(stateFile);
const recent=demo?[]:recentCodexHistory(now);
const saved=demo?[]:readJSON(historyFile,[]);
const rows=Array.isArray(saved)?saved:[];
const key=x=>`${x.id}:${x.resetAt}:${x.observedAt}:${x.used}`;
const unique=new Map();
for(const x of rows)if(x?.observedAt>now-12*HOUR)unique.set(key(x),x);
for(const x of recent)unique.set(key(x),x);
const history=[...unique.values()].sort((a,b)=>a.observedAt-b.observedAt).slice(-2000);
const [providers,{announcements,announcedAt}]=demo?[sample(),{announcements:{},announcedAt:0}]:await Promise.all([
 readProviders(now,recent),readAnnouncements(previous?.announcements,previous?.announcedAt,now)]);
const enriched=enrichProviders(providers,previous,history,now).map(p=>({...p,scheduledReset:announcements[p.id]?.scheduled?.at??null}));
if(!demo){
 for(const p of enriched)if(p.status==='live')for(const w of p.windows){
  const last=history.findLast(x=>x.id===w.id);
  if(!last||last.used!==w.used||last.resetAt!==w.resetAt||w.observedAt-last.observedAt>=14*60000)history.push(w);
 }
 const kept=compactHistory(history,enriched.flatMap(p=>p.windows));
 if(rows.length!==kept.length||kept.some((x,i)=>{
  const old=rows[i];
  return old?.id!==x.id||old.used!==x.used||old.resetAt!==x.resetAt||old.observedAt!==x.observedAt||old.label!==undefined;
 }))atomicJSON(historyFile,kept);
}
const {baseline,events}=demo?{events:[{id:`demo:${now}`,provider:'antigravity',kind:'announced',at:now,durationMinutes:10080,from:22,to:97,budgetFrom:4,budgetTo:enriched[2].windows[1].plan.budgetToday}]}:detectEvents({providers:enriched,announcements,baseline:previous?.baseline,events:previous?.events,now});
for(const p of enriched)p.publicCard=announcements[p.id]?.card&&baseline[p.id]?.usedCard!==announcements[p.id].card.id?{expiresAt:announcements[p.id].card.expiresAt}:null;
const state={version:1,updatedAt:now,mode:demo?'demo':'live',providers:enriched,resetSignal:announcements.codex??null,announcements,announcedAt,baseline,events};console.log(atomicJSON(stateFile,state));
