//! How things move. The rules match `Motion.swift` on the Mac.

use crate::festival::MARKS;
use std::f64::consts::{PI, TAU};

/// Goes toward its target without overshoot, from wherever it already is, so a change halfway never jumps.
#[derive(Clone, Copy, Debug)]
pub struct Spring {
    pub value: f64,
    pub target: f64,
    velocity: f64,
    /// Higher is quicker; the move takes about 6 / speed seconds.
    speed: f64,
}

impl Spring {
    pub fn from_to(value: f64, target: f64, speed: f64) -> Self {
        Self { target, ..Self::new(value, speed) }
    }

    pub fn new(value: f64, speed: f64) -> Self {
        Self { value, target: value, velocity: 0.0, speed }
    }

    pub fn is_resting(&self) -> bool {
        self.value == self.target && self.velocity == 0.0
    }

    /// Move on from here at this speed.
    pub fn push(&mut self, velocity: f64) {
        self.velocity = velocity;
    }

    pub fn settle(&mut self) {
        (self.value, self.velocity) = (self.target, 0.0);
    }

    /// Exact for any frame length, so it looks the same on every display.
    pub fn step(&mut self, seconds: f64) {
        let offset = self.value - self.target;
        let drift = (self.velocity + self.speed * offset) * seconds;
        let decay = (-self.speed * seconds).exp();
        self.velocity = (self.velocity - self.speed * drift) * decay;
        self.value = self.target + (offset + drift) * decay;
        if (self.value - self.target).abs() < 0.0015 && self.velocity.abs() < 0.02 {
            self.settle();
        }
    }
}

/// How the capsule opens: the timing curve with control points (0.22, 1) and (0.36, 1).
pub fn curve(x: f64) -> f64 {
    let at = |a: f64, b: f64, t: f64| 3.0 * (1.0 - t).powi(2) * t * a + 3.0 * (1.0 - t) * t * t * b + t.powi(3);
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..24 {
        let middle = (low + high) / 2.0;
        *(if at(0.22, 0.36, middle) < x { &mut low } else { &mut high }) = middle;
    }
    at(1.0, 1.0, low)
}

/// Interpolate premultiplied BGRA without compositing one alpha mask over another.
pub fn blend_pixels(from: &[[u8; 4]], to: &[[u8; 4]], out: &mut [[u8; 4]], t: f64) {
    let t = t.clamp(0.0, 1.0);
    let weight = (255.0 * t * t * (3.0 - 2.0 * t)).round() as u32;
    for ((a, b), dst) in from.iter().zip(to).zip(out) {
        *dst = std::array::from_fn(|i| ((a[i] as u32 * (255 - weight) + b[i] as u32 * weight + 127) / 255) as u8);
    }
}

/// A light transition starts from all the providers already visible (empty = unlit).
/// Retargeting stores the current mixture, so no provider abruptly jumps to 100%.
pub fn retarget_light(source: Option<Vec<(String, f64)>>, target: String, progress: f64) -> Vec<(String, f64)> {
    let mut weights = source.unwrap_or_default();
    let progress = if weights.is_empty() { 1.0 } else { progress.clamp(0.0, 1.0) };
    for (_, weight) in &mut weights { *weight *= 1.0 - progress; }
    if let Some(entry) = weights.iter_mut().find(|entry| entry.0 == target) {
        entry.1 += progress;
    } else {
        weights.push((target, progress));
    }
    weights.retain(|(_, weight)| *weight > 0.0);
    weights
}

/// Light laid over the rings for a moment. Only one of these plays at a time; see `Panel::step`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Glow {
    /// A festival's own movement.
    pub party: f64,
    pub party_phase: f64,
    /// A light going round while a refresh you asked for is running.
    pub search: f64,
    pub search_phase: f64,
    /// One slow swell when little is left.
    pub warning: f64,
    /// The moment a ring has filled up after a reset.
    pub flash: f64,
    /// How many marks a light has passed that goes round once, for a short window coming back.
    pub sweep: f64,
}

impl Glow {
    /// How close the travelling light is to a mark.
    pub fn search_light(&self, i: usize) -> f64 {
        let behind = (self.search_phase * 52.0 - i as f64).rem_euclid(MARKS as f64);
        let once = self.sweep - i as f64;
        let light = |behind: f64| if behind >= 0.0 { (1.0 - behind / 18.0).max(0.0) } else { 0.0 };
        (self.search * light(behind)).max(light(once - 1.0))
    }

