//! How the rings dress up on a day worth marking. The lit share and its color are always the quota's;
//! what a day adds hangs around the ring or bends its marks.
//! The list matches `Festival` in the Mac version.

use crate::layout::Dress;
use crate::when::{civil, Local};
use std::f64::consts::{PI, TAU};
use std::sync::OnceLock;

pub const MARKS: usize = 72;
/// Everything is in place this long after opening, and then rests.
pub const PLAY_TIME: f64 = 2.4;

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

/// What hangs around the ring, and flies about when the card is shaken.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Charm {
    Bulb,
    Lantern,
    Glint,
    Heart,
    Coin,
    Snow,
    Flower,
    Tie,
    Leaf,
    Dumpling,
    Clover,
    Egg,
    Drop,
    Flame,
    #[default]
    Mark,
    Glyphs(&'static [u8]),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Crown {
    Star,
    Ears,
    Rabbit,
    Moon,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Festival {
    pub name: &'static str,
    pub palette: &'static [u32],
    /// Eight of these around the ring, in the palette's colors.
    pub hangs: Option<Charm>,
    pub crown: Option<Crown>,
    pub has_snow: bool,
    pub shape: Shape,
    pub reversed: bool,
    /// What a shaken card is full of. An ordinary day has the marks of its own dials.
    pub shaken: Charm,
}

impl Festival {
    /// What the dials have to make room for.
    pub fn dress(&self) -> Dress {
        Dress { in_heart: self.shape == Shape::Heart, is_hung: self.hangs.is_some() || self.crown.is_some() || self.has_snow }
    }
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

/// Diwali in India, from 2026 on. It follows a calendar of its own, so there is none after this list.
const DIWALI: [u16; 10] = [1108, 1029, 1017, 1105, 1026, 1114, 1102, 1022, 1110, 1030];

/// Easter Sunday of the western churches, as month and day.
fn easter(year: i64) -> u16 {
    let (a, b, c) = (year % 19, year / 100, year % 100);
    let h = (19 * a + b - b / 4 - (b - (b + 8) / 25 + 1) / 3 + 15) % 30;
    let l = (32 + 2 * (b % 4) + 2 * (c / 4) - h - c % 4) % 7;
    let n = h + l - 7 * ((a + 11 * h + 22 * l) / 451) + 114;
    (n / 31 * 100 + n % 31 + 1) as u16
}

/// Days that fall on another date each year.
fn moving(day: i64) -> Option<&'static str> {
    let (year, date) = date(day);
    // Sunday is 0. Day 0 was a Thursday.
    let (weekday, week) = ((day + 4).rem_euclid(7), (date % 100 - 1) / 7);
    // In Beijing, whatever the time zone here. Holds for this century.
    let y = year - 2000;
    let solstice = 1200 + ((y * 2422 + 219_400) / 10_000 - y / 4);
    match (date / 100, weekday, week) {
        (5, 0, 1) => Some("母亲节"),
        (6, 0, 2) => Some("父亲节"),
        (11, 4, 3) => Some("感恩节"),
        (12, ..) if (2026..2100).contains(&year) && i64::from(date) == solstice => Some("冬至"),
        (3 | 4, 0, _) if date == easter(year) => Some("复活节"),
        _ if usize::try_from(year - 2026).ok().and_then(|i| DIWALI.get(i)) == Some(&date) => Some("排灯节"),
        _ => None,
    }
}

fn lunar(day: i64) -> Option<usize> {
    let (year, date) = date(day);
    LUNAR.get(usize::try_from(year - 2026).ok()?)?.iter().position(|d| *d == date)
}

pub fn on(now: Local, all_full: bool) -> Option<Festival> {
    use Charm::*;
    use Shape::*;
    let dress = |name, palette, shape, shaken| Festival { name, palette, shape, shaken, ..Default::default() };
    // The same things hang around the ring and fly about.
    let hung = |name, palette, charm| Festival { hangs: Some(charm), ..dress(name, palette, Ring, charm) };
    const RED_AND_GOLD: &[u32] = &[0xFF4B3E, 0xFFC23D];
    if lunar(now.day + 1) == Some(0) {
        return Some(Festival { shaken: Coin, ..hung("除夕", RED_AND_GOLD, Lantern) });
    }
    if let Some(which) = lunar(now.day) {
        return Some(match which {
            0 => Festival { shaken: Coin, ..hung("春节", RED_AND_GOLD, Lantern) },
            1 => hung("元宵", &[0xFFB347, 0xFF6B4A], Lantern),
            2 => Festival { shape: Wave, shaken: Mark, ..hung("端午", &[0x4FD08A, 0xFF6B5E, 0xFFFFFF, 0x5AA9FF, 0xFFD24D], Bulb) },
            3 => dress("七夕", &[0xFF7AB8, 0xC89BFF], Shape::Heart, Charm::Heart),
            4 => Festival { crown: Some(Crown::Moon), ..dress("中秋", &[0xFFE08A, 0xFFF1C2], Crescent, Glint) },
            _ => dress("重阳", &[0xFFB52E, 0xFFDD66], Rays(2), Coin),
        });
    }
    if let Some(name) = moving(now.day) {
        return Some(match name {
            "母亲节" => hung(name, &[0xFF7F9C, 0xFFC2D1], Flower),
            "父亲节" => hung(name, &[0x5AA9FF, 0xFFC95A], Tie),
            "感恩节" => hung(name, &[0xFF8A3D, 0xFFC23D, 0xE8603C], Leaf),
            "冬至" => hung(name, &[0xFFF4E0, 0xFFD9A0], Dumpling),
            "复活节" => Festival { crown: Some(Crown::Rabbit), ..hung(name, &[0xFFB3D1, 0xFFE58A, 0xA8E6B0, 0xA9D4FF], Egg) },
            _ => hung(name, &[0xFFB02E, 0xFF6BA8, 0xB58CFF], Flame),
        });
    }
    Some(match date(now.day).1 {
        101 => hung("元旦", &[0xFFD96B, 0xFFFFFF], Glint),
        214 => dress("情人节", &[0xFF4D7D, 0xFF9DB8], Shape::Heart, Charm::Heart),
        314 => dress("π 日", &[0xFFFFFF, 0x9FD8FF], Digits(DIGITS), Glyphs(DIGITS)),
        317 => hung("圣帕特里克节", &[0x3DDC7C, 0x9BE86B], Clover),
        401 => Festival { reversed: true, ..dress("愚人节", &[0xFFFFFF, 0xFFD24D], Ring, Glyphs(b"??!")) },
        413 => Festival { shape: Wave, ..hung("泼水节", &[0x5CC8FF, 0xBDEBFF, 0xFFFFFF], Drop) },
        501 => dress("劳动节", &[0xFFC02E, 0xFFE27A], Rays(6), Coin),
        601 => Festival { shape: Wave, ..hung("儿童节", &[0xFF7FA5, 0xFFD95A, 0x6FE3B0, 0x6CC6FF, 0xC39BFF], Bulb) },
        1001 => hung("国庆", &[0xFFD84A, 0xFF5548], Glint),
        1024 => dress("10 月 24 日", &[0x3BE37E], Digits(BITS), Glyphs(b"01")),
        1031 => Festival { crown: Some(Crown::Ears), ..dress("万圣节", &[0xFF8A1F, 0xA45BFF], Ring, Bulb) },
        1102 => hung("亡灵节", &[0xFF9A2E, 0xFFC83D, 0xD98BFF], Flower),
        1224 | 1225 => Festival {
            crown: Some(Crown::Star), has_snow: true, shaken: Snow, ..hung("圣诞", &[0xFFD24D, 0xFF5A52, 0x3DDC7C, 0x5AA9FF], Bulb)
        },
        1231 => hung("12 月 31 日", &[0xFFE3A0, 0xFFFFFF], Glint),
        _ if all_full => hung("三家都满格", &[0xFF6B6B, 0xFFB04D, 0xFFE45C, 0x5FE08C, 0x5CC8FF, 0xB58CFF], Bulb),
        _ if (2..5).contains(&now.hour) => {
            Festival { crown: Some(Crown::Moon), ..dress("深夜", &[0xC4CCFF, 0xFFFFFF], Ring, Glint) }
        }
        _ => return None,
    })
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
    /// How much brighter a mark is while the light passes it. `strength` fades it in and out.
    pub fn glow(&self, i: usize, phase: f64, strength: f64) -> f64 {
        let behind = phase * 44.0 - i as f64;
        if behind < 0.0 { 0.0 } else { strength * 0.6 * (1.0 - behind / 20.0).max(0.0) }
    }

    /// The inner and outer end of a mark, from the ring's center with y pointing down.
    /// `lead` is 1 for the leading mark, which reaches a little further in, and 0 for all others.
    pub fn mark(&self, i: usize, band: Band, lead: f64, phase: f64) -> ((f64, f64), (f64, f64)) {
        let (radius, long) = band;
        if self.shape == Shape::Heart {
            let point = (heart()[i].0 * radius / 42.0, heart()[i].1 * radius / 42.0);
            let scale = 1.0 - (7.0 + 2.5 * lead) * long / point.0.hypot(point.1);
            return ((point.0 * scale, point.1 * scale), point);
        }
        let (outer, length) = self.reach(i, band, lead, phase);
        let (sin, cos) = self.turn(i).sin_cos();
        (((outer - length) * sin, -(outer - length) * cos), (outer * sin, -outer * cos))
    }

    fn turn(&self, i: usize) -> f64 {
        i as f64 / MARKS as f64 * TAU * if self.reversed { -1.0 } else { 1.0 }
    }

    /// How far out a mark ends, and how long it is.
    fn reach(&self, i: usize, (radius, long): Band, lead: f64, phase: f64) -> (f64, f64) {
        let turn = self.turn(i);
        let (mut outer, mut length) = (radius, 8.5 + 2.5 * lead);
        match self.shape {
            Shape::Ring | Shape::Heart => {}
            Shape::Crescent => length = 4.0 + 9.0 * (1.0 + (turn - 1.25 * PI).cos()) / 2.0 + 2.5 * lead,
            Shape::Wave => outer += long * (turn * 6.0 - phase).sin(),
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
    pub fn gauge_mark(&self, i: usize, band: Band, lead: f64, phase: f64, gauge: f64) -> ((f64, f64), (f64, f64), f64) {
        let round = self.mark(i, band, lead, phase);
        if gauge <= 0.0 {
            return (round.0, round.1, 1.0);
        }
        let (every, count, radius) = if band == INNER { (2, 36, 40.5) } else { (3, 48, OUTER.0) };
        let merges = i % every == every - 1;
        let j = i - i / every - merges as usize;
        let to = (-105.0 + 210.0 * j as f64 / (count - 1) as f64).to_radians();
        let turn = self.turn(i) + (to - self.turn(i)) * gauge;
        let (outer, length) = self.reach(i, band, lead, phase);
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
    fn moving_days() {
        for (year, dates) in [
            (2026, [(5, 10), (6, 21), (11, 26), (12, 22), (4, 5), (11, 8)]),
            (2027, [(5, 9), (6, 20), (11, 25), (12, 22), (3, 28), (10, 29)]),
            (2028, [(5, 14), (6, 18), (11, 23), (12, 21), (4, 16), (10, 17)]),
            (2029, [(5, 13), (6, 17), (11, 22), (12, 21), (4, 1), (11, 5)]),
            (2032, [(5, 9), (6, 20), (11, 25), (12, 21), (3, 28), (11, 2)]),
        ] {
            for ((month, day), wanted) in dates.into_iter().zip(["母亲节", "父亲节", "感恩节", "冬至", "复活节", "排灯节"]) {
                assert_eq!(name(year, month, day, 12), wanted, "{year}-{month}-{day}");
            }
            let days = days_from_civil(year, 1, 1)..days_from_civil(year + 1, 1, 1);
            assert_eq!(days.filter(|d| moving(*d).is_some()).count(), 6, "{year}");
        }
        for (month, day, wanted) in [(3, 17, "圣帕特里克节"), (4, 13, "泼水节"), (11, 2, "亡灵节")] {
            assert_eq!(name(2027, month, day, 12), wanted);
        }
        for (year, month, day) in [(2035, 12, 22), (2036, 12, 21), (2042, 12, 22), (2044, 12, 21), (2045, 12, 21)] {
            assert_eq!(name(year, month, day, 12), "冬至");
        }
        assert_eq!(name(2036, 10, 18, 12), "");
    }

    #[test]
    fn marks_stay_inside_their_column() {
        let days = (0..366).map(|d| Local { day: days_from_civil(2027, 1, 1) + d, hour: 12, minute: 0, second: 0 });
        for festival in days.filter_map(|d| on(d, true)) {
            for i in 0..MARKS {
                for (phase, strength) in [(0.0, 0.0), (0.4, 0.8), (3.0, 1.0), (PLAY_TIME, 0.0)] {
                    let (inner, outer) = festival.mark(i, OUTER, 1.0, phase);
                    let glow = festival.glow(i, phase, strength);
                    assert!(inner.0.hypot(inner.1) < outer.0.hypot(outer.1) && outer.0.hypot(outer.1) < 63.0, "{}", festival.name);
                    assert!(outer.0.abs() < 57.0 && (0.0..=1.0).contains(&glow), "{}", festival.name);
                }
                assert_eq!(festival.glow(i, PLAY_TIME, 0.0), 0.0);
            }
        }
    }
}
