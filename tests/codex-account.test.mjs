import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import {PassThrough} from 'node:stream';
import {spawn,spawnSync} from 'node:child_process';
import {parseCodex} from '../src/adapters.mjs';
import {accountQuota,accountBanked,askCodexQuota,desktopCandidates,readCodexAccount} from '../src/codex.mjs';

const MIN=60_000,now=1_798_000_000_000;
const window=(n,used,at=now)=>({windowDurationMins:n,usedPercent:used,resetsAt:(at+10*MIN)/1000});
test('manual Codex imports reject malformed durations without losing a valid sibling',()=>{
 const read=(primary,secondary)=>parseCodex({rateLimits:{primary,secondary}},now).map(w=>[w.id,w.remaining]);
 const valid=window(300,25);
 for(const n of [-300,0,0.5,'300',false,{},[],2**53]){
  const bad=window(n,0);
  assert.deepEqual(read(bad),[]);
  assert.deepEqual(read(valid,bad),[['codex:300',75]]);
  assert.deepEqual(read(bad,valid),[['codex:300',75]]);
 }
 assert.deepEqual(read({usedPercent:25,resetsAt:valid.resetsAt},window(null,10)),[['codex:primary',75],['codex:secondary',90]]);
 assert.deepEqual(read(window(60,25)),[['codex:60',75]]);
});

test('manual Codex imports respect pool ownership and reconcile each duration once',()=>{
 const primary=window(300,0);
 const read=raw=>parseCodex(raw,now).map(w=>[w.id,w.remaining]);
 assert.deepEqual(read({rateLimits:{limitId:'other',primary}}),[]);
 assert.deepEqual(read({rateLimitsByLimitId:{other:{primary}},rateLimits:{primary}}),[]);
 assert.deepEqual(read({rateLimitsByLimitId:{codex:{limitId:'other',primary}}}),[]);
 assert.deepEqual(read({rateLimits:{primary}}),[['codex:300',100]]);
 assert.deepEqual(read({rateLimits:{primary,secondary:primary}}),[['codex:300',100]]);
 assert.deepEqual(read({rateLimits:{primary,secondary:window(300,99)}}),[]);
 assert.deepEqual(read({rateLimits:{primary,secondary:window(300,0,now+MIN)}}),[]);
 assert.deepEqual(read({rateLimitsByLimitId:{codex:{primary,secondary:window(10080,40)}}}),
  [['codex:300',100],['codex:10080',60]]);
});
const reply=(used,at=now)=>({accountId:'private-test-only',ordinaryUsageAllowed:true,
 rateLimitsByLimitId:{codex:{limitId:'codex',primary:window(10080,used,at),secondary:null},
  other:{limitId:'other',primary:window(300,0,at)}},
 rateLimitResetCredits:{availableCount:1,credits:[{status:'available',resetType:'codexRateLimits',expiresAt:(at+20*MIN)/1000,private:'discard'}]}});
const fixture=t=>{
 const dir=fs.mkdtempSync(path.join(os.tmpdir(),'quotaglass-account-'));
 t.after(()=>fs.rmSync(dir,{recursive:true,force:true}));
 return {dir,file:path.join(dir,'codex-account-quota.json')};
};

test('manual import drops expired slots before resolving conflicts and keeps the original observation',t=>{
 const {dir}=fixture(t);
 const code=`import {readProviders} from ${JSON.stringify(new URL('../src/local.mjs',import.meta.url).href)};
 import fs from 'node:fs';
 const now=${now}, observedAt=now-120000;
 const slot=(usedPercent,reset)=>({usedPercent,windowDurationMins:300,resetsAt:reset/1000});
 const read=async(primary,secondary)=>{
  fs.writeFileSync('codex-status.json',JSON.stringify({observedAt,rateLimits:{limitId:'codex',primary,secondary}}));
  const [p]=await readProviders(now,[],async()=>null,async()=>null);
  return [p.status,p.windows.map(w=>[w.remaining,w.observedAt])];
 };
 const live=slot(25,now+60000),expired=slot(99,now-60000);
 console.log(JSON.stringify([await read(live,expired),await read(expired,live),
  await read(live,slot(99,now)),await read(live,slot(99,now+1000))]));`;
 const run=spawnSync(process.execPath,['--input-type=module','-e',code],{cwd:dir,
  env:{HOME:dir,USERPROFILE:dir,QUOTAGLASS_DATA_DIR:dir,PATH:''},encoding:'utf8'});
 assert.equal(run.status,0,run.stderr);
 const kept=['live',[[75,now-2*MIN]]];
 assert.deepEqual(JSON.parse(run.stdout),[kept,kept,kept,['unavailable',[]]]);
});

