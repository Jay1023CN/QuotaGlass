//! Where the card goes when it is let go. The rules match `Landing` in `macos/Widgets.swift`, measured on the Mac's own
//! widgets. Windows puts none on the desktop, so what is left to line up with is the edge of the screen. Desktop icons
//! stand on a grid of their own, with another step and other margins, and would pull the card off that line.

use crate::layout::GAP;
use crate::system::Screen;
use windows_sys::Win32::Foundation::RECT;

/// This close to a line, the card goes there by itself.
const REACH: f64 = 16.0;

#[derive(Clone, Copy)]
pub struct Landing {
    /// How far the card moves from where it is now, in pixels.
    pub shift: (i32, i32),
    /// Where the closed card ends up, on a screen of this scale.
    pub card: RECT,
    pub scale: f64,
    /// It lines up with something.
    pub is_caught: bool,
}

/// The way to the nearest of two lines, and from beyond them the way back.
fn line(low: i32, high: i32, first: i32, last: i32, gap: i32, reach: i32) -> Option<i32> {
    let (below, above) = (first + gap - low, last - gap - high);
    if below > gap {
        return Some(below);
    }
    if above < -gap {
        return Some(above);
    }
    [below, above].into_iter().filter(|way| way.abs() <= reach).min_by_key(|way| way.abs())
}

/// The way back for what reaches beyond the end.
fn inside(low: i32, high: i32, first: i32, last: i32) -> i32 {
    (last - high).min(0).max(first - low)
}

impl Landing {
    /// `card` is the closed card and `whole` everything that shows of it now. Free, it stays where it is, as far as it is on the screen.
    pub fn new(card: RECT, whole: RECT, screen: &Screen, is_free: bool) -> Self {
        let work = screen.work;
        let pixels = |points: f64| (points * screen.scale).round() as i32;
        let (gap, reach) = (pixels(GAP), pixels(REACH));
        let mut across = line(card.left, card.right, work.left, work.right, gap, reach);
        let mut down = line(card.top, card.bottom, work.top, work.bottom, gap, reach);
        if is_free {
            (across, down) = (None, None);
        }
        let (mut x, mut y) = (across.unwrap_or(0), down.unwrap_or(0));
        // An open detail stays on the screen too.
        x += inside(whole.left + x, whole.right + x, work.left, work.right);
        y += inside(whole.top + y, whole.bottom + y, work.top, work.bottom);
        Self {
            shift: (x, y),
            card: RECT { left: card.left + x, top: card.top + y, right: card.right + x, bottom: card.bottom + y },
            scale: screen.scale,
            is_caught: across.is_some() || down.is_some(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn land(left: i32, top: i32, below: i32, is_free: bool) -> ((i32, i32), bool) {
        let area = RECT { left: 0, top: 0, right: 1920, bottom: 1040 };
        let screen = Screen { full: area, work: area, scale: 1.0, device: [0; 32] };
        let card = RECT { left, top, right: left + 524, bottom: top + 164 };
        let landing = Landing::new(card, RECT { bottom: card.bottom + below, ..card }, &screen, is_free);
        ((landing.card.left, landing.card.top), landing.is_caught)
    }

    #[test]
    fn a_card_lines_up_near_an_edge_and_nowhere_else() {
        assert_eq!(land(600, 400, 0, false), ((600, 400), false));
        assert_eq!(land(30, 400, 0, false), ((16, 400), true));
        assert_eq!(land(33, 400, 0, false), ((33, 400), false));
        assert_eq!(land(1375, 870, 0, false), ((1380, 860), true));
    }

    #[test]
    fn a_card_comes_back_from_beyond_the_edge() {
        assert_eq!(land(-200, -3, 0, false), ((16, 16), true));
        assert_eq!(land(1800, 1000, 0, false), ((1380, 860), true));
        assert_eq!(land(1800, 5, 0, true), ((1396, 5), false));
        assert_eq!(land(600, 800, 120, false), ((600, 756), false));
    }
}
