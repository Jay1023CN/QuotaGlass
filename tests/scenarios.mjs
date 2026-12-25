// Every situation the panel can be in, made with the real planning rules.
// node tests/scenarios.mjs <folder> [iso time]  then  QuotaGlass --state <folder>/<name>.json
import fs from 'node:fs';
import path from 'node:path';
import { providerPlan, bankedPlan, HOUR } from '../src/core.mjs';
import { detectEvents } from '../src/resets.mjs';

const [folder, time] = process.argv.slice(2);
const now = time ? Date.parse(time) : Date.now();
const names = { codex: 'Codex', claude: 'Claude Code', antigravity: 'Antigravity' };
const win = (id, minutes, remaining, hours, extra) => ({
  id, label: minutes === 300 ? '5h' : '7d', durationMinutes: minutes, used: 100 - remaining, remaining,
  resetAt: now + hours * HOUR, observedAt: now, ...extra,
});
const codex = (remaining, hours = 59.5) => [win('c7', 10080, remaining, hours)];
const pair = (five, week, fiveHours = 3.1, weekHours = 56) => [win('5h', 300, five, fiveHours), win('7d', 10080, week, weekHours)];
const ordinary = { codex: { windows: codex(38) }, claude: { windows: pair(78, 49) }, antigravity: { windows: pair(82, 61, 4.4, 90) } };

function providers(state, at, scheduled = {}) {
  return Object.keys(names).map(id => {
    const { windows, status = 'live', burn, cards, expires, card } = { ...ordinary[id], ...state?.[id] };
    const history = burn ? [4, 2, 1].map(h => ({ ...windows[0], used: windows[0].used - h * burn, observedAt: now - h * HOUR })) : [];
    const banked = cards == null ? undefined : { availableCount: cards, details: expires ? [{ expiresAt: expires }] : [] };
    const bankPlan = banked ? bankedPlan(windows.find(w => w.durationMinutes === 10080), banked, history, at) : null;
    return { id, name: names[id], status, banked, windows: providerPlan(windows, history, at), bankPlan, publicCard: card ? { expiresAt: card } : null, scheduledReset: scheduled[id] ?? null };
  });
}

function scenario(name, provider, { before, after, scheduled, wasScheduled, seen, announcement, quiet, failure, age = 0 } = {}) {
  const feed = (post, at) => (provider ? { [provider]: { latest: post, card: null, scheduled: at ? { at } : null } } : {});
  const old = { id: 'old', type: 'regular', at: now - 200 * HOUR };
  const { baseline } = detectEvents({ providers: providers(before, now), announcements: feed(seen ?? old), now: now - HOUR });
  if (wasScheduled) baseline[provider].scheduled = wasScheduled;
  const current = providers(after, now, { [provider]: scheduled });
  const { events } = quiet ? { events: [] } : detectEvents({ providers: current, announcements: feed(announcement ?? old, scheduled), baseline, now });
  return { name, provider, failure, updatedAt: now - age, providers: current, events };
}

const posted = (type, extra) => ({ id: 'new', type, at: now - HOUR / 2, ...extra });
const expires = now + 43.75 * HOUR, planned = now + 15.5 * HOUR;

export const scenarios = [
  scenario('平时', null, { quiet: true }),
  scenario('展开明细', 'claude', { quiet: true }),
  scenario('够用到重置', 'codex', { after: { codex: { windows: codex(38), burn: 0.55 } }, quiet: true }),
  scenario('快用完了', 'codex', { before: { codex: { windows: codex(14) } }, after: { codex: { windows: codex(8), burn: 3 } } }),
  scenario('5 小时用光', 'claude', { before: { claude: { windows: pair(6, 33, 1.6) } }, after: { claude: { windows: pair(0, 31, 1.6) } } }),
  scenario('每周到点重置', 'claude', { before: { claude: { windows: pair(60, 12, 3, -0.1) } }, after: { claude: { windows: pair(99, 100, 5, 168) } } }),
  scenario('Tibo 突然全局重置', 'codex', { before: { codex: { windows: codex(22) } }, after: { codex: { windows: codex(100, 168) } }, announcement: posted('regular') }),
  scenario('Tibo 预告未来重置', 'codex', { scheduled: planned }),
  scenario('Claude 预告重置', 'claude', { scheduled: planned }),
  scenario('Antigravity 预告重置', 'antigravity', { scheduled: now + 26 * HOUR }),
  scenario('预告取消了', 'codex', { wasScheduled: planned }),
  scenario('预告到点没兑现', 'codex', { wasScheduled: now - HOUR }),
  scenario('只有公告，账户没变', 'codex', { announcement: posted('regular') }),
  scenario('Codex 发来重置券', 'codex', { before: { codex: { cards: 0 } }, after: { codex: { cards: 1, expires } } }),
  scenario('有券，又有官方预告', 'codex', { after: { codex: { cards: 1, expires } }, scheduled: planned, quiet: true }),
  scenario('重置券快到期', 'codex', { before: { codex: { cards: 1, expires: now + 30 * HOUR } }, after: { codex: { cards: 1, expires: now + 9 * HOUR } } }),
  scenario('用掉一张重置券', 'codex', { before: { codex: { windows: codex(6), cards: 1, expires } }, after: { codex: { windows: codex(100, 168), cards: 0 } } }),
  scenario('Claude 官方发重置券', 'claude', { after: { claude: { card: now + 21.5 * HOUR } }, announcement: posted('banked', { expiresAt: now + 21.5 * HOUR }) }),
  scenario('Antigravity 官方重置', 'antigravity', { before: { antigravity: { windows: pair(40, 18, 2, 90) } }, after: { antigravity: { windows: pair(100, 100, 5, 168) } }, announcement: posted('regular') }),
  scenario('提前恢复，原因不明', 'claude', { before: { claude: { windows: pair(60, 20) } }, after: { claude: { windows: pair(100, 100, 5, 168) } } }),
  scenario('两个独立额度池', 'antigravity', {
    after: { antigravity: { windows: [win('g5', 300, 90, 4, { group: 'Gemini' }), win('g7', 10080, 63, 110, { group: 'Gemini' }), win('t7', 10080, 40, 110, { group: 'Claude 和 GPT' })] } }, quiet: true,
  }),
  scenario('数据没更新', 'claude', { after: { claude: { status: 'stale' } }, quiet: true, age: 2.2 * HOUR }),
  scenario('还没连接', 'claude', { after: { claude: { windows: [], status: 'unavailable' } }, quiet: true }),
  scenario('到点了，等账户确认', 'codex', { after: { codex: { windows: codex(12, -0.05), status: 'stale' } }, quiet: true }),
  scenario('更新失败', null, { quiet: true, failure: '更新失败，右键面板可以重新刷新' }),
  scenario('三家都满格', null, { quiet: true, after: { codex: { windows: codex(100, 168) }, claude: { windows: pair(100, 100, 5, 168) }, antigravity: { windows: pair(100, 100, 5, 168) } } }),
];

if (folder) {
  fs.mkdirSync(folder, { recursive: true });
  for (const s of scenarios) fs.writeFileSync(path.join(folder, s.name + '.json'), JSON.stringify(s));
}
