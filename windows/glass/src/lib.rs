//! The pixels themselves: shapes, soft light and frosted glass in plain memory.
//! A crate of its own so that it alone is compiled for speed, and everything around it for size.

use serde::{Deserialize, Serialize};
use std::f64::consts::TAU;
use std::ops::Range;

/// Plain color over one pixel.
#[inline]
pub fn lay(p: &mut [u8; 4], color: [f64; 3], alpha: f64) {
    if alpha == 0.0 {
        return;
    }
    let keep = 1.0 - alpha;
    for (i, c) in [color[2], color[1], color[0], 1.0].into_iter().enumerate() {
        p[i] = (p[i] as f64 * keep + c * alpha * 255.0 + 0.5) as u8;
    }
}

/// Work on rows that do not depend on each other. A large picture is shared among a few cores, a small one is not worth it.
pub fn side_by_side(pixels: &mut [[u8; 4]], width: usize, rows: Range<usize>, work: impl Fn(usize, &mut [[u8; 4]]) + Sync) {
    if rows.is_empty() || width == 0 {
        return;
    }
    let pixels = &mut pixels[rows.start * width..rows.end * width];
    let hands = (pixels.len() / 50_000).min(8);
    let hands = if hands > 1 { hands.min(std::thread::available_parallelism().map_or(1, |n| n.get())) } else { 1 };
    let share = rows.len().div_ceil(hands);
    let part = |first: usize, pixels: &mut [[u8; 4]]| {
        for (i, line) in pixels.chunks_exact_mut(width).enumerate() {
            work(first + i, line);
        }
    };
    if hands == 1 {
        return part(rows.start, pixels);
    }
    std::thread::scope(|scope| {
        let mut parts = pixels.chunks_mut(share * width).enumerate();
        let own = parts.next();
        for (i, pixels) in parts {
            let first = rows.start + i * share;
            let pixels = std::sync::Arc::new(std::sync::Mutex::new(Some(pixels)));
            let (part, given) = (&part, pixels.clone());
            let take = |from: &std::sync::Mutex<Option<_>>| from.lock().ok().and_then(|mut p| p.take());
            let hand = std::thread::Builder::new().stack_size(128 * 1024);
            let started = hand.spawn_scoped(scope, move || if let Some(pixels) = take(&given) { part(first, pixels) });
            // Without another thread the work is done right here.
            if started.is_err() {
                if let Some(pixels) = take(&pixels) {
                    part(first, pixels);
                }
            }
        }
        if let Some((_, pixels)) = own {
            part(rows.start, pixels);
        }
    });
}

/// Glass without anything behind it.
pub const DEEP: [f64; 3] = [0.06, 0.10, 0.31];
pub const WHITE: [f64; 3] = [1.0, 1.0, 1.0];
/// Room around the glass for its soft shadow.
pub const MARGIN: f64 = 28.0;
/// How far below the glass its shadow falls.
pub const DROP: f64 = 7.0;
/// How far the light at the upper and the lower edge reaches along the glass.
pub const SHEEN: f64 = 96.0;
pub const RADIUS: f64 = 29.0;
/// How much further than a circle's a continuous corner reaches along the edges.
pub const REACH: f64 = 1.528665;

/// The same depth layer as macOS LightView, in sRGB. Keep wallpaper in the material,
/// but give the glass a stable royal blue on a bright or neutral desktop.
pub const DEEP_TOP: [f64; 3] = [51.0 / 255.0, 94.0 / 255.0, 230.0 / 255.0];
pub const DEEP_BOTTOM: [f64; 3] = [44.0 / 255.0, 56.0 / 255.0, 180.0 / 255.0];

/// The light in the glass. The first three let the dials' lights run into each other and lay the whole card in one
/// provider's. Deep keeps one blue through the whole card, with each light close behind its dial.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mood {
    /// Saved under the name it had up to 0.6.4, which an older version still understands.
    #[serde(rename = "warm", alias = "purple")]
    Purple,
    /// Windows 11 Bloom default glass.
    #[default]
    Blue,
    Orange,
    Deep,
    /// Soft rose-mist plum glass for bright sakura/pastel wallpapers.
    Sakura,
}

impl Mood {
    /// Whose light it is.
    pub fn provider(self) -> Option<&'static str> {
        match self {
            Mood::Purple => Some("antigravity"),
            Mood::Blue => Some("codex"),
            Mood::Orange => Some("claude"),
            Mood::Deep | Mood::Sakura => None,
        }
    }
}

/// What the glass itself is tinted with: how much of it, from clear to solid, and in which light.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tinge {
    pub clear: usize,
    pub mood: Mood,
}

impl Default for Tinge {
    fn default() -> Self {
        Self { clear: 1, mood: Mood::default() }
    }
}

