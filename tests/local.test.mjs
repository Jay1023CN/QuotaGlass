import test from 'node:test';
import assert from 'node:assert/strict';
import {spawnSync} from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import {fileURLToPath} from 'node:url';
import {detectEvents} from '../src/resets.mjs';

test('a provider that cannot be asked is read from what its app saved on this computer', t => {
  const home = fs.mkdtempSync(path.join(os.tmpdir(), 'quotaglass-'));
  t.after(() => fs.rmSync(home, {recursive: true, force: true}));
  const now = Date.now(), reset = Math.floor(now / 1000) + 3600;
  const write = (file, value) => {
    fs.mkdirSync(path.dirname(path.join(home, file)), {recursive: true});
    fs.writeFileSync(path.join(home, file), JSON.stringify(value));
  };
  write(path.join('.codex/sessions', ...new Date(now).toISOString().slice(0, 10).split('-'), 'log.jsonl'), {
    type: 'event_msg', timestamp: new Date(now-1000).toISOString(),
    payload: {type: 'token_count', rate_limits: {limit_id: 'codex', primary: {window_minutes: 10080, used_percent: 42, resets_at: reset}}},
  });
  write(path.join('.codex/sessions', ...new Date(now).toISOString().slice(0, 10).split('-'), 'expired.jsonl'), {
    type: 'event_msg', timestamp: new Date(now).toISOString(),
    payload: {type:'token_count',rate_limits:{limit_id:'codex',primary:{window_minutes:300,used_percent:87,resets_at:now-1}}},
  });
  write('.claude/usage-status.json', {_received_at_ts: now / 1000, rate_limits: {five_hour: {used_percentage: 24, resets_at: reset}}});
  write('.usage/agy_quota_cache.json', {
    fetched_at: now / 1000, groups: [{name: 'Gemini Models', five_hour: {remaining_percent: 40, resets_at: reset}}],
  });
  const script = `import {readProviders} from ${JSON.stringify(new URL('../src/local.mjs', import.meta.url).href)};console.log(JSON.stringify(await readProviders()))`;
  const run = spawnSync(process.execPath, ['--input-type=module', '-e', script], {
    env: {HOME: home, USERPROFILE: home, QUOTAGLASS_DATA_DIR: home, QUOTAGLASS_DISABLE_CODEX_RPC: '1', PATH: ''}, encoding: 'utf8',
  });
  assert.equal(run.status, 0, run.stderr);
  const local = JSON.parse(run.stdout);
  assert.deepEqual(Object.values(local).map(p => [p.status, p.windows.map(w => w.remaining)]), [['live', [58]], ['live', [76]], ['live', [40]]]);
});

test('usage snapshot Antigravity countdown is read instead of hiding an older cache', t => {
  const home = fs.mkdtempSync(path.join(os.tmpdir(), 'quotaglass-'));
  t.after(() => fs.rmSync(home, {recursive: true, force: true}));
  const now = Date.now(), generated = Math.floor(now / 1000);
  const write = (file, value) => {
    fs.mkdirSync(path.dirname(path.join(home, file)), {recursive: true});
    fs.writeFileSync(path.join(home, file), JSON.stringify(value));
  };
  write('.usage/agy_quota_cache.json', {
    fetched_at: (now - 10 * 60000) / 1000, groups: [{name: 'Gemini Models', five_hour: {remaining_percent: 40, resets_at: generated + 3600}}],
  });
  write('.usage/quota_snapshot.json', {
    schema_version: 1, generated_at: new Date(generated * 1000).toISOString(),
    agents: {antigravity: {available: true, updated_at: new Date(now - 120000).toISOString(), age_seconds: 120,
      groups: [{name: 'GEMINI MODELS', five_hour: {used_percent: 23.7, resets_in_seconds: 4980}, seven_day: {used_percent: 53.9, resets_in_seconds: 222180}}]}},
  });
  const script = `import {readProviders} from ${JSON.stringify(new URL('../src/local.mjs', import.meta.url).href)};console.log(JSON.stringify((await readProviders(${now},[])).find(p=>p.id==='antigravity')))`;
  const run = spawnSync(process.execPath, ['--input-type=module', '-e', script], {
    env: {HOME: home, USERPROFILE: home, QUOTAGLASS_DATA_DIR: home, QUOTAGLASS_DISABLE_CODEX_RPC: '1', PATH: ''}, encoding: 'utf8',
  });
  assert.equal(run.status, 0, run.stderr);
  const anti = JSON.parse(run.stdout);
  assert.equal(anti.status, 'live');
  assert.equal(anti.primaryObservedAt, now - 120000);
  assert.deepEqual(anti.windows.map(w => [w.label, w.remaining, w.resetAt, w.observedAt]), [
    ['5h', 100 - 23.7, (generated + 4980) * 1000, now - 120000],
    ['7d', 100 - 53.9, (generated + 222180) * 1000, now - 120000],
  ]);
});

