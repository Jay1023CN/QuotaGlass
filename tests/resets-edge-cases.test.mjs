import test from 'node:test';
import assert from 'node:assert/strict';
import { HOUR } from '../src/core.mjs';
import { parseAnnouncement, detectEvents } from '../src/resets.mjs';

const now = Date.parse('2026-12-24T09:00:00Z');
const w = (id, minutes, remaining, resetIn, budgetToday = 1) => ({ id, durationMinutes: minutes, remaining, observedAt: now, resetAt: now + resetIn * HOUR, plan: { budgetToday } });
const provider = (id, windows, extra) => ({ id, status: 'live', windows, ...extra });
const earlier = p => ({ ...p, windows: p.windows.map(x => ({ ...x, observedAt: now - HOUR })) });
const iso = hours => new Date(now + hours * HOUR).toISOString();

test('an unusable credit count never replaces the stored card baseline', () => {
  // A prior, valid reading stores cards: 0 as the notification baseline.
  const seeded = detectEvents({
    providers: [earlier(provider('codex', [w('codex:10080', 10080, 20, 50)], { banked: { availableCount: 0 } }))],
    announcements: {}, now: now - HOUR,
  });
  assert.equal(seeded.baseline.codex.cards, 0);

  const unusable = [
    ['missing', {}],
    ['undefined', { availableCount: undefined }],
    ['null', { availableCount: null }],
    ['NaN', { availableCount: NaN }],
    ['negative', { availableCount: -1 }],
    ['string', { availableCount: '2' }],
  ];
  for (const [label, banked] of unusable) {
    // The weekly quota rises well before its own deadline, with a fresh window.
    const after = detectEvents({
      providers: [provider('codex', [w('codex:10080', 10080, 95, 50)], { banked })],
      announcements: {}, ...seeded, now,
    });
    assert.ok(Number.isInteger(after.baseline.codex.cards), label);
    assert.equal(after.baseline.codex.cards, 0, label);
    // An unusable count must not turn an early quota rise into a card refill.
    assert.deepEqual(after.events.map(e => e.kind), ['early'], label);
    assert.equal(after.events[0].provider, 'codex', label);
  }
});

test('padded and mixed-case announcement fields are normalised before eligibility', () => {
  const url = 'https://x.com/thsottiaux/status/123';
  // 4pm PST on the announcement's own day is exactly now + 15h.
  const text = 'We will reset usage at 4pm PST.';
  const announce = next => parseAnnouncement('codex', {
    data: { scheduled_reset: { scheduled_for: iso(15), announced_at: iso(-1), source: { url }, text, ...next } },
  }, null, now);

  const confirmed = announce({ reset_type: 'regular', status: ' Confirmed', scope: ' Global ' });
  assert.ok(confirmed.scheduled);
  assert.equal(confirmed.scheduled.precision, 'exact');
  assert.equal(confirmed.scheduled.global, true);
  assert.equal(confirmed.scheduled.scenarioEligible, true);

  const scheduled = announce({ reset_type: 'global', status: ' SCHEDULED ', eligible_plans: null, plans: '  All ' });
  assert.ok(scheduled.scheduled);
  assert.equal(scheduled.scheduled.precision, 'exact');
  assert.equal(scheduled.scheduled.global, true);
  assert.equal(scheduled.scheduled.scenarioEligible, true);

  // Trimming must not make a genuinely narrow audience look broad.
  const narrow = announce({ reset_type: 'regular', status: ' Confirmed', scope: '  Plus only ' });
  assert.ok(narrow.scheduled);
  assert.equal(narrow.scheduled.global, false);
  assert.equal(narrow.scheduled.scenarioEligible, false);
});

test('a provider without a usable windows array does not break a healthy sibling', () => {
  const seeded = detectEvents({
    providers: [
      earlier(provider('claude', [w('claude:seven_day', 10080, 40, 50)])),
      earlier(provider('gemini', [w('gemini:7d', 10080, 40, 50)])),
      earlier(provider('codex', [w('codex:10080', 10080, 20, 50)])),
    ],
    announcements: {}, now: now - HOUR,
  });
  assert.ok(seeded.baseline.gemini);
  assert.equal(seeded.baseline.codex.windows['codex:10080'].remaining, 20);

  const broken = [[undefined, null], [null, undefined], [undefined, undefined], [null, null]];
  for (const [claudeWindows, geminiWindows] of broken) {
    const label = `claude=${claudeWindows}, gemini=${geminiWindows}`;
    const providers = [
      { id: 'claude', status: 'live', windows: claudeWindows },
      { id: 'gemini', status: 'live', windows: geminiWindows },
      provider('codex', [w('codex:10080', 10080, 95, 50)]),
    ];
    let after;
    assert.doesNotThrow(() => { after = detectEvents({ providers, announcements: {}, ...seeded, now }); }, label);
    // The healthy sibling is still read, reported and stored.
    assert.equal(after.baseline.codex.windows['codex:10080'].remaining, 95, label);
    assert.equal(after.baseline.codex.windows['codex:10080'].resetAt, now + 50 * HOUR, label);
    assert.deepEqual(after.events.filter(e => e.provider === 'codex').map(e => e.kind), ['early'], label);
    // Gemini has no valid windows array, so its baseline cannot be kept.
    assert.equal(after.baseline.gemini, undefined, label);
    assert.ok(after.baseline.codex.windows['codex:10080'], label);
  }
});
