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

/// Light laid over the rings for a moment. Only one of these plays at a time; see `Panel::step`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Glow {
    /// A festival's own movement.
    pub party: f64,
    pub party_phase: f64,
    /// A light going round while a refresh you asked for is running.
    pub search: f64,
    pub search_phase: f64,
    /// Three slow blinks when little is left.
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

    pub fn blink(seconds: f64) -> f64 {
        if (0.0..3.0).contains(&seconds) { (seconds * PI).sin().powi(2) } else { 0.0 }
    }
}

/// The marks of a dial flying off once, when a week's allowance is full again.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Confetti {
    /// Which dial.
    pub dial: usize,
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

#[cfg(test)]
mod tests {
    use super::*;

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
    fn confetti_ends_in_time() {
        let left = |time| Confetti { dial: 0, time }.scraps().count();
        assert_eq!((left(0.0), left(1.4), left(Confetti::TIME)), (144, 144, 0));
    }
}
