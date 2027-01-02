use quotaglass::plan::Quota;
use quotaglass::resets::{detect_events,Baselines,Event};
use quotaglass::sources::provider;
use quotaglass::when::{HOUR,MINUTE};
const NOW:f64=1_798_122_000_000.0;
fn sample(id:&str, minutes:i64, left:f64, at:f64)->Quota {
    Quota::new(id.into(),if minutes==300 {"5h"} else {"7d"},Some(100.-left),Some(NOW+50.*HOUR),Some(minutes),at).unwrap()
}
fn read(prev:Option<&Baselines>,events:&[Event],rows:Vec<Quota>,now:f64)->(Baselines,Vec<Event>){
    detect_events(&[provider("claude","live",rows)],None,prev,events,now)
}
#[test]
fn weekly_reset_and_short_window_risk_are_reported_once_each() {
    for (left,kind) in [(0.,"empty"),(10.,"low")] {
        let short = |left,at| sample("claude:five_hour",300,left,at);
        let mut week = sample("claude:seven_day",10080,40.,NOW-MINUTE);
        week.reset_at = NOW;
        let (before,events) = read(None,&[],vec![week,short(20.,NOW-MINUTE)],NOW-MINUTE);
        let rows = vec![sample("claude:seven_day",10080,100.,NOW),short(left,NOW)];
        let (after,events) = read(Some(&before),&events,rows.clone(),NOW);
        assert_eq!(events.iter().map(|e|e.kind.as_str()).collect::<Vec<_>>(),["natural",kind]);
        assert_eq!(events[1].window_id.as_deref(),Some("claude:five_hour"));
        let (_,again) = read(Some(&after),&events,rows,NOW+MINUTE);
        assert_eq!(again,events);
    }
}

#[test]
fn reset_notices_require_fresh_individual_readings() {
    let id="claude:seven_day";
    let weekly=|left,at|sample(id,10080,left,at);
    for at in [NOW-20.*MINUTE,NOW-15.*MINUTE,NOW+MINUTE] {
        let (mut baseline,mut events)=read(None,&[],vec![weekly(20.,NOW-23.*MINUTE)],NOW-23.*MINUTE);
        for delay in [0.,1000.,2000.] {
            (baseline,events)=read(Some(&baseline),&events,vec![weekly(95.,at)],NOW+delay);
            assert!(events.is_empty(),"non-fresh reading {at}");
            assert_eq!(baseline["claude"].windows[id].remaining,20.);
        }
        (baseline,events)=read(Some(&baseline),&events,vec![weekly(95.,NOW+3000.)],NOW+3000.);
        assert_eq!(events.len(),1);
        assert_eq!(events[0].kind,"early");
        assert_eq!((events[0].from,events[0].to),(Some(20.),Some(95.)));
        assert_eq!(baseline["claude"].windows[id].remaining,95.);
        let (_,again)=read(Some(&baseline),&events,vec![weekly(95.,NOW+3000.)],NOW+4000.);
        assert_eq!(again.len(),1);
    }
    let short=|left,at|sample("claude:five_hour",300,left,at);
    let (first,events)=read(None,&[],vec![weekly(20.,NOW-23.*MINUTE),short(10.,NOW-23.*MINUTE)],NOW-23.*MINUTE);
    let (next,events)=read(Some(&first),&events,vec![weekly(95.,NOW-20.*MINUTE),short(60.,NOW)],NOW);
    assert_eq!(events.iter().map(|e|(e.kind.as_str(),e.duration_minutes,e.from,e.to)).collect::<Vec<_>>(),vec![("early",Some(300),Some(10.),Some(60.))]);
    assert_eq!(next["claude"].windows[id].remaining,20.);
    let (_,events)=read(Some(&next),&events,vec![weekly(95.,NOW-15.*MINUTE+1.),short(60.,NOW)],NOW);
    assert_eq!(events.iter().map(|e|e.duration_minutes).collect::<Vec<_>>(),vec![Some(300),Some(10080)]);
}

#[test]
fn credit_state_waits_for_fresh_account_without_losing_attribution() {
    use quotaglass::plan::Banked;
    use quotaglass::resets::Provider;
    let weekly=|left,at|sample("codex:10080",10080,left,at);
    let account=|rows,count|Provider{banked:Some(Banked{count,expiries:vec![]}),..provider("codex","live",rows)};
    let other=||provider("claude","live",vec![sample("claude:seven_day",10080,60.,NOW)]);
    let read=|prev:Option<&Baselines>,events:&[Event],providers:&[Provider],now|detect_events(providers,None,prev,events,now);
    let kinds=|events:&[Event]|events.iter().map(|e|e.kind.clone()).collect::<Vec<_>>();
    let (mut baseline,mut events)=read(None,&[],&[account(vec![weekly(20.,NOW-MINUTE)],2)],NOW-MINUTE);
    (baseline,events)=read(Some(&baseline),&events,&[account(vec![weekly(95.,NOW+1.)],1),other()],NOW);
    assert!(events.is_empty());
    assert_eq!(baseline["codex"].cards,Some(2));
    (baseline,events)=read(Some(&baseline),&events,&[account(vec![weekly(95.,NOW+1.)],1)],NOW+1.);
    assert_eq!(kinds(&events),["card"]);
    assert_eq!(baseline["codex"].cards,Some(1));
    (baseline,events)=read(Some(&baseline),&events,&[account(vec![weekly(95.,NOW+1.)],1)],NOW+2.);
    assert_eq!(kinds(&events),["card"]);
    (baseline,events)=read(Some(&baseline),&events,&[account(vec![weekly(95.,NOW-20.*MINUTE)],2),other()],NOW+3.);
    assert_eq!(kinds(&events),["card"]);
    assert_eq!(baseline["codex"].cards,Some(1));
    (baseline,events)=read(Some(&baseline),&events,&[account(vec![weekly(95.,NOW+4.)],2)],NOW+4.);
    assert_eq!(kinds(&events),["card","card-added"]);
    assert_eq!(baseline["codex"].cards,Some(2));
    (baseline,events)=read(Some(&baseline),&events,&[account(vec![weekly(95.,NOW+4.)],2)],NOW+5.);
    assert_eq!(kinds(&events),["card","card-added"]);
    (baseline,events)=read(Some(&baseline),&events,&[account(vec![weekly(94.,NOW+6.)],1)],NOW+6.);
    assert_eq!(kinds(&events),["card","card-added"]);
    assert_eq!(baseline["codex"].cards,Some(1));
    let short=sample("codex:300",300,90.,NOW+7.);
    (baseline,events)=read(Some(&baseline),&events,&[account(vec![weekly(94.,NOW-20.*MINUTE),short],2)],NOW+7.);
    assert_eq!(kinds(&events),["card","card-added","card-added"]);
    assert_eq!(baseline["codex"].cards,Some(2));
}
