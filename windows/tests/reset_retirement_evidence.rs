use quotaglass::{plan::{Quota,Banked,Schedule,daily_pace},resets::*,refresh::{Readings,assemble},view::{readings,Line},when::{parse_iso,HOUR,MINUTE}};
use serde_json::json;
fn t(s:&str)->f64 {parse_iso(s).unwrap()}
fn fixture()->(f64,f64,Schedule,Provider,Quota){
    let first=t("2026-12-31T04:31:00Z");let landed=t("2027-01-01T00:30:00Z");
    let deadline=t("2027-01-01T08:00:00Z");let regular=t("2027-01-06T01:48:00Z");
    let post=json!({"type":"regular","status":"announced","scope":"all","announced_at":"2026-12-31T03:00:00Z","scheduled_for":"2027-01-01T08:00:00Z","precision":"by","url":"https://x.com/thsottiaux/status/1","text":"I had already scheduled another reset. See you tomorrow."});
    let s=parse_announcement("codex",&json!({"scheduled_reset":post}),None,landed).scheduled.flatten().unwrap();
    let old_week=Quota::new("codex:10080".into(),"7d",Some(7.),Some(regular),Some(10080),landed-2.*MINUTE).unwrap();
    let mut prev=Provider{id:"codex".into(),name:"Codex".into(),status:"live".into(),windows:vec![old_week.clone()],scheduled_reset:Some(deadline),scheduled_reset_precision:Some("by".into()),announcement_seen:announcement_observation(Some(&s),None,first),banked:Some(Banked{count:0,expiries:vec![]}),..Default::default()};
    prev.observed_cards=observe_cards(&prev,landed);
    let renewed=Quota{remaining:100.,used:0.,reset_at:landed+168.*HOUR,observed_at:landed,..old_week};
    (first,landed,s,prev,renewed)
}
fn with_window(p:&Provider,w:Quota)->Provider{Provider{windows:vec![w],..p.clone()}}
fn retired(p:&Provider,s:&Schedule,old:&Provider,now:f64)->bool{announcement_scenario(p,Some(s),Some(old),now).is_some_and(|v|v.superseded)}
#[test]
fn date_only_new_year_deadline_needs_fresh_continuous_renewal_evidence(){
    let (_,now,s,old,w)=fixture();let current=with_window(&old,w.clone());
    assert_eq!(s.at,t("2027-01-01T08:00:00Z"));assert_eq!(s.precision.as_deref(),Some("by"));assert!(!s.scenario_eligible&&s.estimate_at.is_none());
    assert!(announcement_scenario(&old,Some(&s),None,now).is_none());
    assert!(retired(&current,&s,&old,now));
    for sample in [Quota{remaining:93.,used:7.,..w.clone()},Quota{remaining:93.,used:7.,reset_at:old.windows[0].reset_at+3.*MINUTE,..w.clone()},
       Quota{remaining:99.,used:1.,reset_at:t("2027-01-06T18:00:00Z"),..w.clone()},
       Quota{observed_at:now-16.*MINUTE,..w.clone()},Quota{observed_at:now+1.,..w.clone()},Quota{reset_unknown:true,..w.clone()}]{
        assert!(!retired(&with_window(&old,sample),&s,&old,now));
    }
    let stale=Provider{status:"stale".into(),windows:vec![Quota{observed_at:now-48.*HOUR,..old.windows[0].clone()}],..old.clone()};
    assert!(!retired(&current,&s,&stale,now));
    assert!(!retired(&current,&Schedule{checked_at:Some(now-36.*HOUR),..s.clone()},&old,now));
    assert!(!retired(&current,&s,&with_window(&old,Quota{duration_minutes:Some(300),..old.windows[0].clone()}),now));
    assert!(!retired(&current,&Schedule{url:"https://x.com/thsottiaux/status/2".into(),..s.clone()},&old,now));
    let mut cache=old.clone();cache.announcement_seen.as_mut().unwrap().first_seen_at=now-MINUTE;
    assert!(!retired(&with_window(&old,Quota{observed_at:now-90_000.,reset_at:now-90_000.+168.*HOUR,..w.clone()}),&s,&cache,now));
    assert!(!retired(&with_window(&old,Quota{reset_at:now-2.*MINUTE+168.*HOUR,..w.clone()}),&s,&cache,now));
    assert!(!retired(&current,&s,&Provider{announcement_seen:None,..old.clone()},now));
    assert!(!retired(&current,&s,&with_window(&old,Quota{reset_at:now-MINUTE,..old.windows[0].clone()}),now));
    assert!(!retired(&current,&s,&Provider{banked:None,observed_cards:None,..old.clone()},now));
}
#[test]
fn banked_redemption_is_not_the_public_reset(){
    let (_,now,s,old,w)=fixture();let mut bank=old.clone();bank.banked=Some(Banked{count:1,expiries:vec![]});bank.observed_cards=observe_cards(&bank,now);
    let current=with_window(&old,w);
    assert!(!retired(&current,&s,&bank,now));
    assert!(!retired(&Provider{banked:None,..current.clone()},&s,&bank,now));
    assert!(!retired(&current,&s,&Provider{observed_cards:None,..old.clone()},now));
    let feeds=Feeds::from([("codex".into(),Feed{scheduled:Some(Some(s.clone())),..Default::default()})]);
    let (baseline,events)=detect_events(&[bank],Some(&feeds),None,&[],now-2.*MINUTE);
    let (after,events)=detect_events(&[current],Some(&feeds),Some(&baseline),&events,now);
    assert!(events.iter().any(|e|e.kind=="card"));assert_eq!(after["codex"].scheduled,Some(s.at));
}
#[test]
fn actual_cycle_marker_is_reversible_and_public_notice_remains_in_detail(){
    let (first,now,s,old,w)=fixture();let feeds=Feeds::from([("codex".into(),Feed{scheduled:Some(Some(s.clone())),..Default::default()})]);
    let at_feed=|at|Feeds::from([("codex".into(),Feed{scheduled:Some(Some(Schedule{checked_at:Some(at),..s.clone()})),..Default::default()})]);
    let first_state=assemble(Readings{providers:vec![with_window(&old,Quota{observed_at:first,..old.windows[0].clone()})],feeds:at_feed(first)},None,&[],first);
    let prior_state=assemble(Readings{providers:vec![old.clone()],feeds:at_feed(now-2.*MINUTE)},Some(first_state),&[],now-2.*MINUTE);
    let state=assemble(Readings{providers:vec![with_window(&old,w.clone())],feeds:feeds.clone()},Some(prior_state),&[],now);
    let current=&state.providers[0];let marker=current.announcement_scenario.as_ref().unwrap();
    assert!(marker.superseded&&!marker.exact&&!marker.estimated);assert_eq!(marker.valid_until,0.);assert_eq!(marker.retired_reset_at,Some(w.reset_at));
    assert_eq!(current.scheduled_reset,Some(s.at));assert_eq!(current.announcement_seen.as_ref().unwrap().first_seen_at,first);
    assert_eq!(current.windows[0].daily_pace.as_ref().unwrap().horizon,w.reset_at);
    assert!(state.baseline.as_ref().unwrap()["codex"].scheduled.is_none());
    let notes=readings(Some(&state),now).into_iter().find(|r|r.id=="codex").unwrap().notes;
    assert!(notes.iter().any(|l|matches!(l,Line::Pair(a,_)if a=="常规重置")));
    assert!(notes.iter().any(|l|matches!(l,Line::Pair(a,_)if a=="公开重置预告")));
    assert!(notes.iter().any(|l|matches!(l,Line::Pair(a,b)if a=="本账号已观察到新周期"&&b=="全局重置尚未证实")));
    assert!(!notes.iter().any(|l|matches!(l,Line::Pair(a,_)if a=="若重置，今天可用"||a=="预计重置")));
    let next=with_window(current,Quota{remaining:99.,used:1.,observed_at:now+MINUTE,..w.clone()});
    assert!(retired(&next,&s,current,now+MINUTE));
    let other=with_window(current,Quota{remaining:41.,used:59.,reset_at:old.windows[0].reset_at,observed_at:now+MINUTE,..w});
    assert!(!retired(&other,&s,current,now+MINUTE));
    assert!(!retired(&next,&Schedule{url:"https://x.com/thsottiaux/status/3".into(),..s.clone()},current,now+MINUTE));
    assert_eq!(daily_pace(&other.windows[0],None,&[],now+MINUTE,announcement_scenario(&other,Some(&s),Some(current),now+MINUTE).as_ref(),true).unwrap().horizon,other.windows[0].reset_at);
    let removed=Feeds::from([("codex".into(),Feed{scheduled:Some(None),..Default::default()})]);
    let later=assemble(Readings{providers:vec![with_window(current,next.windows[0].clone())],feeds:removed},Some(state),&[],now+2.*MINUTE);
    assert!(!later.events.iter().any(|e|["schedule-cancelled","scheduled","schedule-missed"].contains(&e.kind.as_str())));
}

