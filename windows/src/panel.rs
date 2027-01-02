//! One glass panel on screen: where it sits, what is moving on it, and its pixels.

use crate::charms::stir;
use crate::festival::{Festival, MARKS, PLAY_TIME};
use crate::docking::scaled_grip;
use crate::landing::{edge_mark, Guides, Landing};
use crate::layout::{self, Arrangement, Dress, Layout, Mover, GAP, HEIGHT, PULL, SPEED, WIDTH};
use crate::motion::{Confetti, Flake, Glow, ShakeSense, Spring};
use crate::paint::*;
use crate::refresh::State;
use crate::system::{backdrop, backdrop_behind, present, reduce_motion, Screen};
use serde::{Deserialize, Serialize};
use crate::text::{Fonts, Picture};
use crate::view::{clock_dials, updated_text, Dial, Hand, Reading};
use crate::when::{local, now};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::f64::consts::TAU;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_CONTROL};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const MINUTES: usize = 2;
const FADE: f64 = 0.16;
const APPEARANCE_TIME: f64 = 0.24;

/// A transient crossfade keeps the exact original glass and drawing at both endpoints.
struct Appearance {
    source: Vec<[u8; 4]>,
    composed: Picture,
    started: Instant,
}

struct ZoomMotion {
    scale: Spring,
    anchor: Anchor,
}

/// A light once round a ring, tail included.
const SWEEP_TIME: f64 = 1.7;

/// A full ring being celebrated.
struct Cheer {
    provider: String,
    /// The reset it is for. A short window coming back on time has none, and only gets a light going round.
    reset: Option<f64>,
    ring: usize,
    begun: Option<Instant>,
}

impl Cheer {
    fn time(&self) -> f64 {
        self.begun.map_or(0.0, |t| t.elapsed().as_secs_f64())
    }

    fn length(&self) -> f64 {
        if self.reset.is_some() { Confetti::TIME } else { SWEEP_TIME }
    }
}

/// A dial under a pressed button. It is only a drag once the pointer has moved a little.
struct Grab {
    provider: String,
    start: POINT,
    /// From the pointer to the dial's middle, in points.
    offset: (f64, f64),
    is_drag: bool,
    /// What Escape goes back to.
    before: Arrangement,
    trail: Trail,
}

/// The free edge in the hand.
struct Pull {
    start: POINT,
    /// Which of the two it began at.
    from: f64,
    /// Between half dials at 0 and full ones at 1.
    to: Option<f64>,
    trail: Trail,
}

/// The whole card in the hand.
struct Carry {
    start: POINT,
    before: Anchor,
    /// The open detail may have been shifted to fit the work area.
    visible: Anchor,
    /// It has left its place, so this is no click with an unsteady hand.
    is_moving: bool,
    /// Where it goes when it is let go now, unless it stays right there.
    landing: Option<Landing>,
    /// The last pointer, destination screen and user-chosen zoom; also lets Ctrl
    /// update the alignment guide while the mouse is held still.
    last: Option<(POINT, Screen, f64)>,
    /// Shown above every other window even before.
    was_above: bool,
    /// Taken by a dial's small text, which is a click on that dial if the card stays where it is.
    words: Option<usize>,
    sense: ShakeSense,
}

/// The card on its way to where it was let go or came from.
struct Slide {
    x: Spring,
    y: Spring,
}

/// The alignment guides at the matching edges of the destination.
struct Mark {
    sky: Sky,
    /// From its window to the card.
    room: i32,
    /// The card it was drawn for, and where it stands.
    size: (i32, i32),
    scale: f64,
    guides: Guides,
    at: (i32, i32),
}

/// The free corner in the hand.
struct Stretch {
    start: POINT,
    width: f64,
    zoom: f64,
}

/// The glass corner that stays put while the card changes size, in screen pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Anchor {
    pub x: i32,
    pub y: i32,
    /// It is a right corner, and the card grows to the left.
    pub from_right: bool,
    /// It is a lower corner, and the card grows upward.
    pub grows_up: bool,
}

/// Where someone put the card: how far its corner is from the two edges it belongs to, in points.
/// It outlives a change of resolution or scale, and a screen that is unplugged for a while.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Place {
    pub screen: String,
    pub x: f64,
    pub y: f64,
    pub from_right: bool,
    pub grows_up: bool,
}

impl Place {
    pub fn of(anchor: Anchor, screen: &Screen) -> Self {
        let work = screen.work;
        let Anchor { x, y, from_right, grows_up } = anchor;
        Self {
            screen: screen.name(),
            x: if from_right { work.right - x } else { x - work.left } as f64 / screen.scale,
            y: if grows_up { work.bottom - y } else { y - work.top } as f64 / screen.scale,
            from_right,
            grows_up,
        }
    }

    pub fn on(&self, screen: &Screen) -> Anchor {
        let work = screen.work;
        let (x, y) = ((self.x * screen.scale).round() as i32, (self.y * screen.scale).round() as i32);
        Anchor {
            x: if self.from_right { work.right - x } else { work.left + x },
            y: if self.grows_up { work.bottom - y } else { work.top + y },
            from_right: self.from_right,
            grows_up: self.grows_up,
        }
    }
}

/// How long the light under a detail takes to go over to the next, in seconds.
const GO_OVER: f64 = 0.4;
/// As quick as the widgets on the Mac: about 0.15 seconds.
const LAND: f64 = 36.0;
pub const ZOOMS: (f64, f64) = (0.75, 1.8);

/// Where the pointer has been lately, in screen pixels.
struct Trail(VecDeque<(Instant, POINT)>);

impl Trail {
    fn new(at: POINT) -> Self {
        Self([(Instant::now(), at)].into())
    }

    fn add(&mut self, at: POINT) {
        self.0.push_back((Instant::now(), at));
        if self.0.len() > 5 {
            self.0.pop_front();
        }
    }

    fn last(&self) -> POINT {
        self.0[self.0.len() - 1].1
    }

    /// Pixels a second when let go now. A pause before that means no speed at all.
    fn speed(&self) -> (f64, f64) {
        let ((first, a), (last, b)) = (self.0[0], self.0[self.0.len() - 1]);
        if last.elapsed().as_millis() > 60 {
            return (0.0, 0.0);
        }
        let seconds = first.elapsed().as_secs_f64().max(0.016);
        ((b.x - a.x) as f64 / seconds, (b.y - a.y) as f64 / seconds)
    }
}

/// What a spring moves: something, of one dial or provider.
type Key = (&'static str, String);

pub struct Panel {
    pub window: HWND,
    pub pinned: bool,
    pub anchor: Anchor,
    /// Pixels in a point of the card: the screen's own scale times how large you made the card.
    scale: f64,
    dpi: f64,
    work: RECT,
    zoom_motion: Option<ZoomMotion>,
    appearance: Option<Appearance>,
    /// The provider whose detail shows, also while it closes.
    detail: Option<usize>,
    is_open: bool,
    /// A provider may disappear before its pinned detail has finished shrinking.
    temporary_detail: bool,
    /// How far down the dials' part reaches, how far the glass goes on below it, and how wide it is.
    stage: Spring,
    extra: Spring,
    width: Spring,
    /// How wide the dials' part is, which can be less.
    across: Spring,
    movers: HashMap<String, Mover>,
    grab: Option<Grab>,
    pull: Option<Pull>,
    carry: Option<Carry>,
    slide: Option<Slide>,
    /// The monitor under the hand at drop, before the panel takes on its DPI.
    landing_screen: Option<String>,
    mark: Option<Mark>,
    stretch: Option<Stretch>,
    /// The dials are not at rest where they belong.
    is_loose: bool,
    on_edge: bool,
    on_corner: bool,
    /// The pointer is somewhere on the card.
    is_near: bool,
    /// Where the dials' part started last.
    left_of_dials: f64,
    hovered: Option<usize>,
    /// The button of the detail under the pointer.
    over: Option<Hit>,
    /// The provider in whose light the card lies, the one before, and since when it is not.
    lit: Option<String>,
    before: Option<(Vec<(String, f64)>, Instant)>,
    /// How far the arrow of a refresh has turned.
    spin: f64,
    pub focus: Option<usize>,
    springs: HashMap<Key, Spring>,
    glow: Glow,
    cheers: VecDeque<Cheer>,
    /// Rings that are nearly empty, and when that was last news.
    low: HashSet<String>,
    warned: Instant,
    /// A ring that has something to tell comes before a festival.
    has_news: bool,
    is_moving: bool,
    last_step: Instant,
    shown_at: Instant,
    clock_until: Option<Instant>,
    festival: Option<Festival>,
    /// When it began to dress the rings.
    dressed_at: Instant,
    /// The globe a shaken card turns into for a while, and since when.
    globe: Option<(Sky, Instant)>,
    ink: Option<Ink>,
    backdrop: Option<Backdrop>,
    /// The canvas corner the picture behind starts at, in screen pixels, and its scale.
    behind: ((i32, i32), f64),
    sheet: Option<Sheet>,
    /// What the window shows while neither its picture nor the sheet is kept.
    still: Option<Still>,
    drawn_at: Instant,
    picture: Option<Picture>,
    /// Where and how strongly the picture was last shown.
    shown: (i32, i32, f64),
    sky: Option<Sky>,
}

/// A window of its own for confetti, which flies off the card, for the globe and for the place where the card will land. Clicks go through it.
struct Sky {
    window: HWND,
    picture: Picture,
}

impl Drop for Sky {
    fn drop(&mut self) {
        unsafe { DestroyWindow(self.window) };
    }
}

impl Sky {
    /// How far it reaches to the left, up, to the right and down from the dial, for one of the usual size.
    const REACH: [f64; 4] = [230.0, 220.0, 230.0, 330.0];

    fn new(size: (usize, usize)) -> Option<Self> {
        Self::named(size, windows_sys::core::w!("QuotaGlass confetti"))
    }

    fn named((width, height): (usize, usize), title: *const u16) -> Option<Self> {
        let picture = Picture::new(width, height)?;
        let style = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        Some(Self { window: crate::app::create_window(style, title), picture })
    }

    fn resize(&mut self, (width, height): (usize, usize)) -> bool {
        Picture::new(width, height).map(|picture| self.picture = picture).is_some()
    }
}

/// What a panel draws from.
pub struct Content<'a> {
    pub readings: &'a [Reading],
    pub state: Option<&'a State>,
    pub refreshing: bool,
    /// The refresh running was asked for, as opposed to the one every five minutes.
    pub asked: bool,
    pub failure: Option<&'a str>,
    /// What each ring showed last, so the next opening starts from there.
    pub seen: &'a RefCell<HashMap<String, f64>>,
    pub look: &'a RefCell<Arrangement>,
    /// The glass' own color.
    pub tint: Tinge,
    /// The card turns to the color of whoever is opened, and keeps it.
    pub follows: bool,
    pub rings_only: bool,
    pub text_style: TextStyle,
    pub ring_colors: &'a HashMap<String, usize>,
}

