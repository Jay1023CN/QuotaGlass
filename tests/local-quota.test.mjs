import test from 'node:test';
import assert from 'node:assert/strict';
import {spawnSync} from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import {fileURLToPath} from 'node:url';
import {detectEvents, readAnnouncements} from '../src/resets.mjs';

test('local refresh reads three providers with no network or child tools', t=>{
 const home=fs.mkdtempSync(path.join(os.tmpdir(),'local-quota-'));
 t.after(()=>fs.rmSync(home,{recursive:true,force:true}));
 const root=fileURLToPath(new URL('../',import.meta.url));
 const env={HOME:home,USERPROFILE:home,QUOTAGLASS_DATA_DIR:home,PATH:''};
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
 const agy=spawnSync(process.execPath,[path.join(root,'src/claude-status.mjs'),'--antigravity'],{env,input:JSON.stringify({
  private:'discard-me',quota:{'gemini-5h':{remaining_fraction:0.4,reset_in_seconds:1200},'3p-weekly':{remaining_fraction:0.7,reset_in_seconds:90000}}
 })});
 assert.equal(agy.status,0);
 assert.ok(!fs.readFileSync(path.join(home,'antigravity-status.json'),'utf8').includes('discard-me'));
 const block=path.join(home,'block.mjs');
 fs.writeFileSync(block,`import cp from 'node:child_process';import {syncBuiltinESMExports} from 'node:module';
  const block=()=>process.exit(99);globalThis.fetch=cp.spawn=cp.execFile=cp.exec=block;syncBuiltinESMExports();`);
 const refresh=()=>JSON.parse(run('refresh.mjs',['--import',block])).providers;
 const live=refresh();
 assert.deepEqual(live.map(p=>p.windows.map(w=>w.remaining)),[[58],[76],[40,70]]);
 fs.unlinkSync(path.join(home,'antigravity-status.json'));
 const old=refresh()[2];
 assert.equal(old.status,'stale');
 assert.equal(old.windows[0].observedAt,live[2].windows[0].observedAt);
});

test('routine and nearly due resets cannot borrow a previous announcement',()=>{
 const now=Date.now(),latest={type:'regular',id:'old',at:now-60000};
 const announcements=readAnnouncements({claude:{latest}},now);
 assert.equal(announcements.claude.latest,null);
 const events=(durationMinutes,resetAt)=>{
  const windows=[{id:'q',durationMinutes,remaining:100,resetAt:now+durationMinutes*60000,observedAt:now}];
  const baseline={claude:{seen:'old',windows:{q:{remaining:0,resetAt}}}};
  return detectEvents({providers:[{id:'claude',status:'live',windows}],baseline,announcements:{claude:{latest}},now}).events;
 };
 for(const t of [now-600000,now,now+30000]){
  assert.deepEqual(events(300,t),[]);
  assert.equal(events(10080,t)[0].kind,'natural');
 }
 assert.equal(events(10080,now+3600000)[0].kind,'early');
});