#[test]
fn proved_epoch_survives_sleep_stale_unknown_cards_and_same_epoch_corrections(){
    let (_,now,s,old,w)=fixture();
    for schedule in [s.clone(),Schedule{precision:Some("exact".into()),scenario_eligible:true,..s.clone()},
       Schedule{estimate_at:Some(now+4.*HOUR),scenario_eligible:true,..s.clone()}]{
        let mut current=with_window(&old,w.clone());
        current.announcement_scenario=announcement_scenario(&current,Some(&schedule),Some(&old),now);
        assert!(current.announcement_scenario.as_ref().unwrap().superseded);
        let feeds=Feeds::from([("codex".into(),Feed{scheduled:Some(Some(schedule.clone())),..Default::default()})]);
        let (baseline,events)=detect_events(&[current.clone()],Some(&feeds),None,&[],now);
        let sleep=now+2.*HOUR;
        let fresh_schedule=Schedule{checked_at:Some(sleep),..schedule.clone()};
        let after_sleep=with_window(&old,Quota{remaining:95.,used:5.,observed_at:sleep,..w.clone()});
        let marker=announcement_scenario(&after_sleep,Some(&fresh_schedule),Some(&current),sleep).unwrap();
        assert_eq!(marker.retired_reset_at,Some(w.reset_at));assert_eq!(marker.valid_until,0.);
        assert_eq!(daily_pace(&after_sleep.windows[0],None,&[],sleep,Some(&marker),true).unwrap().horizon,w.reset_at);
        let mut stale=Provider{status:"stale".into(),banked:None,observed_cards:None,windows:vec![Quota{reset_at:old.windows[0].reset_at,observed_at:now+MINUTE,..w.clone()}],..old.clone()};
        stale.announcement_scenario=announcement_scenario(&stale,Some(&schedule),Some(&current),sleep);
        let hint=stale.announcement_scenario.as_ref().unwrap();assert_eq!(hint.retired_reset_at,Some(w.reset_at));assert_eq!(hint.valid_until,0.);
        let (after,events)=detect_events(&[stale.clone()],Some(&feeds),Some(&baseline),&events,sleep);
        assert_eq!(after["codex"].scheduled,None);assert!(!events.iter().any(|e|e.kind=="scheduled"));
        let stale_notes=readings(Some(&quotaglass::refresh::State{providers:vec![stale.clone()],..Default::default()}),sleep).into_iter().find(|r|r.id=="codex").unwrap().notes;
        assert!(stale_notes.iter().any(|l|matches!(l,Line::Pair(a,_)if a=="公开重置预告")));
        assert!(!stale_notes.iter().any(|l|matches!(l,Line::Pair(a,_)if a=="本账号已观察到新周期")));
        let mut fresh=Provider{banked:None,observed_cards:None,windows:vec![Quota{used:3.,remaining:97.,observed_at:sleep+MINUTE,..w.clone()}],..old.clone()};
        fresh.announcement_scenario=announcement_scenario(&fresh,Some(&fresh_schedule),Some(&stale),sleep+MINUTE);
        let hint=fresh.announcement_scenario.as_ref().unwrap();assert_eq!(hint.retired_reset_at,Some(w.reset_at));assert_eq!(hint.valid_until,0.);
        assert_eq!(daily_pace(&fresh.windows[0],None,&[],sleep+MINUTE,Some(hint),true).unwrap().horizon,w.reset_at);
        let mut corrected=with_window(&old,Quota{observed_at:sleep+2.*MINUTE,..w.clone()});
        corrected.announcement_scenario=announcement_scenario(&corrected,Some(&fresh_schedule),Some(&fresh),sleep+2.*MINUTE);
        assert_eq!(corrected.announcement_scenario.as_ref().unwrap().retired_reset_at,Some(w.reset_at));
        let other=with_window(&old,Quota{remaining:51.,used:49.,reset_at:old.windows[0].reset_at,observed_at:sleep+3.*MINUTE,..w.clone()});
        assert!(!retired(&other,&fresh_schedule,&corrected,sleep+3.*MINUTE));
        assert!(!retired(&corrected,&Schedule{url:"https://x.com/thsottiaux/status/4".into(),..fresh_schedule.clone()},&corrected,sleep+3.*MINUTE));
        assert!(!retired(&corrected,&Schedule{at:schedule.at+MINUTE,..fresh_schedule.clone()},&corrected,sleep+3.*MINUTE));
    }
}

