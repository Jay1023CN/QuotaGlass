//! Drawing the panel in plain memory: glass, tick rings, marks and text, with no graphics runtime loaded.
//! Sizes are in points; `scale` turns them into pixels.

use crate::charms::dress;
use crate::festival::{Band, Festival, INNER, MARKS, OUTER, PLAY_TIME};
use crate::layout::{Layout, Place, LAYOUTS, ROW};
use crate::motion::{curve, Confetti, Glow};
use crate::view::{percent, Dial, Hand, Line, Reading};
pub use quotaglass_glass::{Area, Backdrop, Canvas, Mask, Mood, Tinge, BLEED, CELL, MARGIN, RADIUS};
pub(crate) use quotaglass_glass::Outline;
use quotaglass_glass::{blurred, glass, mix, Shine, SHEEN, WHITE};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::f64::consts::TAU;
use std::rc::Rc;

const LINE: f64 = 23.0;
const HEADER: f64 = 44.0;
const BOTTOM: f64 = 22.0;
/// From the rim of the glass to the well with the detail.
const WELL: f64 = 9.0;
const SIDE: f64 = 22.0;
/// Between the two columns of a wide detail.
const COLUMNS: f64 = 28.0;
/// Text in the detail.
const PLAIN: f64 = 13.5;
/// Shares are a little larger than the words around them: 15 points beside 13.5. A value in words is not.
fn value_size(value: &str, words: f64) -> f64 {
    if value.contains('%') { words * 15.0 / 13.5 } else { words }
}

/// The height of a capital, for letters one high. Half of it lies above the middle of a line and half below.
const CAPITAL: f64 = 0.7;
/// Numbers of an allowance that is nearly gone.
const LOW_TEXT: [f64; 3] = [1.0, 0.74, 0.70];
/// Readable low-allowance text on bright wallpapers with dark ink.
const LOW_TEXT_DARK: [f64; 3] = [0.72, 0.14, 0.24];
/// How strong the light behind each dial is where the card has a color of its own: held back, so the marks and the
/// number stand out.
const BEHIND: f64 = 0.32;
/// How strong the light of one provider under the whole card is in the middle, open and closed.
const POOL: f64 = 0.85 * 0.73;
/// How much the light behind a dial keeps when the whole card lies in the light of `lit`. Purple turns blue at the far end
/// of the card and blue turns purple; every other light steps back, or it breaks the color in two.
fn beside(lit: &str, provider: &str) -> f64 {
    match (lit, provider) {
        _ if lit == provider => 1.0,
        ("antigravity", "codex") | ("codex", "antigravity") => 0.9,
        _ => 0.45,
    }
}

pub const MOODS: [(Mood, &str); 5] = [
    (Mood::Blue, "蓝色（Win11 默认）"),
    (Mood::Purple, "紫色"),
    (Mood::Orange, "橙色"),
    (Mood::Deep, "深蓝"),
    (Mood::Sakura, "樱雾"),
];

/// Ten percent or less.
const LOW: [f64; 3] = [1.0, 0.15, 0.22];
/// Slightly deeper crimson for bright wallpapers so warnings feel clear without neon glare.
const LOW_DARK: [f64; 3] = [0.85, 0.17, 0.28];

/// The windows and the notes stand next to each other if there is room.
fn is_wide(width: f64) -> bool {
    width > 500.0
}

pub fn detail_height(r: &Reading, width: f64) -> f64 {
    let (windows, notes) = (r.windows.len(), r.notes.len());
    HEADER + if is_wide(width) { windows.max(notes) } else { windows + notes } as f64 * LINE + BOTTOM
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Font {
    Text,
    Strong,
    /// The large ones in the dials. Each is as wide as it looks, so nothing gapes behind a 1.
    Number,
}

/// A piece of a line, set in its own way. All pieces stand on one line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Run<'a> {
    pub text: &'a str,
    pub font: Font,
    /// Both as parts of the line's height. `after` is the room added behind the piece.
    pub size: f64,
    pub after: f64,
    pub alpha: f64,
}

/// A percent sign steps back behind its number, and the space between a number and a Chinese character is a thin one.
fn runs(text: &str, font: Font) -> Vec<Run<'_>> {
    let is_chinese = |c: Option<char>| c.is_some_and(|c| ('\u{2E80}'..='\u{9FFF}').contains(&c));
    let is_digit = |c: Option<char>| c.is_some_and(|c| c.is_ascii_digit());
    let (mut runs, mut from, mut last) = (Vec::new(), 0, None);
    let plain = |text, after| Run { text, font, size: 1.0, after, alpha: 1.0 };
    for (i, c) in text.char_indices() {
        let end = i + c.len_utf8();
        let next = text[end..].chars().next();
        if c == '%' && is_digit(last) {
            let (size, before, font) = if font == Font::Number { (0.52, 0.04, font) } else { (0.8, 0.0, Font::Strong) };
            runs.push(plain(&text[from..i], before));
            runs.push(Run { text: "%", font, size, after: 0.0, alpha: 0.8 });
            from = end;
        } else if c == ' ' && (is_chinese(last) && is_digit(next) || is_digit(last) && is_chinese(next)) {
            runs.push(plain(&text[from..end], -0.1));
            from = end;
        }
        last = Some(c);
    }
    if from < text.len() {
        runs.push(plain(&text[from..], 0.0));
    }
    runs
}

pub trait Type {
    /// White-on-nothing text of the given pixel height, trimmed to its advance width.
    fn draw(&mut self, line: &[Run], pixels: f64) -> Mask;

    /// Other sizes come next.
    fn forget(&mut self) {}
}

/// Text or a mark, with the soft shadow it casts. The shadow reaches `room` pixels further on every side.
struct Print {
    ink: Mask,
    shadow: Mask,
    room: usize,
}

impl Print {
    fn new(ink: Mask, scale: f64) -> Self {
        let blur = (2.0 * scale).round().max(1.0) as usize;
        let room = 2 * blur;
        let (width, height) = (ink.width + 2 * room, ink.height + 2 * room);
        let mut data = vec![0; width * height];
        for (i, cover) in ink.data.iter().enumerate() {
            data[(i / ink.width + room) * width + i % ink.width + room] = *cover;
        }
        Self { ink, shadow: Mask { width, height, data: blurred(data, width, height, blur), base: 0 }, room }
    }
}

pub const FONT_SIZES: [(&str, f64); 5] = [
    ("小号 · 80%", 0.8), ("稍小 · 90%", 0.9), ("标准 · 100%", 1.0),
    ("稍大 · 110%", 1.1), ("大号 · 120%", 1.2),
];
pub const FONT_COLORS: [(&str, Option<u32>); 16] = [
    ("默认配色", None), ("纯白", Some(0xffffff)), ("墨黑", Some(0x101622)),
    ("天蓝", Some(0x8bdeff)), ("薄荷绿", Some(0x8affcf)), ("暖黄", Some(0xffdf83)),
    ("珊瑚橙", Some(0xffac85)), ("樱花粉", Some(0xffb9da)), ("淡紫", Some(0xd4baff)),
    ("深海蓝", Some(0x0b2b5c)), ("梅灰褐", Some(0x3f3144)), ("岩灰", Some(0x2d3648)),
    ("暖咖", Some(0x4a372b)), ("森墨", Some(0x1f3b34)), ("冰蓝白", Some(0xeaf4ff)),
    ("香槟金", Some(0xf2d49b)),
];

/// Display order inside the font color menu: (label, array index in `FONT_COLORS`, separator after).
pub const FONT_COLOR_MENU: [(usize, bool); 16] = [
    (0, false), (1, false), (14, false), (15, true),
    (2, false), (9, false), (10, false), (11, false), (12, false), (13, true),
    (3, false), (4, false), (5, false), (6, false), (7, false), (8, false),
];

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct TextStyle {
    pub size: usize,
    pub color: usize,
}

impl Default for TextStyle {
    fn default() -> Self { Self { size: 2, color: 0 } }
}

impl TextStyle {
    fn factor(self) -> f64 { FONT_SIZES.get(self.size).map_or(1.0, |v| v.1) }

    pub fn rgb(self) -> Option<[f64; 3]> {
        let rgb = FONT_COLORS.get(self.color).and_then(|v| v.1)?;
        Some([16, 8, 0].map(|shift| ((rgb >> shift) & 255) as f64 / 255.0))
    }

    pub fn is_dark(self) -> bool {
        let Some([r, g, b]) = self.rgb() else { return false };
        0.2126 * r + 0.7152 * g + 0.0722 * b < 0.45
    }

    fn low_text(self, dark_on_light: bool) -> [f64; 3] {
        if dark_on_light { LOW_TEXT_DARK } else { LOW_TEXT }
    }

    fn foreground(self, original: [f64; 3]) -> [f64; 3] {
        if original == LOW_TEXT || original == LOW_TEXT_DARK { return original }
        self.rgb().unwrap_or(original)
    }
}

/// Everything already drawn once at one scale, so a moving panel does not draw it again every frame.
pub struct Ink {
    pub style: TextStyle,
    fonts: Box<dyn Type>,
    scale: f64,
    prints: HashMap<(String, Option<Font>, i32), Rc<Print>>,
}

impl Ink {
    pub fn new(fonts: impl Type + 'static, scale: f64) -> Self {
        Self { style: TextStyle::default(), fonts: Box::new(fonts), scale, prints: HashMap::new() }
    }

    fn keep(&mut self, name: &str, font: Option<Font>, size: f64, draw: impl FnOnce(&mut dyn Type, f64) -> Mask) -> Rc<Print> {
        // Eighths of a pixel, fine enough for a mark that grows under the pointer.
        let size = (size * self.scale * 8.0).round() as i32;
        let key = (name.to_owned(), font, size);
        if let Some(print) = self.prints.get(&key) {
            return print.clone();
        }
        // Countdowns bring new words every minute; the old ones must not pile up.
        if self.prints.len() >= 160 {
            self.prints.clear();
        }
        let print = Rc::new(Print::new(draw(&mut *self.fonts, size as f64 / 8.0), self.scale));
        self.prints.insert(key, print.clone());
        print
    }

    /// One letter without a shadow, around a point. In pixels.
    #[allow(clippy::too_many_arguments)]
    pub fn stamp(&mut self, canvas: &mut Canvas, letter: &str, font: Font, height: f64, (x, y): (f64, f64), color: [f64; 3], alpha: f64) {
        let print = self.text(letter, font, height / self.scale);
        let corner = ((x - print.ink.width as f64 / 2.0).round(), (y - print.ink.height as f64 / 2.0).round());
        canvas.mask(&print.ink, corner, color, alpha);
    }

    fn text(&mut self, text: &str, font: Font, size: f64) -> Rc<Print> {
        self.keep(text, Some(font), size, |fonts, pixels| fonts.draw(&runs(text, font), pixels))
    }

    fn logo(&mut self, id: &str, size: f64) -> Rc<Print> {
        self.keep(id, None, size, |_, pixels| logo(id, pixels))
    }

    /// Everything drawn so far was for another size.
    pub fn rescale(&mut self, scale: f64) {
        self.scale = scale;
        self.prints.clear();
        self.fonts.forget();
    }

    /// Text wider than `limit` gets smaller. It is never cut.
    fn fitted(&mut self, text: &str, font: Font, size: f64, limit: f64) -> Rc<Print> {
        let print = self.text(text, font, size);
        let excess = print.ink.width as f64 / (limit.max(1.0) * self.scale);
        if excess > 1.0 { self.text(text, font, size / excess * 0.99) } else { print }
    }
}

pub const RING_COLORS: [(&str, [u32; 2]); 20] = [
    ("恢复默认", [0, 0]),
    ("天蓝", [0x198CFF, 0x88E4FF]), ("青绿", [0x00B59A, 0x90FFE0]),
    ("翡翠绿", [0x23B94F, 0xB3FF89]), ("琥珀黄", [0xFFAC00, 0xFFF397]),
    ("珊瑚橙", [0xFF542A, 0xFFBA83]), ("樱花粉", [0xFF4598, 0xFFBBDA]),
    ("薰衣草紫", [0x8940FF, 0xE1B8FF]), ("银白", [0xCCDBF0, 0xFFFFFF]),
    ("墨黑", [0x0A101F, 0x52617A]), ("玫瑰红", [0xEB1744, 0xFFA99B]),
    ("Fluent 蓝", [0x0067C0, 0x4CC2FF]), ("冰川青", [0x0F7E9C, 0x6FD6EA]),
    ("靛青紫", [0x4B56C0, 0x9FA8FF]), ("绯樱", [0xC95F7A, 0xF0A6B8]),
    ("雾紫", [0x7B6FA8, 0xC4BBE0]), ("梅墨", [0x5C4B60, 0x9E8CA3]),
    ("香槟金", [0xB58F5E, 0xE6CCA3]), ("烟青", [0x4A8590, 0x96CFD6]),
    ("鼠尾草绿", [0x548766, 0xA8CFAF]),
];

/// Ready-to-use whole-card color themes for popular Windows 11 and desktop wallpaper scenarios.
#[derive(Clone, Copy, Debug)]
pub struct Theme {
    pub name: &'static str,
    pub mood: Mood,
    pub background_follows: bool,
    pub glass: usize,
    pub rings_only: bool,
    pub text_color: usize,
    pub ring_colors: &'static [(&'static str, usize)],
}

impl Theme {
    pub fn matches(
        &self, mood: Mood, follows: bool, glass: usize, rings_only: bool, text_color: usize,
        ring_colors: &HashMap<String, usize>,
    ) -> bool {
        if self.mood != mood || self.background_follows != follows || self.glass != glass
            || self.rings_only != rings_only || self.text_color != text_color
        {
            return false;
        }
        ring_colors.len() == self.ring_colors.len()
            && self.ring_colors.iter().all(|(id, color)| ring_colors.get(*id).copied() == Some(*color))
    }
}

