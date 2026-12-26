import { HOUR, epochMs } from './core.mjs';

const DAY = 24 * HOUR;

/** Small status pages that follow the official accounts. Only posts from the official hosts below count. */
const SOURCES = {
  codex: { url: 'https://codex-resets.com/api/v1/status', post: /^https:\/\/x\.com\/thsottiaux\/status\/\d+$/ },
  claude: { url: 'https://claude-reset.com/api/v1/status', post: /^https:\/\/(x\.com|([a-z]+\.)?(claude|anthropic)\.com)\// },
  antigravity: { url: 'https://antigravity-resets.com/api/v1/status', post: /^https:\/\/x\.com\/(_mohansolo|antigravity)\/status\/\d+$/i },
};

/** Both API shapes in one: what was posted last, a public credit still usable, and a reset announced for later. */
export function parseAnnouncement(id, body, previous = null, now = Date.now()) {
  const d = body?.data ?? body ?? {};
  const official = url => SOURCES[id].post.test(url ?? '');
  const last = d.latest_reset ?? d.latest;
  const at = epochMs(last?.announced_at ?? last?.timestamp);
  const url = last?.source?.url ?? last?.url;
  const latest = last && official(url) && at && at <= now
    ? {
        id: String(last.id ?? url),
        type: (last.reset_type ?? last.type) === 'banked' ? 'banked' : 'regular',
        at, url, expiresAt: epochMs(last.usable_until),
      }
    : null;

  // The account itself knows its Codex credits. Elsewhere a credit outlives the next plain reset.
  const card = id === 'codex' ? null
    : [latest?.type === 'banked' ? latest : null, previous?.card].find(c => c?.expiresAt > now) ?? null;

  const next = d.scheduled_reset ?? d.upcomingReset;
  const when = epochMs(next?.scheduled_for ?? next?.expectedBy ?? next?.scheduled_at ?? next?.expected_at);
  const said = epochMs(next?.announced_at ?? next?.observed_at ?? next?.announcedAt) ?? now;
  const link = next?.source?.url ?? next?.tweet_url ?? next?.url;
  // Only a dated, official and recent promise of a real reset is worth planning around.
  const scheduled = next && official(link) && (next.reset_type ?? next.type) !== 'banked' && next.status !== 'possible'
    && when > now && when < now + 7 * DAY && said <= now && said > now - 7 * DAY
    ? { at: when, url: link }
    : null;
  return { latest, card, scheduled };
}

const NEWS_PAUSE = 4 * 60_000;

/**
 * What the pages say, with the time they were asked. Refreshes that follow each other closely share one look.
 * `scheduled` is left undefined for a page that could not be read, unless its last promise still stands.
 */
export async function readAnnouncements(previous, askedAt = 0, now = Date.now()) {
  if (process.env.QUOTAGLASS_DISABLE_RESET_FEED === '1') return { announcements: {}, announcedAt: 0 };
  const kept = old => ({
    latest: old?.latest ?? null,
    card: old?.card?.expiresAt > now ? old.card : null,
    scheduled: old?.scheduled?.at > now ? old.scheduled : undefined,
  });
  const isRecent = askedAt <= now && now - askedAt < NEWS_PAUSE;
  const read = async ([id, { url }]) => {
    const old = previous?.[id];
    if (isRecent) {
      // Nobody withdrew anything: a page that promised no reset still promises none.
      return [id, { ...kept(old), ...(old?.scheduled === null ? { scheduled: null } : {}) }];
    }
    try {
      // The quota waits for this, so a slow page is left for the next time.
      const response = await fetch(url, { signal: AbortSignal.timeout(3000), redirect: 'error' });
      if (!response.ok) throw Error();
      return [id, parseAnnouncement(id, await response.json(), old, now)];
    } catch {
      return [id, kept(old)];
    }
  };
  return {
    announcements: Object.fromEntries(await Promise.all(Object.entries(SOURCES).map(read))),
    announcedAt: isRecent ? askedAt : now,
  };
}

const longest = windows => windows.reduce((a, b) => ((b.durationMinutes ?? 0) > (a?.durationMinutes ?? -1) ? b : a), null);
const budgetOf = w => w?.plan?.budgetToday ?? null;

/**
 * Compare the account's new reading with the last real one and say why the plan changed.
 * Only the account's own numbers count as a reset; an announcement alone is reported as just that.
 */
export function detectEvents({ providers, announcements, baseline, events = [], now = Date.now() }) {
  const next = structuredClone(baseline ?? {});
  const found = [];

  for (const p of providers) {
    const old = baseline?.[p.id];
    const current = (next[p.id] ??= { windows: {} });
    const { latest = null, card = null, scheduled } = announcements?.[p.id] ?? {};
    const add = (kind, extra = {}) => found.push({ id: `${p.id}:${kind}:${now}`, provider: p.id, kind, at: now, ...extra });
    const main = longest(p.windows);
    const live = p.status === 'live';
    const count = live && p.banked ? p.banked.availableCount : null;

    // Deadlines are rounded, and a reading may fall just before one.
    const onTime = before => before.resetAt <= now + 60000;
    const risen = live && old
      ? p.windows.filter(w => {
          const before = old.windows[w.id];
          if (!before || w.remaining - before.remaining < 5) return false;
          // A short window coming back on time is routine.
          return !onTime(before) || (w.durationMinutes ?? 0) > 1440;
        })
      : [];
    const w = longest(risen);

    if (w) {
      const before = old.windows[w.id];
      const announced = latest?.type === 'regular' && latest.at > now - 3 * DAY && old.explainedBy !== latest.id;
      let kind = 'early';
      if (onTime(before)) kind = 'natural';
      else if (count !== null && old.cards > count) kind = 'card';
      else if (announced) { kind = 'announced'; current.explainedBy = latest.id; }
      else if (card && old.usedCard !== card.id) { kind = 'card-likely'; current.usedCard = card.id; }
      add(kind, {
        durationMinutes: w.durationMinutes, from: before.remaining, to: w.remaining,
        budgetFrom: before.budget, budgetTo: budgetOf(w),
      });
      delete current.scheduled;
    } else if (old) {
      const budget = { budgetFrom: old.windows[main?.id]?.budget ?? null, budgetTo: budgetOf(main) };
      const justReset = events.some(e => e.provider === p.id && e.to != null && e.kind !== 'natural' && e.at > now - DAY / 2);
      if (count !== null && old.cards != null && count > old.cards) {
        add('card-added', { count, expiresAt: p.bankPlan?.expiresAt ?? null, ...budget });
      } else if (latest && old.seen !== undefined && latest.id !== old.seen && latest.at > now - 2 * DAY && !justReset) {
        add(latest.type === 'banked' ? 'card-announced' : 'announcement', { expiresAt: latest.expiresAt ?? null });
      } else if (scheduled && scheduled.at !== old.scheduled) {
        add('scheduled', { resetAt: scheduled.at, ...budget });
      } else if (old.scheduled && old.scheduled < now - HOUR / 2) {
        add('schedule-missed', { resetAt: old.scheduled, ...budget });
        delete current.scheduled;
      } else if (old.scheduled > now && scheduled === null) {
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
    if (scheduled) current.scheduled = scheduled.at;
  }

  return { baseline: next, events: [...events.filter(e => e.at > now - DAY), ...found].slice(-12) };
}