test('a refill seconds before its deadline is an ordinary one', () => {
  const now = Date.now();
  const events = (durationMinutes, resetAt) => detectEvents({
    now, announcements: {},
    providers: [{id: 'claude', status: 'live', windows: [{id: 'q', durationMinutes, remaining: 100, observedAt: now, resetAt: now + durationMinutes * 60000}]}],
    baseline: {claude: {windows: {q: {remaining: 0, resetAt}}}},
  }).events.map(e => e.kind);
  assert.deepEqual(events(300, now + 30000), []);
  assert.deepEqual(events(10080, now + 30000), ['natural']);
  assert.deepEqual(events(10080, now + 3600000), ['early']);
});

test('local refresh reads three providers with no network or child tools when the reset pages are off', t=>{
 const home=fs.mkdtempSync(path.join(os.tmpdir(),'local-quota-'));
 t.after(()=>fs.rmSync(home,{recursive:true,force:true}));
 const root=fileURLToPath(new URL('../',import.meta.url));
 const env={HOME:home,USERPROFILE:home,QUOTAGLASS_DATA_DIR:home,QUOTAGLASS_DISABLE_CODEX_RPC:'1',PATH:'',QUOTAGLASS_DISABLE_RESET_FEED:'1'};
 const run=(file,args=[],input='')=>{
  const result=spawnSync(process.execPath,[...args,path.join(root,'src',file)],{env,encoding:'utf8',input});
  assert.equal(result.status,0,result.stderr);
  return result.stdout;
 };
 const now=Date.now(),reset=Math.floor(now/1000)+3600;
 const dir=path.join(home,'.codex','sessions',...new Date(now).toISOString().slice(0,10).split('-'));
 fs.mkdirSync(dir,{recursive:true});
 fs.writeFileSync(path.join(dir,'log.jsonl'),JSON.stringify({type:'event_msg',timestamp:new Date(now).toISOString(),
  payload:{type:'token_count',rate_limits:{limit_id:'codex',primary:{window_minutes:10080,used_percent:42,resets_at:reset}}}}));
 run('claude-status.mjs',[],JSON.stringify({rate_limits:{five_hour:{used_percentage:24,resets_at:reset}}}));
 const claude=path.join(home,'claude-status.json');
 const before=JSON.parse(fs.readFileSync(claude));
 before.observedAt-=20*60000;
 before.windows[0].observedAt=before.observedAt;
 fs.writeFileSync(claude,JSON.stringify(before));
 run('claude-status.mjs',[],JSON.stringify({rate_limits:{five_hour:{used_percentage:24,resets_at:reset}}}));
 assert.ok(JSON.parse(fs.readFileSync(claude)).windows[0].observedAt>=now);
 const agy=spawnSync(process.execPath,[path.join(root,'src/claude-status.mjs'),'--antigravity'],{env,input:JSON.stringify({
  private:'discard-me',quota:{'gemini-5h':{remaining_fraction:0.4,reset_in_seconds:1200},'3p-weekly':{remaining_fraction:0.7,reset_in_seconds:90000}}
 })});
 assert.equal(agy.status,0);
 assert.ok(!fs.readFileSync(path.join(home,'antigravity-status.json'),'utf8').includes('discard-me'));
 const block=path.join(home,'block.mjs');
 fs.writeFileSync(block,`import cp from 'node:child_process';import {syncBuiltinESMExports} from 'node:module';
  import http from 'node:http';import https from 'node:https';
  const block=()=>process.exit(99);globalThis.fetch=http.request=https.request=cp.spawn=cp.execFile=cp.exec=block;syncBuiltinESMExports();`);
 const refresh=()=>JSON.parse(run('refresh.mjs',['--import',block])).providers;
 const history=path.join(home,'history.json');
 const live=refresh();
 const saved=JSON.parse(fs.readFileSync(history));
 fs.writeFileSync(history,JSON.stringify([{...saved[0],observedAt:now-13*3600000},...saved]));
 refresh();
 assert.deepEqual(JSON.parse(fs.readFileSync(history)),saved);
 assert.deepEqual(live.map(p=>p.windows.map(w=>w.remaining)),[[58],[76],[40]]);
 fs.unlinkSync(path.join(home,'antigravity-status.json'));
 const old=refresh()[2];
 assert.equal(old.status,'stale');
 assert.equal(old.windows[0].observedAt,live[2].windows[0].observedAt);
});

