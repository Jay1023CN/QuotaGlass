import fs from 'node:fs';import path from 'node:path';import {atomicJSON,readJSON,dataDir,readProviders,recentCodexHistory} from './adapters.mjs';import {enrichProviders,HOUR,windowOf} from './core.mjs';import {readAnnouncements,detectEvents} from './resets.mjs';
const now=Date.now(),dir=dataDir(),demo=process.argv.includes('--demo');
const stateFile=path.join(dir,demo?'demo.json':'state.json'),historyFile=path.join(dir,'history.json');
function sample(){const w=(id,label,used,hours,duration)=>windowOf({id,label,used,reset:now+hours*HOUR,duration,at:now});return [{id:'codex',name:'Codex',status:'demo',windows:[w('codex:10080','7d',62,60,10080)]},{id:'claude',name:'Claude Code',status:'demo',windows:[w('claude:five_hour','5h',22,3.1,300),w('claude:seven_day','7d',51,56,10080)]},{id:'antigravity',name:'Antigravity',status:'demo',windows:[w('anti:5h','5h',18,4.4,300),w('anti:7d','7d',3,164,10080)]}];}
const previous=demo?null:readJSON(stateFile);
let history=demo?[]:readJSON(historyFile,[]);if(!Array.isArray(history))history=[];const written=JSON.stringify(history);history=history.filter(x=>x.observedAt>now-12*HOUR);// Forecasts look back six hours, so half a day is plenty to keep.
if(!demo)history=[...new Map([...history,...recentCodexHistory(now)].map(x=>[`${x.id}:${x.resetAt}:${x.observedAt}:${x.used}`,x])).values()].sort((a,b)=>a.observedAt-b.observedAt).slice(-2000);
// A planned reset is shown but never budgeted: only what the account confirms counts.
const memory={usageAt:previous?.usageAt};
const [providers,announcements]=demo?[sample(),{}]:await Promise.all([readProviders({previous,history,asked:!process.argv.includes('--scheduled'),memory}),readAnnouncements(previous?.announcements,now)]);
const enriched=enrichProviders(providers,previous,history,now).map(p=>({...p,scheduledReset:announcements[p.id]?.scheduled?.at??null}));
if(!demo){for(const p of providers.filter(x=>x.status==='live'))for(const w of p.windows){const last=[...history].reverse().find(x=>x.id===w.id);if(!last||last.used!==w.used||w.observedAt-last.observedAt>=14*60000)history.push(w)};
 // The same numbers again are not worth a write. What only grew old goes with the next one.
 const known=new Set(JSON.parse(written).map(x=>x.id+x.observedAt));if(history.some(x=>!known.has(x.id+x.observedAt)))atomicJSON(historyFile,history);}
const {baseline,events}=demo?{events:[{id:`demo:${now}`,provider:'antigravity',kind:'announced',at:now,durationMinutes:10080,from:22,to:97,budgetFrom:4,budgetTo:enriched[2].windows[1].plan.budgetToday}]}:detectEvents({providers:enriched,announcements,baseline:previous?.baseline,events:previous?.events,now});
for(const p of enriched)p.publicCard=announcements[p.id]?.card&&baseline[p.id]?.usedCard!==announcements[p.id].card.id?{expiresAt:announcements[p.id].card.expiresAt}:null;
const state={version:1,updatedAt:now,mode:demo?'demo':'live',providers:enriched,resetSignal:announcements.codex??null,announcements,baseline,events,...memory};atomicJSON(stateFile,state);console.log(JSON.stringify(state));
