import test from 'node:test';
import assert from 'node:assert/strict';
import { HOUR } from '../src/core.mjs';
import { parseAnnouncements, detectEvents } from '../src/resets.mjs';

const now = Date.parse('2026-12-24T09:00:00Z');
const w = (id, minutes, remaining, resetIn, budgetToday = 1) => ({ id, durationMinutes: minutes, remaining, resetAt: now + resetIn * HOUR, plan: { budgetToday } });
const provider = (id, windows, extra) => ({ id, status: 'live', windows, ...extra });
const start = (p, announcements = {}) => detectEvents({ providers: [p], announcements, now: now - HOUR });
const kinds = (p, before, options = {}) => detectEvents({ providers: [p], announcements: {}, ...before, ...options, now }).events.map(e => e.kind);
const post = (id, type, hoursAgo, extra) => ({ latest: { id, type, at: now - hoursAgo * HOUR, ...extra }, card: null });

test('first reading and ordinary use stay quiet', () => {
  const before = start(provider('claude', [w('7d', 10080, 60, 50)]));
  assert.deepEqual(before.events, []);
  assert.deepEqual(kinds(provider('claude', [w('7d', 10080, 55, 50)]), before), []);
});

test('announced early reset carries the plan before and after', () => {
  const old = { antigravity: post('a', 'regular', 200) };
  const before = start(provider('antigravity', [w('7d', 10080, 22, 50, 4)]), old);
  const [event] = detectEvents({ providers: [provider('antigravity', [w('7d', 10080, 100, 168, 13)])], announcements: { antigravity: post('b', 'regular', 1) }, ...before, now }).events;
  assert.equal(event.kind, 'announced');
  assert.deepEqual([event.from, event.to, event.budgetFrom, event.budgetTo], [22, 100, 4, 13]);
});

test('scheduled short reset is quiet, scheduled weekly reset is not', () => {
  const short = start(provider('claude', [w('5h', 300, 10, -0.5)]));
  assert.deepEqual(kinds(provider('claude', [w('5h', 300, 100, 5)]), short), []);
  const weekly = start(provider('claude', [w('7d', 10080, 10, -0.5)]));
  assert.deepEqual(kinds(provider('claude', [w('7d', 10080, 100, 168)]), weekly), ['natural']);
});

test('reset credits: added, then used', () => {
  const at = (remaining, count) => provider('codex', [w('7d', 10080, remaining, 50)], { banked: { availableCount: count } });
  assert.deepEqual(kinds(at(20, 2), start(at(20, 1))), ['card-added']);
  assert.deepEqual(kinds(at(100, 0), start(at(20, 1))), ['card']);
});

test('an announcement alone is not a reset and is reported once', () => {
  const p = provider('codex', [w('7d', 10080, 20, 50)]);
  const announcements = { codex: post('b', 'regular', 1) };
  const seen = detectEvents({ providers: [p], announcements, ...start(p, { codex: post('a', 'regular', 200) }), now });
  assert.deepEqual(seen.events.map(e => e.kind), ['announcement']);
  assert.equal(detectEvents({ providers: [p], announcements, ...seen, now: now + HOUR }).events.length, 1);
});

test('running low, running out and an expiring credit are each said once', () => {
  const at = remaining => provider('codex', [w('7d', 10080, remaining, 50)], { bankPlan: { expiresAt: now + 6 * HOUR }, banked: { availableCount: 1 } });
  const first = detectEvents({ providers: [at(9)], announcements: {}, ...start(provider('codex', [w('7d', 10080, 20, 50)])), now });
  assert.deepEqual(first.events.map(e => e.kind), ['low', 'card-expiring']);
  assert.deepEqual(detectEvents({ providers: [at(0)], announcements: {}, ...first, now }).events.map(e => e.kind), ['low', 'card-expiring', 'empty']);
});

test('a planned reset that is withdrawn or never lands is reported, an unreadable feed is not', () => {
  const p = provider('codex', [w('7d', 10080, 20, 50)]);
  const planned = at => detectEvents({ providers: [p], announcements: {}, scheduled: { at }, ...start(p), now: now - HOUR });
  const after = (at, scheduled) => detectEvents({ providers: [p], announcements: {}, scheduled, ...planned(at), now }).events.map(e => e.kind);
  assert.deepEqual(after(now + HOUR, null), ['scheduled', 'schedule-cancelled']);
  assert.deepEqual(after(now + HOUR, undefined), ['scheduled']);
  assert.deepEqual(after(now - 0.6 * HOUR, null), ['scheduled', 'schedule-missed']);
});

test('feed keeps the latest reset and an unexpired card, and drops partial ones', () => {
  const event = (id, date, extra) => ({ id, date, kind: 'reset', url: 'https://x.com/a/status/' + id, ...extra });
  const out = parseAnnouncements({ providers: { claude: { events: [
    event('1', '2026-12-21T19:45:12Z', { resetType: 'banked', usableUntil: '2026-12-25T07:59:00Z' }),
    event('2', '2026-12-23T00:00:00Z', { resetCoverage: 'fable' }),
    event('3', '2026-12-22T00:00:00Z', {}),
  ] } } }, now);
  assert.equal(out.claude.latest.id, '3');
  assert.equal(out.claude.card.id, '1');
});