    pub fn swell(seconds: f64) -> f64 {
        if (0.0..3.0).contains(&seconds) { (seconds * PI / 3.0).sin().powi(2) } else { 0.0 }
    }
}

/// The marks of a dial flying off once, when a week's allowance is full again.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Confetti {
    /// Seconds since it began. The time alone says where everything is, whatever the frame rate.
    pub time: f64,
}

/// One piece of it, from the dial's center.
pub struct Scrap {
    pub ends: ((f64, f64), (f64, f64)),
    pub color: usize,
    pub alpha: f64,
}

impl Confetti {
    /// How brightly the full rings flash as it begins.
    pub fn flash(self) -> f64 {
        (-3.2 * self.time).exp()
    }

    pub const TIME: f64 = 2.6;

    pub fn scraps(self) -> impl Iterator<Item = Scrap> {
        let t = self.time;
        (0..144).filter_map(move |i| {
            let chance = |salt: f64| ((i as f64 * 127.1 + salt * 311.7).sin() * 43758.5453).rem_euclid(1.0);
            let life = 1.5 + 1.1 * chance(1.0);
            if t >= life {
                return None;
            }
            let angle = i as f64 / 72.0 * TAU;
            let from = if i < 72 { 47.0 } else if i < 108 { 33.0 } else { 40.0 };
            let (speed, aside) = (130.0 + 270.0 * chance(2.0), (chance(3.0) - 0.5) * 90.0);
            // The air stops them quickly, then they sink.
            let gone = (1.0 - (-2.6 * t).exp()) / 2.6;
            let (s, c) = (angle.sin(), -angle.cos());
            let x = s * from + (s * speed - c * aside) * gone;
            let y = c * from + (c * speed + s * aside - 70.0) * gone + 105.0 * (t - gone) * (1.0 + 0.5 * chance(4.0));
            let turn = angle + (chance(5.0) - 0.5) * 9.0 * t;
            let flip = ((3.0 + 5.0 * chance(6.0)) * t).cos().abs();
            let length = (3.8 + 2.0 * chance(7.0)) * (0.25 + 0.75 * flip);
            let (dx, dy) = (turn.sin() * length, -turn.cos() * length);
            let fade = ((life - t) / (life * 0.4)).min(1.0);
            Some(Scrap {
                ends: ((x - dx, y - dy), (x + dx, y + dy)),
                color: (chance(8.0) * 4.0) as usize,
                alpha: fade * (0.6 + 0.4 * flip),
            })
        })
    }
}

/// One thing in a card that was shaken: whirled up, then sinking like snow in a globe. In shares of the card.
pub struct Flake {
    pub x: f64,
    pub y: f64,
    pub size: f64,
    pub turn: f64,
    pub alpha: f64,
    pub color: usize,
}

impl Flake {
    pub const COUNT: usize = 90;
    /// Seconds until the last one is gone.
    pub const TIME: f64 = 5.0;

    pub fn new(i: usize, time: f64) -> Self {
        let chance = |salt: f64| ((i as f64 * 91.7 + salt * 269.5).sin() * 43758.5453).rem_euclid(1.0);
        let whirl = (-1.5 * time).exp();
        let sway = 0.035 * (time * (1.0 + chance(2.0)) + chance(3.0) * 6.3).sin() + 0.16 * (chance(4.0) - 0.5) * (time * 7.0).sin() * whirl;
        // It leaves the bottom at once and comes back down slowly.
        let height = 0.9 * chance(1.0) * (1.0 - (-6.0 * time).exp()) + 0.1;
        let sunk = (0.13 + 0.16 * chance(6.0)) * (time - 0.35).max(0.0);
        Self {
            // Evenly spread, where chance would leave gaps.
            x: (i as f64 * 0.618034).fract() + sway,
            y: (1.05 - height + sunk).min(0.985),
            size: 0.7 + 0.6 * chance(7.0),
            turn: chance(8.0) * 6.3 + time * (chance(9.0) - 0.5) * 5.0,
            alpha: (time * 8.0).min(1.0) * ((Self::TIME - 0.6 * chance(10.0) - time) / 1.1).clamp(0.0, 1.0),
            color: (chance(11.0) * 12.0) as usize,
        }
    }
}

