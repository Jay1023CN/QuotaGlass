//! The tray icon grown into one line that says why an allowance changed. After a while it shrinks back.
//! Windows gives a tray icon no room to widen, so this is a small window right beside it.

use crate::motion::curve;
use crate::paint::{capsule, capsule_width, whole, Backdrop, Ink, CAPSULE, MARGIN};
use crate::system::{backdrop, present, reduce_motion, Screen};
use crate::text::{Fonts, Picture};
use std::time::Instant;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::DestroyWindow;

const GROW: f64 = 0.5;

/// What a capsule tells of.
#[derive(Clone, Debug, PartialEq)]
pub enum About {
    Provider(String),
    /// A version that can be installed.
    Update,
    /// What the version now running brought.
    Notes,
    /// The card itself; there is nothing more to open.
    Card,
}

pub struct Capsule {
    pub window: HWND,
    /// What a click on it opens.
    pub about: About,
    text: String,
    lowest: Option<f64>,
    /// The tray icon is at the right end, and the capsule grows to the left.
    grows_left: bool,
    width: f64,
    corner: (i32, i32),
    scale: f64,
    ink: Ink,
    backdrop: Option<Backdrop>,
    picture: Option<Picture>,
    born: Instant,
    leaving: Option<Instant>,
    is_moving: bool,
}

impl Capsule {
    /// `left` and `top` say where the small ring goes, in screen pixels.
    pub fn new(window: HWND, (about, text): (About, String), lowest: Option<f64>, (left, top): (i32, i32), screen: &Screen) -> Self {
        let scale = screen.scale;
        let pixels = |points: f64| (points * scale).round() as i32;
        let mut ink = Ink::new(Fonts::default(), scale);
        let width = whole(capsule_width(&text, &mut ink), scale);
        let grows_left = left + pixels(width) > screen.work.right - pixels(12.0);
        let left = if grows_left { left + pixels(CAPSULE) - pixels(width) } else { left };
        let corner = (left - pixels(MARGIN), top - pixels(MARGIN));
        let backdrop = backdrop(corner, (width, CAPSULE), scale);
        let mut new = Self {
            window, about, text, lowest, grows_left, width, corner, scale, ink, backdrop,
            picture: None, born: Instant::now(), leaving: None, is_moving: true,
        };
        new.step();
        new
    }

    pub fn is_moving(&self) -> bool {
        self.is_moving
    }

    pub fn leave(&mut self) {
        self.leaving = Some(Instant::now());
        self.is_moving = true;
    }

    /// Show the present moment. Returns false once it is gone.
    pub fn step(&mut self) -> bool {
        let since = |t: Instant| t.elapsed().as_secs_f64();
        let ramp = |t: f64, from: f64, time: f64| ((t - from) / time).clamp(0.0, 1.0);
        let (open, clarity, alpha) = match self.leaving.map(since) {
            Some(t) if t > GROW || reduce_motion() => return false,
            Some(t) => (1.0 - curve(t / GROW), 1.0 - ramp(t, 0.0, 0.15), 1.0 - ramp(t, 0.3, 0.2)),
            None if reduce_motion() => (1.0, 1.0, 1.0),
            None => {
                let t = since(self.born);
                (curve((t / GROW).min(1.0)), ramp(t, 0.12, 0.35), ramp(t, 0.0, 0.1))
            }
        };
        self.is_moving = self.leaving.is_some() || open < 1.0 || clarity < 1.0;
        let scale = self.scale;
        let width = whole(CAPSULE + (self.width - CAPSULE) * open, scale);
        let left = if self.grows_left { self.width - width } else { 0.0 };
        if let Some(b) = &mut self.backdrop {
            b.offset.0 = left;
        }
        let canvas = capsule(&self.text, self.lowest, width, self.grows_left, clarity, &mut self.ink, self.backdrop.as_ref());
        if self.picture.as_ref().is_none_or(|p| (p.width, p.height) != (canvas.width, canvas.height)) {
            self.picture = Picture::new(canvas.width, canvas.height);
        }
        if let Some(picture) = &mut self.picture {
            picture.pixels_mut().copy_from_slice(&canvas.pixels);
            let x = self.corner.0 + (left * scale).round() as i32;
            present(self.window, picture, x, self.corner.1, alpha, Some(canvas.area()));
        }
        if !self.is_moving {
            // Nothing more to draw until it leaves.
            self.picture = None;
        }
        true
    }
}

impl Drop for Capsule {
    fn drop(&mut self) {
        unsafe { DestroyWindow(self.window) };
    }
}
