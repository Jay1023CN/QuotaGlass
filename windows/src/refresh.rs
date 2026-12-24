//! One refresh: read every source, plan, explain changes, save. Runs in a short-lived process of its own.

use crate::plan::{bank_plan, forecast, prune_history, Quota};
use crate::resets::*;
use crate::sources::{self, data_dir, provider, read_json, write_json};
use crate::when::{HOUR, MINUTE};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FeedCache {
    pub checked_at: f64,
    #[serde(flatten)]
    pub feeds: Feeds,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct State {
    pub version: u32,
    pub updated_at: f64,
    pub providers: Vec<Provider>,
    pub reset_signal: Option<Signal>,
    pub announcements: Option<FeedCache>,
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
    pub signal: Option<Signal>,
    pub feeds: Option<FeedCache>,
}

pub fn assemble(readings: Readings, previous: Option<State>, history: &[Quota], now: f64) -> State {
    let previous = previous.unwrap_or_default();
    let signal = keep_signal(readings.signal, previous.reset_signal, now);
    let known = signal.as_ref().map(|s| s.scheduled.as_ref().map(|s| s.at));
    let scheduled = signal.as_ref().and_then(|s| s.scheduled.as_ref()).map(|s| s.at);

    let mut providers = readings.providers;
    for p in &mut providers {
        if p.status == "unavailable" {
            let old = previous.providers.iter().find(|x| x.id == p.id);
            let kept: Vec<Quota> = old.into_iter().flat_map(|o| &o.windows).filter(|w| w.reset_at > now).cloned().collect();
            if !kept.is_empty() {
                p.status = "stale".into();
                p.windows = kept;
            }
        }
        let public = scheduled.filter(|_| p.id == "codex");
        if p.id == "codex" && p.status == "live" {
            let weekly = p.windows.iter().find(|w| w.duration_minutes == Some(10080));
            p.bank_plan = bank_plan(weekly, p.banked.as_ref(), history, now, public);
        }
        let deadline = public.or(p.bank_plan.as_ref().and_then(|b| b.planned_at));
        for w in &mut p.windows {
            w.plan = Some(forecast(w, history, now, deadline));
        }
    }

    let mut feeds = readings.feeds.as_ref().map(|f| f.feeds.clone());
    if let Some(latest) = signal.as_ref().and_then(|s| s.latest.clone()) {
        feeds.get_or_insert_default().insert("codex".into(), Feed { latest: Some(latest), card: None });
    }
    let (baseline, events) =
        detect_events(&providers, feeds.as_ref(), known, previous.baseline.as_ref(), &previous.events, now);
    for p in &mut providers {
        let card = feeds.as_ref().and_then(|f| f.get(&p.id)).and_then(|f| f.card.as_ref());
        let used = baseline.get(&p.id).and_then(|b| b.used_card.as_ref());
        p.public_card = card.filter(|c| used != Some(&c.id)).map(|c| PublicCard { expires_at: c.expires_at });
    }
    State {
        version: 1,
        updated_at: now,
        providers,
        reset_signal: signal,
        announcements: readings.feeds,
        baseline: Some(baseline),
        events,
        ..Default::default()
    }
}

pub fn run(fetch: fn(&str, &str) -> Option<Vec<u8>>) -> std::io::Result<()> {
    let previous: Option<State> = read_json(&state_file());
    let feeds_off = std::env::var("QUOTAGLASS_DISABLE_RESET_FEED").is_ok_and(|v| v == "1");
    let get = move |host, path| fetch(host, path).and_then(|body| serde_json::from_slice::<Value>(&body).ok());

    let web = {
        let cached = previous.as_ref().and_then(|p| p.announcements.clone());
        std::thread::spawn(move || {
            if feeds_off {
                return (None, None);
            }
            let now = crate::when::now();
            let signal = get("codex-resets.com", "/api/v1/status").map(|body| parse_signal(&body, now));
            // This one changes rarely, so a copy serves for half an hour.
            let feeds = match cached {
                Some(copy) if now - copy.checked_at < 30.0 * MINUTE => Some(copy),
                copy => get("claude-resets.com", "/api/resets")
                    .map(|body| FeedCache { checked_at: now, feeds: parse_announcements(&body, now) })
                    .or(copy),
            };
            (signal, feeds)
        })
    };
    let providers = sources::read_providers();
    let (signal, feeds) = web.join().unwrap_or_default();
    let now = crate::when::now();

    let history_file = data_dir().join("history.json");
    let mut history: Vec<Quota> = read_json(&history_file).unwrap_or_default();
    let before = history.len();
    let newest = history.iter().map(|h| h.observed_at).fold(0.0, f64::max);
    history.extend(sources::recent_codex_history(&sources::home().join(".codex").join("sessions"), now));
    let state = assemble(Readings { providers, signal, feeds }, previous, &history, now);
    for p in state.providers.iter().filter(|p| p.status == "live") {
        history.extend(p.windows.iter().cloned());
    }
    let history = prune_history(history, now);
    if history.len() != before || history.iter().any(|h| h.observed_at > newest) {
        write_json(&history_file, &history)?;
    }
    write_json(&state_file(), &state)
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
    let mut state = assemble(Readings { providers, signal: None, feeds: None }, None, &[], now);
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
