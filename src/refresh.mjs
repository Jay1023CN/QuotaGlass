import fs from 'node:fs';import path from 'node:path';import {atomicJSON,readJSON,dataDir,readProviders,recentCodexHistory} from './adapters.mjs';import {normalizedResetSignal,enrichProviders,HOUR,windowOf} from './core.mjs';
const now=Date.now(),dir=dataDir(),demo=process.argv.includes('--demo');
const stateFile=path.join(dir,demo?'demo.json':'state.json'),historyFile=path.join(dir,'history.json');
function sample(){const w=(id,label,used,hours,duration)=>windowOf({id,label,used,reset:now+hours*HOUR,duration,at:now});return [{id:'codex',name:'Codex',status:'demo',windows:[w('codex:10080','7d',62,60,10080)]},{id:'claude',name:'Claude Code',status:'demo',windows:[w('claude:five_hour','5h',22,3.1,300),w('claude:seven_day','7d',51,56,10080)]},{id:'antigravity',name:'Antigravity',status:'demo',windows:[w('anti:5h','5h',18,4.4,300),w('anti:7d','7d',39,90,10080)]}];}
async function publicReset(){if(process.env.QUOTAGLASS_DISABLE_RESET_FEED==='1')return null;try{const r=await fetch('https://codex-resets.com/api/v1/status',{signal:AbortSignal.timeout(5000),redirect:'error'});if(!r.ok)throw Error();return normalizedResetSignal(await r.json(),Date.now());}catch{return null;}}
const [providers,signal]=demo?[sample(),null]:await Promise.all([readProviders(),publicReset()]);let history=demo?[]:readJSON(historyFile,[]);if(!Array.isArray(history))history=[];history=history.filter(x=>x.observedAt>now-7*24*HOUR).slice(-14000);
if(!demo)history=[...new Map([...history,...recentCodexHistory(now)].map(x=>[`${x.id}:${x.resetAt}:${x.observedAt}:${x.used}`,x])).values()].sort((a,b)=>a.observedAt-b.observedAt).slice(-14000);
const previous=demo?null:readJSON(stateFile);
const enriched=enrichProviders(providers,previous,history,now);
if(!demo){for(const p of providers.filter(x=>x.status==='live'))for(const w of p.windows){const last=[...history].reverse().find(x=>x.id===w.id);if(!last||last.observedAt!==w.observedAt)history.push(w)};atomicJSON(historyFile,history);}
const state={version:1,updatedAt:now,mode:demo?'demo':'live',providers:enriched,resetSignal:signal};atomicJSON(stateFile,state);console.log(JSON.stringify(state));