impl Tinge {
    /// The blue at `y`, and how much of it covers what shines through. It deepens on the way down and is never black
    /// or grey. Glass that opens keeps what it has.
    pub fn at(self, y: f64, height: f64, grows_up: bool) -> ([f64; 3], f64) {
        if self.mood == Mood::Deep {
            // The regular choice matches the Mac's 79–85% depth layer. The clear and
            // shaded choices still have real, distinct wallpaper transmission.
            const FAR: f64 = 180.0;
            let down = if grows_up { 1.0 - (height - y) / FAR } else { y / FAR }.clamp(0.0, 1.0);
            let (from, to) = [(0.66, 0.73), (0.79, 0.85), (0.90, 0.95)][self.clear.min(2)];
            return (mix(DEEP_TOP, DEEP_BOTTOM, down), from + (to - from) * down);
        }
        let ([above, below], shares, more, far) = match self.mood {
            Mood::Blue => ([[0.065, 0.20, 0.63], [0.045, 0.11, 0.39]], [0.28, 0.54, 0.68], 0.35, 320.0),
            Mood::Sakura => ([[0.46, 0.25, 0.44], [0.24, 0.14, 0.34]], [0.24, 0.36, 0.52], 0.40, 300.0),
            _ => ([[0.13, 0.21, 0.66], [0.07, 0.07, 0.40]], [0.12, 0.22, 0.4], 0.45, 330.0),
        };
        let down = if grows_up { 1.0 - (height - y) / far } else { y / far }.clamp(0.0, 1.0);
        (mix(above, below, down), shares[self.clear.min(2)] * (1.0 + more * down))
    }
}

/// Premultiplied BGRA, the layout Windows wants for a window with transparency.
#[derive(Clone)]
pub struct Canvas {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<[u8; 4]>,
    /// Only these rows are painted on.
    pub rows: Range<usize>,
}

/// A soft light around a point of the glass, in pixels.
pub struct Shine {
    pub at: (f32, f32),
    pub reach: (f32, f32),
    pub color: [f32; 3],
    pub strength: f32,
}

/// One channel of coverage.
pub struct Mask {
    pub width: usize,
    pub height: usize,
    pub data: Vec<u8>,
    /// How far down the letters stand. Marks have no such line.
    pub base: usize,
}

/// The frosted picture of what lies behind the glass, one cell every `CELL` points.
/// It covers the canvas and `BLEED` points around it, so the blur has something to work with at the edges.
pub struct Backdrop {
    pub width: usize,
    pub height: usize,
    cells: Vec<[f32; 3]>,
    /// How far into the picture the canvas starts, in the picture's points. The card moves within it.
    pub offset: (f64, f64),
    /// How many of the picture's points one of the canvas is, while the card is being made larger.
    pub zoom: f64,
    /// The glass' own color, which covers it.
    pub tint: Tinge,
}

pub const CELL: f64 = 4.0;
pub const BLEED: f64 = 24.0;

impl Backdrop {
    /// A neutral, already-frosted sample if Windows cannot capture the desktop.
    /// Use the selected glass tint instead of silently reverting to the old gray-blue.
    pub fn fallback(tint: Tinge) -> Self {
        Self { width: 1, height: 1, cells: vec![[0.12, 0.16, 0.29]], offset: (0.0, 0.0), zoom: 1.0, tint }
    }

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
                let grey = 0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2];
                // White text must stay easy to read on a white desktop, so bright places get darker.
                let dim = (1.0 + (grey / 0.5).powi(3)).powf(-1.0 / 3.0);
                // Colors stay what they are, only purer, since blurring greys them. White turns into the blue of shade, not into grey.
                let chroma = c.iter().fold(0.0, |m, v| (v - grey).abs().max(m));
                let plain = (1.0 - 5.0 * chroma).max(0.0);
                let shade = [0.3, 0.05, -0.3].map(|cool| dim.powf(1.0 + cool * plain));
                [0, 1, 2].map(|i| (grey + (c[i] - grey) * 1.9).clamp(0.0, 1.0) * shade[i])
            })
            .collect();
        Self { width, height, cells, offset: (0.0, 0.0), zoom: 1.0, tint: Tinge::default() }
    }

    /// Shows the same, wherever the card is.
    pub fn is_like(&self, other: &Backdrop) -> bool {
        (self.width, &self.cells) == (other.width, &other.cells)
    }

    /// The color at a point of the canvas, in points.
    pub fn sample(&self, x: f64, y: f64) -> [f64; 3] {
        let (left, right, fx) = self.column(x);
        let (top, bottom, fy) = self.line(y);
        let across = |row: usize| mix(self.cell(left, row), self.cell(right, row), fx);
        mix(across(top), across(bottom), fy)
    }

    fn cell(&self, x: usize, y: usize) -> [f64; 3] {
        self.cells[y * self.width + x].map(f64::from)
    }

    /// The two cells a point lies between, and how close it is to the second.
    fn column(&self, x: f64) -> (usize, usize, f64) {
        between(x * self.zoom + self.offset.0, self.width)
    }

    fn line(&self, y: f64) -> (usize, usize, f64) {
        between(y * self.zoom + self.offset.1, self.height)
    }
}

fn between(points: f64, count: usize) -> (usize, usize, f64) {
    let at = ((points + BLEED) / CELL - 0.5).clamp(0.0, (count - 1) as f64);
    (at as usize, (at as usize + 1).min(count - 1), at.fract())
}

pub fn mix(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t)
}

impl Canvas {
    pub fn new(width: usize, height: usize) -> Self {
        Self { width, height, pixels: vec![[0; 4]; width * height], rows: 0..height }
    }

    pub fn hit_disk(&mut self, cx: f64, cy: f64, radius: f64) {
        let w = self.width;
        for y in (cy - radius).max(0.0) as usize..((cy + radius).ceil() as usize).min(self.height) {
            let dx = (radius * radius - (y as f64 + 0.5 - cy).powi(2)).max(0.0).sqrt();
            let left = ((cx - dx).round() as usize).min(w);
            let right = ((cx + dx).round() as usize).min(w);
            for p in &mut self.pixels[y * w + left..y * w + right] {
                p[3] = p[3].max(1);
            }
        }
    }