impl Content<'_> {
    /// A pinned rings-only card stays at its original dimensions; a tray popup has normal text.
    fn stage_height(&self, pinned: bool) -> f64 { crate::view::agenda_height(self.readings, pinned && self.rings_only) }

    fn failure_height(&self) -> f64 {
        if self.failure.is_some() { FAILURE } else { 0.0 }
    }

    /// Whose light the whole card lies in, if any.
    fn lit(&self) -> Option<String> {
        self.look.borrow().lit.clone().filter(|_| self.follows)
            .or_else(|| self.tint.mood.provider().map(str::to_owned))
    }

    fn layout(&self) -> Layout {
        self.look.borrow().layout(self.readings.len())
    }

    pub fn width(&self) -> f64 {
        self.layout().width(self.readings.len())
    }

    pub fn open_width(&self) -> f64 {
        self.layout().open_width(self.readings.len())
    }

    /// The providers shown, in the order they are laid out.
    pub(crate) fn shown(&self) -> Vec<String> {
        let mut shown: Vec<String> = self.readings.iter().map(|r| r.id.clone()).collect();
        self.look.borrow().sort(&mut shown, |p| p);
        shown
    }

    /// How high the glass gets with the longest detail open.
    fn deepest(&self, width: f64) -> f64 {
        HEIGHT + crate::view::AGENDA + FAILURE + self.readings.iter().map(|r| detail_height(r, width)).fold(0.0, f64::max)
    }

    /// The most room any layout may take.
    fn largest(&self) -> (f64, f64) {
        (WIDTH, self.deepest(0.0))
    }

    /// No card gets too large for its screen.
    pub fn zoom_on(&self, screen: &Screen, zoom: f64) -> f64 {
        let (width, height) = self.largest();
        let room = |pixels: i32, points: f64| {
            if pixels <= 0 { return 0.6; }
            let available = pixels as f64 / screen.scale;
            // Give up the margins first. Go below 60% only if the glass itself would be clipped.
            ((available - 2.0 * GAP) / points).max(0.6).min(available / points)
        };
        let work = screen.work;
        zoom.clamp(ZOOMS.0, ZOOMS.1)
            .min(room(work.right.saturating_sub(work.left), width))
            .min(room(work.bottom.saturating_sub(work.top), height))
    }
}

/// More than a click with an unsteady hand.
fn is_far(from: POINT, to: POINT, scale: f64) -> bool {
    ((to.x - from.x) as f64).hypot((to.y - from.y) as f64) >= 5.0 * scale
}

fn is_full(hand: &Hand) -> bool {
    hand.remaining.is_some_and(|r| r >= 95.0)
}

impl Panel {
    pub fn new(window: HWND, pinned: bool, anchor: Anchor, screen: &Screen, zoom: f64, content: &Content) -> Self {
        let now = Instant::now();
        unsafe { SetTimer(window, MINUTES, 30_000, None) };
        let mut panel = Self {
            window, pinned, anchor, scale: screen.scale * content.zoom_on(screen, zoom), dpi: screen.scale, work: screen.work,
            zoom_motion: None, appearance: None, detail: None, is_open: false, temporary_detail: false,
            stage: Spring::new(content.stage_height(pinned), SPEED), extra: Spring::new(content.failure_height(), 16.0),
            width: Spring::new(content.width(), SPEED), across: Spring::new(content.width(), SPEED), movers: HashMap::new(), grab: None, pull: None, carry: None, slide: None, landing_screen: None, mark: None, stretch: None,
            is_loose: false, on_edge: false, on_corner: false, is_near: false, left_of_dials: 0.0, hovered: None, over: None, lit: None, before: None, spin: 0.0, focus: None, springs: HashMap::new(), glow: Glow::default(), cheers: VecDeque::new(),
            low: HashSet::new(), warned: now, has_news: false, is_moving: true, last_step: now, shown_at: now,
            clock_until: None, festival: None, dressed_at: now, globe: None, ink: None, backdrop: None, behind: ((0, 0), 1.0), sheet: None, still: None, drawn_at: now,
            picture: None, shown: (0, 0, 0.0), sky: None,
        };
        panel.follow_light(content, true);
        panel.notice(content);
        let seen = content.seen.borrow();
        let more = |h: &Hand| h.remaining.unwrap_or(0.0) - seen.get(&h.id).unwrap_or(&100.0) >= 5.0;
        panel.arrange(content, 0.0);
        panel.has_news = !panel.low.is_empty() || panel.dials(content).iter().flat_map(|d| &d.hands).any(more);
        panel
    }

    pub fn is_open(&self) -> bool {
        self.is_open
    }

    /// Detail indexes the readings. Keyboard focus and clicks follow the dials in display order.
    pub fn remap(&mut self, old: &[Reading], new: &[Reading], before: &[String], after: &[String]) {
        self.detail = self.detail.and_then(|i| old.get(i)).and_then(|r| new.iter().position(|n| n.id == r.id));
        if self.detail.is_none() { self.is_open = false }
        let moved = |i| before.get(i).and_then(|id| after.iter().position(|p| p == id));
        self.focus = self.focus.and_then(moved);
        if let Some(c) = &mut self.carry { c.words = c.words.and_then(moved) }
        self.hovered = None;
        self.cheers.retain(|c| after.contains(&c.provider));
        self.move_on();
    }

    /// Look at new readings: a ring that just ran low swells once.
    pub fn notice(&mut self, content: &Content) {
        let hands = content.readings.iter().flat_map(|r| &r.dial.hands);
        let low: HashSet<String> = hands.filter(|h| h.remaining.is_some_and(|r| r <= 10.0)).map(|h| h.id.clone()).collect();
        if !low.is_subset(&self.low) {
            self.warned = Instant::now();
        }
        self.low = low;
        self.move_on();
    }

    /// Celebrate this provider's full ring, once it has filled up on screen.
    pub fn cheer(&mut self, provider: &str, reset: f64) {
        self.cheers.retain(|c| c.begun.is_some() || c.provider != provider);
        if self.cheers.iter().all(|c| c.provider != provider) {
            self.cheers.push_back(Cheer { provider: provider.to_owned(), reset: Some(reset), ring: 0, begun: None });
            self.has_news = true;
            self.move_on();
        }
    }

    /// The reset celebrated right now.
    pub fn cheered(&self) -> Option<(&str, f64)> {
        self.cheers.front().filter(|c| c.begun.is_some()).and_then(|c| Some((c.provider.as_str(), c.reset?)))
    }

    /// Show one provider's detail, or close it.
    pub fn turn(&mut self, detail: Option<usize>, content: &Content, at_once: bool) {
        if detail.is_some() && self.is_open && detail != self.detail {
            // New lines fade in where the old ones were.
            self.springs.insert(("detail", String::new()), Spring::from_to(0.0, 1.0, 16.0));
        }
        if let Some(i) = detail.filter(|_| content.follows) {
            content.look.borrow_mut().lit = Some(content.readings[i].id.clone());
        }
        self.follow_light(content, at_once);
        self.is_open = detail.is_some();
        self.detail = detail.or(self.detail);
        if self.pinned && self.is_open && !self.temporary_detail {
            self.temporary_detail = true;
            self.lean(content.stage_height(true) + self.reach(content));
        }
        if at_once {
            self.extra = Spring::new(self.reach(content), 16.0);
            self.width = Spring::new(self.breadth(content), SPEED);
            self.across = Spring::new(content.width(), SPEED);
        }
        self.move_on();
    }

    /// From one provider to the next, the light goes over instead of jumping.
    fn follow_light(&mut self, content: &Content, at_once: bool) {
        let lit = content.lit();
        if lit != self.lit {
            self.before = if at_once || reduce_motion() {
                None
            } else {
                let now = Instant::now();
                // Retarget the currently displayed mixture, including the unlit
                // material. An uninterrupted animation, reversal and even a
                // rapid A→B→C switch take the exact same render path.
                let target = self.lit.take().unwrap_or_default();
                let (source, progress) = if let Some((old, since)) = self.before.take() {
                    let elapsed = (since.elapsed().as_secs_f64() / GO_OVER).clamp(0.0, 1.0);
                    (Some(old), 1.0 - (1.0 - elapsed).powi(3))
                } else { (None, 1.0) };
                let source = crate::motion::retarget_light(source, target, progress);
                Some((source, now))
            };
            self.lit = lit;
        }
    }

    /// How far below the dials the glass should go.
    fn reach(&self, content: &Content) -> f64 {
        let detail = self.detail.filter(|_| self.is_open).map_or(0.0, |i| detail_height(&content.readings[i], content.open_width()));
        detail + content.failure_height()
    }

    /// How wide the glass should be. A small card opens to the full width.
    fn breadth(&self, content: &Content) -> f64 {
        if self.is_open || content.failure.is_some() { content.open_width() } else { content.width() }
    }

    /// The dials from left to right.
    fn dials(&self, content: &Content) -> Vec<Dial> {
        if self.clock_until.is_some() {
            return clock_dials(local(now()), &content.shown());
        }
        let mut dials: Vec<Dial> = content.readings.iter().map(|r| r.dial.clone()).collect();
        content.look.borrow().sort(&mut dials, |d| &d.provider);
        dials
    }

