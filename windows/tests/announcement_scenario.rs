use quotaglass::{plan::*, resets::*, sources::provider, view::{planning_caption,compact_reset_clock}, when::parse_iso};
use serde_json::{json,Value};
fn when(s:&str)->f64 { parse_iso(s).unwrap() }
fn fixture()->(f64,f64,f64,Value,Provider) {
    let now=when("2026-12-27T13:22:00Z");
    let at=when("2026-12-28T00:00:00Z");
    let reset=when("2027-01-02T22:33:22Z");
    let post=json!({"status":"scheduled","reset_type":"regular","text":"We will reset tomorrow at 4pm PST","scheduled_for":"2026-12-27T16:00:00-08:00",
        "announced_at":"2026-12-27T01:21:52Z","source":{"url":"https://x.com/thsottiaux/status/2136995950824673692"}});
    let mut q=Quota::new("weekly".into(),"7d",Some(14.0),Some(reset),Some(10080),now-1000.0).unwrap();
    q.plan=Some(forecast(&q,&[],now));
    (now,at,reset,post,provider("codex","live",vec![q]))
}
fn schedule(post:&Value, now:f64)->Option<Schedule>{
    parse_announcement("codex",&json!({"scheduled_reset":post}),None,now).scheduled.flatten()
}
#[test]
fn display_only_scope_and_time() {
    let (now,at,reset,post,mut p)=fixture();
    let s=schedule(&post,now).unwrap();
    assert_eq!(s.at,at);
    assert!(s.scenario_eligible);
    let caps=announcement_scenario(&p,Some(&s),None,now).unwrap();
    assert_eq!(caps.valid_until,now-1000.0+900_000.0);
    assert!(!caps.superseded);
    p.announcement_scenario=Some(caps);
    assert_eq!(planning_caption(&p,&p.windows[0],now),format!("预计{}",compact_reset_clock(at,now)));
    assert_eq!(p.windows[0].reset_at,reset);
    assert_eq!(p.windows[0].remaining,86.0);
    assert_eq!(p.windows[0].plan.as_ref().unwrap().deadline,reset);
    for (key,val) in [("reset_type",json!("banked")),("status",json!("possible")),("scope",json!("Plus only")),("eligible_plans",json!(["Plus"])),("excluded_plans",json!(["Pro"]))]{
        let mut invalid=post.clone();invalid[key]=val;
        assert!(announcement_scenario(&p,schedule(&invalid,now).as_ref(),None,now).is_none());
    }
}
#[test]
fn future_or_stale_or_superseded_planning_is_not_used() {
    let (now,at,_,post,mut p)=fixture();
    let s=schedule(&post,now).unwrap();
    p.scheduled_reset=Some(at);
    p.announcement_seen=announcement_observation(Some(&s),None,now);
    p.banked=Some(Banked{count:0,expiries:vec![]});p.observed_cards=observe_cards(&p,now);
    p.announcement_scenario=announcement_scenario(&p,Some(&s),None,now);
    assert_ne!(planning_caption(&p,&p.windows[0],now+900_000.0),compact_reset_clock(at,now));
    assert!(announcement_scenario(&p,Some(&s),None,at).is_none());
    assert!(announcement_scenario(&p,None,None,now).is_none());
    let mut reading=p.clone();reading.status="stale".into();
    assert_eq!(announcement_scenario(&reading,Some(&s),None,now).unwrap().valid_until,0.);
    let mut newer=p.clone();newer.windows[0].remaining=100.;newer.windows[0].used=0.;
    newer.windows[0].reset_at=now+1000.+168.*3_600_000.;
    newer.windows[0].observed_at=now+1000.;
    assert!(!announcement_scenario(&newer,Some(&s),Some(&reading),now+1000.).unwrap().superseded);
    let no=announcement_scenario(&newer,Some(&s),Some(&p),now+1000.).unwrap();
    assert!(no.superseded);assert_eq!(no.valid_until,0.);
    newer.announcement_scenario=Some(no);
    assert!(announcement_scenario(&newer,Some(&s),Some(&newer),now+2000.).unwrap().superseded);
}

#[test]
fn global_defers_only_forecast_only_hazard() {
    use quotaglass::advice::planning_risk;
    use quotaglass::when::HOUR;
    let (now,at,reset,mut post,mut p)=fixture();
    post["reset_type"]=json!("global");
    post["scope"]=json!("global");
    let s=schedule(&post,now).unwrap();
    p.announcement_scenario=announcement_scenario(&p,Some(&s),None,now);
    p.windows[0].plan=Some(Plan {state:"depleting".into(), deadline:reset, eta:Some(at+HOUR), confidence:Some("medium".into()),budget_today:Some(1.0),daily_rate:Some(30.),projected_remaining_at_reset:Some(-10.)});
    assert_eq!(planning_risk(&p,&p.windows[0],now),0);
    let mut q=p.windows[0].clone();
    q.plan.as_mut().unwrap().eta=Some(at-1000.);
    assert_eq!(planning_risk(&p,&q,now),1);
    q.remaining=15.;
    assert_eq!(planning_risk(&p,&q,now),2);
    q.remaining=0.;
    assert_eq!(planning_risk(&p,&q,now),3);
    p.announcement_scenario.as_mut().unwrap().global=false;
    assert_eq!(planning_risk(&p,&p.windows[0],now),1);
}

