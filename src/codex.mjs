// Read the running official Mac desktop's existing account quota, not a model.
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import {execFile,spawn} from 'node:child_process';
import {promisify} from 'node:util';
import {atomicJSON,dataDir,parseBanked,parseCodex,readJSON,uniqueCodexWindows} from './adapters.mjs';
import {windowOf} from './core.mjs';

const INTERVAL=60_000,FRESH_LOCAL=30_000,TIMEOUT=8_000,MAX_REPLY=1024*1024;
const MAX_RESET=366*24*60*60_000;
const signedByOpenAI='anchor apple generic and certificate leaf[subject.OU] = "2DC432GLL2"';
const empty=()=>({attemptedAt:0,windows:[],bankedCount:null,bankedExpiries:[]});
const object=x=>x!==null&&typeof x==='object'&&!Array.isArray(x);
const fresh=(at,now,age)=>Number.isFinite(at)&&at>0&&now>=at&&now-at<age;
const validWindow=(w,now)=>[300,10080].includes(w?.durationMinutes)&&Number.isFinite(w.resetAt)&&w.resetAt>now&&w.resetAt<=now+MAX_RESET;

/** Explicit Codex pool only; an absent window is not a full window. Never persist the raw reply. */
export function accountQuota(raw,now){
 const windows=parseCodex(raw,now,w=>validWindow(w,now));
 if(!windows.length)return null;
 const banked=parseBanked(raw);
 return {attemptedAt:now,windows,bankedCount:banked?.availableCount??null,
  bankedExpiries:(banked?.details??[]).map(x=>x.expiresAt).filter(t=>Number.isFinite(t)&&t>now)};
}

function stored(file,now){
 const raw=readJSON(file)??{};
 const windows=(Array.isArray(raw.windows)?raw.windows:[]).filter(w=>validWindow(w,now)&&
  w.id===`codex:${w.durationMinutes}`&&Number.isFinite(w.observedAt)&&w.observedAt>0&&w.observedAt<=now)
  .map(w=>windowOf({id:w.id,label:w.durationMinutes===300?'5h':'7d',used:w.used,
   reset:w.resetAt,duration:w.durationMinutes,at:w.observedAt})).filter(Boolean);
 return {attemptedAt:Number.isFinite(raw.attemptedAt)?raw.attemptedAt:0,windows:uniqueCodexWindows(windows),
  bankedCount:Number.isInteger(raw.bankedCount)&&raw.bankedCount>=0?raw.bankedCount:null,
  bankedExpiries:(Array.isArray(raw.bankedExpiries)?raw.bankedExpiries:[]).filter(t=>Number.isFinite(t)&&t>now)};
}
export function accountBanked(state){
 return Number.isInteger(state?.bankedCount)&&state.bankedCount>=0?{availableCount:state.bankedCount,
  details:state.bankedExpiries.map(expiresAt=>({expiresAt}))}:null;
}

// Exact app bundle paths only, no PATH lookup or shell. Verify both the running
// app path and the vendor's Apple Team ID on the executable before launching it.
export function desktopCandidates(home=os.homedir()){
 const roots=['/Applications',path.join(home,'Applications')];
 return roots.flatMap(root=>[
  {app:path.join(root,'ChatGPT.app','Contents','MacOS','ChatGPT'),cli:path.join(root,'ChatGPT.app','Contents','Resources','codex-cli','CodexCLI.app','Contents','MacOS','codex')},
  {app:path.join(root,'Codex.app','Contents','MacOS','Codex'),cli:path.join(root,'Codex.app','Contents','Resources','codex')},
 ]);
}
export async function desktopExecutable(){
 if(process.platform!=='darwin')return null;
 const candidates=desktopCandidates().filter(({cli})=>{
  try{return fs.realpathSync(cli)===cli&&fs.statSync(cli).isFile()}catch{return false;}
 });
 if(!candidates.length)return null;
 const run=promisify(execFile);
 let active;
 try{active=new Set((await run('/bin/ps',['-axo','comm='],{timeout:1_500,maxBuffer:MAX_REPLY})).stdout.split('\n').map(x=>x.trim()));}
 catch{return null;}
 for(const {app,cli} of candidates){
  if(!active.has(app)&&!active.has(cli))continue;
  try{
   await run('/usr/bin/codesign',['--verify','--strict',`-R=${signedByOpenAI}`,cli],{timeout:2_000,maxBuffer:MAX_REPLY});
   return cli;
  }catch{}
 }
 return null;
}