test('Antigravity is asked on every refresh, once when several refresh at the same moment', async t=>{
 const {createServer}=await import('node:http');
 const {execFile}=await import('node:child_process');
 const {promisify}=await import('node:util');
 const home=fs.mkdtempSync(path.join(os.tmpdir(),'quota-hub-'));
 const env={HOME:home,USERPROFILE:home,QUOTAGLASS_DATA_DIR:home,QUOTAGLASS_DISABLE_CODEX_RPC:'1',PATH:''};
 const hub=path.join(home,'.gemini','antigravity','daemon');
 fs.mkdirSync(hub,{recursive:true});
 let calls=0,left=0.58,broken=false;
 const server=createServer((req,res)=>{
  calls++;
  assert.equal(req.method,'POST');
  assert.equal(req.url,'/exa.language_server_pb.LanguageServerService/RetrieveUserQuotaSummary');
  assert.equal(req.headers['x-codeium-csrf-token'],'fake-local-test');
  if(broken){
   res.writeHead(302,{Location:'/should-never-follow'});
   res.end();
   return;
  }
  res.end(JSON.stringify({response:{groups:[{displayName:'Gemini Models',buckets:[
   {window:'weekly',remainingFraction:left,resetTime:new Date(start+6*3600000).toISOString()},
   {window:'5h',remainingFraction:0.91,resetTime:new Date(start+3*3600000).toISOString()},
  ]}]}}));
 });
 t.after(()=>{server.close();fs.rmSync(home,{recursive:true,force:true});});
 await new Promise(resolve=>server.listen(0,'127.0.0.1',resolve));
 const start=Date.now(),minute=60000;
 const read=async m=>{
  const code='import {readProviders} from "./src/local.mjs";console.log(JSON.stringify(await readProviders('+(start+m*minute)+',[])))';
  const {stdout}=await promisify(execFile)(process.execPath,['--input-type=module','-e',code],{env,cwd:fileURLToPath(new URL('../',import.meta.url))});
  const providers=JSON.parse(stdout).filter(p=>p.id==='antigravity');
  assert.equal(providers.length,1);
  return providers[0];
 };
 assert.equal((await read(0)).status,'unavailable');
 fs.writeFileSync(path.join(hub,'hub_test.json'),JSON.stringify({pid:process.pid,subclientType:'hub',
  httpPort:server.address().port,csrfToken:'fake-local-test'}),{mode:0o600});
 // One that crashed left its file, with a number that is in use again.
 fs.writeFileSync(path.join(hub,'hub_old.json'),JSON.stringify({pid:process.pid,subclientType:'hub',httpPort:1,csrfToken:'old'}),{mode:0o600});
 const batch=await Promise.all(Array.from({length:6},()=>read(0)));
 const desktop=batch.find(p=>p.status==='live');
 assert.equal(calls,1);
 assert.equal(desktop.status,'live');
 assert.deepEqual(desktop.windows.map(w=>Math.round(w.remaining)),[58,91]);
 // Used in between: the next refresh, scheduled or asked for, shows it, also over a reading that is still fresh.
 left=0.5;
 assert.equal(Math.round((await read(0.05)).windows[0].remaining),58);
 assert.equal(calls,1);
 assert.equal((await read(0.1)).windows[0].remaining,50);
 assert.equal(calls,2);
 const cli=path.join(home,'antigravity-status.json');
 fs.writeFileSync(cli,JSON.stringify({windows:desktop.windows.map(w=>({...w,remaining:45,used:55,observedAt:start+minute}))}));
 left=0.4;
 assert.equal((await read(2)).windows[0].remaining,40);
 // Without an answer the newest reading stays, and is marked old after a quarter of an hour.
 broken=true;
 for(const [m,status] of [[7,'live'],[16.99,'live'],[17.1,'stale']]){
  const p=await read(m);
  assert.deepEqual([p.status,p.windows[0].remaining],[status,40]);
 }
 assert.equal(calls,6);
 assert.ok(!fs.readFileSync(path.join(home,'antigravity-desktop.json'),'utf8').includes('fake-local-test'));
});

test('newer valid readings survive fallback until the exact deadline', async ()=>{
 const {enrichProviders}=await import('../src/core.mjs');
 const now=Date.now();
 for(const id of ['codex','claude','antigravity'])for(const age of [1,60000,3600000])for(const until of [-1,0,1,60000]){
  const window={id:id==='antigravity'?'antigravity:Gemini Models:7d':id,...(id==='antigravity'?{group:'Gemini Models',durationMinutes:10080}:{}),label:'7d',used:25,remaining:75,observedAt:now-age,resetAt:now+until};
  const previous={providers:[{id,windows:[window]}]};
  const source={id,status:'live',windows:[{...window,used:90,remaining:10,observedAt:now-age-1,resetAt:now+60000}]};
  const [p]=enrichProviders([source],previous,[],now);
  assert.equal(p.windows[0].remaining,until>0?75:10);
  assert.equal(p.status,until>0||id==='antigravity'&&age>=15*60000?'stale':'live');
 }
});