#[test]
fn prior_unknown_credit_snapshot_clears_adjacent_evidence_even_when_event_baseline_keeps_older_count(){
    let (first,now,s,old,w)=fixture();
    let at_feed=|at|Feeds::from([("codex".into(),Feed{scheduled:Some(Some(Schedule{checked_at:Some(at),..s.clone()})),..Default::default()})]);
    let first_state=assemble(Readings{providers:vec![with_window(&old,Quota{observed_at:first,..old.windows[0].clone()})],feeds:at_feed(first)},None,&[],first);
    assert_eq!(first_state.baseline.as_ref().unwrap()["codex"].cards,Some(0));
    let missing=Provider{banked:None,..old.clone()};
    let unknown=assemble(Readings{providers:vec![missing],feeds:at_feed(now-2.*MINUTE)},Some(first_state),&[],now-2.*MINUTE);
    assert_eq!(unknown.baseline.as_ref().unwrap()["codex"].cards,Some(0));assert!(unknown.providers[0].observed_cards.is_none());
    let fresh=assemble(Readings{providers:vec![with_window(&old,w.clone())],feeds:at_feed(now)},Some(unknown),&[],now);
    assert!(!fresh.providers[0].announcement_scenario.as_ref().is_some_and(|m|m.superseded));
    assert_eq!(fresh.baseline.as_ref().unwrap()["codex"].scheduled,Some(s.at));
    let mut mismatch=old.clone();mismatch.observed_cards.as_mut().unwrap().observed_at-=MINUTE;
    assert!(!retired(&with_window(&old,w),&s,&mismatch,now));
}
