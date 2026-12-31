import test from 'node:test';
import assert from 'node:assert/strict';
import {announcementScenario,announcementObservation,observeCards,parseAnnouncement,detectEvents} from '../src/resets.mjs';
import {dailyPace,HOUR} from '../src/core.mjs';
const t=Date.parse, minute=60000;
const firstSeen=t('2026-12-31T04:31Z'), landed=t('2027-01-01T00:30Z');
const deadline=t('2027-01-01T08:00Z'), regular=t('2027-01-06T01:48Z');
const post={type:'regular',status:'announced',scope:'all',announced_at:'2026-12-31T03:00:00Z',scheduled_for:'2027-01-01T08:00:00Z',precision:'by',url:'https://x.com/thsottiaux/status/1',text:'I had already scheduled another reset. See you tomorrow.'};
const schedule=parseAnnouncement('codex',{scheduled_reset:post},null,landed).scheduled;
const week={id:'codex:10080',durationMinutes:10080,remaining:93,used:7,resetAt:regular,observedAt:landed-2*minute};
const previous={id:'codex',status:'live',windows:[week],scheduledReset:deadline,announcementSeen:announcementObservation(schedule,null,firstSeen),announcementScenario:null,banked:{availableCount:0},observedCards:{count:0,observedAt:week.observedAt}};
const renewed={...week,remaining:100,used:0,resetAt:landed+168*HOUR,observedAt:landed};
const provider=(w,extra={})=>({...previous,windows:[w],...extra});
const retired=(p,s=schedule,old=previous,time=landed,priorCards)=>announcementScenario(p,s,old,time,priorCards)?.superseded===true;

test('date-only New Year deadline: same-public-promise, fresh continuous real new cycle plus credit evidence',()=>{
 assert.equal(schedule.at,deadline);assert.equal(schedule.precision,'by');assert.equal(schedule.scenarioEligible,false);assert.equal(schedule.estimateAt,null);
 assert.equal(announcementScenario(previous,schedule,null,landed),null);
 assert.equal(retired(provider(renewed)),true);
 for(const [name,w] of [
  ['unchanged balance, clock only', {...renewed,remaining:93,used:7}],
  ['only +3 minutes', {...renewed,resetAt:regular+3*minute,remaining:93,used:7}],
  ['existing account B different period', {...renewed,remaining:99,used:1,resetAt:t('2027-01-06T18:00Z')}],
  ['old observation', {...renewed,observedAt:landed-16*minute}],
  ['future observation', {...renewed,observedAt:landed+1}],
  ['unknown clock', {...renewed,resetUnknown:true}],
 ])assert.equal(retired(provider(w)),false,name);
 assert.equal(retired(provider(renewed),schedule,{...previous,status:'stale',windows:[{...week,observedAt:landed-48*HOUR}]}),false,'stale previous');
 assert.equal(retired(provider(renewed),{...schedule,checkedAt:landed-36*HOUR}),false,'stale feed');
 assert.equal(retired(provider(renewed),schedule,{...previous,windows:[{...week,durationMinutes:300}]}),false,'same id different window');
 assert.equal(retired(provider(renewed),{...schedule,url:'https://x.com/thsottiaux/status/2'}),false,'different official post same date');
 const caches={...previous,announcementSeen:{...previous.announcementSeen,firstSeenAt:landed-minute}};
 assert.equal(retired(provider({...renewed,observedAt:landed-90*1000,resetAt:landed-90*1000+168*HOUR}),schedule,caches),false,'cache observation predates first seen');
 const preAnnouncedCycle={...renewed,resetAt:landed-2*minute+168*HOUR};
 assert.equal(retired(provider(preAnnouncedCycle),schedule,caches),false,'renewal start predates first seen');
 assert.equal(retired(provider(renewed),schedule,{...previous,announcementSeen:null}),false,'legacy lacks first seen');
 const normal={...previous,windows:[{...week,resetAt:landed-minute}]};
 assert.equal(retired(provider(renewed),schedule,normal),false,'routine reset');
 const fmt=new Intl.DateTimeFormat('en-US',{timeZone:process.env.TZ||'UTC',month:'numeric',day:'numeric',hour:'numeric',minute:'numeric',hourCycle:'h23'});
 const clocks={'Asia/Shanghai':'1/1, 16:00','America/Los_Angeles':'1/1, 00:00','UTC':'1/1, 08:00'};
 if(clocks[process.env.TZ])assert.equal(fmt.format(deadline),clocks[process.env.TZ]);
});

