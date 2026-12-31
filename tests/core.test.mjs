import test from 'node:test';import assert from 'node:assert/strict';import {windowOf,forecast,compactHistory,HOUR} from '../src/core.mjs';import {parseAnnouncement} from '../src/resets.mjs';import {parseCodex,parseClaude,parseAntigravity} from '../src/adapters.mjs';
process.env.TZ='Asia/Shanghai';const now=Date.parse('2026-12-24T09:00:00Z');const w=windowOf({id:'codex:7d',label:'7d',used:62,reset:now+60*HOUR,duration:10080,at:now});const row=(h,u,r=w.resetAt)=>({...w,used:u,remaining:100-u,observedAt:now-h*HOUR,resetAt:r});
test('one weekly window, no synthetic 5h',()=>assert.equal(parseCodex({rateLimits:{primary:{usedPercent:62,windowDurationMins:10080,resetsAt:(now+60*HOUR)/1000}}}).length,1));
test('dual Claude windows',()=>assert.equal(parseClaude({rate_limits:{five_hour:{used_percentage:12,resets_at:(now+5*HOUR)/1000},seven_day:{used_percentage:24,resets_at:(now+60*HOUR)/1000}}}).length,2));
test('missing provider data stays unknown',()=>{assert.deepEqual(parseCodex({}),[]);assert.deepEqual(parseClaude({}),[]);assert.deepEqual(parseAntigravity({tokens:100}),[])});
test('compact history keeps corrections and the point before the current reading',()=>{
 const rows=[row(3,20),row(2,30),row(1.99,34),row(1.98,32),row(1.97,36),row(1.96,40),row(.05,52),row(.04,53),row(.03,54)];
 const kept=compactHistory(rows);
 assert.deepEqual(kept.map(x=>x.used),[20,34,32,40,53,54]);
 assert.deepEqual(compactHistory(kept),kept);
 const delayed=rows.at(-2);
 assert.deepEqual(forecast(delayed,compactHistory(rows,[delayed]),now),forecast(delayed,rows,now));
 for(const current of [rows.at(-1),w])assert.deepEqual(forecast(current,kept,now),forecast(current,rows,now));
});
test('same short-window cycle predicts from measured recent history',()=>{
 const short={...w,durationMinutes:300,resetAt:now+3*HOUR};
 const f=forecast(short,[row(4,38,short.resetAt),row(2,50,short.resetAt),row(1,56,short.resetAt)],now);
 assert.equal(f.state,'lasts-to-reset');assert.equal(f.rate,6);assert.equal(Math.round((f.eta-now)/HOUR*60),380);
 assert.equal(f.dailyRate,undefined);assert.equal(f.projectedRemainingAtReset,undefined);
});
test('weekly cycle average is measured from account total, not a short burst',()=>{
 const f=forecast(w,[row(4,38),row(2,50),row(1,56)],now);
 assert.equal(f.dailyRate,62/5);assert.ok(Math.abs(f.projectedRemainingAtReset-7)<1e-9);
 assert.equal(f.state,'lasts-to-reset');assert.equal(f.eta,null);
});
test('unconfirmed announcement cannot change the confirmed forecast',()=>{const f=forecast(w,[],now,now+2*HOUR);assert.equal(f.conditional,false);assert.deepEqual(f,forecast(w,[],now));assert.equal(f.deadline,w.resetAt)});
test('after account reset old cycle ignored',()=>assert.deepEqual(forecast(w,[row(4,38,w.resetAt-7*24*HOUR),row(2,50,w.resetAt-7*24*HOUR)],now),forecast(w,[],now)));
test('reset due but quota not confirmed',()=>assert.equal(forecast({...w,resetAt:now},[],now).state,'awaiting-reset'));
test('flat recent consumption does not imply zero total weekly use',()=>assert.equal(forecast(w,[row(4,62),row(2,62),row(1,62)],now).dailyRate,62/5));
test('canonical reset source only and no past schedule',()=>{const s={data:{scheduled_reset:{scheduled_for:new Date(now+HOUR).toISOString(),announced_at:new Date(now-1000).toISOString(),source:{author:'thsottiaux',url:'https://x.com/thsottiaux/status/123'}}}};assert.equal(parseAnnouncement('codex',s,null,now).scheduled.at,now+HOUR);s.data.scheduled_reset.source.url='https://example.com/status/123';assert.equal(parseAnnouncement('codex',s,null,now).scheduled,null)});
test('Antigravity official usage command grouped response retains distinct pools',()=>{const d={command:{name:'usage',data:{groups:[{name:'Gemini models',buckets:[{id:'gemini-weekly',window:'weekly',remaining_fraction:.63,reset_time:'2026-12-29T01:00:00Z'},{id:'gemini-5h',window:'five_hour',remaining_fraction:.9,reset_time:'2026-12-24T12:00:00Z'}]},{name:'Claude and GPT models',buckets:[{id:'3p-weekly',window:'weekly',remaining_fraction:.4,reset_time:'2026-12-29T01:00:00Z'}]}]}}};const v=parseAntigravity(d,now);assert.equal(v.length,3);assert.equal(v[0].remaining,63);assert.equal(v[0].label,'7d');assert.equal(v[1].label,'5h');assert.notEqual(v[0].id,v[2].id)});
import {parseUsageStatus} from '../src/adapters.mjs';
test('usage-cli public JSON adapter uses only authentic percent and timestamps',()=>{const raw={schema_version:1,agents:{'claude-code':{available:true,updated_at:new Date(now-60000).toISOString(),five_hour:{used_percent:9,resets_at:(now+3*HOUR)/1000},seven_day:{used_percent:3,resets_at:(now+70*HOUR)/1000}},codex:{available:true,updated_at:new Date(now).toISOString(),seven_day:{used_percent:62,resets_at:(now+60*HOUR)/1000}}}};const v=parseUsageStatus(raw,now);assert.equal(v.claude.windows.length,2);assert.equal(v.codex.windows.length,1);assert.equal(v.claude.windows[0].remaining,91);assert.equal(Object.keys(parseUsageStatus({...raw,schema_version:9},now)).length,0)});
test('usage snapshot Antigravity groups without resets_at use generated_at countdown',()=>{
 const generated=now,updated=now-120000;
 const raw={schema_version:1,generated_at:new Date(generated).toISOString(),agents:{antigravity:{available:true,updated_at:new Date(updated).toISOString(),age_seconds:120,groups:[{name:'GEMINI MODELS',five_hour:{used_percent:23.7,resets_in_seconds:4980},seven_day:{used_percent:53.9,resets_in_seconds:222180}}]}}};
 const v=parseUsageStatus(raw,now);
 assert.equal(v.antigravity.status,'live');
 assert.equal(v.antigravity.observedAt,updated);
 assert.deepEqual(v.antigravity.windows.map(w=>[w.label,w.remaining,w.resetAt,w.observedAt]),[['5h',100-23.7,generated+4980*1000,updated],['7d',100-53.9,generated+222180*1000,updated]]);
 const stale=parseUsageStatus({...raw,agents:{antigravity:{...raw.agents.antigravity,updated_at:new Date(now-16*60000).toISOString()}}},now);
 assert.equal(stale.antigravity.status,'stale');
 assert.equal(stale.antigravity.observedAt,now-16*60000);
});
test('usage snapshot keeps resets_at and does not invent missing countdown resets',()=>{
 const updated=new Date(now-60000).toISOString(),generated=new Date(now).toISOString();
 const snap=(window,extra={})=>({schema_version:1,generated_at:generated,agents:{antigravity:{available:true,updated_at:updated,groups:[{name:'GEMINI MODELS',five_hour:window}]}},...extra});
 const kept=parseUsageStatus(snap({used_percent:23.7,resets_at:(now+HOUR)/1000,resets_in_seconds:1}),now);
 assert.equal(kept.antigravity.windows[0].resetAt,now+HOUR);
 const unread=raw=>assert.equal(parseUsageStatus(raw,now).antigravity?.windows.length??0,0);
 // Missing fields (as opposed to explicit JSON null) are also invalid.
 const missingGenerated=snap({used_percent:23.7,resets_in_seconds:4980});
 delete missingGenerated.generated_at;
 unread(missingGenerated);
 unread(snap({used_percent:23.7}));
});
import {bankedPlan} from '../src/core.mjs';import {parseBanked} from '../src/adapters.mjs';
test('banked resets preserved as read-only counts and expiry, no opaque ids',()=>{const b=parseBanked({rateLimitResetCredits:{availableCount:1,credits:[{id:'must-not-retain',status:'available',resetType:'codexRateLimits',expiresAt:(now+44*HOUR)/1000}]}});assert.deepEqual(b,{availableCount:1,details:[{expiresAt:now+44*HOUR}]});const p=bankedPlan(w,b,[],now);assert.equal(p.plannedAt,now+42*HOUR);assert.equal(p.advice,'manual-review-before-expiry');assert.equal(bankedPlan(w,b,[],now,now+HOUR).advice,'manual-review-before-expiry');assert.equal(parseBanked({}),null)});
import fs from 'node:fs';import os from 'node:os';import path from 'node:path';import {spawnSync} from 'node:child_process';import {recentCodexHistory} from '../src/adapters.mjs';
test('recent telemetry reads date shards only and excludes old history',()=>{const root=fs.mkdtempSync(path.join(os.tmpdir(),'quota-test-'));try{const date=t=>{const d=new Date(t);return path.join(root,String(d.getUTCFullYear()),String(d.getUTCMonth()+1).padStart(2,'0'),String(d.getUTCDate()).padStart(2,'0'))};const entry=JSON.stringify({type:'event_msg',timestamp:new Date(now-1000).toISOString(),payload:{type:'token_count',rate_limits:{limit_id:'codex',primary:{window_minutes:10080,used_percent:62,resets_at:(now+60*HOUR)/1000}}}});for(const [t,name] of [[now,'now'],[now-30*24*HOUR,'old']]){const dir=date(t);fs.mkdirSync(dir,{recursive:true});fs.writeFileSync(path.join(dir,name+'.jsonl'),entry+'\n');fs.utimesSync(path.join(dir,name+'.jsonl'),new Date(now),new Date(now));}const out=recentCodexHistory(now,root);assert.equal(out.length,1);assert.equal(out[0].used,62);}finally{fs.rmSync(root,{recursive:true,force:true})}});
test('Claude connector preserves existing custom status line',()=>{const dir=fs.mkdtempSync(path.join(os.tmpdir(),'quota-claude-'));try{const file=path.join(dir,'settings.json');const original=JSON.stringify({statusLine:{type:'command',command:'custom'},theme:'dark'});fs.writeFileSync(file,original);const a=spawnSync(process.execPath,['src/connect-claude.mjs'],{env:{...process.env,CLAUDE_CONFIG_DIR:dir}});assert.equal(a.status,2);assert.equal(fs.readFileSync(file,'utf8'),original);fs.writeFileSync(file,JSON.stringify({theme:'dark'}));const b=spawnSync(process.execPath,['src/connect-claude.mjs'],{env:{...process.env,CLAUDE_CONFIG_DIR:dir}});assert.equal(b.status,0);const out=JSON.parse(fs.readFileSync(file,'utf8'));assert.equal(out.theme,'dark');assert.match(out.statusLine.command,/node .*claude-status\.mjs/);}finally{fs.rmSync(dir,{recursive:true,force:true})}});
test('credit time moves out of the night',()=>{const plan=expiry=>bankedPlan(w,{availableCount:1,details:[{expiresAt:Date.parse(expiry)}]},[],now).plannedAt;assert.equal(plan('2026-12-26T05:30:00+08:00'),Date.parse('2026-12-25T23:00:00+08:00'));assert.equal(plan('2026-12-26T14:16:00+08:00'),Date.parse('2026-12-26T12:16:00+08:00'));const slow=[4,2,1].map(h=>row(h,62-h*3.6));assert.equal(bankedPlan(w,{availableCount:1,details:[{expiresAt:Date.parse('2026-12-26T14:16:00+08:00')}]},slow,now).plannedAt,Date.parse('2026-12-26T12:16:00+08:00'))});

