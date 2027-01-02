//! Public reset announcements, and why an allowance changed. The rules match `src/resets.mjs`.

use crate::advice::{fresh, planning_risk, depleting};
use crate::plan::{epoch_ms, BankPlan, Banked, Quota, Schedule};
use crate::when::{DAY, HOUR, MINUTE};
use crate::reset_timing::{announcement_epoch,schedule_timing,withdrawn};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Announcement {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub revision: Option<String>,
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
    #[serde(skip)]
    pub banked: Option<Banked>,
    pub bank_plan: Option<BankPlan>,
    pub public_card: Option<PublicCard>,
    /// When an official post says the next reset comes. Shown, never budgeted.
    pub scheduled_reset: Option<f64>,
    pub scheduled_reset_precision: Option<String>,
    pub scheduled_reset_estimate: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scheduled_reset_estimate_through: Option<f64>,
    pub announcement_scenario: Option<AnnouncementScenario>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub announcement_seen: Option<AnnouncementSeen>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub observed_cards: Option<CardObservation>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnnouncementScenario {
    pub at: f64,
    #[serde(default)]
    pub exact: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub estimated: bool,
    pub url: String,
    pub superseded: bool,
    pub global: bool,
    pub valid_until: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retired_reset_at: Option<f64>,
}

/// Public announcement identity and first sighting; never an account identifier.
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(rename_all="camelCase")]
pub struct AnnouncementSeen {pub url:String,pub at:f64,pub first_seen_at:f64}
pub fn announcement_observation(schedule:Option<&Schedule>,previous:Option<&Provider>,now:f64)->Option<AnnouncementSeen>{
    let s=schedule.filter(|s|s.at.is_finite()&&!s.url.is_empty())?;
    let first_seen_at=previous.and_then(|p|p.announcement_seen.as_ref())
        .filter(|a|a.url==s.url&&a.at==s.at&&a.first_seen_at.is_finite()&&a.first_seen_at>0.&&a.first_seen_at<=now)
        .map_or(now,|a|a.first_seen_at);
    Some(AnnouncementSeen{url:s.url.clone(),at:s.at,first_seen_at})
}

/// Count from the actual selected account batch, not a durable notification baseline.
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(rename_all="camelCase")]
pub struct CardObservation{pub count:i64,pub observed_at:f64}
pub fn observe_cards(provider:&Provider,now:f64)->Option<CardObservation>{
    let count=provider.banked.as_ref().map(|b|b.count).filter(|c|*c>=0)?;
    let mut weeks=provider.windows.iter().filter(|w|w.duration_minutes==Some(10080));
    let w=weeks.next().filter(|_|weeks.next().is_none())?;
    (provider.id=="codex"&&provider.status=="live"&&fresh(w,now)&&!w.reset_unknown)
        .then_some(CardObservation{count,observed_at:w.observed_at})
}

