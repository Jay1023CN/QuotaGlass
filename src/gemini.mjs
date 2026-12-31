import {windowOf} from './core.mjs';

const MIN=60000;
const periods=[300,10080];
const fields=['gemini:5h','gemini:7d'];
const empty=()=>({id:'gemini',name:'Gemini',status:'unavailable',windows:[]});
const finite=n=>typeof n==='number'&&Number.isFinite(n);

function readAge(text){
 const m=/^更新时间[：:]\s*(刚刚|\d{1,6}\s*(?:分钟|小时|天)前)$/.exec(text);
 if(!m)return null;
 if(m[1]==='刚刚')return 0;
 const a=/^(\d+)\s*(分钟|小时|天)前$/.exec(m[1]);
 return Number(a[1])*({分钟:1,小时:60,天:1440}[a[2]]);
}
function cycles(lines){
 if(!Array.isArray(lines)||lines.length!==7||lines.some(t=>typeof t!=='string'||t.length>64)||
   lines[1]!=='当前用量'||lines[4]!=='每周限额') return null;
 const age=readAge(lines[0]);
 const used=[lines[2],lines[5]].map(s=>/^已使用\s*(\d{1,3})%$/.exec(s));
 const clock=/^重置时间[：:]\s*(\d{1,2}):(\d{2})$/.exec(lines[3]);
 const week=/^重置时间[：:]\s*(\d{1,2})月(\d{1,2})日\s*(\d{1,2}):(\d{2})$/.exec(lines[6]);
 if(age===null||age>10080||!used.every(m=>m&&Number(m[1])<=100)||!clock||!week)return null;
 const counts=used.map(m=>Number(m[1])), short=clock.slice(1).map(Number), long=week.slice(1).map(Number);
 if(short[0]>23||short[1]>59||long[0]<1||long[0]>12||long[1]<1||long[1]>31||long[2]>23||long[3]>59)return null;
 return {age,counts,short,long};
}

// The UI reports civil time and not a UTC instant. Reject impossible local
// dates and ambiguous repeated wall clocks (DST folds) rather than guessing.
function civil(y,m,d,h,n){
 const date=new Date(y,m-1,d,h,n,0,0);
 const matches=t=>t.getFullYear()===y&&t.getMonth()===m-1&&t.getDate()===d&&t.getHours()===h&&t.getMinutes()===n;
 if(!matches(date))return null;
 for(const offset of [-120,-90,-60,-30,30,60,90,120])
  if(matches(new Date(date.getTime()+offset*MIN)))return null;
 return date.getTime();
}
function resets(data,at){
 const start=new Date(at), candidates=[];
 for(let day=0;day<=1;day++){
  const d=new Date(start.getFullYear(),start.getMonth(),start.getDate()+day,12);
  candidates.push(civil(d.getFullYear(),d.getMonth()+1,d.getDate(),...data.short));
 }
 const weeks=[0,1].map(add=>civil(start.getFullYear()+add,...data.long));
 const choose=(rows,duration)=>rows.filter(t=>finite(t)&&t>at&&t<=at+(duration+1)*MIN);
 const short=choose(candidates,300), weekly=choose(weeks,10080);
 return [short.length===1?short[0]:null,weekly.length===1?weekly[0]:null];
}

function cacheData(old,now){
 const data=old?.geminiObservation;
 if(old?.id!=='gemini'||!finite(data?.at)||data.at<=0||data.at>now||
    !Number.isSafeInteger(data.age)||data.age<0||typeof data.fingerprint!=='string'||data.fingerprint.length>180||
    !Array.isArray(data.deadlines)||data.deadlines.length!==2||data.deadlines.some((t,i)=>!finite(t)||t<=data.at||t>data.at+(periods[i]+1)*MIN))
  return null;
 const windows=Array.isArray(old.windows)?old.windows.flatMap(w=>{
  const i=fields.indexOf(w?.id);
  if(i<0||w.durationMinutes!==periods[i]||w.observedAt!==data.at||w.resetUnknown||
     !finite(w.resetAt)||w.resetAt<=now||w.resetAt>data.at+(periods[i]+1)*MIN||
     !finite(w.used)||w.used<0||w.used>100||w.group!==undefined)return [];
  const q=windowOf({id:fields[i],label:i?'7d':'5h',used:w.used,reset:w.resetAt,duration:periods[i],at:data.at});
  return q?[q]:[];
 }):[];
 if(new Set(windows.map(w=>w.id)).size!==windows.length)return null;
 return {data,windows};
}
function provider(data,windows,now){
 return {...empty(),windows,status:!windows.length?'unavailable':now-data.at>=15*MIN?'stale':'live',geminiObservation:data};
}

// The previous state is our only cache. Raw text never leaves the localized
// cycle labels; keep only a validated numeric fingerprint, age and timestamp.
// A repeated or increasing "time ago" must never advance a cached observation.
// Permission loss and a malformed page fail closed, not via the generic cache.
export function readGemini({mode,lines,old,now=Date.now()}){
 const previous=cacheData(old,now);
 const denied=()=>previous?{...empty(),geminiObservation:previous.data}:empty();
 if(mode!=='read'&&mode!=='closed')return denied();
 if(mode==='closed')return previous?{...provider(previous.data,previous.windows,now),status:previous.windows.length?'stale':'unavailable'}:empty();
 let input;
 try{input=typeof lines==='string'&&lines.length<=512?cycles(JSON.parse(lines)):null;}catch{}
 if(!input)return denied();
 const fingerprint=JSON.stringify([input.counts,input.short,input.long]);
 const same=previous?.data.fingerprint===fingerprint;
 if(same&&input.age>=previous.data.age){
  // A temporarily malformed pane or revoked permission may have cleared its
  // windows. Restore them from a valid read, but never advance original time
  // or derive a new date for an expired cycle.
  const data={...previous.data,age:input.age};
  return provider(data,windowsFrom(input,data,now),now);
 }
 // Minute precision is all the source provides. Round down rather than
 // treating an old UI value as an exact fresh observation on every poll.
 const at=Math.floor(now/MIN)*MIN-input.age*MIN;
 if(!finite(at)||at<=0||at>now||previous&&at<previous.data.at)return denied();
 const deadlines=resets(input,at);
 if(deadlines.some(t=>t===null))return denied();
 const data={at,age:input.age,fingerprint,deadlines};
 return provider(data,windowsFrom(input,data,now),now);
}
function windowsFrom(input,data,now){
 return data.deadlines.flatMap((reset,i)=>{
  if(reset<=now)return [];
  const q=windowOf({id:fields[i],label:i?'7d':'5h',used:input.counts[i],reset,duration:periods[i],at:data.at});
  return q?[q]:[];
 });
}
