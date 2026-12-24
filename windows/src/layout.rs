//! The three ways to lay out the dials, and how dragging changes between them.
//! Every position comes from `place`, so changing the layout means gliding from one set of numbers to another.

use crate::motion::Spring;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Layout {
    /// Full dials side by side.
    #[default]
    Ring,
    /// Half dials, lower.
    Gauge,
    /// The first dial large, the others small beside it.
    Hero,
}

/// Desktop density is deliberately independent of Windows per-monitor DPI.
/// The tray retains its full-size detailed view.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DesktopSize {
    #[default]
    Compact,
    Standard,
}
impl DesktopSize {
    pub fn factor(self) -> f64 {
        match self { Self::Compact => 0.72, Self::Standard => 1.0 }
    }
    pub fn screen_scale(self, dpi: f64) -> f64 { dpi * self.factor() }
}

pub const LAYOUTS: [(Layout, &str); 3] = [(Layout::Ring, "三家等宽"), (Layout::Gauge, "半圆仪表"), (Layout::Hero, "一大两小")];

impl Layout {
    /// The part of the glass that holds the dials.
    pub fn height(self) -> f64 {
        match self {
            Layout::Ring => 236.0,
            Layout::Gauge => 192.0,
            Layout::Hero => 266.0,
        }
    }

    pub fn width(self, count: usize) -> f64 {
        match count {
            _ if self == Layout::Hero => 580.0,
            0 | 1 => 300.0,
            2 => 420.0,
            _ => 580.0,
        }
    }
}

/// How high a row of small text is.
pub const ROW: f64 = 19.0;

/// Where one dial and everything on it goes, in points from the glass' upper left corner.
/// Sizes and offsets inside the dial are for a dial with a radius of 52 and grow with `scale`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub x: f64,
    pub y: f64,
    pub scale: f64,
    /// 0 is a full dial, 1 a half one.
    pub gauge: f64,
    pub logo_y: f64,
    pub logo_size: f64,
    pub number_y: f64,
    pub number_size: f64,
    pub number_alpha: f64,
    /// The small text's upper left corner, from the dial's middle.
    pub rows_x: f64,
    pub rows_y: f64,
}

pub const PLACE: usize = 11;

impl Place {
    pub fn values(self) -> [f64; PLACE] {
        [
            self.x, self.y, self.scale, self.gauge, self.logo_y, self.logo_size,
            self.number_y, self.number_size, self.number_alpha, self.rows_x, self.rows_y,
        ]
    }

    pub fn from_values(v: [f64; PLACE]) -> Self {
        let [x, y, scale, gauge, logo_y, logo_size, number_y, number_size, number_alpha, rows_x, rows_y] = v;
        Self { x, y, scale, gauge, logo_y, logo_size, number_y, number_size, number_alpha, rows_x, rows_y }
    }

    /// Between this place and another one.
    pub fn toward(self, other: Place, t: f64) -> Place {
        let (a, b) = (self.values(), other.values());
        Place::from_values(std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t))
    }
}

/// The place of dial `i` of `count`, whose small text has `rows` lines and is `width` wide.
pub fn place(layout: Layout, i: usize, count: usize, rows: usize, width: f64, in_heart: bool) -> Place {
    let across = layout.width(count) * (i as f64 + 0.5) / count.max(1) as f64;
    let new = |x, y, scale, gauge, logo_y, logo_size, number_y, number_size, number_alpha, rows_x: f64, rows_y: f64| Place {
        x, y, scale, gauge, logo_y, logo_size, number_y, number_size, number_alpha,
        rows_x: rows_x - x,
        rows_y: rows_y - y,
    };
    let mut p = match layout {
        Layout::Hero if i > 0 => {
            let y = if count < 3 { 116.0 } else if i == 1 { 76.0 } else { 184.0 };
            new(326.0, y, 0.76, 0.0, 0.0, 1.12, 0.0, 16.0, 0.0, 386.0, y - ROW * rows as f64 / 2.0)
        }
        Layout::Hero => new(138.0, 108.0, 1.6, 0.0, -17.0, 0.56, 7.0, 25.0, 1.0, 138.0 - width / 2.0, 204.0),
        Layout::Gauge => new(across, 98.0, 1.44, 1.0, -20.0, 0.5, 3.0, 21.5, 1.0, across - width / 2.0, 127.0),
        Layout::Ring => new(across, 92.0, 1.29, 0.0, -14.0, 0.54, 6.0, 21.5, 1.0, across - width / 2.0, 174.0),
    };
    // A heart leaves less room, and more of it below the notch.
    if in_heart && p.gauge == 0.0 {
        let is_large = p.number_alpha > 0.0;
        (p.logo_y, p.logo_size, p.number_y) = if is_large { (15.0, 0.42, -1.0) } else { (2.0, 0.8, -1.0) };
        if is_large {
            p.number_size = 18.0;
        }
    }
    p
}