/// Display-only conditional scenario; does not touch any account quota or forecast.
pub fn announcement_scenario(provider:&Provider,schedule:Option<&Schedule>,previous:Option<&Provider>,now:f64)->Option<AnnouncementScenario>{
    let schedule=schedule.filter(|s|provider.id=="codex"&&s.at>now)?;
    let checked=schedule.checked_at.filter(|t|t.is_finite()&&*t<=now).unwrap_or(f64::NAN);
    let exact=checked.is_finite()&&schedule.precision.as_deref()==Some("exact")&&schedule.scenario_eligible;
    let old=previous.filter(|p|p.scheduled_reset==Some(schedule.at)).and_then(|p|p.announcement_scenario.as_ref()).filter(|s|s.url==schedule.url);
    let inferred=schedule.estimate_at.filter(|t|checked.is_finite()&&schedule.scenario_eligible&&schedule.precision.as_deref()==Some("by")&&t.is_finite()&&*t<schedule.at);
    let estimated=!exact&&(inferred.is_some()||old.is_some_and(|s|s.estimated));
    let at=if estimated{inferred.or_else(||old.filter(|s|s.estimated).map(|s|s.at)).unwrap_or(schedule.at)}else{schedule.at};
    let mut weeks=provider.windows.iter().filter(|w|w.duration_minutes==Some(10080));
    let w=weeks.next().filter(|_|weeks.next().is_none());
    let first_seen=previous.and_then(|p|p.announcement_seen.as_ref()).filter(|a|a.url==schedule.url&&a.at==schedule.at&&
        a.first_seen_at.is_finite()&&a.first_seen_at>0.&&a.first_seen_at<=now).map(|a|a.first_seen_at);
    let old_cards=previous.and_then(|p|p.observed_cards.as_ref());
    let cards=observe_cards(provider,now);
    let continuous=previous.filter(|p|p.status=="live"&&provider.status=="live")
        .and_then(|p|w.and_then(|w|p.windows.iter().find(|b|b.id==w.id&&b.duration_minutes==Some(10080)).map(|b|(w,b))))
        .filter(|(w,b)|fresh(w,now)&&!w.reset_unknown&&!b.reset_unknown&&b.observed_at.is_finite()&&b.observed_at>0.&&
            w.observed_at>=b.observed_at&&w.observed_at-b.observed_at<15.*MINUTE&&b.reset_at.is_finite()&&(0.0..=100.0).contains(&b.remaining));
    let context=continuous.zip(first_seen).filter(|((_,b),_)|checked.is_finite()&&now-checked<15.*MINUTE&&
        old_cards.zip(cards.as_ref()).is_some_and(|(old,new)|old.observed_at==b.observed_at&&old.count>=0&&new.count>=old.count));
    // Strong proof is required once; missing or stale data must not erase it. A
    // different freshly observed epoch revokes it, as does changing public URL/deadline.
    let proved=old.filter(|s|s.superseded).and_then(|s|s.retired_reset_at).filter(|t|t.is_finite()&&*t>now);
    let changed_epoch=proved.zip(w).is_some_and(|(at,w)|provider.status=="live"&&fresh(w,now)&&!w.reset_unknown&&(w.reset_at-at).abs()>120_000.);
    let retained=proved.filter(|_|!changed_epoch);
    let renewed=context.filter(|((w,b),first)|{
        let cycle_start=w.reset_at-7.*DAY;
        !changed_epoch&&(exact||estimated||schedule.precision.as_deref()==Some("by"))&&w.observed_at>b.observed_at&&b.reset_at>now+MINUTE&&
        w.reset_at>b.reset_at+120_000.&&w.observed_at>*first&&cycle_start>*first&&cycle_start<=w.observed_at&&
        w.observed_at-cycle_start<15.*MINUTE&&w.remaining>=95.&&w.remaining-b.remaining>=5.
    }).map(|((w,_),_)|w.reset_at);
    let retired_reset_at=retained.or(renewed);
    let superseded=retired_reset_at.is_some();
    if !exact&&!estimated&&!superseded{return None;}
    let valid_until=w.filter(|w|(exact||inferred.is_some())&&at>now&&provider.status=="live"&&!superseded&&!w.reset_unknown&&
        w.observed_at.is_finite()&&w.observed_at<=now&&w.reset_at>at&&(0.0..=100.0).contains(&w.remaining))
        .map_or(0.0,|w|at.min(checked+15.*MINUTE).min(w.observed_at+15.*MINUTE));
    Some(AnnouncementScenario{at,exact,estimated,url:schedule.url.clone(),superseded,global:schedule.global,valid_until,retired_reset_at})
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
    #[serde(skip_serializing_if="Option::is_none")]
    pub schedule_precision: Option<String>,
    #[serde(skip_serializing_if="Option::is_none")]
    pub schedule_estimate: Option<f64>,
    #[serde(skip_serializing_if="Option::is_none")]
    pub schedule_estimate_through: Option<f64>,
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
    #[serde(skip_serializing_if="Option::is_none")]
    pub schedule_precision: Option<String>,
    pub reminded_of: Option<f64>,
}

fn present<'de, D: Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Option<Option<T>>, D::Error> {
    Option::deserialize(d).map(Some)
}

pub type Baselines = BTreeMap<String, Baseline>;