    pub fn dial_count(&self, content: &Content) -> usize {
        self.dials(content).len()
    }

    /// Open or close the detail of the provider that dial `i` belongs to.
    pub fn toggle(&mut self, i: usize, content: &Content) {
        let Some(dial) = self.dials(content).into_iter().nth(i) else { return };
        let Some(i) = content.readings.iter().position(|r| r.id == dial.provider) else { return };
        let closing = self.is_open && self.detail == Some(i);
        self.turn((!closing).then_some(i), content, false);
    }

    pub fn close(&mut self, content: &Content) {
        self.turn(None, content, false);
    }

    pub fn is_near(&self) -> bool {
        self.is_near
    }

    pub fn hover(&mut self, over: Hit) {
        let dial = if let Hit::Dial(i) | Hit::Words(i) = over { Some(i) } else { None };
        let button = Some(over).filter(|o| matches!(o, Hit::Refresh | Hit::More));
        let new = (dial, button, over == Hit::Edge, over == Hit::Corner, over != Hit::Outside);
        if (self.hovered, self.over, self.on_edge, self.on_corner, self.is_near) != new {
            (self.hovered, self.over, self.on_edge, self.on_corner, self.is_near) = new;
            self.move_on();
        }
    }

    // ---- Dragging ----

    /// The button went down on a dial.
    pub fn grab(&mut self, i: usize, at: POINT, content: &Content) {
        let Some(dial) = self.dials(content).into_iter().nth(i).filter(|_| self.clock_until.is_none()) else { return };
        let Some(place) = self.movers.get(&dial.provider).map(Mover::place) else { return };
        let (x, y) = self.on_glass(at);
        self.grab = Some(Grab {
            provider: dial.provider,
            start: at,
            offset: (place.x - x, place.y - y),
            is_drag: false,
            before: content.look.borrow().clone(),
            trail: Trail::new(at),
        });
        self.move_on();
    }

    /// The button went down on the free edge.
    pub fn pull(&mut self, at: POINT, content: &Content) {
        let from = if content.layout() == Layout::Ring { 1.0 } else { 0.0 };
        self.pull = Some(Pull { start: at, from, to: None, trail: Trail::new(at) });
    }

    /// The button went down on bare glass.
    pub fn carry(&mut self, at: POINT, words: Option<usize>, screen: &Screen, rings_only: bool) {
        self.zoom_motion = None;
        let visible = self.visible_anchor();
        // Caught on its way, it is in the hand already.
        let is_moving = self.slide.take().is_some();
        self.landing_screen = None;
        self.carry = Some(Carry {
            start: at, before: self.anchor, visible, words: words.filter(|_| !is_moving), sense: ShakeSense::new(at.x as f64 / self.dpi),
            is_moving, landing: None, last: None, was_above: self.is_above() && !is_moving,
        });
        if rings_only { self.move_on(); } else { self.look_around(screen); }
    }

    /// The button went down on the free corner.
    pub fn stretch(&mut self, at: POINT, screen: &Screen) {
        self.zoom_motion = None;
        self.stretch = Some(Stretch { start: at, width: self.size().0, zoom: self.zoom() });
        self.look_around(screen);
    }

    pub fn zoom(&self) -> f64 {
        self.scale / self.dpi
    }

    /// Make the whole card larger or smaller around its anchor.
    pub fn resize(&mut self, zoom: f64) {
        self.zoom_motion = None;
        self.set_scale(self.dpi * zoom);
    }

    fn set_scale(&mut self, scale: f64) {
        if scale != self.scale {
            self.scale = scale;
            if let Some(ink) = &mut self.ink {
                ink.rescale(scale);
            }
            self.renew();
            self.move_on();
        }
    }

    /// Retarget the actual rendered scale, leaving direct drag and monitor-DPI changes immediate.
    pub fn animate_zoom_on(&mut self, screen: &Screen, zoom: f64, content: &Content) {
        self.work = screen.work;
        if reduce_motion() || self.dpi != screen.scale || self.is_held() {
            self.fit_on(screen, zoom, content);
            return;
        }
        let target = screen.scale * content.zoom_on(screen, zoom);
        if target == self.scale && self.zoom_motion.is_none() { return; }
        // Capture the region at the largest scale once while the menu excludes itself
        // from capture; the following frames sample that same material in screen coordinates.
        if !(self.pinned && content.rings_only) && target > self.scale {
            let (width, height) = content.largest();
            let Anchor { x, y, from_right, grows_up } = self.anchor;
            let left = if from_right { x - (width * target).round() as i32 } else { x };
            let top = if grows_up { y - (height * target).round() as i32 } else { y };
            self.look((left, top), (width, height), target, true);
        }
        let mut motion = self.zoom_motion.take().unwrap_or_else(|| ZoomMotion {
            scale: Spring::new(self.scale, 31.0), anchor: self.anchor,
        });
        motion.scale.target = target;
        self.zoom_motion = Some(motion);
        self.move_on();
    }

    fn step_zoom(&mut self, seconds: f64, still: bool) -> bool {
        let Some(mut motion) = self.zoom_motion.take() else { return false };
        if still { motion.scale.settle(); } else { motion.scale.step(seconds); }
        self.set_scale(motion.scale.value);
        self.anchor = motion.anchor;
        let moving = !motion.scale.is_resting();
        if moving {
            self.zoom_motion = Some(motion);
        } else {
            // Re-evaluate the final sampling region once, not during each resized frame.
            // A subsequent wallpaper capture will correct the region at its normal idle cadence.
            self.renew();
        }
        moving
    }

    /// Retain the last displayed drawing before a setting changes. The source may have been
    /// discarded at idle; rebuilding it on this explicit click is the only extra work at rest.
    pub fn begin_appearance_change(&mut self, content: &Content) {
        if reduce_motion() { self.appearance = None; return; }
        if self.appearance.is_none() && self.picture.is_none() {
            self.renew();
            self.draw(content);
        }
        let current = self.appearance.as_ref().map(|fade| &fade.composed).or(self.picture.as_ref());
        let Some(current) = current else { return };
        let Some(mut composed) = Picture::new(current.width, current.height) else { return };
        let source = current.pixels().to_vec();
        composed.pixels_mut().copy_from_slice(&source);
        self.appearance = Some(Appearance { source, composed, started: Instant::now() });
        self.move_on();
    }

    /// Something follows the pointer, or will once it moves.
    pub fn is_held(&self) -> bool {
        self.grab.is_some() || self.pull.is_some() || self.carry.is_some() || self.stretch.is_some()
    }

    pub fn is_dragging(&self) -> bool {
        self.pull.is_some() || self.carry.is_some() || self.stretch.is_some() || self.grab.as_ref().is_some_and(|g| g.is_drag)
    }

    pub fn is_stretching(&self) -> bool { self.stretch.is_some() }

    pub fn drag_to(&mut self, at: POINT, screen: &Screen, preferred_zoom: f64, content: &Content) {
        if let Some(g) = &mut self.grab {
            g.trail.add(at);
            if !g.is_drag && is_far(g.start, at, self.scale) {
                g.is_drag = true;
                self.hovered = None;
            }
        }
        if let Some(p) = &mut self.pull {
            p.trail.add(at);
            // An edge that is above the dials opens upward.
            let down = (at.y - p.start.y) as f64 / self.scale * if self.anchor.grows_up { -1.0 } else { 1.0 };
            p.to = Some(layout::pulled(p.from + down / PULL));
        }
        if self.carry.as_ref().is_some_and(|c| c.is_moving || is_far(c.start, at, 0.6 * self.dpi)) {
            let landing = self.landing(at, screen, preferred_zoom, content);
            if let Some(c) = &mut self.carry {
                (c.words, c.is_moving) = (None, true);
                let is_shaken = c.sense.moved(at.x as f64 / self.dpi, unsafe { GetMessageTime() } as f64 / 1000.0);
                // It follows the hand exactly; the real matching edges get a guide.
                (self.anchor.x, self.anchor.y) = (c.visible.x + at.x - c.start.x, c.visible.y + at.y - c.start.y);
                c.landing = Some(landing);
                c.last = Some((at, *screen, preferred_zoom));
                if is_shaken {
                    self.shake();
                }
            }
        }
        if let Some(s) = &self.stretch {
            let across = (at.x - s.start.x) as f64 / self.dpi * if self.anchor.from_right { -1.0 } else { 1.0 };
            let zoom = (s.width * s.zoom + across) / s.width;
            // It holds on to the usual size for a moment.
            self.resize(content.zoom_on(screen, if (zoom - 1.0).abs() < 0.04 { 1.0 } else { zoom }));
        }
        self.move_on();
    }

    /// Let go. What was moving goes on from there. Returns the dial that was only clicked.
    pub fn release(&mut self, content: &Content) -> Option<usize> {
        self.move_on();
        if let Some(p) = self.pull.take() {
            if let Some(to) = p.to {
                let speed = p.trail.speed().1 / self.scale * if self.anchor.grows_up { -1.0 } else { 1.0 };
                content.look.borrow_mut().choose(layout::released(to, speed), |_| 0.0);
            }
        }
        let carry = self.carry.take();
        if self.stretch.take().is_some() {
            // The wide picture was only needed on the way.
            self.renew();
        }
        if let Some(c) = carry.as_ref().filter(|c| c.is_moving) {
            if let (Some(landing), Some((_, screen, preferred_zoom))) = (c.landing, c.last) {
                // Use exactly the geometry shown by the guide. Waiting to rescale
                // until after the slide can pick the wrong monitor and shift the card again.
                self.dpi = screen.scale;
                self.work = screen.work;
                self.resize(content.zoom_on(&screen, preferred_zoom));
                self.landing_screen = Some(screen.name());
                self.slide_to(landing.shift);
            }
        }
        if let Some(words) = carry.and_then(|c| c.words) {
            return Some(words);
        }
        let g = self.grab.take()?;
        if g.is_drag {
            let speed = g.trail.speed();
            let points = |v: f64| (v / self.scale).clamp(-1500.0, 1500.0);
            if let Some(mover) = self.movers.get_mut(&g.provider) {
                mover.throw(points(speed.0), points(speed.1));
            }
            return None;
        }
        self.dials(content).iter().position(|d| d.provider == g.provider)
    }

