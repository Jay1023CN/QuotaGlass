//! Drawing the panel in plain memory: glass, tick rings, marks and text, with no graphics runtime loaded.
//! Sizes are in points; `scale` turns them into pixels.

use crate::view::{Dial, Line, Reading};
use std::collections::HashMap;
use std::rc::Rc;

/// Room around the glass for its soft shadow.
pub const MARGIN: f64 = 16.0;
pub const RINGS: f64 = 196.0;
pub const BUBBLE: (f64, f64) = (320.0, 84.0);
const GAP: f64 = 14.0;
const RADIUS: f64 = 38.0;
const LINE: f64 = 26.0;
const HEADER: f64 = 30.0;
const BOTTOM: f64 = 14.0;
const SIDE: f64 = 24.0;
const WHITE: [f64; 3] = [1.0, 1.0, 1.0];

pub fn detail_height(r: &Reading) -> f64 {
    HEADER + r.windows.len().max(r.notes.len()) as f64 * LINE + BOTTOM
}

/// Room for five rings, more when a sixth shows up.
pub fn panel_width(readings: &[Reading]) -> f64 {
    24.0 + GAP * 2.0 + readings.iter().map(|r| r.dials.len()).sum::<usize>().max(5) as f64 * 96.0
}

#[derive(Clone)]
/// Premultiplied BGRA, the layout Windows wants for a window with transparency.
pub struct Canvas {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<[u8; 4]>,
}

/// One channel of coverage.
pub struct Mask {
    pub width: usize,
    pub height: usize,
    pub data: Vec<u8>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Font {
    Text,
    Strong,
    Number,
    /// Small pictures for festivals.
    Symbol,
}

pub trait Type {
    /// White-on-nothing text of the given pixel height, trimmed to its advance width.
    fn mask(&mut self, text: &str, font: Font, pixels: f64) -> Rc<Mask>;
}

/// The frosted picture of what lies behind the glass, one cell every `CELL` points.
/// It covers the canvas and `BLEED` points around it, so the blur has something to work with at the edges.
pub struct Backdrop {
    pub width: usize,
    pub height: usize,
    cells: Vec<[f32; 3]>,
    /// How far down the picture the canvas starts, in points. A panel that grows upward moves within it.
    pub offset: f64,
}

pub const CELL: f64 = 4.0;
pub const BLEED: f64 = 24.0;

impl Backdrop {
    /// The size, in cells, for glass of the given size in points.
    pub fn size(width: f64, height: f64) -> (usize, usize) {
        let cells = |points: f64| ((points + 2.0 * (MARGIN + BLEED)) / CELL).ceil() as usize;
        (cells(width), cells(height))
    }

    /// `pixels` is a BGRA picture already shrunk to `size`.
    pub fn new(width: usize, height: usize, pixels: &[[u8; 4]]) -> Self {
        let channel = |i: usize| blurred(pixels.iter().map(|p| p[i]).collect(), width, height, 4);
        let [blue, green, red] = [channel(0), channel(1), channel(2)];
        let cells = (0..width * height)
            .map(|i| {
                let c = [red[i], green[i], blue[i]].map(|v| v as f32 / 255.0);
                // Blurring greys colors; frosted glass on the Mac brings them back.
                let grey = 0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2];
                c.map(|v| (grey + (v - grey) * 1.35).clamp(0.0, 1.0))
            })
            .collect();
        Self { width, height, cells, offset: 0.0 }
    }

    /// The color at a point of the canvas, in points.
    fn sample(&self, x: f64, y: f64) -> [f64; 3] {
        let x = ((x + BLEED) / CELL - 0.5).clamp(0.0, (self.width - 1) as f64);
        let y = ((y + self.offset + BLEED) / CELL - 0.5).clamp(0.0, (self.height - 1) as f64);
        let (left, top) = (x as usize, y as usize);
        let (right, bottom) = ((left + 1).min(self.width - 1), (top + 1).min(self.height - 1));
        let (fx, fy) = ((x - left as f64) as f32, (y - top as f64) as f32);
        let at = |x: usize, y: usize| &self.cells[y * self.width + x];
        let (a, b, c, d) = (at(left, top), at(right, top), at(left, bottom), at(right, bottom));
        [0, 1, 2].map(|i| ((a[i] * (1.0 - fx) + b[i] * fx) * (1.0 - fy) + (c[i] * (1.0 - fx) + d[i] * fx) * fy) as f64)
    }
}

