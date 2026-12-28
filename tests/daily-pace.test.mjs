import test from 'node:test';
import assert from 'node:assert/strict';
import { dailyPace, forecast, HOUR } from '../src/core.mjs';
const now = new Date(2026,11,27,12).getTime();
const dayStart = new Date(2026,11,27,0).getTime();
const dayEnd = new Date(2026,11,28,0).getTime();
const reset=dayEnd+3*24*HOUR;
const w=(remaining,t=now,r=reset)=>({id:'weekly',durationMinutes:10080,remaining,used:100-remaining,observedAt:t,resetAt:r});
const pace=(w,old=null,h=[],t=now,s=null,live=true)=>dailyPace(w,old,h,t,s,live);
test('real day baseline yields stable marker and no inferred daily usage',()=>{
 const a=w(60);
 const initial=pace(a);
 assert.equal(initial.anchorAt,now);
 assert.equal(initial.dayStart,dayStart);
 assert.equal(initial.dayEnd,dayEnd);
 assert.ok(Math.abs(initial.targetReserve-45)<1e-9);
 const later=w(42,now+2*HOUR);
 assert.deepEqual(pace(later,{...a,dailyPace:initial},[],now+2*HOUR),initial);
 assert.ok(later.remaining<initial.targetReserve);
});
test('first actual observation of this day is used if present, previous day ignored',()=>{
 const first=w(64,dayStart+HOUR);
 const target=pace(w(60),null,[w(80,dayStart-1000),first,w(62,now-HOUR)]);
 assert.equal(target.anchorAt,first.observedAt);
 assert.equal(target.anchorRemaining,64);
});
test('history correction and confirmed reset rebaseline instead of reviving old use',()=>{
 const corrected=pace(w(60),null,[w(69,dayStart+HOUR),w(40,now-2*HOUR),w(74,now-HOUR)]);
 assert.equal(corrected.anchorRemaining,74);
 const old=w(60);
 const prior=pace(old);
 const refill=w(99,now+HOUR,reset+HOUR);
 const newer=pace(refill,{...old,dailyPace:prior},[],now+HOUR);
 assert.equal(newer.anchorRemaining,99);
 assert.equal(newer.resetAt,reset+HOUR);
 const sameCycle=w(65,now+HOUR);
 assert.equal(pace(sameCycle,{...old,dailyPace:prior},[w(90,dayStart+HOUR)],now+HOUR).anchorRemaining,65);
});
test('valid early reset sets target zero; expiry/cancellation replans actual balance',()=>{
 const old=w(60);const prior=pace(old);
 const scenario={at:dayEnd+8*HOUR,validUntil:now+HOUR,superseded:false};
 const event=pace(w(58,now+1000),{...old,dailyPace:prior},[],now+1000,scenario);
 assert.equal(event.early,true);
 assert.equal(event.targetReserve,0);
 assert.equal(event.horizon,scenario.at);
 assert.equal(event.anchorRemaining,58);
 const missed=pace(w(12,now+2*HOUR),{...w(58,now+1000),dailyPace:event},[w(60,dayStart+1000)],now+2*HOUR,scenario);
 assert.equal(missed.early,false);
 assert.equal(missed.anchorRemaining,12);
 assert.equal(missed.horizon,reset);
 assert.ok(missed.targetReserve>0);
});
test('stale/small windows, unknown resets, missing/corrupt baselines and local-day change',()=>{
 const old=w(60), prior=pace(old);
 assert.equal(pace({...old,durationMinutes:300}),null);
 assert.equal(pace({...old,resetUnknown:true}),null);
 assert.equal(pace(w(60,now-900000)),null);
 assert.equal(pace(w(60,now+1)),null);
 assert.equal(pace({...old,remaining:101}),null);
 assert.deepEqual(pace(old,{...old,dailyPace:prior},[],now,null,false),prior);
 const next=pace(w(50,dayEnd+1000),{...old,dailyPace:prior},[],dayEnd+1000);
 assert.equal(next.dayStart,dayEnd);
 assert.equal(next.anchorRemaining,50);
 const malformed={...prior,anchorAt:now+HOUR,targetReserve:99};
 assert.notEqual(pace(old,{...old,dailyPace:malformed}).targetReserve,99);
});

// These synchronous top-level tests run serially. Restore the prior process TZ
// immediately so screenshot fixtures do not alter other local-day tests.
function inTimeZone(zone,run){
 const previous=process.env.TZ;
 try {process.env.TZ=zone;run();}
 finally {if(previous===undefined)delete process.env.TZ;else process.env.TZ=previous;}
}