    /// Put everything back as it was before the button went down.
    pub fn cancel(&mut self, content: &Content) {
        if let Some(g) = self.grab.take() {
            *content.look.borrow_mut() = g.before;
        }
        self.pull = None;
        if let Some(c) = self.carry.take().filter(|c| c.is_moving) {
            self.slide_to((c.before.x - self.anchor.x, c.before.y - self.anchor.y));
        }
        if let Some(s) = self.stretch.take() {
            self.resize(s.zoom);
        }
        self.move_on();
    }

    /// Move a dial one place from the keyboard. Returns where it is now.
    pub fn shift(&mut self, i: usize, left: bool, content: &Content) -> usize {
        let shown = content.shown();
        let Some(provider) = shown.get(i) else { return i };
        content.look.borrow_mut().shift(provider, left, &shown);
        content.shown().iter().position(|p| p == provider).unwrap_or(i)
    }

    /// A point on the screen, in points from the upper left corner of the dials' part.
    fn on_glass(&self, at: POINT) -> (f64, f64) {
        let (left, top) = self.corner();
        ((at.x - left) as f64 / self.scale - self.dials_left(), (at.y - top) as f64 / self.scale)
    }

    /// Where the dials' part starts. The dials stay where they are when their card widens to the left.
    fn dials_left(&self) -> f64 {
        if self.anchor.from_right { (self.width.value - self.across.value).max(0.0) } else { 0.0 }
    }

    fn pixels(&self, points: f64) -> i32 {
        (points * self.scale).round() as i32
    }

    /// The glass' upper left corner on the screen.
    fn corner(&self) -> (i32, i32) {
        let (width, height) = self.size();
        let Anchor { x, y, from_right, grows_up } = self.visible_anchor();
        (if from_right { x - self.pixels(width) } else { x }, if grows_up { y - self.pixels(height) } else { y })
    }

    /// Only the displayed detail moves when it needs more room. Keep the closed
    /// card's anchor through the entire opening and closing animation.
    fn visible_anchor(&self) -> Anchor {
        // A cancelled drag slides back to the closed card's anchor. Unlike a
        // drop, it has no destination screen. Keep fitting the detail during the return.
        let returning = self.slide.is_some() && self.landing_screen.is_none();
        if self.temporary_detail && (returning || !self.is_carried()) {
            self.fitted_anchor()
        } else {
            self.anchor
        }
    }

    fn fitted_anchor(&self) -> Anchor {
        let (width, height) = self.size();
        let fit = |at: i32, size: i32, far: bool, start: i32, end: i32| {
            let offset = if far { size } else { 0 };
            (at - offset).min(end - size).max(start) + offset
        };
        Anchor {
            x: fit(self.anchor.x, self.pixels(width), self.anchor.from_right, self.work.left, self.work.right),
            y: fit(self.anchor.y, self.pixels(height), self.anchor.grows_up, self.work.top, self.work.bottom),
            ..self.anchor
        }
    }

    /// Where the card would land if it were let go with the pointer here. It lines up as large as it is while closed.
    /// With the control key it stays where it is put, as with the command key on the Mac.
    fn landing(&self, at: POINT, screen: &Screen, preferred_zoom: f64, content: &Content) -> Landing {
        let (mut live_x, mut live_y) = (self.anchor.x, self.anchor.y);
        if let Some(c) = &self.carry {
            (live_x, live_y) = (c.visible.x + at.x - c.start.x, c.visible.y + at.y - c.start.y);
        }
        // On another screen it takes on that one's scale once it lies there.
        // Use the saved zoom, not the source monitor's possibly smaller effective zoom.
        let scale = screen.scale * content.zoom_on(screen, preferred_zoom);
        let (x, y) = (scaled_grip(live_x, at.x, self.scale, scale), scaled_grip(live_y, at.y, self.scale, scale));
        let around = |(width, height): (f64, f64)| {
            let (width, height) = ((width * scale).round() as i32, (height * scale).round() as i32);
            let left = if self.anchor.from_right { x - width } else { x };
            let top = if self.anchor.grows_up { y - height } else { y };
            RECT { left, top, right: left + width, bottom: top + height }
        };
        let is_free = unsafe { GetAsyncKeyState(VK_CONTROL as i32) } < 0;
        let card = around((whole(content.width(), scale), whole(content.stage_height(self.pinned), scale)));
        let mut landing = Landing::new(card, around((self.width.value, self.stage.value + self.extra.value)), screen, is_free);
        landing.shift.0 += x - live_x;
        landing.shift.1 += y - live_y;
        landing
    }

    /// Prefer the drop monitor over a monitor guessed from the old-DPI rectangle.
    pub fn take_landing_screen(&mut self) -> Option<String> {
        self.landing_screen.take()
    }

    fn slide_to(&mut self, (x, y): (i32, i32)) {
        let along = |from: i32, by: i32| Spring::from_to(from as f64, (from + by) as f64, LAND);
        self.slide = Some(Slide { x: along(self.anchor.x, x), y: along(self.anchor.y, y) });
        self.move_on();
    }

    /// Returns whether the card is still on its way.
    fn slide_on(&mut self, seconds: f64) -> bool {
        let Some(s) = &mut self.slide else { return false };
        for spring in [&mut s.x, &mut s.y] {
            spring.step(seconds);
            if reduce_motion() || (spring.value - spring.target).abs() < 0.3 {
                spring.settle();
            }
        }
        (self.anchor.x, self.anchor.y) = (s.x.value.round() as i32, s.y.value.round() as i32);
        !(s.x.is_resting() && s.y.is_resting())
    }

    /// The card is in the hand or on its way from there, over everything else.
    pub fn is_carried(&self) -> bool {
        self.slide.is_some() || self.carry.as_ref().is_some_and(|c| c.is_moving)
    }

    /// Whether the card has just arrived where it was let go. Says so once.
    pub fn has_landed(&mut self) -> bool {
        let has_landed = self.slide.as_ref().is_some_and(|s| s.x.is_resting() && s.y.is_resting());
        if has_landed {
            (self.slide, self.mark) = (None, None);
            self.renew();
        }
        has_landed
    }