test('Codex tails ignore partial lines and non-quota text', async t=>{
 const {recentCodexHistory}=await import('../src/adapters.mjs');
 const root=fs.mkdtempSync(path.join(os.tmpdir(),'quota-tail-'));
 t.after(()=>fs.rmSync(root,{recursive:true,force:true}));
 const now=Date.now(),dir=path.join(root,...new Date(now).toISOString().slice(0,10).split('-'));
 fs.mkdirSync(dir,{recursive:true});
 const event=(age,until)=>JSON.stringify({type:'event_msg',timestamp:new Date(now-age).toISOString(),
  payload:{type:'token_count',rate_limits:{limit_id:'codex',primary:{window_minutes:300,used_percent:24,resets_at:now+until}}}});
 const file=path.join(dir,'test.jsonl');
 for(const length of [0,100,512*1024,600*1024]){
  fs.writeFileSync(file,['文'.repeat(length),'"token_count" "rate_limits"',event(2000,60000),event(0,-1)].join('\n'));
  const recent=recentCodexHistory(now,root);
  assert.deepEqual(recent.map(w=>w.observedAt),[now-2000,now]);
 }
});

test('Codex tails reconcile duplicate slots within each token_count before building history', async t=>{
 const {recentCodexHistory}=await import('../src/adapters.mjs');
 const root=fs.mkdtempSync(path.join(os.tmpdir(),'quota-tail-pair-'));
 t.after(()=>fs.rmSync(root,{recursive:true,force:true}));
 const now=Date.now(),dir=path.join(root,...new Date(now).toISOString().slice(0,10).split('-'));
 fs.mkdirSync(dir,{recursive:true});
 const file=path.join(dir,'pair.jsonl');
 const slot=(used,until=60000,minutes=300)=>({window_minutes:minutes,used_percent:used,resets_at:now+until});
 const event=(primary,secondary,at=now)=>JSON.stringify({type:'event_msg',timestamp:new Date(at).toISOString(),
  payload:{type:'token_count',rate_limits:{limit_id:'codex',primary,secondary}}});
 const read=(...lines)=>{
  fs.writeFileSync(file,lines.join('\n'));
  return recentCodexHistory(now,root).map(w=>[w.observedAt,w.id,w.used]);
 };
 const one=[[now,'codex:300',25]];
 // Insert the literal after serialization so JSON.stringify cannot turn 300.0 into 300.
 const raw=(minutes,other)=>event(slot(99,60000,'DURATION'),other).replace('"DURATION"',minutes);
 assert.deepEqual(read(raw('300.0',slot(0))),[]);
 assert.deepEqual(read(raw('300.0')),[[now,'codex:300',99]]);
 for(const invalid of ['9007199254740992','300.5','0','-300','null','"300"']){
  assert.deepEqual(read(raw(invalid,slot(25))),one);
 }
 assert.deepEqual(read(raw('9007199254740991')),[[now,'codex:9007199254740991',99]]);
 for(const [a,b] of [[slot(0),slot(99)],[slot(25),slot(25,90000)]]){
  assert.deepEqual(read(event(a,b)),[]);
  assert.deepEqual(read(event(b,a)),[]);
 }
 assert.deepEqual(read(event(slot(25),slot(25))),one);
 for(const expired of [slot(99,-1),slot(99,0)]){
  assert.deepEqual(read(event(expired,slot(25))),one);
  assert.deepEqual(read(event(slot(25),expired)),one);
 }
 assert.deepEqual(read(event(slot(25),slot(99,-1,10080))),[...one,[now,'codex:10080',99]]);
 assert.deepEqual(read(event(slot(10),slot(20,60000,10080),now-1000),event(slot(25),slot(25))),
  [[now-1000,'codex:300',10],[now-1000,'codex:10080',20],...one]);
});

test('malformed optional usage group does not prevent the refresh from publishing other quotas', t=>{
 const home=fs.mkdtempSync(path.join(os.tmpdir(),'quota-malformed-'));
 t.after(()=>fs.rmSync(home,{recursive:true,force:true}));
 const now=Date.now(),reset=Math.floor(now/1000)+3600;
 const file=path.join(home,'.usage','quota_snapshot.json');
 fs.mkdirSync(path.dirname(file),{recursive:true});
 fs.writeFileSync(file,JSON.stringify({schema_version:1,generated_at:new Date(now).toISOString(),agents:{
  codex:{available:true,updated_at:new Date(now).toISOString(),seven_day:{used_percent:40,resets_at:reset}},
  'claude-code':{available:true,updated_at:new Date(now).toISOString(),five_hour:{used_percent:20,resets_at:reset}},
  antigravity:{available:true,updated_at:new Date(now).toISOString(),groups:[null,{name:'Gemini Models',
   five_hour:{used_percent:25,resets_at:reset}},42,[]]}
 }}));
 const run=spawnSync(process.execPath,[fileURLToPath(new URL('../src/refresh.mjs',import.meta.url))],{
  env:{HOME:home,USERPROFILE:home,CODEX_HOME:path.join(home,'.codex'),QUOTAGLASS_DATA_DIR:home,
   QUOTAGLASS_DISABLE_CODEX_RPC:'1',QUOTAGLASS_DISABLE_RESET_FEED:'1',PATH:''},encoding:'utf8'
 });
 assert.equal(run.status,0,run.stderr);
 const state=JSON.parse(fs.readFileSync(path.join(home,'state.json'),'utf8'));
 assert.deepEqual(state.providers.map(p=>[p.id,p.status,p.windows.map(w=>w.remaining)]),
  [['codex','live',[60]],['claude','live',[80]],['antigravity','live',[75]]]);
});

