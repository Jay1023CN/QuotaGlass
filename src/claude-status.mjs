import {parseClaude,parseAntigravity,atomicJSON,dataDir,readJSON} from './adapters.mjs';
import path from 'node:path';

const agy=process.argv.includes('--antigravity');
let input='';
for await(const chunk of process.stdin){input+=chunk;if(input.length>1024*1024)process.exit(1);}
try{
 const now=Date.now(),obj=JSON.parse(input);
 const windows=(agy?parseAntigravity:parseClaude)(obj,now).filter(w=>w.resetAt>now);
 if(windows.length){
  const target=path.join(dataDir(),agy?'antigravity-status.json':'claude-status.json'),old=readJSON(target);
  const signature=ws=>JSON.stringify(ws.map(w=>[w.id,w.used,Math.round(w.resetAt/60000)]));
  if(!old?.windows||now-old.observedAt>=300000||signature(old.windows)!==signature(windows))atomicJSON(target,{observedAt:now,windows});
 }
 console.log(windows.map(w=>(w.group?w.group+' ':'')+w.label+' '+Math.round(w.remaining)+'% left').join(' · ')||'Quota unavailable');
}catch{console.log('Quota unavailable');}
