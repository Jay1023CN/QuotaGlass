//! How the rings dress up on a day worth marking. The share that is lit never changes.
//! The list matches `Festival` in the Mac version.

use crate::when::{civil, Local};
use std::f64::consts::{PI, TAU};
use std::sync::OnceLock;

pub const MARKS: usize = 72;
/// The movement plays for this many seconds when the panel opens, then fades out within another.
pub const PLAY_TIME: f64 = 5.0;

/// Where a ring lies: its outer radius, and how long its marks are compared with a ring of their own.
pub type Band = (f64, f64);
pub const OUTER: Band = (52.0, 0.95);
pub const INNER: Band = (37.0, 0.75);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Shape {
    #[default]
    Ring,
    Heart,
    Crescent,
    Wave,
    /// Every nth mark is longer.
    Rays(usize),
    /// Each mark is as long as its digit.
    Digits(&'static [u8]),
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Motion {
    #[default]
    Still,
    Twinkle,
    Chase,
    Breathe,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Festival {
    pub name: &'static str,
    /// Colors taken in turn, `run` marks at a time. Empty keeps each provider's own.
    pub palette: &'static [u32],
    pub run: usize,
    /// Only every nth mark takes a color, like bulbs on a string; the others keep their provider's.
    pub every: usize,
    pub shape: Shape,
    pub motion: Motion,
    pub reversed: bool,
}

/// The digits of pi, as many as there are marks.
const DIGITS: &[u8] = b"314159265358979323846264338327950288419716939937510582097494459230781640";
/// "1024" in ASCII, where a one is a long mark.
const BITS: &[u8] = b"11881118118811111188118111881811";

/// Month and day of 春节, 元宵, 端午, 七夕, 中秋 and 重阳, from 2026 on.
const LUNAR: [[u16; 6]; 20] = [
    [217, 303, 619, 819, 925, 1018],
    [206, 220, 609, 808, 915, 1008],
    [126, 209, 528, 826, 1003, 1026],
    [213, 227, 616, 816, 922, 1016],
    [203, 217, 605, 805, 912, 1005],
    [123, 206, 624, 824, 1001, 1024],
    [211, 225, 612, 812, 919, 1012],
    [131, 214, 601, 801, 908, 1001],
    [219, 305, 620, 820, 927, 1020],
    [208, 222, 610, 810, 916, 1009],
    [128, 211, 530, 828, 1004, 1027],
    [215, 301, 618, 817, 924, 1017],
    [204, 218, 607, 807, 913, 1007],
    [124, 207, 527, 826, 1002, 1026],
    [212, 226, 614, 814, 920, 1014],
    [201, 215, 603, 803, 910, 1003],
    [122, 205, 622, 822, 928, 1022],
    [210, 224, 611, 811, 917, 1011],
    [130, 213, 531, 731, 1005, 1029],
    [217, 303, 619, 819, 925, 1018],
];

fn date(day: i64) -> (i64, u16) {
    let (year, month, day) = civil(day);
    (year, (month * 100 + day) as u16)
}

fn lunar(day: i64) -> Option<usize> {
    let (year, date) = date(day);
    LUNAR.get(usize::try_from(year - 2026).ok()?)?.iter().position(|d| *d == date)
}

const fn dress(name: &'static str, palette: &'static [u32], run: usize, shape: Shape, motion: Motion) -> Option<Festival> {
    Some(Festival { name, palette, run, every: 1, shape, motion, reversed: false })
}

pub fn on(now: Local, all_full: bool) -> Option<Festival> {
    use {Motion::*, Shape::*};
    if lunar(now.day + 1) == Some(0) {
        return dress("除夕", &[0xFFD24D, 0xFF5B4A, 0xFF8FC0], 1, Rays(3), Twinkle);
    }
    match lunar(now.day) {
        Some(0) => return dress("春节", &[0xFFD24D, 0xFF3B30, 0xFF3B30, 0xFF3B30], 1, Rays(4), Chase),
        Some(1) => return dress("元宵", &[0xFFD27A, 0xFFF0C8], 3, Ring, Breathe),
        Some(2) => return dress("端午", &[0x3FCF7F, 0x8BE8A8], 2, Wave, Still),
        Some(3) => return dress("七夕", &[0xFF7AB8, 0xC89BFF], 4, Heart, Breathe),
        Some(4) => return dress("中秋", &[0xFFE08A, 0xFFF1C2], 6, Crescent, Breathe),
        Some(_) => return dress("重阳", &[0xFFB52E, 0xFFDD66], 1, Rays(2), Still),
        None => {}
    }
    const RED: u32 = 0xFF3B30;
    match date(now.day).1 {
        101 => dress("元旦", &[0xFFD96B, 0xFFFFFF], 6, Rays(6), Chase),
        214 => dress("情人节", &[0xFF4D7D, 0xFF9DB8], 3, Heart, Breathe),
        314 => dress("π 日", &[], 1, Digits(DIGITS), Chase),
        401 => Some(Festival { name: "愚人节", run: 1, reversed: true, ..Default::default() }),
        501 => dress("劳动节", &[0xFFC02E, 0xFFE27A], 3, Rays(6), Chase),
        601 => dress("儿童节", &[0xFF7FA5, 0xFFD95A, 0x6FE3B0, 0x6CC6FF, 0xC39BFF], 4, Wave, Still),
        1001 => dress("国庆", &[0xFFD84A, RED, RED, RED, RED, RED, RED, RED, RED], 1, Rays(9), Twinkle),
        1024 => dress("10 月 24 日", &[0x3BE37E], 1, Digits(BITS), Chase),
        1031 => dress("万圣节", &[0xFF8A1F, 0xA45BFF], 6, Ring, Twinkle),
        1224 | 1225 => Some(Festival {
            name: "圣诞", palette: &[0xFF4B4B, 0x3DDC7C, 0xFFD24D, 0x5AA9FF], run: 1, every: 6, motion: Breathe, ..Default::default()
        }),
        1231 => dress("12 月 31 日", &[0xFFE3A0], 1, Ring, Chase),
        _ if all_full => {
            dress("三家都满格", &[0xFF6B6B, 0xFFB04D, 0xFFE45C, 0x5FE08C, 0x5CC8FF, 0xB58CFF], 12, Ring, Chase)
        }
        _ if (2..5).contains(&now.hour) => dress("深夜", &[0x8FA0FF, 0xC4CCFF], 6, Ring, Breathe),
        _ => None,
    }
}

/// The year now ending, in its last hour.
pub fn ending_year(now: Local) -> Option<i64> {
    let (year, day) = date(now.day);
    (day == 1231 && now.hour == 23).then_some(year)
}

/// Evenly spaced points around a heart, clockwise from its notch, with y pointing down.
fn heart() -> &'static [(f64, f64)] {
    static POINTS: OnceLock<Vec<(f64, f64)>> = OnceLock::new();
    POINTS.get_or_init(|| {
        let outline: Vec<(f64, f64)> = (0..=720)
            .map(|step| {
                let t = step as f64 / 720.0 * TAU;
                let y = 13.0 * t.cos() + 2.5 - 5.0 * (2.0 * t).cos() - 2.0 * (3.0 * t).cos() - (4.0 * t).cos();
                (16.0 * t.sin().powi(3) * 2.7, y * -2.7)
            })
            .collect();
        let mut lengths = vec![0.0];
        for pair in outline.windows(2) {
            lengths.push(lengths[lengths.len() - 1] + (pair[1].0 - pair[0].0).hypot(pair[1].1 - pair[0].1));
        }
        let total = lengths[lengths.len() - 1];
        (0..MARKS).map(|i| outline[lengths.partition_point(|l| *l < total * i as f64 / MARKS as f64)]).collect()
    })
}

impl Festival {
    /// Which of the marks that dress up this one is.
    fn bulb(&self, i: usize) -> Option<usize> {
        let every = self.every.max(1);
        (i % every == every / 2).then_some(i / every)
    }

    pub fn color(&self, i: usize) -> Option<[f64; 3]> {
        let i = self.bulb(i)?;
        let hex = self.palette.get(i / self.run.max(1) % self.palette.len().max(1))?;
        Some([16, 8, 0].map(|shift| (hex >> shift & 0xFF) as f64 / 255.0))
    }

    /// How much brighter (up to 1) or fainter (down to -1) a mark is. `strength` fades the movement in and out,
    /// and `phase` slows down with it, so everything comes to rest gently.
    pub fn glow(&self, i: usize, phase: f64, strength: f64) -> f64 {
        let Some(i) = self.bulb(i) else { return 0.0 };
        let group = i / self.run.max(1);
        strength
            * match self.motion {
                Motion::Still => 0.0,
                Motion::Twinkle => 0.4 * (phase * 2.4 + (group % 4) as f64 * 1.9 + group as f64 * 0.7).sin(),
                Motion::Breathe => 0.4 * (phase * 2.0).sin(),
                Motion::Chase => (1.0 - (phase * 40.0 - i as f64).rem_euclid(MARKS as f64) / 16.0).max(0.0),
            }
    }

    /// The inner and outer end of a mark, from the ring's center with y pointing down.
    /// `lead` is 1 for the leading mark, which reaches a little further in, and 0 for all others.
    pub fn mark(&self, i: usize, band: Band, lead: f64, phase: f64, strength: f64) -> ((f64, f64), (f64, f64)) {
        let (radius, long) = band;
        if self.shape == Shape::Heart {
            let point = (heart()[i].0 * radius / 42.0, heart()[i].1 * radius / 42.0);
            let scale = 1.0 - (7.0 + 2.5 * lead) * long / point.0.hypot(point.1);
            return ((point.0 * scale, point.1 * scale), point);
        }
        let (outer, length) = self.reach(i, band, lead, phase, strength);
        let (sin, cos) = self.turn(i).sin_cos();
        (((outer - length) * sin, -(outer - length) * cos), (outer * sin, -outer * cos))
    }

    fn turn(&self, i: usize) -> f64 {
        i as f64 / MARKS as f64 * TAU * if self.reversed { -1.0 } else { 1.0 }
    }

    /// How far out a mark ends, and how long it is.
    fn reach(&self, i: usize, (radius, long): Band, lead: f64, phase: f64, strength: f64) -> (f64, f64) {
        let turn = self.turn(i);
        let (mut outer, mut length) = (radius, 8.5 + 2.5 * lead);
        match self.shape {
            Shape::Ring | Shape::Heart => {}
            Shape::Crescent => length = 4.0 + 9.0 * (1.0 + (turn - 1.25 * PI).cos()) / 2.0 + 2.5 * lead,
            Shape::Wave => outer += long * (1.0 + 1.2 * strength) * (turn * 6.0 - phase * 5.0).sin(),
            Shape::Rays(every) => {
                if i % every == 0 {
                    outer += 3.0 * long;
                    length += 3.0;
                }
            }
            Shape::Digits(digits) => {
                outer += 1.0;
                length = 4.0 + (digits[i % digits.len()] - b'0') as f64 + 1.5 * lead;
            }
        }
        (outer, length * long)
    }

    /// The same mark on its way to a half dial, and how much of it is still there. Neighbors merge,
    /// since half a dial has room for fewer, and marks crossing the bottom fade so they never touch the text.
    pub fn gauge_mark(&self, i: usize, band: Band, lead: f64, phase: f64, strength: f64, gauge: f64) -> ((f64, f64), (f64, f64), f64) {
        let round = self.mark(i, band, lead, phase, strength);
        if gauge <= 0.0 {
            return (round.0, round.1, 1.0);
        }
        let (every, count, radius) = if band == INNER { (2, 36, 40.5) } else { (3, 48, OUTER.0) };
        let merges = i % every == every - 1;
        let j = i - i / every - merges as usize;
        let to = (-105.0 + 210.0 * j as f64 / (count - 1) as f64).to_radians();
        let turn = self.turn(i) + (to - self.turn(i)) * gauge;
        let (outer, length) = self.reach(i, band, lead, phase, strength);
        let outer = outer + (radius - band.0) * gauge;
        let (sin, cos) = turn.sin_cos();
        let mut ends = (((outer - length) * sin, -(outer - length) * cos), (outer * sin, -outer * cos));
        if self.shape == Shape::Heart {
            let mix = |a: (f64, f64), b: (f64, f64)| (a.0 + (b.0 - a.0) * gauge, a.1 + (b.1 - a.1) * gauge);
            ends = (mix(round.0, ends.0), mix(round.1, ends.1));
        }
        let degrees = turn.to_degrees().rem_euclid(360.0);
        let low = ((degrees - 104.0) / 18.0).min((256.0 - degrees) / 18.0).clamp(0.0, 1.0);
        let left = (1.0 - if merges { gauge } else { 0.0 }) * (1.0 - low * (gauge * 4.0).min(1.0));
        (ends.0, ends.1, left.clamp(0.0, 1.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::when::days_from_civil;

    fn name(year: i64, month: u32, day: u32, hour: u32) -> &'static str {
        let now = Local { day: days_from_civil(year, month, day), hour, minute: 0, second: 0 };
        on(now, false).map_or("", |f| f.name)
    }

    #[test]
    fn lunar_and_fixed_days() {
        assert_eq!(name(2027, 2, 5, 12), "除夕");
        assert_eq!(name(2027, 2, 6, 12), "春节");
        assert_eq!(name(2030, 2, 3, 12), "春节");
        assert_eq!(name(2026, 9, 25, 12), "中秋");
        assert_eq!(name(2026, 12, 24, 3), "圣诞");
        assert_eq!(name(2026, 11, 3, 3), "深夜");
        assert_eq!(name(2026, 11, 3, 12), "");
        assert_eq!(name(2090, 1, 1, 12), "元旦");
    }

    #[test]
    fn marks_stay_inside_their_column() {
        let days = (0..366).map(|d| Local { day: days_from_civil(2027, 1, 1) + d, hour: 12, minute: 0, second: 0 });
        for festival in days.filter_map(|d| on(d, true)) {
            for i in 0..MARKS {
                for (phase, strength) in [(0.0, 0.0), (0.4, 0.8), (3.0, 1.0), (PLAY_TIME, 0.0)] {
                    let (inner, outer) = festival.mark(i, OUTER, 1.0, phase, strength);
                    let glow = festival.glow(i, phase, strength);
                    assert!(inner.0.hypot(inner.1) < outer.0.hypot(outer.1) && outer.0.hypot(outer.1) < 63.0, "{}", festival.name);
                    assert!(outer.0.abs() < 57.0 && (-1.0..=1.0).contains(&glow), "{}", festival.name);
                }
                assert_eq!(festival.glow(i, PLAY_TIME, 0.0), 0.0);
            }
        }
    }
}
