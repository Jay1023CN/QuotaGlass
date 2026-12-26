import {desktopInterval,desktopQuota} from './antigravity.mjs';
import fs from 'node:fs';import path from 'node:path';import os from 'node:os';import {windowOf,epochMs} from './core.mjs';import {readJSON,atomicJSON,dataDir,parseCodex,parseBanked,parseAntigravity,parseClaude,parseUsageStatus,recentCodexHistory} from './adapters.mjs';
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

function agyCache(cache){
 const at=epochMs(cache?.fetched_at);
 if(!at||!Array.isArray(cache.groups))return [];
 return cache.groups.flatMap(g=>{
  if(!g?.name||cache.carried_groups?.includes?.(g.name))return [];
  return [['five_hour','session',300,'5h'],['weekly','weekly',10080,'7d']].flatMap(([k,period,n,label])=>{
   const w=g[k];
   if(typeof w?.remaining_percent!=='number'||g.unknown_periods?.includes?.(period))return [];
   const t=k==='weekly'?epochMs(g.weekly_fetched_at)??at:at;
   const q=windowOf({id:'antigravity:'+g.name+':'+label,label,used:100-w.remaining_percent,
    reset:w.resets_at??(k==='weekly'?g.weekly_resets_at:null),duration:n,at:t});
   return q?[{...q,group:g.name}]:[];
  });
 });
}

async function readAntigravity(now,select,cli,cache){
 const file=path.join(dataDir(),'antigravity-desktop.json');
 const saved=readJSON(file)??{};
 const pick=windows=>select('antigravity','Antigravity',cli,cache,windows);
 const current=pick(saved.windows);
 if(current.status==='live'||now-saved.attemptedAt<desktopInterval)return current;
 // Save the attempt before touching the hub. Failures and restarts share the same cooldown.
 try{
  const hub=path.join(home,'.gemini','antigravity','daemon');
  const raw=await desktopQuota(hub,()=>{
   const lock=file+'.lock';
   fs.mkdirSync(dataDir(),{recursive:true,mode:0o700});
   if(fs.existsSync(lock)&&Date.now()-fs.statSync(lock).mtimeMs>=desktopInterval)fs.unlinkSync(lock);
   fs.closeSync(fs.openSync(lock,'wx',0o600));
   try{
    if(now-readJSON(file)?.attemptedAt<desktopInterval)return false;
    atomicJSON(file,{attemptedAt:now,windows:saved.windows??[]});
    return true;
   }finally{fs.unlinkSync(lock);}
  });
  const windows=parseAntigravity(raw,now).filter(w=>w.resetAt>now);
  if(windows.length){
   atomicJSON(file,{attemptedAt:now,windows});
   return pick(windows);
  }
 }catch{}
 return current;
}

export async function readProviders(now=Date.now(),recent=recentCodexHistory(now)){
 const usage=path.join(home,'.usage');
 const snapshot=parseUsageStatus(readJSON(path.join(usage,'quota_snapshot.json')),now);
 const saved=readJSON(path.join(dataDir(),'claude-status.json'));
 const hook=readJSON(path.join(process.env.CLAUDE_CONFIG_DIR||path.join(home,'.claude'),'usage-status.json'));
 const anti=readJSON(path.join(dataDir(),'antigravity-status.json'));
 const codex=readJSON(path.join(dataDir(),'codex-status.json'));
 const latest=recent.reduce((t,w)=>w.resetAt>now?Math.max(t,w.observedAt):t,0);
 function select(id,name,...sources){
  let windows=[],time=0;
  for(const rows of [...sources,snapshot[id]?.windows]){
   if(!Array.isArray(rows))continue;
   const valid=rows.filter(w=>w?.resetAt>now&&w.observedAt>0&&w.observedAt<=now+60000);
   const updated=valid.reduce((t,w)=>Math.max(t,w.observedAt),0);
   if(updated>time){windows=valid;time=updated;}
  }
  const freshness=id==='antigravity'?desktopInterval:15*60000;
  const status=!time?'unavailable':windows.some(w=>now-w.observedAt>=freshness)?'stale':'live';
  return {id,name,status,windows};
 }
 const account=select('codex','Codex',[...new Map(recent.filter(w=>w.observedAt===latest).map(w=>[w.id,w])).values()],parseCodex(codex,epochMs(codex?.observedAt)));
 if(account.status==='live'&&account.windows[0].observedAt===epochMs(codex?.observedAt))account.banked=parseBanked(codex);
 return [account,
  select('claude','Claude Code',saved?.windows,parseClaude(hook,epochMs(hook?._received_at_ts)),...await claudeDesktop()),
  await readAntigravity(now,select,anti?.windows,agyCache(readJSON(path.join(usage,'agy_quota_cache.json'))))];
}
