//! Public reset announcements, and why an allowance changed. The rules match `src/resets.mjs`.

use crate::advice::{fresh, planning_risk, depleting};
use crate::plan::{epoch_ms, BankPlan, Banked, Quota, Schedule};
use crate::when::{DAY, HOUR, MINUTE};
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
    /// Missing when the page could not be read; null when it promises nothing.
    #[serde(deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    pub scheduled: Option<Option<Schedule>>,
}

pub type Feeds = BTreeMap<String, Feed>;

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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub primary_observed_at: Option<f64>,
    /// Antigravity-only time/conflict evidence; no historical quota balance.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub antigravity_order: BTreeMap<String, WindowOrder>,
    #[serde(skip)]
    pub banked: Option<Banked>,
    pub bank_plan: Option<BankPlan>,
    pub public_card: Option<PublicCard>,
    /// When an official post says the next reset comes. Shown, never budgeted.
    pub scheduled_reset: Option<f64>,
    pub announcement_scenario: Option<AnnouncementScenario>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WindowOrder {
    pub observed_at: f64,
    pub reset_at: f64,
    pub conflicted: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnnouncementScenario {
    pub at: f64,
    pub url: String,
    pub superseded: bool,
    pub global: bool,
    pub valid_until: f64,
}

/// Display-only conditional scenario; does not touch any account quota or forecast.
pub fn announcement_scenario(provider: &Provider, schedule: Option<&Schedule>, previous: Option<&Provider>, now: f64) -> Option<AnnouncementScenario> {
    let schedule = schedule.filter(|s| provider.id == "codex" && s.scenario_eligible && s.at > now)?;
    let checked = schedule.checked_at.filter(|t| t.is_finite() && *t <= now)?;
    let old = previous.and_then(|p| p.announcement_scenario.as_ref())
        .filter(|s| s.at == schedule.at && s.url == schedule.url);
    let mut weeks = provider.windows.iter().filter(|w| w.duration_minutes == Some(10080));
    let w = weeks.next().filter(|_| weeks.next().is_none());
    let superseded = old.is_some_and(|s| s.superseded) || previous.is_some_and(|p|
        p.scheduled_reset == Some(schedule.at) && (p.announcement_scenario.is_none() || old.is_some()) && provider.status == "live" &&
        w.is_some_and(|w| p.windows.iter().find(|x| x.id == w.id).is_some_and(|before|
            w.observed_at > before.observed_at && ((w.reset_at - before.reset_at).abs() > 120_000.0 ||
            (w.remaining >= 95.0 && w.remaining - before.remaining >= 20.0)))));
    let valid_until = w.filter(|w| provider.status == "live" && !superseded && !w.reset_unknown &&
        w.observed_at.is_finite() && w.observed_at <= now && w.reset_at > schedule.at &&
        (0.0..=100.0).contains(&w.remaining)).map_or(0.0, |w|
            schedule.at.min(checked + 15.0*MINUTE).min(w.observed_at + 15.0*MINUTE));
    Some(AnnouncementScenario { at: schedule.at, url: schedule.url.clone(), superseded, global: schedule.global, valid_until })
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Event {
    pub id: String,
    pub provider: String,
    pub kind: String,
    pub at: f64,
    pub duration_minutes: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub window_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub window_reset_at: Option<f64>,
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
    pub risk: Option<u8>,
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

fn present<'de, D: Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Option<Option<T>>, D::Error> {
    Option::deserialize(d).map(Some)
}

pub type Baselines = BTreeMap<String, Baseline>;

/// Small status pages that follow the official accounts, one per provider.
pub const PAGES: [(&str, &str); 3] =
    [("codex", "codex-resets.com"), ("claude", "claude-reset.com"), ("antigravity", "antigravity-resets.com")];

/// Whether a link leads to a post by the provider itself. Nothing else on those pages counts.
fn is_official(id: &str, url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else { return false };
    let post_by = |rest: &str, names: &[&str]| {
        let number = names.iter().find_map(|name| rest.strip_prefix(&format!("x.com/{name}/status/")));
        number.is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    };
    match id {
        "codex" => post_by(rest, &["thsottiaux"]),
        "claude" => {
            let Some((host, _)) = rest.split_once('/') else { return false };
            let part_of = |site: &str| {
                host.strip_suffix(site).is_some_and(|sub| {
                    sub.is_empty() || sub.strip_suffix('.').is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_lowercase()))
                })
            };
            host == "x.com" || part_of("claude.com") || part_of("anthropic.com")
        }
        _ => post_by(&rest.to_ascii_lowercase(), &["_mohansolo", "antigravity"]),
    }
}