/// Small status pages that follow the official accounts, one per provider.
pub const PAGES: [&str; 3] = ["codex", "claude", "antigravity"];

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
            url: Some(url.clone()),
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
    let raw_said=announcement_epoch(first(next, &["announced_at", "observed_at", "announcedAt"]));
    let said=raw_said.unwrap_or(now);
    // Only a dated, official and recent promise of a real reset is worth telling.
    let scheduled = link(next, &["tweet_url", "url"]).and_then(|url| {
        let at = announcement_epoch(first(next, &["scheduled_for", "expectedBy", "scheduled_at", "expected_at"]))?;
        let (precision,mut estimate_at)=schedule_timing(id,next,last,latest.as_ref().map(|l|l.at).filter(|_|announcement_epoch(first(last,&["announced_at","timestamp"])).is_some()),latest.as_ref().is_some_and(|l|l.kind=="regular"),link(last,&["url"]).as_deref(),at,said,now);
        let mut estimate_through=None;
        if precision=="by" {
            let estimate=&next["estimate"];
            if let (Some(from),Some(through))=(announcement_epoch(&estimate["from"]),announcement_epoch(&estimate["through"])) {
                if from<through && through<=at && (next["start"].is_null() || announcement_epoch(&next["start"]).is_some_and(|start|start<=from)) {
                    estimate_at=Some(from);
                    estimate_through=Some(through);
                }
            }
        }
        let inactive = next["status"].as_str().is_some_and(|s|
            ["possible","cancelled","canceled","withdrawn","revoked","aborted"].contains(&s.trim().to_ascii_lowercase().as_str())) || withdrawn(next);
        let is_plain = !is_banked(next) && !inactive;
        let in_time = at > now && at < now + 7.0 * DAY && said <= now && said > now - 7.0 * DAY;
        let broad = |v: &Value| v.is_null() || v.as_str().is_some_and(|x|
            ["global","all","everyone","all accounts","all users"].contains(&x.to_ascii_lowercase().as_str()));
        let scenario_eligible = raw_said.is_some() && (precision=="exact" || precision=="by"&&estimate_at.is_some()) && id == "codex" &&
            ["regular","global"].contains(&first(next, &["reset_type","type"]).as_str().unwrap_or("")) &&
            ["scheduled","announced","confirmed"].contains(&next["status"].as_str().unwrap_or("")) &&
            ["scope","plans","tiers","eligible_plans","eligiblePlans","membership"]
                .iter().all(|k| broad(&next[*k])) &&
            ["excluded_plans","excludedPlans"].iter().all(|k| next[*k].is_null() || next[*k].as_array().is_some_and(|v| v.is_empty())) &&
            !explicit_restriction(next);
        let global = first(next, &["reset_type","type"]) == "global" ||
            next["scope"].as_str().is_some_and(|x| ["global","all","everyone","all accounts","all users"].contains(&x.to_ascii_lowercase().as_str()));
        (is_plain && in_time).then_some(Schedule { at, url, estimate_through, allowed:None, checked_at: Some(now), scenario_eligible, global, precision:Some(precision.into()), estimate_at:raw_said.and(estimate_at) })
    });
    Feed { revision:None, latest, card, scheduled: Some(scheduled) }
}

pub(crate) fn recent_feed(id:&str, data:&Value, old:Option<&Feed>, now:f64)->Option<Feed> {
    use serde_json::json;
    let mut latest=Value::Null;
    let mut next=Value::Null;
    let mut latest_at=0.;
    let mut deadline=f64::INFINITY;
    for event in data["events"].as_array()? {
        let banked=event["type"]=="reset_credit";
        if !banked && event["type"]!="direct_reset" {continue;}
        let Some(post)=event["posts"].as_array().and_then(|posts|posts.iter().find(|p|
            p["url"].as_str().is_some_and(|url|is_official(id,url)))) else {continue};
        let info=&event["presentation"];
        if event["status"]=="confirmed" || info["phase"]=="in_progress" {
            let Some(at)=[&info["receipt"]["observed"]["from"],&event["confirmedAt"],&info["startedAt"],&event["createdAt"]]
                .into_iter().find_map(announcement_epoch).filter(|t|*t<=now && *t>latest_at) else {continue};
            latest_at=at;
            let prior=old.and_then(|f|f.latest.as_ref()).filter(|a|a.url.as_deref()==post["url"].as_str());
            latest=json!({"id":prior.map_or_else(||event["id"].clone(),|a|json!(a.id)), "url":post["url"],
                "announced_at":at,"type":if banked{"banked"}else{"regular"},"usable_until":info["redeemBefore"]});
            continue;
        }
        if banked || event["status"]!="announced" || info["expired"]==true || info["formUnclear"]==true {continue;}
        // A later post in the same story can take the promise back.
        let posted=|p:&Value|announcement_epoch(&p["publishedAt"]);
        if event["posts"].as_array().is_some_and(|posts|posts.iter().any(|p|p["url"].as_str().is_some_and(|url|is_official(id,url)) &&
            withdrawn(&json!({"text":p["originalText"]})) &&
            !posted(p).zip(posted(post)).is_some_and(|(denied,said)|denied<said))) {continue;}
        let schedule=&event["schedule"];
        let exact=schedule["precision"]=="exact";
        let end=if exact {&schedule["from"]} else if schedule["through"].is_null() {&event["estimate"]["through"]} else {&schedule["through"]};
        let Some(at)=announcement_epoch(end).filter(|t|*t>now && *t<deadline) else {continue};
        deadline=at;
        let nonempty=|a:&Value,b:&Value|[a,b].into_iter().filter_map(Value::as_str).find(|s|!s.is_empty()).map(str::to_owned);
        next=json!({"status":"announced","type":"regular","announced_at":if post["publishedAt"].is_null(){&event["createdAt"]}else{&post["publishedAt"]},
            "scheduled_for":end,"precision":if exact{"exact"}else{"by"},"url":post["url"],"text":post["originalText"],
            "scope":nonempty(&info["scopeLabel"],&event["scope"]),"plans":nonempty(&info["audienceZh"],&info["exceptionsZh"]),
            "estimate":event["estimate"],"start":schedule["from"]});
    }
    let mut feed=parse_announcement(id,&json!({"latest":latest,"scheduled_reset":next}),old,now);
    feed.revision=data["revision"].as_str().map(str::to_owned);
    Some(feed)
}

