//! Draws saved situations over a stand-in wallpaper, to look at without a desktop.
//! cargo run --example gallery -- <folder of state files> <output folder> [scale] [colors|white|dark|violet] [purple|blue|orange|deep]

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() -> std::io::Result<()> {
    use quotaglass::charms::stir;
    use quotaglass::festival::{self, Festival};
    use quotaglass::layout::{place, Dress, Layout, HEIGHT, LAYOUTS};
    use quotaglass::motion::{Confetti, Glow};
    use quotaglass::paint::*;
    use quotaglass::refresh::State;
    use quotaglass::sources::read_json;
    use quotaglass::text::Fonts;
    use quotaglass::updates;
    use quotaglass::view::{event_line, readings, shown, updated_text};
    use quotaglass::when::{days_from_civil, Local};
    use std::path::PathBuf;
    use std::time::Instant;

    let arguments: Vec<String> = std::env::args().collect();
    let (from, to) = (PathBuf::from(&arguments[1]), PathBuf::from(&arguments[2]));
    let scale: f64 = arguments.get(3).and_then(|s| s.parse().ok()).unwrap_or(2.0);
    let plain = arguments.get(4).and_then(|name| match &**name {
        "white" => Some([244.0, 246.0, 250.0]),
        "dark" => Some([20.0, 21.0, 26.0]),
        _ => None,
    });
    let mood: Mood = arguments.get(5).and_then(|m| serde_json::from_value(m.as_str().into()).ok()).unwrap_or_default();
    let is_violet = arguments.get(4).is_some_and(|name| name == "violet");
    let bg_ppm = arguments.iter().find_map(|a| a.strip_prefix("--bg-ppm=")).and_then(|p| {
        let bytes = std::fs::read(p).ok()?;
        let mut i = 0;
        let mut next_tok = || {
            while i < bytes.len() && bytes[i].is_ascii_whitespace() { i += 1; }
            if i < bytes.len() && bytes[i] == b'#' {
                while i < bytes.len() && bytes[i] != b'\n' { i += 1; }
                while i < bytes.len() && bytes[i].is_ascii_whitespace() { i += 1; }
            }
            let start = i;
            while i < bytes.len() && !bytes[i].is_ascii_whitespace() { i += 1; }
            std::str::from_utf8(&bytes[start..i]).ok()
        };
        if next_tok()? != "P6" { return None; }
        let w: usize = next_tok()?.parse().ok()?;
        let h: usize = next_tok()?.parse().ok()?;
        let _max: usize = next_tok()?.parse().ok()?;
        let data = bytes.get(i + 1..i + 1 + w * h * 3)?.to_vec();
        Some((w, h, data))
    });
    std::fs::create_dir_all(&to)?;

    // Broad bands of color, the kind of picture that shows glass at its best and text at its worst.
    let wallpaper = |x: f64, y: f64| -> [f64; 3] {
        if let Some((w, h, data)) = &bg_ppm {
            let px = (x.max(0.0) as usize).min(w - 1);
            let py = (y.max(0.0) as usize).min(h - 1);
            let o = (py * w + px) * 3;
            return [data[o] as f64, data[o + 1] as f64, data[o + 2] as f64];
        }
        if let Some(color) = plain {
            return color;
        }
        let bands = if is_violet {
            [(20.0, 40.0, 110.0), (60.0, 100.0, 200.0), (110.0, 80.0, 190.0), (120.0, 60.0, 160.0), (160.0, 80.0, 150.0), (80.0, 50.0, 130.0)]
        } else {
            [(30.0, 60.0, 190.0), (120.0, 170.0, 235.0), (240.0, 190.0, 150.0), (245.0, 120.0, 95.0), (235.0, 90.0, 160.0), (110.0, 50.0, 190.0)]
        };
        let t = ((y + 60.0 * (x / 170.0).sin() - x * 0.35 + 190.0) / 105.0).clamp(0.0, 4.999);
        let (a, b) = (bands[t as usize], bands[t as usize + 1]);
        let f = ((t.fract() - 0.8) * 5.0).clamp(0.0, 1.0);
        let shade = 1.0 - 0.3 * t.fract();
        [(a.0, b.0), (a.1, b.1), (a.2, b.2)].map(|(a, b)| (a * shade * (1.0 - f) + b * f) as f64)
    };
    let only_first = arguments.iter().any(|s| s == "--only-first");
    let theme_arg = arguments.iter().find_map(|a| a.strip_prefix("--theme=")).and_then(|s| s.parse::<usize>().ok()).and_then(|i| THEMES.get(i));
    let mut ink = Ink::new(Fonts::default(), scale);
    if let Some(theme) = theme_arg {
        ink.style.color = theme.text_color;
    }
    if let Some(style) = arguments.iter().find_map(|a| a.strip_prefix("--text-style=")) {
        ink.style = serde_json::from_str(style)?;
    }
    let mut files: Vec<PathBuf> = std::fs::read_dir(from)?.flatten().map(|e| e.path()).collect();
    files.sort();
    let mut jobs: Vec<(PathBuf, String, Option<Festival>)> =
        files.iter().map(|f| (f.clone(), f.file_stem().unwrap_or_default().to_string_lossy().into_owned(), None)).collect();
    if let Some(usual) = files.iter().find(|f| f.file_stem().is_some_and(|n| n == "平时")) {
        let days = (0..365).map(|d| Local { day: days_from_civil(2027, 1, 1) + d, hour: 12, minute: 0, second: 0 });
        let mut festivals: Vec<Festival> = days.filter_map(|d| festival::on(d, false)).collect();
        festivals.dedup();
        jobs.extend(festivals.into_iter().map(|f| (usual.clone(), format!("节日-{}", f.name), Some(f))));
    }
    for (file, name, festival) in jobs {
        let Some(state) = read_json::<State>(&file) else { continue };
        let now = state.providers.iter().flat_map(|p| &p.windows).map(|w| w.observed_at).fold(0.0, f64::max);
        let readings = shown(readings(Some(&state), now));
        let count = readings.len();
        let dials: Vec<_> = readings.iter().map(|r| r.dial.clone()).collect();
        let laid_out = |layout: Layout, ink: &mut Ink| -> Vec<Pose> {
            let dress = festival.map_or(Dress::default(), |f| f.dress());
            let pose = |(i, d): (usize, &quotaglass::view::Dial)| {
                Pose::resting(d, place(layout, i, count, d.hands.len(), rows_width(&dials, i, ink), dress))
            };
            dials.iter().enumerate().map(pose).collect()
        };
        let mut poses = laid_out(Layout::Ring, &mut ink);
        let detail = state.provider.as_ref().and_then(|id| readings.iter().position(|r| r.id == *id));
        let updated = updated_text(Some(&state), state.provider.as_deref().unwrap_or(""), now);
        if let Some(chosen) = &state.provider {
            dials.iter().zip(&mut poses).filter(|(d, _)| d.provider != *chosen).for_each(|(_, p)| p.presence = 0.64);
        }
        let below = detail.map_or(0.0, |i| detail_height(&readings[i], Layout::Ring.open_width(count))) + if state.failure.is_some() { FAILURE } else { 0.0 };
        let mood = theme_arg.map_or(mood, |t| t.mood);
        let ring_colors = match theme_arg {
            Some(theme) => theme.ring_colors.iter().map(|(k, v)| ((*k).to_owned(), *v)).collect(),
            None => arguments.iter().find_map(|a| a.strip_prefix("--ring-colors="))
                .map(serde_json::from_str).transpose()?.unwrap_or_default(),
        };
        let rings_only = theme_arg.map_or_else(|| arguments.iter().any(|s| s == "--rings-only"), |t| t.rings_only);
        let mut scene = Scene {
            ring_colors: &ring_colors,
            rings_only,
            readings: &readings, dials: &dials, poses: &poses,
            size: (whole(if below > 0.0 { Layout::Ring.open_width(count) } else { Layout::Ring.width(count) }, scale), whole(HEIGHT + below, scale)),
            stage: HEIGHT, layout: Layout::Ring, is_loose: false, held: None, handle: 0.0, corner: if below > 0.0 { 0.8 } else { 0.0 },
            left: 0.0, across: Layout::Ring.width(count), open_width: Layout::Ring.open_width(count), grows_up: false, from_right: false,
            detail, clarity: 1.0, is_open: detail.is_some(), focus: None, updated: &updated,
            failure: state.failure.as_deref(), is_clock: false, festival, age: festival::PLAY_TIME,
            lit: mood.provider(), before: None, dots: 0.0, over: [0.0; 2], spin: 0.0,
        };
        let backdrop = |size: (f64, f64)| {
            let (w, h) = Backdrop::size(size.0, size.1);
            let cells: Vec<[u8; 4]> = (0..w * h)
                .map(|i| {
                    let [r, g, b] = wallpaper((i % w) as f64 * CELL - BLEED, (i / w) as f64 * CELL - BLEED).map(|c| c as u8);
                    [b, g, r, 255]
                })
                .collect();
            let mut backdrop = Backdrop::new(w, h, &cells);
            backdrop.tint.mood = mood;
            backdrop
        };
        let behind = backdrop(scene.size);
        let (w, h) = pixel_size(scene.size, scale);
        let (mut panel, mut sheet) = (Canvas::new(w, h), None);
        let start = Instant::now();
        scene.paint(&mut ink, Some(&behind), &mut sheet, &mut panel.pixels);
        let mut canvases = Vec::new();
        if name == "平时" {
            println!("whole panel {:.1} ms", start.elapsed().as_secs_f64() * 1000.0);
            let mut moving = panel.pixels.clone();
            let mut time = |what: &str, scene: &mut Scene, poses: &[Vec<Pose>], change: &dyn Fn(&mut Scene, f64)| {
                let start = Instant::now();
                for i in 1..=60 {
                    change(scene, i as f64 / 60.0);
                    let scene = Scene { poses: &poses[i % poses.len()], ..*scene };
                    scene.paint(&mut ink, Some(&behind), &mut sheet, &mut moving);
                }
                println!("{what} {:.2} ms a frame", start.elapsed().as_secs_f64() * 1000.0 / 60.0);
            };
            scene.festival = festival::on(Local { day: days_from_civil(2026, 12, 25), hour: 12, minute: 0, second: 0 }, false);
            let party: Vec<Vec<Pose>> = (1..=60)
                .map(|i| {
                    let glow = Glow { party: 1.0, party_phase: i as f64 / 60.0, ..Default::default() };
                    poses.iter().map(|p| Pose { glows: vec![glow; p.glows.len()], ..p.clone() }).collect()
                })
                .collect();
            time("rings of a festival", &mut scene, &party, &|_, _| ());
            scene.festival = None;
            let rest = vec![poses.clone()];
            time("nothing moving", &mut scene, &rest, &|_, _| ());
        }
        canvases.insert(0, panel);
        if name == "平时" || name == "节日-情人节" {
            for (layout, _) in LAYOUTS {
                let poses = laid_out(layout, &mut ink);
                let size = (whole(layout.width(count), scale), whole(HEIGHT, scale));
                let (w, h) = pixel_size(size, scale);
                let mut picture = Canvas::new(w, h);
                let scene = Scene { poses: &poses, size, across: layout.width(count), stage: HEIGHT, layout, ..scene };
                scene.paint(&mut ink, Some(&backdrop(size)), &mut None, &mut picture.pixels);
                canvases.push(picture);
            }
        }
        if name == "平时" {
            // Halfway from one layout to another, at the size of the larger one.
            let (from, to) = (laid_out(Layout::Ring, &mut ink), laid_out(Layout::Gauge, &mut ink));
            let start = Instant::now();
            for i in 1..=20 {
                let t = i as f64 / 21.0;
                let halfway: Vec<Pose> = from.iter().zip(&to).map(|(a, b)| Pose { place: a.place.toward(b.place, t), ..a.clone() }).collect();
                let mut picture = Canvas::new(w, h);
                let scene = Scene { poses: &halfway, is_loose: true, handle: 1.0, ..scene };
                scene.paint(&mut ink, Some(&behind), &mut sheet, &mut picture.pixels);
                if i == 10 {
                    canvases.push(picture);
                }
            }
            println!("changing layout {:.2} ms a frame", start.elapsed().as_secs_f64() * 1000.0 / 20.0);
        }
        if name == "每周到点重置" {
            for t in [0.1, 0.4, 0.9, 1.6] {
                // On the desktop this is a window of its own, which reaches further than the card.
                let around = (150.0 * scale) as usize;
                let mut picture = Canvas::new(w + 2 * around, h + 2 * around);
                for (y, row) in canvases[0].pixels.chunks_exact(w).enumerate() {
                    picture.pixels[(y + around) * (w + 2 * around) + around..][..w].copy_from_slice(row);
                }
                let at = |points: f64| (MARGIN + points) * scale + around as f64;
                let place = poses[1].place;
                scatter(&mut picture, Confetti { time: t }, &dials[1].provider, (at(place.x), at(place.y)), place.scale * scale);
                canvases.push(picture);
            }
        }
        if name == "平时" {
            let names = ["全部日志", "以后再说", "下载并安装"].map(String::from).into();
            let letter = Letter::new("QuotaGlass 0.6.0 可以更新了", "现在用的是 0.5.0", &updates::items(updates::own_notes()), names, 900.0, &mut ink);
            canvases.push(letter.draw(None, &mut ink, Some(&backdrop((LETTER, letter.height)))));
        }
        if name == "平时" || name.starts_with("节日") {
            // A shaken card.
            let look = festival.unwrap_or_default();
            let mut globe = Canvas::new(w - 2 * (MARGIN * scale) as usize, h - 2 * (MARGIN * scale) as usize);
            let providers: Vec<String> = dials.iter().map(|d| d.provider.clone()).collect();
            stir(&mut globe, &look, &providers, 1.3, scale, &mut ink);
            globe.clip_to_glass(scale);
            let mut picture = Canvas { width: w, height: h, pixels: canvases[0].pixels.clone() };
            for (i, over) in globe.pixels.iter().enumerate() {
                let edge = (MARGIN * scale) as usize;
                let under = &mut picture.pixels[(i / globe.width + edge) * w + i % globe.width + edge];
                let keep = 1.0 - over[3] as f64 / 255.0;
                *under = [0, 1, 2, 3].map(|c| (under[c] as f64 * keep) as u8 + over[c]);
            }
            canvases.push(picture);
        }
        for e in &state.events {
            let text = event_line(e, now);
            println!("{name}: {text}");
            let width = whole(capsule_width(&text, &mut ink), scale);
            canvases.push(capsule(&text, Some(8.0), width, true, 1.0, &mut ink, Some(&backdrop((width, CAPSULE)))));
        }
        for (i, canvas) in canvases.iter().enumerate() {
            if only_first && i > 0 { break; }
            let mut bytes = Vec::with_capacity(54 + canvas.pixels.len() * 4);
            bytes.extend(b"BM");
            bytes.extend((54 + canvas.pixels.len() as u32 * 4).to_le_bytes());
            bytes.extend([0, 0, 0, 0, 54, 0, 0, 0, 40, 0, 0, 0]);
            bytes.extend((canvas.width as i32).to_le_bytes());
            bytes.extend((-(canvas.height as i32)).to_le_bytes());
            bytes.extend([1, 0, 32, 0]);
            bytes.extend([0; 24]);
            for (at, p) in canvas.pixels.iter().enumerate() {
                let back = wallpaper((at % canvas.width) as f64 / scale, (at / canvas.width) as f64 / scale);
                let keep = 1.0 - p[3] as f64 / 255.0;
                bytes.extend([2, 1, 0].map(|c| (p[2 - c] as f64 + back[c] * keep) as u8));
                bytes.push(255);
            }
            std::fs::write(to.join(format!("{name}{}.bmp", if i > 0 { format!("-提示{i}") } else { String::new() })), bytes)?;
        }
    }
    Ok(())
}
