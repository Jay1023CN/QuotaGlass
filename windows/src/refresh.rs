//! One refresh: read every source, plan, explain changes, save. Runs in a short-lived process of its own.

use crate::plan::{bank_plan, bin, forecast, prune_history, daily_pace, Quota};
use crate::resets::*;
use crate::sources::{self, data_dir, provider, read_json, write_json};
use crate::when::{HOUR, MINUTE};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// A refresh is often followed by another a few seconds later. The pages are not asked again that soon.
const PAGES_KEPT: f64 = 4.0 * MINUTE;
/// The readings of this computer are there at once and do not wait longer than this for a slow page.
const PAGES_WAIT: Duration = Duration::from_secs(5);

type Fetch = fn(&str, &str) -> Option<Vec<u8>>;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct State {
    pub version: u32,
    pub updated_at: f64,
    pub providers: Vec<Provider>,
    pub announcements: Feeds,
    /// When the announcement pages were last asked, whether or not they answered.
    pub announced_at: f64,
    pub baseline: Option<Baselines>,
    pub events: Vec<Event>,
    /// Set only by `--state` files, to show a situation that is not live.
    #[serde(skip_serializing)]
    pub failure: Option<String>,
    #[serde(skip_serializing)]
    pub provider: Option<String>,
}

impl State {
    /// Older installed versions persisted all pools. Sanitize that snapshot before the
    /// widget or any queued notifications can use the wrong pool.
    pub fn with_primary_antigravity(mut self, now:f64) -> Self {
        for p in &mut self.providers {
            if p.id != "antigravity" {continue;}
            p.primary_observed_at=p.primary_observed_at.or_else(||p.windows.iter().map(|w|w.observed_at).filter(|t|t.is_finite()&&*t>0.).max_by(f64::total_cmp));
            let selected=sources::primary_antigravity(&p.windows);
            p.windows=selected;
            if p.windows.is_empty() {p.status="unavailable".into();}
            else if p.status=="stale" || p.windows.iter().any(|w|w.reset_at<=now||w.observed_at>now||now-w.observed_at>=15.*MINUTE) {p.status="stale".into();}
            // Legacy account events without identity may belong to the secondary pool.
            self.events.retain(|e|e.provider!="antigravity" ||
                matches!(e.kind.as_str(),"announcement"|"scheduled"|"schedule-missed"|"schedule-cancelled"|"card-announced"|"public-card-expiring") ||
                e.window_id.as_deref().is_some_and(sources::primary_antigravity_id));
        }
        self
    }
}

pub fn state_file() -> PathBuf {
    data_dir().join("state.json")
}

/// Everything read from outside for one refresh.
pub struct Readings {
    pub providers: Vec<Provider>,
    pub feeds: Feeds,
}

fn antigravity_history_shape(w:&Quota)->bool {
    w.observed_at.is_finite()&&w.observed_at>0.&&w.reset_at.is_finite()&&w.reset_at>0.&&
        (0.0..=100.0).contains(&w.used)&&(0.0..=100.0).contains(&w.remaining)&&
        (w.used+w.remaining-100.).abs()<=1e-6&&!w.reset_unknown&&w.group.as_deref().is_none_or(|g|{
            let group=g.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
            matches!(group.as_str(),""|"gemini"|"gemini models")
        })
}
fn antigravity_ordering_evidence(w:&Quota,now:f64)->bool {
    antigravity_history_shape(w)&&crate::advice::fresh(w,now)
}

