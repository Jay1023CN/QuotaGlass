//! A sheet of glass in the middle of the screen: what a new version brings, and the buttons to get it.

use crate::motion::curve;
use crate::paint::{whole, Area, Backdrop, Ink, Letter, Tinge, LETTER, MARGIN};
use crate::system::{backdrop, backdrop_behind, present, reduce_motion, Screen};
use crate::text::{Fonts, Picture};
use std::time::Instant;
use windows_sys::Win32::Foundation::{HWND, POINT};
use windows_sys::Win32::UI::WindowsAndMessaging::DestroyWindow;

const RISE: f64 = 0.28;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Choice {
    Close,
    Install,
    Notes,
    Retry,
}

pub struct LetterWindow {
    pub window: HWND,
    letter: Letter,
    choices: Vec<Choice>,
    hovered: Option<usize>,
    focus: Option<usize>,
    /// Only asynchronous results belonging to an open update sheet replace it.
    pub is_update: bool,
    screen: Screen,
    /// The glass corner once it has arrived, in screen pixels.
    pub corner: (i32, i32),
    scale: f64,
    ink: Ink,
    backdrop: Option<Backdrop>,
    /// Only held while fading in: rasterize once, present at display rate.
    picture: Option<(Picture, Area)>,
    born: Instant,
    is_moving: bool,
}

impl LetterWindow {
    pub fn new(window: HWND, title: &str, subtitle: &str, items: &[(String, String)], buttons: &[(&str, Choice)], screen: &Screen, is_update: bool) -> Self {
        let (letter, ink, corner, scale) = Self::layout(title, subtitle, items, buttons, screen);
        let margin = (MARGIN * scale).round() as i32;
        let backdrop = Some(backdrop((corner.0 - margin, corner.1 - margin), (LETTER, whole(letter.height, scale)), scale)
            .unwrap_or_else(|| Backdrop::fallback(Tinge::default())));
        let choices = buttons.iter().map(|b| b.1).collect();
        let mut new = Self {
            window, letter, choices, hovered: None, focus: None, is_update, screen: *screen,
            corner, scale, ink, backdrop, picture: None, born: Instant::now(), is_moving: true,
        };
        new.step();
        new
    }

    fn layout(title: &str, subtitle: &str, items: &[(String, String)], buttons: &[(&str, Choice)], screen: &Screen)
        -> (Letter, Ink, (i32, i32), f64) {
        let work = screen.work;
        let scale = screen.scale
            .min((work.right - work.left) as f64 / (LETTER + 2.0 * MARGIN + 8.0))
            .min((work.bottom - work.top) as f64 / (280.0 + 4.0 * MARGIN))
            .max(0.1);
        let mut ink = Ink::new(Fonts::default(), scale);
        let limit = (work.bottom - work.top) as f64 / scale - 4.0 * MARGIN;
        let names = buttons.iter().map(|b| b.0.to_owned()).collect();
        let letter = Letter::new(title, subtitle, items, names, limit, &mut ink);
        let height = whole(letter.height, scale);
        let pixels = |points: f64| (points * scale).round() as i32;
        let corner = ((work.left + work.right - pixels(LETTER)) / 2, (work.top + work.bottom - pixels(height)) / 2);
        (letter, ink, corner, scale)
    }

    /// Replace the state in-place once a check completes, without raising a
    /// second window or replaying the opening animation.
    pub fn replace(&mut self, title: &str, subtitle: &str, items: &[(String, String)], buttons: &[(&str, Choice)], is_update: bool) {
        let (letter, ink, corner, scale) = Self::layout(title, subtitle, items, buttons, &self.screen);
        let margin = (MARGIN * scale).round() as i32;
        self.backdrop = Some(backdrop_behind(self.window, (corner.0 - margin, corner.1 - margin), (LETTER, whole(letter.height, scale)), scale)
            .or_else(|| self.backdrop.take().filter(|_| self.corner == corner && self.scale == scale && self.letter.height == letter.height))
            .unwrap_or_else(|| Backdrop::fallback(Tinge::default())));
        self.picture = None;
        self.letter = letter;
        self.ink = ink;
        self.corner = corner;
        self.scale = scale;
        self.choices = buttons.iter().map(|b| b.1).collect();
        self.hovered = None;
        self.focus = None;
        self.is_update = is_update;
        self.is_moving = false;
        self.draw(1.0);
    }

    pub fn is_moving(&self) -> bool {
        self.is_moving
    }

    /// Show the present moment.
    pub fn step(&mut self) {
        let t = if reduce_motion() { 1.0 } else { (self.born.elapsed().as_secs_f64() / RISE).min(1.0) };
        self.is_moving = t < 1.0;
        self.draw(t);
    }

    fn draw(&mut self, t: f64) {
        if self.picture.is_none() {
            let canvas = self.letter.draw(self.hovered.or(self.focus), &mut self.ink, self.backdrop.as_ref());
            let Some(mut picture) = Picture::new(canvas.width, canvas.height) else { return };
            picture.pixels_mut().copy_from_slice(&canvas.pixels);
            self.picture = Some((picture, canvas.area()));
        }
        let Some((picture, area)) = self.picture.as_ref() else { return };
        let pixels = |points: f64| (points * self.scale).round() as i32;
        let below = pixels(14.0 * (1.0 - curve(t)));
        let margin = pixels(MARGIN);
        present(self.window, picture, self.corner.0 - margin, self.corner.1 - margin + below, (0.1 + 1.6 * t).min(1.0), Some(*area));
        if t >= 1.0 { self.picture = None; }
    }

    fn button(&self, at: POINT) -> Option<usize> {
        self.letter.hit(at.x as f64 / self.scale, at.y as f64 / self.scale)
    }

    /// Returns whether the pointer, given in pixels from the window's corner, is on a button.
    pub fn hover(&mut self, at: Option<POINT>) -> bool {
        let over = at.and_then(|at| self.button(at));
        if over != self.hovered || at.is_some() && self.focus.is_some() {
            if at.is_some() { self.focus = None; }
            self.hovered = over;
            self.picture = None;
            if !self.is_moving {
                self.draw(1.0);
            }
        }
        over.is_some()
    }

    pub fn choice(&self, at: POINT) -> Option<Choice> {
        self.button(at).map(|i| self.choices[i])
    }

    pub fn scroll(&mut self, points: f64) {
        if self.letter.scroll(points) {
            self.picture = None;
            if !self.is_moving { self.draw(1.0); }
        }
    }

    pub fn move_focus(&mut self, backwards: bool) {
        if self.choices.is_empty() { return; }
        let count = self.choices.len();
        self.focus = Some(match self.focus {
            Some(i) if backwards => (i + count - 1) % count,
            Some(i) => (i + 1) % count,
            None if backwards => count - 1,
            None => 0,
        });
        self.hovered = None;
        self.picture = None;
        if !self.is_moving { self.draw(1.0); }
    }

    /// Installation cannot accidentally start just by pressing Enter on a
    /// newly displayed result. Focus the button (or click it) explicitly.
    pub fn main_choice(&self) -> Choice {
        self.focus.and_then(|i| self.choices.get(i).copied()).unwrap_or(Choice::Close)
    }
}

impl Drop for LetterWindow {
    fn drop(&mut self) {
        unsafe { DestroyWindow(self.window) };
    }
}