pub const THEMES: [Theme; 7] = [
    Theme {
        name: "Win11 Bloom（默认）",
        mood: Mood::Blue,
        background_follows: false,
        glass: 1,
        rings_only: false,
        text_color: 0,
        ring_colors: &[],
    },
    Theme {
        name: "Win11 浅底极简（仅圆环）",
        mood: Mood::Blue,
        background_follows: false,
        glass: 1,
        rings_only: true,
        text_color: 9, // 深海蓝
        ring_colors: &[("codex", 11), ("antigravity", 13), ("claude", 17), ("gemini", 12)],
    },
    Theme {
        name: "樱雾晴光（亮底推荐）",
        mood: Mood::Sakura,
        background_follows: false,
        glass: 1,
        rings_only: true,
        text_color: 10, // 梅灰褐
        ring_colors: &[("codex", 14), ("antigravity", 15), ("claude", 17), ("gemini", 18)],
    },
    Theme {
        name: "午夜霓虹（深底）",
        mood: Mood::Deep,
        background_follows: false,
        glass: 1,
        rings_only: false,
        text_color: 14, // 冰蓝白
        ring_colors: &[("codex", 1), ("antigravity", 7), ("claude", 5), ("gemini", 2)],
    },
    Theme {
        name: "暖阳纸感（暖亮底）",
        mood: Mood::Orange,
        background_follows: false,
        glass: 1,
        rings_only: true,
        text_color: 12, // 暖咖
        ring_colors: &[("codex", 17), ("antigravity", 16), ("claude", 5), ("gemini", 19)],
    },
    Theme {
        name: "森屿薄荷（自然底）",
        mood: Mood::Blue,
        background_follows: false,
        glass: 1,
        rings_only: true,
        text_color: 13, // 森墨
        ring_colors: &[("codex", 18), ("antigravity", 19), ("claude", 17), ("gemini", 12)],
    },
    Theme {
        name: "纯净黑白（极简）",
        mood: Mood::Deep,
        background_follows: false,
        glass: 1,
        rings_only: true,
        text_color: 11, // 岩灰
        ring_colors: &[("codex", 9), ("antigravity", 15), ("claude", 16), ("gemini", 18)],
    },
];

pub fn ring_palette(provider: &str, choice: usize) -> [[f64; 3]; 2] {
    match RING_COLORS.get(choice).filter(|_| choice != 0) {
        Some((_, pair)) => pair.map(|rgb| [16, 8, 0].map(|shift| ((rgb >> shift) & 255) as f64 / 255.0)),
        None => tints(provider),
    }
}

/// Default ring and light colors match macOS Tint.of. Custom palettes keep their
/// saved indices, and the independent Windows Gemini provider keeps its glacier teal.
pub fn tints(id: &str) -> [[f64; 3]; 2] {
    match id {
        "gemini" => [[0.22, 0.70, 0.76], [0.55, 0.92, 0.95]],
        "codex" => [[0.42, 0.76, 1.00], [0.68, 0.96, 1.00]],
        "claude" => [[1.00, 0.45, 0.24], [1.00, 0.79, 0.56]],
        _ => [[0.70, 0.50, 1.00], [0.93, 0.80, 1.00]],
    }
}

/// What a provider throws on the glass, like macOS Tint.light: deeper than its marks, or they would sink into their own light.
pub fn light(id: &str) -> [f64; 3] {
    match id {
        "gemini" => [0.06, 0.55, 0.61],
        "codex" => [0.18, 0.55, 1.00],
        "claude" => [1.00, 0.35, 0.18],
        _ => [0.54, 0.30, 1.00],
    }
}

/// The outer ring runs from the deep color to the lighter one; the inner ring is lighter all along.

fn shade([deep, light]: [[f64; 3]; 2], is_inner: bool, t: f64) -> [f64; 3] {
    if is_inner { mix(light, WHITE, 0.12) } else { mix(deep, light, t * 0.75) }
}

/// Anything left at all lights one mark.
fn lit_marks(remaining: f64, count: usize) -> usize {
    if remaining > 0.0 { ((remaining / 100.0 * count as f64).round() as usize).clamp(1, count) } else { 0 }
}

/// Lay confetti around a dial's middle, which is given in pixels like the size of a point there.
pub fn scatter(canvas: &mut Canvas, confetti: Confetti, provider: &str, (x, y): (f64, f64), zoom: f64) {
    let [deep, light] = tints(provider);
    let colors = [deep, light, WHITE, [1.0, 0.84, 0.42]];
    for scrap in confetti.scraps() {
        let point = |p: (f64, f64)| (x + p.0 * zoom, y + p.1 * zoom);
        canvas.stroke(point(scrap.ends.0), point(scrap.ends.1), 2.6 * zoom, colors[scrap.color.min(3)], scrap.alpha);
    }
}

/// How far the outline of a landing place reaches beyond the card, and how thick it is.
const AROUND: f64 = 5.0;
const INK: f64 = 3.0;

/// Shows where a card of this size will land: a line around it. `scale` is that of the screen, `radius` that of the card there.
/// Returns how far the picture reaches beyond the card, in pixels.
pub fn landing_mark((width, height): (i32, i32), radius: f64, scale: f64) -> (Canvas, i32) {
    let room = (AROUND * scale).ceil() as i32;
    let (w, h) = ((width + 2 * room) as usize, (height + 2 * room) as usize);
    let mut canvas = Canvas::new(w, h);
    let outline = Outline::new((w as f64, h as f64), radius + room as f64);
    let cover = |inside: f64| (inside + 0.5).clamp(0.0, 1.0);
    for (i, pixel) in canvas.pixels.iter_mut().enumerate() {
        let (inside, _) = outline.at((i % w) as f64 + 0.5, (i / w) as f64 + 0.5);
        let ink = 0.42 * (cover(inside) - cover(inside - INK * scale));
        *pixel = [(ink * 255.0).round() as u8; 4];
    }
    (canvas, room)
}

/// What moves a dial away from its resting look.
#[derive(Clone, Debug, PartialEq)]
pub struct Pose {
    /// The share each ring shows, which lags behind the real one while it moves.
    pub levels: Vec<f64>,
    /// 1 when nothing else has the attention.
    pub presence: f64,
    /// How far the dial has risen toward the pointer.
    pub lift: f64,
    /// The light on each ring.
    pub glows: Vec<Glow>,
    pub place: Place,
    /// How much of the small text shows; it steps back while its dial is dragged.
    pub rows: f64,
}

/// How wide the small text of dial `i` is.
pub fn rows_width(dials: &[Dial], i: usize, ink: &mut Ink) -> f64 {
    let lines: Vec<Vec<_>> = dials.iter().map(|d| d.hands.iter().map(|h| words(h)).collect()).collect();
    let size = row_size(&lines, ink);
    Columns::measured(&lines[i], size, ink).width()
}

/// One size for the small text of all dials, so that none stands out. When the longest row does not fit,
/// all take slightly smaller letters. Nothing is ever cut.
fn row_size(lines: &[Vec<[String; 3]>], ink: &mut Ink) -> f64 {
    let requested = (PLAIN * ink.style.factor()).min(15.5);
    let widest = lines.iter().map(|l| Columns::measured(l, requested, ink).width()).fold(1.0, f64::max);
    (requested * WORDS / widest).clamp(10.0, requested)
}

const GAP: f64 = 6.5;
/// How wide the small text of a dial may be.
const WORDS: f64 = 146.0;

/// Title, share and countdown.
fn words(hand: &Hand) -> [String; 3] {
    [hand.title.clone(), if hand.remaining.is_some() { hand.value.clone() } else { String::new() }, hand.caption.clone()]
}

/// The small text under a dial lines up in columns.
#[derive(Clone, Copy, PartialEq)]
struct Columns {
    widths: [f64; 3],
    size: f64,
}

impl Columns {
    fn measured(lines: &[[String; 3]], size: f64, ink: &mut Ink) -> Self {
        let mut widths = [0.0; 3];
        for (text, (width, font)) in lines.iter().flat_map(|l| l.iter().zip([0, 1, 2])).map(|(t, i)| (t, (i, FONTS[i]))) {
            if !text.is_empty() {
                widths[width] = f64::max(widths[width], ink.text(text, font, if width == 1 { value_size(text, size) } else { size }).ink.width as f64 / ink.scale);
            }
        }
        Self { widths, size }
    }

    fn width(&self) -> f64 {
        let [title, value, caption] = self.widths;
        title + if value > 0.0 { GAP + value } else { 0.0 } + if caption > 0.0 { GAP + caption } else { 0.0 }
    }
}

const FONTS: [Font; 3] = [Font::Strong, Font::Strong, Font::Text];

impl Pose {
    pub fn resting(dial: &Dial, place: Place) -> Self {
        Self {
            levels: dial.hands.iter().map(|h| h.remaining.unwrap_or(0.0)).collect(),
            presence: 1.0,
            lift: 0.0,
            glows: vec![Glow::default(); dial.hands.len()],
            place,
            rows: 1.0,
        }
    }
}

/// How one ring looks right now.
#[derive(Clone, PartialEq)]
struct Look {
    band: Band,
    /// How many marks are lit. Between two marks the leading one fades in, which keeps a moving ring smooth.
    lit: f64,
    low: bool,
    glow: Glow,
    plan_marker: Option<(f64,bool)>,
}

/// How far the light around a lit mark reaches, and how strong it is. Neighbors overlap.
const SHINE: (f64, f64) = (7.5, 0.22);

/// How much a dial grows under the pointer.
const LIFT: f64 = 0.03;

/// One ring around a point given in pixels. `zoom` is the size of a point, `gauge` how far it is a half dial.
#[allow(clippy::too_many_arguments)]
fn ring(canvas: &mut Canvas, palette: [[f64; 3]; 2], festival: Festival, look: &Look, (x, y): (f64, f64), zoom: f64, gauge: f64, strength: f64, dark_on_light: bool, shines: bool) {
    // On dark glass, unlit marks stay a breath of the provider's light; on bright wallpapers with dark ink,
    // use a soft muted dark tint so the ring track remains crisp instead of vanishing into white light.
    let (empty, clear) = if dark_on_light {
        (mix(shade(palette, false, 0.0), [0.16, 0.14, 0.22], 0.42), 0.22)
    } else {
        (mix(shade(palette, true, 0.0), WHITE, 0.35), 0.25)
    };
    let low_color = if dark_on_light { LOW_DARK } else { LOW };
    let glow = look.glow;
    // Lit marks throw a little of their light on the glass. Every other one is enough for an even band.
    if shines {
        for i in (0..look.lit.ceil() as usize).step_by(2) {
            let share = ((look.lit - i as f64) / 2.0).clamp(0.0, 1.0);
            let (inner, outer, left) = festival.gauge_mark(i, look.band, 0.0, glow.party_phase, gauge);
            if left < 0.01 { continue; }
            let color = if look.low { LOW } else { shade(palette, false, (i as f64 / (look.lit - 1.0).max(1.0)).min(1.0)) };
            let strength = if look.low { 0.6 } else { 1.0 } * SHINE.1 * share * strength * left;
            canvas.radiate((x + inner.0 * zoom, y + inner.1 * zoom), (x + outer.0 * zoom, y + outer.1 * zoom), SHINE.0 * zoom, color, strength);
        }
    }
    for i in 0..MARKS {
        let at = i as f64;
        let share = (look.lit - at).clamp(0.0, 1.0);
        let lead = if look.lit > 0.0 { (1.0 - (at - (look.lit - 1.0)).abs()).max(0.0) } else { 0.0 };
        let (inner, outer, left) = festival.gauge_mark(i, look.band, lead, glow.party_phase, gauge);
        if left < 0.01 {
            continue;
        }
        let light = glow.search_light(i);
        let (mut color, mut alpha) = (empty, clear + (1.0 - clear) * share);
        if share > 0.0 {
            let own = shade(palette, look.band == INNER, (at / (look.lit - 1.0).max(1.0)).min(1.0));
            color = if look.low { low_color } else { own };
            let party = festival.glow(i, glow.party_phase, glow.party);
            let bright = party.max(light).max(glow.flash).max(if look.low { glow.warning } else { 0.0 });
            color = mix(color, WHITE, bright.max(0.0) * 0.7);
        } else {
            alpha += 0.5 * light;
        }
        let point = |p: (f64, f64)| (x + p.0 * zoom, y + p.1 * zoom);
        canvas.stroke(point(inner), point(outer), (1.5 + if look.band == INNER { 0.7 } else { 0.9 } * share) * zoom, color, alpha * strength * left);
    }
    if let Some((reserve,pressure))=look.plan_marker {
        let target=(reserve*MARKS as f64/100.).round().clamp(0.,(MARKS-1) as f64) as usize;
        let mut best=None;
        'nearest: for step in 0..MARKS {
            for index in [target.checked_sub(step),target.checked_add(step).filter(|i|*i<MARKS)].into_iter().flatten() {
                let (inner,outer,visible)=festival.gauge_mark(index,look.band,0.,glow.party_phase,gauge);
                if visible>0.6 {best=Some((inner,outer));break 'nearest;}
            }
        }
        if let Some((inner,outer))=best {
            let (dx,dy)=(outer.0-inner.0,outer.1-inner.1);
            let length=dx.hypot(dy);
            if length>0. {
                let point=|d:f64|(x+(outer.0+dx/length*d)*zoom,y+(outer.1+dy/length*d)*zoom);
                // Clearly longer than the marks, set apart by a soft shade instead of an outline.
                canvas.stroke(point(-8.5),point(3.5),4.4*zoom,[0.03,0.05,0.12],0.30*strength);
                canvas.stroke(point(-8.5),point(3.5),3.2*zoom,[0.03,0.05,0.12],0.35*strength);
                canvas.stroke(point(-8.5),point(3.5),1.9*zoom,if pressure{[1.,0.32,0.29]}else{WHITE},strength);
            }
        }
    }
}

