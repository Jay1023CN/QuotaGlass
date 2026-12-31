import test from 'node:test';
import assert from 'node:assert/strict';
import { forecast, HOUR } from '../src/core.mjs';
import { announcementScenario, parseAnnouncement, announcementObservation } from '../src/resets.mjs';
const now=Date.parse('2026-12-27T13:22:00Z');
const at=Date.parse('2026-12-28T00:00:00Z'); // Beijing 08:00, PST Dec27 16:00
const reset=Date.parse('2027-01-02T22:33:22Z');
const p={id:'codex',status:'live',windows:[{id:'weekly',durationMinutes:10080,remaining:86,used:14,resetAt:reset,observedAt:now-1000}]};
const raw={reset_type:'regular',status:'scheduled',text:'We will reset tomorrow at 4pm PST',scheduled_for:'2026-12-27T16:00:00-08:00',announced_at:'2026-12-27T01:21:52Z',source:{url:'https://x.com/thsottiaux/status/2136995950824673692'}};
const parse=(patch={},time=now)=>parseAnnouncement('codex',{scheduled_reset:{...raw,...patch}},null,time).scheduled;
test('announced horizon is display only, not actual account reset or remaining',()=>{
 const schedule=parse(); assert.equal(schedule.at,at); assert.equal(schedule.scenarioEligible,true);
 const plan=forecast(p.windows[0],[],now);
 const hint=announcementScenario(p,schedule,null,now);
 assert.equal(hint.validUntil,now-1000+15*60000);
 assert.equal(hint.superseded,false);
 assert.equal(p.windows[0].remaining,86);
 assert.equal(plan.deadline,reset);
 // The confirmed budget uses remaining whole-day slots, independent of local time zone;
 // the public schedule never changes the official balance or deadline.
 const expected=86/Math.max(1,Math.ceil((reset-now)/(24*HOUR)));
 assert.ok(Math.abs(plan.budgetToday-expected)<1e-9);
 assert.equal(plan.conditional,false);
});
test('banked, possible, untrusted, scope-restricted or missing kind not scenario',()=>{
 for(const patch of [{reset_type:'banked'},{status:'possible'},{reset_type:null},{status:null},{scope:'Plus only'},{eligible_plans:['Plus']},{excluded_plans:['Pro']},{source:{url:'https://example.com/post'}}]){
   assert.equal(announcementScenario(p,parse(patch),null,now),null);
 }
 assert.ok(announcementScenario(p,parse({reset_type:'global',scope:'global'}),null,now));
});
test('stale source/reading, passed or cancelled announcement and actual reset revoke scenario',()=>{
 const s=parse(), first=announcementScenario(p,s,null,now);
 assert.ok(announcementScenario(p,s,null,now+16*60000).validUntil<=now+16*60000);
 assert.equal(announcementScenario({...p,status:'stale'},s,null,now).validUntil,0);
 assert.equal(announcementScenario(p,s,null,at),null);
 assert.equal(announcementScenario(p,null,null,now),null);
 const old={...p,banked:{availableCount:0},observedCards:{count:0,observedAt:now-1000},scheduledReset:s.at,announcementScenario:first,announcementSeen:announcementObservation(s,null,now)};
 const changed={...old,windows:[{...p.windows[0],remaining:100,used:0,resetAt:now+1000+168*HOUR,observedAt:now+1000}]};
 const later=announcementScenario(changed,s,old,now+1000);
 assert.ok(later.superseded);assert.equal(later.validUntil,0);
 const next=announcementScenario(changed,parse({},now+2000),{...changed,scheduledReset:s.at,announcementScenario:later},now+2000);
 assert.ok(next.superseded);
 assert.equal(next.validUntil,0);
});
test('source contract: old schedule without fresh checkedAt remains a notice, not scenario',()=>{
 assert.equal(announcementScenario(p,{at,url:raw.source.url},null,now),null);
 assert.equal(announcementScenario({...p,windows:[{...p.windows[0],resetAt:at-1}]},parse(),null,now).validUntil,0);
});
test('stale previous reading cannot prove a fresh early reset belongs to the same account',()=>{
 const s=parse(), first=announcementScenario(p,s,null,now);
 const before={...p,status:'stale',banked:{availableCount:0},observedCards:{count:0,observedAt:now-1000},scheduledReset:s.at,announcementScenario:first,announcementSeen:announcementObservation(s,null,now)};
 const changed={...p,banked:{availableCount:0},windows:[{...p.windows[0],remaining:100,used:0,resetAt:now+1000+168*HOUR,observedAt:now+1000}]};
 assert.equal(announcementScenario(changed,s,before,now+1000).superseded,false);
});
test('explicit global can defer forecast-only risk; never low or empty, unknown scope never defers',async()=>{
 const {planningRisk}=await import('../src/advice.mjs');
 const {detectEvents}=await import('../src/resets.mjs');
 const s=parse({reset_type:'global',scope:'global'});
 const mock={...p.windows[0],plan:{state:'depleting',confidence:'medium',dailyRate:30,projectedRemainingAtReset:-10,deadline:reset,eta:at+HOUR}};
 const actual={...p,windows:[mock],announcementScenario:announcementScenario(p,s,null,now)};
 assert.equal(planningRisk(actual,mock,now),0);
 assert.equal(planningRisk({...actual,announcementScenario:{...actual.announcementScenario,global:false}},mock,now),1);
 assert.equal(planningRisk(actual,{...mock,plan:{...mock.plan,eta:at-1000}},now),1);
 assert.equal(planningRisk(actual,{...mock,remaining:15},now),2);
 assert.equal(planningRisk(actual,{...mock,remaining:0},now),3);
 const baseline=detectEvents({providers:[p],announcements:{},now:now-1000}).baseline;
 assert.ok(!detectEvents({providers:[actual],announcements:{},baseline,now}).events.some(e=>e.kind==='depleting'));
});

