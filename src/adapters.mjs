import {desktopInterval, desktopQuota} from './antigravity.mjs';
import {createHash} from 'node:crypto';import zlib from 'node:zlib';import fs from 'node:fs';import path from 'node:path';import os from 'node:os';import {windowOf,epochMs} from './core.mjs';
const home=os.homedir();
export function dataDir(){return process.env.QUOTAGLASS_DATA_DIR|| (process.platform==='win32'?path.join(process.env.LOCALAPPDATA||home,'QuotaGlass'):process.platform==='darwin'?path.join(home,'Library','Application Support','QuotaGlass'):path.join(home,'.local','share','quotaglass'));}
export function atomicJSON(p,o){fs.mkdirSync(path.dirname(p),{recursive:true,mode:0o700});const tmp=`${p}.${process.pid}.${Date.now()}.tmp`;fs.writeFileSync(tmp,JSON.stringify(o),{mode:0o600});fs.renameSync(tmp,p);}
export function readJSON(p,fallback=null){try{return JSON.parse(fs.readFileSync(p,'utf8').replace(/^\uFEFF/,''))}catch{return fallback;}}
export function parseCodex(raw,at=Date.now()){const r=raw?.rateLimitsByLimitId?.codex??raw?.rateLimits;return ['primary','secondary'].map(k=>{const w=r?.[k];if(!w)return null;const n=w.windowDurationMins;return windowOf({id:`codex:${n??k}`,label:n===300?'5h':n===10080?'7d':n?`${n}m`:k,used:w.usedPercent,reset:w.resetsAt,duration:n,at});}).filter(Boolean);}
export function parseBanked(raw){const c=raw?.rateLimitResetCredits;if(!c||!Number.isInteger(c.availableCount)||c.availableCount<0)return null;return{availableCount:c.availableCount,details:Array.isArray(c.credits)?c.credits.filter(x=>x.status==='available'&&x.resetType==='codexRateLimits').map(x=>({expiresAt:epochMs(x.expiresAt)})):null};}
export function parseClaude(obj,at=Date.now()){return Object.entries({five_hour:[300,'5h'],seven_day:[10080,'7d']}).map(([k,[n,label]])=>{const w=obj?.rate_limits?.[k];if(!w)return null;return windowOf({id:`claude:${k}`,label,used:w.used_percentage,reset:w.resets_at,duration:n,at});}).filter(Boolean);}
export function parseAntigravity(obj,at=Date.now()){
 if(obj?.quota){
  const groups={gemini:'Gemini Models','3p':'Claude and GPT Models',argon:'Argon'};
  const quotas=[];
  for(const [key,w] of Object.entries(obj.quota)){
   const [pool,window]=key.split('-');
   if(!Object.hasOwn(groups,pool)||!['5h','weekly'].includes(window)||!(w?.reset_in_seconds>0)||!Number.isFinite(w.reset_in_seconds))continue;
   quotas.push({group:groups[pool],window,remainingFraction:w.remaining_fraction,resetAt:at+w.reset_in_seconds*1000});
  }
  obj={quotas};
 }
 // Google CLI JSON may wrap /usage in `result`; parse only provider quota records, never token/cost counters.
 let raw=obj?.command?.name==='usage'?obj.command.data:(obj?.response??obj?.result??obj);if(typeof raw==='string'){try{raw=JSON.parse(raw)}catch{return []}}
 const rows=Array.isArray(raw?.groups)?raw.groups.flatMap(g=>(g.buckets??[]).map(b=>({...b,group:g.name??g.displayName}))):Array.isArray(raw)?raw:Array.isArray(raw?.quotas)?raw.quotas:Array.isArray(raw?.limits)?raw.limits:Array.isArray(raw?.quotaLimits)?raw.quotaLimits:[];
 const found=[];for(const x of rows){const group=String(x.modelGroup??x.group??x.model_group??'').trim();const reset=x.resetsAt??x.resetAt??x.reset_time??x.resetTime;const remaining=x.remainingPercent??x.remaining_percentage??(typeof (x.remainingFraction??x.remaining_fraction)==='number'?(x.remainingFraction??x.remaining_fraction)*100:null);const windowName=String(x.window??'').toLowerCase();const duration=x.windowDurationMins??x.windowMinutes??x.window_minutes??(windowName==='weekly'?10080:windowName.includes('hour')||windowName==='5h'?300:null);const label=(duration===10080?'7d':duration===300?'5h':null)??x.window??x.limitName??(duration===300?'5h':duration===10080?'7d':null);if(!group||typeof remaining!=='number'||!label||!epochMs(reset)||epochMs(reset)<=0)continue;const w=windowOf({id:`antigravity:${group}:${label}`,label:String(label),used:100-remaining,reset,duration,at});if(w)found.push({...w,group});}return found;
}
export function parseUsageStatus(raw,now=Date.now()){
 if(raw?.schema_version!==1)return {};const out={};const map={"claude-code":"claude",codex:"codex",antigravity:"antigravity"};
 for(const [key,id] of Object.entries(map)){const a=raw.agents?.[key];if(!a?.available)continue;const at=epochMs(a.updated_at);if(!at||at>now+60000)continue;const windows=[];
  const groups=id==='antigravity'&&Array.isArray(a.groups)?a.groups.map(g=>({...g,group:g.name??g.label??g.id??'group'})):[a];
  for(const g of groups)for(const [k,minutes,label] of [['five_hour',300,'5h'],['seven_day',10080,'7d']]){const w=g[k];const wid=id==='claude'?`claude:${k}`:id==='codex'?`codex:${minutes}`:`antigravity:${g.group}:${label}`;const q=windowOf({id:wid,label,used:w?.used_percent,reset:w?.resets_at,duration:minutes,at});if(q&&q.resetAt>now)windows.push({...q,...(g.group?{group:g.group}:{})});}
  if(windows.length)out[id]={id,name:id==='claude'?'Claude Code':id==='codex'?'Codex':'Antigravity',status:now-at>15*60000?'stale':'live',windows,source:'local snapshot'};
 }return out;
}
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