fn mix(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t)
}

fn smooth(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Each provider runs from its deep color to a lighter one at the leading mark.
fn tint(id: &str, remaining: f64, t: f64) -> [f64; 3] {
    let (from, to) = match id {
        _ if remaining <= 10.0 => ([1.0, 0.15, 0.22], [1.0, 0.5, 0.48]),
        "codex" => ([0.18, 0.55, 1.0], [0.56, 0.89, 1.0]),
        "claude" => ([1.0, 0.35, 0.18], [1.0, 0.75, 0.54]),
        _ => ([0.54, 0.30, 1.0], [0.88, 0.72, 1.0]),
    };
    mix(from, to, t)
}

/// Anything left at all lights one mark.
fn lit_marks(remaining: f64, count: usize) -> usize {
    if remaining > 0.0 { ((remaining / 100.0 * count as f64).round() as usize).clamp(1, count) } else { 0 }
}

impl Canvas {
    pub fn new(width: usize, height: usize) -> Self {
        Self { width, height, pixels: vec![[0; 4]; width * height] }
    }

    /// Paint one pixel of plain color over what is there.
    fn blend(&mut self, x: usize, y: usize, color: [f64; 3], alpha: f64) {
        let p = &mut self.pixels[y * self.width + x];
        let keep = 1.0 - alpha;
        for (i, c) in [color[2], color[1], color[0], 1.0].into_iter().enumerate() {
            p[i] = (p[i] as f64 * keep + c * alpha * 255.0 + 0.5) as u8;
        }
    }

    fn mask(&mut self, m: &Mask, x: f64, y: f64, color: [f64; 3], alpha: f64) {
        let (left, top) = (x.round() as i64, y.round() as i64);
        for row in 0..m.height {
            for column in 0..m.width {
                let cover = m.data[row * m.width + column];
                let (px, py) = (left + column as i64, top + row as i64);
                if cover > 0 && (0..self.width as i64).contains(&px) && (0..self.height as i64).contains(&py) {
                    self.blend(px as usize, py as usize, color, cover as f64 / 255.0 * alpha);
                }
            }
        }
    }

    /// A line with round ends, in pixels.
    fn stroke(&mut self, a: (f64, f64), b: (f64, f64), width: f64, color: [f64; 3], alpha: f64) {
        let reach = width / 2.0 + 1.0;
        let range = |a: f64, b: f64, limit: usize| {
            ((a.min(b) - reach).floor().max(0.0) as usize)..((a.max(b) + reach).ceil().max(0.0) as usize).min(limit)
        };
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let length = (dx * dx + dy * dy).max(1e-9);
        for y in range(a.1, b.1, self.height) {
            for x in range(a.0, b.0, self.width) {
                let (px, py) = (x as f64 + 0.5 - a.0, y as f64 + 0.5 - a.1);
                let t = ((px * dx + py * dy) / length).clamp(0.0, 1.0);
                let distance = (px - t * dx).hypot(py - t * dy);
                let cover = (width / 2.0 - distance + 0.5).clamp(0.0, 1.0) * width.min(1.0);
                if cover > 0.0 {
                    self.blend(x, y, color, cover * alpha);
                }
            }
        }
    }

    /// Put a layer over this one, with a soft shadow of its own shapes beneath it.
    fn lay(&mut self, layer: &Canvas, blur: f64, drop: f64, strength: f64) {
        let shadow = Mask {
            width: layer.width,
            height: layer.height,
            data: blurred(layer.pixels.iter().map(|p| p[3]).collect(), layer.width, layer.height, blur.round().max(1.0) as usize),
        };
        self.mask(&shadow, 0.0, drop, [0.0; 3], strength);
        for (under, over) in self.pixels.iter_mut().zip(&layer.pixels) {
            if over[3] > 0 {
                let keep = 255 - over[3] as u32;
                for i in 0..4 {
                    under[i] = (over[i] as u32 + (under[i] as u32 * keep + 127) / 255).min(255) as u8;
                }
            }
        }
    }
}

/// Two box passes each way, close enough to a Gaussian.
fn blurred(mut data: Vec<u8>, width: usize, height: usize, radius: usize) -> Vec<u8> {
    let mut line = Vec::new();
    let mut pass = |data: &mut [u8], start: usize, step: usize, count: usize| {
        line.clear();
        line.extend((0..count).map(|i| data[start + i * step] as u32));
        let size = 2 * radius as u32 + 1;
        let mut sum: u32 = line[..radius.min(count)].iter().sum();
        for i in 0..count {
            sum += line.get(i + radius).copied().unwrap_or(0);
            data[start + i * step] = (sum / size) as u8;
            sum -= if i >= radius { line[i - radius] } else { 0 };
        }
    };
    for _ in 0..2 {
        for y in 0..height {
            pass(&mut data, y * width, 1, width);
        }
        for x in 0..width {
            pass(&mut data, x, width, height);
        }
    }
    data
}

/// A sheet of frosted glass: the blurred picture behind it under a trace of deep blue, bent and lit at the rim.
/// Without a picture it falls back to a plain dark sheet that lets some of the desktop through.
fn glass(canvas: &mut Canvas, (width, height): (f64, f64), radius: f64, scale: f64, backdrop: Option<&Backdrop>) {
    const RIM: f64 = 16.0;
    const DEEP: [f64; 3] = [0.05, 0.09, 0.24];
    let (half_w, half_h) = (width / 2.0, height / 2.0);
    for y in 0..canvas.height {
        for x in 0..canvas.width {
            let (cx, cy) = ((x as f64 + 0.5) / scale, (y as f64 + 0.5) / scale);
            let (px, py) = (cx - MARGIN - half_w, cy - MARGIN - half_h);
            let (qx, qy) = (px.abs() - half_w + radius, py.abs() - half_h + radius);
            let (ox, oy) = (qx.max(0.0), qy.max(0.0));
            let corner = ox.hypot(oy);
            let inside = radius - corner - qx.max(qy).min(0.0);
            let cover = (inside * scale + 0.5).clamp(0.0, 1.0);
            if cover < 1.0 {
                // Shadow, a little stronger below the glass.
                let away = ((-inside).max(0.0) / MARGIN).min(1.0);
                let below = 0.6 + 0.4 * (py / half_h).clamp(-1.0, 1.0);
                canvas.blend(x, y, [0.0; 3], 0.22 * below * (1.0 - away).powi(2) * (1.0 - cover));
                if cover == 0.0 {
                    continue;
                }
            }
            // Outward normal, needed only near the rim.
            let t = (1.0 - inside / RIM).clamp(0.0, 1.0);
            let (nx, ny) = if t == 0.0 {
                (0.0, 0.0)
            } else if corner > 0.0 {
                (ox / corner * px.signum(), oy / corner * py.signum())
            } else if qx > qy {
                (px.signum(), 0.0)
            } else {
                (0.0, py.signum())
            };
            match backdrop {
                Some(b) => {
                    let bend = 30.0 * t * t;
                    canvas.blend(x, y, mix(b.sample(cx - nx * bend, cy - ny * bend), DEEP, 0.24), cover);
                }
                None => canvas.blend(x, y, DEEP, 0.62 * cover),
            }
            if t > 0.0 {
                // Light from the upper left, answered at the lower right.
                let facing = nx * -0.55 + ny * -0.84;
                let shine = if facing > 0.0 { 0.3 + 0.7 * facing } else { 0.3 - 0.4 * facing };
                canvas.blend(x, y, WHITE, 0.14 * t.powi(4) * shine * cover);
                let edge = 1.0 - ((inside - 0.6).abs() / 1.0).min(1.0);
                canvas.blend(x, y, WHITE, 0.62 * edge * shine * cover);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn ring(canvas: &mut Canvas, id: &str, level: f64, low: bool, center: (f64, f64), scale: f64, zoom: f64, alpha: f64, backwards: bool) {
    const COUNT: usize = 72;
    let lit = lit_marks(level, COUNT);
    for i in 0..COUNT {
        let turn = if backwards { -1.0 } else { 1.0 };
        let (sin, cos) = (turn * i as f64 / COUNT as f64 * std::f64::consts::TAU).sin_cos();
        let at = |r: f64| ((center.0 + sin * r * zoom) * scale, (center.1 - cos * r * zoom) * scale);
        if i < lit {
            // The leading mark reaches a little further in.
            let inner = if i == lit - 1 { 31.0 } else { 33.5 };
            let color = tint(id, if low { 0.0 } else { 100.0 }, i as f64 / (lit.max(2) - 1) as f64);
            canvas.stroke(at(inner), at(42.0), 1.9 * scale, color, alpha);
        } else {
            canvas.stroke(at(33.5), at(42.0), 1.5 * scale, WHITE, 0.34 * alpha);
        }
    }
}

struct Pen<'a> {
    canvas: &'a mut Canvas,
    fonts: &'a mut dyn Type,
    scale: f64,
}

impl Pen<'_> {
    /// Text centered on `y`; `align` is 0 for left, 0.5 for centered and 1 for right. Returns its width.
    #[allow(clippy::too_many_arguments)]
    fn text(&mut self, text: &str, font: Font, size: f64, x: f64, y: f64, align: f64, alpha: f64, limit: f64) -> f64 {
        let mut mask = self.fonts.mask(text, font, size * self.scale);
        if mask.width as f64 > limit * self.scale {
            let mut short: Vec<char> = text.chars().collect();
            while mask.width as f64 > limit * self.scale && short.pop().is_some() {
                let clipped: String = short.iter().collect::<String>().trim_end().to_owned() + "…";
                mask = self.fonts.mask(&clipped, font, size * self.scale);
            }
        }
        let width = mask.width as f64 / self.scale;
        self.canvas.mask(&mask, (x - width * align) * self.scale, y * self.scale - mask.height as f64 / 2.0, WHITE, alpha);
        width
    }
}

impl Pen<'_> {
    /// The large number under a ring, its percent sign one size down on the same baseline.
    fn figure(&mut self, value: &str, x: f64, y: f64, alpha: f64) {
        let Some(digits) = value.strip_suffix('%') else {
            self.text(value, Font::Number, 23.0, x, y, 0.5, alpha, 99.0);
            return;
        };
        let mut width = |text, size| self.fonts.mask(text, Font::Number, size * self.scale).width as f64 / self.scale;
        let (number, sign) = (width(digits, 23.0), width("%", 14.0));
        let left = x - (number + 1.0 + sign) / 2.0;
        self.text(digits, Font::Number, 23.0, left, y, 0.0, alpha, 99.0);
        self.text("%", Font::Number, 14.0, left + number + 1.0, y + 3.2, 0.0, alpha * 0.9, 99.0);
    }
}

/// Everything the panel shows at one moment.
pub struct Scene<'a> {
    pub readings: &'a [Reading],
    pub dials: &'a [Dial],
    /// What each ring shows, which lags behind its value while it moves.
    pub levels: &'a HashMap<String, f64>,
    /// The provider whose detail shows, and how far it is open, from 0 to 1.
    pub detail: Option<usize>,
    pub open: f64,
    /// Rings under the pointer and under the keyboard.
    pub hovered: Option<usize>,
    pub focus: Option<usize>,
    pub updated: &'a str,
    pub failure: Option<&'a str>,
    pub is_clock: bool,
    pub backwards: bool,
    /// A symbol raining down, and for how many seconds it has.
    pub falling: Option<(&'a str, f64)>,
}

pub const FAILURE: f64 = 34.0;
pub const FALL_TIME: f64 = 5.0;

impl Scene<'_> {
    pub fn size(&self) -> (f64, f64) {
        let height = RINGS
            + self.detail.map_or(0.0, |i| detail_height(&self.readings[i]) * self.open)
            + if self.failure.is_some() { FAILURE } else { 0.0 };
        (panel_width(self.readings), height)
    }

    /// The middle of each ring's column, and the column width, from the glass' left edge.
    /// Rings of one provider sit together; a little more space parts them from the next.
    fn columns(&self) -> (Vec<f64>, f64) {
        let parted = |i: usize| i > 0 && self.dials[i].provider != self.dials[i - 1].provider;
        let gaps = (0..self.dials.len()).filter(|i| parted(*i)).count() as f64;
        let width = (self.size().0 - 24.0 - gaps * GAP) / self.dials.len().max(1) as f64;
        let mut left = 12.0;
        let middles = (0..self.dials.len())
            .map(|i| {
                left += if parted(i) { GAP } else { 0.0 };
                left += width;
                left - width / 2.0
            })
            .collect();
        (middles, width)
    }

    /// `sheet` keeps the bare glass between frames; clear it when the backdrop changes.
    pub fn paint(&self, scale: f64, fonts: &mut dyn Type, backdrop: Option<&Backdrop>, sheet: &mut Option<Canvas>) -> Canvas {
        let (width, height) = self.size();
        let (w, h) = pixel_size((width, height), scale);
        if sheet.as_ref().is_none_or(|s| (s.width, s.height) != (w, h)) {
            let mut fresh = Canvas::new(w, h);
            glass(&mut fresh, (width, height), RADIUS, scale, backdrop);
            *sheet = Some(fresh);
        }
        let mut canvas = sheet.clone().unwrap_or_else(|| Canvas::new(w, h));

        // Text and marks cast a shadow; the ticks stay crisp without one.
        let mut layer = Canvas::new(w, h);
        let mut pen = Pen { canvas: &mut layer, fonts, scale };
        // Behind the figures, so they stay readable.
        self.fall(&mut pen, width, height);
        let (columns, column) = self.columns();
        for (i, dial) in self.dials.iter().enumerate() {
            let (x, y) = (MARGIN + columns[i], MARGIN + 64.0);
            let mut alpha = if dial.is_stale { 0.6 } else { 1.0 };
            if !self.is_clock && self.detail.is_some_and(|d| self.readings[d].id != dial.provider) {
                alpha *= 1.0 - 0.36 * self.open;
            }
            let low = !self.is_clock && dial.remaining.unwrap_or(0.0) <= 10.0;
            let zoom = if self.hovered == Some(i) { 1.035 } else { 1.0 };
            let level = self.levels.get(&dial.id).copied().unwrap_or(0.0);
            ring(&mut canvas, &dial.provider, level, low, (x, y), scale, zoom, alpha, self.backwards);
            mark(pen.canvas, &dial.provider, x, y, 27.0 * zoom, scale, if dial.remaining.is_none() { 0.55 * alpha } else { alpha });
            pen.figure(&dial.value, x, MARGIN + 127.0, alpha);
            pen.text(&dial.title, Font::Strong, 12.0, x, MARGIN + 151.0, 0.5, alpha, column - 2.0);
            pen.text(&dial.caption, Font::Text, 11.5, x, MARGIN + 168.0, 0.5, 0.82 * alpha, column);
            if self.focus == Some(i) {
                let y = (MARGIN + 182.0) * scale;
                pen.canvas.stroke(((x - 9.0) * scale, y), ((x + 9.0) * scale, y), 2.0 * scale, WHITE, 0.9);
            }
        }
        if let Some(reading) = self.detail.map(|i| &self.readings[i]).filter(|_| self.open > 0.0) {
            self.detail(&mut pen, width, reading);
        }
        if let Some(message) = self.failure {
            pen.text(message, Font::Text, 11.5, MARGIN + width / 2.0, MARGIN + height - FAILURE + 10.0, 0.5, 1.0, width - 2.0 * SIDE);
        }
        canvas.lay(&layer, 2.0 * scale, scale, 0.42);
        canvas
    }

    fn detail(&self, pen: &mut Pen, width: f64, reading: &Reading) {
        let (left, right) = (MARGIN + SIDE, MARGIN + width - SIDE);
        // Rows appear as the glass reaches them.
        let bottom = MARGIN + RINGS + detail_height(reading) * self.open;
        let alpha = |y: f64| smooth(self.open) * ((bottom - y - 8.0) / 10.0).clamp(0.0, 1.0);
        let y = MARGIN + RINGS + HEADER / 2.0;
        pen.text(reading.name, Font::Strong, 14.0, left, y, 0.0, alpha(y), 200.0);
        pen.text(self.updated, Font::Text, 11.5, right - 28.0, y, 1.0, alpha(y), 160.0);
        for i in 0..3 {
            let x = (right - 12.5 + i as f64 * 5.0) * pen.scale;
            pen.canvas.stroke((x, y * pen.scale), (x, y * pen.scale), 3.0 * pen.scale, WHITE, alpha(y));
        }
        let split = left + ((width - 2.0 * SIDE) * 0.42).round();
        for (lines, left, right) in [(&reading.windows, left, split), (&reading.notes, split + 24.0, right)] {
            let mut y = y + (HEADER + LINE) / 2.0;
            for line in lines {
                match line {
                    Line::Group(name) => {
                        pen.text(name, Font::Strong, 11.5, left, y, 0.0, alpha(y), right - left);
                    }
                    Line::Pair(title, value) => {
                        let used = pen.text(value, Font::Text, 11.5, right, y, 1.0, alpha(y), right - left);
                        pen.text(title, Font::Text, 11.5, left, y, 0.0, alpha(y), right - left - used - 6.0);
                    }
                }
                y += LINE;
            }
        }
    }

    fn fall(&self, pen: &mut Pen, width: f64, height: f64) {
        let Some((symbol, time)) = self.falling else { return };
        for i in 0..16 {
            // Scattered, but the same way every time.
            let seed = i as f64;
            let x = MARGIN + (seed * 0.618).fract() * width + (time * 1.4 + seed).sin() * 7.0;
            let y = MARGIN + time * (46.0 + (seed * 0.377).fract() * 40.0) - 20.0 - seed * 7.0;
            let edge = (y - MARGIN).min(MARGIN + height - y).min(x - MARGIN).min(MARGIN + width - x);
            let alpha = (FALL_TIME - time).clamp(0.0, 1.0) * ((edge - 10.0) / 10.0).clamp(0.0, 1.0) * 0.8;
            if alpha > 0.0 {
                pen.text(symbol, Font::Symbol, 13.0 + (seed * 0.271).fract() * 9.0, x, y, 0.5, alpha, 60.0);
            }
        }
    }

    /// Which ring, or the more button, lies at a point given in points from the canvas corner.
    pub fn hit(&self, x: f64, y: f64) -> Hit {
        let (x, y) = (x - MARGIN, y - MARGIN);
        let (width, height) = self.size();
        if !(0.0..width).contains(&x) || !(0.0..height).contains(&y) {
            Hit::Outside
        } else if (14.0..RINGS - 14.0).contains(&y) {
            let (columns, column) = self.columns();
            columns.iter().position(|middle| (middle - x).abs() < column / 2.0 - 2.0).map_or(Hit::Glass, Hit::Ring)
        } else if self.open > 0.9 && (RINGS..RINGS + HEADER).contains(&y) && x > width - SIDE - 20.0 {
            Hit::More
        } else {
            Hit::Glass
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hit {
    Outside,
    Glass,
    /// An index into the rings shown.
    Ring(usize),
    More,
}

pub fn pixel_size((width, height): (f64, f64), scale: f64) -> (usize, usize) {
    let pixels = |points: f64| ((points + 2.0 * MARGIN) * scale).round() as usize;
    (pixels(width), pixels(height))
}

#[derive(Clone, Copy)]
pub enum Icon<'a> {
    Provider(&'a str),
    Symbol(&'a str),
}

/// The small note that says why an allowance changed.
pub fn bubble(icon: Icon, title: &str, body: &[String], scale: f64, fonts: &mut dyn Type, backdrop: Option<&Backdrop>) -> Canvas {
    let (w, h) = pixel_size(BUBBLE, scale);
    let mut canvas = Canvas::new(w, h);
    glass(&mut canvas, BUBBLE, 24.0, scale, backdrop);
    let mut layer = Canvas::new(canvas.width, canvas.height);
    let mut pen = Pen { canvas: &mut layer, fonts, scale };
    let (x, middle) = (MARGIN + 62.0, MARGIN + BUBBLE.1 / 2.0);
    match icon {
        Icon::Provider(id) => mark(pen.canvas, id, x - 27.0, middle, 26.0, scale, 1.0),
        Icon::Symbol(symbol) => {
            pen.text(symbol, Font::Symbol, 25.0, x - 27.0, middle, 0.5, 1.0, 50.0);
        }
    }
    let limit = MARGIN + BUBBLE.0 - 16.0 - x;
    let mut y = middle - 9.0 * body.len() as f64;
    pen.text(title, Font::Strong, 13.0, x, y, 0.0, 1.0, limit);
    for line in body {
        y += 18.5;
        pen.text(line, Font::Text, 11.5, x, y, 0.0, 1.0, limit);
    }
    canvas.lay(&layer, 2.0 * scale, scale, 0.42);
    canvas
}

/// A small ring that follows whichever provider has the least left.
pub fn tray(size: usize, lowest: Option<f64>, light_taskbar: bool) -> Canvas {
    let mut canvas = Canvas::new(size, size);
    let s = size as f64;
    let count = 12;
    let lit = lit_marks(lowest.unwrap_or(0.0), count);
    let ink = if light_taskbar { [0.1; 3] } else { WHITE };
    let color = if lowest.is_some_and(|v| v <= 10.0) { [1.0, 0.29, 0.31] } else { ink };
    for i in 0..count {
        let (sin, cos) = (i as f64 / count as f64 * std::f64::consts::TAU).sin_cos();
        let at = |r: f64| (s / 2.0 + sin * r * s, s / 2.0 - cos * r * s);
        let on = i < lit;
        canvas.stroke(at(0.27), at(0.45), s * 0.095, if on { color } else { ink }, if on { 1.0 } else { 0.35 });
    }
    canvas
}

// ---- Provider marks ----

fn mark(canvas: &mut Canvas, id: &str, x: f64, y: f64, size: f64, scale: f64, alpha: f64) {
    let path = match id {
        "codex" => include_str!("../icons/codex.path"),
        "claude" => include_str!("../icons/claude.path"),
        "antigravity" => include_str!("../icons/antigravity.path"),
        _ => return,
    };
    let pixels = (size * scale).round();
    let mask = fill(&outline(path), pixels / 24.0, pixels as usize);
    canvas.mask(&mask, x * scale - pixels / 2.0, y * scale - pixels / 2.0, WHITE, alpha);
}

type Point = (f64, f64);

/// Flatten SVG path data. Covers the commands the marks use.
fn outline(path: &str) -> Vec<Vec<Point>> {
    let bytes = path.as_bytes();
    let mut i = 0;
    let mut out: Vec<Vec<Point>> = Vec::new();
    let (mut at, mut start, mut control): (Point, Point, Option<Point>) = ((0.0, 0.0), (0.0, 0.0), None);
    let mut command = b'M';

    fn skip(b: &[u8], i: &mut usize) {
        while *i < b.len() && (b[*i] == b',' || b[*i].is_ascii_whitespace()) {
            *i += 1;
        }
    }
    fn number(b: &[u8], i: &mut usize) -> f64 {
        skip(b, i);
        let from = *i;
        let mut dot = false;
        while *i < b.len() {
            match b[*i] {
                b'-' | b'+' if *i == from => {}
                b'.' if !dot => dot = true,
                b'0'..=b'9' => {}
                _ => break,
            }
            *i += 1;
        }
        std::str::from_utf8(&b[from..*i]).ok().and_then(|s| s.parse().ok()).unwrap_or(0.0)
    }
    /// Arc flags are single digits and may touch what follows.
    fn flag(b: &[u8], i: &mut usize) -> bool {
        skip(b, i);
        *i += 1;
        b.get(*i - 1) == Some(&b'1')
    }

    loop {
        skip(bytes, &mut i);
        let Some(&next) = bytes.get(i) else { break };
        if next.is_ascii_alphabetic() {
            command = next;
            i += 1;
        }
        let base = if command.is_ascii_lowercase() { at } else { (0.0, 0.0) };
        let point = |i: &mut usize| (base.0 + number(bytes, i), base.1 + number(bytes, i));
        let mut curve = None;
        match command.to_ascii_uppercase() {
            b'M' => {
                at = point(&mut i);
                start = at;
                out.push(vec![at]);
                command = if command == b'm' { b'l' } else { b'L' };
                control = None;
                continue;
            }
            b'Z' => {
                at = start;
                control = None;
                continue;
            }
            b'L' => at = point(&mut i),
            b'H' => at.0 = base.0 + number(bytes, &mut i),
            b'V' => at.1 = base.1 + number(bytes, &mut i),
            b'C' => curve = Some((point(&mut i), point(&mut i), point(&mut i))),
            b'S' => {
                let first = control.map_or(at, |c| (2.0 * at.0 - c.0, 2.0 * at.1 - c.1));
                curve = Some((first, point(&mut i), point(&mut i)));
            }
            b'A' => {
                let (rx, ry) = (number(bytes, &mut i), number(bytes, &mut i));
                number(bytes, &mut i);
                let (large, sweep) = (flag(bytes, &mut i), flag(bytes, &mut i));
                let end = (base.0 + number(bytes, &mut i), base.1 + number(bytes, &mut i));
                if let Some(shape) = out.last_mut() {
                    arc(shape, at, end, rx.max(ry), large, sweep);
                }
                at = end;
                control = None;
                continue;
            }
            _ => break,
        }
        let Some(shape) = out.last_mut() else { break };
        if let Some((a, b, end)) = curve {
            for step in 1..=10 {
                let t = step as f64 / 10.0;
                let u = 1.0 - t;
                let [w0, w1, w2, w3] = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
                shape.push((w0 * at.0 + w1 * a.0 + w2 * b.0 + w3 * end.0, w0 * at.1 + w1 * a.1 + w2 * b.1 + w3 * end.1));
            }
            at = end;
            control = Some(b);
        } else {
            shape.push(at);
            control = None;
        }
    }
    out
}

/// A circular arc between two points; the marks have no elliptical ones.
fn arc(shape: &mut Vec<Point>, from: Point, to: Point, radius: f64, large: bool, sweep: bool) {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let chord = dx.hypot(dy);
    if chord == 0.0 {
        return;
    }
    let r = radius.max(chord / 2.0);
    let side = if large == sweep { -1.0 } else { 1.0 };
    let offset = side * (r * r - chord * chord / 4.0).max(0.0).sqrt() / chord;
    let center = ((from.0 + to.0) / 2.0 - dy * offset, (from.1 + to.1) / 2.0 + dx * offset);
    let begin = (from.1 - center.1).atan2(from.0 - center.0);
    let mut turn = (to.1 - center.1).atan2(to.0 - center.0) - begin;
    if sweep && turn < 0.0 {
        turn += std::f64::consts::TAU;
    } else if !sweep && turn > 0.0 {
        turn -= std::f64::consts::TAU;
    }
    let steps = (turn.abs() * 6.0).ceil().max(2.0) as usize;
    for step in 1..=steps {
        let (sin, cos) = (begin + turn * step as f64 / steps as f64).sin_cos();
        shape.push((center.0 + r * cos, center.1 + r * sin));
    }
}

/// Even-odd fill: four scan lines a pixel, exact coverage across each.
fn fill(shapes: &[Vec<Point>], scale: f64, size: usize) -> Mask {
    const ROWS: usize = 4;
    let mut cover = vec![0.0f32; size * size];
    let mut crossings: Vec<f64> = Vec::new();
    for row in 0..size * ROWS {
        let y = (row as f64 + 0.5) / ROWS as f64;
        crossings.clear();
        for shape in shapes {
            for (i, a) in shape.iter().enumerate() {
                let b = shape[(i + 1) % shape.len()];
                let (ay, by) = (a.1 * scale, b.1 * scale);
                if (ay <= y) != (by <= y) {
                    crossings.push((a.0 + (b.0 - a.0) * (y - ay) / (by - ay)) * scale);
                }
            }
        }
        crossings.sort_by(f64::total_cmp);
        for span in crossings.chunks_exact(2) {
            let (from, to) = (span[0].max(0.0), span[1].min(size as f64));
            for x in from as usize..(to.ceil().max(0.0) as usize).min(size) {
                let part = (to.min(x as f64 + 1.0) - from.max(x as f64)).max(0.0);
                cover[row / ROWS * size + x] += part as f32 / ROWS as f32;
            }
        }
    }
    Mask { width: size, height: size, data: cover.iter().map(|c| (c.min(1.0) * 255.0 + 0.5) as u8).collect() }
}