    /// Paint one pixel of plain color over what is there.
    pub fn blend(&mut self, x: usize, y: usize, color: [f64; 3], alpha: f64) {
        debug_assert!(self.rows.contains(&y));
        lay(&mut self.pixels[y * self.width + x], color, alpha);
    }

    /// The part of these rows that may be painted on.
    pub fn within(&self, rows: Range<usize>) -> Range<usize> {
        rows.start.max(self.rows.start)..rows.end.min(self.rows.end)
    }

    pub fn area(&self) -> Area {
        Area { left: 0, top: 0, right: self.width, bottom: self.height }
    }

    /// A copy of one area.
    pub fn piece(&self, area: Area) -> Canvas {
        let mut pixels = Vec::with_capacity((area.right - area.left) * (area.bottom - area.top));
        for y in area.top..area.bottom {
            pixels.extend_from_slice(&self.pixels[y * self.width + area.left..y * self.width + area.right]);
        }
        Canvas { width: area.right - area.left, height: area.bottom - area.top, pixels, rows: 0..area.bottom - area.top }
    }

    /// Lay light on the glass, not on its shadow. In pixels.
    pub fn shine(&mut self, lights: &[Shine]) {
        let range = |middle: f32, reach: f32, limit: usize| ((middle - reach).max(0.0) as usize)..((middle + reach).max(0.0) as usize).min(limit);
        let (across, height) = (self.width, self.height);
        side_by_side(&mut self.pixels, across, 0..height, |row, line| {
            for Shine { at: (x, y), reach: (wide, high), color, strength } in lights {
                if !range(*y, *high, height).contains(&row) {
                    continue;
                }
                let color = [color[2], color[1], color[0]].map(|c| c * 255.0);
                let down = (row as f32 + 0.5 - y) / high;
                for column in range(*x, *wide, across) {
                    let across = (column as f32 + 0.5 - x) / wide;
                    let left = 1.0 - down * down - across * across;
                    let pixel = &mut line[column];
                    if left > 0.0 && pixel[3] > 150 {
                        let alpha = strength * left * left;
                        // The outline is premultiplied BGRA, including its antialiased
                        // corners. Tint the material, not the desktop outside the glass.
                        let coverage = pixel[3] as f32 / 255.0;
                        for (p, c) in pixel.iter_mut().zip(color) {
                            *p = (*p as f32 + (coverage * c - *p as f32) * alpha + 0.5) as u8;
                        }
                    }
                }
            }
        });
    }

    /// Back to where it came from, in a picture `width` pixels wide.
    pub fn put_into(&self, picture: &mut [[u8; 4]], width: usize, area: Area) {
        for (y, row) in self.pixels.chunks_exact(self.width.max(1)).enumerate() {
            let start = (area.top + y) * width + area.left;
            picture[start..start + self.width].copy_from_slice(row);
        }
    }

    /// Lay one color down through a mask, between pixels if need be.
    pub fn mask(&mut self, m: &Mask, (left, top): (f64, f64), color: [f64; 3], alpha: f64) {
        let (x0, y0) = (left.floor(), top.floor());
        let (fx, fy) = (left - x0, top - y0);
        let extra = (fx > 0.0 || fy > 0.0) as usize;
        let at = |row: usize, column: usize| if row < m.height && column < m.width { m.data[row * m.width + column] as f64 } else { 0.0 };
        // Only the rows and columns that fall on the canvas.
        let on = |start: f64, count: usize, from: usize, to: usize| {
            let start = start as i64;
            (from as i64 - start).clamp(0, count as i64) as usize..(to as i64 - start).clamp(0, count as i64) as usize
        };
        let columns = on(x0, m.width + extra, 0, self.width);
        for row in on(y0, m.height + extra, self.rows.start, self.rows.end) {
            let y = (y0 as i64 + row as i64) as usize;
            for column in columns.clone() {
                let cover = if extra == 0 {
                    m.data[row * m.width + column] as f64
                } else {
                    let before = |row: usize| at(row, column) * (1.0 - fx) + if column > 0 { at(row, column - 1) * fx } else { 0.0 };
                    before(row) * (1.0 - fy) + if row > 0 { before(row - 1) * fy } else { 0.0 }
                };
                if cover > 0.0 {
                    self.blend((x0 as i64 + column as i64) as usize, y, color, cover / 255.0 * alpha);
                }
            }
        }
    }

    /// A shape with the corners of the card, its color thinning out from top to bottom. `margin` pixels lie around the
    /// picture's own points.
    pub fn plate(&mut self, (margin, scale): (f64, f64), (left, top, right, bottom): (f64, f64, f64, f64), radius: f64, color: [f64; 3], (above, below): (f64, f64)) {
        let outline = Outline::new((right - left, bottom - top), radius);
        let range = |a: f64, b: f64, max: usize| ((a * scale + margin - 1.0).floor().max(0.0) as usize)..((b * scale + margin + 1.0).ceil() as usize).min(max);
        let columns = range(left, right, self.width);
        let sides: Vec<Side> = columns.clone().map(|x| outline.column((x as f64 + 0.5 - margin) / scale - left)).collect();
        for y in self.within(range(top, bottom, self.height)) {
            let py = (y as f64 + 0.5 - margin) / scale - top;
            let level = outline.row(py);
            let alpha = above + (below - above) * (py / (bottom - top)).clamp(0.0, 1.0);
            for (x, side) in columns.clone().zip(&sides) {
                let cover = (outline.meet(*side, level).0 * scale + 0.5).clamp(0.0, 1.0);
                if cover > 0.0 {
                    self.blend(x, y, color, cover * alpha);
                }
            }
        }
    }