test('malformed Antigravity labels cannot break refresh or borrow the other quota pool', t=>{
 const now=Date.now(),reset=Math.floor(now/1000)+3600;
 const five_hour={used_percent:25,resets_at:reset,updated_at:new Date(now-1000).toISOString()};
 const bad={toString:null,valueOf:null};
 const cases=[
  [[null,{name:bad,label:'Gemini Models',five_hour},
    {name:'Claude and GPT Models',label:'Gemini Models',five_hour:{...five_hour,used_percent:99}}],75],
  [[{name:['Gemini Models'],label:42,id:'Gemini Models',five_hour}],75],
  [[{name:'',label:'  ',id:'Gemini Models',five_hour}],75],
  [[{name:bad,label:[],id:42,five_hour},{name:['Gemini Models'],five_hour},
    {name:'Claude and GPT Models',label:'Gemini Models',five_hour}],null],
  [[{name:'Gemini Models',five_hour:{...five_hour,updated_at:bad}},
    {name:'Gemini Models',five_hour:{...five_hour,used_percent:bad}},
    {name:'Gemini Models',five_hour:{...five_hour,resets_at:bad}}],null]
 ];
 for(const [groups,remaining] of cases){
  const home=fs.mkdtempSync(path.join(os.tmpdir(),'quota-bad-label-'));
  t.after(()=>fs.rmSync(home,{recursive:true,force:true}));
  const file=path.join(home,'.usage','quota_snapshot.json');
  fs.mkdirSync(path.dirname(file),{recursive:true});
  fs.writeFileSync(file,JSON.stringify({schema_version:1,generated_at:new Date(now).toISOString(),agents:{
   codex:{available:true,updated_at:new Date(now).toISOString(),seven_day:{used_percent:40,resets_at:reset}},
   'claude-code':{available:true,updated_at:new Date(now).toISOString(),five_hour:{used_percent:20,resets_at:reset}},
   antigravity:{available:true,updated_at:new Date(now).toISOString(),groups}
  }}));
  const run=spawnSync(process.execPath,[fileURLToPath(new URL('../src/refresh.mjs',import.meta.url))],{
   env:{HOME:home,USERPROFILE:home,CODEX_HOME:path.join(home,'.codex'),QUOTAGLASS_DATA_DIR:home,
    QUOTAGLASS_DISABLE_CODEX_RPC:'1',QUOTAGLASS_DISABLE_RESET_FEED:'1',PATH:''},encoding:'utf8'
  });
  assert.equal(run.status,0,run.stderr);
  const state=JSON.parse(fs.readFileSync(path.join(home,'state.json'),'utf8'));
  assert.deepEqual(state.providers.map(p=>[p.id,p.status,p.windows.map(w=>w.remaining)]),
   [['codex','live',[60]],['claude','live',[80]],['antigravity',remaining===null?'unavailable':'live',remaining===null?[]:[remaining]]]);
 }
});

test('malformed agy_quota_cache metadata cannot break refresh or coerce Gemini pool', t=>{
 const home=fs.mkdtempSync(path.join(os.tmpdir(),'quota-agy-cache-'));
 t.after(()=>fs.rmSync(home,{recursive:true,force:true}));
 const now=Date.now(),reset=Math.floor(now/1000)+3600;
 const write=(file,value)=>{
  const p=path.join(home,file);fs.mkdirSync(path.dirname(p),{recursive:true});fs.writeFileSync(p,JSON.stringify(value));
 };
 write('.usage/quota_snapshot.json',{schema_version:1,generated_at:new Date(now).toISOString(),agents:{
  codex:{available:true,updated_at:new Date(now).toISOString(),seven_day:{used_percent:40,resets_at:reset}},
  'claude-code':{available:true,updated_at:new Date(now).toISOString(),five_hour:{used_percent:20,resets_at:reset}},
 }});
 write('.usage/agy_quota_cache.json',{
  fetched_at:now/1000,
  carried_groups:'not-an-array-Gemini Models',
  groups:[
   null,
   {name:{toString:null,valueOf:null},five_hour:{remaining_percent:50,resets_at:reset}},
   {name:['Gemini Models'],five_hour:{remaining_percent:10,resets_at:reset}},
   {name:'Gemini Models',unknown_periods:'session',five_hour:{remaining_percent:75,resets_at:reset}},
  ],
 });
 const run=spawnSync(process.execPath,[fileURLToPath(new URL('../src/refresh.mjs',import.meta.url))],{
  env:{HOME:home,USERPROFILE:home,CODEX_HOME:path.join(home,'.codex'),QUOTAGLASS_DATA_DIR:home,
   QUOTAGLASS_DISABLE_CODEX_RPC:'1',QUOTAGLASS_DISABLE_RESET_FEED:'1',PATH:''},encoding:'utf8'
 });
 assert.equal(run.status,0,run.stderr);
 const state=JSON.parse(fs.readFileSync(path.join(home,'state.json'),'utf8'));
 assert.deepEqual(state.providers.map(p=>[p.id,p.status,p.windows.map(w=>w.remaining)]),
  [['codex','live',[60]],['claude','live',[80]],['antigravity','unavailable',[]]]);
});