#[test]
fn explicit_restrictions_do_not_misread_past_plus_mention() {
    let (now,_,_,mut post,p)=fixture();
    post["source"]["text"]=json!("Plus reset got a bit stuck, but done now. Tomorrow there is another one.");
    assert!(announcement_scenario(&p,schedule(&post,now).as_ref(),None,now).is_some());
    for text in ["Tomorrow is Plus-only.","Tomorrow only for Plus users","Not for Pro.","Exclusive to Enterprise users","Not all accounts.","Tomorrow is limited to the ChatGPT Plus plan.","Reserved for Pro users.","Only available to Plus users.","Restricted to Enterprise accounts.","Available exclusively for Plus.","All users except for Pro.","Excluding ChatGPT Pro.","Plus users only."] {
        post["source"]["text"]=json!(text);
        post["scope"]=json!("global");
        assert!(announcement_scenario(&p,schedule(&post,now).as_ref(),None,now).is_none());
    }
    post["source"]["text"]=json!("Tomorrow there is another one.");
    post["tweet_text"]=json!("Tomorrow is only Pro.");
    assert!(announcement_scenario(&p,schedule(&post,now).as_ref(),None,now).is_none());
}
#[test]
fn queued_forecast_must_respect_current_global_scenario_but_low_and_empty_do_not() {
    use quotaglass::advice::current_notice;
    use quotaglass::when::HOUR;
    let (now,at,reset,mut post,mut p)=fixture();
    post["scope"]=json!("global");
    let s=schedule(&post,now).unwrap();
    p.announcement_scenario=announcement_scenario(&p,Some(&s),None,now);
    p.windows[0].plan=Some(Plan {state:"depleting".into(),deadline:reset,eta:Some(at+HOUR),confidence:Some("medium".into()),budget_today:Some(1.),daily_rate:Some(30.),projected_remaining_at_reset:Some(-10.)});
    let mut e=Event{kind:"depleting".into(),provider:"codex".into(),at:now,duration_minutes:Some(10080),
        window_id:Some("weekly".into()), window_reset_at:Some(reset),..Default::default()};
    assert!(current_notice(&e,&[p.clone()],now).is_none());
    p.announcement_scenario.as_mut().unwrap().global=false;
    assert!(current_notice(&e,&[p.clone()],now).is_some());
    p.announcement_scenario.as_mut().unwrap().global=true;
    p.windows[0].remaining=15.;
    e.kind="low".into();
    assert!(current_notice(&e,&[p.clone()],now).is_some());
    p.windows[0].remaining=0.;
    e.kind="empty".into();
    assert!(current_notice(&e,&[p],now).is_some());
}

#[test]
fn weekly_scenario_keeps_short_window_bottleneck_and_revokes_after_weekly_cycle_or_miss() {
    use quotaglass::advice::planning_risk;
    use quotaglass::when::HOUR;
    let (now,at,reset,post,mut p)=fixture();
    let s=schedule(&post,now).unwrap();
    let short=Quota::new("5h".into(),"5h",Some(99.),Some(now+HOUR),Some(300),now-1000.).unwrap();
    p.windows.push(short.clone());
    p.scheduled_reset=Some(at);
    p.announcement_scenario=announcement_scenario(&p,Some(&s),None,now);
    assert_eq!(planning_caption(&p,&p.windows[0],now),format!("预计{}",compact_reset_clock(at,now)));
    assert!(!planning_caption(&p,&p.windows[1],now).contains("86%"));
    assert_eq!(planning_risk(&p,&p.windows[1],now),2);
    p.announcement_seen=announcement_observation(Some(&s),None,now);
    p.banked=Some(Banked{count:0,expiries:vec![]});p.observed_cards=observe_cards(&p,now);
    let mut changed=p.clone();
    changed.windows[0].reset_at=reset+HOUR;
    changed.windows[0].observed_at=now+1.;
    assert!(!announcement_scenario(&changed,Some(&s),Some(&p),now+1.).unwrap().superseded);
    changed.windows[0].reset_at=now+1.+168.*HOUR;
    changed.windows[0].remaining=100.;changed.windows[0].used=0.;
    assert!(announcement_scenario(&changed,Some(&s),Some(&p),now+1.).unwrap().superseded);
    assert_eq!(changed.windows[1],short);
    assert!(announcement_scenario(&p,Some(&s),Some(&p),at).is_none());
    assert_eq!(p.windows[0].remaining,86.);
    let feeds=Feeds::from([("codex".into(),Feed{scheduled:Some(Some(s)),..Default::default()})]);
    let (before,events)=detect_events(&[p.clone()],Some(&feeds),None,&[],now);
    let (after,events)=detect_events(&[p.clone()],None,Some(&before),&events,at+HOUR);
    assert_eq!(events.iter().filter(|e|e.kind=="schedule-missed").count(),1);
    assert!(events.iter().all(|e|e.to!=Some(100.)));
    let (_,again)=detect_events(&[p],None,Some(&after),&events,at+HOUR+1.);
    assert_eq!(again.iter().filter(|e|e.kind=="schedule-missed").count(),1);
}