    /// Light caught by the upper edge of such a shape.
    pub fn ridge(&mut self, (margin, scale): (f64, f64), (left, top, right, bottom): (f64, f64, f64, f64), radius: f64, alpha: f64) {
        let outline = Outline::new((right - left, bottom - top), radius);
        let columns = ((left * scale + margin) as usize)..((right * scale + margin).ceil() as usize).min(self.width);
        let places: Vec<(f64, Side)> = columns.clone().map(|x| (x as f64 + 0.5 - margin) / scale - left).map(|px| (px, outline.column(px))).collect();
        // Further in than this there is nothing to light.
        let deep = 2.0 + 2.0 / scale;
        let bend = outline.reach.max(deep);
        for y in self.within(((top * scale + margin) as usize)..((bottom * scale + margin).ceil() as usize).min(self.height)) {
            let py = (y as f64 + 0.5 - margin) / scale - top;
            let (level, is_deep) = (outline.row(py), py.min(bottom - top - py) > deep);
            for (x, (px, side)) in columns.clone().zip(&places) {
                if is_deep && *px > bend && *px < right - left - bend {
                    continue;
                }
                let (inside, normal) = outline.meet(*side, level);
                let cover = (1.0 - (inside * scale - 0.5).abs() / scale.max(1.0)).clamp(0.0, 1.0);
                if cover > 0.0 {
                    self.blend(x, y, WHITE, alpha * cover * (0.25 + 0.75 * (-normal.1).max(0.0)));
                }
            }
        }
    }

    /// A closed shape between straight lines, in pixels.
    pub fn fill(&mut self, points: &[(f64, f64)], color: [f64; 3], alpha: f64) {
        /// Looks at each row of pixels this many times.
        const LINES: usize = 5;
        let ends = |of: fn(&(f64, f64)) -> f64, limit: usize| {
            let (low, high) = points.iter().map(of).fold((f64::MAX, f64::MIN), |(low, high), v| (low.min(v), high.max(v)));
            (low.floor().max(0.0) as usize, (high.ceil().max(0.0) as usize).min(limit))
        };
        let ((left, right), (top, bottom)) = (ends(|p| p.0, self.width), ends(|p| p.1, self.height));
        if left >= right {
            return;
        }
        let (mut cover, mut crossings) = (vec![0.0; right - left], Vec::new());
        for row in self.within(top..bottom) {
            cover.fill(0.0);
            for line in 0..LINES {
                let y = row as f64 + (line as f64 + 0.5) / LINES as f64;
                crossings.clear();
                let edges = points.iter().zip(points.iter().cycle().skip(1));
                crossings.extend(edges.filter(|(a, b)| (a.1 <= y) != (b.1 <= y)).map(|(a, b)| a.0 + (y - a.1) / (b.1 - a.1) * (b.0 - a.0)));
                crossings.sort_by(f64::total_cmp);
                for pair in crossings.chunks_exact(2) {
                    let (from, to) = (pair[0].max(left as f64), pair[1].min(right as f64));
                    for x in from as usize..to.ceil().max(0.0) as usize {
                        cover[x - left] += (to.min(x as f64 + 1.0) - from.max(x as f64)).max(0.0) / LINES as f64;
                    }
                }
            }
            for (i, share) in cover.iter().enumerate().filter(|(_, share)| **share > 0.0) {
                self.blend(left + i, row, color, share * alpha);
            }
        }
    }

    /// Nothing shows outside the outline of the glass, which fills the canvas.
    pub fn clip_to_glass(&mut self, scale: f64) {
        let size = (self.width as f64 / scale, self.height as f64 / scale);
        let outline = Outline::new(size, RADIUS);
        let corner = (outline.reach * scale).ceil() as usize;
        for y in (0..self.height).filter(|y| *y < corner || y + corner >= self.height) {
            for x in (0..self.width).filter(|x| *x < corner || x + corner >= self.width) {
                let inside = outline.at((x as f64 + 0.5) / scale, (y as f64 + 0.5) / scale).0;
                let cover = (inside * scale + 0.5).clamp(0.0, 1.0);
                if cover < 1.0 {
                    self.pixels[y * self.width + x] = self.pixels[y * self.width + x].map(|v| (v as f64 * cover) as u8);
                }
            }
        }
    }

    /// A line with round ends, in pixels.
    pub fn stroke(&mut self, a: (f64, f64), b: (f64, f64), width: f64, color: [f64; 3], alpha: f64) {
        let reach = width / 2.0 + 1.0;
        let range = |a: f64, b: f64, limit: usize| {
            ((a.min(b) - reach).floor().max(0.0) as usize)..((a.max(b) + reach).ceil().max(0.0) as usize).min(limit)
        };
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let length = (dx * dx + dy * dy).max(1e-9);
        for y in self.within(range(a.1, b.1, self.height)) {
            for x in range(a.0, b.0, self.width) {
                let (px, py) = (x as f64 + 0.5 - a.0, y as f64 + 0.5 - a.1);
                let t = ((px * dx + py * dy) / length).clamp(0.0, 1.0);
                let (across, down) = (px - t * dx, py - t * dy);
                // Most of the box around a slanted line is nowhere near it.
                if across * across + down * down > reach * reach {
                    continue;
                }
                let distance = across.hypot(down);
                let cover = (width / 2.0 - distance + 0.5).clamp(0.0, 1.0) * width.min(1.0);
                if cover > 0.0 {
                    self.blend(x, y, color, cover * alpha);
                }
            }
        }
    }