test('account reply selects explicit Codex quota, not other pools or invented windows',()=>{
 const result=accountQuota(reply(1),now);
 assert.deepEqual(result.windows.map(w=>[w.durationMinutes,w.remaining,w.observedAt]),[[10080,99,now]]);
 assert.deepEqual(accountBanked(result),{availableCount:1,details:[{expiresAt:now+20*MIN}]});
 assert.ok(!JSON.stringify(result).includes('private-test-only'));
 assert.equal(accountQuota(reply(101),now),null);
 assert.equal(accountQuota(reply(1,now-11*MIN),now),null);
 assert.equal(accountQuota({rateLimitsByLimitId:{other:{}},rateLimits:{primary:window(300,0)}},now),null);
 assert.equal(accountQuota({rateLimits:{limitId:'other',primary:window(300,0)}},now),null);
 assert.equal(accountQuota({rateLimits:{primary:window(60,0)}},now),null);
 assert.equal(accountQuota({rateLimits:{primary:{...window(300,0),resetsAt:null}}},now),null);
 assert.equal(accountQuota({rateLimits:{primary:{...window(300,0),resetsAt:now+367*1440*MIN}}},now),null);
 assert.equal(accountQuota({rateLimits:{primary:window(300,5),secondary:window(300,6)}},now),null);
 assert.deepEqual(accountQuota({rateLimits:{primary:window(300,5),secondary:window(300,5)}},now).windows.map(w=>w.durationMinutes),[300]);
 assert.equal(accountQuota({rateLimits:{primary:window(10080,5)}},now).windows[0].remaining,95);
});

test('a cached account cannot reintroduce conflicting balances during the read cooldown',async t=>{
 const {file}=fixture(t);
 const saved=accountQuota(reply(1),now);
 saved.windows.push({...saved.windows[0],used:99,remaining:1});
 fs.writeFileSync(file,JSON.stringify(saved));
 const cached=await readCodexAccount(now+1,0,{file,enabled:true,discover:async()=>assert.fail('unexpected lookup')});
 assert.deepEqual(cached.windows,[]);
});

test('read cache throttles repeated clicks, serializes attempts, preserves old time or expires it on failures',async t=>{
 const {file}=fixture(t);let queries=0,discoveries=0,failed=false;
 const options={file,enabled:true,discover:async()=>{discoveries++;return '/official/test';},query:async()=>{
  queries++;return failed?null:reply(1,now);
 }};
 const first=await readCodexAccount(now,0,options);
 assert.equal(first.windows[0].remaining,99);
 assert.equal(first.windows[0].observedAt,now);
 assert.equal(JSON.parse(fs.readFileSync(file,'utf8')).attemptedAt,now);
 assert.ok(!fs.readFileSync(file,'utf8').includes('private-test-only'));
 assert.equal((await readCodexAccount(now+1,0,options)).windows[0].observedAt,now);
 assert.deepEqual([queries,discoveries],[1,1]);
 failed=true;
 const after=await readCodexAccount(now+MIN,0,options);
 assert.equal(after.windows[0].observedAt,now);
 assert.equal(after.attemptedAt,now+MIN);
 assert.equal((await readCodexAccount(now+MIN+1,0,options)).windows[0].observedAt,now);
 assert.equal(queries,2);
 // New genuine local telemetry avoids launching the app-server at all.
 await readCodexAccount(now+2*MIN,now+2*MIN,options);
 assert.equal(queries,2);
 const expired=await readCodexAccount(now+11*MIN,0,options);
 assert.deepEqual(expired.windows,[]);
 assert.equal(queries,3);
 // Explicitly disabled means not even reusing the desktop cache.
 assert.deepEqual((await readCodexAccount(now,0,{...options,enabled:false})).windows,[]);
 assert.equal(queries,3);
 const without=await readCodexAccount(now+12*MIN,0,{...options,discover:async()=>null});
 assert.deepEqual(without.windows,[]);
 assert.equal(queries,3);
});

test('parallel refreshes claim one attempt before asking the official app',async t=>{
 const {file}=fixture(t);let calls=0;
 let release;const gate=new Promise(resolve=>{release=resolve});
 const options={file,enabled:true,discover:async()=>'/official/test',query:async()=>{calls++;await gate;return reply(2);}};
 const batch=Array.from({length:8},()=>readCodexAccount(now,0,options));
 await new Promise(resolve=>setTimeout(resolve,10));
 assert.equal(calls,1);release();
 const results=await Promise.all(batch);
 assert.ok(results.some(x=>x.windows[0]?.remaining===98));
 assert.equal((await readCodexAccount(now+1,0,options)).windows[0].remaining,98);
 assert.equal(calls,1);
});