test('Antigravity desktop pause recovers from future clock skew and preserves concurrent cache updates', t=>{
 const home=fs.mkdtempSync(path.join(os.tmpdir(),'quota-agy-skew-'));
 t.after(()=>fs.rmSync(home,{recursive:true,force:true}));
 const now=Date.now(),reset=now+3600000;
 const desktopFile=path.join(home,'antigravity-desktop.json');
 fs.writeFileSync(desktopFile,JSON.stringify({attemptedAt:now+60000,observedAt:now-60000,windows:[]}));
 const code=`import fs from 'node:fs';
 import {readProviders} from ${JSON.stringify(new URL('../src/local.mjs',import.meta.url).href)};
 const now=${now},reset=${reset},file=${JSON.stringify(desktopFile)};
 let calls=0;
 const first=await readProviders(now,[],async()=>({attemptedAt:0,windows:[],bankedCount:null,bankedExpiries:[]}),async(_hub,mark)=>{
  calls++;
  if(!mark())return;
  return {response:{groups:[{displayName:'Gemini Models',buckets:[{window:'5h',remainingFraction:0.8,resetTime:new Date(reset).toISOString()}]}]}};
 });
 fs.writeFileSync(file,JSON.stringify({attemptedAt:now-10000,observedAt:now-10000,windows:[{id:'antigravity:Gemini Models:5h',group:'Gemini Models',label:'5h',durationMinutes:300,used:30,remaining:70,observedAt:now-10000,resetAt:reset}]}));
 const second=await readProviders(now+10000,[],async()=>({attemptedAt:0,windows:[],bankedCount:null,bankedExpiries:[]}),async(_hub,mark)=>{
  const newer=[{id:'antigravity:Gemini Models:5h',group:'Gemini Models',label:'5h',durationMinutes:300,used:15,remaining:85,observedAt:now+4000,resetAt:reset}];
  fs.writeFileSync(file,JSON.stringify({attemptedAt:now+4000,observedAt:now+4000,windows:newer}));
  if(!mark())return;
  return null;
 });
 const persisted=JSON.parse(fs.readFileSync(file,'utf8'));
 console.log(JSON.stringify({calls,first:first[2].windows[0]?.remaining,persisted:persisted.windows[0]?.remaining}));`;
 const run=spawnSync(process.execPath,['--input-type=module','-e',code],{
  env:{HOME:home,USERPROFILE:home,QUOTAGLASS_DATA_DIR:home,QUOTAGLASS_DISABLE_CODEX_RPC:'1',PATH:''},encoding:'utf8'
 });
 assert.equal(run.status,0,run.stderr);
 assert.deepEqual(JSON.parse(run.stdout),{calls:1,first:80,persisted:85});
});

test('claude-status recovers from missing/future observedAt, malformed cache, and BOM stdin', t=>{
 const home=fs.mkdtempSync(path.join(os.tmpdir(),'quota-claude-status-'));
 t.after(()=>fs.rmSync(home,{recursive:true,force:true}));
 const script=fileURLToPath(new URL('../src/claude-status.mjs',import.meta.url));
 const target=path.join(home,'claude-status.json');
 const now=Date.now(),reset=Math.floor(now/1000)+3600;
 const payload='\uFEFF'+JSON.stringify({rate_limits:{five_hour:{used_percentage:24,resets_at:reset}}});
 const run=()=>spawnSync(process.execPath,[script],{env:{HOME:home,USERPROFILE:home,QUOTAGLASS_DATA_DIR:home,PATH:''},encoding:'utf8',input:payload});
 fs.writeFileSync(target,JSON.stringify({windows:'corrupted'}));
 let res=run();
 assert.equal(res.status,0,res.stderr);
 assert.match(res.stdout,/5h 76% left/);
 let saved=JSON.parse(fs.readFileSync(target,'utf8'));
 assert.equal(saved.windows[0].remaining,76);
 fs.writeFileSync(target,JSON.stringify({windows:saved.windows}));
 res=run();
 assert.equal(res.status,0,res.stderr);
 saved=JSON.parse(fs.readFileSync(target,'utf8'));
 assert.ok(Number.isFinite(saved.observedAt)&&saved.observedAt>=now);
 fs.writeFileSync(target,JSON.stringify({observedAt:now+600000,windows:saved.windows}));
 res=run();
 assert.equal(res.status,0,res.stderr);
 saved=JSON.parse(fs.readFileSync(target,'utf8'));
 assert.ok(saved.observedAt<=Date.now()+1000);
});