    /// Soft light around a line, gone `reach` pixels from it.
    pub fn radiate(&mut self, a: (f64, f64), b: (f64, f64), reach: f64, color: [f64; 3], alpha: f64) {
        let range = |a: f64, b: f64, limit: usize| ((a.min(b) - reach).max(0.0) as usize)..((a.max(b) + reach).ceil().max(0.0) as usize).min(limit);
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let (length, most) = ((dx * dx + dy * dy).max(1e-9), 1.0 / (reach * reach));
        for y in range(a.1, b.1, self.height) {
            for x in range(a.0, b.0, self.width) {
                let (px, py) = (x as f64 + 0.5 - a.0, y as f64 + 0.5 - a.1);
                let t = ((px * dx + py * dy) / length).clamp(0.0, 1.0);
                let near = 1.0 - ((px - t * dx).powi(2) + (py - t * dy).powi(2)) * most;
                if near > 0.05 {
                    self.blend(x, y, color, near * near * alpha);
                }
            }
        }
    }

    /// Lines through these points, with round ends and corners. Where they meet, nothing is painted twice. In pixels.
    pub fn trace(&mut self, paths: &[Vec<(f64, f64)>], width: f64, color: [f64; 3], alpha: f64) {
        let reach = width / 2.0 + 1.0;
        let ends = |of: fn(&(f64, f64)) -> f64, limit: usize| {
            let (low, high) = paths.iter().flatten().map(of).fold((f64::MAX, f64::MIN), |(low, high), v| (low.min(v), high.max(v)));
            ((low - reach).max(0.0) as usize)..((high + reach).ceil().max(0.0) as usize).min(limit)
        };
        let (rows, columns) = (self.within(ends(|p| p.1, self.height)), ends(|p| p.0, self.width));
        if rows.is_empty() || columns.is_empty() {
            return;
        }
        // Each piece of the line is measured only from the pixels it can reach.
        let across = columns.len();
        let mut distances = vec![f64::MAX; across * rows.len()];
        for pair in paths.iter().flat_map(|path| path.windows(2)) {
            let (dx, dy) = (pair[1].0 - pair[0].0, pair[1].1 - pair[0].1);
            let length = (dx * dx + dy * dy).max(1e-9);
            let near = |a: f64, b: f64, all: &Range<usize>| {
                ((a.min(b) - reach).max(0.0) as usize).max(all.start)..((a.max(b) + reach).ceil().max(0.0) as usize).min(all.end)
            };
            for y in near(pair[0].1, pair[1].1, &rows) {
                for x in near(pair[0].0, pair[1].0, &columns) {
                    let (px, py) = (x as f64 + 0.5 - pair[0].0, y as f64 + 0.5 - pair[0].1);
                    let t = ((px * dx + py * dy) / length).clamp(0.0, 1.0);
                    let (ex, ey) = (px - t * dx, py - t * dy);
                    if ex * ex + ey * ey <= reach * reach {
                        let least = &mut distances[(y - rows.start) * across + x - columns.start];
                        *least = least.min(ex.hypot(ey));
                    }
                }
            }
        }
        for (i, distance) in distances.into_iter().enumerate() {
            let cover = (width / 2.0 - distance + 0.5).clamp(0.0, 1.0) * width.min(1.0);
            if cover > 0.0 {
                self.blend(columns.start + i % across, rows.start + i / across, color, cover * alpha);
            }
        }
    }

    /// Part of a circle, clockwise between two angles, with round ends. In pixels.
    pub fn arc(&mut self, (x, y): (f64, f64), radius: f64, (from, to): (f64, f64), width: f64, color: [f64; 3], alpha: f64) {
        let reach = radius + width / 2.0 + 1.0;
        let range = |middle: f64, limit: usize| ((middle - reach).max(0.0) as usize)..((middle + reach).ceil().max(0.0) as usize).min(limit);
        for row in range(y, self.height) {
            for column in range(x, self.width) {
                let (px, py) = (column as f64 + 0.5 - x, row as f64 + 0.5 - y);
                // The ends are no closer than the circle itself.
                let away = (px.hypot(py) - radius).abs();
                if away > width / 2.0 + 1.0 {
                    continue;
                }
                let after = (py.atan2(px) - from).rem_euclid(TAU);
                let distance = if after <= to - from {
                    away
                } else {
                    let end = |angle: f64| (px - radius * angle.cos()).hypot(py - radius * angle.sin());
                    end(from).min(end(to))
                };
                let cover = (width / 2.0 - distance + 0.5).clamp(0.0, 1.0);
                if cover > 0.0 {
                    self.blend(column, row, color, cover * alpha);
                }
            }
        }
    }
}

