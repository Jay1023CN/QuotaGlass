import fs from 'node:fs';import path from 'node:path';import os from 'node:os';import {windowOf,epochMs} from './core.mjs';
const home=os.homedir();
export function dataDir(){return process.env.QUOTAGLASS_DATA_DIR|| (process.platform==='win32'?path.join(process.env.LOCALAPPDATA||home,'QuotaGlass'):process.platform==='darwin'?path.join(home,'Library','Application Support','QuotaGlass'):path.join(home,'.local','share','quotaglass'));}
export function atomicJSON(p,o){fs.mkdirSync(path.dirname(p),{recursive:true,mode:0o700});const tmp=`${p}.${process.pid}.${Date.now()}.tmp`;const json=JSON.stringify(o);fs.writeFileSync(tmp,json,{mode:0o600});fs.renameSync(tmp,p);return json;}
export function readJSON(p,fallback=null){try{return JSON.parse(fs.readFileSync(p,'utf8').replace(/^\uFEFF/,''))}catch{return fallback;}}
export function uniqueCodexWindows(rows){
 const unique=new Map(),ambiguous=new Set();
 for(const w of rows){
  const old=unique.get(w.id);
  if(old&&(old.used!==w.used||old.resetAt!==w.resetAt))ambiguous.add(w.id);
  else unique.set(w.id,w);
 }
 return [...unique.values()].filter(w=>!ambiguous.has(w.id));
}
export function parseCodex(raw,at=Date.now(),accept=()=>true){
 // An explicit pool map is authoritative, even if it contains no Codex entry.
 const byId=raw?.rateLimitsByLimitId;
 const limits=byId==null?raw?.rateLimits:byId.codex;
 if(!plain(limits)||(limits.limitId!=null&&limits.limitId!=='codex'))return [];
 const rows=['primary','secondary'].map(k=>{
  const w=limits[k];
  if(!w)return null;
  const n=w.windowDurationMins;
  // Only missing or null durations may use the legacy slot name.
  if(n!=null&&(!Number.isSafeInteger(n)||n<=0))return null;
  return windowOf({id:`codex:${n??k}`,label:n===300?'5h':n===10080?'7d':n?`${n}m`:k,used:w.usedPercent,reset:w.resetsAt,duration:n,at});
 });
 return uniqueCodexWindows(rows.filter(w=>w&&accept(w)));
}
export function parseBanked(raw){const c=raw?.rateLimitResetCredits;if(!c||!Number.isInteger(c.availableCount)||c.availableCount<0)return null;return{availableCount:c.availableCount,details:Array.isArray(c.credits)?c.credits.filter(x=>x?.status==='available'&&x.resetType==='codexRateLimits').map(x=>({expiresAt:epochMs(x.expiresAt)})):null};}
export function parseClaude(obj,at=Date.now()){return Object.entries({five_hour:[300,'5h'],seven_day:[10080,'7d']}).map(([k,[n,label]])=>{const w=obj?.rate_limits?.[k];if(!w)return null;return windowOf({id:`claude:${k}`,label,used:w.used_percentage,reset:w.resets_at,duration:n,at});}).filter(Boolean);}
const plain=x=>x!==null&&typeof x==='object'&&!Array.isArray(x);
const text=x=>typeof x==='string'&&x.trim()?x.trim():null;
const normalizedGroup=x=>{const n=x.trim().replace(/\s+/g,' ').toLowerCase();return n==='gemini'?'gemini models':n;};
const rowGroups=x=>['modelGroup','group','model_group'].map(k=>text(x[k])).filter(Boolean);
const windowMinutes=x=>{
 const name=text(x)?.toLowerCase().replace(/[-_\s]+/g,' ');
 if(['5h','five hour','five hours','5 hour','5 hours'].includes(name))return 300;
 if(['weekly','7d','seven day','seven days','7 day','7 days'].includes(name))return 10080;
 return null;
};
export function parseAntigravity(obj,at=Date.now()){
 if(plain(obj?.quota)){
  const groups={gemini:'Gemini Models','3p':'Claude and GPT Models',argon:'Argon'};
  const quotas=[];
  for(const [key,w] of Object.entries(obj.quota)){
   const parts=key.split('-');
   if(parts.length!==2)continue;
   const [pool,window]=parts;
   if(!Object.hasOwn(groups,pool)||!['5h','weekly'].includes(window)||!Number.isFinite(w?.reset_in_seconds)||w.reset_in_seconds<=0)continue;
   quotas.push({group:groups[pool],window,remainingFraction:w.remaining_fraction,resetAt:at+w.reset_in_seconds*1000});
  }
  obj={quotas};
 }
 // Google CLI JSON may wrap /usage in `result`; parse only provider quota records, never token/cost counters.
 let raw=obj?.command?.name==='usage'?obj.command.data:(obj?.response??obj?.result??obj);if(typeof raw==='string'){try{raw=JSON.parse(raw)}catch{return []}}
 // In a grouped response the parent is the authority. A missing parent
 // cannot borrow a bucket's pool, and contradictory child labels are ambiguous.
 const rows=Array.isArray(raw?.groups)?raw.groups.flatMap(g=>{
  if(!plain(g)||!Array.isArray(g.buckets))return [];
  const name=text(g.name)??text(g.displayName);
  if(!name)return [];
  return g.buckets.filter(plain).map(row=>({row,group:name}));
 }):(Array.isArray(raw)?raw:Array.isArray(raw?.quotas)?raw.quotas:Array.isArray(raw?.limits)?raw.limits:Array.isArray(raw?.quotaLimits)?raw.quotaLimits:[]).map(row=>({row}));
 const found=[];
 for(const {row:x,group:parent} of rows){
  if(!plain(x))continue;
  const identities=rowGroups(x),group=parent??identities[0];
  if(!group||identities.some(name=>normalizedGroup(name)!==normalizedGroup(group)))continue;
  const reset=x.resetsAt??x.resetAt??x.reset_time??x.resetTime;
  const remaining=x.remainingPercent??x.remaining_percentage??(typeof (x.remainingFraction??x.remaining_fraction)==='number'?(x.remainingFraction??x.remaining_fraction)*100:null);
  const inferred=windowMinutes(x.window),explicit=['windowDurationMins','windowMinutes','window_minutes'].filter(k=>Object.hasOwn(x,k)).map(k=>x[k]);
  // Infer only when the duration is absent, never when supplied but invalid.
  if(explicit.some(n=>!Number.isSafeInteger(n)||n<=0||n!==explicit[0]||inferred!==null&&n!==inferred))continue;
  const duration=explicit[0]??inferred;
  const label=(duration===10080?'7d':duration===300?'5h':null)??text(x.window)??text(x.limitName);
  const end=epochMs(reset);
  if(typeof remaining!=='number'||!label||!(end>0))continue;
  const w=windowOf({id:`antigravity:${group}:${label}`,label,used:100-remaining,reset,duration,at});
  if(w)found.push({...w,group});
 }
 return found;
}
// usage's grouped Antigravity status omits resets_at and publishes a
// countdown relative to the snapshot generation time. Its carried weekly
// reading can have a different observation time from the newest 5h reading.
function usageAntigravityReset(w,generated,agentAt,observed,minutes,now){
 if(Object.hasOwn(w,'resets_at')){const end=epochMs(w.resets_at);return Number.isFinite(end)&&end<=8.64e15?w.resets_at:null;}
 const seconds=w.resets_in_seconds;
 // generated_at has one-second precision. Allow its truncation of the
 // observation timestamp, never a future snapshot or an impossible cycle.
 if(!Number.isFinite(generated)||generated<=0||generated>now||agentAt>generated+999||observed>generated+999||
    !Number.isFinite(seconds)||seconds<=0||seconds>minutes*60)return null;
 const end=generated+seconds*1000;
 return end>now&&end<=observed+minutes*60000+999?end:null;
}
export function parseUsageStatus(raw,now=Date.now()){
 if(raw?.schema_version!==1)return {};const out={};const map={"claude-code":"claude",codex:"codex",antigravity:"antigravity"};
 const generated=epochMs(raw.generated_at);
 for(const [key,id] of Object.entries(map)){const a=raw.agents?.[key];if(!a?.available)continue;const at=epochMs(a.updated_at);if(!at||at>now+60000)continue;const windows=[];
  const grouped=id==='antigravity'&&Array.isArray(a.groups);
  if(grouped&&(!Number.isFinite(at)||at<=0||at>now))continue;
  // A malformed optional snapshot row must not abort the entire refresh.
  const groups=grouped?a.groups.filter(g=>g&&typeof g==='object'&&!Array.isArray(g))
   .map(g=>({...g,group:[g.name,g.label,g.id].find(x=>typeof x==='string'&&x.trim())??'group'})):[a];
  for(const g of groups)for(const [k,minutes,label] of [['five_hour',300,'5h'],['seven_day',10080,'7d']]){
   const w=g[k];if(!w||typeof w!=='object')continue;
   const observed=grouped&&Object.hasOwn(w,'updated_at')?epochMs(w.updated_at):at;
   if(grouped&&(!Number.isFinite(observed)||observed<=0||observed>now))continue;
   const reset=grouped?usageAntigravityReset(w,generated,at,observed,minutes,now):w.resets_at;
   const group=typeof g.group==='string'?g.group:undefined;
   const wid=id==='claude'?`claude:${k}`:id==='codex'?`codex:${minutes}`:`antigravity:${group}:${label}`;
   const q=windowOf({id:wid,label,used:w.used_percent,reset,duration:minutes,at:observed});if(q&&q.resetAt>now)windows.push({...q,...(group?{group}:{})});
  }
  if(windows.length||grouped)out[id]={id,name:id==='claude'?'Claude Code':id==='codex'?'Codex':'Antigravity',status:!windows.length?'unavailable':(grouped?windows.some(w=>now-w.observedAt>=15*60000):now-at>15*60000)?'stale':'live',windows,source:'local snapshot',...(id==='antigravity'?{observedAt:at}:{})};
 }return out;
}
// Bounded, local-only recent Codex telemetry; never persists conversation text.
export function recentCodexHistory(now=Date.now(),root=path.join(process.env.CODEX_HOME||path.join(home,'.codex'),'sessions')){
 const cutoff=now-6*3600000,files=[];
 function walk(d){let entries;try{entries=fs.readdirSync(d,{withFileTypes:true})}catch{return};for(const e of entries){const p=path.join(d,e.name);if(e.isSymbolicLink())continue;if(e.isDirectory())walk(p);else if(e.isFile()&&e.name.endsWith('.jsonl'))try{const st=fs.statSync(p);if(st.mtimeMs>=cutoff)files.push({p,st})}catch{}}}
 // Date-sharded telemetry: look only in recent UTC and local calendar folders, never the entire session archive.
 const dirs=new Set();for(const t of [cutoff,now]){const d=new Date(t);for(const utc of [true,false]){const y=utc?d.getUTCFullYear():d.getFullYear(),m=(utc?d.getUTCMonth():d.getMonth())+1,day=utc?d.getUTCDate():d.getDate();dirs.add(path.join(root,String(y),String(m).padStart(2,'0'),String(day).padStart(2,'0')));}}for(const d of dirs)walk(d);
 if(!files.length)return [];
 const out=[],buffer=Buffer.allocUnsafe(512*1024);
 for(const {p,st} of files.sort((a,b)=>b.st.mtimeMs-a.st.mtimeMs).slice(0,12)){
  const len=Math.min(st.size,buffer.length);
  if(!len)continue;
  let fd;
  try{
   fd=fs.openSync(p,'r');
   const bytes=buffer.subarray(0,fs.readSync(fd,buffer,0,len,st.size-len));
   // Only decode candidate events. A tail can begin inside a conversation line.
   let start=st.size>len?bytes.indexOf(10)+1:0;
   if(st.size>len&&!start)continue;
   while(start<bytes.length){
    const hit=bytes.indexOf('"token_count"',start);
    if(hit<0)break;
    const from=Math.max(start,bytes.lastIndexOf(10,hit)+1),end=bytes.indexOf(10,hit);
    start=end<0?bytes.length:end+1;
    const line=bytes.subarray(from,start);
    if(!line.includes('"rate_limits"'))continue;
    let e;try{e=JSON.parse(line.toString())}catch{continue}
    const t=Date.parse(e?.timestamp),r=e?.payload?.rate_limits;
    if(e?.type!=='event_msg'||e.payload?.type!=='token_count'||!Number.isFinite(t)||t<cutoff||t>now||r?.limit_id!=='codex')continue;
    const slots=[];
    for(const w of [r.primary,r.secondary]){
     const n=w?.window_minutes;
     if(!Number.isSafeInteger(n)||n<=0)continue;
     const q=windowOf({id:`codex:${n}`,label:n===10080?'7d':n===300?'5h':`${n}m`,used:w.used_percent,reset:w.resets_at,duration:n,at:t});
     if(q)slots.push(q);
    }
    // Reconcile only this event. Keep expired history unless it competes with a live slot.
    if(slots.length===2&&slots[0].id===slots[1].id){
     const open=slots.filter(q=>q.resetAt>now);
     out.push(...uniqueCodexWindows(open.length?open:slots));
    }else out.push(...slots);
   }
  }catch{}finally{if(fd!==undefined)fs.closeSync(fd);}
 }
 return out;
}