/// Collects text and marks, then lays them down with all their shadows beneath.
struct Pen<'a> {
    ink: &'a mut Ink,
    prints: Vec<(Rc<Print>, f64, f64, f64, [f64; 3])>,
    /// Text on the move goes between pixels, so it glides. At rest it is sharp.
    is_gliding: bool,
}

impl<'a> Pen<'a> {
    fn new(ink: &'a mut Ink) -> Self {
        Self { ink, prints: Vec::new(), is_gliding: false }
    }

    /// `y` is the middle; `align` is 0 for left, 0.5 for centered and 1 for right.
    fn put(&mut self, print: Rc<Print>, x: f64, y: f64, align: f64, alpha: f64) {
        let left = x * self.ink.scale - print.ink.width as f64 * align;
        let top = y * self.ink.scale - print.ink.height as f64 / 2.0;
        let (left, top) = if self.is_gliding { (left, top) } else { (left.round(), top.round()) };
        self.prints.push((print, left, top, alpha, WHITE));
    }

    /// Color what was written last.
    fn dye(&mut self, color: [f64; 3]) {
        if let Some(p) = self.prints.last_mut() { p.4 = self.ink.style.foreground(color); }
    }

    /// Tint a window label with its ring color while keeping strong contrast on both glass cards and bright wallpapers.
    fn dye_accent(&mut self, ring_color: [f64; 3], dark_on_light: bool) {
        if let Some(p) = self.prints.last_mut() {
            p.4 = if self.ink.style.color == 0 {
                mix(ring_color, WHITE, 0.35)
            } else if dark_on_light {
                mix(ring_color, self.ink.style.foreground(WHITE), 0.48)
            } else if self.ink.style.is_dark() {
                mix(ring_color, self.ink.style.foreground(WHITE), 0.35)
            } else {
                mix(ring_color, self.ink.style.foreground(WHITE), 0.55)
            };
        }
    }

    /// While sizes glide, whole pixels are close enough and save drawing each one anew.
    fn size(&self, points: f64) -> f64 {
        if self.is_gliding { whole(points, self.ink.scale) } else { points }
    }

    /// Returns the width. `y` is the middle of a capital.
    #[allow(clippy::too_many_arguments)]
    fn text(&mut self, text: &str, font: Font, size: f64, x: f64, y: f64, align: f64, alpha: f64, limit: f64) -> f64 {
        let print = self.ink.fitted(text, font, size, limit);
        self.stand(print, size, x, y, align, alpha)
    }

    /// A value beside words of the given size, on the same line.
    #[allow(clippy::too_many_arguments)]
    fn value(&mut self, text: &str, size: f64, x: f64, y: f64, align: f64, alpha: f64, limit: f64) -> f64 {
        let print = self.ink.fitted(text, Font::Strong, value_size(text, size), limit);
        self.stand(print, size, x, y, align, alpha)
    }

    /// All of a row stands on one line, whatever its size and script.
    fn stand(&mut self, print: Rc<Print>, size: f64, x: f64, y: f64, align: f64, alpha: f64) -> f64 {
        let scale = self.ink.scale;
        let width = print.ink.width as f64;
        let (left, line) = (x * scale - width * align, (y + CAPITAL * size / 2.0) * scale);
        let (left, line) = if self.is_gliding { (left, line) } else { (left.round(), line.round()) };
        let top = line - print.ink.base as f64;
        self.prints.push((print, left, top, alpha, self.ink.style.foreground(WHITE)));
        width / scale
    }

    fn logo(&mut self, id: &str, x: f64, y: f64, size: f64, alpha: f64) {
        let print = self.ink.logo(id, self.size(size));
        self.put(print, x, y, 0.5, alpha);
    }

    /// The large number of a dial. `y` is the middle of its line.
    fn figure(&mut self, value: &str, size: f64, x: f64, y: f64, alpha: f64, color: [f64; 3]) {
        let requested = self.size(size * self.ink.style.factor());
        let print = self.ink.fitted(value, Font::Number, requested, size * 2.42);
        self.put(print, x, y, 0.5, alpha);
        self.dye(color);
    }

    /// `corner` is where the canvas starts, in pixels.
    fn print(self, canvas: &mut Canvas, corner: (usize, usize)) {
        let (x, y) = (corner.0 as f64, corner.1 as f64);
        let drop = self.ink.scale.round();
        for (print, left, top, alpha, _) in self.prints.iter().filter(|p| p.3 > 0.004) {
            let room = print.room as f64;
            // Too soft to show a fraction of a pixel.
            let corner = ((left - x - room).round(), (top - y - room + drop).round());
            let is_dark = self.ink.style.is_dark();
            let shadow = if is_dark { WHITE } else { [0.0; 3] };
            let strength = if is_dark { 0.58 } else { 0.34 };
            canvas.mask(&print.shadow, corner, shadow, strength * alpha);
        }
        for (print, left, top, alpha, color) in self.prints.iter().filter(|p| p.3 > 0.004) {
            canvas.mask(&print.ink, (left - x, top - y), *color, *alpha);
        }
    }
}

/// Prefer the normal footer spacing and full label, but preserve all weekly reset
/// times before falling back to one. Localized dates can be wider in another time zone.
#[derive(Debug, PartialEq)]
struct AgendaFit {
    short_label: bool,
    count: usize,
    gap: f64,
    total: f64,
}
fn fit_agenda(labels: [f64; 2], items: &[f64], available: f64) -> Option<AgendaFit> {
    for count in (1..=items.len()).rev() {
        let item_width = items[..count].iter().sum::<f64>();
        for (label_index, label_width) in labels.into_iter().enumerate() {
            for &gap in if label_index == 0 { &[16.0, 12.0][..] } else { &[16.0, 12.0, 8.0, 6.0][..] } {
                let total = label_width + item_width + gap * count as f64;
                if total <= available {
                    return Some(AgendaFit { short_label: label_index == 1, count, gap, total });
                }
            }
        }
    }
    None
}

/// A part of the panel that is drawn on its own, and only again when it looks different.
#[derive(Clone, PartialEq)]
enum Part {
    Face { provider: String, palette: [[f64; 3]; 2], dark_on_light: bool, rings: Vec<Look>, festival: Festival, age: f64, place: Place, zoom: f64, number: String, low: bool, fit: f64, alpha: f64, empty: bool },
    Rows { palette: [[f64; 3]; 2], lines: Vec<[String; 3]>, columns: Columns, corner: (f64, f64), low: Vec<bool>, alpha: f64, focus: bool, paler: f64 },
    Dots { chosen: Layout, count: usize, x: f64, y: f64, alpha: f64 },
    ResetSchedule { label: String, items: Vec<String>, left: f64, across: f64, center: f64, total: f64, widths: Vec<f64>, gap: f64, item_size: f64, alpha: f64 },
    Detail { reading: Reading, updated: String, spin: f64, over: [f64; 2], open: f64, alpha: f64, bottom: f64 },
    Failure(String),
    Handle(f64),
    /// The bent line that says the card can be made larger here.
    Corner(f64),
}

/// The bare glass, and what was last drawn on it.
pub struct Sheet {
    glass: Canvas,
    lights: Vec<Light>,
    grows_up: bool,
    parts: Vec<(Area, Part)>,
    /// Dials were passing over each other last time.
    is_untidy: bool,
    /// The glass with the lights on it, kept once they stay the same from one frame to the next.
    lit: Option<Canvas>,
}

/// What a panel showed when it came to rest, without any of its pixels: Windows keeps those of the window itself.
pub struct Still {
    size: (usize, usize),
    lights: Vec<Light>,
    parts: Vec<(Area, Part)>,
}

impl Sheet {
    /// Glass of a new height. Only the rows near an edge differ from before, so the rest is kept.
    fn resized(old: Option<Sheet>, size: (f64, f64), grows_up: bool, scale: f64, backdrop: Option<&Backdrop>) -> Sheet {
        let (w, h) = pixel_size(size, scale);
        let mut fresh = Canvas::new(w, h);
        let mut missing = 0..h;
        if let Some(old) = old.filter(|o| o.glass.width == w && o.grows_up == grows_up).map(|o| o.glass) {
            let kept = old.height.min(h).saturating_sub(((MARGIN + SHEEN) * scale).ceil() as usize);
            if grows_up {
                fresh.pixels[(h - kept) * w..].copy_from_slice(&old.pixels[(old.height - kept) * w..]);
                missing = 0..h - kept;
            } else {
                fresh.pixels[..kept * w].copy_from_slice(&old.pixels[..kept * w]);
                missing = kept..h;
            }
        }
        glass(&mut fresh, missing, size, RADIUS, scale, grows_up, backdrop);
        Sheet { glass: fresh, lights: Vec::new(), grows_up, parts: Vec::new(), is_untidy: false, lit: None }
    }
}

impl Sheet {
    /// Let go of the pixels.
    pub fn rest(self) -> Option<Still> {
        (!self.is_untidy).then_some(Still { size: (self.glass.width, self.glass.height), lights: self.lights, parts: self.parts })
    }

    /// A piece of the glass with each provider's light on it.
    fn lit(&self, area: Area, scale: f64) -> Canvas {
        if let Some(lit) = &self.lit {
            return lit.piece(area);
        }
        let mut piece = self.glass.piece(area);
        let lights: Vec<Shine> = self.lights.iter().map(|light| Shine {
            at: (((MARGIN + light.x) * scale - area.left as f64) as f32, ((MARGIN + light.y) * scale - area.top as f64) as f32),
            reach: ((light.reach.0 * scale) as f32, (light.reach.1 * scale) as f32),
            color: light.color.map(|c| c as f32),
            strength: light.strength as f32,
        }).collect();
        piece.shine(&lights);
        piece
    }
}

/// A little of a provider's own light on the glass behind its dial. Glass over a grey window would be grey all over.
#[derive(Clone, PartialEq)]
struct Light {
    x: f64,
    y: f64,
    /// To the sides, and up and down.
    reach: (f64, f64),
    color: [f64; 3],
    strength: f64,
}

/// A rectangle with round corners, in points.
fn well((left, top, right, bottom): (f64, f64, f64, f64), radius: f64) -> Vec<(f64, f64)> {
    let corners = [(right - radius, top + radius), (right - radius, bottom - radius), (left + radius, bottom - radius), (left + radius, top + radius)];
    corners.iter().enumerate().flat_map(|(i, (x, y))| (0..=10).map(move |k| {
        let turn = (i as f64 + k as f64 / 10.0) * TAU / 4.0;
        (x + radius * turn.sin(), y - radius * turn.cos())
    })).collect()
}

/// The outline of a square with round corners. `half` is from its middle to its edge.
fn rounded((x, y): (f64, f64), half: f64, radius: f64) -> Vec<(f64, f64)> {
    let inner = half - radius;
    (0..36)
        .map(|i| {
            let turn = ((i / 9 * 90) as f64 + (i % 9) as f64 * 11.25).to_radians();
            let (sin, cos) = turn.sin_cos();
            let (right, down) = ([1.0, -1.0, -1.0, 1.0][i / 9], [1.0, 1.0, -1.0, -1.0][i / 9]);
            (x + inner * right + radius * cos, y + inner * down + radius * sin)
        })
        .collect()
}

/// Everything the panel shows at one moment.
pub struct Scene<'a> {
    pub rings_only: bool,
    pub ring_colors: &'a HashMap<String, usize>,
    pub readings: &'a [Reading],
    pub dials: &'a [Dial],
    /// One for each dial.
    pub poses: &'a [Pose],
    /// The glass, without its margin. Whole pixels, see `whole`.
    pub size: (f64, f64),
    /// How far down the dials' part reaches, and the layout it is in or on the way to.
    pub stage: f64,
    pub layout: Layout,
    /// Where the dials' part starts. A single dial stays in its corner when the card widens to the left.
    pub left: f64,
    /// How wide the dials' part is.
    pub across: f64,
    /// How wide the glass is, or will be, with a detail.
    pub open_width: f64,
    /// The dials are not where they will rest.
    pub is_loose: bool,
    /// The dial in your hand, drawn over the others.
    pub held: Option<usize>,
    /// How clearly the handle on the free edge shows.
    pub handle: f64,
    /// How clearly the free corner says that it can be pulled.
    pub corner: f64,
    /// The free edge is the upper one, and the free side the left one.
    pub grows_up: bool,
    pub from_right: bool,
    /// The provider whose detail shows as far as the height allows, and how clearly.
    pub detail: Option<usize>,
    pub clarity: f64,
    pub is_open: bool,
    /// The dial under the keyboard.
    pub focus: Option<usize>,
    pub updated: &'a str,
    pub failure: Option<&'a str>,
    pub is_clock: bool,
    /// What the rings wear today, and for how long already.
    pub festival: Option<Festival>,
    pub age: f64,
    /// The provider in whose light the whole card lies, also when it has no dial. The deep blue has none.
    pub lit: Option<&'a str>,
    /// The one before, and how far the light has gone over from there.
    pub before: Option<(&'a [(String, f64)], f64)>,
    /// How clearly the dots show, and what lies behind the two buttons of a detail.
    pub dots: f64,
    pub over: [f64; 2],
    /// How far the arrow of a refresh has turned.
    pub spin: f64,
}

pub const FAILURE: f64 = 28.0;
/// From one dot to the next.
const DOTS: f64 = 16.0;

/// Points that come out as whole pixels.
pub fn whole(points: f64, scale: f64) -> f64 {
    (points * scale).round() / scale
}