/// Two box passes each way, close enough to a Gaussian.
pub fn blurred(mut data: Vec<u8>, width: usize, height: usize, radius: usize) -> Vec<u8> {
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

/// A rounded rectangle whose straight edges bend gradually into the corners, like Apple's continuous ones.
pub struct Outline {
    half: (f64, f64),
    /// How far along each edge the bend begins.
    pub reach: f64,
    /// Two is a circle; more is squarer.
    pub power: f64,
}

/// A place across or down an outline.
#[derive(Clone, Copy)]
pub struct Side {
    sign: f64,
    /// How far beyond the point where the bend begins.
    past: f64,
    bent: f64,
}

impl Outline {
    pub fn new((width, height): (f64, f64), radius: f64) -> Self {
        let reach = (radius * REACH).min(width / 2.0).min(height / 2.0);
        // As much is cut from the corner as a circle of this radius would cut.
        let kept = 1.0 - (2f64.sqrt() - 1.0) * radius / (reach * 2f64.sqrt());
        Self { half: (width / 2.0, height / 2.0), reach, power: -1.0 / kept.log2() }
    }

    /// How far a point lies inside the rim, negative outside, and which way the rim faces there.
    pub fn at(&self, x: f64, y: f64) -> (f64, (f64, f64)) {
        self.meet(self.column(x), self.row(y))
    }

    /// What a point's place across the shape says on its own. Every row can use it again.
    pub fn column(&self, x: f64) -> Side {
        self.side(x, self.half.0)
    }

    pub fn row(&self, y: f64) -> Side {
        self.side(y, self.half.1)
    }

    fn side(&self, at: f64, half: f64) -> Side {
        let from_middle = at - half;
        let past = from_middle.abs() - half + self.reach;
        Side { sign: from_middle.signum(), past, bent: if past <= 0.0 { 0.0 } else { past.powf(self.power) } }
    }

    /// The same as `at`, for a column and a row.
    #[inline]
    pub fn meet(&self, x: Side, y: Side) -> (f64, (f64, f64)) {
        let (qx, qy) = (x.past, y.past);
        if qx <= 0.0 || qy <= 0.0 {
            let normal = if qx > qy { (x.sign, 0.0) } else { (0.0, y.sign) };
            return (self.reach - qx.max(qy), normal);
        }
        let (a, b) = (x.bent, y.bent);
        let size = (a + b).powf(1.0 / self.power);
        let (gx, gy) = (a / qx * size / (a + b), b / qy * size / (a + b));
        let slope = gx.hypot(gy);
        ((self.reach - size) / slope, (gx / slope * x.sign, gy / slope * y.sign))
    }
}

/// A sheet of frosted glass: the blurred picture behind it under a trace of deep blue, bent and lit at the rim.
/// Without a picture it falls back to a plain dark sheet that lets some of the desktop through.
/// Rows further than `SHEEN` from the top and bottom do not depend on the height, seen from the edge that stays.
pub fn glass(
    canvas: &mut Canvas, rows: Range<usize>, (width, height): (f64, f64), radius: f64, scale: f64, grows_up: bool, backdrop: Option<&Backdrop>,
) {
    let outline = Outline::new((width, height), radius);
    let is_deep = backdrop.is_some_and(|b| b.tint.mood == Mood::Deep);
    // Deep glass has a fine lens edge, not a broad white molded bevel. Keep
    // the existing edge for the other wallpaper-specific materials.
    let rim_width = if is_deep { 8.0 } else { 16.0 };
    let turned = |inside: f64| (1.0 - inside / rim_width).clamp(0.0, 1.0);
    let bend = |inside: f64| (if is_deep { 12.0 } else { 30.0 }) * turned(inside).powi(2);

    // The rim of deep glass catches light at two opposite corners. Along the sides it just ends, or it reads as an outline.
    let corners = |x: f64, y: f64| {
        let near = |away: f64| (1.0 - away / SHEEN).clamp(0.0, 1.0);
        let (above, below) = (near(y), near(height - y));
        0.05 + 0.65 * above * (1.0 - 0.75 * ((x / width - 0.3) / 0.7).clamp(0.0, 1.0)) + 0.31 * below * (x / width / 0.7).clamp(0.0, 1.0)
    };

    // Red, green, blue and opacity of one pixel, given the color that comes through there.
    let finish = |inside: f64, (nx, ny): (f64, f64), (x, y): (f64, f64), (column, lower): (Side, Side), behind: [f64; 3]| {
        let mut pixel = [0.0; 4];
        let mut lay = |[r, g, b]: [f64; 3], alpha: f64| {
            pixel.iter_mut().zip([r, g, b, 1.0]).for_each(|(p, c)| *p = *p * (1.0 - alpha) + c * alpha);
        };
        let cover = (inside * scale + 0.5).clamp(0.0, 1.0);
        if cover < 1.0 {
            // The shadow has the shape of the glass and falls a little lower.
            let blur = MARGIN - DROP;
            let share = (0.5 + outline.meet(column, lower).0 / (2.0 * blur)).clamp(0.0, 1.0);
            lay([0.0, 0.0, 0.05], 0.38 * share * share * (3.0 - 2.0 * share) * (1.0 - cover));
        }
        if cover > 0.0 {
            match backdrop {
                Some(b) => {
                    let (blue, share) = b.tint.at(y, height, grows_up);
                    lay(mix(behind, blue, share), cover)
                }
                None => lay(DEEP, 0.72 * cover),
            }
            let top_light = (1.0 - y / SHEEN).clamp(0.0, 1.0).powi(2);
            // Mac's sheen disappears into the navy body; the old constant white
            // component made the entire Windows card look cloudy and plastic.
            let sheen = if is_deep { 0.10 * top_light } else { 0.012 + 0.085 * top_light };
            lay(WHITE, sheen * cover);
            // Light from the upper left, answered at the lower right.
            let facing = nx * -0.55 + ny * -0.84;
            let shine = if facing > 0.0 { 0.3 + 0.7 * facing } else { 0.3 - 0.4 * facing };
            let bevel = if is_deep { 0.045 } else { 0.08 };
            lay(WHITE, bevel * turned(inside).powi(4) * shine * cover);
            let rim = if is_deep { corners(x, y) } else { 0.52 * shine };
            lay(WHITE, rim * (1.0 - (inside - 0.6).abs()).max(0.0) * cover);
        }
        pixel
    };
    let bytes = |[r, g, b, a]: [f64; 4]| [b, g, r, a].map(|v| (v * 255.0 + 0.5) as u8);

    // Between the corners a row differs only in what comes through, so most of its work is done once.
    let straight = |x: usize| (outline.reach..=width - outline.reach).contains(&((x as f64 + 0.5) / scale - MARGIN));
    let sides: Vec<Side> = (0..canvas.width).map(|x| outline.column((x as f64 + 0.5) / scale - MARGIN)).collect();
    let columns: Vec<_> = (0..canvas.width).map(|x| backdrop.map_or((0, 0, 0.0), |b| b.column((x as f64 + 0.5) / scale))).collect();
    let across = canvas.width;
    side_by_side(&mut canvas.pixels, across, rows, |row, line| {
        let y = (row as f64 + 0.5) / scale - MARGIN;
        let (level, lower, middle) = (outline.row(y), outline.row(y - DROP), outline.column(width / 2.0));
        let (inside, normal) = outline.meet(middle, level);
        let is_rim = is_deep && (-1.0..2.0).contains(&inside);
        let dark = finish(inside, normal, (width / 2.0, y), (middle, lower), [0.0; 3]);
        let bright = finish(inside, normal, (width / 2.0, y), (middle, lower), [1.0; 3]);
        let gain: [f64; 4] = std::array::from_fn(|i| bright[i] - dark[i]);
        let behind: Vec<[f64; 3]> = backdrop.map_or(Vec::new(), |b| {
            let (top, bottom, share) = b.line(y + MARGIN - normal.1 * bend(inside));
            (0..b.width).map(|x| mix(b.cell(x, top), b.cell(x, bottom), share)).collect()
        });
        for (column, pixel) in line.iter_mut().enumerate() {
            if straight(column) && !is_rim {
                *pixel = if behind.is_empty() {
                    bytes(dark)
                } else {
                    let (left, right, share) = columns[column];
                    let [r, g, b] = mix(behind[left], behind[right], share);
                    bytes([dark[0] + gain[0] * r, dark[1] + gain[1] * g, dark[2] + gain[2] * b, dark[3]])
                };
                continue;
            }
            let x = (column as f64 + 0.5) / scale - MARGIN;
            let (inside, normal) = outline.meet(sides[column], level);
            let behind = match backdrop {
                Some(b) if inside > -1.0 => {
                    let bend = bend(inside);
                    b.sample(x + MARGIN - normal.0 * bend, y + MARGIN - normal.1 * bend)
                }
                _ => [0.0; 3],
            };
            *pixel = bytes(finish(inside, normal, (x, y), (sides[column], lower), behind));
        }
    });
}

/// Pixels, from the window's corner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub left: usize,
    pub top: usize,
    pub right: usize,
    pub bottom: usize,
}

