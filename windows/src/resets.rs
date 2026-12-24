//! Public reset announcements, and why an allowance changed. The rules match `src/resets.mjs`.

use crate::plan::{epoch_ms, BankPlan, Banked, Quota, Schedule};
use crate::when::{DAY, HOUR};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Announcement {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub at: f64,
    #[serde(default)]
    pub expires_at: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Feed {
    pub latest: Option<Announcement>,
    pub card: Option<Announcement>,
}

pub type Feeds = BTreeMap<String, Feed>;

/// Codex resets come from their own feed, which can also carry a future schedule.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Signal {
    pub scheduled: Option<Schedule>,
    pub latest: Option<Announcement>,
    pub checked_at: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PublicCard {
    #[serde(rename = "expiresAt")]
    pub expires_at: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Provider {
    pub id: String,
    pub name: String,
    pub status: String,
    pub windows: Vec<Quota>,
    #[serde(skip)]
    pub banked: Option<Banked>,
    pub bank_plan: Option<BankPlan>,
    pub public_card: Option<PublicCard>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Event {
    pub id: String,
    pub provider: String,
    pub kind: String,
    pub at: f64,
    pub duration_minutes: Option<i64>,
    pub from: Option<f64>,
    pub to: Option<f64>,
    pub budget_from: Option<f64>,
    pub budget_to: Option<f64>,
    pub count: Option<i64>,
    pub expires_at: Option<f64>,
    pub reset_at: Option<f64>,
    pub left: Option<f64>,
    pub runs_out_at: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Reading {
    pub remaining: f64,
    pub reset_at: f64,
    pub budget: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Baseline {
    pub windows: BTreeMap<String, Reading>,
    pub cards: Option<i64>,
    /// Missing until a feed was first read; null when that feed had nothing.
    #[serde(deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    pub seen: Option<Option<String>>,
    pub explained_by: Option<String>,
    pub used_card: Option<String>,
    pub scheduled: Option<f64>,
    pub reminded_of: Option<f64>,
}

fn present<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Option<String>>, D::Error> {
    Option::deserialize(d).map(Some)
}

pub type Baselines = BTreeMap<String, Baseline>;

pub fn parse_announcements(body: &Value, now: f64) -> Feeds {
    let mut out = Feeds::new();
    for (key, id) in [("claude", "claude"), ("gemini", "antigravity")] {
        let Some(events) = body["providers"][key]["events"].as_array() else { continue };
        let mut resets: Vec<Announcement> = events
            .iter()
            .filter(|e| e["kind"] == "reset" && e["resetCoverage"].is_null())
            .filter(|e| e["url"].as_str().is_some_and(|u| u.starts_with("https://")))
            .filter_map(|e| {
                Some(Announcement {
                    id: e["id"].as_str().map(str::to_owned).unwrap_or_else(|| e["id"].to_string()),
                    kind: if e["resetType"] == "banked" { "banked" } else { "regular" }.into(),
                    at: epoch_ms(&e["date"]).filter(|at| *at <= now)?,
                    expires_at: epoch_ms(&e["usableUntil"]),
                })
            })
            .collect();
        resets.sort_by(|a, b| b.at.total_cmp(&a.at));
        let card = resets.iter().find(|e| e.kind == "banked" && e.expires_at.is_some_and(|t| t > now)).cloned();
        if let Some(latest) = resets.into_iter().next() {
            out.insert(id.into(), Feed { latest: Some(latest), card });
        }
    }
    out
}

/// Only a structured future schedule from the canonical account is actionable, and always conditional.
pub fn parse_signal(body: &Value, now: f64) -> Signal {
    let data = &body["data"];
    let source = |entry: &Value| {
        let url = entry["source"]["url"].as_str()?;
        let post = url.strip_prefix("https://x.com/thsottiaux/status/")?;
        let author = entry["source"]["author"].as_str()?;
        (author.eq_ignore_ascii_case("thsottiaux") && !post.is_empty() && post.bytes().all(|b| b.is_ascii_digit()))
            .then(|| url.to_owned())
    };
    let first = |values: [&Value; 3]| values.into_iter().find(|v| !v.is_null()).and_then(epoch_ms);

    let entry = &data["scheduled_reset"];
    let at = first([&entry["scheduled_at"], &entry["expected_at"], &entry["reset_at"]]);
    let announced = first([&entry["announced_at"], &body["meta"]["generated_at"], &Value::Null]);
    let scheduled = match (source(entry), at, announced) {
        (Some(url), Some(at), Some(said)) if at > now && at < now + 7.0 * DAY && said <= now && said > now - 7.0 * DAY => {
            Some(Schedule { at, url })
        }
        _ => None,
    };
    let entry = &data["latest_reset"];
    let latest = source(entry).and_then(|url| {
        Some(Announcement {
            id: url,
            kind: if entry["reset_type"] == "banked" { "banked" } else { "regular" }.into(),
            at: epoch_ms(&entry["announced_at"])?,
            expires_at: None,
        })
    });
    Signal { scheduled, latest, checked_at: now }
}

/// A failed request must not make a known schedule, and today's plan with it, come and go.
pub fn keep_signal(fresh: Option<Signal>, previous: Option<Signal>, now: f64) -> Option<Signal> {
    fresh.or_else(|| {
        let old = previous?;
        let scheduled = Some(old.scheduled.filter(|s| s.at > now)?);
        Some(Signal { scheduled, latest: None, checked_at: old.checked_at })
    })
}

fn longest<'a>(windows: impl IntoIterator<Item = &'a Quota>) -> Option<&'a Quota> {
    windows.into_iter().fold(None, |best: Option<&Quota>, w| match best {
        Some(b) if b.minutes() >= w.minutes() => Some(b),
        _ => Some(w),
    })
}

/// Compare the account's new reading with the last real one and say why the plan changed.
/// Only the account's own numbers count as a reset; an announcement alone is reported as just that.
/// `scheduled` is `None` when the feed could not be read, and `Some(None)` when no reset is planned.
pub fn detect_events(
    providers: &[Provider],
    feeds: Option<&Feeds>,
    scheduled: Option<Option<f64>>,
    baseline: Option<&Baselines>,
    events: &[Event],
    now: f64,
) -> (Baselines, Vec<Event>) {
    let mut next = baseline.cloned().unwrap_or_default();
    let mut found: Vec<Event> = Vec::new();

    for p in providers {
        let old = baseline.and_then(|b| b.get(&p.id));
        let current = next.entry(p.id.clone()).or_default();
        let feed = feeds.and_then(|f| f.get(&p.id));
        let latest = feed.and_then(|f| f.latest.as_ref());
        let card = feed.and_then(|f| f.card.as_ref());
        let codex = p.id == "codex";
        let none_planned = codex && scheduled == Some(None);
        let scheduled = scheduled.flatten().filter(|_| codex);
        let live = p.status == "live";
        let count = p.banked.as_ref().filter(|_| live).map(|b| b.count);
        let event = |kind: &str| Event {
            id: format!("{}:{kind}:{now}", p.id),
            provider: p.id.clone(),
            kind: kind.into(),
            at: now,
            ..Default::default()
        };

        if let Some(old) = old {
            let risen = longest(p.windows.iter().filter(|w| {
                live && old.windows.get(&w.id).is_some_and(|before| {
                    // A short window coming back on time is routine.
                    w.remaining - before.remaining >= 5.0 && (before.reset_at > now || w.minutes() > 1440)
                })
            }));
            if let Some(w) = risen {
                let before = &old.windows[&w.id];
                let announced = latest.filter(|l| {
                    l.kind == "regular" && l.at > now - 3.0 * DAY && old.explained_by.as_ref() != Some(&l.id)
                });
                let unused = card.filter(|c| old.used_card.as_ref() != Some(&c.id));
                let kind = if before.reset_at <= now {
                    "natural"
                } else if count.is_some_and(|c| old.cards.is_some_and(|o| o > c)) {
                    "card"
                } else if let Some(l) = announced {
                    current.explained_by = Some(l.id.clone());
                    "announced"
                } else if let Some(c) = unused {
                    current.used_card = Some(c.id.clone());
                    "card-likely"
                } else {
                    "early"
                };
                found.push(Event {
                    duration_minutes: w.duration_minutes,
                    from: Some(before.remaining),
                    to: Some(w.remaining),
                    budget_from: before.budget,
                    budget_to: w.budget(),
                    ..event(kind)
                });
                if codex {
                    current.scheduled = None;
                }
            } else {
                let main = longest(&p.windows);
                let budget_from = main.and_then(|w| old.windows.get(&w.id)).and_then(|r| r.budget);
                let budget_to = main.and_then(Quota::budget);
                let just_reset = events.iter().any(|e| {
                    e.provider == p.id && e.to.is_some() && e.kind != "natural" && e.at > now - DAY / 2.0
                });
                let news = latest.filter(|l| {
                    old.seen.as_ref().is_some_and(|seen| seen.as_ref() != Some(&l.id)) && l.at > now - 2.0 * DAY && !just_reset
                });
                if count.is_some_and(|c| old.cards.is_some_and(|o| c > o)) {
                    let expires_at = p.bank_plan.as_ref().and_then(|b| b.expires_at);
                    found.push(Event { count, expires_at, budget_from, budget_to, ..event("card-added") });
                } else if let Some(l) = news {
                    let kind = if l.kind == "banked" { "card-announced" } else { "announcement" };
                    found.push(Event { expires_at: l.expires_at, ..event(kind) });
                } else if scheduled.is_some() && scheduled != old.scheduled {
                    found.push(Event { reset_at: scheduled, budget_from, budget_to, ..event("scheduled") });
                } else if let Some(at) = old.scheduled.filter(|_| codex) {
                    let kind = if at < now - HOUR / 2.0 {
                        Some("schedule-missed")
                    } else if at > now && none_planned {
                        Some("schedule-cancelled")
                    } else {
                        None
                    };
                    if let Some(kind) = kind {
                        found.push(Event { reset_at: Some(at), budget_from, budget_to, ..event(kind) });
                        current.scheduled = None;
                    }
                }

                let crossed = |w: &&Quota, limit: f64| {
                    live && w.remaining <= limit && old.windows.get(&w.id).is_some_and(|before| before.remaining > limit)
                };
                let empty = longest(p.windows.iter().filter(|w| crossed(w, 0.0)));
                let low = longest(p.windows.iter().filter(|w| w.remaining > 0.0 && crossed(w, 10.0)));
                if let Some(w) = empty.or(low) {
                    found.push(Event {
                        duration_minutes: w.duration_minutes,
                        left: Some(w.remaining),
                        reset_at: Some(w.reset_at),
                        runs_out_at: w.runs_out_at(),
                        ..event(if empty.is_some() { "empty" } else { "low" })
                    });
                }
            }
        }

        // One reminder in the last half day of a credit, whether the account holds it or it was only announced.
        let held = p.bank_plan.as_ref().and_then(|b| b.expires_at);
        let public = card.filter(|c| current.used_card.as_ref() != Some(&c.id)).and_then(|c| c.expires_at);
        let expires_at = held.or(public).filter(|t| *t > now && *t - now <= DAY / 2.0);
        if expires_at.is_some() && current.reminded_of != expires_at {
            found.push(Event { expires_at, ..event(if held.is_some() { "card-expiring" } else { "public-card-expiring" }) });
            current.reminded_of = expires_at;
        }

        if live {
            for w in &p.windows {
                current.windows.insert(
                    w.id.clone(),
                    Reading { remaining: w.remaining, reset_at: w.reset_at, budget: w.budget() },
                );
            }
            current.cards = count.or(current.cards);
        }
        if let Some(l) = latest {
            current.seen = Some(Some(l.id.clone()));
        } else if feeds.is_some() && current.seen.is_none() {
            current.seen = Some(None);
        }
        current.scheduled = scheduled.or(current.scheduled);
    }

    let mut all: Vec<Event> = events.iter().filter(|e| e.at > now - DAY).cloned().chain(found).collect();
    all.drain(..all.len().saturating_sub(12));
    (next, all)
}