impl Scene<'_> {
    fn parts(&self, ink: &mut Ink) -> Vec<(Area, Part)> {
        let (width, height) = self.size;
        let scale = ink.scale;
        let pixels = |points: f64, limit: f64| ((MARGIN + points.clamp(0.0, limit)) * scale).round() as usize;
        let area = |left: f64, top: f64, right: f64, bottom: f64| Area {
            left: pixels(left, width),
            top: pixels(top, height),
            right: pixels(right, width),
            bottom: pixels(bottom, height),
        };
        let mut parts = Vec::new();
        let is_alone = self.dials.len() == 1;
        let mut dials: Vec<usize> = (0..self.dials.len()).collect();
        dials.sort_by_key(|i| self.held == Some(*i));
        let mut all_lines = vec![Vec::new(); self.dials.len()];
        for (lines, (dial, pose)) in all_lines.iter_mut().zip(self.dials.iter().zip(self.poses)) {
            for (hand, level) in dial.hands.iter().zip(&pose.levels) {
                let mut line = words(hand);
                if !self.is_still(hand, *level) {
                    line[1] = percent(*level);
                }
                lines.push(line);
            }
        }
        let row_size = row_size(&all_lines, ink);
        for index in dials {
            let (dial, pose) = (&self.dials[index], &self.poses[index]);
            let place = pose.place;
            let alpha = if dial.is_stale { 0.82 } else { 1.0 } * pose.presence;
            let outer = dial.hands.len() - 1;
            let (lines, mut rings, mut number) = (std::mem::take(&mut all_lines[index]), Vec::new(), String::new());
            for (i, (hand, level)) in dial.hands.iter().zip(&pose.levels).enumerate() {
                let target = hand.remaining.unwrap_or(0.0);
                // Whole marks at rest, parts of one on the way there.
                let marks = lit_marks(target, MARKS) as f64 + (level - target) * MARKS as f64 / 100.0;
                rings.push(Look {
                    band: if i == outer { OUTER } else { INNER },
                    lit: marks.clamp(0.0, MARKS as f64),
                    low: !self.is_clock && target <= 10.0,
                    glow: pose.glows[i],
                    plan_marker: if !self.is_clock && i==outer {hand.target_reserve.map(|v|(v,hand.plan_pressure))}else{None},
                });
                if i == dial.tightest() {
                    number = if self.is_still(hand, *level) { hand.value.clone() } else { percent(*level) };
                }
            }
            let low: Vec<bool> = rings.iter().zip(&dial.hands).map(|(r, h)| r.low && h.remaining.is_some()).collect();
            let zoom = place.scale * (1.0 + LIFT * pose.lift);
            let festival = self.festival.filter(|_| !self.is_clock && !self.rings_only).unwrap_or_default();
            let mut palette = ring_palette(&dial.provider, self.ring_colors.get(&dial.provider).copied().unwrap_or_default());
            // On glass of its own color a ring starts nearer its light end, or its first marks sink in.
            if self.lit == Some(&dial.provider) && !self.rings_only {
                palette[0] = mix(palette[0], palette[1], 0.45);
            }
            let dark_on_light = self.rings_only && ink.style.is_dark();
            // Straight on a bright wallpaper it is the deep color that stands out.
            if dark_on_light && palette == tints(&dial.provider) {
                palette = [light(&dial.provider), mix(light(&dial.provider), palette[1], 0.6)];
            }
            let face = Part::Face {
                palette,
                dark_on_light,
                provider: dial.provider.clone(),
                rings,
                festival,
                age: self.age.min(PLAY_TIME),
                place,
                zoom,
                number,
                low: low[dial.tightest()],
                // One size for every dial, whether or not it has a second ring. Three digits need more room.
                fit: if dial.hands[dial.tightest()].remaining.is_some_and(|r| r >= 99.5) { 0.82 } else { 1.0 },
                alpha,
                empty: dial.hands[0].remaining.is_none(),
            };
            let (left, top) = (place.x + place.rows_x, place.y + place.rows_y);
            let columns = Columns::measured(&lines, row_size, ink);
            let across = columns.width();
            // The small text is either below the dial or beside it.
            let is_dressed = festival.hangs.is_some() || festival.crown.is_some();
            let reach = if is_dressed { 76.0 } else { 60.0 } * zoom;
            let is_below = place.rows_x < 0.0;
            let bottom = if is_below && !self.is_loose && !is_dressed { (place.y + reach).min(top - 1.0) } else { place.y + reach };
            parts.push((area(place.x - reach, place.y - reach, place.x + reach, bottom), face));
            if self.rings_only { continue; }
            let focus = self.focus == Some(index);
            // In light of its own color, a title has to be paler to stand out.
            let paler = if self.lit == Some(&dial.provider) { 0.55 } else { 0.0 };
            let rows = area(left - 3.0, top - 1.0, left + across + 3.0, top + ROW * lines.len() as f64 + 5.0);
            parts.push((rows, Part::Rows { palette, lines, columns, corner: (left, top), low, alpha: alpha * pose.rows, focus, paler }));
        }

        let (x, y) = self.dots();
        let count = if is_alone { 2 } else { 3 };
        // The handle of the lower edge takes their place.
        let shown = self.dots * (1.0 - if self.grows_up { 0.0 } else { self.handle.min(1.0) });
        // The ordinary card gets a thin independent footer. Layout dots still take over on hover.
        let schedule_alpha = (1.0 - 2.0*self.dots.max(self.handle)).clamp(0.0,1.0);
        if !self.rings_only && !self.is_clock && self.held.is_none() && schedule_alpha > 0.004 && self.stage>=crate::layout::HEIGHT+14.0 {
            let mut items = crate::view::reset_schedule(self.readings.iter().filter(|r|self.dials.iter().any(|d|d.provider==r.id)));
            if !items.is_empty() {
                let measure = |ink: &mut Ink, text: &str,size:f64| (ink.text(text,Font::Text,size).ink.width as f64/scale).ceil();
                let labels = ["周额重置", "周重置"];
                let label_widths = labels.map(|label| measure(ink,label,11.0));
                // Localized dates include a weekday or a full date in some
                // zones. Measure the actual glyphs and keep each weekly reset
                // before choosing a more compact but still readable size.
                let mut best: Option<(AgendaFit, f64, Vec<f64>)> = None;
                for item_size in [12.0, 11.5, 11.0, 10.5, 10.0] {
                    let item_widths: Vec<_> = items.iter().map(|item|measure(ink,item,item_size)).collect();
                    if let Some(fit) = fit_agenda(label_widths, &item_widths, self.across - 2.0 * SIDE) {
                        let complete = fit.count == items.len();
                        if best.as_ref().is_none_or(|(old, _, _)| fit.count > old.count) {
                            best = Some((fit, item_size, item_widths));
                        }
                        if complete { break; }
                    }
                }
                if let Some((fit, item_size, item_widths)) = best {
                    let n = usize::from(fit.short_label);
                    let label = labels[n].to_owned();
                    items.truncate(fit.count);
                    let mut widths = vec![label_widths[n]];
                    widths.extend_from_slice(&item_widths[..fit.count]);
                    let center=self.stage-15.0;
                    parts.push((area(self.left+12.0,center-15.0,self.left+self.across-12.0,center+10.0),
                        Part::ResetSchedule {label,items,left:self.left,across:self.across,center,total:fit.total,widths,gap:fit.gap,item_size,alpha:schedule_alpha}));
                }
            }
        }
        if !self.rings_only && shown > 0.004 {
            parts.push((area(x - 24.0, y - 4.0, x + 24.0, y + 4.0), Part::Dots { chosen: self.layout, count, x, y, alpha: shown }));
        }
        let middle = width / 2.0;

        let bottom = height - if self.failure.is_some() { FAILURE } else { 0.0 };
        if let Some(reading) = self.detail.map(|i| &self.readings[i]).filter(|_| bottom > self.stage + 1.0) {
            let full = detail_height(reading, self.open_width);
            let open = ((bottom - self.stage) / full).min(1.0);
            let detail = Part::Detail {
                reading: reading.clone(),
                updated: self.updated.to_owned(),
                spin: self.spin,
                over: self.over,
                open,
                alpha: open * self.clarity,
                bottom: self.stage + full * open,
            };
            parts.push((area(8.0, self.stage, width - 8.0, bottom), detail));
        }
        if let Some(message) = self.failure {
            parts.push((area(8.0, height - FAILURE, width - 8.0, height - 6.0), Part::Failure(message.to_owned())));
        }
        if !self.rings_only && self.handle > 0.0 {
            let y = self.handle_at();
            parts.push((area(middle - 34.0, y - 2.5, middle + 34.0, y + 2.5), Part::Handle(self.handle)));
        }
        if !self.rings_only && self.corner > 0.0 {
            let (x, y) = (if self.from_right { 0.0 } else { width - 24.0 }, if self.grows_up { 0.0 } else { height - 24.0 });
            parts.push((area(x, y, x + 24.0, y + 24.0), Part::Corner(self.corner)));
        }
        parts
    }

    /// One light behind each dial. Unless it is deep, the glass lies in a wide pool of the light of one provider.
    fn lights(&self) -> Vec<Light> {
        if self.rings_only { return Vec::new(); }
        let shine = |(dial, pose): (&Dial, &Pose)| {
            let values = |provider: Option<&str>| match provider {
                Some(lit) => (80.0 + 75.0 * pose.place.scale, 0.46 * beside(lit, &dial.provider)),
                None => (72.0 + 84.0 * pose.place.scale, BEHIND * pose.presence),
            };
            let (mut reach, mut strength) = values(self.lit);
            if let Some((from, t)) = self.before {
                let (old_reach, old_strength) = from.iter().fold((0.0, 0.0), |(r, s), (provider, weight)| {
                    let (reach, strength) = values((!provider.is_empty()).then_some(provider.as_str()));
                    (r + reach * weight, s + strength * weight)
                });
                reach = old_reach + (reach - old_reach) * t;
                strength = old_strength + (strength - old_strength) * t;
            }
            Light {
                x: pose.place.x,
                y: pose.place.y,
                reach: (reach, reach * 1.1),
                color: light(&dial.provider),
                strength,
            }
        };
        let mut lights: Vec<Light> = self.dials.iter().zip(self.poses).map(shine).collect();
        let (width, height) = self.size;
        // Brightest under its dial, or on the right without one.
        let under = |provider: &str| {
            let x = lights.iter().zip(self.dials).find(|(_, d)| d.provider == provider).map_or(width * 0.83, |(l, _)| l.x);
            (x, light(provider))
        };
        // The unlit state is a real endpoint as well: no pool. Fade it in/out
        // without changing the saved glass tint or its wallpaper transmission.
        let mut pool_share = 0.0;
        let mut pool_x = 0.0;
        let mut pool_color = [0.0; 3];
        let mut add_pool = |provider: &str, weight: f64| {
            if provider.is_empty() || weight <= 0.0 { return; }
            let (x, color) = under(provider);
            pool_share += weight;
            pool_x += x * weight;
            for (total, c) in pool_color.iter_mut().zip(color) { *total += c * weight; }
        };
        let progress = if let Some((from, t)) = self.before {
            for (provider, weight) in from { add_pool(provider, weight * (1.0 - t)); }
            t
        } else { 1.0 };
        if let Some(provider) = self.lit { add_pool(provider, progress); }
        let pool = (pool_share > 0.0).then(|| (
            pool_x / pool_share, pool_color.map(|c| c / pool_share), POOL * pool_share,
        ));
        if let Some((x, color, strength)) = pool {
            lights.insert(0, Light {
                x: x * 0.5 + width * 0.25,
                // High enough to reach behind the dials of a closed card too.
                y: height * (1.0 - 0.037),
                reach: (width * 0.95, height + 70.0),
                strength,
                color,
            });
        }
        lights
    }

    /// The number is where it belongs, not on its way there.
    fn is_still(&self, hand: &Hand, level: f64) -> bool {
        self.is_clock || hand.remaining.is_none_or(|r| r == level)
    }

    /// The middle of the dots.
    fn dots(&self) -> (f64, f64) {
        (self.left + self.across / 2.0, self.stage - 7.0)
    }

    fn handle_at(&self) -> f64 {
        if self.grows_up { 3.5 } else { self.size.1 - 3.5 }
    }

    /// Nothing has changed since `still`.
    pub fn is_same(&self, ink: &mut Ink, still: &Still) -> bool {
        !self.is_loose && pixel_size(self.size, ink.scale) == still.size && self.lights() == still.lights && self.parts(ink) == still.parts
    }

    /// Bring `picture` up to date, drawing only what changed since last time. Returns the area touched.
    /// Without a sheet, everything is new: pass none when the picture, the backdrop or the scale is.
    pub fn paint(&self, ink: &mut Ink, backdrop: Option<&Backdrop>, sheet: &mut Option<Sheet>, picture: &mut [[u8; 4]]) -> Option<Area> {
        let scale = ink.scale;
        let (w, h) = pixel_size(self.size, scale);
        let mut touched = None;
        if sheet.as_ref().is_none_or(|s| (s.glass.width, s.glass.height) != (w, h)) {
            let fresh = if self.rings_only {
                Sheet { glass: Canvas::new(w, h), lights: Vec::new(), grows_up: self.grows_up,
                    parts: Vec::new(), is_untidy: true, lit: None }
            } else {
                Sheet::resized(sheet.take(), self.size, self.grows_up, scale, backdrop)
            };
            *sheet = Some(fresh);
        }
        let sheet = sheet.as_mut()?;
        let parts = self.parts(ink);
        let lights = self.lights();
        if sheet.lights != lights {
            (sheet.lights, sheet.is_untidy, sheet.lit) = (lights, true, None);
        }
        if self.is_loose {
            // Dials pass over each other, so everything goes down in order.
            let mut canvas = sheet.lit(sheet.glass.area(), scale);
            for (_, part) in &parts {
                self.draw(part, (0, 0), &mut canvas, ink);
            }
            picture.copy_from_slice(&canvas.pixels);
            sheet.is_untidy = true;
            return Some(sheet.glass.area());
        }
        if std::mem::take(&mut sheet.is_untidy) {
            picture.copy_from_slice(&sheet.lit(sheet.glass.area(), scale).pixels);
            sheet.parts.clear();
            touched = Some(sheet.glass.area());
        }

        // A part that went away leaves bare glass, and one that reaches into a new one's place is drawn there again.
        let gone = sheet.parts.iter().map(|p| p.0).filter(|area| !parts.iter().any(|(a, _)| a == area));
        let new = parts.iter().filter(|part| !sheet.parts.contains(part)).map(|p| p.0);
        let changed: Vec<_> = gone.chain(new).collect();
        if touched.is_none() && !changed.is_empty() && sheet.lit.is_none() {
            sheet.lit = Some(sheet.lit(sheet.glass.area(), scale));
        }
        for area in changed {
            let mut piece = sheet.lit(area, scale);
            for (_, part) in parts.iter().filter(|p| p.0.overlaps(area)) {
                self.draw(part, (area.left, area.top), &mut piece, ink);
            }
            piece.put_into(picture, w, area);
            touched = Some(touched.map_or(area, |t| t.around(area)));
        }
        sheet.parts = parts;
        touched
    }

    /// `corner` is where the piece starts, in pixels.
    fn draw(&self, part: &Part, corner: (usize, usize), piece: &mut Canvas, ink: &mut Ink) {
        let scale = ink.scale;
        let mut pen = Pen::new(ink);
        pen.is_gliding = self.is_loose;
        // Points from the glass' corner to pixels in the piece.
        let at = |x: f64, y: f64| ((MARGIN + x) * scale - corner.0 as f64, (MARGIN + y) * scale - corner.1 as f64);
        let dark_on_light = self.rings_only && pen.ink.style.is_dark();
        let chrome = if dark_on_light { pen.ink.style.foreground(WHITE) } else { WHITE };
        let low_text = pen.ink.style.low_text(dark_on_light);
        match part {
            Part::Face { provider, palette, dark_on_light, rings, festival, age, place, zoom, number, low, fit, alpha, empty } => {
                if self.rings_only {
                    // Win32 passes clicks through zero-alpha pixels. Keep the inside clickable
                    // without covering the desktop between or beyond the rings.
                    let (cx, cy) = at(place.x, place.y);
                    piece.hit_disk(cx, cy, 54.0 * zoom * scale);
                }
                for look in rings {
                    ring(piece, *palette, *festival, look, at(place.x, place.y), zoom * scale, place.gauge.clamp(0.0, 1.0), *alpha, *dark_on_light, !self.rings_only);
                }
                // Of two small dials, the upper one leaves its lowest place to the lower one's star.
                let room = ((place.scale - 0.56) * 8.0).clamp(0.0, 1.0);
                dress(piece, festival, at(place.x, place.y), zoom * scale, (place.gauge.clamp(0.0, 1.0), room), *age, *alpha);
                let (x, y) = (MARGIN + place.x, MARGIN + place.y);
                let fig_low = pen.ink.style.low_text(*dark_on_light);
                if self.rings_only {
                    pen.figure(number, 29.0 * fit * zoom, x, y, *alpha, if *low { fig_low } else { WHITE });
                } else {
                    pen.logo(provider, x, y + place.logo_y * zoom, place.logo_size * zoom, if *empty { 0.55 } else { 1.0 } * alpha);
                }
                if !self.rings_only && place.number_alpha > 0.004 {
                    pen.figure(number, 1.035 * place.number_size * fit * zoom, x, y + (place.number_y + 1.5) * zoom, alpha * place.number_alpha.min(1.0), if *low { fig_low } else { WHITE });
                }
            }
            Part::Rows { palette, lines, columns, corner: (left, top), low, alpha, focus, paler } => {
                let Columns { widths: [title_width, value_width, _], size } = columns;
                for (i, [title, value, caption]) in lines.iter().enumerate() {
                    let y = top + ROW * (i as f64 + 0.5);
                    let (left, y) = (MARGIN + left, MARGIN + y);
                    let right = left + title_width + if *value_width > 0.0 { GAP + value_width } else { 0.0 };
                    // The title is in its ring's color, so it says which ring this is.
                    pen.text(title, Font::Strong, *size, left, y, 0.0, *alpha, f64::MAX);
                    let is_inner = i + 1 < lines.len();
                    let accent = if dark_on_light {
                        shade(*palette, false, if is_inner { 0.35 } else { 0.0 })
                    } else {
                        mix(shade(*palette, is_inner, 0.7 / 0.75), WHITE, *paler)
                    };
                    pen.dye_accent(accent, dark_on_light);
                    pen.value(value, *size, right, y, 1.0, *alpha, f64::MAX);
                    if low[i] {
                        pen.dye(low_text);
                    }
                    pen.text(caption, Font::Text, *size, right + GAP, y, 0.0, 0.91 * alpha, f64::MAX);
                }
                if *focus {
                    let (y, x) = (top + ROW * lines.len() as f64 + 2.0, left + columns.width() / 2.0);
                    piece.stroke(at(x - 9.0, y), at(x + 9.0, y), 2.0 * scale, chrome, 0.9);
                }
            }
            Part::ResetSchedule {label,items,left,across,center,total,widths,gap,item_size,alpha} => {
                piece.stroke(at(left+SIDE,center-14.0),at(left+across-SIDE,center-14.0),0.6*scale,chrome,0.16*alpha);
                let x=left+(across-total)/2.0;
                pen.text(label,Font::Text,11.0,MARGIN+x,MARGIN+center,0.0,0.95*alpha,f64::MAX);
                pen.dye([0.90, 0.94, 1.0]);
                let mut start=x+widths[0]+gap;
                for (i,item) in items.iter().enumerate() {
                    if i>0 {
                        let sep=start-gap/2.0;
                        piece.stroke(at(sep,center-3.5),at(sep,center+3.5),0.8*scale,chrome,0.35*alpha);
                    }
                    pen.text(item,Font::Text,*item_size,MARGIN+start,MARGIN+center,0.0,0.94*alpha,f64::MAX);
                    pen.dye(chrome);
                    start+=widths[i+1]+gap;
                }
            }
            Part::Dots { chosen, count, x, y, alpha: shown } => {
                for (i, (layout, _)) in LAYOUTS.iter().take(*count).enumerate() {
                    let dot = at(x + (i as f64 - (*count as f64 - 1.0) / 2.0) * DOTS, *y);
                    let (size, alpha) = if layout == chosen { (5.8, 0.95) } else { (5.0, 0.35) };
                    piece.stroke(dot, dot, size * scale, chrome, alpha * shown);
                }
            }
            Part::Handle(alpha) => {
                let (x, y, half) = (self.size.0 / 2.0, self.handle_at(), 23.0 + 8.0 * alpha);
                piece.stroke(at(x - half, y), at(x + half, y), 3.0 * scale, chrome, 0.8 * alpha);
            }
            Part::Corner(alpha) => {
                let (right, down) = (!self.from_right, !self.grows_up);
                let middle = |is_far: bool, length: f64| if is_far { length - RADIUS } else { RADIUS };
                let from = match (right, down) {
                    (true, true) => 20f64,
                    (false, true) => 110.0,
                    (false, false) => 200.0,
                    (true, false) => 290.0,
                };
                let center = at(middle(right, self.size.0), middle(down, self.size.1));
                piece.arc(center, (RADIUS - 4.2) * scale, (from.to_radians(), (from + 50.0).to_radians()), 2.2 * scale, chrome, 0.8 * alpha);
            }
            Part::Detail { reading, updated, spin, over, open, alpha, bottom } => {
                self.detail(&mut pen, piece, corner, reading, updated, (*spin, *over), *open, *alpha, *bottom);
            }
            Part::Failure(message) => {
                let (x, y) = (MARGIN + self.size.0 / 2.0, MARGIN + self.size.1 - FAILURE + 10.0);
                pen.text(message, Font::Text, 12.5, x, y, 0.5, 1.0, self.size.0 - 2.0 * SIDE);
            }
        }
        pen.print(piece, corner);
    }

    #[allow(clippy::too_many_arguments)]
    fn detail(&self, pen: &mut Pen, piece: &mut Canvas, corner: (usize, usize), reading: &Reading, updated: &str, (spin, over): (f64, [f64; 2]), open: f64, alpha: f64, bottom: f64) {
        let width = self.size.0;
        let (left, right) = (MARGIN + SIDE, MARGIN + width - SIDE);
        // Rows appear as the glass reaches them.
        let alpha = |y: f64| alpha * ((MARGIN + bottom - y - 8.0) / 10.0).clamp(0.0, 1.0);
        let scale = pen.ink.scale;
        let at = |x: f64, y: f64| (x * scale - corner.0 as f64, y * scale - corner.1 as f64);
        // It comes down from just above its place.
        let stage = MARGIN + self.stage - 10.0 * (1.0 - open);
        let top = stage + 0.5;
        if !self.rings_only {
            // A darker well in the glass holds the detail, its corners in step with those of the card.
            let (low, high) = (MARGIN + bottom - WELL, top + 1.0);
            if low - high > 2.0 * (RADIUS - WELL) {
                let shape = well((MARGIN + WELL, high, MARGIN + width - WELL, low), RADIUS - WELL);
                let shape: Vec<_> = shape.into_iter().map(|(x, y)| at(x, y)).collect();
                piece.fill(&shape, [0.02, 0.03, 0.10], 0.20 * open * self.clarity);
            }
        }
        let y = stage + 1.0 + HEADER / 2.0;
        let factor = pen.ink.style.factor();
        let plain = PLAIN * factor;
        let title = pen.text(reading.name, Font::Strong, 16.0 * factor, left, y, 0.0, alpha(y), 155.0);
        pen.text(updated, Font::Text, 12.0 * factor, right - 56.0, y, 1.0, 0.83 * alpha(y), right - left - title - 64.0);
        let dark_on_light = self.rings_only && pen.ink.style.is_dark();
        let chrome = if dark_on_light { pen.ink.style.foreground(WHITE) } else { WHITE };
        let low_text = pen.ink.style.low_text(dark_on_light);
        let palette = ring_palette(&reading.id, self.ring_colors.get(&reading.id).copied().unwrap_or_default());
        for (x, shown) in [right - 37.0, right - 7.0].into_iter().zip(over) {
            if self.rings_only {
                let (cx, cy) = at(x, y);
                piece.hit_disk(cx, cy, 13.0 * scale);
            }
            if shown > 0.004 {
                let plate: Vec<_> = rounded((x, y), 13.0, 8.0).into_iter().map(|(x, y)| at(x, y)).collect();
                piece.fill(&plate, chrome, 0.16 * shown * alpha(y));
            }
        }
        // An arrow going round, open at the upper right.
        let (x, radius, clear) = (right - 37.0, 4.6, 0.92 * alpha(y));
        piece.arc(at(x, y + 0.4), radius * scale, (-0.05 + spin, 5.35 + spin), 1.5 * scale, chrome, clear);
        let (sin, cos) = spin.sin_cos();
        let turned = |across: f64, down: f64| at(x + across * cos - down * sin, y + 0.4 + across * sin + down * cos);
        let tip = radius * 0.72;
        piece.stroke(turned(tip, -tip), turned(tip + 0.1, -tip - 3.3), 1.5 * scale, chrome, clear);
        piece.stroke(turned(tip, -tip), turned(tip - 3.3, -tip - 0.1), 1.5 * scale, chrome, clear);
        for i in 0..3 {
            let dot = at(right - 12.5 + i as f64 * 5.5, y);
            piece.stroke(dot, dot, 2.6 * scale, chrome, 0.92 * alpha(y));
        }
        let first = stage + HEADER + LINE / 2.0;
        let is_wide = is_wide(self.open_width);
        // Values stand in one column at the end.
        let mut write = |lines: &mut dyn Iterator<Item = &Line>, left: f64, right: f64, first: f64| {
            let mut y = first;
            for line in lines {
                match line {
                    Line::Group(name) => {
                        pen.text(name, Font::Strong, plain, left, y, 0.0, alpha(y), right - left);
                    }
                    Line::Window { text: [name, share, reset], is_inner, is_low } => {
                        // Its name has the color of its ring.
                        let name = pen.text(name, Font::Strong, plain, left, y, 0.0, alpha(y), f64::MAX);
                        let accent = if dark_on_light {
                            shade(palette, false, if *is_inner { 0.35 } else { 0.0 })
                        } else {
                            shade(palette, *is_inner, 0.7 / 0.75)
                        };
                        pen.dye_accent(accent, dark_on_light);
                        let from = left + (name + 10.0).max(52.0);
                        let share_width = pen.value(share, plain, from, y, 0.0, alpha(y), 56.0);
                        if *is_low {
                            pen.dye(low_text);
                        }
                        let from = from + (share_width + 8.0).max(48.0);
                        let (x, align) = if is_wide { (from, 0.0) } else { (right, 1.0) };
                        pen.text(reset, Font::Text, plain, x, y, align, 0.86 * alpha(y), right - from);
                    }
                    Line::Pair(title, value) if value.is_empty() => {
                        pen.text(title, Font::Text, plain, left, y, 0.0, alpha(y), right - left);
                    }
                    Line::Pair(title, value) if is_wide => {
                        // Values stand in one column at the end. A value is the news, so a long name gives way.
                        let used = pen.value(value, plain, right, y, 1.0, alpha(y), (right - left) * 0.7) + 10.0;
                        pen.text(title, Font::Text, plain, left, y, 0.0, 0.82 * alpha(y), right - left - used);
                    }
                    Line::Pair(title, value) => {
                        let used = pen.value(value, plain, right, y, 1.0, alpha(y), (right - left) * 0.7) + 8.0;
                        pen.text(title, Font::Text, plain, left, y, 0.0, 0.9 * alpha(y), right - left - used);
                    }
                }
                y += LINE;
            }
        };
        if is_wide {
            let column = (right - left - COLUMNS) / 2.0;
            write(&mut reading.windows.iter(), left, left + column, first);
            write(&mut reading.notes.iter(), left + column + COLUMNS, right, first);
        } else {
            write(&mut reading.windows.iter().chain(&reading.notes), left, right, first);
        }
    }

    /// What lies at a point given in points from the canvas corner.
    pub fn hit(&self, x: f64, y: f64) -> Hit {
        let (x, y) = (x - MARGIN, y - MARGIN);
        let (width, height) = self.size;
        // The corner that is free to move makes the whole card larger.
        let across = if self.from_right { x } else { width - x };
        let down = if self.grows_up { y } else { height - y };
        if (-5.0..18.0).contains(&across) && (-5.0..18.0).contains(&down) {
            return Hit::Corner;
        }
        let count = if self.dials.len() > 1 { 3 } else { 2 };
        let dot = ((x - self.dots().0) / DOTS + count as f64 / 2.0).floor();
        if (self.stage - 16.0..self.stage).contains(&y) && (0.0..count as f64).contains(&dot) {
            return Hit::Dot(LAYOUTS[dot as usize].0);
        }
        let on_edge = (-5.0..8.0).contains(&down);
        if on_edge && self.layout != Layout::Hero && (RADIUS..width - RADIUS).contains(&x) {
            return Hit::Edge;
        }
        if !(0.0..width).contains(&x) || !(0.0..height).contains(&y) {
            return Hit::Outside;
        }
        let on_dial = |p: &Pose| (x - p.place.x).hypot(y - p.place.y) < 56.0 * p.place.scale;
        let on_words = |p: &Pose| {
            let (left, top) = (p.place.x + p.place.rows_x, p.place.y + p.place.rows_y);
            (left..left + WORDS).contains(&x) && (top..top + ROW * p.levels.len() as f64).contains(&y)
        };
        if let Some(i) = self.poses.iter().position(on_dial) {
            return Hit::Dial(i);
        }
        if let Some(i) = self.poses.iter().position(on_words) {
            return Hit::Words(i);
        }
        let in_header = self.is_open && (self.stage..self.stage + HEADER).contains(&y);
        if in_header && (width - SIDE - 51.0..width - SIDE - 23.0).contains(&x) {
            Hit::Refresh
        } else if in_header && x > width - SIDE - 23.0 {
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
    /// An index into the dials shown.
    Dial(usize),
    /// The small text of a dial.
    Words(usize),
    /// One of the dots that choose the layout.
    Dot(Layout),
    /// The edge that can be pulled.
    Edge,
    /// The corner that makes everything larger.
    Corner,
    Refresh,
    More,
}

pub fn pixel_size((width, height): (f64, f64), scale: f64) -> (usize, usize) {
    let pixels = |points: f64| ((points + 2.0 * MARGIN) * scale).round() as usize;
    (pixels(width), pixels(height))
}

pub const CAPSULE: f64 = 34.0;
/// Room for the small ring at one end.
const NUB: f64 = 34.0;

pub fn capsule_width(text: &str, ink: &mut Ink) -> f64 {
    NUB + ink.text(text, Font::Strong, 12.5).ink.width as f64 / ink.scale + 14.0
}

/// The tray icon grown into one line that says why an allowance changed.
/// `right` puts the ring at the right end; `clarity` is that of the words.
pub fn capsule(text: &str, lowest: Option<f64>, width: f64, right: bool, clarity: f64, ink: &mut Ink, backdrop: Option<&Backdrop>) -> Canvas {
    let scale = ink.scale;
    let size = (whole(width, scale), whole(CAPSULE, scale));
    let (w, h) = pixel_size(size, scale);
    let mut canvas = Canvas::new(w, h);
    glass(&mut canvas, 0..h, size, size.1 / 2.0, scale, false, backdrop);
    let y = MARGIN + size.1 / 2.0;
    let end = if right { MARGIN + size.0 - NUB / 2.0 } else { MARGIN + NUB / 2.0 };
    marks(&mut canvas, (end * scale, y * scale), 18.0 * scale, 20, lowest, WHITE);
    if clarity > 0.0 {
        let bare = canvas.clone();
        let outline = Outline::new(size, size.1 / 2.0);
        let mut pen = Pen::new(ink);
        let (x, align) = if right { (MARGIN + size.0 - NUB, 1.0) } else { (MARGIN + NUB, 0.0) };
        pen.text(text, Font::Strong, 12.5, x, y, align, clarity, f64::MAX);
        pen.print(&mut canvas, (0, 0));
        // While the glass is still growing, the words end where it does.
        for (i, (p, bare)) in canvas.pixels.iter_mut().zip(&bare.pixels).enumerate() {
            let at = |i: usize| (i as f64 + 0.5) / scale - MARGIN;
            let keep = ((outline.at(at(i % w), at(i / w)).0 - 2.0) / 6.0).clamp(0.0, 1.0);
            if keep < 1.0 {
                *p = std::array::from_fn(|c| (p[c] as f64 * keep + bare[c] as f64 * (1.0 - keep) + 0.5) as u8);
            }
        }
    }
    canvas
}

/// A small ring that follows whichever provider has the least left.
pub fn tray(size: usize, lowest: Option<f64>, light_taskbar: bool) -> Canvas {
    let mut canvas = Canvas::new(size, size);
    let s = size as f64;
    // Small icons have no room for more.
    let count = if size < 24 { 12 } else { 20 };
    marks(&mut canvas, (s / 2.0, s / 2.0), s, count, lowest, if light_taskbar { [0.1; 3] } else { WHITE });
    canvas
}

fn marks(canvas: &mut Canvas, (x, y): (f64, f64), size: f64, count: usize, lowest: Option<f64>, ink: [f64; 3]) {
    let lit = lit_marks(lowest.unwrap_or(0.0), count);
    let color = if lowest.is_some_and(|v| v <= 10.0) { [1.0, 0.29, 0.31] } else { ink };
    for i in 0..count {
        let (sin, cos) = (i as f64 / count as f64 * std::f64::consts::TAU).sin_cos();
        let at = |r: f64| (x + sin * r * size, y - cos * r * size);
        let on = i < lit;
        let width = size * if count == 12 { 0.095 } else { 0.067 };
        canvas.stroke(at(0.27), at(0.45), width, if on { color } else { ink }, if on { 1.0 } else { 0.35 });
    }
}

// ---- What is new ----

/// How wide the sheet about versions is, and how far its text stays from the edge.
pub const LETTER: f64 = 400.0;
const INSET: f64 = 26.0;
const BUTTON: f64 = 38.0;
/// Where the middle of the ring is, and how far it reaches.
const SEAL: (f64, f64) = (LETTER / 2.0, 82.0);
const SEAL_REACH: f64 = 46.0;
const SEAL_MARKS: usize = 48;
/// The notes lie in a field of their own, this far from its edge.
const FIELD: f64 = 16.0;
const FIELD_RADIUS: f64 = 18.0;

/// What the ring at the top of the sheet says.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Seal {
    /// Looking or fetching: a light runs around.
    Busy,
    /// Nothing newer.
    Done,
    /// A newer version.
    New,
    /// What changed.
    Notes,
    Problem,
}