impl Area {
    pub fn overlaps(self, other: Area) -> bool {
        self.left < other.right && other.left < self.right && self.top < other.bottom && other.top < self.bottom
    }

    pub fn around(self, other: Area) -> Area {
        Area {
            left: self.left.min(other.left),
            top: self.top.min(other.top),
            right: self.right.max(other.right),
            bottom: self.bottom.max(other.bottom),
        }
    }
}

/// A piece of bare glass on its way from one size to another. Corners, rims and shadows, `edge` pixels from each side, stay as
/// they are; only what lies between them is stretched.
pub fn stretched(from: &Canvas, to: &Canvas, (w, h): (usize, usize), edge: usize, share: f64) -> Canvas {
    let mut canvas = Canvas::new(w, h);
    let places = |now: usize, then: usize| -> Vec<usize> {
        let edge = edge.min(now / 2).min(then / 2);
        (0..now).map(|i| if i < edge { i } else if i >= now - edge { then - (now - i) }
            else { edge + (i - edge) * (then - 2 * edge) / (now - 2 * edge) }).map(|i| i.min(then - 1)).collect()
    };
    let (rows, columns) = ((places(h, from.height), places(h, to.height)), (places(w, from.width), places(w, to.width)));
    let new = (share.clamp(0.0, 1.0) * 256.0).round() as u32;
    side_by_side(&mut canvas.pixels, w, 0..h, |row, line| {
        let (a, b) = (&from.pixels[rows.0[row] * from.width..][..from.width], &to.pixels[rows.1[row] * to.width..][..to.width]);
        for (col, pixel) in line.iter_mut().enumerate() {
            let (a, b) = (a[columns.0[col]], b[columns.1[col]]);
            *pixel = std::array::from_fn(|i| ((a[i] as u32 * (256 - new) + b[i] as u32 * new + 128) >> 8) as u8);
        }
    });
    canvas
}