/// Notices a card being shaken: a few quick turns from side to side. In points and seconds.
pub struct ShakeSense {
    last: f64,
    extreme: f64,
    heading: f64,
    turns: Vec<f64>,
}

impl ShakeSense {
    pub fn new(x: f64) -> Self {
        Self { last: x, extreme: x, heading: 0.0, turns: Vec::new() }
    }

    pub fn moved(&mut self, x: f64, time: f64) -> bool {
        let step = x - self.last;
        self.last = x;
        if step * self.heading > 0.0 || self.heading == 0.0 {
            if step != 0.0 {
                self.heading = step.signum();
            }
            self.extreme = x;
        } else if (x - self.extreme).abs() > 24.0 {
            self.heading = -self.heading;
            self.extreme = x;
            self.turns.retain(|t| time - t < 1.0);
            self.turns.push(time);
        }
        let is_shaken = self.turns.len() >= 3;
        if is_shaken {
            self.turns.clear();
        }
        is_shaken
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rapid_lights_retarget_from_the_displayed_mixture() {
        let first = retarget_light(None, String::new(), 0.0);
        let second = retarget_light(Some(first), "codex".into(), 0.25);
        let third = retarget_light(Some(second), "claude".into(), 0.40);
        assert_eq!(third.len(), 3);
        assert!((third[0].1 - 0.45).abs() < 1e-9);
        assert!((third[1].1 - 0.15).abs() < 1e-9);
        assert!((third[2].1 - 0.40).abs() < 1e-9);
        let reversed = retarget_light(Some(third), "codex".into(), 0.0);
        assert!((reversed.iter().map(|(_, w)| w).sum::<f64>() - 1.0).abs() < 1e-9);
        let done = retarget_light(Some(reversed), "gemini".into(), 1.0);
        assert_eq!(done, vec![("gemini".to_owned(), 1.0)]);
    }

    #[test]
    fn appearance_blend_keeps_exact_alpha_and_endpoints() {
        let a = [[10, 20, 30, 100]];
        let b = [[100, 120, 160, 200]];
        let mut out = [[0; 4]];
        blend_pixels(&a, &b, &mut out, 0.0);
        assert_eq!(out, a);
        blend_pixels(&a, &b, &mut out, 1.0);
        assert_eq!(out, b);
        blend_pixels(&a, &b, &mut out, 0.5);
        assert!((149..=151).contains(&out[0][3]));
        assert!(out[0][..3].iter().all(|c| *c <= out[0][3]));
    }

    #[test]
    fn a_spring_arrives_without_overshoot_at_any_frame_rate() {
        for rate in [30.0, 60.0, 144.0] {
            let mut spring = Spring::from_to(20.0, 80.0, 8.0);
            let (mut last, mut frames) = (20.0, 0);
            while !spring.is_resting() {
                spring.step(1.0 / rate);
                assert!(spring.value >= last && spring.value <= 80.0);
                (last, frames) = (spring.value, frames + 1);
            }
            assert!((0.8..2.2).contains(&(frames as f64 / rate)));
        }
    }

    #[test]
    fn a_shake_is_quick_and_goes_both_ways() {
        // Swings of 60 points, each taking this long.
        let shaken = |swing: f64| {
            let mut sense = ShakeSense::new(0.0);
            (1..=60).any(|i| {
                let t = i as f64 / 10.0;
                sense.moved(60.0 * if (t as usize) % 2 == 0 { t.fract() } else { 1.0 - t.fract() }, t * swing)
            })
        };
        assert!(shaken(0.2) && !shaken(0.8));
        let mut sense = ShakeSense::new(0.0);
        assert!(!(1..200).any(|i| sense.moved(i as f64 * 5.0, i as f64 / 100.0)));
    }

    #[test]
    fn flakes_settle_in_time() {
        let shown = |time| (0..Flake::COUNT).filter(|i| Flake::new(*i, time).alpha > 0.0).count();
        assert_eq!((shown(1.0), shown(Flake::TIME)), (Flake::COUNT, 0));
    }

    #[test]
    fn confetti_ends_in_time() {
        let left = |time| Confetti { time }.scraps().count();
        assert_eq!((left(0.0), left(1.4), left(Confetti::TIME)), (144, 144, 0));
    }
}
