import {readGemini} from './gemini.mjs';
import {primaryAntigravityWindows,antigravityQuotaResponse} from './antigravity-pool.mjs';
import {desktopPause,desktopQuota} from './antigravity.mjs';
import {readCodexAccount,accountBanked} from './codex.mjs';
import {randomUUID} from 'node:crypto';
import fs from 'node:fs';import path from 'node:path';import os from 'node:os';import {windowOf,epochMs,validCachedReading} from './core.mjs';import {readJSON,atomicJSON,dataDir,parseCodex,parseBanked,parseAntigravity,parseClaude,parseUsageStatus,recentCodexHistory} from './adapters.mjs';
const home=os.homedir();
// Chromium Simple Cache filenames are the low 64 bits of the cache key hash.
// Look up only the active organization's quota entries, without scanning the cache.
async function claudeDesktop(){
 const dir=path.join(home,'Library','Application Support','Claude');
 const org=readJSON(path.join(dir,'plan-usage-history.json'))?.samples?.at?.(-1)?.org;
 if(typeof org!=='string'||!/^[a-f0-9-]{36}$/i.test(org))return [];
 const {createHash}=await import('node:crypto');
 const readings=[];
 for(const query of ['?via=plan&pace=1','?cedar_ember=1&skip_spend=1','?starry_waterfall=code_usage_band&skip_spend=1','']){
  const key=Buffer.from('1/0/https://claude.ai/api/organizations/'+org+'/usage'+query);
  const name=createHash('sha1').update(key).digest().subarray(0,8).reverse().toString('hex')+'_0';
  const file=path.join(dir,'Cache','Cache_Data',name);
  try{
   const stat=fs.statSync(file);
   if(stat.size>1024*1024)continue;
   const bytes=fs.readFileSync(file),start=24+key.length;
   if(bytes.readUInt32LE(12)!==key.length||!bytes.subarray(24,start).equals(key))continue;
   const body=bytes.subarray(start);
   const data=body.readUInt32LE(0)===0xfd2fb528? (await import('node:zlib')).zstdDecompressSync(body,{maxOutputLength:1024*1024}):body;
   const raw=JSON.parse(data.toString('utf8',0,data.lastIndexOf(125)+1));
   readings.push(['five_hour','seven_day'].flatMap(k=>parseClaude({rate_limits:{
    [k]:{used_percentage:raw[k]?.utilization,resets_at:raw[k]?.resets_at}
   }},stat.mtimeMs)));
  }catch{}
 }
 return readings;
}

// Missing optional flags are fine; malformed flags cannot establish a known quota.
const validFlags=(obj,key)=>!Object.hasOwn(obj,key)||Array.isArray(obj[key])&&obj[key].every(x=>typeof x==='string'&&x.trim());
function agyCache(cache){
 const at=epochMs(cache?.fetched_at);
 if(!at||!Array.isArray(cache.groups)||!validFlags(cache,'carried_groups'))return [];
 const carried=Array.isArray(cache.carried_groups)?cache.carried_groups:[];
 return cache.groups.flatMap(g=>{
  const name=g&&typeof g==='object'&&!Array.isArray(g)&&typeof g.name==='string'&&g.name.trim()?g.name:null;
  if(!name||carried.includes(name)||!validFlags(g,'unknown_periods'))return [];
  const unknown=Array.isArray(g.unknown_periods)?g.unknown_periods:[];
  return [['five_hour','session',300,'5h'],['weekly','weekly',10080,'7d']].flatMap(([k,period,n,label])=>{
   const w=g[k];
   if(typeof w?.remaining_percent!=='number'||unknown.includes(period))return [];
   const t=k==='weekly'?epochMs(g.weekly_fetched_at)??at:at;
   const q=windowOf({id:'antigravity:'+name+':'+label,label,used:100-w.remaining_percent,
    reset:w.resets_at??(k==='weekly'?g.weekly_resets_at:null),duration:n,at:t});
   return q?[{...q,group:name}]:[];
  });
 });
}

function cacheSource(cache){
 return Array.isArray(cache?.groups)?{windows:agyCache(cache),observedAt:epochMs(cache.fetched_at)}:null;
}

// The lock protects only synchronous cache transactions, not network requests.
// A future-dated orphan (clock rollback) must not block the next attempt.
function withDesktopLock(file,action){
 const lock=file+'.lock';
 fs.mkdirSync(dataDir(),{recursive:true,mode:0o700});
 try{
  const st=fs.statSync(lock),age=Date.now()-st.mtimeMs;
  // mtime can have sub-millisecond precision while Date.now() does not.
  // Never evict a fresh lock that merely rounds into the future.
  if(age< -5||age>=desktopPause){
   const owner=Number(fs.readFileSync(lock,'utf8'));
   let alive=false;
   if(Number.isSafeInteger(owner)&&owner>0){
    try{process.kill(owner,0);alive=true;}catch(e){alive=e.code!=='ESRCH';}
   }
   const latest=fs.statSync(lock);
   if(!alive&&latest.dev===st.dev&&latest.ino===st.ino&&latest.mtimeMs===st.mtimeMs)fs.unlinkSync(lock);
  }
 }catch(e){if(e.code!=='ENOENT')throw e;}
 const fd=fs.openSync(lock,'wx',0o600);
 try{fs.writeFileSync(fd,String(process.pid));return action();}
 finally{
  try{
   const held=fs.fstatSync(fd),latest=fs.statSync(lock);
   if(held.dev===latest.dev&&held.ino===latest.ino)fs.unlinkSync(lock);
  }catch(e){if(e.code!=='ENOENT')throw e;}
  finally{fs.closeSync(fd);}
 }
}

