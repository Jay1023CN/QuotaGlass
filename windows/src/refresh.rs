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

pub fn assemble(readings: Readings, previous: Option<State>, history: &[Quota], now: f64) -> State {
    let previous = previous.unwrap_or_default().with_primary_antigravity(now);
    let Readings { mut providers, feeds } = readings;
    for p in &mut providers {
        let old = previous.providers.iter().find(|x| x.id == p.id);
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
        p.scheduled_reset_precision=schedule.and_then(|s|s.precision.clone());
        p.scheduled_reset_estimate=schedule.and_then(|s|s.estimate_at);
        p.announcement_scenario = announcement_scenario(p, schedule, old, now);
        p.announcement_seen=if p.id=="codex" {announcement_observation(schedule,old,now)} else {None};
        p.observed_cards=observe_cards(p,now);
        p.scheduled_reset_estimate_through=schedule.and_then(|s|s.estimate_through);
        for w in &mut p.windows {
            let before=old.and_then(|p|p.windows.iter().find(|x|x.id==w.id));
            w.daily_pace=daily_pace(w,before,history,now,p.announcement_scenario.as_ref(),p.status=="live");
        }
    }

    let has_gemini = providers.iter().any(|p| p.id == "gemini" && !p.windows.is_empty());
    let kept_events: Vec<Event> = previous.events.into_iter().filter(|e| has_gemini || e.provider != "gemini").collect();
    let (baseline, events) = detect_events(&providers, Some(&feeds), previous.baseline.as_ref(), &kept_events, now);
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

fn fetch_json(fetch: Fetch, host:&str, path:&str)->Option<Value> {
    serde_json::from_slice(&fetch(host,path)?).ok()
}

fn read_page(fetch:Fetch, id:&str, old:Option<&Feed>, now:f64)->Option<Feed> {
    let get=|part:&str|fetch_json(fetch,"aihot.news",&format!("/api/v1/{id}-resets/{part}"));
    let status=get("status")?;
    let revision=status["revision"].as_str().filter(|s|!s.is_empty() && status["product"]==id)?;
    let mut feed=if old.and_then(|f|f.revision.as_deref())==Some(revision) {
        keep_announcement(old,now)
    } else {
        recent_feed(id,&get("recent")?,old,now)?
    };
    if let Some(schedule)=feed.scheduled.get_or_insert(None) {
        schedule.checked_at=Some(now);
    }
    Some(feed)
}

/// Ask all pages at once, without waiting. The answer is what to call when everything else is done.
fn ask_pages(fetch: Fetch, old: Feeds, now: f64, wait: Duration) -> impl FnOnce() -> Feeds {
    let (signals, forecast) = mpsc::channel();
    std::thread::spawn(move || {
        let _=signals.send(fetch_json(fetch,"codex-reset.com","/api/forecast"));
    });
    let (sender, answers) = mpsc::channel();
    let mut feeds: Feeds = PAGES.map(|id| (id.to_owned(),keep_announcement(old.get(id),now))).into();
    for id in PAGES {
        let sender = sender.clone();
        let prior=old.get(id).cloned();
        std::thread::spawn(move || {
            let _ = sender.send((id,read_page(fetch,id,prior.as_ref(),now)));
        });
    }
    let until = Instant::now() + wait;
    move || {
        for _ in PAGES {
            let Ok((id, feed)) = answers.recv_timeout(until.saturating_duration_since(Instant::now())) else { break };
            if let Some(feed) = feed {
                feeds.insert(id.to_owned(), feed);
            }
        }
        if let Some(schedule)=feeds.get_mut("codex").and_then(|f|f.scheduled.as_mut()?.as_mut()) {
            let allowed=*schedule.allowed.get_or_insert(schedule.scenario_eligible);
            schedule.scenario_eligible=allowed && schedule.checked_at==Some(now) &&
                forecast.recv_timeout(until.saturating_duration_since(Instant::now())).ok().flatten().is_some_and(|f|
                    f["mode"]=="announced" && f["official_signal"]["url"]==schedule.url);
        }
        feeds
    }
}

pub fn run(fetch: Fetch, query_gemini: bool) -> std::io::Result<()> {
    let previous: Option<State> = read_json(&state_file());
    let now = crate::when::now();
    let (old, asked_at) = previous.as_ref().map(|s| (s.announcements.clone(), s.announced_at)).unwrap_or_default();
    let is_off = std::env::var("QUOTAGLASS_DISABLE_RESET_FEED").is_ok_and(|v| v == "1");
    let legacy=old.values().any(|f|f.scheduled.as_ref().and_then(Option::as_ref).is_some_and(|s|s.at>now&&s.precision.is_none()));
    let is_due = !is_off && (legacy || !(0.0..PAGES_KEPT).contains(&(now - asked_at)));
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
    history.retain(|w|!w.id.starts_with("antigravity:")||sources::primary_antigravity_id(&w.id));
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
    fn codex_range_requires_independent_confirmation_on_each_check() {
        fn fetch(host:&str,path:&str)->Option<Vec<u8>> {
            let body=match (host,path) {
                ("aihot.news","/api/v1/codex-resets/status")=>serde_json::json!({"product":"codex","revision":"1"}),
                ("aihot.news","/api/v1/codex-resets/recent")=>serde_json::json!({"revision":"1","events":[{
                    "type":"direct_reset","status":"announced","createdAt":"2026-12-29T00:58:05Z",
                    "schedule":{"precision":"date","from":"2026-12-29T16:00:00+08:00","through":"2026-12-30T16:00:00+08:00"},
                    "estimate":{"from":"2026-12-30T08:00:00+08:00","through":"2026-12-30T13:30:00+08:00"},
                    "posts":[{"url":"https://x.com/thsottiaux/status/7","originalText":"We will reset again tomorrow"}]
                }]}),
                ("codex-reset.com","/api/forecast")=>serde_json::json!({"mode":"announced","official_signal":{"url":"https://x.com/thsottiaux/status/1"}}),
                _=>return None,
            };
            Some(body.to_string().into_bytes())
        }
        fn recheck(host:&str,path:&str)->Option<Vec<u8>> {
            assert!(!path.ends_with("recent"));
            if host=="codex-reset.com" {
                return Some(br#"{"mode":"announced","official_signal":{"url":"https://x.com/thsottiaux/status/7"}}"#.to_vec());
            }
            fetch(host,path)
        }
        let now=crate::when::parse_iso("2026-12-29T12:00:00Z").unwrap();
        let feeds=ask_pages(fetch,Feeds::new(),now,PAGES_WAIT)();
        let s=feeds["codex"].scheduled.as_ref().unwrap().as_ref().unwrap();
        assert!(!s.scenario_eligible);
        assert_eq!((s.estimate_at,s.estimate_through,s.at),(Some(now+12.*HOUR),Some(now+17.5*HOUR),now+20.*HOUR));
        let feeds=ask_pages(recheck,feeds,now+PAGES_KEPT,PAGES_WAIT)();
        let s=feeds["codex"].scheduled.as_ref().unwrap().as_ref().unwrap();
        assert!(s.scenario_eligible);
        assert_eq!(s.checked_at,Some(now+PAGES_KEPT));
    }

    #[test]
    fn cancelled_codex_range_cannot_recover_through_forecast_or_cached_revision() {
        fn reply(host:&str,path:&str,revision:&str,text:&str)->Option<Vec<u8>> {
            let body=match (host,path) {
                ("aihot.news","/api/v1/codex-resets/status")=>serde_json::json!({"product":"codex","revision":revision}),
                ("aihot.news","/api/v1/codex-resets/recent")=>serde_json::json!({"revision":revision,"events":[{
                    "type":"direct_reset","status":"announced","createdAt":"2026-12-29T00:58:05Z",
                    "schedule":{"precision":"date","from":"2026-12-29T08:00:00Z","through":"2026-12-30T08:00:00Z"},
                    "estimate":{"from":"2026-12-30T00:00:00Z","through":"2026-12-30T05:30:00Z"},
                    "posts":[{"url":"https://x.com/thsottiaux/status/7","originalText":text}]
                }]}),
                ("codex-reset.com","/api/forecast")=>serde_json::json!({"mode":"announced","official_signal":{"url":"https://x.com/thsottiaux/status/7"}}),
                _=>return None,
            };
            Some(body.to_string().into_bytes())
        }
        fn valid(host:&str,path:&str)->Option<Vec<u8>>{reply(host,path,"a","We will reset again tomorrow")}
        fn cancelled(host:&str,path:&str)->Option<Vec<u8>>{reply(host,path,"b","We will not reset again tomorrow")}
        fn same_revision(host:&str,path:&str)->Option<Vec<u8>>{
            assert!(!path.ends_with("recent"));
            cancelled(host,path)
        }
        let t=|s|crate::when::parse_iso(s).unwrap();
        let now=t("2026-12-29T04:48:13.692Z");
        let window=Quota::new("codex:10080".into(),"7d",Some(4.),Some(t("2027-01-05T00:10:45Z")),Some(10080),now).unwrap();
        let p=provider("codex","live",vec![window.clone()]);
        let mut feeds=ask_pages(valid,Feeds::new(),now,PAGES_WAIT)();
        let schedule=feeds["codex"].scheduled.as_ref().unwrap().as_ref().unwrap();
        assert!(schedule.scenario_eligible);
        let mut previous=p.clone();
        previous.scheduled_reset=Some(schedule.at);
        previous.announcement_scenario=announcement_scenario(&p,Some(schedule),None,now);
        assert!(daily_pace(&window,None,&[],now,previous.announcement_scenario.as_ref(),true).unwrap().early);
        for (fetch,time) in [(cancelled as Fetch,now+5.*MINUTE),(same_revision as Fetch,now+10.*MINUTE)] {
            feeds=ask_pages(fetch,feeds,time,PAGES_WAIT)();
            let schedule=feeds["codex"].scheduled.as_ref().unwrap().as_ref();
            assert!(schedule.is_none());
            let mut live=p.clone();
            live.windows[0].observed_at=time;
            let hint=announcement_scenario(&live,schedule,Some(&previous),time);
            assert!(hint.as_ref().is_none_or(|s|s.valid_until==0.));
            let pace=daily_pace(&live.windows[0],None,&[],time,hint.as_ref(),true).unwrap();
            let normal=daily_pace(&live.windows[0],None,&[],time,None,true).unwrap();
            assert!(!pace.early);
            assert_eq!((pace.horizon,pace.target_reserve),(window.reset_at,normal.target_reserve));
            assert_eq!(live.windows[0].remaining,96.);
        }
    }

    fn check_withdrawal_scope(fetch:Fetch, denied:bool) {
        let t=|s|crate::when::parse_iso(s).unwrap();
        let now=t("2026-12-29T04:48:13.692Z");
        let w=Quota::new("codex:10080".into(),"7d",Some(4.),Some(t("2027-01-05T00:10:45Z")),Some(10080),now).unwrap();
        let p=provider("codex","live",vec![w.clone()]);
        let feeds=ask_pages(fetch,Feeds::new(),now,PAGES_WAIT)();
        let schedule=feeds["codex"].scheduled.as_ref().unwrap().as_ref();
        let scenario=announcement_scenario(&p,schedule,None,now);
        let pace=daily_pace(&w,None,&[],now,scenario.as_ref(),true).unwrap();
        assert_eq!(schedule.is_some(),!denied);
        assert_eq!(pace.early,!denied);
        if denied{assert_eq!(pace.target_reserve,daily_pace(&w,None,&[],now,None,true).unwrap().target_reserve);}
        assert_eq!(w.remaining,96.);
    }

    macro_rules! withdrawal_case {
        ($name:ident,$text:literal,$denied:literal) => {
            #[test]
            fn $name(){
                fn fetch(host:&str,path:&str)->Option<Vec<u8>>{
                    let body=match(host,path){
                        ("aihot.news","/api/v1/codex-resets/status")=>serde_json::json!({"product":"codex","revision":"a"}),
                        ("aihot.news","/api/v1/codex-resets/recent")=>serde_json::json!({"revision":"a","events":[{
                            "type":"direct_reset","status":"announced","createdAt":"2026-12-29T00:58:05Z",
                            "schedule":{"precision":"date","from":"2026-12-29T08:00:00Z","through":"2026-12-30T08:00:00Z"},
                            "estimate":{"from":"2026-12-30T00:00:00Z","through":"2026-12-30T05:30:00Z"},
                            "posts":[{"url":"https://x.com/thsottiaux/status/7","originalText":$text}]
                        }]}),
                        ("codex-reset.com","/api/forecast")=>serde_json::json!({"mode":"announced","official_signal":{"url":"https://x.com/thsottiaux/status/7"}}),
                        _=>return None,
                    };
                    Some(body.to_string().into_bytes())
                }
                check_withdrawal_scope(fetch,$denied);
            }
        };
    }
    withdrawal_case!(withdrawal_withdrawn_adjective,"Tomorrow’s reset is withdrawn.",true);
    withdrawal_case!(withdrawal_withdraw_verb,"We withdraw the reset tomorrow.",true);
    withdrawal_case!(withdrawal_unrelated_flight,"My flight was cancelled. We will reset tomorrow at 4pm PST.",false);
    withdrawal_case!(withdrawal_negative_cancellation,"The reset is not going to be cancelled tomorrow.",false);
    withdrawal_case!(withdrawal_unrelated_event,"We will reset tomorrow at 4pm PST; the event was cancelled.",false);
    withdrawal_case!(withdrawal_until_further_notice,"We will not reset tomorrow until further notice.",true);
    withdrawal_case!(withdrawal_normal_promise,"We will reset tomorrow at 4pm PST.",false);
    withdrawal_case!(withdrawal_historical,"No reset was needed yesterday; tomorrow we will reset at 4pm PST.",false);
    withdrawal_case!(withdrawal_past_meeting,"We cancelled the meeting. Tomorrow we will reset at 4pm PST.",false);
    withdrawal_case!(withdrawal_no_longer,"The reset tomorrow is definitely not going ahead.",true);
    withdrawal_case!(withdrawal_postponement,"The reset is postponed to tomorrow at 4pm PST.",false);
    withdrawal_case!(withdrawal_postponed_indefinitely,"The reset is postponed indefinitely.",true);
    withdrawal_case!(withdrawal_delayed_promise,"We will not reset until tomorrow at 4pm PST.",false);
    withdrawal_case!(withdrawal_chinese,"取消重置，原定 tomorrow at 4pm PST。",true);

    #[test]
    fn slow_and_broken_pages_hold_nothing_up() {
        fn fetch(host: &str, path: &str) -> Option<Vec<u8>> {
            if host=="codex-reset.com" {return None;}
            assert_eq!(host,"aihot.news");
            match path {
                "/api/v1/codex-resets/status" => Some(br#"{"product":"codex","revision":"a"}"#.to_vec()),
                "/api/v1/codex-resets/recent" => Some(br#"{"revision":"a","events":[{"id":7,"type":"direct_reset","status":"confirmed","createdAt":"2026-12-24T12:00:00Z","posts":[{"url":"https://x.com/thsottiaux/status/7"}]}]}"#.to_vec()),
                "/api/v1/claude-resets/status" => None,
                _ => {
                    std::thread::sleep(Duration::from_secs(20));
                    Some(b"{}".to_vec())
                }
            }
        }
        let now = crate::when::parse_iso("2026-12-25T12:00:00Z").unwrap();
        let known = |id: &str| Feed { latest: Some(Announcement { url: None, id: id.into(), kind: "regular".into(), at: now - HOUR, expires_at: None }), ..Default::default() };
        let old: Feeds = PAGES.map(|id| (id.to_owned(), known("before"))).into();
        let started = Instant::now();
        let feeds = ask_pages(fetch, old, now, Duration::from_millis(500))();
        assert!(started.elapsed() < Duration::from_secs(5));
        assert_eq!(PAGES.map(|id| feeds[id].latest.as_ref().unwrap().id.clone()), ["7", "before", "before"]);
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

    #[test]
    fn disabled_or_expired_gemini_clears_baseline_and_events_without_false_refill() {
        let now = 1_798_170_000_000.0;
        let gemini_at = |short_used: f64, weekly_used: f64, at: f64, short_reset: f64, weekly_reset: f64| {
            provider("gemini", "live", vec![
                Quota::new("gemini:300".into(), "5h", Some(short_used), Some(short_reset), Some(300), at).unwrap(),
                Quota::new("gemini:10080".into(), "7d", Some(weekly_used), Some(weekly_reset), Some(10080), at).unwrap(),
            ])
        };
        let codex = |at: f64| provider("codex", "live", vec![
            Quota::new("codex:10080".into(), "7d", Some(20.0), Some(at + 72.0 * HOUR), Some(10080), at).unwrap(),
        ]);

        let initial = assemble(
            Readings { providers: vec![codex(now), gemini_at(20.0, 70.0, now, now + 2.0 * HOUR, now + 96.0 * HOUR)], feeds: Feeds::new() },
            None, &[], now,
        );
        assert!(initial.baseline.as_ref().unwrap().contains_key("gemini"));

        // Dropping to 14% remaining on Gemini records a low-quota event while Gemini is active.
        let t1 = now + MINUTE;
        let warned = assemble(
            Readings { providers: vec![codex(t1), gemini_at(20.0, 86.0, t1, now + 2.0 * HOUR, now + 96.0 * HOUR)], feeds: Feeds::new() },
            Some(initial), &[], t1,
        );
        assert!(warned.events.iter().any(|e| e.provider == "gemini" && e.kind == "low"));

        // While cached Gemini still has an open window (e.g. minimized to tray), baseline and event stay intact.
        let t2 = now + 2.0 * MINUTE;
        let cached = sources::cached_gemini(&warned.providers[1], t2);
        let kept = assemble(
            Readings { providers: vec![codex(t2), cached], feeds: Feeds::new() },
            Some(warned.clone()), &[], t2,
        );
        assert!(kept.baseline.as_ref().unwrap().contains_key("gemini"));
        assert!(kept.events.iter().any(|e| e.provider == "gemini"));

        // Case 1: Gemini absent from providers (uninstalled/disabled) clears Gemini baseline and events,
        // and reconnecting later with 99% remaining never fabricates a refill notice from stale history.
        let t3 = now + 3.0 * MINUTE;
        let disabled = assemble(
            Readings { providers: vec![codex(t3)], feeds: Feeds::new() },
            Some(warned.clone()), &[], t3,
        );
        assert!(!disabled.baseline.as_ref().unwrap().contains_key("gemini"));
        assert!(!disabled.events.iter().any(|e| e.provider == "gemini"));

        let t4 = now + 4.0 * MINUTE;
        let reconnected = assemble(
            Readings { providers: vec![codex(t4), gemini_at(5.0, 1.0, t4, t4 + 4.0 * HOUR, now + 96.0 * HOUR)], feeds: Feeds::new() },
            Some(disabled), &[], t4,
        );
        assert!(!reconnected.events.iter().any(|e| e.provider == "gemini"));

        // Case 2: All cached Gemini windows expired (empty windows) also clears Gemini baseline and events.
        let after_expiry = now + 97.0 * HOUR;
        let expired_cache = sources::cached_gemini(&warned.providers[1], after_expiry);
        assert!(expired_cache.windows.is_empty());
        let expired_state = assemble(
            Readings { providers: vec![codex(after_expiry), expired_cache], feeds: Feeds::new() },
            Some(warned), &[], after_expiry,
        );
        assert!(!expired_state.baseline.as_ref().unwrap().contains_key("gemini"));
        assert!(!expired_state.events.iter().any(|e| e.provider == "gemini"));
    }
}