async function readAntigravity(now,select,cli,cache){
 const file=path.join(dataDir(),'antigravity-desktop.json');
 const saved=readJSON(file,{attemptedAt:0,windows:[]});
 const pick=windows=>select('antigravity','Antigravity',cli,cache,windows);
 const current=pick(saved.windows);
 if(current.status==='live'||now-saved.attemptedAt<desktopInterval)return current;
 // Save the attempt before touching the hub. Failures and restarts share the same cooldown.
 try{
  const hub=path.join(home,'.gemini','antigravity','daemon');
  const raw=await desktopQuota(hub,()=>atomicJSON(file,{attemptedAt:now,windows:saved.windows}));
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
 const latest=recent.reduce((t,w)=>Math.max(t,w.observedAt),0);
 function select(id,name,...sources){
  let windows=[],time=0;
  for(const rows of [...sources,snapshot[id]?.windows]){
   if(!Array.isArray(rows))continue;
   const valid=rows.filter(w=>w?.resetAt>now&&w.observedAt>0&&w.observedAt<=now+60000);
   const updated=Math.max(0,...valid.map(w=>w.observedAt));
   if(updated>time){windows=valid;time=updated;}
  }
  const freshness=id==='antigravity'?desktopInterval:15*60000;
  const status=!time?'unavailable':windows.some(w=>now-w.observedAt>=freshness)?'stale':'live';
  return {id,name,status,windows};
 }
 const account=select('codex','Codex',[...new Map(recent.filter(w=>w.observedAt===latest).map(w=>[w.id,w])).values()],parseCodex(codex,epochMs(codex?.observedAt)));
 if(account.status==='live'&&account.windows[0].observedAt===epochMs(codex?.observedAt))account.banked=parseBanked(codex);
 return [account,
  select('claude','Claude Code',saved?.windows,parseClaude(hook,epochMs(hook?._received_at_ts)),...claudeDesktop()),
  await readAntigravity(now,select,anti?.windows,agyCache(readJSON(path.join(usage,'agy_quota_cache.json'))))];
}
// Bounded, local-only recent Codex telemetry; never persists conversation text.
export function recentCodexHistory(now=Date.now(),root=path.join(process.env.CODEX_HOME||path.join(home,'.codex'),'sessions')){
 const cutoff=now-7*24*3600000,files=[];
 function walk(d){let entries;try{entries=fs.readdirSync(d,{withFileTypes:true})}catch{return};for(const e of entries){const p=path.join(d,e.name);if(e.isSymbolicLink())continue;if(e.isDirectory())walk(p);else if(e.isFile()&&e.name.endsWith('.jsonl'))try{const st=fs.statSync(p);if(st.mtimeMs>=cutoff)files.push({p,st})}catch{}}}
 // Date-sharded telemetry: look only in recent UTC and local calendar folders, never the entire session archive.
 const dirs=new Set();for(let t=now;t>=cutoff;t-=86400000){const d=new Date(t);for(const utc of [true,false]){const y=utc?d.getUTCFullYear():d.getFullYear(),m=(utc?d.getUTCMonth():d.getMonth())+1,day=utc?d.getUTCDate():d.getDate();dirs.add(path.join(root,String(y),String(m).padStart(2,'0'),String(day).padStart(2,'0')));}}for(const d of dirs)walk(d);
 const out=[];for(const {p,st} of files.sort((a,b)=>b.st.mtimeMs-a.st.mtimeMs).slice(0,12)){const len=Math.min(st.size,512*1024);if(!len)continue;let fd;try{const b=Buffer.alloc(len);fd=fs.openSync(p,'r');fs.readSync(fd,b,0,len,st.size-len);for(const l of b.toString('utf8').split('\n').slice(st.size>len?1:0)){if(!l.includes('"token_count"')||!l.includes('"rate_limits"'))continue;let e;try{e=JSON.parse(l)}catch{continue}if(e.type!=='event_msg'||e.payload?.type!=='token_count')continue;const t=Date.parse(e.timestamp),r=e.payload?.rate_limits;if(!Number.isFinite(t)||t<cutoff||t>now||r?.limit_id!=='codex')continue;for(const w of [r.primary,r.secondary]){const n=w?.window_minutes;if(!n)continue;const q=windowOf({id:`codex:${n}`,label:n===10080?'7d':n===300?'5h':`${n}m`,used:w.used_percent,reset:w.resets_at,duration:n,at:t});if(q)out.push(q);}}}catch{}finally{if(fd!==undefined)fs.closeSync(fd);}}
 return out;
}