const ANTI_IDS:[&str;2]=["antigravity:Gemini Models:5h","antigravity:Gemini Models:7d"];
fn conflicting(a:&Quota,b:&Quota)->bool {(a.used-b.used).abs()>1e-6||a.reset_at!=b.reset_at}
fn anti_order(p:&mut Provider,old:Option<&Provider>,history:&[Quota],now:f64) {
    let mut marks=std::collections::BTreeMap::<String,WindowOrder>::new();
    let prior=old.map_or(&[][..],|p|p.windows.as_slice());
    let rows:Vec<&Quota>=prior.iter().chain(history).filter(|w|ANTI_IDS.contains(&w.id.as_str())&&antigravity_ordering_evidence(w,now)).collect();
    for id in ANTI_IDS {
        let earlier=old.and_then(|p|p.antigravity_order.get(id)).filter(|m|
            m.observed_at.is_finite()&&m.observed_at>0.&&m.observed_at<=now&&now-m.observed_at<15.*MINUTE&&m.reset_at.is_finite()&&m.reset_at>now);
        let at=rows.iter().filter(|w|w.id==id).map(|w|w.observed_at).fold(earlier.map_or(0.,|m|m.observed_at),f64::max);
        if at<=0. {continue;}
        let same:Vec<&Quota>=rows.iter().copied().filter(|w|w.id==id&&w.observed_at==at).collect();
        let retained=earlier.filter(|m|m.observed_at==at);
        let reset_at=retained.map_or_else(||same[0].reset_at,|m|m.reset_at);
        let conflicted=retained.is_some_and(|m|m.conflicted)||same.iter().any(|w|w.reset_at!=reset_at||conflicting(w,same[0]));
        marks.insert(id.into(),WindowOrder{observed_at:at,reset_at,conflicted});
    }
    if p.status=="live" {
        p.windows.retain(|w|{
            if !ANTI_IDS.contains(&w.id.as_str())||!antigravity_ordering_evidence(w,now) {return true;}
            let mark=marks.entry(w.id.clone()).or_default();
            if w.observed_at>mark.observed_at {*mark=WindowOrder{observed_at:w.observed_at,reset_at:w.reset_at,conflicted:false};return true;}
            if w.observed_at<mark.observed_at||mark.conflicted {return false;}
            let same:Vec<&Quota>=rows.iter().copied().filter(|x|x.id==w.id&&x.observed_at==w.observed_at).collect();
            if w.reset_at!=mark.reset_at||same.iter().any(|x|conflicting(w,x)) {mark.conflicted=true;return false;}
            !same.is_empty() // no content evidence after history trim: wait for a newer observation
        });
    }
    p.antigravity_order=marks;
}

pub fn assemble(readings: Readings, previous: Option<State>, history: &[Quota], now: f64) -> State {
    let mut previous = previous.unwrap_or_default().with_primary_antigravity(now);
    // A backwards wall clock cannot establish account chronology.
    // Re-seed Antigravity only; do not compare against a future state.
    let rolled_back=previous.updated_at>now;
    if rolled_back {
        if let Some(b)=previous.baseline.as_mut().and_then(|b|b.get_mut("antigravity")) {b.windows.clear();}
    }
    let Readings { mut providers, feeds } = readings;
    for p in &mut providers {
        let old = if p.id=="antigravity"&&rolled_back {None}else{previous.providers.iter().find(|x| x.id==p.id)};
        let evidence=|p:&Provider| {
            let open=sources::latest_open(&p.windows,now);
            if p.id=="antigravity" {p.primary_observed_at.filter(|t|t.is_finite()&&*t>0.&&*t<=now+MINUTE).unwrap_or(open).max(open)} else {open}
        };
        let current_evidence=evidence(p);
        let carried=old.filter(|o| {
            // A previous confirmed absence carries evidence, but an expired positive window does not.
            let at=if o.id=="antigravity" && !o.windows.is_empty() {sources::latest_open(&o.windows,now)} else {evidence(o)};
            at>current_evidence
        });
        if let Some(o)=carried {
            p.status="stale".into();
            p.banked=None;
            p.windows=o.windows.iter().filter(|w|w.reset_at>now).cloned().collect();
            p.primary_observed_at=o.primary_observed_at;
        }
        if p.id=="antigravity" {
            let at=carried.map_or(current_evidence,evidence);
            p.primary_observed_at=Some(at).filter(|at|*at>0.);
            p.windows=sources::primary_antigravity(&p.windows);
            if carried.is_none() {anti_order(p,old,history,now);}else{
                let status=std::mem::replace(&mut p.status,"stale".into());
                anti_order(p,old,history,now);p.status=status;
            }
            p.status=if p.windows.is_empty() {"unavailable"} else if carried.is_some()||p.windows.iter().any(|w|now-w.observed_at>=15.*MINUTE) {"stale"} else {"live"}.into();
        }
        if p.id == "codex" && p.status == "live" {
            let weekly = p.windows.iter().find(|w| w.duration_minutes == Some(10080));
            p.bank_plan = bank_plan(weekly, p.banked.as_ref(), history, now);
        }
        for w in &mut p.windows {
            keep_known_reset(w, old, now);
            w.plan = Some(forecast(w, history, now));
        }
        let schedule = feeds.get(&p.id).and_then(|f| f.scheduled.as_ref()?.as_ref());
        p.scheduled_reset = schedule.map(|s| s.at);
        p.announcement_scenario = announcement_scenario(p, schedule, old, now);
        for w in &mut p.windows {
            let before=old.and_then(|p|p.windows.iter().find(|x|x.id==w.id));
            w.daily_pace=daily_pace(w,before,history,now,p.announcement_scenario.as_ref(),p.status=="live");
        }
    }

    let (baseline, events) = detect_events(&providers, Some(&feeds), previous.baseline.as_ref(), &previous.events, now);
    for p in &mut providers {
        let feed = feeds.get(&p.id);
        let card = feed.and_then(|f| f.card.as_ref());
        let used = baseline.get(&p.id).and_then(|b| b.used_card.as_ref());
        p.public_card = card.filter(|c| used != Some(&c.id)).map(|c| PublicCard { expires_at: c.expires_at });
    }
    State {
        version: 1,
        updated_at: now,
        providers,
        announcements: feeds,
        baseline: Some(baseline),
        events,
        ..Default::default()
    }
}

