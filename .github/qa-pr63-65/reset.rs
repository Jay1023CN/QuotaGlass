
#[test]
fn audit_pr65_weekly_reset_and_short_window_risk_are_reported_once_each() {
    for (left,kind) in [(0.,"empty"),(10.,"low")] {
        let short = |left,at| sample("claude:five_hour",300,left,at);
        let mut week = sample("claude:seven_day",10080,40.,NOW-MINUTE);
        week.reset_at = NOW;
        let (before,events) = read(None,&[],vec![week,short(20.,NOW-MINUTE)],NOW-MINUTE);
        let rows = vec![sample("claude:seven_day",10080,100.,NOW),short(left,NOW)];
        let (after,events) = read(Some(&before),&events,rows.clone(),NOW);
        eprintln!("ALERT left={} events={:?}",left,events.iter().map(|e|e.kind.as_str()).collect::<Vec<_>>());
        assert_eq!(events.iter().map(|e|e.kind.as_str()).collect::<Vec<_>>(),["natural",kind]);
        assert_eq!(events[1].window_id.as_deref(),Some("claude:five_hour"));
        let (_,again) = read(Some(&after),&events,rows,NOW+MINUTE);
        assert_eq!(again,events);
    }
}
