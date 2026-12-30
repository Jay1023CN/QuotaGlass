// Announcement times are absolute instants. The tracker may encode a *by*
// boundary as an ISO timestamp. Only explicit clock evidence makes it exact.
// US Pacific calendar rules for recent announcements (post-2007); display
// formatting uses each device's own local time zone, not this source zone.
const MINUTE=60000,HOUR=60*MINUTE,DAY=24*HOUR;
const weekday=d=>((d+4)%7+7)%7;
const firstSunday=d=>d+(7-weekday(d))%7;
const utcDay=(year,month,date)=>Date.UTC(year,month,date)/DAY;
function offset(at,zone){
 if(zone==='utc'||zone==='gmt')return 0;
 if(zone==='pst')return -8; if(zone==='pdt')return -7;
 const year=new Date(at).getUTCFullYear();
 if(year<2007||year>2100)return null;
 const start=(firstSunday(utcDay(year,2,1))+7)*DAY+10*HOUR;
 const end=firstSunday(utcDay(year,10,1))*DAY+9*HOUR;
 return at>=start&&at<end?-7:-8;
}
function localDay(at,zone='pt'){
 const z=offset(at,zone);return z==null?null:Math.floor((at+z*HOUR)/DAY);
}
function wallMinute(at,zone){
 const z=offset(at,zone);return z==null?null:((Math.floor((at+z*HOUR)/MINUTE)%1440)+1440)%1440;
}
function pacificAt(day,minute){
 if(day==null)return null;
 const candidates=[day*DAY+minute*MINUTE+7*HOUR,day*DAY+minute*MINUTE+8*HOUR]
  .filter(at=>localDay(at)==day&&wallMinute(at,'pt')===minute);
 // An ambiguous or nonexistent hour near a DST transition is not an estimate.
 return candidates.length===1?candidates[0]:null;
}
function texts(raw){return [raw?.text,raw?.tweet_text,raw?.tweetText,raw?.source?.text,raw?.source?.tweet_text,raw?.source?.tweetText].filter(x=>typeof x==='string');}
const clockPattern=/\b(\d{1,2})(?::([0-5]\d))?\s*(am|pm)?\s+(pst|pdt|pt|utc|gmt)\b/gi;
function clocks(text){
 return [...text.matchAll(clockPattern)].flatMap(m=>{
  let h=Number(m[1]);const min=Number(m[2]??0), ampm=m[3]?.toLowerCase(),zone=m[4].toLowerCase();
  if(ampm){if(h<1||h>12)return [];h=h%12+(ampm==='pm'?12:0);}
  else if(m[2]==null||h>23)return [];
  return [{minute:h*60+min,zone}];
 });
}
function hasBy(text){return /\b(by|before|no later than|end of (the )?day|eod)\b/i.test(text);}
const approximate=text=>/\b(around|approximately|about|aim|sometime)\b/i.test(text);
const otherClock=text=>/\b(?:\d{1,2}(?::\d{2})?\s*(?:am|pm)|\d{1,2}:\d{2})\b/i.test(text)||/\b(morning|afternoon|evening|night|noon|midnight|not|cancelled|canceled)\b|won.t/i.test(text);
// A post can take a reset back while the feed still lists it, with its old time, as announced.
const DENY=new Set('not no never won isn aren cannot wont cancel cancelling canceling cancels scrap scrapping'.split(' '));
const BETWEEN=new Set('t be been going to a an any the do doing does planning plan have having longer another further more issue issuing perform performing run running get getting able s this that tomorrow today tonight planned scheduled upcoming next codex usage rate limit limits quota weekly your our global regular extra additional again'.split(' '));
const RESET=new Set('reset resets resetting'.split(' '));
const HAPPEN=new Set('happen happening occur occurring proceed proceeding ahead place coming planned scheduled'.split(' '));
const GONE=new Set('cancelled canceled scrapped'.split(' '));
const OFF=new Set('is called call calling hold holding held'.split(' '));
const DENIED_ZH='取消重置 重置取消 重置已取消 重置已经取消 不重置 不会重置 不再重置'.split(' ');
function deniesReset(text){
 if(DENIED_ZH.some(x=>text.includes(x)))return true;
 const split=x=>x.toLowerCase().match(/[a-z0-9]+/g)??[];
 if(!split(text).some(t=>RESET.has(t)))return false;
 return text.split(/[.!?;,\n]/).some(clause=>{
  const t=split(clause);
  // "Not resetting until tomorrow at 4pm" still promises one.
  if(t.some((x,i)=>(x==='until'||x==='till')&&/^(tomorrow|today|tonight|at|\d.*)$/.test(t[i+1]??'')))return false;
  return t.some((x,i)=>{
   if(GONE.has(x))return !['not','never','t'].includes(t[i-1]);
   if(x==='postponed')return !['to','until','till'].includes(t[i+1]);
   if(OFF.has(x)&&t[i+1]==='off')return true;
   // "Did not reset" is about the past.
   if(!DENY.has(x)||t[i-1]==='did')return false;
   for(let j=i+1;j<t.length;j++){
    if(RESET.has(t[j])||HAPPEN.has(t[j]))return true;
    if(!BETWEEN.has(t[j]))return false;
   }
   return false;
  });
 });
}
export const withdrawn=raw=>texts(raw).some(deniesReset);
export function announcementEpoch(value,epochMs){
 if(typeof value==='string'&&!/^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}(?::\d{2}(?:\.\d+)?)?(?:Z|[+-]\d{2}:?\d{2})$/.test(value))return null;
 const v=epochMs(value);return Number.isFinite(v)?v:null;
}
export function scheduleTiming(id,next,last,latest,at,said,now){
 const lines=texts(next), words=lines.join(' ');
 const explicitBy=next?.scheduled_for==null&&next?.expectedBy!=null ||
  next?.precision==='by'||next?.time_precision==='by'||hasBy(words);
 const found=lines.flatMap(text=>clocks(text).filter(clock=>{
  if(wallMinute(at,clock.zone)!==clock.minute||hasBy(text)||approximate(text))return false;
  if(/\btoday\b/i.test(text)&&/\btomorrow\b/i.test(text))return false;
  const today=localDay(said,clock.zone), day=localDay(at,clock.zone);
  if(/\btomorrow\b/i.test(text))return today!=null&&day===today+1;
  if(/\btoday\b/i.test(text))return today!=null&&day===today;
  return true;
 }));
 if(!explicitBy&&found.length>0)return {precision:'exact',estimateAt:null};
 const saidDay=localDay(said), targetDay=saidDay==null?null:saidDay+1;
 const end=pacificAt(targetDay==null?null:targetDay+1,0);
 // Codex's "tomorrow" with an endpoint at the end of the Pacific day:
 // retain that deadline, and optionally infer the expected clock from the
 // latest recent, same-account regular reset's explicitly stated PT clock.
 const dated=id==='codex'&& /\breset\b/i.test(words)&& /\btomorrow\b/i.test(words)&&end!=null&&Math.abs(at-end)<MINUTE;
 let estimateAt=null;
 if(dated&&/\breset(?: again)? tomorrow\b/i.test(words)&&!otherClock(words)&&latest?.type==='regular'&&latest.at<=said&&said-latest.at<3*DAY&&
   latest.url!==(next?.source?.url??next?.tweet_url??next?.url)&&
   (next?.reset_type??next?.type)==='regular'&&['scheduled','announced','confirmed'].includes(next?.status)&&
   clocks(words).length===0){
  const candidates=texts(last).filter(t=>!hasBy(t)&&!approximate(t)).flatMap(clocks).filter(c=>['pst','pdt','pt'].includes(c.zone));
  if(candidates.length===1){
   const c=candidates[0], actual=localDay(latest.at);
   const old=pacificAt(actual,c.minute), guess=pacificAt(targetDay,c.minute);
   if(old!=null&&guess!=null&&wallMinute(old,c.zone)===c.minute&&latest.at>=old&&latest.at-old<=30*MINUTE&&guess<at)estimateAt=guess;
  }
 }
 return {precision:explicitBy||dated?'by':'unknown',estimateAt};
}
