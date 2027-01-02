
    #[test]
    fn audit_pr64_cache_expired_duplicate_must_not_erase_live_window() {
        let now = 1_798_000_000_000.;
        let dir = env::temp_dir().join(format!("quota-cache-mixed-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("codex-account-quota.json");
        let w = |used: f64, reset: f64| sources::parse_codex(&json!({"rateLimits":{"limitId":"codex","primary":{"usedPercent":used,"windowDurationMins":300,"resetsAt":reset}}}), now-1000.).remove(0);
        let saved = AccountQuota { attempted_at: now-1000., windows: vec![w(99.,now-1.),w(25.,now+MINUTE)], ..Default::default() };
        write_json(&file,&saved).unwrap();
        let loaded = refresh_cached(&file,now,0.,|| panic!("still cooling down"));
        let live:Vec<_> = loaded.windows.iter().filter(|w|w.reset_at>now).collect();
        eprintln!("CACHE live={:?}",live.iter().map(|w|w.remaining).collect::<Vec<_>>());
        let _=fs::remove_file(&file); let _=fs::remove_dir(&dir);
        assert_eq!(live.len(),1); assert_eq!(live[0].remaining,75.);
    }