import {enrichProviders} from '../src/core.mjs';
const evening=new Date(2026,11,24,20,0,0).getTime();
const weekly=windowOf({id:'codex:10080',label:'7d',used:80,reset:evening+60*HOUR,duration:10080,at:evening});
const five=windowOf({id:'codex:300',label:'5h',used:70,reset:evening+5*HOUR,duration:300,at:evening});
const available={availableCount:1,details:[{expiresAt:evening+4*HOUR}]};
const account=(windows,banked=available)=>[{id:'codex',status:'live',windows,banked}];
test('actual refresh planner keeps manual banked reminder separate from both budgets',()=>{const [p]=enrichProviders(account([weekly,five]),null,[],evening);assert.equal(p.bankPlan.plannedAt,evening+2*HOUR);assert.equal(p.bankPlan.expiresAt,evening+4*HOUR);assert.ok(Math.abs(p.windows[0].plan.budgetToday-20/3)<1e-9);assert.equal(p.windows[0].plan.deadline,weekly.resetAt);assert.equal(p.windows[1].plan.budgetToday,24);assert.equal(p.windows[1].plan.deadline,five.resetAt);assert.equal(p.windows[0].plan.conditional,false);});
test('credit count alone never increases remaining or budget, even after a credit disappears',()=>{const [before]=enrichProviders(account([weekly]),null,[],evening);const [after]=enrichProviders(account([weekly],{availableCount:0,details:[]}),null,[],evening);assert.equal(after.bankPlan,null);assert.deepEqual(after.windows,before.windows);});
test('only confirmed new quota recomputes after redemption',()=>{const next=evening+HOUR;const refreshed=windowOf({id:weekly.id,label:'7d',used:0,reset:next+168*HOUR,duration:10080,at:next});const [after]=enrichProviders(account([refreshed],{availableCount:0,details:[]}),null,[weekly],next);assert.equal(after.windows[0].remaining,100);assert.equal(after.windows[0].plan.deadline,refreshed.resetAt);assert.equal(after.windows[0].plan.state,'lasts-to-reset');assert.equal(after.windows[0].plan.projectedRemainingAtReset,100);assert.ok(Math.abs(after.windows[0].plan.budgetToday-100/7)<1e-9);});
test('small confirmed usage decrease also invalidates prior burn-rate history',()=>{const current={...weekly,used:2,remaining:98,observedAt:evening};const before=[{...weekly,used:1,observedAt:evening-4*HOUR},{...weekly,used:3,observedAt:evening-2*HOUR},{...weekly,used:4,observedAt:evening-HOUR}];assert.deepEqual(forecast(current,before,evening),forecast(current,[],evening));assert.equal(forecast(current,before,evening).dailyRate,0.4);});
test('public forecast news is not proof of personal reset and does not suppress bank review',()=>{const signal=parseAnnouncement('codex',{data:{scheduled_reset:{scheduled_for:new Date(evening+HOUR).toISOString(),announced_at:new Date(evening-1000).toISOString(),source:{author:'thsottiaux',url:'https://x.com/thsottiaux/status/123'}}}},null,evening);assert.equal(signal.scheduled.at,evening+HOUR);const [p]=enrichProviders(account([weekly,five]),null,[],evening,signal);assert.ok(Math.abs(p.windows[0].plan.budgetToday-20/3)<1e-9);assert.equal(p.windows[1].plan.budgetToday,24);assert.equal(p.bankPlan.plannedAt,evening+2*HOUR);});

