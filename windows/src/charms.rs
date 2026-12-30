//! What hangs around the rings on a festival, and what flies about in a card that was shaken.
//! The shapes match `drawFestival` and `drawCharm` in the Mac version.

use crate::festival::{Charm, Crown, Festival, OUTER};
use crate::motion::Flake;
use crate::paint::{Canvas, Font, Ink};
use std::f64::consts::{PI, TAU};

type Point = (f64, f64);
const WHITE: [f64; 3] = [1.0, 1.0, 1.0];
const INK: [f64; 3] = [0.08, 0.1, 0.22];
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
        Crown::Rabbit => {
            for side in [-1.0, 1.0] {
                // Long and narrow, leaning a little apart.
                let foot = (side * 9.0, -radius);
                let ear = |width: f64, from: f64, to: f64| {
                    let at = |across: f64, up: f64| (foot.0 + side * up * 0.3 + across, foot.1 - up);
                    let mut path = vec![at(-width * 0.6, from)];
                    bend(&mut path, at(-width * 1.5, to * 0.55), at(-width * 0.9, to), at(0.0, to));
                    bend(&mut path, at(width * 0.9, to), at(width * 1.5, to * 0.55), at(width * 0.6, from));
                    path
                };
                canvas.fill(&put(ear(4.2, 0.0, 16.0 * shown)), WHITE, alpha);
                canvas.fill(&put(ear(2.1, 2.0 * shown, 13.0 * shown)), color(0), alpha);
            }
        }
        // The largest carnation, on two leaves.
        Crown::Bloom => {
            let (cx, cy) = (0.0, -radius - 7.0);
            for side in [-1.0, 1.0] {
                let mut leaf = vec![(cx + side * 2.0, cy + 4.5)];
                bend(&mut leaf, (cx + side * 5.0, cy - 1.0), (cx + side * 10.0, cy - 1.0), (cx + side * 13.0 * shown, cy + 2.5));
                bend(&mut leaf, (cx + side * 11.0, cy + 6.5), (cx + side * 6.0, cy + 7.5), (cx + side * 2.0, cy + 4.5));
                canvas.fill(&put(leaf), rgb(0x6FD39A), alpha);
            }
            draw(canvas, Charm::Flower, (x + cx * zoom, y + cy * zoom), 4.4 * shown * zoom, 0.0, color(0), alpha, 0, None);
        }
        // A top hat, a little askew.
        Crown::Hat => {
            let (sin, cos) = 0.16f64.sin_cos();
            let tip = |px: f64, py: f64| {
                let (px, py) = (px * shown, py * shown);
                (px * cos - py * sin + 1.5, px * sin + py * cos - radius - 2.0)
            };
            let mut hat = vec![tip(-6.2, 0.0), tip(-7.0, -12.0)];
            bend(&mut hat, tip(-3.5, -13.4), tip(3.5, -13.4), tip(7.0, -12.0));
            hat.push(tip(6.2, 0.0));
            canvas.fill(&put(hat), rgb(0x5670D6), alpha);
            canvas.fill(&put(vec![tip(-6.4, -1.0), tip(-6.6, -4.2), tip(6.6, -4.2), tip(6.4, -1.0)]), color(1), alpha);
            let mut brim = vec![tip(-11.0, -1.4)];
            bend(&mut brim, tip(-6.0, 0.4), tip(6.0, 0.4), tip(11.0, -1.4));
            bend(&mut brim, tip(9.0, 2.6), tip(-9.0, 2.6), tip(-11.0, -1.4));
            canvas.fill(&put(brim), rgb(0x8FA6FF), alpha);
        }
        // Three leaves that fell together.
        Crown::Leaves => {
            for (px, py, size, turn, hue) in [(-7.0, 4.6, 3.3, -0.75, 0xFFC23D), (7.0, 4.6, 3.3, 0.75, 0xE8503A), (0.0, 7.2, 4.4, 0.0, 0xFF8A3D)] {
                let at = (x + px * zoom, y - (radius + py) * zoom);
                draw(canvas, Charm::Leaf, at, size * shown * zoom, turn, rgb(hue), alpha, 0, None);
            }
        }
        // A bowl of sweet rice balls, steaming.
        Crown::Bowl => {
            let foot = -radius - 0.5;
            for (px, hue) in [(-4.4, 0xFFFFFF), (4.4, 0xFFF1DC), (0.0, 0xFFB9C9)] {
                canvas.fill(&put(oval((px, foot - 7.6 * shown), 2.9 * shown, 2.7 * shown)), rgb(hue), alpha);
            }
            let mut bowl = vec![(-9.0 * shown, foot - 7.0 * shown)];
            bend(&mut bowl, (-8.0 * shown, foot + 0.6), (8.0 * shown, foot + 0.6), (9.0 * shown, foot - 7.0 * shown));
            canvas.fill(&put(bowl), rgb(0xE4574C), alpha);
            canvas.fill(&put(rect(-9.4 * shown, foot - 7.6 * shown, 18.8 * shown, 1.5 * shown)), rgb(0xFFD98A), alpha);
            for px in [-3.6, 0.0, 3.6] {
                let mut wisp = vec![(px, foot - 11.2)];
                bend(&mut wisp, (px + 1.8, foot - 12.6), (px - 1.8, foot - 14.0), (px, foot - 15.6));
                for pair in put(wisp).windows(2) {
                    canvas.stroke(pair[0], pair[1], 0.8 * zoom, WHITE, 0.6 * shown * alpha);
                }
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
    let center = at;
    // A place as far from the center as so many sizes, and the same one after a turn.
    let at = |across: f64, down: f64| (x + across * size, y + down * size);
    let turned = |across: f64, down: f64| at(across * turn.cos() - down * turn.sin(), across * turn.sin() + down * turn.cos());
    match charm {
        Charm::Snow => canvas.fill(&oval(center, size, size), color, alpha),
        Charm::Bulb => {
            canvas.fill(&oval(center, size * 1.75, size * 1.75), color, alpha * 0.28);
            canvas.fill(&oval(center, size, size), color, alpha);
            canvas.fill(&oval((x - size * 0.225, y - size * 0.275), size * 0.325, size * 0.325), WHITE, alpha * 0.75);
        }
        Charm::Lantern => {
            let gold = rgb(0xFFE08A);
            canvas.fill(&oval(center, size * 1.5, size * 1.25), color, alpha);
            for top in [-1.5, 1.1] {
                canvas.fill(&rect(x - size * 0.6, y + size * top, size * 1.2, size * 0.4), gold, alpha);
            }
            canvas.fill(&rect(x - size * 0.12, y + size * 1.5, size * 0.24, size * 0.9), gold, alpha);
        }
        Charm::Glint => canvas.fill(&star(center, 4, size * 1.8, size * 0.5, turn), color, alpha),
        Charm::Heart => {
            let s = size * 1.25;
            let mut path = vec![(x, y + s)];
            bend(&mut path, (x - s * 1.7, y - s * 0.1), (x - s * 0.8, y - s * 1.35), (x, y - s * 0.45));
            bend(&mut path, (x + s * 0.8, y - s * 1.35), (x + s * 1.7, y - s * 0.1), (x, y + s));
            canvas.fill(&path, color, alpha);
        }
        // A carnation: three ruffled layers, the inner ones paler.
        Charm::Flower => {
            for (reach, ruffles, paint, share) in [(1.6, 9.0, color, 1.0), (1.05, 7.0, WHITE, 0.32), (0.55, 5.0, WHITE, 0.45)] {
                let ruffle = (0..126).map(|i| i as f64 / 126.0 * TAU).map(|t| {
                    let (px, py) = around(t + turn, size * reach * (0.86 + 0.2 * (t * ruffles / 2.0).cos().abs()));
                    (x + px, y + py)
                });
                canvas.fill(&ruffle.collect::<Vec<_>>(), paint, alpha * share);
            }
        }
        // Bow ties, and long ones between them.
        Charm::Tie if seed % 2 == 0 => {
            for side in [-1.0, 1.0] {
                let mut path = vec![at(0.0, -0.25)];
                bend(&mut path, at(side * 0.8, -0.6), at(side * 1.3, -1.2), at(side * 1.8, -1.0));
                path.push(at(side * 1.8, 1.0));
                bend(&mut path, at(side * 1.3, 1.2), at(side * 0.8, 0.6), at(0.0, 0.25));
                canvas.fill(&path, color, alpha);
                canvas.stroke(at(side * 0.6, 0.0), at(side * 1.3, 0.0), size * 0.16, INK, alpha * 0.35);
            }
            canvas.fill(&oval((x, y), size * 0.45, size * 0.55), WHITE, alpha);
        }
        Charm::Tie => {
            canvas.fill(&[at(-0.6, -1.7), at(0.6, -1.7), at(0.4, -0.95), at(-0.4, -0.95)], color, alpha);
            canvas.fill(&[at(-0.38, -0.8), at(0.38, -0.8), at(0.85, 1.15), at(0.0, 1.9), at(-0.85, 1.15)], color, alpha);
            for down in [-0.05, 0.65] {
                canvas.stroke(at(-0.4, down + 0.3), at(0.4, down), size * 0.24, WHITE, alpha * 0.8);
            }
        }
        // Maple leaves, and acorns between them.
        Charm::Leaf if seed % 2 == 0 => {
            // Half of one from its tip to its stem; the other half mirrors it.
            const HALF: [Point; 9] = [(0.0, -1.7), (0.35, -0.95), (0.8, -1.15), (0.7, -0.35), (1.6, -0.55), (1.3, 0.05), (1.5, 0.35), (0.6, 0.75), (0.12, 0.8)];
            let left = HALF.iter().rev().map(|p| (-p.0, p.1));
            let whole = HALF.iter().copied().chain([(0.12, 1.7), (-0.12, 1.7)]).chain(left);
            canvas.fill(&whole.map(|p| turned(p.0, p.1)).collect::<Vec<_>>(), color, alpha);
            for vein in [(0.0, -1.1), (0.95, -0.3), (-0.95, -0.3)] {
                canvas.stroke(turned(0.0, 0.7), turned(vein.0, vein.1), size * 0.13, WHITE, alpha * 0.5);
            }
        }
        Charm::Leaf => {
            let mut nut = vec![turned(-0.85, -0.2)];
            bend(&mut nut, turned(-0.85, 0.9), turned(-0.3, 1.2), turned(0.0, 1.6));
            bend(&mut nut, turned(0.3, 1.2), turned(0.85, 0.9), turned(0.85, -0.2));
            canvas.fill(&nut, color, alpha);
            let mut cap = vec![turned(-1.1, -0.1)];
            bend(&mut cap, turned(-1.0, -1.3), turned(1.0, -1.3), turned(1.1, -0.1));
            canvas.stroke(turned(0.0, -0.9), turned(0.15, -1.6), size * 0.3, rgb(0xA8653A), alpha);
            canvas.fill(&cap, rgb(0xA8653A), alpha);
        }
        // Dumplings from the north, and sweet rice balls from the south between them.
        Charm::Dumpling if seed % 2 == 0 => {
            let mut path = vec![at(-1.9, 0.7)];
            bend(&mut path, at(-1.5, -1.6), at(1.5, -1.6), at(1.9, 0.7));
            bend(&mut path, at(1.0, 1.3), at(-1.0, 1.3), at(-1.9, 0.7));
            canvas.fill(&path, rgb(0xFFF0D6), alpha);
            for fold in [-1.0, 0.0, 1.0] {
                canvas.stroke(at(fold * 0.7, -0.65 + 0.2 * fold * fold), at(fold * 0.55, 0.0), size * 0.22, rgb(0xB9813F), alpha);
            }
        }
        Charm::Dumpling => {
            canvas.fill(&oval((x, y), size * 1.2, size * 1.15), color, alpha);
            canvas.fill(&oval(at(0.2, 0.3), size * 0.85, size * 0.75), rgb(0xE88FA6), alpha * 0.18);
            canvas.fill(&oval(at(-0.4, -0.45), size * 0.32, size * 0.24), WHITE, alpha * 0.9);
        }
        Charm::Egg => {
            // Narrower at the top.
            let egg = (0..40).map(|i| (i as f64 / 40.0 * TAU).sin_cos()).map(|(s, c)| at(1.2 * c * (1.0 + 0.16 * s), 1.6 * s));
            canvas.fill(&egg.collect::<Vec<_>>(), color, alpha);
            // Each painted its own way: bands, dots, or a zigzag.
            match seed % 3 {
                0 => for (up, wide) in [(-0.45, 0.72), (0.45, 0.95)] {
                    canvas.stroke(at(-wide, up), at(wide, up), size * 0.26, WHITE, alpha * 0.9);
                },
                1 => for (px, py) in [(0.0, -0.85), (-0.5, -0.1), (0.5, -0.1), (0.0, 0.65)] {
                    canvas.fill(&oval(at(px, py), size * 0.24, size * 0.24), WHITE, alpha * 0.9);
                },
                _ => for i in 0..4 {
                    let zig = |i: i32| at(-0.9 + 0.45 * i as f64, if i % 2 == 0 { 0.3 } else { -0.3 });
                    canvas.stroke(zig(i), zig(i + 1), size * 0.24, WHITE, alpha * 0.9);
                },
            }
        }
        // Turning over, it shows its edge.
        Charm::Coin => canvas.fill(&oval(center, size * 1.3 * turn.cos().abs().max(0.18), size * 1.3), color, alpha),
        Charm::Mark => {
            let (dx, dy) = (turn.sin() * size * 1.6, -turn.cos() * size * 1.6);
            canvas.stroke((x - dx, y - dy), (x + dx, y + dy), size * 0.9, color, alpha);
        }
        Charm::Glyphs(text) => {
            let Some(ink) = ink else { return };
            // A few sizes are enough, and each letter is drawn only once in each.
            let height = (size * 4.2 / 3.0).round().max(2.0) * 3.0;
            let letter = (text[seed % text.len()] as char).to_string();
            ink.stamp(canvas, &letter, Font::Strong, height, center, color, alpha);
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