test('manual banked redemption and unknown credit counts never masquerade as public reset',()=>{
 const banked={...previous,banked:{availableCount:1},bankPlan:{count:1},observedCards:{count:1,observedAt:week.observedAt}};
 for(const count of [0,null])assert.equal(retired(provider(renewed,{banked:count===null?null:{availableCount:count}}),schedule,banked),false);
 assert.equal(retired(provider(renewed),schedule,{...previous,banked:null,observedCards:null}),false,'unknown prior cards');
 const baseline=detectEvents({providers:[banked],announcements:{codex:{scheduled:schedule}},now:landed-2*minute});
 const current=provider(renewed,{banked:{availableCount:0},announcementScenario:announcementScenario(provider(renewed),schedule,banked,landed)});
 const after=detectEvents({...baseline,providers:[current],announcements:{codex:{scheduled:schedule}},now:landed});
 assert.equal(after.events.some(e=>e.kind==='card'),true);
 assert.equal(after.baseline.codex.scheduled,deadline,'public announcement stays pending when banked consumed');
});

test('retired account marker is tied to the cycle; new account or changed promise re-evaluates without changing public deadline',()=>{
 const marker=announcementScenario(provider(renewed),schedule,previous,landed);
 assert.equal(marker.retiredResetAt,renewed.resetAt);assert.equal(marker.validUntil,0);assert.equal(marker.exact,false);assert.notEqual(marker.estimated,true);
 const old=provider(renewed,{announcementScenario:marker});
 const next=provider({...renewed,remaining:99,used:1,observedAt:landed+minute});
 assert.equal(retired(next,schedule,old,landed+minute),true);
 const other=provider({...renewed,remaining:41,used:59,resetAt:regular,observedAt:landed+minute});
 assert.equal(retired(other,schedule,old,landed+minute),false);
 assert.equal(retired(next,{...schedule,url:'https://x.com/thsottiaux/status/3'},old,landed+minute),false);
 assert.equal(dailyPace(other.windows[0],null,[],landed+minute,announcementScenario(other,schedule,old,landed+minute),true).horizon,regular);
 assert.equal(schedule.at,deadline);assert.equal(dailyPace(renewed,null,[],landed,marker,true).horizon,renewed.resetAt);
 const baseline=detectEvents({providers:[previous],announcements:{codex:{scheduled:schedule}},now:landed-2*minute});
 const after=detectEvents({...baseline,providers:[old],announcements:{codex:{scheduled:schedule}},now:landed});
 assert.equal(after.baseline.codex.scheduled,undefined);
 assert.equal(after.events.filter(e=>e.kind==='early').length,1);
 const cleared=detectEvents({...after,providers:[{...old,announcementScenario:null}],announcements:{codex:{scheduled:null}},now:landed+minute});
 assert.ok(!cleared.events.some(e=>['schedule-cancelled','scheduled','schedule-missed'].includes(e.kind)));
 assert.deepEqual(announcementObservation(schedule,old,landed+minute),previous.announcementSeen);
 assert.equal(announcementObservation({...schedule,url:'https://x.com/thsottiaux/status/3'},old,landed+minute).firstSeenAt,landed+minute);
});