/// A reset time read earlier holds for a reading without one, until it passes or the quota comes back before it.
fn keep_known_reset(w: &mut Quota, old: Option<&Provider>, now: f64) {
    let same = |o: &&Quota| o.id == w.id && !o.reset_unknown && o.reset_at > now && w.remaining < o.remaining + 5.0;
    if let Some(known) = old.filter(|_| w.reset_unknown).and_then(|o| o.windows.iter().find(same)) {
        (w.reset_at, w.reset_unknown) = (known.reset_at, false);
    }
}

/// Ask all pages at once, without waiting. The answer is what to call when everything else is done.
fn ask_pages(fetch: Fetch, old: Feeds, now: f64, wait: Duration) -> impl FnOnce() -> Feeds {
    let (sender, answers) = mpsc::channel();
    for (id, host) in PAGES {
        let sender = sender.clone();
        std::thread::spawn(move || {
            let body = fetch(host, "/api/v1/status").and_then(|body| serde_json::from_slice::<Value>(&body).ok());
            let _ = sender.send((id, body));
        });
    }
    let until = Instant::now() + wait;
    move || {
        let mut feeds: Feeds = PAGES.map(|(id, _)| (id.to_owned(), keep_announcement(old.get(id), now))).into();
        for _ in PAGES {
            let Ok((id, body)) = answers.recv_timeout(until.saturating_duration_since(Instant::now())) else { break };
            if let Some(body) = body {
                feeds.insert(id.to_owned(), parse_announcement(id, &body, old.get(id), now));
            }
        }
        feeds
    }
}

pub fn run(fetch: Fetch, query_gemini: bool) -> std::io::Result<()> {
    let previous: Option<State> = read_json(&state_file());
    let now = crate::when::now();
    let (old, asked_at) = previous.as_ref().map(|s| (s.announcements.clone(), s.announced_at)).unwrap_or_default();
    let is_off = std::env::var("QUOTAGLASS_DISABLE_RESET_FEED").is_ok_and(|v| v == "1");
    let is_due = !is_off && !(0.0..PAGES_KEPT).contains(&(now - asked_at));
    let pages = is_due.then(|| ask_pages(fetch, old.clone(), now, PAGES_WAIT));
    let root = std::env::var_os("CODEX_HOME").map(PathBuf::from).unwrap_or_else(|| sources::home().join(".codex"));
    let recent = sources::recent_codex_history(&root.join("sessions"), now);
    let mut providers = sources::read_providers(&recent, now, query_gemini);
    // Timer and wake-up refreshes must neither navigate Gemini nor renew its observation time.
    if !query_gemini {
        if let Some(old) = previous.as_ref().and_then(|s| s.providers.iter().find(|p| p.id == "gemini")) {
            providers.push(sources::cached_gemini(old, now));
        }
    }
    let feeds = match pages {
        Some(answers) => answers(),
        None if is_off => Feeds::new(),
        None => old.iter().map(|(id, old)| (id.clone(), keep_announcement(Some(old), now))).collect(),
    };

    let history_file = data_dir().join("history.json");
    let mut history: Vec<Quota> = read_json(&history_file).unwrap_or_default();
    let before = history.clone();
    history.retain(|w|!w.id.starts_with("antigravity:")||sources::primary_antigravity_id(&w.id)&&antigravity_history_shape(w)&&w.observed_at<=now);
    let removed_history=before.len()!=history.len();
    history.extend(recent);
    let mut state = assemble(Readings { providers, feeds }, previous, &history, now);
    state.announced_at = if is_due { now } else { asked_at };
    for p in state.providers.iter().filter(|p| p.status == "live") {
        history.extend(p.windows.iter().filter(|w|p.id!="antigravity"||antigravity_history_shape(w)&&w.observed_at<=now).cloned());
    }
    let history = prune_history(history, now);
    if removed_history || !says_the_same(&before, &history) {
        write_json(&history_file, &history)?;
    }
    write_json(&state_file(), &state)
}

