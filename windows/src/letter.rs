//! A sheet of glass in the middle of the screen: what a new version brings, and the buttons to get it.

use crate::motion::curve;
use crate::paint::{whole, Backdrop, Canvas, Ink, Letter, Tinge, Words, LETTER, MARGIN};
use crate::system::{backdrop, backdrop_behind, present, reduce_motion, Screen};
use crate::text::{Fonts, Picture};
use std::time::Instant;
use windows_sys::Win32::Foundation::{HWND, POINT};
use windows_sys::Win32::UI::WindowsAndMessaging::{DestroyWindow, SetWindowTextW};

/// How long the sheet takes to come up, and to change into what it says next.
const RISE: f64 = 0.34;
const TURN: f64 = 0.38;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Choice {
    Close,
    Install,
    Notes,
    Retry,
}

/// What a sheet says and offers.
pub struct Sheet<'a> {
    pub words: Words<'a>,
    pub buttons: &'a [(&'a str, Choice)],
    /// Only asynchronous results belonging to an open update sheet replace it.
    pub is_update: bool,
}

pub struct LetterWindow {
    pub window: HWND,
    letter: Letter,
    choices: Vec<Choice>,
    hovered: Option<usize>,
    focus: Option<usize>,
    pub is_update: bool,
    screen: Screen,
    tint: Tinge,
    /// The glass corner once it has arrived, in screen pixels.
    pub corner: (i32, i32),
    scale: f64,
    ink: Ink,
    backdrop: Backdrop,
    /// Everything but the ring, as long as nothing else changes.
    still: Option<Canvas>,
    born: Instant,
    /// Since when it says what it says, and the height and the top it had before.
    turned: Instant,
    before: Option<(f64, i32)>,
    is_moving: bool,
}

impl LetterWindow {
    pub fn new(window: HWND, sheet: &Sheet, screen: &Screen, tint: Tinge) -> Self {
        let (letter, ink, corner, scale) = Self::layout(sheet, screen);
        let margin = (MARGIN * scale).round() as i32;
        let mut behind = backdrop((corner.0 - margin, corner.1 - margin), (LETTER, whole(letter.height, scale)), scale)
            .unwrap_or_else(|| Backdrop::fallback(tint));
        behind.tint = tint;
        let mut new = Self {
            window, letter, choices: sheet.buttons.iter().map(|b| b.1).collect(), hovered: None, focus: None, is_update: sheet.is_update, screen: *screen,
            tint, corner, scale, ink, backdrop: behind, still: None, born: Instant::now(), turned: Instant::now(), before: None, is_moving: true,
        };
        new.name(sheet.words.title);
        new.step();
        new
    }

    /// Read out by a screen reader, since the words are only painted.
    fn name(&self, title: &str) {
        let title: Vec<u16> = title.encode_utf16().chain([0]).collect();
        unsafe { SetWindowTextW(self.window, title.as_ptr()) };
    }

    fn layout(sheet: &Sheet, screen: &Screen) -> (Letter, Ink, (i32, i32), f64) {
        let work = screen.work;
        let scale = screen.scale
            .min((work.right - work.left) as f64 / (LETTER + 2.0 * MARGIN + 8.0))
            .min((work.bottom - work.top) as f64 / (360.0 + 2.0 * MARGIN))
            .max(0.1);
        let mut ink = Ink::new(Fonts::default(), scale);
        let limit = ((work.bottom - work.top) as f64 / scale - 2.0 * MARGIN).min(620.0);
        let names = sheet.buttons.iter().map(|b| b.0.to_owned()).collect();
        let letter = Letter::new(&sheet.words, names, limit, &mut ink);
        let pixels = |points: f64| (points * scale).round() as i32;
        let corner = ((work.left + work.right - pixels(LETTER)) / 2, (work.top + work.bottom - pixels(whole(letter.height, scale))) / 2);
        (letter, ink, corner, scale)
    }

    /// Say something else on the same sheet: it grows or shrinks to fit, and the new words come up in it.
    pub fn replace(&mut self, sheet: &Sheet) {
        let before = self.now();
        let (letter, ink, corner, scale) = Self::layout(sheet, &self.screen);
        let margin = (MARGIN * scale).round() as i32;
        if let Some(behind) = backdrop_behind(self.window, (corner.0 - margin, corner.1 - margin), (LETTER, whole(letter.height, scale)), scale) {
            self.backdrop = behind;
            self.backdrop.tint = self.tint;
        }
        self.letter = letter;
        self.ink = ink;
        self.corner = corner;
        self.scale = scale;
        self.choices = sheet.buttons.iter().map(|b| b.1).collect();
        self.hovered = None;
        self.focus = None;
        self.is_update = sheet.is_update;
        self.still = None;
        self.before = Some(before);
        self.turned = Instant::now();
        self.is_moving = true;
        self.name(sheet.words.title);
        self.step();
    }

    /// The height and the top of the glass at this moment.
    fn now(&self) -> (f64, i32) {
        match self.before {
            Some((height, top)) if !reduce_motion() => {
                let t = curve((self.turned.elapsed().as_secs_f64() / TURN).min(1.0));
                (height + (self.letter.height - height) * t, top + ((self.corner.1 - top) as f64 * t).round() as i32)
            }
            _ => (self.letter.height, self.corner.1),
        }
    }

    pub fn is_moving(&self) -> bool {
        self.is_moving
    }

    /// Show the present moment.
    pub fn step(&mut self) {
        let (calm, age) = (reduce_motion(), self.turned.elapsed().as_secs_f64());
        let rise = if calm { 1.0 } else { (self.born.elapsed().as_secs_f64() / RISE).min(1.0) };
        let turn = if calm || self.before.is_none() { 1.0 } else { (age / TURN).min(1.0) };
        self.is_moving = rise < 1.0 || turn < 1.0 || !calm && self.letter.seal.is_moving(age);
        let (height, top) = self.now();
        let pixels = |points: f64| (points * self.scale).round() as i32;
        let margin = pixels(MARGIN);
        if turn < 1.0 { self.still = None; }
        // The words wait until the glass has made room for them.
        let shown = ((turn - 0.25) / 0.75).clamp(0.0, 1.0);
        let still = self.still.get_or_insert_with(||
            self.letter.draw(self.hovered.or(self.focus), height, shown, &mut self.ink, Some(&self.backdrop)));
        let Some(mut picture) = Picture::new(still.width, still.height) else { return };
        let mut canvas = still.clone();
        self.letter.seal.draw(&mut canvas, self.scale, if calm { -1.0 } else { age });
        picture.pixels_mut().copy_from_slice(&canvas.pixels);
        let below = pixels(14.0 * (1.0 - curve(rise)));
        present(self.window, &picture, self.corner.0 - margin, top - margin + below, (0.1 + 1.6 * rise).min(1.0), Some(canvas.area()));
    }

    /// Show a change that does not move.
    fn redraw(&mut self) {
        self.still = None;
        if !self.is_moving { self.step(); }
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
            self.redraw();
        }
        over.is_some()
    }

    pub fn choice(&self, at: POINT) -> Option<Choice> {
        self.button(at).map(|i| self.choices[i])
    }

    pub fn scroll(&mut self, points: f64) {
        if self.letter.scroll(points) {
            self.redraw();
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
        self.redraw();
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