/** A new short-lived stdio child, never the running Codex process. Only two requests. */
export function askCodexQuota(executable,directory,{timeout=TIMEOUT,start=spawn}={}){
 return new Promise(resolve=>{
  let child;
  try{child=start(executable,['app-server','--listen','stdio://'],{cwd:directory,stdio:['pipe','pipe','ignore']});}
  catch{resolve(null);return;}
  let finished=false,phase=1,total=0;
  const pending=[];
  const finish=value=>{
   if(finished)return;
   finished=true;clearTimeout(deadline);
   child.stdin?.destroy();child.stdout?.destroy();
   // This process was launched only to read quota; it has no model tasks.
   try{child.kill('SIGKILL')}catch{}
   resolve(value);
  };
  const deadline=setTimeout(()=>finish(null),timeout);
  const send=message=>{try{child.stdin.write(JSON.stringify(message)+'\n')}catch{finish(null);}};
  child.on('error',()=>finish(null));child.on('close',()=>finish(null));
  child.stdin.on('error',()=>finish(null));child.stdout.on('error',()=>finish(null));
  child.stdout.on('data',chunk=>{
   if(finished)return;
   total+=chunk.length;if(total>MAX_REPLY){finish(null);return;}
   for(let i;(i=chunk.indexOf(10))>=0;){
    const end=chunk.subarray(0,i);
    const line=pending.length?Buffer.concat([...pending,end]):end;
    pending.length=0;
    chunk=chunk.subarray(i+1);
    let message;try{message=JSON.parse(line.toString('utf8'));}catch{continue;}
    if(message?.id!==phase)continue;
    if(message.error!=null||!object(message.result)){finish(null);return;}
    if(phase===1){
     phase=2;send({method:'initialized',params:{}});
     send({jsonrpc:'2.0',id:2,method:'account/rateLimits/read',params:{}});
    }else{finish(message.result);return;}
   }
   if(chunk.length)pending.push(chunk);
  });
  send({jsonrpc:'2.0',id:1,method:'initialize',params:{clientInfo:{name:'quotaglass',title:'QuotaGlass',version:'1'},capabilities:{experimentalApi:true}}});
 });
}

/** Durable, sanitized read cache. The attempt is committed before the query so
 * concurrent clicks, timeouts and process restarts cannot spend another request. */
export async function readCodexAccount(now,localAt,{file=path.join(dataDir(),'codex-account-quota.json'),
 enabled=process.platform==='darwin'&&process.env.QUOTAGLASS_DISABLE_CODEX_RPC!=='1',
 discover=desktopExecutable,query=askCodexQuota}={}){
 if(!enabled)return empty();
 let current=stored(file,now);
 const notDue=state=>fresh(state.attemptedAt,now,INTERVAL)||fresh(localAt,now,FRESH_LOCAL);
 if(notDue(current))return current;
 let executable;
 try{executable=await discover()}catch{}
 if(!executable)return current;
 const lock=file+'.lock';
 try{
  fs.mkdirSync(path.dirname(file),{recursive:true,mode:0o700});
  // The lock is held only for the attempt write, not the child lifetime.
  if(fs.existsSync(lock)&&Date.now()-fs.statSync(lock).mtimeMs>=INTERVAL)fs.unlinkSync(lock);
  fs.closeSync(fs.openSync(lock,'wx',0o600));
 }catch{return stored(file,now);}
 try{
  current=stored(file,now);
  if(notDue(current))return current;
  current={...current,attemptedAt:now};
  atomicJSON(file,current);
 }catch{return current;}
 finally{try{fs.unlinkSync(lock)}catch{}}
 let answer;
 try{answer=accountQuota(await query(executable,path.dirname(file)),now)}catch{}
 if(answer){
  // An observation never changes its time merely because a refresh failed.
  // On a clock change do not overwrite a different process's newer attempt.
  if(stored(file,now).attemptedAt===now)try{atomicJSON(file,answer);}catch{}
  return answer;
 }
 return current;
}
