//! What hangs around the rings on a festival, and what flies about in a card that was shaken.
//! The shapes match `drawFestival` and `drawCharm` in the Mac version.

use crate::festival::{Charm, Crown, Festival, OUTER};
use crate::motion::Flake;
use crate::paint::{Canvas, Font, Ink};
use std::f64::consts::{PI, TAU};

type Point = (f64, f64);
const WHITE: [f64; 3] = [1.0, 1.0, 1.0];
/// Half the height of a charm, in points.
const SIZE: f64 = 2.9;

pub fn rgb(hex: u32) -> [f64; 3] {
    [16, 8, 0].map(|shift| (hex >> shift & 0xFF) as f64 / 255.0)
}

fn oval((x, y): Point, width: f64, height: f64) -> Vec<Point> {
    (0..40).map(|i| (i as f64 / 40.0 * TAU).sin_cos()).map(|(s, c)| (x + width * c, y + height * s)).collect()
}

fn rect(left: f64, top: f64, width: f64, height: f64) -> Vec<Point> {
    vec![(left, top), (left + width, top), (left + width, top + height), (left, top + height)]
}

fn star((x, y): Point, points: usize, outer: f64, inner: f64, turn: f64) -> Vec<Point> {
    (0..points * 2)
        .map(|corner| {
            let (s, c) = (turn + corner as f64 * PI / points as f64).sin_cos();
            let reach = if corner % 2 == 0 { outer } else { inner };
            (x + reach * s, y - reach * c)
        })
        .collect()
}

/// Goes on from the last point of `path` to `to`, bent toward `a` and `b`.
fn bend(path: &mut Vec<Point>, a: Point, b: Point, to: Point) {
    let Some(from) = path.last().copied() else { return };
    path.extend((1..=14).map(|i| {
        let t = i as f64 / 14.0;
        let u = 1.0 - t;
        let at = |p: [f64; 4]| u * u * u * p[0] + 3.0 * u * u * t * p[1] + 3.0 * u * t * t * p[2] + t * t * t * p[3];
        (at([from.0, a.0, b.0, to.0]), at([from.1, a.1, b.1, to.1]))
    }));
}

/// A place around the ring, clockwise from the top.
fn around(turn: f64, reach: f64) -> Point {
    (reach * turn.sin(), -reach * turn.cos())
}

/// `age` is the time since the festival began to dress the rings: the light goes round and leaves things hanging
/// behind it. All of it keeps its place when the ring unrolls into a gauge.
/// `room` is how much of it fits under the ring.
pub fn dress(canvas: &mut Canvas, look: &Festival, (x, y): Point, zoom: f64, (gauge, room): (f64, f64), age: f64, alpha: f64) {
    let radius = OUTER.0;
    let put = |path: Vec<Point>| -> Vec<Point> { path.into_iter().map(|p| (x + p.0 * zoom, y + p.1 * zoom)).collect() };
    if look.has_snow {
        // One drift on the upper half, deepest at the top, with a soft uneven edge.
        const END: f64 = 1.12;
        let grown = ((age - 0.3) / 1.5).clamp(0.0, 1.0);
        let turns = (0..=80).map(|i| (i as f64 / 40.0 - 1.0) * END);
        let depth = |turn: f64| (turn / END * PI / 2.0).cos().max(0.0);
        let top = |t: f64| radius + 5.4 * depth(t).powf(0.85) * (1.0 + 0.1 * (t * 7.0 + 1.0).sin() + 0.08 * (t * 15.0).sin()) * grown;
        let foot = |t: f64| radius - 1.2 - (t * 23.0).sin().max(0.0) * 1.6 * depth(t) * grown;
        // Cool in the shade underneath, white where the light falls.
        for (color, raised) in [(rgb(0xBFD4F6), 0.0), (WHITE, 1.3)] {
            let mut drift: Vec<Point> = turns.clone().map(|t| around(t, top(t))).collect();
            drift.extend(turns.clone().rev().map(|t| around(t, (foot(t) + raised * t.cos()).min(top(t)))));
            canvas.fill(&put(drift), color, (grown * 3.0).min(1.0) * alpha);
        }
    }
    let color = |i: usize| rgb(look.palette[i % look.palette.len()]);
    if let Some(charm) = look.hangs.filter(|_| !look.palette.is_empty()) {
        for step in look.crown.is_some() as usize..8 {
            let share = step as f64 / 8.0;
            let size = ((age * 40.0 - share * 72.0) / 8.0).clamp(0.0, 1.0);
            // The open bottom of a gauge has nothing to hang on.
            let below = step.abs_diff(4);
            let left = if below < 2 { 1.0 - (gauge * 3.0).min(1.0) } else { 1.0 };
            let left = if below == 0 { left * room } else { left };
            if size > 0.0 && left > 0.0 {
                let (px, py) = around(share * TAU, radius + if look.has_snow && below == 3 { 7.5 } else { 5.5 });
                draw(canvas, charm, (x + px * zoom, y + py * zoom), SIZE * size * zoom, 0.0, color(step), left * alpha, step, None);
            }
        }
    }
    let shown = ((age - 0.2) * 3.0).clamp(0.0, 1.0);
    let Some(crown) = look.crown.filter(|_| shown > 0.0 && !look.palette.is_empty()) else { return };
    match crown {
        Crown::Star => {
            let center = around(0.0, radius + if look.has_snow { 8.5 } else { 6.0 });
            canvas.fill(&put(star(center, 5, 6.6 * shown, 2.9 * shown, 0.0)), color(0), alpha);
        }
        Crown::Ears => {
            for side in [-1.0, 1.0] {
                // They stand up straight, like a cat's.
                let (inside, outside) = (around(side * 0.32, radius + 0.5), around(side * 0.92, radius + 0.5));
                let tip = (side * 36.0, inside.1 - 15.0 * shown);
                let mut ear = vec![inside];
                bend(&mut ear, (side * 23.0, inside.1 - 3.0 * shown), (side * 31.0, tip.1 + 5.0), tip);
                bend(&mut ear, (side * 40.0, tip.1 + 7.0), (side * 42.5, outside.1 - 9.0), outside);
                ear.extend((1..12).map(|i| around(side * (0.92 - 0.6 * i as f64 / 12.0), radius + 0.5)));
                // The inside of the ear, lighter and half as large.
                let middle = (side * 32.5, inside.1 - 1.0);
                let small = ear.iter().map(|p| ((p.0 + middle.0) / 2.0, (p.1 + middle.1) / 2.0)).collect();
                canvas.fill(&put(ear), color(0), alpha);
                canvas.fill(&put(small), rgb(0xFFD3A1), 0.9 * alpha);
            }
        }
        Crown::Moon => {
            let size = 5.8 * shown;
            let arc = |from: f64, to: f64, middle: f64, radius: f64| {
                (0..=32).map(move |i| (from + (to - from) * i as f64 / 32.0).to_radians().sin_cos()).map(move |(s, c)| (middle + radius * c, radius * s))
            };
            let (sin, cos) = (-28f64).to_radians().sin_cos();
            let center = around(PI / 4.0, radius + 6.5);
            let moon = arc(50.0, 310.0, 0.0, size).chain(arc(259.0, 101.0, size * 0.8, size * 0.78));
            canvas.fill(&put(moon.map(|(px, py)| (center.0 + px * cos - py * sin, center.1 + px * sin + py * cos)).collect()), color(0), alpha);
        }
    }
}

