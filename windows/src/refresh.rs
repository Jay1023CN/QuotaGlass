//! One refresh: read every source, plan, explain changes, save. Runs in a short-lived process of its own.

use crate::plan::{bank_plan, bin, forecast, prune_history, Quota};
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

pub fn state_file() -> PathBuf {
    data_dir().join("state.json")
}

/// Everything read from outside for one refresh.
pub struct Readings {
    pub providers: Vec<Provider>,
    pub feeds: Feeds,
}

pub fn assemble(readings: Readings, previous: Option<State>, history: &[Quota], now: f64) -> State {
    let previous = previous.unwrap_or_default();
    let Readings { mut providers, feeds } = readings;
    for p in &mut providers {
        let old = previous.providers.iter().find(|x| x.id == p.id);
        if let Some(o) = old.filter(|o| sources::latest_open(&o.windows, now) > sources::latest_open(&p.windows, now)) {
            p.status = "stale".into();
            p.banked = None;
            p.windows = o.windows.iter().filter(|w| w.reset_at > now).cloned().collect();
        }
        if p.id == "codex" && p.status == "live" {
            let weekly = p.windows.iter().find(|w| w.duration_minutes == Some(10080));
            p.bank_plan = bank_plan(weekly, p.banked.as_ref(), history, now);
        }
        for w in &mut p.windows {
            keep_known_reset(w, old, now);
            w.plan = Some(forecast(w, history, now));
        }
    }

    let (baseline, events) = detect_events(&providers, Some(&feeds), previous.baseline.as_ref(), &previous.events, now);
    for p in &mut providers {
        let feed = feeds.get(&p.id);
        let card = feed.and_then(|f| f.card.as_ref());
        p.scheduled_reset = feed.and_then(|f| f.scheduled.as_ref()?.as_ref()).map(|s| s.at);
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
    history.extend(recent);
    let mut state = assemble(Readings { providers, feeds }, previous, &history, now);
    state.announced_at = if is_due { now } else { asked_at };
    for p in state.providers.iter().filter(|p| p.status == "live") {
        history.extend(p.windows.iter().cloned());
    }
    let history = prune_history(history, now);
    if !says_the_same(&before, &history) {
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
        provider("antigravity", "live", [window("anti:5h", "5h", 18.0, 4.4, 300), window("anti:7d", "7d", 3.0, 164.0, 10080)].into_iter().flatten().collect()),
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
                    let w = Quota::new(id.into(), "7d", Some(used), Some(reset), Some(10080), at).unwrap();
                    Readings { providers: vec![provider(id, "live", vec![w])], feeds: Feeds::new() }
                };
                let previous = assemble(source(25.0, now - HOUR, now + until), None, &[], now - HOUR);
                let result = assemble(source(90.0, now - HOUR - 1.0, now + HOUR), Some(previous), &[], now);
                let p = &result.providers[0];
                assert_eq!((p.windows[0].remaining, p.status.as_str()), if until > 0.0 { (75.0, "stale") } else { (10.0, "live") });
            }
        }
    }

    #[test]
    fn a_reading_without_a_reset_time() {
        let now = 1_798_170_000_000.0;
        let week = |used, reset: Option<f64>| {
            let q = Quota::new("claude:seven_day".into(), "7d", Some(used), Some(reset.unwrap_or(now + 168.0 * HOUR)), Some(10080), now).unwrap();
            Readings { providers: vec![provider("claude", "live", vec![Quota { reset_unknown: reset.is_none(), ..q }])], feeds: Feeds::new() }
        };
        let known = |s: &State| s.providers[0].windows[0].known_reset();
        let first = assemble(week(42.0, None), None, &[], now);
        assert_eq!((known(&first), first.providers[0].windows[0].budget()), (None, None));
        let text = serde_json::to_string(&first).unwrap();
        let later = assemble(week(1.0, None), serde_json::from_str(&text).ok(), &[], now + HOUR);
        assert_eq!(later.events.iter().map(|e| e.kind.as_str()).collect::<Vec<_>>(), ["natural"]);

        // Once it was read, it stays, until the quota is back early.
        let read = assemble(week(42.0, Some(now + 60.0 * HOUR)), None, &[], now);
        let next = assemble(week(43.0, None), Some(read), &[], now + HOUR);
        assert_eq!(known(&next), Some(now + 60.0 * HOUR));
        assert_eq!(known(&assemble(week(1.0, None), Some(next), &[], now + 2.0 * HOUR)), None);
    }
}