/// Only explicit plan restrictions, not an incidental historical plan name.
fn explicit_restriction(next: &Value)->bool {
    let plan = |x: &str| ["plus","pro","free","team","business","enterprise","edu","go","starter","everyone","all"].contains(&x);
    [&next["text"],&next["tweet_text"],&next["tweetText"],&next["source"]["text"],&next["source"]["tweet_text"],&next["source"]["tweetText"]]
        .into_iter().filter_map(Value::as_str).any(|text| {
            let text=text.to_ascii_lowercase();
            let words:Vec<_>=text.split(|c:char| !c.is_ascii_alphanumeric()).filter(|x| !x.is_empty()).collect();
            let plan_at = |mut i: usize| {
                while words.get(i).is_some_and(|w| ["the","chatgpt","codex"].contains(w)) { i+=1; }
                words.get(i).is_some_and(|w| plan(w))
            };
            let target_at = |i: usize| words.get(i).is_some_and(|w| ["to","for"].contains(w)) && plan_at(i+1);
            words.iter().enumerate().any(|(i,t)| {
                let a=words.get(i+1).copied().unwrap_or("");
                let b=words.get(i+2).copied().unwrap_or("");
                (plan(t) && (a=="only" || ["users","members","accounts","plan","subscribers"].contains(&a) && b=="only")) ||
                (*t=="only" && (plan_at(i+1) || target_at(i+1) || a=="available" && target_at(i+2))) ||
                (*t=="not" && (a=="for" && plan_at(i+2) || a=="all" || a=="available" && target_at(i+2))) ||
                (["limited","restricted","reserved","exclusive","exclusively"].contains(t) && target_at(i+1)) ||
                (["except","excluding","exclude","excludes"].contains(t) && (plan_at(i+1) || target_at(i+1)))
            })
        })
}

