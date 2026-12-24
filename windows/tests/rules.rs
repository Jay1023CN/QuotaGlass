//! The planning rules exist twice, here and in `src/*.mjs` for the Mac. These answers come from there.
#![cfg(not(windows))] // The answers assume UTC, which only the portable clock uses.

use quotaglass::plan::*;
use quotaglass::resets::*;
use quotaglass::sources::*;
use serde::de::DeserializeOwned;
use serde_json::{json, Value};

fn rules() -> Value {
    serde_json::from_str(include_str!("rules.json")).unwrap()
}

fn read<T: DeserializeOwned>(v: &Value) -> T {
    serde_json::from_value(v.clone()).unwrap()
}

fn banked(v: &Value) -> Option<Banked> {
    let expiries = v["details"].as_array().into_iter().flatten().filter_map(|d| d["expiresAt"].as_f64()).collect();
    Some(Banked { count: v["availableCount"].as_i64()?, expiries })
}

#[test]
fn forecasts_and_credit_advice() {
    for (i, case) in rules()["forecasts"].as_array().unwrap().iter().enumerate() {
        let (window, history): (Quota, Vec<Quota>) = (read(&case["window"]), read(&case["history"]));
        let now = case["now"].as_f64().unwrap();
        let (got, want): (Plan, Plan) = (forecast(&window, &history, now), read(&case["plan"]));
        assert_eq!((&got.state, got.deadline), (&want.state, want.deadline), "case {i}");
        for (a, b) in [(got.eta, want.eta), (got.budget_today, want.budget_today)] {
            assert!(a.is_some() == b.is_some() && (a.unwrap_or(0.0) - b.unwrap_or(0.0)).abs() < 1e-3, "case {i}: {got:?} {want:?}");
        }
        let got = bank_plan(Some(&window), banked(&case["banked"]).as_ref(), &history, now);
        let want: Option<BankPlan> = read(&case["bank"]);
        assert_eq!(got.as_ref().map(|b| (b.count, &b.advice, b.expires_at)), want.as_ref().map(|b| (b.count, &b.advice, b.expires_at)), "case {i}");
        let (a, b) = (got.and_then(|b| b.planned_at), want.and_then(|b| b.planned_at));
        assert!(a.is_some() == b.is_some() && (a.unwrap_or(0.0) - b.unwrap_or(0.0)).abs() < 1.0, "case {i}: {a:?} {b:?}");
    }
}

#[test]
fn thinned_history_forecasts_the_same() {
    for (i, case) in rules()["forecasts"].as_array().unwrap().iter().enumerate() {
        let (window, history): (Quota, Vec<Quota>) = (read(&case["window"]), read(&case["history"]));
        let now = case["now"].as_f64().unwrap();
        if window.observed_at != now {
            continue; // Real history never runs ahead of the reading it belongs to.
        }
        let thin = prune_history(history.clone(), now);
        assert_eq!(forecast(&window, &history, now), forecast(&window, &thin, now), "case {i}");
    }
}

#[test]
fn events() {
    for (i, story) in rules()["events"].as_array().unwrap().iter().enumerate() {
        let mut baseline: Option<Baselines> = None;
        let mut events: Vec<Event> = Vec::new();
        for (j, step) in story.as_array().unwrap().iter().enumerate() {
            let mut provider: Provider = read(&json!({
                "id": step["provider"]["id"], "status": step["provider"]["status"],
                "windows": step["provider"]["windows"], "bankPlan": step["provider"]["bankPlan"],
            }));
            provider.banked = banked(&step["provider"]["banked"]);
            let feeds: Option<Feeds> = read(&step["announcements"]);
            let (b, e) = detect_events(&[provider], feeds.as_ref(), baseline.as_ref(), &events, step["now"].as_f64().unwrap());
            assert_eq!(b, read::<Baselines>(&step["baseline"]), "story {i} step {j}");
            assert_eq!(e, read::<Vec<Event>>(&step["events"]), "story {i} step {j}");
            // The saved file must bring back the same baseline.
            assert_eq!(b, read::<Baselines>(&serde_json::to_value(&b).unwrap()));
            (baseline, events) = (Some(b), e);
        }
    }
}