test('Antigravity flat quota lists skip malformed entries without losing valid readings',()=>{
 const good={group:'Gemini Models',window:'weekly',remainingFraction:.63,resetTime:'2026-12-29T01:00:00Z'};
 assert.deepEqual(parseAntigravity({quotas:[null,{},good]},now),parseAntigravity({quotas:[good]},now));
});
test('Antigravity grouped quotas skip missing or non-array buckets and null groups',()=>{
 const good={name:'Gemini Models',buckets:[{window:'weekly',remainingFraction:.63,resetTime:'2026-12-29T01:00:00Z'}]};
 const data=groups=>({command:{name:'usage',data:{groups}}});
 const expected=parseAntigravity(data([good]),now);
 assert.equal(expected.length,1);
 for(const invalid of [null,{name:'incomplete'},{name:'invalid',buckets:{}}]){
  assert.deepEqual(parseAntigravity(data([invalid,good]),now),expected);
 }
 assert.deepEqual(parseAntigravity(data([{...good,buckets:[null,...good.buckets]}]),now),expected);
});

test('malformed grouped Antigravity snapshots preserve valid readings and other providers',()=>{
 const updated=new Date(now-1000).toISOString();
 const reset=new Date(now+HOUR).toISOString();
 const group={name:'Gemini Models',five_hour:{used_percent:25,resets_at:reset}};
 const snapshot=groups=>({schema_version:1,generated_at:new Date(now).toISOString(),agents:{
  antigravity:{available:true,updated_at:updated,groups},
  codex:{available:true,updated_at:updated,seven_day:{used_percent:40,resets_at:reset}},
  'claude-code':{available:true,updated_at:updated,five_hour:{used_percent:20,resets_at:reset}}
 }});
 const expected=parseUsageStatus(snapshot([group]),now);
 assert.equal(expected.antigravity.windows[0].remaining,75);
 for(const bad of [null,42,'invalid',[],{}]){
  assert.deepEqual(parseUsageStatus(snapshot([bad,group]),now),expected);
  assert.deepEqual(parseUsageStatus(snapshot([group,bad]),now),expected);
 }
 const missing=parseUsageStatus(snapshot([null,42,'invalid',[]]),now);
 assert.equal(missing.antigravity.status,'unavailable');
 assert.deepEqual(missing.antigravity.windows,[]);
 assert.equal(missing.antigravity.observedAt,now-1000);
 assert.deepEqual(missing.codex,expected.codex);
 assert.deepEqual(missing.claude,expected.claude);
});