/// Both shapes of page in one: what was posted last, a public credit still usable, and a reset promised for later.
pub fn parse_announcement(id: &str, body: &Value, previous: Option<&Feed>, now: f64) -> Feed {
    fn first<'a>(entry: &'a Value, names: &[&str]) -> &'a Value {
        names.iter().map(|name| &entry[*name]).find(|v| !v.is_null()).unwrap_or(&Value::Null)
    }
    let data = if body["data"].is_null() { body } else { &body["data"] };
    let link = |entry: &Value, names: &[&str]| {
        let source = &entry["source"]["url"];
        let url = if source.is_null() { first(entry, names) } else { source };
        url.as_str().filter(|url| is_official(id, url)).map(str::to_owned)
    };
    let is_banked = |entry: &Value| first(entry, &["reset_type", "type"]) == "banked";

    let last = first(data, &["latest_reset", "latest"]);
    let latest = link(last, &["url"]).and_then(|url| {
        Some(Announcement {
            id: match &last["id"] {
                Value::Null => url,
                Value::String(id) => id.clone(),
                other => other.to_string(),
            },
            kind: if is_banked(last) { "banked" } else { "regular" }.into(),
            at: epoch_ms(first(last, &["announced_at", "timestamp"])).filter(|at| *at <= now)?,
            expires_at: epoch_ms(&last["usable_until"]),
        })
    });
    // The account itself knows its Codex credits. Elsewhere a credit outlives the next plain reset.
    let card = [latest.as_ref().filter(|l| l.kind == "banked"), previous.and_then(|p| p.card.as_ref())]
        .into_iter()
        .flatten()
        .find(|c| id != "codex" && c.expires_at.is_some_and(|t| t > now))
        .cloned();

    let next = first(data, &["scheduled_reset", "upcomingReset"]);
    let said = epoch_ms(first(next, &["announced_at", "observed_at", "announcedAt"])).unwrap_or(now);
    // Only a dated, official and recent promise of a real reset is worth telling.
    let scheduled = link(next, &["tweet_url", "url"]).and_then(|url| {
        let at = epoch_ms(first(next, &["scheduled_for", "expectedBy", "scheduled_at", "expected_at"]))?;
        let inactive = next["status"].as_str().is_some_and(|s|
            ["possible","cancelled","canceled","withdrawn","revoked","aborted"].contains(&s.trim().to_ascii_lowercase().as_str()));
        let is_plain = !is_banked(next) && !inactive;
        let in_time = at > now && at < now + 7.0 * DAY && said <= now && said > now - 7.0 * DAY;
        let broad = |v: &Value| v.is_null() || v.as_str().is_some_and(|x|
            ["global","all","everyone","all accounts","all users"].contains(&x.to_ascii_lowercase().as_str()));
        let scenario_eligible = id == "codex" &&
            ["regular","global"].contains(&first(next, &["reset_type","type"]).as_str().unwrap_or("")) &&
            ["scheduled","announced","confirmed"].contains(&next["status"].as_str().unwrap_or("")) &&
            ["scope","plans","tiers","eligible_plans","eligiblePlans","membership"]
                .iter().all(|k| broad(&next[*k])) &&
            ["excluded_plans","excludedPlans"].iter().all(|k| next[*k].is_null() || next[*k].as_array().is_some_and(|v| v.is_empty())) &&
            !explicit_restriction(next);
        let global = first(next, &["reset_type","type"]) == "global" ||
            next["scope"].as_str().is_some_and(|x| ["global","all","everyone","all accounts","all users"].contains(&x.to_ascii_lowercase().as_str()));
        (is_plain && in_time).then_some(Schedule { at, url, checked_at: Some(now), scenario_eligible, global })
    });
    Feed { latest, card, scheduled: Some(scheduled) }
}

/// A page that could not be read keeps what it said before, while that still holds.
pub fn keep_announcement(previous: Option<&Feed>, now: f64) -> Feed {
    let old = previous.cloned().unwrap_or_default();
    Feed {
        latest: old.latest,
        card: old.card.filter(|c| c.expires_at.is_some_and(|t| t > now)),
        scheduled: old.scheduled.flatten().filter(|s| s.at > now).map(Some),
    }
}

fn longest<'a>(windows: impl IntoIterator<Item = &'a Quota>) -> Option<&'a Quota> {
    windows.into_iter().fold(None, |best: Option<&Quota>, w| match best {
        Some(b) if b.minutes() >= w.minutes() => Some(b),
        _ => Some(w),
    })
}