test('Beijing screenshot: 99% with 6d17h23m left has a whole-day 14% budget',()=>inTimeZone('Asia/Shanghai',()=>{
 const at=Date.parse('2026-12-28T15:25:00+08:00');
 const resetAt=Date.parse('2027-01-04T08:48:00+08:00');
 const a=w(99,at,resetAt);
 const p=pace(a,null,[],at);
 assert.equal(Math.round(a.remaining-p.targetReserve),14);
 assert.equal(forecast(a,[],at).budgetToday,99/7);
 // An earlier reading that same afternoon has the same day allocation.
 const earlier=w(99,at-HOUR,resetAt);
 assert.equal(pace(earlier,null,[],at-HOUR).targetReserve,p.targetReserve);
 // Migrating an old cached hourly reserve must not forget the usage since the real anchor.
 const old={...a,dailyPace:{...p,targetReserve:93}};
 const later=w(95,at+HOUR,resetAt);
 const migrated=pace(later,old,[],at+HOUR);
 assert.equal(migrated.anchorAt,at);
 assert.equal(migrated.anchorRemaining,99);
 assert.equal(migrated.targetReserve,p.targetReserve);
 assert.ok(Math.abs(later.remaining-migrated.targetReserve-(99/7-4))<1e-9);
 assert.equal(Math.round(later.remaining-migrated.targetReserve),10);
}));

test('same Beijing screenshot instants across Los Angeles midnight start a new local-day baseline',()=>inTimeZone('America/Los_Angeles',()=>{
 const at=Date.parse('2026-12-28T15:25:00+08:00');
 const resetAt=Date.parse('2027-01-04T08:48:00+08:00');
 const prior=w(99,at,resetAt), p=pace(prior,null,[],at);
 const atNext=at+HOUR, later=w(95,atNext,resetAt);
 const next=pace(later,{...prior,dailyPace:{...p,targetReserve:93}},[prior],atNext);
 assert.equal(p.dayEnd,Date.parse('2026-12-28T08:00:00Z'));
 assert.equal(next.dayStart,p.dayEnd);
 assert.equal(next.dayEnd,Date.parse('2026-12-29T08:00:00Z'));
 assert.equal(next.anchorAt,atNext);
 assert.equal(next.anchorRemaining,95);
 assert.ok(Math.abs(next.targetReserve-(95-95/7))<1e-9);
 assert.equal(forecast(later,[],atNext).budgetToday,95/7);
}));
test('whole-day budget releases the remaining quota when the final 24 hours starts',()=>{
 const anchor=dayStart+6*HOUR, expiration=dayEnd+12*HOUR;
 const earlier=w(90,anchor,expiration);
 const p=pace(earlier,null,[],anchor);
 assert.equal(p.targetReserve,45);
 const current=w(80,anchor+6*HOUR,expiration);
 assert.equal(expiration-current.observedAt,24*HOUR);
 const released=pace(current,{...earlier,dailyPace:p},[],current.observedAt);
 assert.equal(released.anchorAt,anchor);
 assert.equal(released.targetReserve,0);
 assert.equal(forecast(current,[],current.observedAt).budgetToday,80);
 assert.equal(forecast({...current,resetAt:current.observedAt},[],current.observedAt).budgetToday,null);
});
test('effective reset uses confirmed day slots while longer announcements stay conditional',()=>{
 const at=dayStart+8*HOUR, a=w(84,at,at+7*24*HOUR);
 const s={at:at+30*HOUR,validUntil:at+15*60000,superseded:false,global:true};
 assert.equal(forecast(a,[],at).budgetToday,12);
 const p=pace(a,null,[],at,s);
 assert.equal(p.targetReserve,42);
 assert.equal(p.horizon,s.at);
 assert.equal(p.resetAt,a.resetAt);
 const next=w(78,at+6*HOUR,a.resetAt);
 const released=pace(next,{...a,dailyPace:p},[],next.observedAt,{...s,validUntil:next.observedAt+15*60000});
 assert.equal(released.targetReserve,0);
 assert.equal(released.anchorRemaining,84);
 assert.equal(forecast(next,[],next.observedAt).budgetToday,78/7);
});
test('night-time planning uses a day share, and the 5h window retains the existing formula',()=>{
 const at=dayEnd-HOUR;
 const resetAt=at+168*HOUR;
 const a=w(99,at,resetAt);
 assert.equal(forecast(a,[],at).budgetToday,99/7);
 const short={...a,durationMinutes:300,resetAt:at+5*HOUR};
 assert.equal(forecast(short,[],at).budgetToday,99/5);
});
