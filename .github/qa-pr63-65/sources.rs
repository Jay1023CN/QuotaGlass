
    #[test]
    fn audit_pr64_wrong_pool_and_conflicting_windows() {
        let now = 1_798_000_000_000.;
        let window = |used| json!({"windowDurationMins":300,"usedPercent":used,"resetsAt":now+HOUR});
        let valid = window(25);
        let wrong = parse_codex(&json!({"rateLimits":{"limitId":"other","primary":window(0)}}), now);
        let conflict = parse_codex(&json!({"rateLimits":{"limitId":"codex","primary":window(99),"secondary":window(0)}}), now);
        let equal = parse_codex(&json!({"rateLimits":{"limitId":"codex","primary":valid,"secondary":valid}}),now);
        eprintln!("POOL wrong={:?} conflict={:?} equal={:?}",wrong.iter().map(|w|w.remaining).collect::<Vec<_>>(),conflict.iter().map(|w|w.remaining).collect::<Vec<_>>(),equal.iter().map(|w|w.remaining).collect::<Vec<_>>());
        assert!(wrong.is_empty() && conflict.is_empty());
        assert_eq!(equal.len(),1);
    }