/// `size` is about half its height. In pixels. Letters need ink.
#[allow(clippy::too_many_arguments)]
fn draw(canvas: &mut Canvas, charm: Charm, at: Point, size: f64, turn: f64, color: [f64; 3], alpha: f64, seed: usize, ink: Option<&mut Ink>) {
    let (x, y) = at;
    match charm {
        Charm::Snow => canvas.fill(&oval(at, size, size), color, alpha),
        Charm::Bulb => {
            canvas.fill(&oval(at, size * 1.75, size * 1.75), color, alpha * 0.28);
            canvas.fill(&oval(at, size, size), color, alpha);
            canvas.fill(&oval((x - size * 0.225, y - size * 0.275), size * 0.325, size * 0.325), WHITE, alpha * 0.75);
        }
        Charm::Lantern => {
            let gold = rgb(0xFFE08A);
            canvas.fill(&oval(at, size * 1.5, size * 1.25), color, alpha);
            for top in [-1.5, 1.1] {
                canvas.fill(&rect(x - size * 0.6, y + size * top, size * 1.2, size * 0.4), gold, alpha);
            }
            canvas.fill(&rect(x - size * 0.12, y + size * 1.5, size * 0.24, size * 0.9), gold, alpha);
        }
        Charm::Glint => canvas.fill(&star(at, 4, size * 1.8, size * 0.5, turn), color, alpha),
        Charm::Heart => {
            let s = size * 1.25;
            let mut path = vec![(x, y + s)];
            bend(&mut path, (x - s * 1.7, y - s * 0.1), (x - s * 0.8, y - s * 1.35), (x, y - s * 0.45));
            bend(&mut path, (x + s * 0.8, y - s * 1.35), (x + s * 1.7, y - s * 0.1), (x, y + s));
            canvas.fill(&path, color, alpha);
        }
        // Turning over, it shows its edge.
        Charm::Coin => canvas.fill(&oval(at, size * 1.3 * turn.cos().abs().max(0.18), size * 1.3), color, alpha),
        Charm::Mark => {
            let (dx, dy) = (turn.sin() * size * 1.6, -turn.cos() * size * 1.6);
            canvas.stroke((x - dx, y - dy), (x + dx, y + dy), size * 0.9, color, alpha);
        }
        Charm::Glyphs(text) => {
            let Some(ink) = ink else { return };
            // A few sizes are enough, and each letter is drawn only once in each.
            let height = (size * 4.2 / 3.0).round().max(2.0) * 3.0;
            let letter = (text[seed % text.len()] as char).to_string();
            ink.stamp(canvas, &letter, Font::Strong, height, at, color, alpha);
        }
    }
}

/// The card after a shake: a globe full of whatever suits the day. The canvas is the glass alone.
pub fn stir(canvas: &mut Canvas, look: &Festival, providers: &[String], time: f64, zoom: f64, ink: &mut Ink) {
    let palette: &[u32] = match look.shaken {
        Charm::Snow => &[0xFFFFFF],
        Charm::Coin => &[0xFFC23D, 0xFFE08A],
        _ => look.palette,
    };
    let colors: Vec<[f64; 3]> = if palette.is_empty() {
        providers.iter().flat_map(|id| crate::paint::tints(id)).chain([WHITE]).collect()
    } else {
        palette.iter().copied().map(rgb).collect()
    };
    let (width, height) = (canvas.width as f64, canvas.height as f64);
    for i in 0..Flake::COUNT {
        let f = Flake::new(i, time);
        if f.alpha > 0.02 {
            let color = colors[f.color % colors.len()];
            draw(canvas, look.shaken, (f.x * width, f.y * height), SIZE * f.size * zoom, f.turn, color, 0.92 * f.alpha, i, Some(ink));
        }
    }
}
