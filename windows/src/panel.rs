//! One glass panel on screen: where it sits, what is moving on it, and its pixels.

use crate::festival::Festival;
use crate::paint::*;
use crate::refresh::State;
use crate::system::{backdrop, backdrop_behind, present, reduce_motion, Screen};
use crate::text::Fonts;
use crate::view::{clock_dials, updated_text, Dial, Reading};
use crate::when::{local, now};
use std::collections::HashMap;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const MOTION: usize = 1;
pub const MINUTES: usize = 2;
const OPENING: f64 = 0.24;
const FADE: f64 = 0.12;

pub struct Panel {
    pub window: HWND,
    pub pinned: bool,
    /// The glass corner that stays put while the height changes, in screen pixels.
    pub left: i32,
    pub edge: i32,
    pub grows_up: bool,
    scale: f64,
    /// The provider whose detail shows, also while it closes.
    detail: Option<usize>,
    pub hovered: Option<usize>,
    pub focus: Option<usize>,
    open_from: f64,
    open: f64,
    is_open: bool,
    turned: Instant,
    levels: HashMap<String, f64>,
    last_step: Instant,
    shown_at: Instant,
    clock_until: Option<Instant>,
    falling: Option<(&'static str, Instant)>,
    backwards: bool,
    fonts: Fonts,
    backdrop: Option<Backdrop>,
    sheet: Option<Canvas>,
}

/// What a panel draws from.
pub struct Content<'a> {
    pub readings: &'a [Reading],
    pub state: Option<&'a State>,
    pub refreshing: bool,
    pub failure: Option<&'a str>,
}

impl Content<'_> {
    fn largest(&self) -> (f64, f64) {
        (panel_width(self.readings), RINGS + FAILURE + self.readings.iter().map(detail_height).fold(0.0, f64::max))
    }
}

impl Panel {
    pub fn new(window: HWND, pinned: bool, screen: &Screen) -> Self {
        let now = Instant::now();
        unsafe { SetTimer(window, MINUTES, 30_000, None) };
        Self {
            window, pinned, left: 0, edge: 0, grows_up: false, scale: screen.scale, detail: None, hovered: None,
            focus: None, open_from: 0.0, open: 0.0, is_open: false, turned: now, levels: HashMap::new(), last_step: now,
            shown_at: now, clock_until: None, falling: None, backwards: false, fonts: Fonts::default(), backdrop: None,
            sheet: None,
        }
    }

    pub fn is_open(&self) -> bool {
        self.is_open
    }

    /// Show one provider's detail, or close it.
    pub fn turn(&mut self, detail: Option<usize>, at_once: bool) {
        self.open_from = self.open;
        self.is_open = detail.is_some();
        self.detail = detail.or(self.detail);
        self.turned = Instant::now();
        if at_once || reduce_motion() {
            self.open = self.is_open as u8 as f64;
            self.open_from = self.open;
        }
        self.move_on();
    }

    fn dials(&self, content: &Content) -> Vec<Dial> {
        if self.clock_until.is_some() {
            clock_dials(local(now()))
        } else {
            content.readings.iter().flat_map(|r| r.dials.iter().cloned()).collect()
        }
    }

    pub fn ring_count(&self, content: &Content) -> usize {
        self.dials(content).len()
    }

    /// Open or close the detail of the provider that ring `i` belongs to.
    pub fn toggle(&mut self, i: usize, content: &Content) {
        let Some(dial) = self.dials(content).into_iter().nth(i) else { return };
        let Some(i) = content.readings.iter().position(|r| r.id == dial.provider) else { return };
        let closing = self.is_open && self.detail == Some(i);
        self.turn((!closing).then_some(i), false);
    }

    /// Alt-click a ring and the dials tell the time for a moment.
    pub fn show_clock(&mut self, seconds: u64) {
        if self.clock_until.is_some() {
            return;
        }
        self.hovered = None;
        self.clock_until = Some(Instant::now() + Duration::from_secs(seconds));
        self.move_on();
    }

    pub fn celebrate(&mut self, festival: &Festival, backwards: bool) {
        self.backwards = backwards;
        if !reduce_motion() {
            self.falling = Some((festival.symbol, Instant::now()));
        }
        self.move_on();
    }

    /// Run the motion timer; `step` stops it once nothing moves.
    pub fn move_on(&mut self) {
        self.last_step = Instant::now();
        unsafe { SetTimer(self.window, MOTION, 15, None) };
    }

    /// Take a new picture of what lies behind. Before a panel first shows, nothing needs leaving out.
    pub fn look_behind(&mut self, content: &Content, on_screen: bool) {
        let size = content.largest();
        let top = if self.grows_up { self.edge - (size.1 * self.scale).round() as i32 } else { self.edge };
        let margin = (MARGIN * self.scale).round() as i32;
        let (left, top) = (self.left - margin, top - margin);
        let picture = if on_screen {
            backdrop_behind(self.window, left, top, size, self.scale)
        } else {
            backdrop(left, top, size, self.scale)
        };
        if picture.is_some() {
            self.backdrop = picture;
            self.sheet = None;
        }
    }