impl Seal {
    /// How long it takes until nothing moves any more, in seconds.
    pub const SETTLES: f64 = 1.05;

    pub fn is_moving(self, age: f64) -> bool {
        self == Seal::Busy || age < Self::SETTLES
    }

    /// Once around from the top: the lights of the dials, running into each other.
    fn color(turn: f64) -> [f64; 3] {
        const LIGHTS: [[f64; 3]; 5] = [[0.36, 0.80, 1.0], [0.50, 0.58, 1.0], [0.82, 0.50, 1.0], [1.0, 0.58, 0.48], [0.36, 0.80, 1.0]];
        let at = turn.rem_euclid(1.0) * 4.0;
        mix(LIGHTS[at as usize], LIGHTS[at as usize + 1], at.fract())
    }

    /// `age` counts from when it came up. A negative one shows it at rest.
    pub fn draw(self, canvas: &mut Canvas, scale: f64, age: f64) {
        let age = if age < 0.0 { if self == Seal::Busy { 0.3 } else { Self::SETTLES } } else { age };
        let (x, y) = ((MARGIN + SEAL.0) * scale, (MARGIN + SEAL.1) * scale);
        let lit = |i: usize| -> f64 {
            let at = i as f64 / SEAL_MARKS as f64;
            match self {
                Seal::Busy => {
                    let behind = (age / 1.15 - at).rem_euclid(1.0);
                    // The light comes up softly instead of being there at once.
                    (1.0 - behind / 0.62).max(0.0).powf(1.5) * (age / 0.25).min(1.0)
                }
                _ => ((age - at * 0.55) / 0.14).clamp(0.0, 1.0),
            }
        };
        // A mark leaps a little as it lights up.
        let leap = |i: usize| if self == Seal::Busy { lit(i) * 0.9 } else { let t = lit(i); 4.0 * t * (1.0 - t) * 1.6 };
        let color = |i: usize| match self {
            Seal::Problem => mix([1.0, 0.56, 0.34], [1.0, 0.80, 0.50], i as f64 / SEAL_MARKS as f64),
            _ => Self::color(i as f64 / SEAL_MARKS as f64),
        };
        let point = |i: usize, r: f64| {
            let (sin, cos) = (i as f64 / SEAL_MARKS as f64 * std::f64::consts::TAU).sin_cos();
            (x + sin * r * scale, y - cos * r * scale)
        };
        for i in (0..SEAL_MARKS).step_by(2) {
            canvas.radiate(point(i, 35.0), point(i, 43.0), 15.0 * scale, color(i), 0.17 * lit(i));
        }
        for i in 0..SEAL_MARKS {
            let (on, more) = (lit(i), leap(i));
            let (from, to) = (point(i, 34.5 - more), point(i, SEAL_REACH - 1.5 + more));
            canvas.stroke(from, to, 2.6 * scale, WHITE, 0.17 * (1.0 - on));
            canvas.stroke(from, to, (2.6 + 0.3 * more.min(1.0)) * scale, mix(color(i), WHITE, 0.06 + 0.2 * more.min(1.0)), on);
        }
        // The sign in the middle is written rather than shown.
        let written = curve(((age - 0.38) / 0.5).clamp(0.0, 1.0));
        let at = |(px, py): (f64, f64)| (x + 1.15 * px * scale, y + 1.15 * py * scale);
        let mut write = |path: &[(f64, f64)], share: f64| {
            let part = part_of(path, share);
            if part.len() > 1 {
                let part: Vec<_> = part.into_iter().map(at).collect();
                for pair in part.windows(2) { canvas.radiate(pair[0], pair[1], 9.0 * scale, WHITE, 0.08); }
                canvas.trace(&[part], 4.7 * scale, WHITE, 1.0);
            }
        };
        match self {
            Seal::Busy => {}
            Seal::Done => write(&[(-11.0, 0.8), (-3.4, 8.4), (11.4, -7.6)], written),
            Seal::New => {
                write(&[(0.0, 11.0), (0.0, -10.5)], (written * 1.5).min(1.0));
                let head = ((written - 0.5) * 2.0).max(0.0);
                write(&[(0.0, -10.5), (-8.8, -1.7)], head);
                write(&[(0.0, -10.5), (8.8, -1.7)], head);
            }
            Seal::Notes => {
                for (i, (y, half)) in [(-8.0, 10.5), (0.0, 10.5), (8.0, 10.5)].into_iter().enumerate() {
                    let share = ((written - i as f64 * 0.2) / 0.6).clamp(0.0, 1.0);
                    write(&[(-half, y), (if i == 2 { 2.5 } else { half }, y)], share);
                }
            }
            Seal::Problem => {
                write(&[(0.0, -11.5), (0.0, 2.5)], (written * 1.4).min(1.0));
                if written > 0.75 { canvas.stroke(at((0.0, 10.2)), at((0.0, 10.25)), 5.6 * scale, WHITE, (written - 0.75) * 4.0); }
            }
        }
    }
}

