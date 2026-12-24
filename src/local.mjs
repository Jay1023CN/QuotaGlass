import {createHash} from 'node:crypto';import zlib from 'node:zlib';import fs from 'node:fs';import path from 'node:path';import os from 'node:os';import {windowOf,epochMs} from './core.mjs';import {readJSON,dataDir,parseClaude,parseUsageStatus,recentCodexHistory} from './adapters.mjs';
const home=os.homedir();
// Chromium Simple Cache filenames are the low 64 bits of the cache key hash.
// Look up only the active organization's quota entries, without scanning the cache.
function claudeDesktop(){
 const dir=path.join(home,'Library','Application Support','Claude');
 const org=readJSON(path.join(dir,'plan-usage-history.json'))?.samples?.at?.(-1)?.org;
 if(typeof org!=='string'||!/^[a-f0-9-]{36}$/i.test(org))return [];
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
   const data=body.readUInt32LE(0)===0xfd2fb528?zlib.zstdDecompressSync(body,{maxOutputLength:1024*1024}):body;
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

/** What the providers' own apps left on this disk. It stands in for a provider that cannot be asked right now. */
export function readLocal(now=Date.now()){
 const usage=path.join(home,'.usage'),snapshot=parseUsageStatus(readJSON(path.join(usage,'quota_snapshot.json')),now);
 const status=readJSON(path.join(process.env.CLAUDE_CONFIG_DIR||path.join(home,'.claude'),'usage-status.json'));
 const recent=recentCodexHistory(now),latest=recent.reduce((t,w)=>Math.max(t,w.observedAt),0);
 const pick=(id,name,...sources)=>{
  let windows=[],time=0;
  for(const rows of [...sources,snapshot[id]?.windows??[]]){
   const valid=rows.filter(w=>w?.resetAt>now&&w.observedAt>0&&w.observedAt<=now+60000);
   const updated=Math.max(0,...valid.map(w=>w.observedAt));
   if(updated>time){windows=valid;time=updated;}
  }
  return {id,name,status:!time?'unavailable':now-time>15*60000?'stale':'live',windows,observedAt:time};
 };
 return {
  codex:pick('codex','Codex',[...new Map(recent.filter(w=>w.observedAt===latest).map(w=>[w.id,w])).values()]),
  claude:pick('claude','Claude Code',parseClaude(status,epochMs(status?._received_at_ts)??0),...claudeDesktop()),
  antigravity:pick('antigravity','Antigravity',agyCache(readJSON(path.join(usage,'agy_quota_cache.json')))),
 };
}
