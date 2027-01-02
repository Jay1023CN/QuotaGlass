
    #[test]
    fn audit_pr63_opening_stays_inside_synthetic_screens() {
        let now = crate::when::now();
        let mut state = crate::refresh::demo(now);
        state.providers.retain(|p| p.id == "claude");
        state.events.clear();
        let readings = crate::view::shown(crate::view::readings_for(Some(&state), now, "gemini"));
        assert_eq!(readings.len(), 1);
        let content = Content {
            readings: &readings, state: Some(&state), refreshing: false, asked: false, failure: None,
            seen: &RefCell::new(HashMap::new()), look: &RefCell::new(Arrangement::default()),
            tint: Tinge { clear: 1, mood: Mood::Deep }, follows: false, rings_only: false,
            text_style: Default::default(), ring_colors: &HashMap::new(),
        };
        let mut failures = Vec::new();
        for (display, x, y) in [
            (screen(0, 1920, 984, 2.0), 100, 160),
            (screen(0, 1280, 648, 1.5), 100, 100),
            (screen(-1366, 0, 624, 3.0), -1266, 100),
        ] {
            let mut p = Panel::new(std::ptr::null_mut(), true, Anchor { x, y, ..Default::default() }, &display, 1.0, &content);
            p.fit_on(&display, 1.0, &content);
            let work = display.work;
            let closed = p.frame();
            p.toggle(0, &content);
            let mut min_top = i32::MAX;
            let mut max_bottom = i32::MIN;
            let mut outside = 0;
            for _ in 0..80 {
                p.last_step = Instant::now() - std::time::Duration::from_millis(30);
                p.step(&content);
                let r = p.frame();
                min_top = min_top.min(r.top); max_bottom = max_bottom.max(r.bottom);
                if r.left < work.left || r.right > work.right || r.top < work.top || r.bottom > work.bottom { outside += 1; }
            }
            let open = p.frame();
            assert!(p.is_open() && open.bottom - open.top > closed.bottom - closed.top);
            eprintln!("OPEN dpi={} outside={}/80 top_min={} bottom_max={} work_y={}..{}", display.scale, outside, min_top, max_bottom, work.top, work.bottom);
            if outside != 0 { failures.push((display.scale, outside, min_top, max_bottom)); }
        }
        assert!(failures.is_empty(), "opening frame violations: {:?}", failures);
    }

    #[test]
    fn audit_pr63_escape_cancel_open_detail_stays_inside() {
        let now = crate::when::now();
        let mut state = crate::refresh::demo(now);
        state.providers.retain(|p| p.id == "claude");
        state.events.clear();
        let mut readings = crate::view::shown(crate::view::readings_for(Some(&state), now, "gemini"));
        assert_eq!(readings.len(), 1);
        let line = readings[0].notes.first().or_else(|| readings[0].windows.first()).expect("demo must include a detail row").clone();
        for _ in 0..12 { readings[0].notes.push(line.clone()); }
        let content = Content {
            readings: &readings, state: Some(&state), refreshing: false, asked: false, failure: None,
            seen: &RefCell::new(HashMap::new()), look: &RefCell::new(Arrangement::default()),
            tint: Tinge { clear: 1, mood: Mood::Deep }, follows: false, rings_only: false,
            text_style: Default::default(), ring_colors: &HashMap::new(),
        };
        let bounds = |p: &Panel| { let r = p.frame(); (r.left, r.top, r.right, r.bottom) };
        let step = |p: &mut Panel| { p.last_step = Instant::now() - std::time::Duration::from_millis(30); p.step(&content); };
        let display = screen(0, 1920, 984, 2.0);
        let work = display.work;
        let inside = |r: RECT| r.left >= work.left && r.right <= work.right && r.top >= work.top && r.bottom <= work.bottom;
        let mut p = Panel::new(std::ptr::null_mut(), true, Anchor { x: work.left + 100, y: work.top, ..Default::default() }, &display, 1.0, &content);
        p.fit_on(&display, 1.0, &content);
        let r = p.frame();
        let (cw, ch) = (r.right-r.left, r.bottom-r.top);
        let top = (work.top + work.bottom - ch) / 2;
        let left = (work.left + work.right - cw) / 2;
        p.anchor = Anchor { x: left, y: top, from_right: false, grows_up: false };
        p.fit_on(&display, 1.0, &content);
        let closed = bounds(&p);
        p.toggle(0, &content);
        for _ in 0..80 { step(&mut p); }
        let open = p.frame();
        assert!(p.is_open());
        assert!(inside(open), "PRECONDITION original opening bug: dpi={} frame={:?}", display.scale, bounds(&p));
        let raw = (p.anchor.x, p.anchor.y);
        let shown = (if p.anchor.from_right { open.right } else { open.left }, if p.anchor.grows_up { open.bottom } else { open.top });
        assert_ne!(raw, shown, "PRECONDITION expected fitted visible anchor, dpi={}", display.scale);
        let before_open = bounds(&p);
        let dx = if open.right + 40 <= work.right {40} else {-40};
        assert!(open.left + dx >= work.left && open.right + dx <= work.right, "PRECONDITION drag room");
        let at = POINT { x: open.left + (open.right-open.left)/2, y: open.top + (open.bottom-open.top)/2 };
        p.carry(at, None, &display, true);
        p.drag_to(POINT { x: at.x + dx, y: at.y }, &display, 1.0, &content);
        assert!(p.is_carried() && inside(p.frame()), "drag itself must stay inside");
        assert_eq!((p.frame().left, p.frame().top), (open.left + dx, open.top));
        p.cancel(&content);
        let mut outside = 0;
        let mut min_top = i32::MAX;
        let mut max_bottom = i32::MIN;
        let mut landed = false;
        for _ in 0..80 {
            step(&mut p);
            let r = p.frame();
            if !inside(r) { outside += 1; }
            min_top = min_top.min(r.top); max_bottom = max_bottom.max(r.bottom);
            if p.has_landed() { landed = true; break; }
        }
        eprintln!("ESC dpi={} raw={:?} visible={:?} outside={} top_min={} bottom_max={} work_y={}..{}", display.scale, raw, shown, outside, min_top, max_bottom, work.top, work.bottom);
        assert!(landed);
        p.fit_on(&display, 1.0, &content);
        assert_eq!(bounds(&p), before_open, "cancel final visible frame must equal pre-drag frame");
        p.close(&content);
        for _ in 0..80 { step(&mut p); }
        assert_eq!(bounds(&p), closed, "closed card must retain original placement");
        assert_eq!(outside,0,"Escape cancellation frame violations");
    }