test('quota replies survive arbitrary byte boundaries including split UTF-8',async()=>{
 const result={...reply(1),label:'额度'};
 const bytes=Buffer.from('{"id":1,"result":{}}\n'+JSON.stringify({id:2,result})+'\n');
 for(const size of [1,7,64,bytes.length]){
  const start=()=>{
   const child=new PassThrough();
   child.stdout=new PassThrough();child.stdin=new PassThrough();child.kill=()=>child.destroy();
   queueMicrotask(()=>{for(let i=0;i<bytes.length;i+=size)child.stdout.write(bytes.subarray(i,i+size));});
   return child;
  };
  assert.deepEqual(await askCodexQuota('/ignored','.',{start}),result);
 }
});

test('the stdio contract sends only initialize, initialized and account/rateLimits/read; fails closed',async t=>{
 const {dir}=fixture(t);
 const code=`import readline from 'node:readline';
 const mode=process.argv[1],rl=readline.createInterface({input:process.stdin});let phase=0;
 for await(const line of rl){const m=JSON.parse(line);phase++;
  if(phase===1&&m.method==='initialize'&&m.id===1){if(mode==='timeout')continue;if(mode==='large'){process.stdout.write('x'.repeat(1024*1024+1));continue;}console.log(JSON.stringify({id:1,result:{}}));}
  else if(phase===2&&m.method==='initialized'&&m.id===undefined){}
  else if(phase===3&&m.method==='account/rateLimits/read'&&m.id===2){
   const message=mode==='error'?{id:2,error:{code:-1}}:{id:2,result:${JSON.stringify(reply(1))}};
   console.log(JSON.stringify(message));
  }else{console.log(JSON.stringify({id:2,error:{code:-99}}));}
 }`;
 const run=(mode,timeout=1500)=>askCodexQuota('/ignored',dir,{timeout,start:(_file,args,opts)=>{
  assert.deepEqual(args,['app-server','--listen','stdio://']);
  return spawn(process.execPath,['--input-type=module','-e',code,mode],opts);
 }});
 const answer=await run('ok');assert.equal(accountQuota(answer,now).windows[0].remaining,99);
 assert.equal(await run('error'),null);
 assert.equal(await run('large'),null);
 const started=Date.now();assert.equal(await run('timeout',50),null);assert.ok(Date.now()-started<1000);
});

test('only known signed application bundle locations are considered, never PATH',()=>{
 const paths=desktopCandidates('/Users/test');
 assert.equal(paths.length,4);
 assert.ok(paths.some(x=>x.cli==='/Applications/ChatGPT.app/Contents/Resources/codex-cli/CodexCLI.app/Contents/MacOS/codex'));
 assert.ok(paths.every(x=>x.app.startsWith('/Applications/')||x.app.startsWith('/Users/test/Applications/')));
 assert.ok(paths.every(x=>x.cli.endsWith('/codex')));
});

test('provider selection uses the new live account; newer logs and Claude/Antigravity remain authoritative',t=>{
 const {dir}=fixture(t);
 const json=(name,value)=>fs.writeFileSync(path.join(dir,name),JSON.stringify(value));
 json('claude-status.json',{windows:[{id:'claude:seven_day',label:'7d',durationMinutes:10080,used:5,remaining:95,observedAt:now-1000,resetAt:now+MIN}]});
 json('antigravity-status.json',{windows:[{id:'antigravity:Gemini Models:7d',group:'Gemini Models',label:'7d',durationMinutes:10080,used:10,remaining:90,observedAt:now-1000,resetAt:now+MIN}]});
 const source=accountQuota(reply(1),now);
 const code=`import {readProviders} from ${JSON.stringify(new URL('../src/local.mjs',import.meta.url).href)};
 const now=${now},rpc=${JSON.stringify(source)};
 const log=at=>[{id:'codex:10080',label:'7d',durationMinutes:10080,used:0,remaining:100,observedAt:at,resetAt:now+60000}];
 const read=async(at,answer)=>await readProviders(now,log(at),async(_,local)=>{if(local!==at)throw Error('local observation lost');return answer;});
 console.log(JSON.stringify([await read(now-37*60000,rpc),await read(now,rpc),await read(now-37*60000,{...rpc,windows:[{...rpc.windows[0],observedAt:now-40*60000}]})]));`;
 const run=spawnSync(process.execPath,['--input-type=module','-e',code],{env:{HOME:dir,USERPROFILE:dir,QUOTAGLASS_DATA_DIR:dir,QUOTAGLASS_DISABLE_CODEX_RPC:'1',PATH:''},encoding:'utf8'});
 assert.equal(run.status,0,run.stderr);
 const [live,log,old]=JSON.parse(run.stdout);
 assert.deepEqual(live.map(p=>[p.status,p.windows.map(w=>w.remaining)]),[['live',[99]],['live',[95]],['live',[90]]]);
 assert.equal(live[0].banked.availableCount,1);
 assert.equal(log[0].windows[0].remaining,100);assert.equal(log[0].banked,undefined);
 assert.equal(old[0].status,'stale');assert.equal(old[0].windows[0].remaining,100);
 for(const p of [log,old])assert.deepEqual(p.slice(1),live.slice(1));
});