test('malformed optional legacy group metadata does not throw during quota ID construction',()=>{
 const updated=new Date(now-1000).toISOString();
 const raw={schema_version:1,agents:{antigravity:{available:true,updated_at:updated,group:{toString:null,valueOf:null},
  five_hour:{used_percent:25,resets_at:now+HOUR}}}};
 const out=parseUsageStatus(raw,now);
 assert.equal(out.antigravity.windows[0].remaining,75);
 assert.equal(out.antigravity.windows[0].group,undefined);
 assert.equal(out.antigravity.windows[0].id,'antigravity:undefined:5h');
});

test('windowOf rejects negative reset timestamps and parseAntigravity ignores malformed metadata safely',()=>{
 assert.equal(windowOf({id:'codex:300',label:'5h',used:10,reset:-1000,duration:300,at:now}),null);
 const reset=new Date(now+HOUR).toISOString();
 const bad={toString:null,valueOf:null};
 const goodBucket={window:'weekly',remainingFraction:.7,resetTime:reset};
 assert.deepEqual(parseAntigravity({quota:{'gemini-5h-extra':{remaining_fraction:.5,reset_in_seconds:600}}},now),[]);
 assert.equal(parseAntigravity({quota:true,groups:[{name:'Gemini Models',buckets:[goodBucket]}]},now).length,1);
 const parsed=parseAntigravity({groups:[
  {name:'',displayName:'Gemini Models',buckets:[goodBucket]},
  {name:bad,displayName:'Claude and GPT Models',buckets:[{window:bad,limitName:bad,remainingFraction:.5,resetTime:reset},goodBucket]},
  {name:['Gemini Models'],buckets:[goodBucket]},
 ]},now);
 assert.deepEqual(parsed.map(w=>[w.group,w.label,w.remaining]),[['Gemini Models','7d',70],['Claude and GPT Models','7d',70]]);
 const freshWin={id:'antigravity:Gemini Models:7d',group:'Gemini Models',label:'7d',durationMinutes:10080,used:20,remaining:80,observedAt:now,resetAt:now+HOUR};
 const [enriched]=enrichProviders([{id:'antigravity',status:'live',windows:[freshWin]}],{providers:[{id:'antigravity',primaryObservedAt:now-1000,windows:[]}]},[],now);
 assert.equal(enriched.status,'live');
 assert.equal(enriched.windows.length,1);
 const [ignoredFuture]=enrichProviders([{id:'antigravity',status:'live',windows:[freshWin]}],{providers:[{id:'antigravity',primaryObservedAt:now+120000,windows:[]}]},[],now);
 assert.equal(ignoredFuture.status,'live');
 assert.equal(ignoredFuture.windows.length,1);
});

