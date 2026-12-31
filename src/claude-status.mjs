import {antigravityQuotaResponse} from './antigravity-pool.mjs';
import {parseClaude,parseAntigravity,atomicJSON,dataDir,readJSON} from './adapters.mjs';
import path from 'node:path';

const agy=process.argv.includes('--antigravity');
const chunks=[];let bytes=0;
for await(const chunk of process.stdin){const b=Buffer.isBuffer(chunk)?chunk:Buffer.from(chunk);bytes+=b.length;if(bytes>1024*1024)process.exit(1);chunks.push(b);}
try{
 const now=Date.now(),obj=JSON.parse(Buffer.concat(chunks).toString('utf8').replace(/^\uFEFF/,''));
 const windows=(agy?parseAntigravity:parseClaude)(obj,now).filter(w=>w.resetAt>now);
 if(windows.length||(agy&&antigravityQuotaResponse(obj))){
  const target=path.join(dataDir(),agy?'antigravity-status.json':'claude-status.json'),old=readJSON(target);
  const valid=w=>w&&typeof w==='object'&&typeof w.id==='string'&&w.id&&typeof w.label==='string'&&w.label&&
   Number.isFinite(w.used)&&w.used>=0&&w.used<=100&&Number.isFinite(w.remaining)&&Math.abs(w.remaining-(100-w.used))<1e-9&&
   Number.isFinite(w.resetAt)&&w.resetAt>now&&Number.isFinite(w.observedAt)&&w.observedAt>0&&w.observedAt<=now&&
   (w.durationMinutes===null||Number.isSafeInteger(w.durationMinutes)&&w.durationMinutes>0)&&
   (w.group===undefined||typeof w.group==='string'&&w.group.trim())&&!w.resetUnknown;
  const signature=ws=>JSON.stringify(ws.map(w=>[w.id,w.label,w.used,w.remaining,Math.round(w.resetAt/60000),w.durationMinutes,w.group]));
  const fresh=Array.isArray(old?.windows)&&old.windows.every(valid)&&Number.isFinite(old.observedAt)&&old.observedAt>0&&old.observedAt<=now&&now-old.observedAt<300000;
  if(!fresh||signature(old.windows)!==signature(windows))atomicJSON(target,{observedAt:now,windows});
 }
 console.log(windows.map(w=>(w.group?w.group+' ':'')+w.label+' '+Math.round(w.remaining)+'% left').join(' · ')||'Quota unavailable');
}catch{console.log('Quota unavailable');}