test('Claude refresh ignores malformed cached windows before comparing source timestamps', t=>{
 const home=fs.mkdtempSync(path.join(os.tmpdir(),'quota-claude-refresh-'));
 t.after(()=>fs.rmSync(home,{recursive:true,force:true}));
 const now=Date.now(),reset=now+3600000;
 const write=(name,value)=>fs.writeFileSync(path.join(home,name),JSON.stringify(value));
 const refresh=()=>{
  const env={HOME:home,USERPROFILE:home,CLAUDE_CONFIG_DIR:home,QUOTAGLASS_DATA_DIR:home,
   QUOTAGLASS_DISABLE_CODEX_RPC:'1',QUOTAGLASS_DISABLE_RESET_FEED:'1',PATH:''};
  const run=spawnSync(process.execPath,[fileURLToPath(new URL('../src/refresh.mjs',import.meta.url))],{env,encoding:'utf8'});
  assert.equal(run.status,0,run.stderr);
  const claude=JSON.parse(run.stdout).providers.find(p=>p.id==='claude');
  return [claude.status,claude.windows.map(w=>[w.label,w.remaining])];
 };
 write('usage-status.json',{_received_at_ts:(now-5000)/1000,rate_limits:{five_hour:{used_percentage:35,resets_at:reset/1000}}});
 const short={id:'claude:five_hour',label:'5h',durationMinutes:300,observedAt:now,resetAt:reset,used:0,remaining:100};
 const week={...short,id:'claude:seven_day',label:'7d',durationMinutes:10080,used:100,remaining:0};
 const bad={...short,used:'0'};
 write('claude-status.json',{windows:[bad]});
 assert.deepEqual(refresh(),['live',[['5h',65]]]);
 // A previous refresh may have already copied a bad reading to state.json.
 write('state.json',{providers:[{id:'claude',windows:[bad]}]});
 write('claude-status.json',{windows:[{...short,remaining:50}]});
 assert.deepEqual(refresh(),['live',[['5h',65]]]);
 write('claude-status.json',{windows:[{...short,resetAt:{toString:null}},week]});
 assert.deepEqual(refresh(),['live',[['7d',0]]]);
 write('claude-status.json',{windows:[short,week]});
 assert.deepEqual(refresh(),['live',[['5h',100],['7d',0]]]);
 fs.unlinkSync(path.join(home,'usage-status.json'));
 write('state.json',{providers:[{id:'claude',windows:'corrupted'}]});
 write('claude-status.json',{windows:[null,{...week,observedAt:String(now)}]});
 assert.deepEqual(refresh(),['unavailable',[]]);
});

test('late Antigravity desktop response cannot overwrite or display a superseded attempt and future orphan lock recovers', t=>{
 const home=fs.mkdtempSync(path.join(os.tmpdir(),'quota-agy-late-'));
 t.after(()=>fs.rmSync(home,{recursive:true,force:true}));
 const now=Date.now();
 const file=path.join(home,'antigravity-desktop.json');
 const code=`import fs from 'node:fs';
 import {readProviders} from ${JSON.stringify(new URL('../src/local.mjs',import.meta.url).href)};
 const now=${now},file=${JSON.stringify(file)};
 const raw=remainingFraction=>({response:{groups:[{name:'Gemini Models',buckets:[{window:'5h',remainingFraction,resetAt:now+3600000}]}]}});
 const account=async()=>({windows:[]});
 fs.writeFileSync(file+'.lock','');
 fs.utimesSync(file+'.lock',(now+60000)/1000,(now+60000)/1000);
 let entered=false;
 const first=await readProviders(now,[],account,async(_hub,mark)=>{
  if(!mark())return;
  entered=true;
  const next=await readProviders(now+6000,[],account,async(_hub,mark)=>{
   if(!mark())throw Error('second attempt was unexpectedly blocked');
   return raw(.85);
  });
  if(next[2].windows[0]?.remaining!==85)throw Error('new reading missing');
  return raw(.5);
 });
 const disk=JSON.parse(fs.readFileSync(file,'utf8'));
 console.log(JSON.stringify({entered,disk:disk.windows[0]?.remaining,at:disk.observedAt,view:first[2].windows[0]?.remaining}));`;
 const run=spawnSync(process.execPath,['--input-type=module','-e',code],{
  env:{HOME:home,USERPROFILE:home,QUOTAGLASS_DATA_DIR:home,QUOTAGLASS_DISABLE_CODEX_RPC:'1',PATH:''},encoding:'utf8'
 });
 assert.equal(run.status,0,run.stderr);
 assert.deepEqual(JSON.parse(run.stdout),{entered:true,disk:85,at:now+6000,view:85});
});

