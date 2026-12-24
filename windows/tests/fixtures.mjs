// Writes rules.json: random inputs with the answers the Mac version's rules give, for tests/rules.rs.
// TZ=UTC node windows/tests/fixtures.mjs
import fs from 'node:fs';
import { HOUR, bankedPlan, forecast, normalizedResetSignal } from '../../src/core.mjs';
import { detectEvents, parseAnnouncements } from '../../src/resets.mjs';
import { parseAntigravity, parseBanked, parseClaude, parseCodex } from '../../src/adapters.mjs';

let seed = 7;
const random = () => ((seed = (seed * 1103515245 + 12345) % 2147483648) / 2147483648);
const pick = list => list[Math.floor(random() * list.length)];
const int = (from, to) => Math.floor(from + random() * (to - from + 1));
const base = Date.parse('2026-12-24T00:00:00Z');
const slim = p => ({ state: p.state, deadline: p.deadline, conditional: !!p.conditional, eta: p.eta, budgetToday: p.budgetToday });
const quota = (id, minutes, remaining, resetAt, observedAt) =>
  ({ id, label: minutes === 300 ? '5h' : '7d', durationMinutes: minutes, used: 100 - remaining, remaining, resetAt, observedAt });

const forecasts = Array.from({ length: 120 }, () => {
  const now = base + int(0, 1440) * 60000;
  const used = pick([0, 100, int(1, 99), int(1, 99), int(1, 99)]);
  const window = quota('x', 10080, 100 - used, now + int(-1, 160) * HOUR, now - pick([0, 0, 0, 30, 200]) * 60000);
  let level = used;
  const history = Array.from({ length: int(0, 24) }, (_, i) => {
    level = Math.max(0, Math.min(100, level - pick([0, 0, 1, 2, 4, -9])));
    return quota('x', 10080, 100 - level, window.resetAt + pick([0, 0, 0, 0, 60000, 7 * 24 * HOUR]), now - (i + 1) * int(4, 20) * 60000);
  });
  const scheduled = pick([null, null, now + int(-3, 100) * HOUR]);
  const banked = { availableCount: int(0, 2), details: Array.from({ length: int(0, 2) }, () => ({ expiresAt: now + int(-5, 90) * HOUR })) };
  return {
    now, window, history, scheduled, banked, plan: slim(forecast(window, history, now, scheduled)),
    bank: bankedPlan(window, banked, history, now, scheduled),
  };
});

const post = (id, now) => ({ id, type: pick(['regular', 'banked']), at: now - int(0, 90) * HOUR, expiresAt: pick([null, now + int(1, 30) * HOUR]) });
const events = Array.from({ length: 40 }, () => {
  let now = base, baseline, earlier = [];
  const id = pick(['codex', 'codex', 'claude', 'antigravity']);
  const latest = [post('a', now), post('b', now)], card = { ...post('c', now), type: 'banked', expiresAt: now + int(1, 40) * HOUR };
  const planned = { at: now + int(1, 30) * HOUR };
  return Array.from({ length: 6 }, () => {
    now += pick([5, 60, 600]) * 60000;
    const status = pick(['live', 'live', 'live', 'stale']);
    const count = pick([null, 0, 1, 2]);
    const windows = [300, 10080].map(minutes => ({
      ...quota('w' + minutes, minutes, pick([0, 4, 9, 11, 40, 60, 100]), now + pick([-1, 0.05, 3, 50]) * HOUR, now),
      plan: { state: 'measuring', deadline: 0, conditional: false, eta: pick([null, now + int(1, 60) * HOUR]), budgetToday: int(0, 30) },
    }));
    const expiresAt = pick([null, base + 20 * HOUR]);
    const provider = {
      id, status, windows, banked: count === null ? undefined : { availableCount: count },
      bankPlan: count ? { count, expiresAt, advice: '', plannedAt: null } : null,
    };
    const announcements = pick([null, {}, { [id]: { latest: pick(latest), card: pick([null, card]) } }]);
    const scheduled = pick([undefined, null, planned]);
    const out = detectEvents({ providers: [provider], announcements, scheduled, baseline, events: earlier, now });
    const step = { now, provider, announcements, known: scheduled !== undefined, scheduled: scheduled?.at ?? null, baseline: out.baseline, events: out.events };
    ({ baseline, events: earlier } = out);
    return step;
  });
});

