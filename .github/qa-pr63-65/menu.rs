
    #[test]
    fn audit_pr63_wheel_crosses_a_wide_tile_row_in_both_directions() {
        let mut items = (0..3).map(|i| action("设置", i, true)).collect::<Vec<_>>();
        items.extend((0..5).map(|column| Item {
            tile: Some(Tile { column, columns: 5, height: 54.0, art: Art::Glass }),
            ..action("背景", 40 + column as u32, true)
        }));
        items.extend((0..6).map(|i| action("设置", 50 + i, true)));
        items.push(action("退出 QuotaGlass", 9, true));
        let mut nav = Navigation::new(vec![page(items)]);
        let height = 160.0;
        nav.scroll(3, height);
        assert_eq!(nav.cursor().scroll, 3);
        nav.scroll(3, height);
        assert_eq!(nav.cursor().scroll, 10);
        nav.scroll(-3, height);
        assert_eq!(nav.cursor().scroll, 3);
        for _ in 0..5 { nav.scroll(3, height); }
        let visible = nav.current().shown(nav.cursor().scroll, nav.current().room(height));
        assert_eq!(visible.last().unwrap().0, nav.current().items.len() - 1);
        for _ in 0..5 { nav.scroll(-3, height); }
        assert_eq!(nav.cursor().scroll, 0);
    }