test('claude-status rewrites malformed fresh individual windows and preserves good input', t=>{
 const home=fs.mkdtempSync(path.join(os.tmpdir(),'quota-fresh-malformed-'));
 t.after(()=>fs.rmSync(home,{recursive:true,force:true}));
 const script=fileURLToPath(new URL('../src/claude-status.mjs',import.meta.url));
 const target=path.join(home,'claude-status.json');
 const now=Date.now(),reset=Math.floor(now/1000)+3600;
 const good={id:'claude:five_hour',label:'5h',used:24,remaining:76,resetAt:reset*1000,observedAt:now,durationMinutes:300};
 const payload=JSON.stringify({rate_limits:{five_hour:{used_percentage:24,resets_at:reset}}});
 for(const bad of [{...good,resetAt:{valueOf:null,toString:null}},{...good,label:undefined},{...good,remaining:50},{...good,observedAt:now+600000},null]){
  fs.writeFileSync(target,JSON.stringify({observedAt:now,windows:[bad]}));
  const run=spawnSync(process.execPath,[script],{env:{HOME:home,USERPROFILE:home,QUOTAGLASS_DATA_DIR:home,PATH:''},encoding:'utf8',input:payload});
  assert.equal(run.status,0,run.stderr);
  assert.match(run.stdout,/5h 76% left/);
  const saved=JSON.parse(fs.readFileSync(target,'utf8')).windows[0];
  assert.equal(saved.remaining,76);assert.equal(saved.label,'5h');assert.equal(saved.resetAt,reset*1000);
  assert.ok(saved.observedAt<=Date.now());
 }
});

test('malformed individual Antigravity cache flags fail closed independently, not for valid missing or empty flags',t=>{
 const home=fs.mkdtempSync(path.join(os.tmpdir(),'quota-agy-flags-'));
 t.after(()=>fs.rmSync(home,{recursive:true,force:true}));
 const now=Date.now(),file=path.join(home,'.usage','agy_quota_cache.json');
 fs.mkdirSync(path.dirname(file),{recursive:true});
 const code=`import {readProviders} from ${JSON.stringify(new URL('../src/local.mjs',import.meta.url).href)};
 const now=${now};const p=(await readProviders(now,[],async()=>({windows:[]}),async()=>null))[2];
 console.log(JSON.stringify([p.status,p.windows.map(w=>w.remaining)]));`;
 const run=raw=>{
  fs.writeFileSync(file,JSON.stringify(raw));
  const r=spawnSync(process.execPath,['--input-type=module','-e',code],{env:{HOME:home,USERPROFILE:home,QUOTAGLASS_DATA_DIR:home,PATH:''},encoding:'utf8'});
  assert.equal(r.status,0,r.stderr);return JSON.parse(r.stdout);
 };
 const group={name:'Gemini Models',five_hour:{remaining_percent:75,resets_at:now+3600000}};
 const raw={fetched_at:now,groups:[group]};
 for(const invalid of ['session',true,{},[1],null]){
  assert.deepEqual(run({...raw,carried_groups:invalid}),['unavailable',[]]);
  assert.deepEqual(run({...raw,groups:[{...group,unknown_periods:invalid}]}),['unavailable',[]]);
 }
 assert.deepEqual(run(raw),['live',[75]]);
 assert.deepEqual(run({...raw,carried_groups:[],groups:[{...group,unknown_periods:[]}]}),['live',[75]]);
});

test('fractional future mtime or a live owner never evicts an active desktop cache lock',t=>{
 const home=fs.mkdtempSync(path.join(os.tmpdir(),'quota-agy-live-lock-'));
 t.after(()=>fs.rmSync(home,{recursive:true,force:true}));
 const code=`import fs from 'node:fs';
 import {readProviders} from ${JSON.stringify(new URL('../src/local.mjs',import.meta.url).href)};
 const now=Date.now(),file=${JSON.stringify(path.join(home,'antigravity-desktop.json'))};
 Date.now=()=>now;
 const account=async()=>({windows:[]});let marked=0;
 const read=()=>readProviders(now,[],account,async(_hub,mark)=>{if(mark())marked++;return null;});
 fs.writeFileSync(file+'.lock','');
 fs.utimesSync(file+'.lock',(now+.5)/1000,(now+.5)/1000);
 await read();const fractionalExists=fs.existsSync(file+'.lock');
 fs.writeFileSync(file+'.lock',String(process.pid));
 fs.utimesSync(file+'.lock',(now+60000)/1000,(now+60000)/1000);
 await read();const activeExists=fs.existsSync(file+'.lock');
 fs.writeFileSync(file+'.lock','');
 fs.utimesSync(file+'.lock',(now+60000)/1000,(now+60000)/1000);
 await read();const orphanExists=fs.existsSync(file+'.lock');
 console.log(JSON.stringify({marked,fractionalExists,activeExists,orphanExists}));`;
 const r=spawnSync(process.execPath,['--input-type=module','-e',code],{env:{HOME:home,USERPROFILE:home,QUOTAGLASS_DATA_DIR:home,PATH:''},encoding:'utf8'});
 assert.equal(r.status,0,r.stderr);
 assert.deepEqual(JSON.parse(r.stdout),{marked:1,fractionalExists:true,activeExists:true,orphanExists:false});
});
