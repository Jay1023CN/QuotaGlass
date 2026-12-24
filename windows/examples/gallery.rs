//! Draws saved situations over a stand-in wallpaper, to look at without a desktop.
//! cargo run --example gallery -- <folder of state files> <output folder> [scale]

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() -> std::io::Result<()> {
    use quotaglass::festival::{self, Festival, PLAY_TIME};
    use quotaglass::paint::*;
    use quotaglass::refresh::State;
    use quotaglass::sources::read_json;
    use quotaglass::text::Fonts;
    use quotaglass::view::{event_body, event_title, readings, updated_text};
    use quotaglass::when::{days_from_civil, Local};
    use std::collections::HashMap;
    use std::path::PathBuf;

    let arguments: Vec<String> = std::env::args().collect();
    let (from, to) = (PathBuf::from(&arguments[1]), PathBuf::from(&arguments[2]));
    let scale: f64 = arguments.get(3).and_then(|s| s.parse().ok()).unwrap_or(2.0);
    std::fs::create_dir_all(&to)?;

    // Broad bands of color, the kind of picture that shows glass at its best and text at its worst.
    let wallpaper = |x: f64, y: f64| -> [f64; 3] {
        let bands = [(30.0, 60.0, 190.0), (120.0, 170.0, 235.0), (240.0, 190.0, 150.0), (245.0, 120.0, 95.0), (235.0, 90.0, 160.0), (110.0, 50.0, 190.0)];
        let t = ((y + 60.0 * (x / 170.0).sin() - x * 0.35 + 190.0) / 105.0).clamp(0.0, 4.999);
        let (a, b) = (bands[t as usize], bands[t as usize + 1]);
        let f = ((t.fract() - 0.8) * 5.0).clamp(0.0, 1.0);
        let shade = 1.0 - 0.3 * t.fract();
        [(a.0, b.0), (a.1, b.1), (a.2, b.2)].map(|(a, b)| (a * shade * (1.0 - f) + b * f) as f64)
    };
    let mut fonts = Fonts::default();
    let mut files: Vec<PathBuf> = std::fs::read_dir(from)?.flatten().map(|e| e.path()).collect();
    files.sort();
    let mut times: Vec<f64> = Vec::new();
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
        let readings = readings(Some(&state), now);
        let dials: Vec<_> = readings.iter().flat_map(|r| r.dials.clone()).collect();
        let levels: HashMap<_, _> = dials.iter().map(|d| (d.id.clone(), d.remaining.unwrap_or(0.0))).collect();
        let detail = state.provider.as_ref().and_then(|id| readings.iter().position(|r| r.id == *id));
        let updated = updated_text(Some(&state), now);
        let scene = Scene {
            readings: &readings, dials: &dials, levels: &levels, detail, open: detail.is_some() as u8 as f64,
            hovered: None, focus: None, updated: &updated, failure: state.failure.as_deref(), is_clock: false,
            festival, time: PLAY_TIME,
        };
        let backdrop = |size: (f64, f64)| {
            let (w, h) = Backdrop::size(size.0, size.1);
            let cells: Vec<[u8; 4]> = (0..w * h)
                .map(|i| {
                    let [r, g, b] = wallpaper((i % w) as f64 * CELL - BLEED, (i / w) as f64 * CELL - BLEED).map(|c| c as u8);
                    [b, g, r, 255]
                })
                .collect();
            Backdrop::new(w, h, &cells)
        };
        let behind = backdrop(scene.size());
        let start = std::time::Instant::now();
        let mut canvases = vec![scene.paint(scale, &mut fonts, Some(&behind), &mut None)];
        times.push(start.elapsed().as_secs_f64() * 1000.0);
        for e in &state.events {
            canvases.push(bubble(&e.provider, &event_title(e, now), &event_body(e, now), scale, &mut fonts, Some(&backdrop(BUBBLE))));
        }
        for (i, canvas) in canvases.iter().enumerate() {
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
    println!("first panel {:.1} ms, last {:.1} ms", times[0], times[times.len() - 1]);
    Ok(())
}