const now = base;
const source = { author: 'thsottiaux', url: 'https://x.com/thsottiaux/status/123' };
const signals = [
  {}, { data: { latest_reset: { reset_type: 'banked', announced_at: '2026-12-19T22:21:11.000Z', source } } },
  { data: { scheduled_reset: { scheduled_at: '2026-12-25T08:00:00+08:00', announced_at: '2026-12-23T10:00:00Z', source } } },
  { data: { scheduled_reset: { scheduled_at: '2026-12-25T08:00:00Z', source } }, meta: { generated_at: '2026-12-23T23:00:00Z' } },
  { data: { scheduled_reset: { scheduled_at: '2026-12-25T08:00:00Z', announced_at: '2026-12-23T10:00:00Z', source: { ...source, url: 'https://example.com/1' } } } },
  { data: { scheduled_reset: { scheduled_at: '2026-12-23T08:00:00Z', announced_at: '2026-12-23T10:00:00Z', source } } },
].map(body => {
  const { scheduled, latest } = normalizedResetSignal(body, now);
  return { body, scheduled, latest: latest && { id: latest.url, type: latest.type, at: latest.at, expiresAt: null } };
});
const reset = (id, date, extra) => ({ id, date, kind: 'reset', url: 'https://x.com/a/status/' + id, ...extra });
const feedBody = { providers: { claude: { events: [
  reset('1', '2026-12-21T19:45:12Z', { resetType: 'banked', usableUntil: '2026-12-25T07:59:00Z' }),
  reset('2', '2026-12-23T00:00:00Z', { resetCoverage: 'fable' }), reset('3', '2026-12-22T00:00:00Z'),
  { ...reset('4', '2026-12-23T01:00:00Z'), kind: 'policy' }, reset('5', '2026-12-30T00:00:00Z'),
] }, gemini: { events: [] } } };
const at = now / 1000;
const adapters = [
  ['codex', parseCodex, { rateLimits: { primary: { usedPercent: 62, windowDurationMins: 10080, resetsAt: at + 9000 }, secondary: null } }],
  ['codex', parseCodex, { rateLimitsByLimitId: { codex: { primary: { usedPercent: 1.5, windowDurationMins: 300, resetsAt: at + 9000 }, secondary: { usedPercent: 101, windowDurationMins: 10080, resetsAt: at } } } }],
  ['claude', parseClaude, { rate_limits: { five_hour: { used_percentage: 12, resets_at: at + 60 }, seven_day: { used_percentage: 24, resets_at: at + 600 } } }],
  ['antigravity', parseAntigravity, { command: { name: 'usage', data: { groups: [
    { name: 'Gemini models', buckets: [{ window: 'weekly', remaining_fraction: 0.75, reset_time: '2026-12-29T01:00:00Z' }, { window: 'five_hour', remaining_fraction: 0.5, reset_time: '2026-12-24T12:00:00Z' }] },
    { name: 'Claude and GPT models', buckets: [{ window: 'weekly', remaining_fraction: 0.25, reset_time: '2026-12-29T01:00:00Z' }] },
  ] } } }],
  ['antigravity', parseAntigravity, { result: JSON.stringify({ quotas: [{ modelGroup: ' G ', remainingPercent: 40, windowMinutes: 300, resetsAt: at + 60 }, { group: '', remainingPercent: 1 }] }) }],
  ['antigravity', parseAntigravity, { tokens: 100 }],
].map(([id, parse, body]) => ({ id, body, windows: parse(body, now) }));
const bankedBody = { rateLimitResetCredits: { availableCount: 2, credits: [{ id: 'secret', status: 'available', resetType: 'codexRateLimits', expiresAt: at + 44 }, { status: 'used', resetType: 'codexRateLimits', expiresAt: at }] } };

fs.writeFileSync(new URL('./rules.json', import.meta.url), JSON.stringify({
  forecasts, events, now, signals, feed: { body: feedBody, out: parseAnnouncements(feedBody, now) }, adapters,
  banked: { body: bankedBody, out: parseBanked(bankedBody) },
}));