/// The first part of a line, by its length.
fn part_of(path: &[(f64, f64)], share: f64) -> Vec<(f64, f64)> {
    let length = |a: (f64, f64), b: (f64, f64)| (b.0 - a.0).hypot(b.1 - a.1);
    let mut left = share * path.windows(2).map(|p| length(p[0], p[1])).sum::<f64>();
    if left <= 0.0 { return Vec::new(); }
    let mut part = vec![path[0]];
    for pair in path.windows(2) {
        let whole = length(pair[0], pair[1]);
        let t = (left / whole).min(1.0);
        part.push((pair[0].0 + (pair[1].0 - pair[0].0) * t, pair[0].1 + (pair[1].1 - pair[0].1) * t));
        left -= whole;
        if left <= 0.0 { break; }
    }
    part
}

/// What a sheet says, before it is set.
pub struct Words<'a> {
    pub seal: Seal,
    pub title: &'a str,
    pub subtitle: &'a str,
    /// Above the notes, if anything.
    pub caption: &'a str,
    /// A title and what there is to say about it. Either may be empty.
    pub items: &'a [(String, String)],
}

/// The ring, a title, what changed, and buttons. Everything has its place before anything is drawn.
pub struct Letter {
    pub height: f64,
    pub seal: Seal,
    title: String,
    subtitle: String,
    caption: String,
    /// Text, font, size, height of its middle and how clear it is. Heights count from the sheet's upper edge.
    lines: Vec<(String, Font, f64, f64, f64)>,
    /// Where an item starts: its first line's middle.
    marks: Vec<f64>,
    /// A line on its own stands in the middle, without a field around it.
    is_plain: bool,
    field: (f64, f64),
    /// Name, left edge and width.
    buttons: Vec<(String, f64, f64)>,
    /// All wrapped notes are retained; only their viewport is scrolled.
    scroll: f64,
    scroll_max: f64,
}