test('retirement evidence survives sleep, short stale/unknown cache and refill corrections on the same real epoch',()=>{
 for(const active of [schedule,{...schedule,precision:'exact',scenarioEligible:true},
     {...schedule,estimateAt:landed+4*HOUR,scenarioEligible:true}]){
  const marker=announcementScenario(provider(renewed),active,previous,landed);
  assert.equal(marker?.superseded,true);
  let old=provider(renewed,{announcementScenario:marker});
  let events=detectEvents({providers:[old],announcements:{codex:{scheduled:active}},now:landed});
  const sleeping=landed+2*HOUR;
  const afterSleep=provider({...renewed,used:5,remaining:95,observedAt:sleeping});
  const sleepMarker=announcementScenario(afterSleep,{...active,checkedAt:sleeping},old,sleeping);
  assert.equal(sleepMarker?.retiredResetAt,renewed.resetAt,'fresh same cycle after sleep');assert.equal(sleepMarker?.validUntil,0);
  assert.equal(dailyPace(afterSleep.windows[0],null,[],sleeping,sleepMarker,true).horizon,renewed.resetAt);
  const stale=provider({...renewed,resetAt:regular,observedAt:landed+minute},{status:'stale',banked:null});
  const staleMarker=announcementScenario(stale,active,old,sleeping);
  assert.equal(staleMarker?.retiredResetAt,renewed.resetAt,'sleep/stale/cached different epoch must not erase evidence');
  assert.equal(staleMarker?.validUntil,0);
  stale.announcementScenario=staleMarker;
  events=detectEvents({...events,providers:[stale],announcements:{codex:{scheduled:active}},now:sleeping});
  assert.equal(events.baseline.codex.scheduled,undefined);assert.ok(!events.events.some(e=>e.kind==='scheduled'));
  old=stale;
  const freshSchedule={...active,checkedAt:sleeping+minute};
  let fresh=provider({...renewed,used:3,remaining:97,observedAt:sleeping+minute},{banked:null});
  fresh.announcementScenario=announcementScenario(fresh,freshSchedule,old,sleeping+minute);
  assert.equal(fresh.announcementScenario?.retiredResetAt,renewed.resetAt,'same epoch/credit unknown must remain retired');
  assert.equal(fresh.announcementScenario?.validUntil,0);
  assert.equal(dailyPace(fresh.windows[0],null,[],sleeping+minute,fresh.announcementScenario,true).horizon,renewed.resetAt);
  old=fresh;
  fresh=provider({...renewed,observedAt:sleeping+2*minute});
  fresh.announcementScenario=announcementScenario(fresh,freshSchedule,old,sleeping+2*minute);
  assert.equal(fresh.announcementScenario?.retiredResetAt,renewed.resetAt,'same epoch balance correction must not erase evidence');
  assert.equal(fresh.announcementScenario?.validUntil,0);
  const other=provider({...renewed,resetAt:regular,remaining:51,used:49,observedAt:sleeping+3*minute});
  assert.equal(announcementScenario(other,freshSchedule,fresh,sleeping+3*minute)?.retiredResetAt,undefined,'fresh different epoch clears evidence');
  assert.equal(announcementScenario(fresh,{...freshSchedule,url:'https://x.com/thsottiaux/status/4'},fresh,sleeping+3*minute)?.retiredResetAt,undefined,'different URL clears evidence');
  assert.equal(announcementScenario(fresh,{...freshSchedule,at:deadline+minute},fresh,sleeping+3*minute)?.retiredResetAt,undefined,'different deadline clears evidence');
  assert.equal(announcementScenario(fresh,null,fresh,sleeping+3*minute),null);
 }
});

test('a prior unknown adjacent card reading cannot be replaced with stale baseline or bank plan',()=>{
 const unknown={...previous,banked:null,bankPlan:null,observedCards:null};
 assert.equal(retired(provider(renewed),schedule,unknown,landed,0),false,'old event baseline zero is not adjacent evidence');
 assert.deepEqual(observeCards(previous,landed),previous.observedCards);
 assert.equal(observeCards({...previous,banked:null,bankPlan:{count:0}},landed),null);
 assert.equal(observeCards({...previous,status:'stale'},landed),null);
 const mismatched={...previous,observedCards:{count:0,observedAt:previous.windows[0].observedAt-minute}};
 assert.equal(retired(provider(renewed),schedule,mismatched),false,'count from another observation is not adjacent evidence');
});
