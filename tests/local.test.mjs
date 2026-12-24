import test from 'node:test';
import assert from 'node:assert/strict';
import {spawnSync} from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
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
    type: 'event_msg', timestamp: new Date(now).toISOString(),
    payload: {type: 'token_count', rate_limits: {limit_id: 'codex', primary: {window_minutes: 10080, used_percent: 42, resets_at: reset}}},
  });
  write('.claude/usage-status.json', {_received_at_ts: now / 1000, rate_limits: {five_hour: {used_percentage: 24, resets_at: reset}}});
  write('.usage/agy_quota_cache.json', {
    fetched_at: now / 1000, groups: [{name: 'Gemini Models', five_hour: {remaining_percent: 40, resets_at: reset}}],
  });
  const script = `import {readLocal} from ${JSON.stringify(new URL('../src/local.mjs', import.meta.url).href)};console.log(JSON.stringify(readLocal()))`;
  const run = spawnSync(process.execPath, ['--input-type=module', '-e', script], {
    env: {HOME: home, USERPROFILE: home, QUOTAGLASS_DATA_DIR: home, PATH: ''}, encoding: 'utf8',
  });
  assert.equal(run.status, 0, run.stderr);
  const local = JSON.parse(run.stdout);
  assert.deepEqual(Object.values(local).map(p => [p.status, p.windows.map(w => w.remaining)]), [['live', [58]], ['live', [76]], ['live', [40]]]);
});

test('a refill seconds before its deadline is an ordinary one', () => {
  const now = Date.now();
  const events = (durationMinutes, resetAt) => detectEvents({
    now, announcements: {},
    providers: [{id: 'claude', status: 'live', windows: [{id: 'q', durationMinutes, remaining: 100, resetAt: now + durationMinutes * 60000}]}],
    baseline: {claude: {windows: {q: {remaining: 0, resetAt}}}},
  }).events.map(e => e.kind);
  assert.deepEqual(events(300, now + 30000), []);
  assert.deepEqual(events(10080, now + 30000), ['natural']);
  assert.deepEqual(events(10080, now + 3600000), ['early']);
});