impl Letter {
    /// The ring and the buttons stay in sight while long notes scroll.
    pub fn new(words: &Words, names: Vec<String>, limit: f64, ink: &mut Ink) -> Self {
        let across = LETTER - 2.0 * INSET;
        let is_plain = words.items.iter().all(|i| i.0.is_empty());
        // Titles alone are set closer together than titles with something to say.
        let is_brief = !is_plain && words.items.iter().all(|i| i.1.is_empty());
        let (mut lines, mut marks) = (Vec::new(), Vec::new());
        let head = SEAL.1 + SEAL_REACH + 62.0;
        let top = if words.items.is_empty() { head } else if is_plain { head + 8.0 } else { head + 20.0 };
        let mut y = top + if is_plain { 0.0 } else { FIELD };
        if !words.caption.is_empty() && !is_plain { y += 24.0; }
        for (i, (head, body)) in words.items.iter().enumerate() {
            if i > 0 { y += if is_brief { 7.0 } else { 14.0 }; }
            if !is_plain { marks.push(y + 11.0); }
            let room = if is_plain { across } else { across - 2.0 * FIELD - 16.0 };
            for (text, font, size, step, alpha) in [(head, Font::Strong, 14.5, 22.0, 1.0), (body, Font::Text, 13.5, 21.5, 0.80)] {
                if text.is_empty() { continue; }
                for line in wrapped(text, font, size, room, ink) {
                    lines.push((line, font, size, y + step / 2.0, alpha));
                    y += step;
                }
            }
        }
        let end = y + if is_plain { 0.0 } else { FIELD };
        let below = if names.is_empty() { 26.0 } else { 22.0 + BUTTON + 24.0 };
        let natural = end + below;
        // The caller fits the sheet to the monitor, so this minimum never forces it offscreen.
        let height = natural.min(limit.max(360.0));
        let bottom = height - below;
        let scroll_max = (end - bottom).max(0.0);
        // All are equally wide.
        let count = names.len().max(1) as f64;
        let width = (across - (count - 1.0) * 10.0) / count;
        let buttons = names.into_iter().enumerate().map(|(i, name)| (name, INSET + i as f64 * (width + 10.0), width)).collect();
        Self {
            height, seal: words.seal, title: words.title.to_owned(), subtitle: words.subtitle.to_owned(), caption: words.caption.to_owned(),
            lines, marks, is_plain, field: (top, bottom), buttons, scroll: 0.0, scroll_max,
        }
    }

    /// Move through the complete notes in points, without recreating the sheet.
    pub fn scroll(&mut self, points: f64) -> bool {
        let next = (self.scroll + points).clamp(0.0, self.scroll_max);
        let changed = next != self.scroll;
        self.scroll = next;
        changed
    }

    /// The last button is the one most people want, unless all there is to do is wait.
    fn is_main(&self, index: usize) -> bool {
        index + 1 == self.buttons.len() && self.seal != Seal::Busy
    }

    fn button_y(&self, height: f64) -> f64 {
        height - 24.0 - BUTTON / 2.0
    }

    /// The button at a point given in points from the canvas corner.
    pub fn hit(&self, x: f64, y: f64) -> Option<usize> {
        let (x, y) = (x - MARGIN, y - MARGIN);
        let is_row = (y - self.button_y(self.height)).abs() <= BUTTON / 2.0;
        self.buttons.iter().position(|(_, left, width)| is_row && (*left..left + width).contains(&x))
    }

    /// Everything but the ring, which moves on its own. `height` is what the sheet has on its way to its own height,
    /// and `shown` how much of the words has come up.
    pub fn draw(&self, hovered: Option<usize>, height: f64, shown: f64, ink: &mut Ink, backdrop: Option<&Backdrop>) -> Canvas {
        let scale = ink.scale;
        let size = (whole(LETTER, scale), whole(height, scale));
        let (w, h) = pixel_size(size, scale);
        let mut canvas = Canvas::new(w, h);
        glass(&mut canvas, 0..h, size, RADIUS, scale, false, backdrop);
        // The ring's light falls on the glass around it.
        let spot = |x: f64, y: f64, reach: (f64, f64), color: [f64; 3], strength: f64| Shine {
            at: (((MARGIN + x) * scale) as f32, ((MARGIN + y) * scale) as f32), reach: ((reach.0 * scale) as f32, (reach.1 * scale) as f32),
            color: color.map(|c| c as f32), strength: strength as f32,
        };
        let warm = self.seal == Seal::Problem;
        canvas.shine(&[
            spot(SEAL.0 + 70.0, SEAL.1 - 18.0, (230.0, 190.0), if warm { [1.0, 0.50, 0.30] } else { [0.36, 0.62, 1.0] }, 0.34),
            spot(SEAL.0 - 80.0, SEAL.1 - 8.0, (230.0, 190.0), if warm { [0.90, 0.36, 0.50] } else { [0.72, 0.40, 1.0] }, 0.34),
        ]);
        let inner = (MARGIN * scale, scale);
        let (top, bottom) = (self.field.0, self.field.1 + height - self.height);
        let has_field = !self.is_plain && bottom - top > 2.0 * FIELD_RADIUS;
        if has_field {
            let area = (INSET, top, LETTER - INSET, bottom);
            canvas.plate(inner, area, FIELD_RADIUS, WHITE, (0.085 * shown, 0.055 * shown));
            canvas.ridge(inner, area, FIELD_RADIUS, 0.16 * shown);
        }
        let y = self.button_y(height);
        for (i, (_, left, width)) in self.buttons.iter().enumerate() {
            let area = (*left, y - BUTTON / 2.0, left + width, y + BUTTON / 2.0);
            let (is_main, is_over) = (self.is_main(i), hovered == Some(i));
            let alpha = match (is_main, is_over) { (true, true) => (1.0, 1.0), (true, false) => (0.95, 0.88), (false, true) => (0.27, 0.21), _ => (0.17, 0.12) };
            canvas.plate(inner, area, BUTTON / 2.0, WHITE, (alpha.0 * shown, alpha.1 * shown));
            if !is_main { canvas.ridge(inner, area, BUTTON / 2.0, 0.24 * shown); }
        }
        let mut pen = Pen::new(ink);
        let rise = 6.0 * (1.0 - shown);
        let middle = MARGIN + LETTER / 2.0;
        pen.text(&self.title, Font::Strong, 21.0, middle, MARGIN + SEAL.1 + SEAL_REACH + 26.0 + rise, 0.5, shown, LETTER - 2.0 * INSET);
        pen.text(&self.subtitle, Font::Text, 13.5, middle, MARGIN + SEAL.1 + SEAL_REACH + 52.0 + rise, 0.5, 0.74 * shown, LETTER - 2.0 * INSET);
        // Notes fade out toward an edge that has more behind it.
        let sight = |y: f64| {
            if self.scroll_max <= 0.0 { return if y < bottom + 4.0 { 1.0 } else { 0.0 }; }
            let near = |room: f64, more: f64| ((room - 8.0) / 16.0).clamp(0.0, 1.0).max(if more <= 0.5 && room > 8.0 { 1.0 } else { 0.0 });
            near(y - top, self.scroll) * near(bottom - y, self.scroll_max - self.scroll)
        };
        if has_field && !self.caption.is_empty() {
            let y = top + FIELD + 8.0 - self.scroll;
            pen.text(&self.caption, Font::Strong, 12.0, MARGIN + INSET + FIELD, MARGIN + y + rise, 0.0, 0.62 * shown * sight(y), 300.0);
        }
        for (text, font, size, y, alpha) in &self.lines {
            let y = y - self.scroll;
            let clear = alpha * shown * sight(y);
            if clear <= 0.0 { continue; }
            if self.is_plain {
                pen.text(text, *font, *size, middle, MARGIN + y + rise, 0.5, clear, LETTER - 2.0 * INSET);
            } else {
                pen.text(text, *font, *size, MARGIN + INSET + FIELD + 16.0, MARGIN + y + rise, 0.0, clear, LETTER - 2.0 * INSET);
            }
        }
        for (i, (name, left, width)) in self.buttons.iter().enumerate() {
            if self.is_main(i) {
                // Dark on white, and so without the shadow that white letters have.
                let print = pen.ink.text(name, Font::Strong, 14.0);
                let (x, line) = ((MARGIN + left + width / 2.0) * scale - print.ink.width as f64 / 2.0, (MARGIN + y + CAPITAL * 14.0 / 2.0) * scale);
                canvas.mask(&print.ink, (x.round(), line.round() - print.ink.base as f64), [0.13, 0.17, 0.52], shown);
                continue;
            }
            pen.text(name, Font::Strong, 14.0, MARGIN + left + width / 2.0, MARGIN + y, 0.5, shown, width - 16.0);
        }
        pen.print(&mut canvas, (0, 0));
        // Each item starts with one of the ring's marks.
        let count = self.marks.len().max(2) as f64 - 1.0;
        for (i, y) in self.marks.iter().enumerate() {
            let y = y - self.scroll;
            let at = |down: f64| ((MARGIN + INSET + FIELD + 3.0) * scale, (MARGIN + y + down + rise) * scale);
            let (color, clear) = (Seal::color(i as f64 / count * 0.68), shown * sight(y));
            if clear <= 0.0 { continue; }
            canvas.radiate(at(-4.5), at(4.5), 8.0 * scale, color, 0.22 * clear);
            canvas.stroke(at(-4.5), at(4.5), 2.8 * scale, mix(color, WHITE, 0.12), clear);
        }
        canvas
    }
}