async function readAntigravity(now,select,cli,cache,readDesktop=desktopQuota){
 const file=path.join(dataDir(),'antigravity-desktop.json');
 const pick=saved=>select('antigravity','Antigravity',cli,cache,{windows:saved.windows,observedAt:saved.observedAt});
 const latest=()=>readJSON(file)??{};
 const paused=at=>Number.isFinite(at)&&at<=now&&now-at<desktopPause;
 if(paused(latest().attemptedAt))return pick(latest());
 // The attempt ID is persisted before asking the hub. The callback cannot
 // commit an answer unless it still owns that generation, even after a rollback.
 const attemptId=randomUUID();
 let marked=false;
 try{
  const hub=path.join(home,'.gemini','antigravity','daemon');
  const raw=await readDesktop(hub,()=>withDesktopLock(file,()=>{
   const saved=latest();
   if(marked||paused(saved.attemptedAt))return false;
   atomicJSON(file,{attemptedAt:now,attemptId,windows:saved.windows??[],observedAt:saved.observedAt});
   marked=true;
   return true;
  }));
  if(marked&&antigravityQuotaResponse(raw)){
   const windows=parseAntigravity(raw,now).filter(w=>w.resetAt>now);
   withDesktopLock(file,()=>{
    if(latest().attemptId===attemptId)atomicJSON(file,{attemptedAt:now,attemptId,windows,observedAt:now});
   });
  }
 }catch{}
 // A concurrent writer may have replaced the reading while we waited.
 return pick(latest());
}

export async function readProviders(now=Date.now(),recent=recentCodexHistory(now),readAccount=readCodexAccount,readDesktop=desktopQuota){
 const usage=path.join(home,'.usage');
 const snapshot=parseUsageStatus(readJSON(path.join(usage,'quota_snapshot.json')),now);
 const saved=readJSON(path.join(dataDir(),'claude-status.json'));
 const hook=readJSON(path.join(process.env.CLAUDE_CONFIG_DIR||path.join(home,'.claude'),'usage-status.json'));
 const anti=readJSON(path.join(dataDir(),'antigravity-status.json'));
 const codex=readJSON(path.join(dataDir(),'codex-status.json'));
 const latest=recent.reduce((t,w)=>w.resetAt>now?Math.max(t,w.observedAt):t,0);
 function select(id,name,...sources){
  let windows=[],time=0;
  const candidates=[...sources,id==='antigravity'?snapshot[id]:snapshot[id]?.windows];
  for(const source of candidates){
   const rows=Array.isArray(source)?source:source?.windows;
   if(!Array.isArray(rows))continue;
   const valid=rows.filter(w=>id==='claude'?validCachedReading(w,now,60000):
    w?.resetAt>now&&w.observedAt>0&&w.observedAt<=now+60000);
   let updated=valid.reduce((t,w)=>Math.max(t,w.observedAt),0);
   if(id==='antigravity'&&Number.isFinite(source?.observedAt)&&source.observedAt>0&&source.observedAt<=now+60000)
    updated=Math.max(updated,source.observedAt);
   if(updated>time){windows=valid;time=updated;}
  }
  // Select the newest source first, then the target pool. A fresh response
  // containing only another pool cannot resurrect an older Gemini reading.
  if(id==='antigravity')windows=primaryAntigravityWindows(windows);
  const status=!windows.length?'unavailable':windows.some(w=>now-w.observedAt>=15*60000)?'stale':'live';
  return {id,name,status,windows,...(id==='antigravity'&&time?{primaryObservedAt:time}:{})};
 }
 const logs=[...new Map(recent.filter(w=>w.observedAt===latest).map(w=>[w.id,w])).values()];
 const manual=parseCodex(codex,epochMs(codex?.observedAt),w=>w.resetAt>now);
 const local=select('codex','Codex',logs,manual);
 const localAt=local.windows.reduce((t,w)=>Math.max(t,w.observedAt),0);
 const [desktop,claude,antigravity]=await Promise.all([
  readAccount(now,localAt),claudeDesktop(),readAntigravity(now,select,anti,cacheSource(readJSON(path.join(usage,'agy_quota_cache.json'))),readDesktop)]);
 const account=select('codex','Codex',logs,manual,desktop?.windows);
 if(account.status==='live'){
  if(desktop?.windows?.includes(account.windows[0]))account.banked=accountBanked(desktop);
  else if(manual.includes(account.windows[0]))account.banked=parseBanked(codex);
 }
 const providers=[account,select('claude','Claude Code',saved?.windows,parseClaude(hook,epochMs(hook?._received_at_ts)),...claude),antigravity];
 const mode=process.env.QG_GEMINI_MODE;
 if(['read','closed','denied','malformed'].includes(mode)){
  const old=readJSON(path.join(dataDir(),'state.json'))?.providers?.find?.(p=>p.id==='gemini');
  providers.push(readGemini({mode,lines:process.env.QG_GEMINI_LINES,old,now}));
 }
 return providers;
}
