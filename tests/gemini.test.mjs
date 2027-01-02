import test from 'node:test';
import assert from 'node:assert/strict';
import {readGemini} from '../src/gemini.mjs';
import {dailyPace,enrichProviders} from '../src/core.mjs';
import {strategyAdvice} from '../src/advice.mjs';
import {detectEvents} from '../src/resets.mjs';

const min=60000, local=(y,m,d,h,n)=>new Date(y,m-1,d,h,n).getTime();
const now=local(2026,12,31,18,19);
const fixture=['更新时间：刚刚','当前用量','已使用 5%','重置时间：22:26','每周限额','已使用 1%','重置时间：1月3日22:26'];
const read=(lines=fixture,at=now,old)=>readGemini({mode:'read',lines:JSON.stringify(lines),old,now:at});
const mode=(mode,at,old)=>readGemini({mode,now:at,old});
test('official Mac Chinese usage page yields independent Gemini cycles, never credits or Antigravity',()=>{
 const p=read();
 assert.equal(p.id,'gemini'); assert.equal(p.status,'live');
 assert.deepEqual(p.windows.map(w=>[w.id,w.durationMinutes,w.remaining,w.resetAt,w.observedAt]),[
  ['gemini:5h',300,95,local(2026,12,31,22,26),now],
  ['gemini:7d',10080,99,local(2027,1,3,22,26),now]
 ]);
 assert.ok(p.windows.every(w=>!Object.hasOwn(w,'group')));
});
test('a corrected weekly balance within one Gemini minute resets the daily reserve once',()=>{
 const sample=(left,at,old)=>{
  const lines=fixture.slice();
  lines[5]='已使用 '+(100-left)+'%';
  const p=read(lines,at,old);
  assert.equal(p.status,'live');
  const week=p.windows.find(w=>w.id==='gemini:7d');
  const before=old?.windows.find(w=>w.id===week.id);
  week.dailyPace=dailyPace(week,before,[],at,null,true);
  return p;
 };
 const first=sample(40,now+5000);
 const same=sample(80,now+35000,first);
 const later=sample(80,now+min+5000,first);
 const weekly=p=>p.windows.find(w=>w.id==='gemini:7d');
 assert.equal(weekly(same).observedAt,weekly(first).observedAt);
 for(const p of [same,later]){
  assert.equal(weekly(p).dailyPace.anchorRemaining,80);
  assert.equal(weekly(p).dailyPace.targetReserve,60);
  const next=weekly(sample(79,now+2*min,p));
  assert.equal(next.remaining-next.dailyPace.targetReserve,19);
 }
});
test('relative time and identical repeated values never rebase an observation',()=>{
 let p=read();
 for(let i=1;i<26;i++){
  p=read(fixture,now+i*min,p);
  assert.equal(p.windows[0].observedAt,now);
  assert.equal(p.status,i<15?'live':'stale');
 }
 const aged=[...fixture]; aged[0]='更新时间：26 分钟前';
 p=read(aged,now+26*min,p);assert.equal(p.windows[0].observedAt,now);
 p=read(fixture,now+27*min,p);assert.equal(p.windows[0].observedAt,now+27*min);
 assert.equal(p.status,'live');
});
test('closed page retains original timestamps but no live claim; denial and malformed values cannot revive cache',()=>{
 const p=read();
 const closed=mode('closed',now+min,p);
 assert.equal(closed.status,'stale'); assert.equal(closed.windows[0].observedAt,now);
 for(const status of ['denied','malformed','off']){
  const result=mode(status,now+min,p);
  assert.equal(result.status,'unavailable');assert.equal(result.windows.length,0);
  assert.equal(enrichProviders([result],{providers:[p]},[],now+min)[0].windows.length,0);
  const restored=read(fixture,now+2*min,result);
  assert.equal(restored.windows.length,2);
  assert.equal(restored.windows[0].observedAt,now);
  assert.equal(read(fixture,local(2027,1,1,1,20),result).windows.length,1);
 }
 assert.equal(mode('closed',local(2027,1,3,22,26),p).windows.length,0);
});
test('expired five-hour window does not roll to an invented tomorrow while weekly stays stale',()=>{
 const p=read();
 const expired=read(fixture,local(2027,1,1,1,20),p);
 assert.equal(expired.windows.length,1); assert.equal(expired.windows[0].id,'gemini:7d');
 assert.equal(expired.windows[0].observedAt,now); assert.equal(expired.status,'stale');
});
test('parse time relative to actual observation and handle local midnight and year crossover',()=>{
 const lines=[...fixture]; lines[3]='重置时间：1:30';lines[6]='重置时间：1月1日1:30';
 const before=local(2026,12,31,23,55);
 let p=read(lines,before);
 assert.equal(p.windows[0].resetAt,local(2027,1,1,1,30));
 assert.equal(p.windows[1].resetAt,p.windows[0].resetAt);
 lines[0]='更新时间：80 分钟前';
 p=read(lines,local(2027,1,1,1,15));
 assert.equal(p.windows[0].observedAt,before);
 assert.equal(p.status,'stale');
});
test('ambiguous or impossible data, age and calendar values fail closed',()=>{
 for(const [index,bad] of [[0,'更新时间：未知'],[0,'更新时间：999999 天前'],[1,'计划点数'],[2,'已使用 101%'],[2,'已使用 -1%'],[3,'重置时间：29:26'],[3,'重置时间：12:00'],[4,'每月限额'],[5,'已使用 1000%'],[6,'重置时间：2月31日22:26'],[6,'重置时间：12月30日22:26'],[6,'重置时间：1月15日22:26']]){
  const lines=[...fixture];lines[index]=bad;
  assert.equal(read(lines).windows.length,0,bad);
 }
 for(const bad of [fixture.slice(0,6),[...fixture,'使用 AI 点数'],[...fixture.slice(0,3),'已使用 55%',...fixture.slice(3)]])
  assert.equal(read(bad).windows.length,0);
});
test('when trusted source changes, stale age cannot replace a newer observation',()=>{
 const old=read(), lines=[...fixture];
 lines[0]='更新时间：30 分钟前'; lines[2]='已使用 7%';
 const p=read(lines,now+min,old);
 assert.equal(p.status,'unavailable');assert.equal(p.windows.length,0);
});
test('two healthy windows required for Gemini strategy recommendations, no history-based refill after disable',()=>{
 const p=read(), codex={id:'codex',status:'live',windows:[{id:'codex:300',durationMinutes:300,remaining:0,observedAt:now,resetAt:now+min}]};
 assert.equal(strategyAdvice([codex,p],now)[0].suggestion.provider,'gemini');
 assert.equal(strategyAdvice([codex,{...p,windows:p.windows.slice(1)}],now)[0].suggestion,null);
 const initial=detectEvents({providers:[p],announcements:{},now});
 assert.ok(initial.baseline.gemini);
 const disabled=detectEvents({...initial,providers:[codex],announcements:{},now:now+min});
 assert.equal(disabled.baseline.gemini,undefined);
});
test('DST nonexistent or repeated local clock is rejected in zones that use it',()=>{
 if(new Date(2026,2,8,0).getTimezoneOffset()===300&&new Date(2026,2,8,12).getTimezoneOffset()===240){
  const spring=['更新时间：刚刚','当前用量','已使用 5%','重置时间：2:30','每周限额','已使用 1%','重置时间：3月9日22:26'];
  assert.equal(read(spring,local(2026,3,8,0,30)).windows.length,0);
  const fall=[...spring];fall[3]='重置时间：1:30';fall[6]='重置时间：11月2日22:26';
  assert.equal(read(fall,local(2026,11,1,0,30)).windows.length,0);
 }
});