/// Break text into lines. Chinese breaks anywhere except before a closing mark, other words stay whole.
fn wrapped(text: &str, font: Font, size: f64, limit: f64, ink: &mut Ink) -> Vec<String> {
    let mut pieces: Vec<String> = Vec::new();
    for c in text.chars() {
        let sticks = match pieces.last().and_then(|p| p.chars().last()) {
            Some(last) => "，。、；：！？）」”%".contains(c) || "（「“".contains(last) || (c.is_ascii_graphic() && last.is_ascii_graphic()),
            None => false,
        };
        match pieces.last_mut() {
            Some(piece) if sticks => piece.push(c),
            _ => pieces.push(c.into()),
        }
    }
    let mut width = |text: &str| ink.fonts.draw(&runs(text, font), size * ink.scale).width as f64 / ink.scale;
    let (mut lines, mut line, mut used) = (Vec::new(), String::new(), 0.0);
    for piece in pieces {
        let wide = width(&piece);
        if used + wide > limit && !line.is_empty() {
            lines.push(std::mem::take(&mut line).trim_end().to_owned());
            used = 0.0;
        }
        if wide > limit {
            // An exceptionally long URL or code identifier is still readable.
            for ch in piece.chars() {
                let mut bytes = [0; 4];
                let part = ch.encode_utf8(&mut bytes);
                let n = width(part);
                if used + n > limit && !line.is_empty() {
                    lines.push(std::mem::take(&mut line));
                    used = 0.0;
                }
                line.push(ch);
                used += n;
            }
        } else if !(line.is_empty() && piece == " ") {
            line.push_str(&piece);
            used += wide;
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

#[cfg(test)]
mod letter_tests {
    use super::*;

    struct TestFont;
    impl Type for TestFont {
        fn draw(&mut self, line: &[Run], pixels: f64) -> Mask {
            let width = line.iter().map(|r| r.text.chars().count() as f64 * pixels * r.size).sum::<f64>().ceil().max(1.0) as usize;
            let height = pixels.ceil().max(1.0) as usize;
            Mask { width, height, base: height / 2, data: vec![0; width * height] }
        }
    }

    #[test]
    fn long_notes_keep_every_line_and_can_scroll_to_both_ends() {
        let mut ink = Ink::new(TestFont, 1.0);
        let items: Vec<_> = (0..35).map(|i| (format!("第{i}项"), "正文".repeat(40))).collect();
        let mut letter = Letter::new(&Words { seal: Seal::Notes, title: "更新日志", subtitle: "版本", caption: "", items: &items }, vec!["好".into()], 420.0, &mut ink);
        assert_eq!(letter.height, 420.0);
        assert!(letter.scroll_max > 0.0);
        assert!(letter.lines.iter().any(|line| line.0 == "第34项"));
        let last = letter.lines.last().unwrap().3;
        assert!(letter.scroll(f64::MAX));
        // The last line is clear of the field's lower edge.
        assert!(last - letter.scroll < letter.field.1 - FIELD);
        assert!(!letter.scroll(72.0));
        assert!(letter.scroll(-f64::MAX));
        assert_eq!(letter.scroll, 0.0);
        assert!(!letter.scroll(-72.0));
        let token = "x".repeat(150);
        assert_eq!(wrapped(&token, Font::Text, 14.0, 420.0, &mut ink).concat(), token);
    }
}

// ---- Provider marks ----

fn logo(id: &str, pixels: f64) -> Mask {
    let path = match id {
        "codex" => include_str!("../icons/codex.path"),
        "claude" => include_str!("../icons/claude.path"),
        "antigravity" => include_str!("../icons/antigravity.path"),
        "gemini" => "M12 0 C13 7 17 11 24 12 C17 13 13 17 12 24 C11 17 7 13 0 12 C7 11 11 7 12 0 Z",
        _ => "",
    };
    // Centered in whole pixels, with room for the fraction.
    let size = (pixels / 2.0).ceil() as usize * 2;
    let shift = (size as f64 - pixels) / 2.0;
    let shapes: Vec<Vec<Point>> = outline(path)
        .into_iter()
        .map(|shape| shape.into_iter().map(|(x, y)| (x * pixels / 24.0 + shift, y * pixels / 24.0 + shift)).collect())
        .collect();
    fill(&shapes, size)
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
fn fill(shapes: &[Vec<Point>], size: usize) -> Mask {
    const ROWS: usize = 4;
    let mut cover = vec![0.0f32; size * size];
    let mut crossings: Vec<f64> = Vec::new();
    for row in 0..size * ROWS {
        let y = (row as f64 + 0.5) / ROWS as f64;
        crossings.clear();
        for shape in shapes {
            for (i, a) in shape.iter().enumerate() {
                let b = shape[(i + 1) % shape.len()];
                if (a.1 <= y) != (b.1 <= y) {
                    crossings.push(a.0 + (b.0 - a.0) * (y - a.1) / (b.1 - a.1));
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
    Mask { width: size, height: size, base: 0, data: cover.iter().map(|c| (c.min(1.0) * 255.0 + 0.5) as u8).collect() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dial_colors_preserve_defaults_and_distinguish_inner_and_outer() {
        for id in ["codex", "claude", "gemini", "antigravity"] {
            assert_eq!(ring_palette(id, 0), tints(id));
            assert_eq!(ring_palette(id, usize::MAX), tints(id));
            for index in 1..RING_COLORS.len() {
                let palette = ring_palette(id, index);
                assert_ne!(shade(palette, false, 0.0), shade(palette, true, 0.0));
            }
        }
    }

    #[test]
    fn default_provider_colors_match_mac_without_changing_saved_custom_palettes() {
        assert_eq!(tints("codex"), [[0.42, 0.76, 1.0], [0.68, 0.96, 1.0]]);
        assert_eq!(tints("claude"), [[1.0, 0.45, 0.24], [1.0, 0.79, 0.56]]);
        assert_eq!(tints("antigravity"), [[0.70, 0.50, 1.0], [0.93, 0.80, 1.0]]);
        // The light behind a dial is always deeper than the marks on it.
        for id in ["codex", "claude", "antigravity", "gemini"] {
            assert!(light(id).iter().sum::<f64>() + 0.15 < tints(id)[0].iter().sum::<f64>(), "{id}");
        }
        // This is an explicitly selected Windows palette, not the default on the Mac.
        assert_eq!(ring_palette("codex", 11)[0], [0.0, 103.0 / 255.0, 192.0 / 255.0]);
    }

    #[test]
    fn deep_glass_uses_mac_blue_and_keeps_three_distinct_transmission_levels() {
        let regular = Tinge { clear: 1, mood: Mood::Deep };
        assert_eq!(regular.at(0.0, 180.0, false), (quotaglass_glass::DEEP_TOP, 0.79));
        let (bottom, share) = regular.at(180.0, 180.0, false);
        assert_eq!(bottom, quotaglass_glass::DEEP_BOTTOM);
        assert!((share - 0.85).abs() < 1e-12);
        for y in [0.0, 60.0, 164.0, 320.0] {
            let transmission = [0, 1, 2].map(|clear| Tinge { clear, mood: Mood::Deep }.at(y, 320.0, false).1);
            assert!(transmission[0] < transmission[1] && transmission[1] < transmission[2] && transmission[2] < 1.0);
            // An expanding detail keeps the same physical color at its anchored edge.
            assert_eq!(regular.at(y, 320.0, true), regular.at(y + 40.0, 360.0, true));
        }
    }

    #[test]
    fn deep_glass_pixels_are_blue_readable_and_premultiplied_on_different_wallpapers() {
        let tint = Tinge { clear: 1, mood: Mood::Deep };
        let size = (524.0, 180.0);
        let (w, h) = pixel_size(size, 1.0);
        let (bw, bh) = Backdrop::size(size.0, size.1);
        let luminance = |rgb: [f64; 3]| {
            let linear = rgb.map(|c| if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) });
            0.2126 * linear[0] + 0.7152 * linear[1] + 0.0722 * linear[2]
        };
        let sample = |canvas: &Canvas, x: usize, y: usize| {
            let [b, g, r, a] = canvas.pixels[(y + MARGIN as usize) * canvas.width + x + MARGIN as usize];
            assert_eq!(a, 255);
            [r, g, b].map(|c| f64::from(c) / 255.0)
        };
        let mut bodies = Vec::new();
        for wall in [[12, 18, 25, 255], [128, 128, 128, 255], [255, 255, 255, 255], [76, 180, 244, 255]] {
            let mut backdrop = Backdrop::new(bw, bh, &vec![wall; bw * bh]);
            backdrop.tint = tint;
            let mut canvas = Canvas::new(w, h);
            glass(&mut canvas, 0..h, size, RADIUS, 1.0, false, Some(&backdrop));
            let body = sample(&canvas, 262, 130);
            assert!(body[2] > body[0] + 0.11 && body[2] > body[1] + 0.10, "{wall:?}: {body:?}");
            let footer = mix(body, [0.90, 0.94, 1.0], 0.95);
            let contrast = (luminance(footer) + 0.05) / (luminance(body) + 0.05);
            assert!(contrast >= 4.5, "{wall:?}: footer contrast {contrast}");
            bodies.push(body);
            for (id, x) in [("codex", 88), ("claude", 262), ("antigravity", 436)] {
                canvas.shine(&[Shine { at: (x as f32 + MARGIN as f32, 61.0 + MARGIN as f32), reach: (156.0, 171.6), color: light(id).map(|c| c as f32), strength: BEHIND as f32 }]);
                // Main quota number is white, even where one provider's light is strongest.
                let contrast = 1.05 / (luminance(sample(&canvas, x, 61)) + 0.05);
                assert!(contrast >= 4.5, "{wall:?} {id}: contrast {contrast}");
            }
            assert!(canvas.pixels.iter().all(|p| p[..3].iter().all(|&c| c <= p[3])));
        }
        // Different wallpapers still affect the material; the result isn't painted opaque blue.
        assert!(bodies[2][0] > bodies[0][0] + 0.025);
        let fallback = Backdrop::fallback(tint);
        assert_eq!(fallback.tint, tint);
        assert_eq!(fallback.sample(500.0, 300.0), fallback.sample(0.0, 0.0));
    }

    #[test]
    fn light_does_not_overflow_premultiplied_edge_pixels() {
        let mut canvas = Canvas::new(1, 1);
        canvas.pixels[0] = [140, 140, 140, 160];
        canvas.shine(&[Shine { at: (0.5, 0.5), reach: (1.0, 1.0), color: [1.0; 3], strength: 0.8 }]);
        assert_eq!(canvas.pixels[0][3], 160);
        assert!(canvas.pixels[0][..3].iter().all(|&c| c <= 160));
    }

    #[test]
    fn text_preferences_are_backward_compatible() {
        let defaults = serde_json::from_str::<TextStyle>("{}").unwrap();
        assert_eq!(defaults.factor(), 1.0);
        assert_eq!(defaults.foreground(WHITE), WHITE);
        assert!(!defaults.is_dark());
        let style = TextStyle { size: 4, color: 3 };
        assert_eq!(style.factor(), 1.2);
        assert_ne!(style.foreground(WHITE), WHITE);
        assert_eq!(style.foreground(LOW_TEXT), LOW_TEXT);
        assert_eq!(style.foreground(LOW_TEXT_DARK), LOW_TEXT_DARK);
        let saved = serde_json::to_string(&style).unwrap();
        assert_eq!(serde_json::from_str::<TextStyle>(&saved).unwrap(), style);
        let bad = TextStyle { size: 99, color: 99 };
        assert_eq!(bad.factor(), 1.0);
        assert_eq!(bad.foreground(WHITE), WHITE);
        // Dark ink presets drive white shadow halo and readable low-quota red.
        assert!(TextStyle { size: 2, color: 9 }.is_dark());  // 深海蓝
        assert!(TextStyle { size: 2, color: 10 }.is_dark()); // 梅灰褐
        assert!(!TextStyle { size: 2, color: 14 }.is_dark()); // 冰蓝白
        assert_eq!(Mood::default(), Mood::Blue);
        assert_eq!(serde_json::from_str::<Mood>("\"warm\"").unwrap(), Mood::Purple);
        assert_eq!(serde_json::from_str::<Mood>("\"sakura\"").unwrap(), Mood::Sakura);
        assert!(THEMES[0].matches(Mood::Blue, false, 1, false, 0, &HashMap::new()));
    }

    #[test]
    fn desktop_hits_stay_inside_each_dial() {
        let mut canvas = Canvas::new(160, 140);
        canvas.hit_disk(75.0, 60.0, 54.0);
        assert_eq!(canvas.pixels[60 * 160 + 75], [0, 0, 0, 1]);
        assert_eq!(canvas.pixels[60 * 160 + 131], [0; 4]);
        assert_eq!(canvas.pixels[0], [0; 4]);
        canvas.hit_disk(-60.0, 50.0, 20.0);
        canvas.hit_disk(185.0, 40.0, 30.0);
    }

    #[test]
    fn lines_are_set_in_pieces() {
        let set = |text, font| runs(text, font).iter().map(|r| (r.text.to_owned(), r.size, r.after)).collect::<Vec<_>>();
        let piece = |text: &str, size, after| (text.to_owned(), size, after);
        assert_eq!(set("3 天 6 小时后", Font::Text), [piece("3 ", 1.0, -0.1), piece("天 ", 1.0, -0.1), piece("6 ", 1.0, -0.1), piece("小时后", 1.0, 0.0)]);
        assert_eq!(set("5% → 100%", Font::Strong), [piece("5", 1.0, 0.0), piece("%", 0.8, 0.0), piece(" → 100", 1.0, 0.0), piece("%", 0.8, 0.0)]);
        assert_eq!(set("61%", Font::Number), [piece("61", 1.0, 0.04), piece("%", 0.52, 0.0)]);
        assert_eq!(set("Claude 5 h", Font::Strong), [piece("Claude 5 h", 1.0, 0.0)]);
        assert_eq!(set("", Font::Text), []);
    }

    #[test]
    fn footer_keeps_two_resets_when_localized_dates_need_a_compact_gap() {
        // Typical 2-provider card when the current local time is after 22:00:
        // one short reset is tomorrow and the next weekly reset includes a date.
        let fit = fit_agenda([42.0, 32.0], &[106.0, 143.0], 308.0).unwrap();
        assert_eq!(fit, AgendaFit { short_label: true, count: 2, gap: 12.0, total: 305.0 });
        let compact = fit_agenda([42.0, 32.0], &[106.0, 143.0], 344.0 - 2.0 * SIDE).unwrap();
        assert_eq!(compact, AgendaFit { short_label: true, count: 2, gap: 8.0, total: 297.0 });
        let wide = fit_agenda([42.0, 32.0], &[106.0, 143.0], 488.0).unwrap();
        assert_eq!(wide, AgendaFit { short_label: false, count: 2, gap: 16.0, total: 323.0 });
        let fallback = fit_agenda([42.0, 32.0], &[160.0, 160.0], 308.0).unwrap();
        assert_eq!(fallback, AgendaFit { short_label: false, count: 1, gap: 16.0, total: 218.0 });
        assert!(fit_agenda([42.0, 32.0], &[300.0], 308.0).is_none());
    }

    // Layout regression with a deterministic, conservative test font: actual GDI rendering remains the native gallery's job.
    #[test]
    fn agenda_fits_every_layout_and_leaves_pure_rings_unchanged() {
        struct TestFont;
        impl Type for TestFont {
            fn draw(&mut self,line:&[Run],pixels:f64)->Mask {
                let width=line.iter().map(|r|r.text.chars().map(|c|if c.is_ascii(){0.65}else{1.0}).sum::<f64>()*pixels*r.size).sum::<f64>().ceil().max(1.) as usize;
                let height=pixels.ceil().max(1.) as usize;
                Mask {width,height,base:height/2,data:vec![0;width*height]}
            }
        }
        let now=1_798_122_000_000.;
        let state=crate::refresh::demo(now);
        for count in [2,3] {
            let source=crate::view::readings(Some(&state),now);
            let readings=&source[..count];
            let dials:Vec<_>=readings.iter().map(|r|r.dial.clone()).collect();
            for (layout,_) in LAYOUTS {
                for scale in [0.75,1.0,1.5] {
                    let mut ink=Ink::new(TestFont,scale);
                    let poses:Vec<_>=dials.iter().enumerate().map(|(i,d)|Pose::resting(d,crate::layout::place(layout,i,count,d.hands.len(),rows_width(&dials,i,&mut ink),Default::default()))).collect();
                    let stage=crate::view::agenda_height(readings,false);
                    let across=layout.width(count);
                    let palette=HashMap::new();
                    let mut scene=Scene{rings_only:false,ring_colors:&palette,readings,dials:&dials,poses:&poses,size:(across,stage),stage,layout,left:0.,across,open_width:layout.open_width(count),is_loose:false,held:None,handle:0.,corner:0.,grows_up:false,from_right:false,detail:None,clarity:1.,is_open:false,focus:Some(0),updated:"",failure:None,is_clock:false,festival:None,age:0.,lit:None,before:None,dots:0.,over:[0.;2],spin:0.};
                    let parts=scene.parts(&mut ink);
                    let expected = crate::view::reset_schedule(readings.iter());
                    let got = parts.iter().find_map(|(_,part)| if let Part::ResetSchedule{total,items,center,item_size,..}=part { Some((total,items,center,item_size)) } else { None });
                    assert!(got.is_some_and(|(total,items,center,item_size)| *total<=across-2.0*SIDE && items==&expected && *item_size>=10.0 && *center>crate::layout::HEIGHT), "count={count}, layout={layout:?}, scale={scale}, expected={expected:?}, got={got:?}");
                    assert_eq!(expected.len(),count);
                    scene.dots=1.;
                    assert!(!scene.parts(&mut ink).iter().any(|(_,p)|matches!(p,Part::ResetSchedule{..})));
                    scene.dots=0.;scene.rings_only=true;scene.stage=crate::view::agenda_height(readings,true);scene.size.1=scene.stage;
                    assert_eq!(scene.stage,crate::layout::HEIGHT);
                    assert!(!scene.parts(&mut ink).iter().any(|(_,p)|matches!(p,Part::ResetSchedule{..})));
                }
            }
        }
    }

    #[test]
    fn corners_are_continuous() {
        let panel = Outline::new((344.0, 162.0), RADIUS);
        // The same corner cut as a circle, but the edge starts to bend earlier.
        let cut = RADIUS * (1.0 - 0.5f64.sqrt());
        assert!(panel.at(cut, cut).0.abs() < 1e-6);
        assert!(panel.at(RADIUS + 5.0, 0.0).0 < -0.01 && panel.at(RADIUS * quotaglass_glass::REACH + 1.0, 0.0).0 == 0.0);
        // A capsule has no room for that and stays round.
        assert!((Outline::new((200.0, 34.0), 17.0).power - 2.0).abs() < 1e-6);
    }
}