/// A page that could not be read keeps what it said before, while that still holds.
pub fn keep_announcement(previous: Option<&Feed>, now: f64) -> Feed {
    let old = previous.cloned().unwrap_or_default();
    Feed {
        revision: old.revision,
        latest: old.latest,
        card: old.card.filter(|c| c.expires_at.is_some_and(|t| t > now)),
        scheduled: old.scheduled.flatten().filter(|s| s.at > now).map(|mut s| {
            if s.precision.is_none(){s.precision=Some("unknown".into());}
            s.scenario_eligible&=s.precision.as_deref()==Some("exact")||s.precision.as_deref()==Some("by")&&s.estimate_at.is_some_and(|t|t.is_finite()&&t<s.at);
            s.estimate_at=s.estimate_at.filter(|t|s.precision.as_deref()==Some("by")&&t.is_finite()&&*t<s.at);
            Some(s)
        }),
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
    if !providers.iter().any(|p| p.id == "gemini" && !p.windows.is_empty()) {
        next.remove("gemini");
    }
    let mut found: Vec<Event> = Vec::new();

    for p in providers {
        if p.id == "gemini" && p.windows.is_empty() {
            continue;
        }
        let old = baseline.and_then(|b| b.get(&p.id));
        let current = next.entry(p.id.clone()).or_default();
        if p.id=="antigravity" && p.primary_observed_at.is_some() {
            current.windows.retain(|id,_|p.windows.iter().any(|w| &w.id==id));
        }
        let feed = feeds.and_then(|f| f.get(&p.id));
        let latest = feed.and_then(|f| f.latest.as_ref());
        let card = feed.and_then(|f| f.card.as_ref());
        let promise = feed.and_then(|f| f.scheduled.as_ref());
        let retired=p.scheduled_reset_estimate_through.is_some_and(|t|t<=now) ||
            p.id=="codex"&&p.announcement_scenario.as_ref().is_some_and(|s|s.superseded||s.estimated&&p.scheduled_reset_estimate_through.unwrap_or(s.at)<=now);
        let none_planned = !retired&&promise == Some(&None);
        let schedule=promise.and_then(|s|s.as_ref()).filter(|_|!retired);
        let scheduled=schedule.map(|s|s.at);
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
            let refilled = |w: &&Quota| {
                // Use the same freshness rule as the stored baseline. A live
                // Claude desktop provider may still contain a 15–30m-old
                // reading, which must not report the same reset every refresh.
                live && fresh(w,now) && old.windows.get(&w.id).is_some_and(|before| {
                    // A short window coming back on time is routine.
                    w.remaining - before.remaining >= 5.0 && (!on_time(w) || w.minutes() > 1440)
                })
            };
            if let Some(w) = longest(p.windows.iter().filter(refilled)) {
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
                current.scheduled = None; current.schedule_precision=None;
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
                    found.push(Event { reset_at: scheduled, schedule_precision:Some(schedule.and_then(|s|s.precision.clone()).unwrap_or_else(||"unknown".into())), schedule_estimate:schedule.and_then(|s|s.estimate_at), schedule_estimate_through:schedule.and_then(|s|s.estimate_through), budget_from, budget_to, ..event("scheduled") });
                } else if let Some(at) = old.scheduled {
                    let kind = if !retired && at < now - HOUR / 2.0 {
                        Some("schedule-missed")
                    } else if at > now && none_planned {
                        Some("schedule-cancelled")
                    } else {
                        None
                    };
                    if let Some(kind) = kind {
                        if kind=="schedule-missed"&&old.schedule_precision.as_deref()==Some("exact") || kind=="schedule-cancelled"&&old.schedule_precision.as_deref().is_some_and(|p|p!="unknown") {
                            found.push(Event { reset_at: Some(at), schedule_precision:old.schedule_precision.clone(), budget_from, budget_to, ..event(kind) });
                        }
                        current.scheduled = None; current.schedule_precision=None;
                    }
                }
            }

            // A refill in one window must not consume another window's warning.
            let crossed = |w: &&Quota| live && !refilled(w) && old.windows.contains_key(&w.id) && planning_risk(p,w,now)>last_risk(w);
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
        if retired {current.scheduled=None;current.schedule_precision=None;}
        if let Some(s)=schedule {current.scheduled=Some(s.at);current.schedule_precision=Some(s.precision.clone().unwrap_or_else(||"unknown".into()));}
    }

    let mut all: Vec<Event> = events.iter().filter(|e| e.at > now - DAY).cloned().chain(found).collect();
    all.drain(..all.len().saturating_sub(12));
    (next, all)
}