/// Moves a dial from place to place.
#[derive(Clone, Copy, Debug)]
pub struct Mover([Spring; PLACE]);

pub const SPEED: f64 = 13.0;

impl Mover {
    pub fn new(at: Place) -> Self {
        Self(at.values().map(|v| Spring::new(v, SPEED)))
    }

    pub fn place(&self) -> Place {
        Place::from_values(self.0.map(|s| s.value))
    }

    pub fn aim(&mut self, at: Place) {
        self.0.iter_mut().zip(at.values()).for_each(|(s, v)| s.target = v);
    }

    /// Follow the hand without delay.
    pub fn hold(&mut self, x: f64, y: f64) {
        self.0[0] = Spring::new(x, SPEED);
        self.0[1] = Spring::new(y, SPEED);
    }

    /// Let go while moving at this speed.
    pub fn throw(&mut self, x: f64, y: f64) {
        self.0[0].push(x);
        self.0[1].push(y);
    }

    pub fn settle(&mut self) {
        self.0.iter_mut().for_each(Spring::settle);
    }

    /// Returns whether it was still on its way.
    pub fn step(&mut self, seconds: f64) -> bool {
        let moving = self.0.iter().any(|s| !s.is_resting());
        self.0.iter_mut().for_each(|s| s.step(seconds));
        moving
    }
}

/// The layout and the order of the dials, as you last left them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Arrangement {
    pub layout: Layout,
    /// What to go back to when no dial is the large one.
    upright: Layout,
    order: Vec<String>,
    /// Dragged into this order, so it no longer changes by itself.
    by_hand: bool,
}

impl Default for Arrangement {
    fn default() -> Self {
        let order = ["codex", "claude", "antigravity"].map(String::from).into();
        Self { layout: Layout::Ring, upright: Layout::Ring, order, by_hand: false }
    }
}

impl Arrangement {
    /// The layout for this many dials. A single one is never the large one.
    pub fn layout(&self, count: usize) -> Layout {
        if self.layout == Layout::Hero && count < 2 { self.upright } else { self.layout }
    }

    /// Sort these providers the way they are laid out.
    pub fn sort<T>(&self, items: &mut [T], provider: impl Fn(&T) -> &str) {
        items.sort_by_key(|item| self.order.iter().position(|o| o == provider(item)).unwrap_or(usize::MAX));
    }

    /// Pick a layout. Unless you put them in order yourself, the one with the least left becomes the large one.
    pub fn choose(&mut self, layout: Layout, remaining: impl Fn(&str) -> f64) {
        self.layout = layout;
        if layout != Layout::Hero {
            self.upright = layout;
        }
        self.follow(remaining);
    }

    /// Until you drag a dial, the large one is always the one with the least left.
    pub fn follow(&mut self, remaining: impl Fn(&str) -> f64) {
        if !self.by_hand {
            self.order = Self::default().order;
            if self.layout == Layout::Hero {
                self.order.sort_by(|a, b| remaining(a).total_cmp(&remaining(b)));
            }
        }
    }

    /// A dial is held at this point. The others make room for it. `shown` are the visible ones in order.
    pub fn drag(&mut self, provider: &str, (x, y): (f64, f64), shown: &[String]) {
        let count = shown.len();
        let Some(at) = shown.iter().position(|p| p == provider) else { return };
        let layout = self.layout(count);
        let is_first = if layout == Layout::Hero { x < if at == 0 { 232.0 } else { 180.0 } } else { count > 1 && x < if count > 2 { 58.0 } else { 64.0 } };
        let (layout, to) = if is_first {
            (Layout::Hero, 0)
        } else if layout == Layout::Hero && at > 0 {
            (Layout::Hero, if count < 3 || y < 130.0 { 1 } else { 2 })
        } else {
            let to = (x / layout.width(count) * count as f64).floor().clamp(0.0, count as f64 - 1.0) as usize;
            (self.upright, to)
        };
        self.put(provider, layout, to, shown);
    }

    /// One step to the left or right, for the keyboard. The first dial steps up to be the large one.
    pub fn shift(&mut self, provider: &str, left: bool, shown: &[String]) {
        let Some(at) = shown.iter().position(|p| p == provider) else { return };
        let layout = self.layout(shown.len());
        match (left, at) {
            (true, 0) if shown.len() > 1 => self.put(provider, Layout::Hero, 0, shown),
            (false, 0) if layout == Layout::Hero => self.put(provider, self.upright, 0, shown),
            (true, _) => self.put(provider, layout, at.saturating_sub(1), shown),
            (false, _) => self.put(provider, layout, (at + 1).min(shown.len() - 1), shown),
        }
    }

    fn put(&mut self, provider: &str, layout: Layout, to: usize, shown: &[String]) {
        let mut order: Vec<String> = shown.iter().filter(|p| *p != provider).cloned().collect();
        order.insert(to.min(order.len()), provider.to_owned());
        order.extend(self.order.iter().filter(|p| !shown.contains(p)).cloned());
        if order != self.order || layout != self.layout {
            (self.order, self.layout, self.by_hand) = (order, layout, true);
        }
    }
}

