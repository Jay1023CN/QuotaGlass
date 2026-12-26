import test from 'node:test';
import assert from 'node:assert/strict';
import { HOUR } from '../src/core.mjs';
import { parseAnnouncement, detectEvents } from '../src/resets.mjs';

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
  const planned = at => detectEvents({ providers: [p], announcements: { codex: { scheduled: { at } } }, ...start(p), now: now - HOUR });
  const after = (at, scheduled) => detectEvents({ providers: [p], announcements: { codex: { scheduled } }, ...planned(at), now }).events.map(e => e.kind);
  assert.deepEqual(after(now + HOUR, null), ['scheduled', 'schedule-cancelled']);
  assert.deepEqual(after(now + HOUR, undefined), ['scheduled']);
  assert.deepEqual(after(now - 0.6 * HOUR, null), ['scheduled', 'schedule-missed']);
});

test('every status page gives its latest reset, usable credit and promised reset', () => {
  const iso = hours => new Date(now + hours * HOUR).toISOString();
  const claude = (latest, scheduled = null, previous = null) =>
    parseAnnouncement('claude', { data: { latest_reset: latest, scheduled_reset: scheduled } }, previous, now);
  const banked = { id: 'a', reset_type: 'banked', announced_at: iso(-50), usable_until: iso(20), source: { url: 'https://support.claude.com/en/articles/1' } };
  const first = claude(banked);
  assert.equal(first.card.id, 'a');
  const later = claude({ id: 'b', reset_type: 'full', announced_at: iso(-1), source: { url: 'https://x.com/ClaudeDevs/status/2' } }, {
    scheduled_for: iso(9), observed_at: iso(-1), reset_type: 'full', tweet_url: 'https://x.com/ClaudeDevs/status/3',
  }, first);
  assert.deepEqual([later.latest.id, later.latest.type, later.card.id, later.scheduled.at], ['b', 'regular', 'a', now + 9 * HOUR]);
  assert.equal(claude({ ...banked, source: { url: 'https://example.com/a' } }).latest, null);

  const post = { url: 'https://x.com/_mohansolo/status/4', announcedAt: iso(-1), expectedBy: iso(5) };
  const antigravity = extra => parseAnnouncement('antigravity', {
    latest: { id: 'x-4', timestamp: iso(-30), type: 'regular', url: post.url }, upcomingReset: { ...post, ...extra },
  }, null, now);
  assert.equal(antigravity().latest.id, 'x-4');
  assert.equal(antigravity().scheduled.at, now + 5 * HOUR);
  assert.equal(antigravity({ status: 'possible' }).scheduled, null);
  assert.equal(antigravity({ type: 'banked' }).scheduled, null);
});

test('the reset pages are asked once for refreshes that follow each other, and an unreadable one keeps its promise', async t => {
  const { readAnnouncements } = await import('../src/resets.mjs');
  const now = Date.now(), real = globalThis.fetch, asked = [];
  t.after(() => { globalThis.fetch = real; });
  const post = { id: 1, type: 'regular', announced_at: new Date(now - 60000).toISOString(), url: 'https://x.com/thsottiaux/status/1' };
  globalThis.fetch = async url => {
    asked.push(url);
    if (!url.includes('codex')) throw Error('offline');
    return { ok: true, json: async () => ({ latest: post }) };
  };
  const promise = { at: now + 3600000, url: 'https://x.com/antigravity/status/2' };
  const first = await readAnnouncements({ antigravity: { latest: null, card: null, scheduled: promise } }, undefined, now);
  assert.equal(asked.length, 3);
  assert.equal(first.announcedAt, now);
  assert.equal(first.announcements.codex.latest.id, '1');
  assert.deepEqual(first.announcements.antigravity.scheduled, promise);
  assert.equal(first.announcements.claude.scheduled, undefined);
  const second = await readAnnouncements(first.announcements, first.announcedAt, now + 8000);
  assert.deepEqual(second, first);
  assert.equal(asked.length, 3);
  assert.equal((await readAnnouncements(second.announcements, second.announcedAt, now + 300000)).announcedAt, now + 300000);
  assert.equal(asked.length, 6);
});
