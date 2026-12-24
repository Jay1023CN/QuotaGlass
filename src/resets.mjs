import { HOUR, epochMs } from './core.mjs';

const FEED = 'https://claude-resets.com/api/resets';
const FEED_PROVIDERS = { claude: 'claude', gemini: 'antigravity' };
const DAY = 24 * HOUR;

/** Public Claude and Antigravity announcements. Codex comes from codex-resets.com in core.mjs. */
export function parseAnnouncements(body, now = Date.now()) {
  const out = {};
  for (const [key, id] of Object.entries(FEED_PROVIDERS)) {
    const resets = (body?.providers?.[key]?.events ?? [])
      .filter(e => e.kind === 'reset' && !e.resetCoverage && /^https:\/\//.test(e.url ?? ''))
      .map(e => ({
        id: String(e.id),
        type: e.resetType === 'banked' ? 'banked' : 'regular',
        at: epochMs(e.date),
        expiresAt: epochMs(e.usableUntil),
        url: e.url,
      }))
      .filter(e => e.at && e.at <= now)
      .sort((a, b) => b.at - a.at);
    if (!resets.length) continue;
    const card = resets.find(e => e.type === 'banked' && e.expiresAt > now) ?? null;
    out[id] = { latest: resets[0], card };
  }
  return out;
}

/** The feed changes rarely, so one copy serves for half an hour. */
export async function readAnnouncements(cached, now = Date.now()) {
  if (process.env.QUOTAGLASS_DISABLE_RESET_FEED === '1') return null;
  if (cached && now - cached.checkedAt < HOUR / 2) return cached;
  try {
    const response = await fetch(FEED, { signal: AbortSignal.timeout(5000), redirect: 'error' });
    if (!response.ok) throw Error();
    return { ...parseAnnouncements(await response.json(), now), checkedAt: now };
  } catch {
    return cached ?? null;
  }
}

const longest = windows => windows.reduce((a, b) => ((b.durationMinutes ?? 0) > (a?.durationMinutes ?? -1) ? b : a), null);
const budgetOf = w => w?.plan?.budgetToday ?? null;

/**
 * Compare the account's new reading with the last real one and say why the plan changed.
 * Only the account's own numbers count as a reset; an announcement alone is reported as just that.
 * `scheduled` is null when no reset is planned, and undefined when the feed could not be read.
 */
export function detectEvents({ providers, announcements, scheduled, baseline, events = [], now = Date.now() }) {
  const next = structuredClone(baseline ?? {});
  const found = [];

  for (const p of providers) {
    const old = baseline?.[p.id];
    const current = (next[p.id] ??= { windows: {} });
    const { latest = null, card = null } = announcements?.[p.id] ?? {};
    const add = (kind, extra = {}) => found.push({ id: `${p.id}:${kind}:${now}`, provider: p.id, kind, at: now, ...extra });
    const main = longest(p.windows);
    const live = p.status === 'live';
    const count = live && p.banked ? p.banked.availableCount : null;

    const risen = live && old
      ? p.windows.filter(w => {
          const before = old.windows[w.id];
          if (!before || w.remaining - before.remaining < 5) return false;
          // A short window coming back on time is routine.
          return before.resetAt > now || (w.durationMinutes ?? 0) > 1440;
        })
      : [];
    const w = longest(risen);

    if (w) {
      const before = old.windows[w.id];
      const announced = latest?.type === 'regular' && latest.at > now - 3 * DAY && old.explainedBy !== latest.id;
      let kind = 'early';
      if (before.resetAt <= now) kind = 'natural';
      else if (count !== null && old.cards > count) kind = 'card';
      else if (announced) { kind = 'announced'; current.explainedBy = latest.id; }
      else if (card && old.usedCard !== card.id) { kind = 'card-likely'; current.usedCard = card.id; }
      add(kind, {
        durationMinutes: w.durationMinutes, from: before.remaining, to: w.remaining,
        budgetFrom: before.budget, budgetTo: budgetOf(w),
      });
      if (p.id === 'codex') delete current.scheduled;
    } else if (old) {
      const budget = { budgetFrom: old.windows[main?.id]?.budget ?? null, budgetTo: budgetOf(main) };
      const justReset = events.some(e => e.provider === p.id && e.to != null && e.kind !== 'natural' && e.at > now - DAY / 2);
      if (count !== null && old.cards != null && count > old.cards) {
        add('card-added', { count, expiresAt: p.bankPlan?.expiresAt ?? null, ...budget });
      } else if (latest && old.seen !== undefined && latest.id !== old.seen && latest.at > now - 2 * DAY && !justReset) {
        add(latest.type === 'banked' ? 'card-announced' : 'announcement', { expiresAt: latest.expiresAt ?? null });
      } else if (p.id === 'codex' && scheduled && scheduled.at !== old.scheduled) {
        add('scheduled', { resetAt: scheduled.at, ...budget });
      } else if (p.id === 'codex' && old.scheduled && old.scheduled < now - HOUR / 2) {
        add('schedule-missed', { resetAt: old.scheduled, ...budget });
        delete current.scheduled;
      } else if (p.id === 'codex' && old.scheduled > now && scheduled === null) {
        add('schedule-cancelled', { resetAt: old.scheduled, ...budget });
        delete current.scheduled;
      }

      if (live) {
        const crossed = (x, limit) => x.remaining <= limit && old.windows[x.id]?.remaining > limit;
        const empty = longest(p.windows.filter(x => crossed(x, 0)));
        const low = longest(p.windows.filter(x => x.remaining > 0 && crossed(x, 10)));
        const x = empty ?? low;
        if (x) add(empty ? 'empty' : 'low', { durationMinutes: x.durationMinutes, left: x.remaining, resetAt: x.resetAt, runsOutAt: x.plan?.eta < x.resetAt ? x.plan.eta : null });
      }
    }

    // One reminder in the last half day of a credit, whether the account holds it or it was only announced.
    const held = p.bankPlan?.expiresAt ?? null;
    const expiresAt = held ?? (card && current.usedCard !== card.id ? card.expiresAt : null);
    if (expiresAt > now && expiresAt - now <= DAY / 2 && current.remindedOf !== expiresAt) {
      add(held ? 'card-expiring' : 'public-card-expiring', { expiresAt });
      current.remindedOf = expiresAt;
    }

    if (live) {
      for (const x of p.windows) current.windows[x.id] = { remaining: x.remaining, resetAt: x.resetAt, budget: budgetOf(x) };
      if (count !== null) current.cards = count;
    }
    if (latest) current.seen = latest.id;
    else if (announcements && current.seen === undefined) current.seen = null;
    if (p.id === 'codex' && scheduled) current.scheduled = scheduled.at;
  }

  return { baseline: next, events: [...events.filter(e => e.at > now - DAY), ...found].slice(-12) };
}