/// How far the free edge has been pulled, from half dials at 0 to full ones at 1. It gives a little at both ends.
pub fn pulled(height: f64) -> f64 {
    let (low, high) = (Layout::Gauge.height(), Layout::Ring.height());
    let give = |over: f64| 0.18 * (1.0 - (-over / 40.0).exp());
    if height < low {
        -give(low - height)
    } else if height > high {
        1.0 + give(height - high)
    } else {
        (height - low) / (high - low)
    }
}

/// Where the edge goes when it is let go at this speed, in points a second.
pub fn released(pulled: f64, speed: f64) -> Layout {
    let is_full = if speed.abs() > 350.0 { speed > 0.0 } else { pulled > 0.5 };
    if is_full { Layout::Ring } else { Layout::Gauge }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(a: &Arrangement) -> Vec<String> {
        a.order.clone()
    }

    #[test]
    fn compact_desktop_multiplies_monitor_dpi_and_leaves_points_unchanged() {
        let compact=DesktopSize::default();
        assert_eq!(compact,DesktopSize::Compact);
        for dpi in [1.0,1.25,1.5,2.0] {
            let physical=Layout::Ring.width(2)*compact.screen_scale(dpi);
            let standard=Layout::Ring.width(2)*DesktopSize::Standard.screen_scale(dpi);
            assert!((physical/standard-0.72).abs()<1e-9);
            assert!((physical/compact.screen_scale(dpi)-420.0).abs()<1e-9);
        }
        assert_eq!((420.0*compact.screen_scale(1.2)).round(),363.0);
        assert_eq!((236.0*compact.screen_scale(1.2)).round(),204.0);
    }
    #[test]
    fn dragging_left_makes_a_dial_the_large_one_and_back() {
        let mut a = Arrangement::default();
        a.choose(Layout::Gauge, |_| 0.0);
        let shown = names(&a);
        a.drag("claude", (300.0, 90.0), &shown);
        assert_eq!((a.layout, names(&a)), (Layout::Gauge, shown.clone()));
        a.drag("claude", (50.0, 90.0), &shown);
        assert_eq!((a.layout, a.order[0].as_str()), (Layout::Hero, "claude"));
        // It stays large until it is well past where it became so.
        let shown = names(&a);
        a.drag("claude", (200.0, 90.0), &shown);
        assert_eq!(a.layout, Layout::Hero);
        a.drag("claude", (300.0, 90.0), &shown);
        assert_eq!((a.layout, a.order[1].as_str()), (Layout::Gauge, "claude"));
    }

    #[test]
    fn the_scarcest_leads_until_you_choose() {
        let left = |p: &str| if p == "antigravity" { 8.0 } else { 50.0 };
        let mut a = Arrangement::default();
        a.choose(Layout::Hero, left);
        assert_eq!(a.order[0], "antigravity");
        let shown = names(&a);
        a.shift("codex", true, &shown);
        a.choose(Layout::Ring, left);
        a.choose(Layout::Hero, left);
        assert_eq!(a.order[0], "codex");
        // One dial alone has nothing to lead.
        assert_eq!(a.layout(1), Layout::Ring);
    }

    #[test]
    fn unseen_providers_keep_their_turn() {
        let mut a = Arrangement::default();
        let shown = vec!["codex".to_owned(), "antigravity".to_owned()];
        a.drag("antigravity", (80.0, 90.0), &shown);
        assert_eq!(names(&a), ["antigravity", "codex", "claude"]);
    }

    #[test]
    fn the_edge_gives_a_little_and_snaps() {
        assert_eq!((pulled(192.0), pulled(236.0)), (0.0, 1.0));
        assert!(pulled(100.0) > -0.18 && pulled(400.0) < 1.18);
        assert_eq!((released(0.2, 0.0), released(0.2, 400.0)), (Layout::Gauge, Layout::Ring));
    }

    #[test]
    fn everything_stays_on_the_glass() {
        for count in 1..=3 {
            for (layout, _) in LAYOUTS.into_iter().filter(|(l, _)| count > 1 || *l != Layout::Hero) {
                for i in 0..count {
                    let p = place(layout, i, count, 2, 176.0, false);
                    let (left, right) = (p.x - 56.0 * p.scale, p.x + 56.0 * p.scale);
                    assert!(left > 6.0 && right < layout.width(count) - 6.0, "{layout:?} {i}/{count}");
                    assert!(p.x + p.rows_x > 6.0 && p.x + p.rows_x + 176.0 < layout.width(count) - 6.0, "{layout:?} {i}/{count}");
                    assert!(p.y + p.rows_y + 2.0 * ROW <= layout.height() - 16.0);
                }
            }
        }
    }
}