/// Compare the account's new reading with the last real one and say why the plan changed.
/// Only the account's own numbers count as a reset; an announcement alone is reported as just that.
pub fn detect_events(
    providers: &[Provider],
    feeds: Option<&Feeds>,
    baseline: Option<&Baselines>,
    events: &[Event],
    now: f64,
) -> (Baselines, Vec<Event>) {
    let mut next = baseline.cloned().unwrap_or_default();
    let mut found: Vec<Event> = Vec::new();

    for p in providers {
        let old = baseline.and_then(|b| b.get(&p.id));
        let current = next.entry(p.id.clone()).or_default();
        if p.id=="antigravity" && p.primary_observed_at.is_some() {
            current.windows.retain(|id,_|p.windows.iter().any(|w| &w.id==id));
        }
        let feed = feeds.and_then(|f| f.get(&p.id));
        let latest = feed.and_then(|f| f.latest.as_ref());
        let card = feed.and_then(|f| f.card.as_ref());
        let promise = feed.and_then(|f| f.scheduled.as_ref());
        let none_planned = promise == Some(&None);
        let scheduled = promise.and_then(|s| s.as_ref()).map(|s| s.at);
        let live = p.status == "live";
        // Credits share the selected account reading's timestamp. Do not consume
        // their baseline before any of its windows is fresh, or a later
        // confirmed refill would lose its credit attribution.
        let count = p.banked.as_ref().filter(|_| live && p.windows.iter().any(|w| fresh(w,now))).map(|b| b.count);
        let last_risk = |w: &Quota| -> u8 {
            let Some(before) = old.and_then(|b| b.windows.get(&w.id)) else { return 0 };
            if before.reset_at<=now || (w.reset_at>before.reset_at+120000.0 && w.remaining>=before.remaining+5.0) { return 0; }
            before.risk.unwrap_or(if before.remaining==0.0 {3} else if before.remaining<=15.0 {2} else {0})
        };
        let event = |kind: &str| Event {
            id: format!("{}:{kind}:{now}", p.id),
            provider: p.id.clone(),
            kind: kind.into(),
            at: now,
            ..Default::default()
        };

        if let Some(old) = old {
            let announced = latest.filter(|l| {
                l.kind == "regular" && l.at > now - 3.0 * DAY && old.explained_by.as_ref() != Some(&l.id)
            });
            // Deadlines are rounded, and a reading may fall just before one.
            // An unknown one was probably reached, unless something else explains it.
            let on_time = |w: &Quota| {
                old.windows.get(&w.id).is_some_and(|before| before.reset_at <= now + MINUTE)
                    || w.reset_unknown && (announced.is_none() || w.minutes() <= 1440)
            };
            let risen = longest(p.windows.iter().filter(|w| {
                // Use the same freshness rule as the stored baseline. A live
                // Claude desktop provider may still contain a 15–30m-old
                // reading, which must not report the same reset every refresh.
                live && fresh(w,now) && old.windows.get(&w.id).is_some_and(|before| {
                    // A short window coming back on time is routine.
                    w.remaining - before.remaining >= 5.0 && (!on_time(w) || w.minutes() > 1440)
                })
            }));
            if let Some(w) = risen {
                let before = &old.windows[&w.id];
                let unused = card.filter(|c| old.used_card.as_ref() != Some(&c.id));
                let kind = if on_time(w) {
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
                    window_id: (p.id=="antigravity" && crate::sources::primary_antigravity_id(&w.id)).then(||w.id.clone()),
                    window_reset_at: (p.id=="antigravity" && crate::sources::primary_antigravity_id(&w.id)).then_some(w.reset_at),
                    from: Some(before.remaining),
                    to: Some(w.remaining),
                    budget_from: before.budget,
                    budget_to: w.budget(),
                    ..event(kind)
                });
                current.scheduled = None;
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
                } else if let Some(at) = old.scheduled {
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

                let crossed = |w: &&Quota| live && old.windows.contains_key(&w.id) && planning_risk(p,w,now)>last_risk(w);
                let highest = p.windows.iter().filter(crossed).map(|w| planning_risk(p,w,now)).max().unwrap_or(0);
                if let Some(w) = longest(p.windows.iter().filter(crossed).filter(|w| planning_risk(p,w,now)==highest)) {
                    let kind=match highest {3=>"empty",2=>"low",_=>"depleting"};
                    found.push(Event {
                        duration_minutes:w.duration_minutes, window_id:Some(w.id.clone()), window_reset_at:Some(w.reset_at),
                        left:Some(w.remaining), reset_at:w.known_reset(), runs_out_at:if depleting(w,now,true) {w.runs_out_at()} else {None},
                        ..event(kind)
                    });
                }
            }
        }

        // Only a held credit, confirmed by fresh account data; public news remains in detail.
        let held = p.bank_plan.as_ref().filter(|b| b.count>0 && live && p.windows.iter().any(|w| fresh(w,now))).and_then(|b| b.expires_at);
        let expires_at = held.filter(|t| *t > now && *t - now <= DAY / 2.0);
        if expires_at.is_some() && current.reminded_of != expires_at {
            found.push(Event { expires_at, ..event("card-expiring") });
            current.reminded_of = expires_at;
        }

        if live {
            for w in p.windows.iter().filter(|w| fresh(w,now)) {
                current.windows.insert(
                    w.id.clone(),
                    Reading { remaining: w.remaining, reset_at: w.reset_at, budget: w.budget(), risk: Some(last_risk(w).max(planning_risk(p,w,now))) },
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