    pub fn forget_backdrop(&mut self) {
        self.backdrop = None;
        self.sheet = None;
    }

    /// Move everything a little further. Returns whether more is to come.
    pub fn step(&mut self, content: &Content) -> bool {
        let still = reduce_motion();
        let now = Instant::now();
        let frames = now.duration_since(self.last_step).as_secs_f64() * 60.0;
        self.last_step = now;

        let t = (self.turned.elapsed().as_secs_f64() / OPENING).min(1.0);
        let eased = 1.0 - (1.0 - t).powi(3);
        self.open = self.open_from + (self.is_open as u8 as f64 - self.open_from) * eased;
        let mut moving = t < 1.0;

        if self.clock_until.is_some_and(|until| until <= now) {
            self.clock_until = None;
        }
        moving |= self.clock_until.is_some();
        for dial in self.dials(content) {
            let target = dial.remaining.unwrap_or(0.0);
            let level = self.levels.entry(dial.id).or_default();
            let away = target - *level;
            if still || away.abs() < 0.2 {
                *level = target;
            } else {
                *level += away * (1.0 - 0.89f64.powf(frames));
                moving = true;
            }
        }
        if self.falling.is_some_and(|(_, start)| start.elapsed().as_secs_f64() > FALL_TIME) {
            self.falling = None;
        }
        moving |= self.falling.is_some() || self.alpha() < 1.0;
        if !moving {
            unsafe { KillTimer(self.window, MOTION) };
        }
        moving
    }

    pub fn settle(&mut self, content: &Content) {
        self.levels = self.dials(content).into_iter().map(|d| (d.id, d.remaining.unwrap_or(0.0))).collect();
    }

    fn alpha(&self) -> f64 {
        if self.pinned || reduce_motion() { 1.0 } else { (0.2 + self.shown_at.elapsed().as_secs_f64() / FADE).min(1.0) }
    }

    /// Hand `use_scene` everything on the panel right now.
    fn scene<T>(&self, content: &Content, updated: &str, use_scene: impl FnOnce(Scene) -> T) -> T {
        use_scene(Scene {
            readings: content.readings,
            dials: &self.dials(content),
            levels: &self.levels,
            detail: self.detail,
            open: self.open,
            hovered: self.hovered,
            focus: self.focus,
            updated,
            failure: content.failure,
            is_clock: self.clock_until.is_some(),
            backwards: self.backwards,
            falling: self.falling.map(|(symbol, start)| (symbol, start.elapsed().as_secs_f64())),
        })
    }

    pub fn draw(&mut self, content: &Content) {
        let updated = if content.refreshing { "正在更新".to_owned() } else { updated_text(content.state, now()) };
        let (_, height) = self.scene(content, &updated, |s| s.size());
        if let Some(b) = &mut self.backdrop {
            b.offset = if self.grows_up { content.largest().1 - height } else { 0.0 };
        }
        // Taken out while the scene borrows the rest of the panel.
        let (mut fonts, mut sheet) = (std::mem::take(&mut self.fonts), self.sheet.take());
        let canvas = self.scene(content, &updated, |s| s.paint(self.scale, &mut fonts, self.backdrop.as_ref(), &mut sheet));
        (self.fonts, self.sheet) = (fonts, sheet);
        let margin = (MARGIN * self.scale).round() as i32;
        let top = if self.grows_up { self.edge - (height * self.scale).round() as i32 } else { self.edge };
        present(self.window, &canvas, self.left - margin, top - margin, self.alpha());
    }

    /// What lies at a point given in pixels from the window's corner.
    pub fn hit(&self, content: &Content, x: i32, y: i32) -> Hit {
        self.scene(content, "", |s| s.hit(x as f64 / self.scale, y as f64 / self.scale))
    }

    pub fn glass_top(&self) -> i32 {
        let mut frame = RECT::default();
        unsafe { GetWindowRect(self.window, &mut frame) };
        frame.top + (MARGIN * self.scale).round() as i32
    }

    pub fn glass_bottom(&self) -> i32 {
        let mut frame = RECT::default();
        unsafe { GetWindowRect(self.window, &mut frame) };
        frame.bottom - (MARGIN * self.scale).round() as i32
    }

    /// Keep a pinned panel on its screen, and pick the direction with room to grow.
    pub fn fit_on(&mut self, screen: &Screen, content: &Content) {
        if self.scale != screen.scale {
            self.scale = screen.scale;
            self.sheet = None;
            self.fonts = Fonts::default();
        }
        let (width, height) = content.largest();
        let pixels = |points: f64| (points * screen.scale).round() as i32;
        let work = screen.work;
        self.left = self.left.min(work.right - pixels(width)).max(work.left);
        self.edge = self.edge.min(work.bottom - pixels(height)).max(work.top);
    }
}

impl Drop for Panel {
    fn drop(&mut self) {
        unsafe { DestroyWindow(self.window) };
    }
}