/// Lays what was painted on one piece of glass (`bare`, then `painted`) onto another, `shift` pixels to the side and fainter.
/// `inner` is the part of the new one that may be painted on: left, top, right, bottom.
pub fn carry_over(canvas: &mut Canvas, (bare, painted): (&Canvas, &Canvas), shift: i32, share: f64, inner: (usize, usize, usize, usize)) {
    let share = (share.clamp(0.0, 1.0) * 256.0) as i32;
    let (left, top, right, bottom) = inner;
    let first = (left as i32 + shift.max(0)).max(shift) as usize;
    let last = (right as i32).min(right as i32 + shift).min(bare.width as i32 + shift).min(canvas.width as i32).max(0) as usize;
    let rows = top..bottom.min(bare.height).min(canvas.height);
    if share == 0 || first >= last || rows.start >= rows.end { return }
    let w = canvas.width;
    side_by_side(&mut canvas.pixels, w, rows, |row, line| {
        for (col, pixel) in line.iter_mut().enumerate().take(last).skip(first) {
            let at = row * bare.width + (col as i32 - shift) as usize;
            let (was, is) = (bare.pixels[at], painted.pixels[at]);
            if was == is { continue }
            let alpha = pixel[3] as i32;
            for i in 0..3 {
                pixel[i] = (pixel[i] as i32 + (is[i] as i32 - was[i] as i32) * share / 256).clamp(0, alpha) as u8;
            }
        }
    });
}

/// The glass of a menu: `margin` pixels of room for its shadow, two colors from top to bottom, and a light in two corners.
/// `frost` is what lies behind it, and how many pixels into that picture the canvas starts.
pub fn sheet((width, height): (f64, f64), radius: f64, scale: f64, margin: f64, (w, h): (usize, usize),
    [above, below]: [[f64; 3]; 2], [first, second]: [[f64; 3]; 2], frost: Option<(&Backdrop, (f64, f64))>) -> Canvas {
    let mut canvas = Canvas::new(w, h);
    let outline = Outline::new((width, height), radius);
    let sides: Vec<Side> = (0..w).map(|col| outline.column((col as f64 + 0.5 - margin) / scale)).collect();
    side_by_side(&mut canvas.pixels, w, 0..h, |row, line| {
        let y = (row as f64 + 0.5 - margin) / scale;
        let (level, lower, close) = (outline.row(y), outline.row(y - 7.0), outline.row(y - 1.5));
        for (col, pixel) in line.iter_mut().enumerate() {
            let x = (col as f64 + 0.5 - margin) / scale;
            let (inside, normal) = outline.meet(sides[col], level);
            let cover = (inside * scale + 0.5).clamp(0.0, 1.0);
            if cover < 1.0 {
                // A wide one that lifts the glass, and a narrow one that sets it down.
                let wide = (1.0 + outline.meet(sides[col], lower).0 / 17.0).clamp(0.0, 1.0);
                let near = (1.0 + outline.meet(sides[col], close).0 / 5.0).clamp(0.0, 1.0);
                let shadow = (0.30 * wide * wide + 0.12 * near * near) * (1.0 - cover);
                if shadow > 0.0 { lay(pixel, [0.008, 0.010, 0.035], shadow); }
            }
            if cover <= 0.0 { continue }
            // Thick glass bends what lies behind it at its edge, and there it is clearest.
            let turn = (1.0 - inside / 13.0).clamp(0.0, 1.0).powi(2);
            let (sx, sy) = (x - normal.0 * 26.0 * turn, y - normal.1 * 26.0 * turn);
            let behind = frost.map_or([0.20, 0.24, 0.36], |(b, (left, top))| b.sample(left / scale + sx + margin / scale, top / scale + sy + margin / scale));
            let down = (0.82 * y / height.max(1.0) + 0.18 * x / width.max(1.0)).clamp(0.0, 1.0);
            let body = std::array::from_fn(|i| {
                let own = above[i] + (below[i] - above[i]) * down;
                own + (behind[i] - own) * (0.15 + 0.22 * turn)
            });
            lay(pixel, body, cover);
            // Light falls in from the top and thins out over a few rows.
            // One light close to the upper left corner and one close to the lower right, as on the card.
            let near = |cx: f64, cy: f64, reach: f64| (1.0 - ((x - cx).powi(2) + (y - cy).powi(2)) / (reach * reach)).max(0.0).powi(2);
            lay(pixel, first, 0.34 * near(0.0, 0.0, 230.0) * cover);
            lay(pixel, second, 0.30 * near(width, height, 260.0) * cover);
            lay(pixel, WHITE, 0.055 * (1.0 - y / 90.0).clamp(0.0, 1.0).powi(2) * cover);
            // One soft line of light around it, brightest at the upper left and answered at the lower right,
            // and a wider one inside where the glass turns away.
            let facing = -normal.0 * 0.55 - normal.1 * 0.84;
            let shine = if facing > 0.0 { 0.30 + 0.70 * facing.powi(2) } else { 0.30 + 0.32 * facing * facing };
            lay(pixel, [0.86, 0.93, 1.0], 0.15 * turn.powi(2) * shine * cover);
            let rim = 0.62 * shine * (1.0 - (inside * scale - 0.5).abs() / scale.max(1.0)).clamp(0.0, 1.0) * cover;
            lay(pixel, [0.92, 0.96, 1.0], rim);
        }
    });
    canvas
}