    fn is_above(&self) -> bool {
        unsafe { GetWindowLongW(self.window, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0 }
    }

    /// The alignment lines at the destination, below the card.
    fn draw_mark(&mut self) {
        let landing = self.carry.as_ref().filter(|c| c.is_moving).and_then(|c| Some((c.landing.filter(Landing::is_caught)?, c.was_above)));
        if let Some((landing, was_above)) = landing {
            let RECT { left, top, right, bottom } = landing.card;
            let size = (right - left, bottom - top);
            if self.mark.as_ref().is_none_or(|m| m.size != size || m.scale != landing.scale || m.guides != landing.guides) {
                let (canvas, room) = edge_mark(size, landing.scale, landing.guides);
                self.mark = Sky::named((canvas.width, canvas.height), windows_sys::core::w!("QuotaGlass landing")).map(|mut sky| {
                    sky.picture.pixels_mut().copy_from_slice(&canvas.pixels);
                    Mark { sky, room, size, scale: landing.scale, guides: landing.guides, at: (left, top) }
                });
            }
            if let Some(m) = &mut self.mark {
                m.at = (left, top);
                if unsafe { IsWindowVisible(m.sky.window) } == 0 {
                    let level = if was_above { self.window } else { HWND_BOTTOM };
                    let all = Area { left: 0, top: 0, right: m.sky.picture.width, bottom: m.sky.picture.height };
                    present(m.sky.window, &m.sky.picture, left - m.room, top - m.room, 0.0, Some(all));
                    unsafe { SetWindowPos(m.sky.window, level, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW) };
                }
            }
        }
        let alpha = self.value("mark", "").unwrap_or(0.0);
        if landing.is_none() {
            self.mark = None;
        }
        if let Some(m) = &self.mark {
            present(m.sky.window, &m.sky.picture, m.at.0 - m.room, m.at.1 - m.room, alpha, None);
        }
    }

    /// The glass on the screen.
    pub fn frame(&self) -> RECT {
        let ((left, top), (width, height)) = (self.corner(), self.size());
        RECT { left, top, right: left + self.pixels(width), bottom: top + self.pixels(height) }
    }

    /// Bring every dial closer to its place. Returns whether anything still moves.
    fn arrange(&mut self, content: &Content, seconds: f64) -> bool {
        let still = reduce_motion();
        let dials = self.dials(content);
        let count = dials.len();
        let held = self.grab.as_ref().filter(|g| g.is_drag).map(|g| (g.provider.clone(), g.trail.last(), g.offset));
        if let Some((provider, at, offset)) = &held {
            let (x, y) = self.on_glass(*at);
            let shown = content.shown();
            content.look.borrow_mut().drag(provider, (x + offset.0, y + offset.1), &shown);
        }
        let layout = content.layout();
        let pull = self.pull.as_ref().and_then(|p| p.to);
        // The card keeps its height. Only beyond its ends the edge gives a little.
        self.stage.target = content.stage_height(self.pinned) + pull.map_or(0.0, |t| PULL * (t - t.clamp(0.0, 1.0)));
        self.width.target = self.breadth(content);
        self.across.target = content.width();
        if still || pull.is_some() {
            self.stage.settle();
        }
        if still {
            self.width.settle();
            self.across.settle();
        }
        let mut moving = !self.stage.is_resting() || !self.width.is_resting() || !self.across.is_resting();
        self.stage.step(seconds);
        self.width.step(seconds);
        self.across.step(seconds);

        let dress = self.festival.filter(|_| self.clock_until.is_none()).map_or(Dress::default(), |f| f.dress());
        let mut ink = self.ink.take().unwrap_or_else(|| Ink::new(Fonts::default(), self.scale));
        ink.style = content.text_style;
        // The order may just have changed.
        let mut dials = dials;
        content.look.borrow().sort(&mut dials, |d| &d.provider);
        for (i, dial) in dials.iter().enumerate() {
            let rows = rows_width(&dials, i, &mut ink);
            let place = |layout| layout::place(layout, i, count, dial.hands.len(), rows, dress);
            let to = pull.map_or_else(|| place(layout), |t| place(Layout::Gauge).toward(place(Layout::Ring), t));
            let mover = self.movers.entry(dial.provider.clone()).or_insert_with(|| Mover::new(to));
            if pull.is_some() {
                *mover = Mover::new(to);
            }
            mover.aim(to);
            if still {
                mover.settle();
            }
            moving |= mover.step(seconds);
        }
        self.ink = Some(ink);
        if let Some((provider, at, offset)) = held {
            let (x, y) = self.on_glass(at);
            let (width, height) = (content.width(), self.stage.value);
            if let Some(mover) = self.movers.get_mut(&provider) {
                let reach = 52.0 * mover.place().scale + 9.0;
                let within = |v: f64, limit: f64| v.clamp(reach, (limit - reach).max(reach));
                mover.hold(within(x + offset.0, width), within(y + offset.1, height));
            }
            moving = true;
        }
        self.left_of_dials = self.dials_left();
        self.is_loose = moving || pull.is_some();
        self.is_loose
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

    pub fn wear(&mut self, festival: Option<Festival>) {
        // A festival that begins while the card lies there gets its entrance too.
        if festival.is_some_and(|f| self.festival.is_none_or(|old| old.name != f.name)) {
            self.dressed_at = Instant::now();
            self.move_on();
        }
        self.festival = festival;
    }

    /// Ask for frames; `step` says when nothing moves any more.
    pub fn move_on(&mut self) {
        if !self.is_moving {
            self.is_moving = true;
            self.last_step = Instant::now();
        }
    }

    pub fn is_moving(&self) -> bool {
        self.is_moving
    }

    /// Take a new picture of what lies behind. Before a panel first shows, nothing needs leaving out.
    pub fn look_behind(&mut self, content: &Content, on_screen: bool) {
        if self.pinned && content.rings_only { return; }
        let (width, height) = content.largest();
        let Anchor { x, y, from_right, grows_up } = self.visible_anchor();
        let left = if from_right { x - self.pixels(width) } else { x };
        let top = if grows_up { y - self.pixels(height) } else { y };
        self.look((left, top), (width, height), self.scale, on_screen);
    }

    /// The whole screen behind the card, for a card that is about to move across it.
    fn look_around(&mut self, screen: &Screen) {
        let full = screen.full;
        let size = ((full.right - full.left) as f64 / self.scale, (full.bottom - full.top) as f64 / self.scale);
        self.look((full.left, full.top), size, self.scale, true);
        self.move_on();
    }

    fn look(&mut self, (left, top): (i32, i32), size: (f64, f64), scale: f64, on_screen: bool) {
        let margin = (MARGIN * scale).round() as i32;
        let at = (left - margin, top - margin);
        let picture = if on_screen { backdrop_behind(self.window, at, size, scale) } else { backdrop(at, size, scale) };
        // Mostly nothing has changed back there, and then there is nothing to draw.
        if picture.is_some() && (self.behind != (at, scale) || !picture.as_ref().zip(self.backdrop.as_ref()).is_some_and(|(a, b)| a.is_like(b))) {
            self.backdrop = picture;
            self.behind = (at, scale);
            self.renew();
        }
    }

    pub fn forget_backdrop(&mut self) {
        self.backdrop = None;
        self.renew();
    }

    /// Draw the glass itself again.
    pub fn repaint(&mut self) {
        self.renew();
    }

    fn renew(&mut self) {
        (self.sheet, self.still) = (None, None);
    }

    /// Once nothing has changed for a while, let go of all pixels. The next change draws them again.
    pub fn rest(&mut self) {
        if self.is_moving || self.is_held() || self.is_carried() || self.is_open || self.drawn_at.elapsed().as_secs() < 10 {
            return;
        }
        if let Some(still) = self.sheet.take().and_then(Sheet::rest) {
            (self.still, self.picture, self.ink) = (Some(still), None, None);
        }
    }

    /// Move one value toward its target. Returns whether it is still on its way.
    fn ease(&mut self, what: &'static str, whose: &str, from: f64, to: f64, speed: f64, seconds: f64) -> bool {
        let spring = self.springs.entry((what, whose.to_owned())).or_insert_with(|| Spring::new(from, speed));
        spring.target = to;
        if reduce_motion() {
            spring.settle();
        }
        let moving = !spring.is_resting();
        spring.step(seconds);
        moving
    }

    fn value(&self, what: &'static str, whose: &str) -> Option<f64> {
        self.springs.get(&(what, whose.to_owned())).map(|s| s.value)
    }

    // A ring moves for one reason at a time, and the more useful reason wins:
    // 1. Its number changed. It goes from what you last saw to what is true now.
    // 2. Little is left. It swells once, slowly.
    // 3. A reset has filled it. Its marks fly off once; a short window only sends a light round.
    // 4. You asked for a refresh. A light goes round until the answer is in.
    // 5. It is a festival. One soft light after opening, or until you click.
    // With nothing to say, nothing moves.

    /// Move everything one frame further.
    pub fn step(&mut self, content: &Content) {
        let still = reduce_motion();
        let now = Instant::now();
        let seconds = now.duration_since(self.last_step).as_secs_f64().min(0.05);
        self.last_step = now;

        if self.clock_until.is_some_and(|until| until <= now) {
            self.clock_until = None;
            self.springs.retain(|(_, whose), _| !whose.ends_with("-clock"));
        }
        let is_clock = self.clock_until.is_some();
        let mut moving = is_clock || self.alpha() < 1.0;
        let zooming = self.zoom_motion.is_some();
        moving |= self.step_zoom(seconds, still);
        moving |= self.appearance.is_some();
        moving |= self.arrange(content, seconds);
        moving |= self.slide_on(seconds);
        // Ctrl can be pressed or released without a mouse move. Re-evaluate the
        // target now, and while an opening/closing detail is changing size.
        if let Some((at, screen, zoom)) = self.carry.as_ref().filter(|c| c.is_moving).and_then(|c| c.last) {
            let landing = self.landing(at, &screen, zoom, content);
            if let Some(c) = &mut self.carry {
                c.landing = Some(landing);
            }
        }
        let is_caught = self.carry.as_ref().is_some_and(|c| c.is_moving && c.landing.is_some_and(|l| l.is_caught()));
        moving |= self.ease("mark", "", 0.0, is_caught as u8 as f64, 40.0, seconds);
        let is_dragging = self.is_dragging();

        self.extra.target = self.reach(content);
        if still {
            self.extra.settle();
        }
        moving |= !self.extra.is_resting();
        self.extra.step(seconds);
        if self.temporary_detail && !self.is_open && self.extra.is_resting() && self.width.is_resting() && self.stage.is_resting() {
            self.detail = None;
            self.temporary_detail = false;
        }
        // Layout and detail springs can outgrow the frame that fit before the animation.
        // The drag preview and landing slide own the position until the drop completes.
        if (self.pinned || zooming) && !self.is_held() && !self.is_carried() {
            self.keep_inside();
        }

        let since_warning = now.duration_since(self.warned).as_secs_f64();
        let is_warning = !still && !is_clock && !self.low.is_empty() && since_warning < 3.0;
        let is_searching = !still && content.asked;
        let is_party = !still && self.festival.is_some() && !self.has_news && !is_dragging && !is_searching && !is_clock && !self.is_open
            && now.duration_since(self.dressed_at).as_secs_f64() < PLAY_TIME - 0.6;
        moving |= is_warning || is_searching || is_party;
        moving |= self.ease("party", "", 0.0, is_party as u8 as f64, 6.0, seconds);
        moving |= self.ease("search", "", 0.0, is_searching as u8 as f64, 8.0, seconds);
        let (party, search) = (self.value("party", "").unwrap_or(0.0), self.value("search", "").unwrap_or(0.0));
        self.glow = Glow {
            party,
            party_phase: self.glow.party_phase + seconds * party,
            search,
            search_phase: if search > 0.0 { self.glow.search_phase + seconds } else { 0.0 },
            warning: if is_warning { Glow::swell(since_warning) } else { 0.0 },
            ..Glow::default()
        };

        let chosen = self.detail.filter(|_| self.is_open && !is_clock).map(|i| content.readings[i].id.clone());
        let mut arrived = Vec::new();
        for (i, dial) in self.dials(content).into_iter().enumerate() {
            let mut near = true;
            for (ring, hand) in dial.hands.iter().enumerate() {
                let target = hand.remaining.unwrap_or(0.0);
                let from = if is_clock { 0.0 } else { content.seen.borrow().get(&hand.id).copied().unwrap_or(0.0) };
                let level = self.ease("level", &hand.id, from, target, 8.0, seconds);
                let refills = level && target >= 95.0 && content.seen.borrow().get(&hand.id).is_some_and(|seen| target - seen >= 5.0);
                if refills && !is_clock && self.cheers.iter().all(|c| c.provider != dial.provider) {
                    self.cheers.push_back(Cheer { provider: dial.provider.clone(), reset: None, ring, begun: None });
                }
                near &= self.value("level", &hand.id).is_some_and(|v| (v - target).abs() < 0.7);
                moving |= level;
                if !level && !is_clock && hand.remaining.is_some() {
                    content.seen.borrow_mut().insert(hand.id.clone(), target);
                }
            }
            if near && !is_clock && !is_dragging {
                arrived.push((dial.provider.clone(), dial.hands.iter().any(is_full)));
            }
            let presence = if chosen.as_ref().is_none_or(|c| *c == dial.provider) { 1.0 } else { 0.86 };
            moving |= self.ease("presence", &dial.provider, 1.0, presence, 16.0, seconds);
            // A dial gives way while it is pressed.
            let is_pressed = self.grab.as_ref().is_some_and(|g| !g.is_drag && g.provider == dial.provider);
            let lift = if is_pressed { -1.0 } else if self.hovered == Some(i) && !is_dragging { 1.0 } else { 0.0 };
            moving |= self.ease("lift", &dial.provider, 0.0, lift, 20.0, seconds);
            let is_held = self.grab.as_ref().is_some_and(|g| g.is_drag && g.provider == dial.provider);
            // On its way to another column a dial leaves its words behind, or they would run into the others'.
            let is_far = !is_held && self.movers.get(&dial.provider).is_some_and(Mover::is_far);
            moving |= self.ease("away", &dial.provider, 0.0, is_far as u8 as f64, if is_far { 30.0 } else { 16.0 }, seconds);
            moving |= self.ease("held", &dial.provider, 0.0, is_held as u8 as f64, 20.0, seconds);
        }
        moving |= self.globe.is_some();
        moving |= self.celebrate(&arrived, still);
        let handle = (self.on_edge || self.pull.is_some()) as u8 as f64;
        moving |= self.carry.is_some() || self.stretch.is_some();
        moving |= self.ease("handle", "", 0.0, handle, 16.0, seconds);
        let corner = if self.stretch.is_some() { 1.0 } else if self.on_corner { 0.8 } else if self.is_near && !is_dragging { 0.35 } else { 0.0 };
        moving |= self.ease("corner", "", 0.0, corner, 16.0, seconds);
        moving |= self.ease("detail", "", 1.0, 1.0, 16.0, seconds);
        moving |= self.ease("dots", "", 0.0, (self.is_near || self.pull.is_some()) as u8 as f64, 14.0, seconds);
        for (what, button) in [("refresh", Hit::Refresh), ("more", Hit::More)] {
            moving |= self.ease("over", what, 0.0, (self.is_open && self.over == Some(button)) as u8 as f64, 18.0, seconds);
        }
        self.follow_light(content, still);
        self.before = self.before.take().filter(|(_, since)| !still && since.elapsed().as_secs_f64() < GO_OVER);
        // The arrow turns until the answer is in, and then finishes its round.
        if is_searching {
            self.spin = (self.spin + 5.0 * seconds) % TAU;
        } else if self.spin > 0.0 {
            self.spin = if still || self.spin + 5.0 * seconds >= TAU { 0.0 } else { self.spin + 5.0 * seconds };
        }
        moving |= self.before.is_some() || self.spin > 0.0;
        self.is_moving = moving;
    }

    /// Take the celebrations one after the other. `arrived` lists the dials whose rings
    /// have come to rest, and whether any is full. Returns whether there is more to come.
    fn celebrate(&mut self, arrived: &[(String, bool)], still: bool) -> bool {
        let Some(cheer) = self.cheers.front_mut() else { return false };
        let is_over = match cheer.begun {
            Some(_) => cheer.time() >= cheer.length(),
            None => match arrived.iter().find(|(provider, _)| *provider == cheer.provider) {
                Some((_, true)) if !still => {
                    cheer.begun = Some(Instant::now());
                    false
                }
                Some(_) => true,
                None => still,
            },
        };
        if is_over {
            self.cheers.pop_front();
        }
        true
    }

    /// Skip whatever would move, for a panel that is simply there.
    pub fn settle(&mut self, content: &Content) {
        let seen = self.dials(content).into_iter().flat_map(|d| d.hands).filter_map(|h| Some((h.id, h.remaining?)));
        content.seen.borrow_mut().extend(seen);
    }

    fn alpha(&self) -> f64 {
        if self.pinned || reduce_motion() { 1.0 } else { (0.1 + self.shown_at.elapsed().as_secs_f64() / FADE).min(1.0) }
    }

    fn size(&self) -> (f64, f64) {
        (whole(self.width.value, self.scale), whole(self.stage.value + self.extra.value, self.scale))
    }

    fn cheering(&self) -> Option<&Cheer> {
        self.cheers.front().filter(|c| c.begun.is_some() && self.clock_until.is_none())
    }

    /// The marks of a dial that was filled up fly off over the desktop.
    fn throw_confetti(&mut self) {
        let thrown = self.cheering().filter(|c| c.reset.is_some()).map(|c| (c.provider.clone(), Confetti { time: c.time() }));
        let Some((provider, confetti)) = thrown.filter(|_| self.alpha() == 1.0) else {
            self.sky = None;
            return;
        };
        let Some(place) = self.movers.get(&provider).map(Mover::place) else { return };
        // A small dial throws pieces large enough to see.
        let zoom = place.scale.max(0.8) * self.scale;
        let [left, up, right, down] = Sky::REACH.map(|v| (v * zoom).round());
        let sky = self.sky.take().filter(|s| (s.picture.width, s.picture.height) == ((left + right) as usize, (up + down) as usize));
        let is_new = sky.is_none();
        let Some(mut sky) = sky.or_else(|| Sky::new(((left + right) as usize, (up + down) as usize))) else { return };
        let mut canvas = Canvas::new(sky.picture.width, sky.picture.height);
        scatter(&mut canvas, confetti, &provider, (left, up), zoom);
        sky.picture.pixels_mut().copy_from_slice(&canvas.pixels);
        let (x, y) = self.corner();
        let at = |start: i32, points: f64, before: f64| start + (points * self.scale - before).round() as i32;
        present(sky.window, &sky.picture, at(x, place.x + self.left_of_dials, left), at(y, place.y, up), 1.0, Some(canvas.area()));
        if is_new {
            self.lay_over(&sky);
        }
        self.sky = Some(sky);
    }

    /// Right above the card, wherever that is among the windows.
    fn lay_over(&self, sky: &Sky) {
        let keep = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
        unsafe {
            if self.is_above() {
                SetWindowPos(sky.window, HWND_TOPMOST, 0, 0, 0, 0, keep | SWP_SHOWWINDOW);
            } else {
                SetWindowPos(sky.window, HWND_BOTTOM, 0, 0, 0, 0, keep | SWP_SHOWWINDOW);
                SetWindowPos(self.window, HWND_BOTTOM, 0, 0, 0, 0, keep);
            }
        }
    }

    /// The card is a snow globe: shaking it stirs up what the day has to offer.
    fn shake(&mut self) {
        if reduce_motion() {
            return;
        }
        let begun = Instant::now();
        match &mut self.globe {
            Some((_, since)) => *since = begun,
            None => {
                let (width, height) = self.size();
                self.globe = Sky::new((self.pixels(width) as usize, self.pixels(height) as usize)).map(|sky| (sky, begun));
            }
        }
        self.move_on();
    }

    fn stir_globe(&mut self, content: &Content) {
        let Some((mut sky, begun)) = self.globe.take() else { return };
        let time = begun.elapsed().as_secs_f64();
        let (left, top) = self.corner();
        let (width, height) = self.size();
        let size = (self.pixels(width) as usize, self.pixels(height) as usize);
        let is_new = !unsafe { IsWindowVisible(sky.window) != 0 };
        if time >= Flake::TIME || ((sky.picture.width, sky.picture.height) != size && !sky.resize(size)) {
            return;
        }
        let mut canvas = Canvas::new(size.0, size.1);
        let mut ink = self.ink.take().unwrap_or_else(|| Ink::new(Fonts::default(), self.scale));
        let festival = self.festival.unwrap_or_default();
        stir(&mut canvas, &festival, &content.shown(), time, self.scale, &mut ink);
        self.ink = Some(ink);
        canvas.clip_to_glass(self.scale);
        sky.picture.pixels_mut().copy_from_slice(&canvas.pixels);
        present(sky.window, &sky.picture, left, top, 1.0, Some(canvas.area()));
        if is_new {
            self.lay_over(&sky);
        }
        self.globe = Some((sky, begun));
    }

    /// The light on each ring of a dial.
    fn glows(&self, dial: &Dial) -> Vec<Glow> {
        let mut glows = vec![self.glow; dial.hands.len()];
        if let Some(cheer) = self.cheering().filter(|c| c.provider == dial.provider) {
            if cheer.reset.is_some() {
                let flash = Confetti { time: cheer.time() }.flash();
                dial.hands.iter().zip(&mut glows).filter(|(h, _)| is_full(h)).for_each(|(_, g)| g.flash = flash);
            } else {
                glows[cheer.ring.min(dial.hands.len() - 1)].sweep = cheer.time() / SWEEP_TIME * (MARKS as f64 + 18.0);
            }
        }
        glows
    }

    /// Hand `use_scene` everything on the panel right now.
    fn scene<T>(&self, content: &Content, use_scene: impl FnOnce(Scene) -> T) -> T {
        let dials = self.dials(content);
        let left = self.dials_left();
        let placed = |mut place: layout::Place| {
            place.x += left;
            place
        };
        let pose = |d: &Dial| Pose {
            levels: d.hands.iter().map(|h| self.value("level", &h.id).or(h.remaining).unwrap_or(0.0)).collect(),
            presence: self.value("presence", &d.provider).unwrap_or(1.0),
            // A dial in the hand comes a little closer still.
            lift: self.value("lift", &d.provider).unwrap_or(0.0) + 1.7 * self.value("held", &d.provider).unwrap_or(0.0),
            rows: 1.0 - self.value("held", &d.provider).unwrap_or(0.0).max(self.value("away", &d.provider).unwrap_or(0.0)).clamp(0.0, 1.0),
            glows: self.glows(d),
            place: placed(self.movers.get(&d.provider).map_or_else(|| layout::place(Layout::Ring, 0, 1, 1, 0.0, Dress::default()), Mover::place)),
        };
        let held = self.grab.as_ref().filter(|g| g.is_drag);
        let lit = self.lit.clone().or_else(|| content.lit());
        use_scene(Scene {
            rings_only: self.pinned && content.rings_only,
            ring_colors: content.ring_colors,
            readings: content.readings,
            poses: &dials.iter().map(pose).collect::<Vec<_>>(),
            dials: &dials,
            size: self.size(),
            stage: self.stage.value,
            layout: content.layout(),
            left,
            across: self.across.value,
            open_width: content.open_width(),
            is_loose: self.is_loose,
            held: held.and_then(|g| dials.iter().position(|d| d.provider == g.provider)),
            handle: self.value("handle", "").unwrap_or(0.0).max(0.0),
            corner: self.value("corner", "").unwrap_or(0.0).max(0.0),
            grows_up: self.anchor.grows_up,
            from_right: self.anchor.from_right,
            detail: self.detail,
            clarity: self.value("detail", "").unwrap_or(1.0),
            is_open: self.is_open,
            focus: self.focus,
            updated: &if content.refreshing { "正在更新".to_owned() } else { updated_text(content.state, self.detail.map_or("", |i| &content.readings[i].id), now()) },
            failure: content.failure,
            is_clock: self.clock_until.is_some(),
            festival: self.festival,
            lit: lit.as_deref(),
            before: self.before.as_ref().map(|(old, since)| {
                let left = 1.0 - (since.elapsed().as_secs_f64() / GO_OVER).min(1.0);
                (old.as_slice(), 1.0 - left * left * left)
            }),
            dots: self.value("dots", "").unwrap_or(0.0).clamp(0.0, 1.0),
            over: ["refresh", "more"].map(|b| self.value("over", b).unwrap_or(0.0).clamp(0.0, 1.0)),
            spin: self.spin,
            age: if self.glow.party > 0.0 { self.dressed_at.elapsed().as_secs_f64() } else { PLAY_TIME },
        })
    }

    /// Put the present moment on screen, drawing only what changed.
    pub fn draw(&mut self, content: &Content) {
        self.follow_light(content, false);
        let size = self.size();
        let (width, height) = pixel_size(size, self.scale);
        let margin = self.pixels(MARGIN);
        let (left, top) = self.corner();
        if self.backdrop.is_none() {
            // Keep the requested material when capturing the backdrop is unavailable.
            self.backdrop = Some(Backdrop::fallback(content.tint));
        }
        if let Some(b) = &mut self.backdrop {
            let ((x, y), scale) = self.behind;
            let view = (((left - margin - x) as f64 / scale, (top - margin - y) as f64 / scale), self.scale / scale, content.tint);
            // While the card is carried, everything behind it moves.
            if (self.carry.is_some() || self.slide.is_some() || self.stretch.is_some() || b.tint != content.tint) && (b.offset, b.zoom, b.tint) != view {
                (self.sheet, self.still) = (None, None);
            }
            (b.offset, b.zoom, b.tint) = view;
        }
        let place = (left - margin, top - margin, self.alpha());
        let mut ink = self.ink.take().unwrap_or_else(|| Ink::new(Fonts::default(), self.scale));
        ink.style = content.text_style;
        if let Some(still) = self.still.take() {
            if place == self.shown && self.scene(content, |s| s.is_same(&mut ink, &still)) {
                (self.still, self.ink) = (Some(still), Some(ink));
                return;
            }
        }
        if self.picture.as_ref().is_none_or(|p| (p.width, p.height) != (width, height)) {
            self.picture = Picture::new(width, height);
        }
        // Taken out while the scene borrows the rest of the panel.
        let Some(mut picture) = self.picture.take() else { return };
        let mut sheet = self.sheet.take();
        let touched = self.scene(content, |s| {
            s.paint(&mut ink, self.backdrop.as_ref(), &mut sheet, picture.pixels_mut())
        });
        (self.ink, self.sheet) = (Some(ink), sheet);

        let mut touched = touched;
        let mut did_fade = false;
        if let Some(fade) = &mut self.appearance {
            let progress = (fade.started.elapsed().as_secs_f64() / APPEARANCE_TIME).min(1.0);
            let same = (fade.composed.width, fade.composed.height) == (width, height);
            if progress < 1.0 && same && !reduce_motion() {
                crate::motion::blend_pixels(&fade.source, picture.pixels(), fade.composed.pixels_mut(), progress);
                present(self.window, &fade.composed, place.0, place.1, place.2,
                    Some(Area { left: 0, top: 0, right: width, bottom: height }));
                (self.shown, self.drawn_at) = (place, Instant::now());
                did_fade = true;
            } else {
                // Do not leave a ghost of the previous geometry, or skip the final unblended frame.
                self.appearance = None;
                touched = Some(Area { left: 0, top: 0, right: width, bottom: height });
            }
        }
        if !did_fade && (touched.is_some() || place != self.shown) {
            present(self.window, &picture, place.0, place.1, place.2, touched);
            (self.shown, self.drawn_at) = (place, Instant::now());
        }
        self.picture = Some(picture);
        self.throw_confetti();
        self.stir_globe(content);
        self.draw_mark();
    }

    /// What lies at a point given in pixels from the window's corner.
    pub fn hit(&self, content: &Content, x: i32, y: i32) -> Hit {
        self.scene(content, |s| s.hit(x as f64 / self.scale, y as f64 / self.scale))
    }

    /// Which corner stays put depends on where the card is. Below, details open under the dials as long as there is room.
    fn lean(&mut self, height: f64) {
        let glass = self.frame();
        let from_right = glass.left + glass.right > self.work.left + self.work.right;
        let below = self.work.bottom - glass.top;
        let above = glass.bottom - self.work.top;
        let grows_up = self.pixels(height) > below && above > below;
        self.anchor = Anchor {
            x: if from_right { glass.right } else { glass.left },
            y: if grows_up { glass.bottom } else { glass.top },
            from_right,
            grows_up,
        };
    }

    /// Bring a pinned card back to where it was put, as far as this screen has room for it.
    pub fn return_to(&mut self, place: &Place, screen: &Screen, zoom: f64, content: &Content) {
        let before = (self.anchor, self.scale);
        self.anchor = place.on(screen);
        self.fit_on(screen, zoom, content);
        if (self.anchor, self.scale) != before {
            self.move_on();
        }
    }

    /// Keep a pinned card on its screen, at the size that was chosen for it.
    pub fn fit_on(&mut self, screen: &Screen, zoom: f64, content: &Content) {
        self.dpi = screen.scale;
        self.work = screen.work;
        self.resize(content.zoom_on(screen, zoom));
        self.keep_inside();
        if !self.is_open && !self.temporary_detail {
            self.lean(content.deepest(content.open_width()));
        }
    }

    fn keep_inside(&mut self) {
        if !self.temporary_detail {
            self.anchor = self.fitted_anchor();
        }
    }
}

impl Drop for Panel {
    fn drop(&mut self) {
        unsafe { DestroyWindow(self.window) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(left: i32, right: i32, bottom: i32, scale: f64) -> Screen {
        let area = RECT { left, top: 0, right, bottom };
        Screen { full: area, work: area, scale, device: [0; 32] }
    }

    #[test]
    fn pinned_frames_stay_in_the_work_area_while_growing() {
        let run = |screen: Screen, count: usize, x, y, change_layout: bool| {
            let now = crate::when::now();
            let mut state = crate::refresh::demo(now);
            state.providers.retain(|p| p.id == "claude" || (count == 2 && p.id == "codex"));
            state.events.clear();
            let readings = crate::view::shown(crate::view::readings_for(Some(&state), now, "gemini"));
            assert_eq!(readings.len(), count);
            let look = RefCell::new(Arrangement::default());
            let content = Content {
                readings: &readings, state: Some(&state), refreshing: false, asked: false, failure: None,
                seen: &RefCell::new(HashMap::new()), look: &look, tint: Tinge { clear: 1, mood: Mood::Deep },
                follows: false, rings_only: false, text_style: Default::default(), ring_colors: &HashMap::new(),
            };
            let mut p = Panel::new(std::ptr::null_mut(), true, Anchor { x, y, ..Default::default() }, &screen, 1.0, &content);
            p.fit_on(&screen, 1.0, &content);
            let closed = p.frame();
            if change_layout {
                look.borrow_mut().choose(Layout::Hero, |_| 0.0);
                p.move_on();
            } else {
                p.toggle(0, &content);
            }
            let work = screen.work;
            for _ in 0..80 {
                p.last_step = Instant::now() - std::time::Duration::from_millis(30);
                p.step(&content);
                let r = p.frame();
                assert!(r.left >= work.left && r.right <= work.right && r.top >= work.top && r.bottom <= work.bottom);
            }
            let r = p.frame();
            if change_layout {
                assert!(r.right - r.left > closed.right - closed.left);
            } else {
                assert!(r.bottom - r.top > closed.bottom - closed.top);
                if closed.top + r.bottom - r.top <= work.bottom {
                    assert_eq!(r.top, closed.top);
                }
            }
        };
        run(screen(0, 1920, 984, 2.0), 1, 100, 160, false);
        run(screen(0, 1280, 648, 1.5), 1, 100, 100, false);
        run(screen(0, 1920, 984, 2.0), 2, 100, 160, false);
        run(screen(-1080, 0, 1824, 2.0), 2, -900, 200, true);
    }

    #[test]
    fn a_pinned_detail_keeps_the_closed_position_after_click_timeout_and_reload() {
        let now = crate::when::now();
        let mut state = crate::refresh::demo(now);
        state.providers.retain(|p| p.id == "claude");
        state.events.clear();
        let readings = crate::view::shown(crate::view::readings_for(Some(&state), now, "gemini"));
        let content = Content {
            readings: &readings, state: Some(&state), refreshing: false, asked: false, failure: None,
            seen: &RefCell::new(HashMap::new()), look: &RefCell::new(Arrangement::default()),
            tint: Tinge { clear: 1, mood: Mood::Deep }, follows: false, rings_only: false,
            text_style: Default::default(), ring_colors: &HashMap::new(),
        };
        let animate = |p: &mut Panel, steps| {
            for _ in 0..steps {
                p.last_step = Instant::now() - std::time::Duration::from_millis(30);
                p.step(&content);
            }
        };
        let bounds = |p: &Panel| {
            let r = p.frame();
            (r.left, r.top, r.right, r.bottom)
        };
        for (display, x, y) in [
            (screen(0, 1920, 984, 2.0), 940, 160),
            (screen(0, 1920, 984, 2.0), 100, 220),
            (screen(-1280, 0, 648, 1.5), -1180, 100),
        ] {
            let mut p = Panel::new(std::ptr::null_mut(), true, Anchor { x, y, ..Default::default() }, &display, 1.0, &content);
            p.fit_on(&display, 1.0, &content);
            let initial = bounds(&p);
            let click = |p: &mut Panel| {
                let r = p.frame();
                let at = POINT { x: r.left + 100, y: r.top + 100 };
                p.grab(0, at, &content);
                p.drag_to(at, &display, 1.0, &content);
                let dial = p.release(&content).unwrap();
                p.toggle(dial, &content);
                p.fit_on(&display, 1.0, &content);
            };
            for (timeout, frames) in [(false, 60), (true, 60), (false, 3)] {
                click(&mut p);
                animate(&mut p, frames);
                assert!(p.is_open() && p.frame().bottom - p.frame().top > initial.3 - initial.1);
                if timeout { p.close(&content); } else { click(&mut p); }
                let place = Place::of(p.anchor, &display);
                animate(&mut p, 60);
                assert_eq!(bounds(&p), initial);
                p.return_to(&place, &display, 1.0, &content);
                assert_eq!(bounds(&p), initial);
            }

            // Changing display while open must honor the new screen's saved corner.
            let place = Place::of(p.anchor, &display);
            let other = screen(-2560, 0, 1400, 1.25);
            click(&mut p);
            animate(&mut p, 60);
            p.return_to(&place, &other, 1.0, &content);
            p.close(&content);
            animate(&mut p, 60);
            let restored = bounds(&p);
            p.return_to(&place, &other, 1.0, &content);
            assert_eq!(bounds(&p), restored);
            p.return_to(&place, &display, 1.0, &content);
            assert_eq!(bounds(&p), initial);

            // A real drag follows the visible glass and commits the guide's closed position.
            click(&mut p);
            animate(&mut p, 60);
            let open = p.frame();
            let at = POINT { x: open.left + 50, y: open.top + 50 };
            p.carry(at, None, &display, true);
            p.drag_to(POINT { x: at.x + 50, y: at.y - 30 }, &display, 1.0, &content);
            assert_eq!((p.frame().left, p.frame().top), (open.left + 50, open.top - 30));
            let expected = p.carry.as_ref().unwrap().landing.unwrap().card;
            assert!(p.release(&content).is_none());
            animate(&mut p, 60);
            assert!(p.has_landed());
            p.fit_on(&display, 1.0, &content);
            let moved = Place::of(p.anchor, &display);
            p.close(&content);
            animate(&mut p, 60);
            p.return_to(&moved, &display, 1.0, &content);
            assert_eq!(bounds(&p), (expected.left, expected.top, expected.right, expected.bottom));
        }
    }

    #[test]
    fn high_dpi_details_fit_even_when_sixty_percent_is_too_large() {
        let now = crate::when::now();
        let mut state = crate::refresh::demo(now);
        state.providers.retain(|p| p.id == "claude" || p.id == "codex");
        state.events.clear();
        let readings = crate::view::shown(crate::view::readings_for(Some(&state), now, "gemini"));
        let content = Content {
            readings: &readings, state: Some(&state), refreshing: false, asked: false, failure: None,
            seen: &RefCell::new(HashMap::new()), look: &RefCell::new(Arrangement::default()),
            tint: Tinge { clear: 1, mood: Mood::Deep }, follows: false, rings_only: false,
            text_style: Default::default(), ring_colors: &HashMap::new(),
        };
        let preferred = 1.25;
        let desktop = screen(0, 3840, 2064, 2.0);
        assert_eq!(content.zoom_on(&desktop, preferred), preferred);
        // When only the margins would be clipped, keep the familiar minimum.
        assert_eq!(content.zoom_on(&screen(-640, 0, 1600, 2.0), preferred), 0.6);
        let narrow = screen(-600, 0, 1600, 2.0);
        assert_eq!((content.zoom_on(&narrow, preferred) * narrow.scale * WIDTH).round(), 600.0);
        for display in [screen(0, 1280, 600, 2.5), screen(-1366, 0, 624, 3.0)] {
            let work = display.work;
            let anchor = Anchor { x: work.left + 100, y: 100, ..Default::default() };
            let mut panel = Panel::new(std::ptr::null_mut(), true, anchor, &display, preferred, &content);
            panel.fit_on(&display, preferred, &content);
            panel.toggle(0, &content);
            for _ in 0..80 {
                panel.last_step = Instant::now() - std::time::Duration::from_millis(30);
                panel.step(&content);
                let r = panel.frame();
                assert!(r.left >= work.left && r.right <= work.right && r.top >= work.top && r.bottom <= work.bottom,
                    "at {}x, card bottom {} must fit above {}", display.scale, r.bottom, work.bottom);
            }
            panel.fit_on(&desktop, preferred, &content);
            assert_eq!(panel.zoom(), preferred);
        }
        for invalid in [screen(0, 1, 1, 3.0), screen(0, 0, 0, 2.0), screen(10, 0, -10, 2.0)] {
            let zoom = content.zoom_on(&invalid, preferred);
            assert!(zoom.is_finite() && zoom > 0.0);
        }
    }

    #[test]
    fn hiding_the_open_provider_restores_the_same_place_as_closing_first() {
        let now = crate::when::now();
        let mut state = crate::refresh::demo(now);
        state.providers.retain(|p| p.id == "claude" || p.id == "codex");
        state.events.clear();
        let readings = crate::view::shown(crate::view::readings_for(Some(&state), now, "gemini"));
        assert_eq!(readings.len(), 2);
        let animate = |p: &mut Panel, content: &Content, frames| {
            for _ in 0..frames {
                p.last_step = Instant::now() - std::time::Duration::from_millis(30);
                p.step(content);
            }
        };
        let position = |display: &Screen, x, y, frames, close_first: bool| {
            let mut content = Content {
                readings: &readings, state: Some(&state), refreshing: false, asked: false, failure: None,
                seen: &RefCell::new(HashMap::new()), look: &RefCell::new(Arrangement::default()),
                tint: Tinge { clear: 1, mood: Mood::Deep }, follows: false, rings_only: false,
                text_style: Default::default(), ring_colors: &HashMap::new(),
            };
            let anchor = Anchor { x, y, ..Default::default() };
            let mut p = Panel::new(std::ptr::null_mut(), true, anchor, display, 1.0, &content);
            p.fit_on(display, 1.0, &content);
            let saved = Place::of(p.anchor, display);
            p.toggle(0, &content);
            animate(&mut p, &content, frames);
            let other = 1 - p.detail.unwrap();
            if close_first {
                p.close(&content);
                animate(&mut p, &content, 60);
            }
            let before = content.shown();
            content.readings = std::slice::from_ref(&readings[other]);
            p.remap(&readings, content.readings, &before, &content.shown());
            assert!(!p.is_open() && p.detail.is_none());
            p.return_to(&saved, display, 1.0, &content);
            animate(&mut p, &content, 60);
            assert!(!p.temporary_detail);
            let r = p.frame();
            (r.left, r.top, r.right, r.bottom)
        };
        for (display, x, y) in [(screen(0, 1920, 984, 2.0), 100, 160), (screen(0, 1280, 648, 1.5), 600, 200)] {
            let expected = position(&display, x, y, 60, true);
            for frames in [3, 60] {
                assert_eq!(position(&display, x, y, frames, false), expected);
            }
        }
    }

    #[test]
    fn a_card_keeps_its_distance_from_its_edges_on_another_screen() {
        let large = screen(0, 2560, 1400, 1.0);
        let corner = Anchor { x: 2544, y: 16, from_right: true, grows_up: false };
        let place = Place::of(corner, &large);
        assert_eq!(place.on(&large), corner);
        assert_eq!(place.on(&screen(0, 1024, 728, 1.0)), Anchor { x: 1008, ..corner });
        assert_eq!(place.on(&screen(0, 2560, 1400, 1.5)), Anchor { x: 2536, y: 24, ..corner });
        let low = Anchor { x: -1880, y: 1300, from_right: false, grows_up: true };
        let place = Place::of(low, &screen(-1920, 0, 1400, 1.25));
        assert_eq!(place.on(&screen(0, 1024, 728, 1.25)), Anchor { x: 40, y: 628, ..low });
    }

    #[test]
    fn cancelling_a_drag_keeps_the_open_detail_inside_until_it_lands() {
        let now = crate::when::now();
        let mut state = crate::refresh::demo(now);
        state.providers.retain(|p| p.id == "claude");
        state.events.clear();
        let mut readings = crate::view::shown(crate::view::readings_for(Some(&state), now, "gemini"));
        let line = readings[0].windows[0].clone();
        readings[0].notes.extend(vec![line; 12]);
        let content = Content {
            readings: &readings, state: Some(&state), refreshing: false, asked: false, failure: None,
            seen: &RefCell::new(HashMap::new()), look: &RefCell::new(Arrangement::default()),
            tint: Tinge { clear: 1, mood: Mood::Deep }, follows: false, rings_only: false,
            text_style: Default::default(), ring_colors: &HashMap::new(),
        };
        let display = screen(0, 1920, 984, 2.0);
        let step = |p: &mut Panel| {
            p.last_step = Instant::now() - std::time::Duration::from_millis(30);
            p.step(&content);
        };
        for y in [350, 450] {
            let anchor = Anchor { x: 800, y, ..Default::default() };
            let mut p = Panel::new(std::ptr::null_mut(), true, anchor, &display, 1.0, &content);
            p.fit_on(&display, 1.0, &content);
            let closed = p.corner();
            p.turn(Some(0), &content, true);
            let open = p.corner();
            assert_ne!(p.anchor, p.visible_anchor());
            let at = POINT { x: open.0 + 50, y: open.1 + 50 };
            p.carry(at, None, &display, true);
            p.drag_to(POINT { x: at.x + 40, y: at.y }, &display, 1.0, &content);
            assert_eq!(p.corner(), (open.0 + 40, open.1));
            p.cancel(&content);
            for _ in 0..60 {
                step(&mut p);
                let r = p.frame();
                assert!(r.left >= display.work.left && r.right <= display.work.right);
                assert!(r.top >= display.work.top && r.bottom <= display.work.bottom);
                if p.has_landed() { break; }
            }
            assert!(!p.is_carried());
            assert_eq!(p.corner(), open);
            p.close(&content);
            for _ in 0..60 { step(&mut p); }
            assert_eq!(p.corner(), closed);
        }
    }
}