test('explicit restrictions in the next post veto the scenario; historical Plus mention is not a restriction',()=>{
 const actual={...raw.source,text:'Plus reset got a bit stuck, but done now. Tomorrow there is another one.'};
 assert.ok(announcementScenario(p,parse({source:actual}),null,now));
 for(const text of ['Tomorrow is Plus-only.','Tomorrow only for Plus users','Not for Pro.','Exclusive to Enterprise users','Not all accounts.','Tomorrow is limited to the ChatGPT Plus plan.','Reserved for Pro users.','Only available to Plus users.','Restricted to Enterprise accounts.','Available exclusively for Plus.','All users except for Pro.','Excluding ChatGPT Pro.','Plus users only.']){
    assert.equal(announcementScenario(p,parse({source:{...raw.source,text},scope:'global'}),null,now),null);
 }
 assert.equal(announcementScenario(p,parse({tweet_text:'Tomorrow is only Pro.'}),null,now),null);
});

test('weekly scenario never overrides short-window scarcity, actual new weekly cycle revokes, missed deadline does not refill or re-notify',async()=>{
 const {planningRisk}=await import('../src/advice.mjs');
 const {detectEvents}=await import('../src/resets.mjs');
 const short={id:'5h',durationMinutes:300,remaining:1,used:99,resetAt:now+HOUR,observedAt:now-1000};
 const dual={...p,windows:[...p.windows,short]};
 const s=parse();
 const first=announcementScenario(dual,s,null,now);
 assert.ok(first.validUntil>now);
 assert.equal(planningRisk({...dual,announcementScenario:first},short,now),2);
 const previous={...dual,banked:{availableCount:0},observedCards:{count:0,observedAt:now-1000},scheduledReset:s.at,announcementScenario:first,announcementSeen:announcementObservation(s,null,now)};
 const clockOnly={...previous,windows:[{...dual.windows[0],resetAt:reset+HOUR,observedAt:now+1},short]};
 assert.equal(announcementScenario(clockOnly,s,previous,now+1).superseded,false);
 const weeklyChanged={...previous,windows:[{...dual.windows[0],remaining:100,used:0,resetAt:now+1+168*HOUR,observedAt:now+1},short]};
 assert.ok(announcementScenario(weeklyChanged,s,previous,now+1).superseded);
 assert.equal(weeklyChanged.windows[1].remaining,1);
 assert.equal(announcementScenario(dual,s,previous,at),null);
 assert.equal(dual.windows[0].remaining,86);
 const before=detectEvents({providers:[previous],announcements:{codex:{scheduled:s}},now});
 const after=detectEvents({...before,providers:[dual],announcements:{},now:at+HOUR});
 assert.equal(after.events.filter(e=>e.kind==='schedule-missed').length,1);
 assert.equal(after.events.some(e=>e.to===100),false);
 const again=detectEvents({...after,providers:[dual],announcements:{},now:at+HOUR+1});
 assert.equal(again.events.filter(e=>e.kind==='schedule-missed').length,1);
});

test('explicit canceled or withdrawn schedules revoke the announced time once even if the old future timestamp remains',async()=>{
 const {detectEvents}=await import('../src/resets.mjs');
 const active=parse(), first=detectEvents({providers:[p],announcements:{codex:{scheduled:active}},now});
 for(const status of ['cancelled','canceled','withdrawn','revoked','aborted',' Cancelled ']){
   const canceled=parse({status});
   assert.equal(canceled,null,status);
   assert.equal(announcementScenario(p,canceled,null,now),null,status);
   const after=detectEvents({...first,providers:[p],announcements:{codex:{scheduled:canceled}},now:now+1000});
   assert.equal(after.events.filter(e=>e.kind==='schedule-cancelled').length,1,status);
   assert.equal(after.baseline.codex.scheduled,undefined,status);
   const again=detectEvents({...after,providers:[p],announcements:{codex:{scheduled:canceled}},now:now+2000});
   assert.equal(again.events.filter(e=>e.kind==='schedule-cancelled').length,1,status);
 }
});
