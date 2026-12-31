import test from 'node:test';
import assert from 'node:assert/strict';
import {strategyAdvice,quotaRisk} from '../src/advice.mjs';
import {detectEvents} from '../src/resets.mjs';

const now=Date.parse('2026-12-24T09:00:00Z'), min=60000;
const w=(remaining,more={})=>({id:'w',remaining,resetAt:now+10080*min,observedAt:now,durationMinutes:10080,...more});
const p=(id,windows,more={})=>({id,status:'live',windows,...more});
const pick=(providers,at=now)=>strategyAdvice(providers,at)[0].suggestion?.provider ?? null;
test('advice is based on minimum of all fresh candidate windows, never assumed task cost',()=>{
 const source=p('codex',[w(15)]), claude=p('claude',[w(90),w(40)]), anti=p('antigravity',[w(80,{durationMinutes:300}),w(50)]);
 assert.equal(pick([source,claude,anti]),'antigravity');
 assert.equal(pick([source,claude,p('gemini',[w(100),w(39.999)])]),'claude');
 assert.equal(pick([source,p('gemini',[w(39)])]),null);
 assert.equal(pick([source,p('gemini',[w(40)])]),null);
 assert.equal(pick([source,p('gemini',[w(40),w(70,{durationMinutes:300})])]),'gemini');
 assert.equal(pick([p('codex',[w(15.001)]),claude]),null);
 assert.equal(pick([p('codex',[w(0)]),claude]),'claude');
 assert.equal(strategyAdvice([source,claude],now)[0].suggestion.validUntil,now+15*min);
});
test('freshness applies per window, stale or expired candidates are excluded and future timestamps rejected',()=>{
 const source=p('codex',[w(15)]), alt=(x)=>p('claude',[w(90),w(60,x)]);
 for(const bad of [{observedAt:now-15*min},{observedAt:now+1},{resetAt:now},{resetUnknown:true},{remaining:101},{remaining:NaN},{remaining:null}]){
  assert.equal(pick([source,alt(bad)]),null);
 }
 assert.equal(pick([source,p('claude',[w(60)],{status:'stale'})]),null);
 assert.equal(pick([p('codex',[w(10,{observedAt:now-15*min})]),alt({})]),null);
 assert.equal(pick([source,alt({observedAt:now-14*min})],now+min),null);
});
test('only trusted forecast can trigger advice, alternative forecast that already depletes is avoided',()=>{
 const plan={state:'depleting',confidence:'medium',dailyRate:30,projectedRemainingAtReset:-10,eta:now+2*min,deadline:now+10080*min};
 const alt=p('claude',[w(90)]), source=(more)=>p('codex',[w(60,{plan:{...plan,...more}})]);
 assert.equal(pick([source({}),alt]),'claude');
 assert.equal(strategyAdvice([source({}),alt],now)[0].suggestion.validUntil,plan.eta);
 for(const change of [{confidence:'low'},{conditional:true},{eta:now-1},{eta:plan.deadline},{deadline:plan.deadline-1},{state:'measuring'}]){
   assert.equal(pick([source(change),alt]),null);
 }
 assert.equal(pick([p('codex',[w(0)]),p('claude',[w(90,{plan:{...plan,confidence:'low'}})])]),null);
 assert.equal(quotaRisk(w(15,{resetAt:now}),now),0);
});
test('only the next material risk escalation is said once despite jitter, stale or repeated observations',()=>{
 let state={};
 const read=(remaining,at=now,more={},provider={})=>{
   state=detectEvents({...state,now:at,providers:[p('codex',[w(remaining,{observedAt:at,...more})],provider)],announcements:{}});
   return state.events.map(e=>e.kind);
 };
 assert.deepEqual(read(30),[]);
 const plan={state:'depleting',confidence:'medium',dailyRate:30,projectedRemainingAtReset:-10,eta:now+3*min,deadline:now+10080*min};
 assert.deepEqual(read(29,now+1,{plan}),['depleting']);
 assert.deepEqual(read(16,now+2),['depleting']);
 assert.deepEqual(read(15,now+3),['depleting','low']);
 assert.deepEqual(read(16,now+4),['depleting','low']);
 assert.deepEqual(read(14,now+5,{resetAt:now+10081*min}),['depleting','low']);
 assert.deepEqual(read(0,now+6,{observedAt:now-15*min}),['depleting','low']);
 assert.deepEqual(read(0,now+7),['depleting','low','empty']);
 assert.deepEqual(read(0,now+8),['depleting','low','empty']);
});
test('only fresh account-held expiry can remind; public announcement alone is not a held coupon',()=>{
 const expiry=now+60*min, card={id:'news',type:'banked',expiresAt:expiry,at:now};
 const read=(provider)=>detectEvents({providers:[provider],announcements:{codex:{card}},now});
 assert.deepEqual(read(p('codex',[w(50)])).events,[]);
 assert.deepEqual(read(p('codex',[w(50,{observedAt:now-16*min})],{bankPlan:{count:1,expiresAt:expiry}})).events,[]);
 const live=p('codex',[w(50)],{bankPlan:{count:1,expiresAt:expiry}});
 const first=read(live);
 assert.deepEqual(first.events.map(e=>e.kind),['card-expiring']);
 assert.deepEqual(detectEvents({...first,providers:[live],now:now+1}).events,first.events);
});

test('queued quota events retain the exact window and cycle despite shared durations',()=>{
 const reset=now+10080*min, initial=p('codex',[w(50,{id:'left',resetAt:reset}),w(50,{id:'right',resetAt:reset})]);
 const before=detectEvents({providers:[initial],announcements:{},now});
 const current=p('codex',[w(14,{id:'left',resetAt:reset,observedAt:now+1}),w(40,{id:'right',resetAt:reset,observedAt:now+1})]);
 const event=detectEvents({...before,providers:[current],announcements:{},now:now+1}).events.at(-1);
 assert.equal(event.kind,'low');
 assert.equal(event.windowId,'left');
 assert.equal(event.windowResetAt,reset);
 assert.equal(event.left,14);
});