test('Antigravity never borrows group identity or infers an explicit conflicting duration',()=>{
 const bucket={window:'5h',remainingFraction:.9,resetAt:now+HOUR};
 const parse=groups=>parseAntigravity({groups},now);
 for(const parent of [{name:['Claude and GPT Models']},{},{name:'Claude and GPT Models'}]){
  for(const key of ['group','modelGroup','model_group']){
   assert.equal(parse([{...parent,buckets:[{...bucket,[key]:'Gemini Models'}]}]).filter(w=>w.group==='Gemini Models').length,0);
  }
 }
 for(const duration of ['10080',0,-1,10080,{},null]){
  assert.deepEqual(parse([{name:'Gemini Models',buckets:[{...bucket,windowDurationMins:duration}]}]),[]);
 }
 assert.deepEqual(parse([{name:'Gemini Models',buckets:[{...bucket,windowDurationMins:300,windowMinutes:10080}]}]),[]);
 assert.deepEqual(parse([{name:'Gemini Models',buckets:[{...bucket,window:'one_hour'}]}]).filter(w=>w.durationMinutes===300),[]);
 assert.equal(parse([{name:'',displayName:'Gemini Models',buckets:[{...bucket,modelGroup:'Gemini',windowDurationMins:300}]}])[0].remaining,90);
 const legacy=parseAntigravity({quota:{'gemini-5h':{reset_in_seconds:{valueOf:null,toString:null},remaining_fraction:.9},'gemini-weekly':{reset_in_seconds:500000,remaining_fraction:.7}}},now);
 assert.deepEqual(legacy.map(w=>[w.label,w.remaining]),[['7d',70]]);
});