/// Only the time within a quarter hour is different, which is not worth writing the file again.
fn says_the_same(old: &[Quota], new: &[Quota]) -> bool {
    old.len() == new.len() && old.iter().zip(new).all(|(a, b)| {
        a.id == b.id && a.used == b.used && bin(a) == bin(b) && (a.reset_at - b.reset_at).abs() <= 120_000.0
    })
}

/// Sample data for `--demo`, clearly apart from the real files.
pub fn demo(now: f64) -> State {
    let window = |id: &str, label: &str, used: f64, hours: f64, minutes| {
        Quota::new(id.into(), label, Some(used), Some(now + hours * HOUR), Some(minutes), now)
    };
    let providers = vec![
        provider("codex", "live", window("codex:10080", "7d", 62.0, 60.0, 10080).into_iter().collect()),
        provider("claude", "live", [window("claude:five_hour", "5h", 22.0, 3.1, 300), window("claude:seven_day", "7d", 51.0, 56.0, 10080)].into_iter().flatten().collect()),
        provider("antigravity", "live", [window("antigravity:Gemini Models:5h", "5h", 18.0, 4.4, 300), window("antigravity:Gemini Models:7d", "7d", 3.0, 164.0, 10080)].into_iter().flatten().map(|mut w| {w.group=Some("Gemini Models".into()); w}).collect()),
    ];
    let mut state = assemble(Readings { providers, feeds: Feeds::new() }, None, &[], now);
    state.events.push(Event {
        id: format!("demo:{now}"),
        provider: "antigravity".into(),
        kind: "announced".into(),
        at: now,
        duration_minutes: Some(10080),
        from: Some(22.0),
        to: Some(97.0),
        budget_from: Some(4.0),
        budget_to: state.providers[2].windows[1].budget(),
        ..Default::default()
    });
    state
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn antigravity_provider_boundary_does_not_inherit_other_pool() {
        let now=1_798_122_000_000.;
        let raw=|at,left,group| sources::provider("antigravity","live",sources::parse_antigravity(
            &serde_json::json!({"response":{"groups":[{"displayName":group,"buckets":[
                {"window":"5h","remainingFraction":left,"resetAt":now+7000000.},
                {"window":"weekly","remainingFraction":left,"resetAt":now+500000000.}]}]}}),at));
        let combine=|primary,other| {
            let mut p:Provider=primary;
            let other:Provider=other;
            p.windows.extend(other.windows);
            p
        };
        let first=assemble(Readings{providers:vec![combine(raw(now-1000.,1.,"Gemini Models"),raw(now-1000.,0.5,"Claude and GPT Models"))],feeds:Feeds::new()},None,&[],now);
        assert_eq!(first.providers[0].windows.len(),2);
        assert!(first.providers[0].windows.iter().all(|w|w.remaining==100.));
        let next=assemble(Readings{providers:vec![combine(raw(now,1.,"Gemini Models"),raw(now,0.01,"Claude and GPT Models"))],feeds:Feeds::new()},Some(first.clone()),&[],now);
        assert!(next.events.is_empty(),"secondary pool must not generate a warning");
        let mut old_mixed=State{providers:vec![combine(raw(now-16.*MINUTE,1.,"Gemini Models"),raw(now,0.5,"Claude and GPT Models"))],..Default::default()};
        old_mixed=old_mixed.with_primary_antigravity(now);
        assert_eq!(old_mixed.providers[0].status,"stale");
        assert!(old_mixed.providers[0].windows.iter().all(|w|w.remaining==100.));
        let missing=assemble(Readings{providers:vec![raw(now,0.5,"Claude and GPT Models")],feeds:Feeds::new()},Some(first.clone()),&[],now);
        assert!(missing.providers[0].windows.is_empty());
        assert_eq!(missing.providers[0].status,"unavailable");
        let mut explicit_empty=sources::provider("antigravity","unavailable",vec![]);
        explicit_empty.primary_observed_at=Some(now);
        let confirmed=assemble(Readings{providers:vec![explicit_empty],feeds:Feeds::new()},Some(first.clone()),&[],now);
        assert!(confirmed.providers[0].windows.is_empty());
        let transient=assemble(Readings{providers:vec![sources::provider("antigravity","unavailable",vec![])],feeds:Feeds::new()},Some(confirmed),&[],now+MINUTE);
        assert!(transient.providers[0].windows.is_empty(),"negative evidence survives refresh");
        let stale=assemble(Readings{providers:vec![sources::provider("antigravity","unavailable",vec![])],feeds:Feeds::new()},Some(first),&[],now);
        assert_eq!(stale.providers[0].status,"stale");
        assert_eq!(stale.providers[0].windows.len(),2);
    }

    #[test]
    fn slow_and_broken_pages_hold_nothing_up() {
        fn fetch(host: &str, path: &str) -> Option<Vec<u8>> {
            assert_eq!(path, "/api/v1/status");
            match host {
                "codex-resets.com" => Some(br#"{"latest":{"id":7,"type":"regular","timestamp":"2026-12-24T12:00:00Z","url":"https://x.com/thsottiaux/status/7"}}"#.to_vec()),
                "claude-reset.com" => None,
                _ => {
                    std::thread::sleep(Duration::from_secs(20));
                    Some(b"{}".to_vec())
                }
            }
        }
        let now = crate::when::parse_iso("2026-12-25T12:00:00Z").unwrap();
        let known = |id: &str| Feed { latest: Some(Announcement { id: id.into(), kind: "regular".into(), at: now - HOUR, expires_at: None }), ..Default::default() };
        let old: Feeds = PAGES.map(|(id, _)| (id.to_owned(), known("before"))).into();
        let started = Instant::now();
        let feeds = ask_pages(fetch, old, now, Duration::from_millis(500))();
        assert!(started.elapsed() < Duration::from_secs(5));
        assert_eq!(PAGES.map(|(id, _)| feeds[id].latest.as_ref().unwrap().id.clone()), ["7", "before", "before"]);
    }

    #[test]
    fn a_fallback_cannot_roll_back_a_newer_open_window() {
        let now = 1_798_170_000_000.0;
        for id in ["codex", "claude", "antigravity"] {
            for until in [-1.0, 0.0, 1.0, HOUR] {
                let source = |used, at, reset| {
                    let mut w = Quota::new(id.into(), "7d", Some(used), Some(reset), Some(10080), at).unwrap();
                    if id=="antigravity" {w.id="antigravity:Gemini Models:7d".into();w.group=Some("Gemini Models".into());}
                    Readings { providers: vec![provider(id, "live", vec![w])], feeds: Feeds::new() }
                };
                let previous = assemble(source(25.0, now - HOUR, now + until), None, &[], now - HOUR);
                let result = assemble(source(90.0, now - HOUR - 1.0, now + HOUR), Some(previous), &[], now);
                let p = &result.providers[0];
                assert_eq!((p.windows[0].remaining, p.status.as_str()), if until > 0.0 { (75.0, "stale") } else { (10.0, if id=="antigravity" {"stale"}else{"live"}) });
            }
        }
    }

    #[test]
    fn a_reading_without_a_reset_time() {
        let now = 1_798_170_000_000.0;
        let week = |used, reset: Option<f64>, at| {
            let q = Quota::new("claude:seven_day".into(), "7d", Some(used), Some(reset.unwrap_or(at + 168.0 * HOUR)), Some(10080), at).unwrap();
            Readings { providers: vec![provider("claude", "live", vec![Quota { reset_unknown: reset.is_none(), ..q }])], feeds: Feeds::new() }
        };
        let known = |s: &State| s.providers[0].windows[0].known_reset();
        let first = assemble(week(42.0, None, now), None, &[], now);
        assert_eq!((known(&first), first.providers[0].windows[0].budget()), (None, None));
        let text = serde_json::to_string(&first).unwrap();
        let later = assemble(week(1.0, None, now + HOUR), serde_json::from_str(&text).ok(), &[], now + HOUR);
        assert_eq!(later.events.iter().map(|e| e.kind.as_str()).collect::<Vec<_>>(), ["natural"]);

        // Once it was read, it stays, until the quota is back early.
        let read = assemble(week(42.0, Some(now + 60.0 * HOUR), now), None, &[], now);
        let next = assemble(week(43.0, None, now + HOUR), Some(read), &[], now + HOUR);
        assert_eq!(known(&next), Some(now + 60.0 * HOUR));
        assert_eq!(known(&assemble(week(1.0, None, now + 2.0 * HOUR), Some(next), &[], now + 2.0 * HOUR)), None);
    }
}