#[test]
fn feeds_and_adapters() {
    let rules = rules();
    let now = rules["now"].as_f64().unwrap();
    for case in rules["pages"].as_array().unwrap() {
        let previous: Option<Feed> = read(&case["previous"]);
        let got = parse_announcement(case["id"].as_str().unwrap(), &case["body"], previous.as_ref(), now);
        assert_eq!(got, read::<Feed>(&case["out"]), "{}", case["body"]);
    }
    for case in rules["adapters"].as_array().unwrap() {
        let parse = match case["id"].as_str().unwrap() {
            "codex" => parse_codex,
            "claude" => parse_claude,
            _ => parse_antigravity,
        };
        assert_eq!(parse(&case["body"], now), read::<Vec<Quota>>(&case["windows"]), "{}", case["body"]);
    }
    assert_eq!(parse_banked(&rules["banked"]["body"]), banked(&rules["banked"]["out"]));
}

#[test]
fn an_unreadable_page_keeps_what_still_holds() {
    let card = Announcement { id: "c".into(), kind: "banked".into(), at: 1.0, expires_at: Some(100.0) };
    let schedule = Schedule { at: 200.0, url: String::new() };
    let old = Feed { latest: Some(card.clone()), card: Some(card), scheduled: Some(Some(schedule)) };
    assert_eq!(keep_announcement(Some(&old), 50.0), old);
    let later = keep_announcement(Some(&old), 150.0);
    assert_eq!((&later.latest, &later.card, &later.scheduled), (&old.latest, &None, &old.scheduled));
    // Not `Some(None)`: that would announce the reset as cancelled.
    assert_eq!(keep_announcement(Some(&old), 250.0).scheduled, None);
    assert_eq!(keep_announcement(None, 50.0), Feed::default());
}

#[test]
fn claude_settings_are_backed_up_and_never_overwritten() {
    let dir = std::env::temp_dir().join(format!("quotaglass-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (file, program) = (dir.join("settings.json"), std::path::Path::new("C:\\Apps\\QuotaGlass.exe"));
    let write = |v: Value| std::fs::write(&file, v.to_string()).unwrap();

    write(json!({ "statusLine": { "type": "command", "command": "custom" } }));
    assert_eq!(connect_claude(&file, program), Connected::Occupied);
    assert_eq!(read_json::<Value>(&file).unwrap()["statusLine"]["command"], "custom");

    write(json!({ "theme": "dark", "statusLine": null }));
    assert_eq!(connect_claude(&file, program), Connected::Done);
    let saved: Value = read_json(&file).unwrap();
    assert_eq!((&saved["theme"], &saved["statusLine"]["command"]), (&json!("dark"), &json!("\"C:/Apps/QuotaGlass.exe\" --claude-status")));
    assert!(claude_connected(&file));
    assert_eq!(connect_claude(&file, program), Connected::Already);
    // Moving the program to another folder updates our own line.
    assert_eq!(connect_claude(&file, std::path::Path::new("D:\\QuotaGlass.exe")), Connected::Done);

    std::fs::write(&file, "{ broken").unwrap();
    assert_eq!(connect_claude(&file, program), Connected::Failed);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn routine_refills_stay_quiet() {
    use quotaglass::view::reasons_to_cheer;
    let mut e = Event { provider: "claude".into(), at: 1.0, to: Some(100.0), duration_minutes: Some(10080), ..Default::default() };
    for kind in ["natural", "early", "card-likely", "announcement"] {
        e.kind = kind.into();
        assert!(reasons_to_cheer(std::slice::from_ref(&e), |_| 0.0).is_empty());
    }
    e.kind = "announced".into();
    assert_eq!(reasons_to_cheer(std::slice::from_ref(&e), |_| 0.0).len(), 1);
    e.duration_minutes = Some(300);
    assert!(reasons_to_cheer(&[e], |_| 0.0).is_empty());
}

#[test]
fn local_antigravity_status_uses_original_time() {
    let at = 1_798_122_000_000.0;
    let windows = parse_antigravity(&json!({"quota":{
        "gemini-5h":{"remaining_fraction":0.4,"reset_in_seconds":1200},
        "3p-weekly":{"remaining_fraction":0.7,"reset_in_seconds":90000}
    }}), at);
    assert_eq!(windows.len(), 2);
    let short = windows.iter().find(|q| q.minutes() == 300).unwrap();
    assert_eq!((short.remaining, short.observed_at, short.reset_at), (40.0, at, at+1_200_000.0));
}
