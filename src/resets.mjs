import {geminiWindowId} from './antigravity-pool.mjs';
import { HOUR, epochMs } from './core.mjs';
import { freshQuota, planningRisk, depleting } from './advice.mjs';
import {announcementEpoch, scheduleTiming, withdrawn} from './reset-timing.mjs';

const DAY = 24 * HOUR;

/** Small status pages that follow the official accounts. Only posts from the official hosts below count. */
const SOURCES = {
  codex: { post: /^https:\/\/x\.com\/thsottiaux\/status\/\d+$/ },
  claude: { post: /^https:\/\/(x\.com|([a-z]+\.)?(claude|anthropic)\.com)\// },
  antigravity: { post: /^https:\/\/x\.com\/(_mohansolo|antigravity)\/status\/\d+$/i },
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
  const when = announcementEpoch(next?.scheduled_for ?? next?.expectedBy ?? next?.scheduled_at ?? next?.expected_at, epochMs);
  const rawSaid = announcementEpoch(next?.announced_at ?? next?.observed_at ?? next?.announcedAt, epochMs);
  const said = rawSaid ?? now;
  const timing = when == null ? {precision:'unknown',estimateAt:null} : scheduleTiming(id,next,last,announcementEpoch(last?.announced_at??last?.timestamp,epochMs)!=null?latest:null,when,said,now);
  if(rawSaid == null) timing.estimateAt=null;
  const link = next?.source?.url ?? next?.tweet_url ?? next?.url;
  // Only a dated, official and recent promise of a real reset is worth planning around.
  const inactive = ['possible','cancelled','canceled','withdrawn','revoked','aborted'].includes(String(next?.status??'').trim().toLowerCase()) || withdrawn(next);
  const scheduled = next && official(link) && (next.reset_type ?? next.type) !== 'banked' && !inactive
    && when > now && when < now + 7 * DAY && said <= now && said > now - 7 * DAY
    ? { at: when, url: link, checkedAt: now, ...timing, scenarioEligible: rawSaid != null && (timing.precision === 'exact' || timing.precision === 'by' && Number.isFinite(timing.estimateAt)) && id === "codex" && scenarioEligible(next), global: (next.reset_type ?? next.type) === "global" || ["global","all","everyone","all accounts","all users"].includes(String(next.scope??"").trim().toLowerCase()) }
    : null;
  return { latest, card, scheduled };
}

// A source link is evidence of an announcement, not individual account eligibility.
function scenarioEligible(next) {
  const kind = next.reset_type ?? next.type;
  if (kind !== 'regular' && kind !== 'global') return false;
  if (!['scheduled', 'announced', 'confirmed'].includes(String(next.status ?? "").trim().toLowerCase())) return false;
  const broad = x => x == null || (typeof x === 'string' && ['global','all','everyone','all accounts','all users'].includes(x.trim().toLowerCase()));
  return ['scope','plans','tiers','eligible_plans','eligiblePlans','membership'].every(k => broad(next[k])) &&
    ['excluded_plans','excludedPlans'].every(k => next[k] == null || Array.isArray(next[k]) && !next[k].length) &&
    !explicitRestriction(next);
}

// Only explicit plan restrictions count; a past sentence like "Plus reset got stuck" does not.
function explicitRestriction(next) {
  const plans = new Set(['plus','pro','free','team','business','enterprise','edu','go','starter','everyone','all']);
  const texts=[next.text,next.tweet_text,next.tweetText,next.source?.text,next.source?.tweet_text,next.source?.tweetText];
  return texts.some(text=>{
    if(typeof text!=='string')return false;
    const tokens=text.toLowerCase().match(/[a-z0-9]+/g)??[];
    const planAt=i=>{
      while(['the','chatgpt','codex'].includes(tokens[i]))i++;
      return plans.has(tokens[i]);
    };
    const targetAt=i=>['to','for'].includes(tokens[i]) && planAt(i+1);
    return tokens.some((t,i)=> (plans.has(t) && (tokens[i+1]==='only' ||
          ['users','members','accounts','plan','subscribers'].includes(tokens[i+1]) && tokens[i+2]==='only')) ||
      (t==='only' && (planAt(i+1) || targetAt(i+1) || tokens[i+1]==='available' && targetAt(i+2))) ||
      (t==='not' && (tokens[i+1]==='for' && planAt(i+2) || tokens[i+1]==='all' ||
          tokens[i+1]==='available' && targetAt(i+2))) ||
      (['limited','restricted','reserved','exclusive','exclusively'].includes(t) && targetAt(i+1)) ||
      (['except','excluding','exclude','excludes'].includes(t) && (planAt(i+1) || targetAt(i+1))));
  });
}

// Remember the first local sighting of this public announcement, not an account identifier.
export function announcementObservation(schedule, previous, now) {
  if (!schedule || !Number.isFinite(schedule.at) || !schedule.url) return null;
  const old=previous?.announcementSeen;
  const firstSeenAt=old?.url===schedule.url&&old.at===schedule.at&&Number.isFinite(old.firstSeenAt)&&old.firstSeenAt>0&&old.firstSeenAt<=now
    ? old.firstSeenAt : now;
  return {url:schedule.url,at:schedule.at,firstSeenAt};
}

// The actual selected weekly batch carries its own credit count. Unknown is
// persisted as null; notification baselines deliberately retain older counts.
export function observeCards(provider,now){
  const weeks=provider.windows.filter(w=>w.durationMinutes===10080);
  const w=weeks.length===1?weeks[0]:null,count=provider.banked?.availableCount;
  return provider.id==='codex'&&provider.status==='live'&&w&&freshQuota(w,now)&&!w.resetUnknown&&Number.isInteger(count)&&count>=0
    ? {count,observedAt:w.observedAt}:null;
}

// Only a display scenario using the current weekly balance; never fed into forecast or bankedPlan.
export function announcementScenario(provider, schedule, previous, now) {
  if(provider.id!=='codex'||!(schedule?.at>now))return null;
  const checked=Number.isFinite(schedule.checkedAt)&&schedule.checkedAt<=now;
  const exact=checked&&schedule.precision==='exact'&&schedule.scenarioEligible===true;
  const old = previous?.announcementScenario;
  const same = old?.url === schedule.url && previous?.scheduledReset===schedule.at;
  const inferred=schedule.precision==='by'&&Number.isFinite(schedule.estimateAt)&&schedule.estimateAt<schedule.at;
  const eligible=checked&&inferred&&schedule.scenarioEligible===true;
  const estimated=!exact&&(eligible||same&&old.estimated===true);
  const at=eligible?schedule.estimateAt:estimated?old.at:schedule.at;
  const weeks = provider.windows.filter(w => w.durationMinutes === 10080);
  const w = weeks.length === 1 ? weeks[0] : null;
  const before = previous?.windows?.find(x => x.id === w?.id && x.durationMinutes===10080);
  const seen=previous?.announcementSeen;
  const firstSeen=seen?.url===schedule.url&&seen.at===schedule.at&&Number.isFinite(seen.firstSeenAt)&&seen.firstSeenAt>0&&seen.firstSeenAt<=now?seen.firstSeenAt:null;
  const oldCards=previous?.observedCards,cards=observeCards(provider,now);
  // Only adjacent readings of this weekly batch count; never borrow an event
  // baseline or inferred bankPlan after a snapshot with an unknown count.
  const cardClear=oldCards&&before&&oldCards.observedAt===before.observedAt&&Number.isInteger(oldCards.count)&&oldCards.count>=0&&cards&&cards.count>=oldCards.count;
  const continuous=provider.status==='live'&&previous?.status==='live'&&before&&w&&freshQuota(w,now)&&
    !w.resetUnknown&&!before.resetUnknown&&Number.isFinite(before.observedAt)&&before.observedAt>0&&
    w.observedAt>=before.observedAt&&w.observedAt-before.observedAt<15*60000&&
    Number.isFinite(before.resetAt)&&Number.isFinite(before.remaining)&&before.remaining>=0&&before.remaining<=100;
  const context=checked&&firstSeen!=null&&now-schedule.checkedAt<15*60000&&cardClear&&continuous;
  // Initial retirement needs the strong evidence above. Once observed, keep the
  // proof through sleep, temporary missing reads and unknown credit counts. Only
  // fresh contrary epoch evidence (or another public URL/deadline) revokes it.
  const proved=same&&old.superseded&&Number.isFinite(old.retiredResetAt)&&old.retiredResetAt>now;
  const comparable=provider.status==='live'&&w&&freshQuota(w,now)&&!w.resetUnknown;
  const changedEpoch=proved&&comparable&&Math.abs(w.resetAt-old.retiredResetAt)>120000;
  const retained=proved&&!changedEpoch;
  const cycleStart=w?.resetAt-7*DAY;
  const renewed=!changedEpoch&&context&&(exact||estimated||schedule.precision==='by')&&w.observedAt>before.observedAt&&
    before.resetAt>now+60000&&w.resetAt>before.resetAt+120000&&w.observedAt>firstSeen&&cycleStart>firstSeen&&
    cycleStart<=w.observedAt&&w.observedAt-cycleStart<15*60000&&w.remaining>=95&&w.remaining-before.remaining>=5;
  const superseded=!!(retained||renewed);
  if(!exact&&!estimated&&!superseded)return null;
  const fresh = provider.status === 'live' && w && Number.isFinite(w.observedAt) && w.observedAt <= now &&
    !w.resetUnknown && w.resetAt > at && Number.isFinite(w.remaining) && w.remaining >= 0 && w.remaining <= 100;
  return {at,url:schedule.url,exact,...(estimated?{estimated:true}:{}),global:schedule.global===true,superseded,
    ...(superseded?{retiredResetAt:retained?old.retiredResetAt:w.resetAt}:{}),
    validUntil:(exact||eligible)&&fresh&&!superseded&&at>now?Math.min(at,schedule.checkedAt+15*60000,w.observedAt+15*60000):0};
}

function recentFeed(id, data, old, now) {
  const events = data.events.filter(e => e.type === 'direct_reset' || e.type === 'reset_credit');
  const post = e => e.posts?.find(p => SOURCES[id].post.test(p.url));
  let latest, next;
  for (const event of events) {
    const source = post(event);
    if (!source) continue;
    const { presentation: info, schedule, estimate } = event;
    const banked = event.type === 'reset_credit';
    if (event.status === 'confirmed' || info?.phase === 'in_progress') {
      const at = info?.receipt?.observed?.from ?? event.confirmedAt ?? info?.startedAt ?? event.createdAt;
      if (Date.parse(at) <= now && (!latest || Date.parse(at) > Date.parse(latest.announced_at))) {
        latest = {id: old?.latest?.url === source.url ? old.latest.id : event.id, url: source.url,
          announced_at: at, type: banked ? 'banked' : 'regular', usable_until: info?.redeemBefore};
      }
      continue;
    }
    if (banked || event.status !== 'announced' || info?.expired || info?.formUnclear) continue;
    // A later post in the same story can take the promise back.
    if (event.posts.some(p => SOURCES[id].post.test(p.url) && withdrawn({text:p.originalText}) &&
      !(Date.parse(p.publishedAt) < Date.parse(source.publishedAt)))) continue;
    const exact = schedule?.precision === 'exact';
    const end = exact ? schedule.from : schedule?.through ?? estimate?.through;
    if (!(Date.parse(end) > now) || next && Date.parse(end) >= Date.parse(next.scheduled_for)) continue;
    next = {status:'announced', type:'regular', announced_at:source.publishedAt ?? event.createdAt,
      scheduled_for:end, precision:exact ? 'exact' : 'by', url:source.url, text:source.originalText,
      scope:info?.scopeLabel || event.scope || null, plans:info?.audienceZh || info?.exceptionsZh || null,
      estimate, start:schedule?.from};
  }
  const feed = parseAnnouncement(id, {latest, scheduled_reset:next}, old, now);
  const schedule = feed.scheduled;
  if (schedule?.precision === 'by' && next.estimate) {
    const from = announcementEpoch(next.estimate.from, epochMs);
    const through = announcementEpoch(next.estimate.through, epochMs);
    if (from && from < through && through <= schedule.at && (!next.start || from >= Date.parse(next.start))) {
      schedule.estimateAt = from;
      schedule.estimateThrough = through;
      schedule.scenarioEligible = id === 'codex' && announcementEpoch(next.announced_at, epochMs) != null && scenarioEligible(next);
    }
  }
  return {...feed, revision:data.revision};
}

const NEWS_PAUSE = 4 * 60_000;

/**
 * What the pages say, with the time they were asked. Refreshes that follow each other closely share one look.
 * `scheduled` is left undefined for a page that could not be read, unless its last promise still stands.
 */
export async function readAnnouncements(previous, askedAt = 0, now = Date.now()) {
  if (process.env.QUOTAGLASS_DISABLE_RESET_FEED === '1') return { announcements: {}, announcedAt: 0 };
  const kept = old => ({
    ...(old?.revision ? {revision:old.revision} : {}),
    latest: old?.latest ?? null,
    card: old?.card?.expiresAt > now ? old.card : null,
    scheduled: old?.scheduled?.at > now ? {...old.scheduled, precision:old.scheduled.precision??'unknown',
      scenarioEligible:(old.scheduled.precision==='exact'||old.scheduled.precision==='by'&&Number.isFinite(old.scheduled.estimateAt)&&old.scheduled.estimateAt<old.scheduled.at)&&old.scheduled.scenarioEligible===true,
      estimateAt:old.scheduled.precision==='by'&&Number.isFinite(old.scheduled.estimateAt)&&old.scheduled.estimateAt<old.scheduled.at?old.scheduled.estimateAt:null} : undefined,
  });
  const legacy=previous?.codex?.scheduled && !previous.codex.revision || Object.values(previous??{}).some(x=>x?.scheduled?.at>now&&!x.scheduled.precision);
  const isRecent = !legacy && askedAt <= now && now - askedAt < NEWS_PAUSE;
  const signal = isRecent ? null : AbortSignal.timeout(4000);
  const json = async url => {
    const response = await fetch(url, {signal, redirect:'error'});
    if (!response.ok) throw Error();
    return response.json();
  };
  const forecast = !isRecent && json('https://codex-reset.com/api/forecast').catch(() => null);
  const read = async id => {
    const old = previous?.[id];
    if (isRecent) {
      // Nobody withdrew anything: a page that promised no reset still promises none.
      return [id, { ...kept(old), ...(old?.scheduled === null ? { scheduled: null } : {}) }];
    }
    try {
      const base = 'https://aihot.news/api/v1/' + id + '-resets/';
      const status = await json(base + 'status');
      if (status.product !== id || !status.revision) throw Error();
      const feed = status.revision === old?.revision
        ? kept(old)
        : recentFeed(id, await json(base + 'recent'), old, now);
      feed.scheduled ??= null;
      const schedule = feed.scheduled;
      if (schedule) {
        schedule.checkedAt = now;
        if (id === 'codex') {
          const check = await forecast;
          schedule.allowed ??= schedule.scenarioEligible;
          schedule.scenarioEligible = schedule.allowed && check?.mode === 'announced' &&
            check.official_signal?.url === schedule.url;
        }
      }
      return [id, feed];
    } catch {
      const feed = kept(old);
      if (feed.scheduled?.allowed != null) feed.scheduled.scenarioEligible = false;
      return [id, feed];
    }
  };
  return {
    announcements: Object.fromEntries(await Promise.all(Object.keys(SOURCES).map(read))),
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
  if(!providers.some(p=>p?.id==='gemini'&&Array.isArray(p.windows)&&p.windows.length))delete next.gemini;
  const found = [];

  for (const p of providers) {
    if (!p || !Array.isArray(p.windows)) continue;
    const old = baseline?.[p.id];
    const current = (next[p.id] ??= { windows: {} });
    if(p.id==='antigravity'&&p.primaryObservedAt>0){
      const ids=new Set(p.windows.map(w=>w.id));
      for(const id of Object.keys(current.windows))if(!ids.has(id))delete current.windows[id];
    }
    const { latest = null, card = null, scheduled:rawSchedule } = announcements?.[p.id] ?? {};
    const scenario=p.announcementScenario;
    const retired=(Number.isFinite(p.scheduledResetEstimateThrough)&&p.scheduledResetEstimateThrough<=now)||
      p.id==='codex'&&(scenario?.superseded||scenario?.estimated===true&&(p.scheduledResetEstimateThrough??scenario.at)<=now);
    const scheduled=retired?undefined:rawSchedule;
    const add = (kind, extra = {}) => found.push({ id: `${p.id}:${kind}:${now}`, provider: p.id, kind, at: now, ...extra });
    const main = longest(p.windows);
    const live = p.status === 'live';
    const lastRisk = w => {
      const before = old?.windows?.[w.id];
      // A new cycle clears the warning latch; provider reset timestamps can round by a minute.
      if (!before || before.resetAt<=now || (w.resetAt>before.resetAt+120000 && w.remaining>=before.remaining+5)) return 0;
      return before.risk ?? (before.remaining===0?3:before.remaining<=15?2:0);
    };
    // Credits share the selected account reading's timestamp. Do not consume
    // their baseline before any window in that reading is fresh; otherwise
    // a later confirmed refill loses its credit attribution.
    const rawCount = p.banked?.availableCount;
    const count = live && p.windows.some(w=>freshQuota(w,now)) && Number.isInteger(rawCount) && rawCount >= 0 ? rawCount : null;

    // Deadlines are rounded, and a reading may fall just before one.
    const onTime = before => before.resetAt <= now + 60000;
    const risen = live && old
      ? p.windows.filter(w => {
          const before = old.windows[w.id];
          // Use the same freshness rule as the stored baseline. Otherwise a
          // live provider's stale/future window can announce the same reset
          // every refresh without ever advancing that baseline.
          if (!before || !freshQuota(w,now) || w.remaining - before.remaining < 5) return false;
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
        durationMinutes: w.durationMinutes, ...(p.id==='antigravity'&&geminiWindowId(w.id)?{windowId:w.id,windowResetAt:w.resetAt}:{}), from: before.remaining, to: w.remaining,
        budgetFrom: before.budget, budgetTo: budgetOf(w),
      });
      delete current.scheduled; delete current.schedulePrecision;
    } else if (old) {
      const budget = { budgetFrom: old.windows[main?.id]?.budget ?? null, budgetTo: budgetOf(main) };
      const justReset = events.some(e => e.provider === p.id && e.to != null && e.kind !== 'natural' && e.at > now - DAY / 2);
      if (count !== null && old.cards != null && count > old.cards) {
        add('card-added', { count, expiresAt: p.bankPlan?.expiresAt ?? null, ...budget });
      } else if (latest && old.seen !== undefined && latest.id !== old.seen && latest.at > now - 2 * DAY && !justReset) {
        add(latest.type === 'banked' ? 'card-announced' : 'announcement', { expiresAt: latest.expiresAt ?? null });
      } else if (scheduled && scheduled.at !== old.scheduled) {
        add('scheduled', { resetAt: scheduled.at, schedulePrecision: scheduled.precision??'unknown', scheduleEstimate: scheduled.estimateAt??null, ...(scheduled.estimateThrough ? {scheduleEstimateThrough:scheduled.estimateThrough}:{}), ...budget });
      } else if (!retired && old.scheduled && old.scheduled < now - HOUR / 2) {
        if(old.schedulePrecision==='exact') add('schedule-missed', { resetAt: old.scheduled, schedulePrecision:'exact', ...budget });
        delete current.scheduled; delete current.schedulePrecision;
      } else if (old.scheduled > now && scheduled === null) {
        if(old.schedulePrecision&&old.schedulePrecision!=='unknown') add('schedule-cancelled', { resetAt: old.scheduled, schedulePrecision:old.schedulePrecision, ...budget });
        delete current.scheduled; delete current.schedulePrecision;
      }
    }

    // A refill in one window must not consume another window's warning.
    if (live && old) {
      const risks = p.windows.filter(x => !risen.includes(x) && old.windows[x.id] && planningRisk(p,x,now)>lastRisk(x));
      const highest=Math.max(0,...risks.map(x=>planningRisk(p,x,now)));
      const x=longest(risks.filter(x=>planningRisk(p,x,now)===highest));
      if (x) add(highest===3?'empty':highest===2?'low':'depleting', {
        durationMinutes:x.durationMinutes,windowId:x.id,windowResetAt:x.resetAt,left:x.remaining,resetAt:x.resetAt,
        runsOutAt:depleting(x,now)?x.plan.eta:null
      });
    }

    // Only account-confirmed, fresh held credit expires proactively. Public news remains in detail.
    const held = live && p.bankPlan?.count>0 && p.windows.some(w=>freshQuota(w,now)) ? p.bankPlan.expiresAt : null;
    const expiresAt = held;
    if (expiresAt > now && expiresAt - now <= DAY / 2 && current.remindedOf !== expiresAt) {
      add('card-expiring', { expiresAt });
      current.remindedOf = expiresAt;
    }

    if (live) {
      for (const x of p.windows) {
        if (freshQuota(x,now)) {
          current.windows[x.id] = { remaining:x.remaining,resetAt:x.resetAt,budget:budgetOf(x),risk:Math.max(lastRisk(x),planningRisk(p,x,now)) };
        }
      }
      if (count !== null) current.cards = count;
    }
    if (latest) current.seen = latest.id;
    else if (announcements && current.seen === undefined) current.seen = null;
    if (retired) {delete current.scheduled;delete current.schedulePrecision;}
    if (scheduled) { current.scheduled = scheduled.at; current.schedulePrecision=scheduled.precision??'unknown'; }
  }

  return { baseline: next, events: [...events.filter(e => e.at > now - DAY), ...found].slice(-12) };
}
