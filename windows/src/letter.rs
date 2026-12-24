//! A sheet of glass in the middle of the screen: what a new version brings, and the buttons to get it.

use crate::motion::curve;
use crate::paint::{whole, Backdrop, Ink, Letter, LETTER, MARGIN};
use crate::system::{backdrop, present, reduce_motion, Screen};
use crate::text::{Fonts, Picture};
use std::time::Instant;
use windows_sys::Win32::Foundation::{HWND, POINT};
use windows_sys::Win32::UI::WindowsAndMessaging::DestroyWindow;

const RISE: f64 = 0.28;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Choice {
    Close,
    Install,
    /// Every version's notes, on GitHub.
    All,
}

pub struct LetterWindow {
    pub window: HWND,
    letter: Letter,
    choices: Vec<Choice>,
    hovered: Option<usize>,
    /// The glass corner once it has arrived, in screen pixels.
    pub corner: (i32, i32),
    scale: f64,
    ink: Ink,
    backdrop: Option<Backdrop>,
    born: Instant,
    is_moving: bool,
}

impl LetterWindow {
    pub fn new(window: HWND, title: &str, subtitle: &str, items: &[(String, String)], buttons: &[(&str, Choice)], screen: &Screen) -> Self {
        let scale = screen.scale;
        let mut ink = Ink::new(Fonts::default(), scale);
        let work = screen.work;
        let limit = (work.bottom - work.top) as f64 / scale - 4.0 * MARGIN;
        let names = buttons.iter().map(|b| b.0.to_owned()).collect();
        let letter = Letter::new(title, subtitle, items, names, limit, &mut ink);
        let height = whole(letter.height, scale);
        let pixels = |points: f64| (points * scale).round() as i32;
        let corner = ((work.left + work.right - pixels(LETTER)) / 2, (work.top + work.bottom - pixels(height)) / 2);
        let margin = pixels(MARGIN);
        let backdrop = backdrop((corner.0 - margin, corner.1 - margin), (LETTER, height), scale);
        let choices = buttons.iter().map(|b| b.1).collect();
        let mut new = Self {
            window, letter, choices, hovered: None, corner, scale, ink, backdrop, born: Instant::now(), is_moving: true,
        };
        new.step();
        new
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
        let canvas = self.letter.draw(self.hovered, &mut self.ink, self.backdrop.as_ref());
        // Drawn again only for a button, so the picture is not kept.
        let Some(mut picture) = Picture::new(canvas.width, canvas.height) else { return };
        picture.pixels_mut().copy_from_slice(&canvas.pixels);
        let pixels = |points: f64| (points * self.scale).round() as i32;
        let below = pixels(14.0 * (1.0 - curve(t)));
        let margin = pixels(MARGIN);
        present(self.window, &picture, self.corner.0 - margin, self.corner.1 - margin + below, (0.1 + 1.6 * t).min(1.0), Some(canvas.area()));
    }

    fn button(&self, at: POINT) -> Option<usize> {
        self.letter.hit(at.x as f64 / self.scale, at.y as f64 / self.scale)
    }

    /// Returns whether the pointer, given in pixels from the window's corner, is on a button.
    pub fn hover(&mut self, at: Option<POINT>) -> bool {
        let over = at.and_then(|at| self.button(at));
        if over != self.hovered {
            self.hovered = over;
            if !self.is_moving {
                self.draw(1.0);
            }
        }
        over.is_some()
    }

    pub fn choice(&self, at: POINT) -> Option<Choice> {
        self.button(at).map(|i| self.choices[i])
    }

    /// What Enter does.
    pub fn main_choice(&self) -> Choice {
        self.choices.last().copied().unwrap_or(Choice::Close)
    }
}

impl Drop for LetterWindow {
    fn drop(&mut self) {
        unsafe { DestroyWindow(self.window) };
    }
}