#[test]
fn predicted_reset_clock_is_actual_local_time() {
    use quotaglass::view::reset_clock;
    use quotaglass::when::{local, at_hour, HOUR};
    let now=when("2026-12-27T13:22:00Z");
    let tomorrow=at_hour(local(now).day+1,8);
    assert_eq!(reset_clock(tomorrow,now),"明天 8:00");
    let night=at_hour(local(now).day+1,0);
    assert_eq!(reset_clock(night,now),"明天 0:00");
    let date=local(at_hour(local(now).day+3,9));
    let (m,d)=date.month_day();
    assert_eq!(reset_clock(at_hour(local(now).day+2,9),now),"后天 9:00");
    assert_eq!(reset_clock(at_hour(local(now).day+3,9),now),format!("{m}月{d}日 9:00"));
    let dec31=quotaglass::when::days_from_civil(2026,12,31);
    let late=at_hour(dec31,23);
    assert_eq!(reset_clock(at_hour(dec31+1,0),late),"明天 0:00");
    assert_eq!(compact_reset_clock(at_hour(dec31+2,8),late),"后天 8:00");
    assert_eq!(reset_clock(at_hour(dec31+3,8),late),"1月3日 8:00");
    // Construct local clock times around possible DST boundaries; the dates,
    // not elapsed milliseconds, determine relative labels.
    for day in [quotaglass::when::days_from_civil(2027,3,13),quotaglass::when::days_from_civil(2027,11,6)]{
        assert_eq!(reset_clock(at_hour(day+2,8),at_hour(day,23)),"后天 8:00");
    }
    assert_eq!(reset_clock(at_hour(local(now).day, local(now).hour)+HOUR/6., now),format!("今天 {}:10",local(now).hour));
}

#[test]
fn details_follow_display_scenario_not_conservative_budget_until_expiry() {
    use quotaglass::{refresh::State,view::{readings,Line}};
    let (now,at,_,post,mut p)=fixture();
    let s=schedule(&post,now).unwrap();
    p.scheduled_reset=Some(at);
    p.announcement_scenario=announcement_scenario(&p,Some(&s),None,now);
    let state=State{providers:vec![p],..Default::default()};
    let titles=|at| {
        readings(Some(&state),at).into_iter().find(|r|r.id=="codex").unwrap().notes.into_iter().filter_map(|line|
            if let Line::Pair(title,_)=line { Some(title) } else { None }).collect::<Vec<_>>()
    };
    let active=titles(now);
    assert!(active.contains(&"预计重置".into()));assert!(active.contains(&"常规重置".into()));assert!(!active.contains(&"周额可用".into()));
    assert!(!active.contains(&"今日还可用".into()));
    assert!(titles(now+15.*60_000.-2000.).contains(&"预计重置".into()));
    assert!(!titles(now+900_001.).iter().any(|s|s.starts_with("今日")));
}


#[test]
fn explicit_cancelled_or_withdrawn_schedule_revokes_even_with_future_timestamp() {
    let (now,_,_,post,p)=fixture();
    let active=schedule(&post,now).unwrap();
    let feeds=Feeds::from([("codex".into(),Feed{scheduled:Some(Some(active)),..Default::default()})]);
    let (first,events)=detect_events(&[p.clone()],Some(&feeds),None,&[],now);
    for status in ["cancelled","canceled","withdrawn","revoked","aborted"," Cancelled "] {
        let mut canceled=post.clone();
        canceled["status"]=json!(status);
        let feed=parse_announcement("codex",&json!({"scheduled_reset":canceled}),None,now);
        assert_eq!(feed.scheduled,Some(None),"{status}");
        assert!(announcement_scenario(&p,feed.scheduled.as_ref().and_then(Option::as_ref),None,now).is_none());
        let feeds=Feeds::from([("codex".into(),feed)]);
        let (after,news)=detect_events(&[p.clone()],Some(&feeds),Some(&first),&events,now+1000.);
        assert_eq!(news.iter().filter(|e|e.kind=="schedule-cancelled").count(),1,"{status}");
        assert_eq!(after["codex"].scheduled,None);
        let (_,again)=detect_events(&[p.clone()],Some(&feeds),Some(&after),&news,now+2000.);
        assert_eq!(again.iter().filter(|e|e.kind=="schedule-cancelled").count(),1);
    }
}
