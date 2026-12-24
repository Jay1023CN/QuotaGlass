//! One glass panel on screen: where it sits, what is moving on it, and its pixels.

use crate::festival::{Festival, Shape, MARKS, PLAY_TIME};
use crate::layout::{self, Arrangement, DesktopSize, Layout, Mover, SPEED};
use crate::motion::{Confetti, Glow, Spring};
use crate::paint::*;
use crate::refresh::State;
use crate::system::{backdrop, backdrop_behind, present, reduce_motion, Screen};
use crate::text::{Fonts, Picture};
use crate::view::{clock_dials, updated_text, Dial, Hand, Reading};
use crate::when::{local, now};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const MINUTES: usize = 2;
const FADE: f64 = 0.16;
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
    height: f64,
    /// Between half dials at 0 and full ones at 1.
    to: Option<f64>,
    trail: Trail,
}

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
    /// The glass corner that stays put while the height changes, in screen pixels.
    pub left: i32,
    pub edge: i32,
    pub grows_up: bool,
    scale: f64,
    density: DesktopSize,
    /// The provider whose detail shows, also while it closes.
    detail: Option<usize>,
    is_open: bool,
    /// How far down the dials' part reaches, how far the glass goes on below it, and how wide it is.
    stage: Spring,
    extra: Spring,
    width: Spring,
    /// The right side stays put while the width changes.
    from_right: bool,
    movers: HashMap<String, Mover>,
    grab: Option<Grab>,
    pull: Option<Pull>,
    /// The dials are not at rest where they belong.
    is_loose: bool,
    on_edge: bool,
    hovered: Option<usize>,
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
    ink: Option<Ink>,
    backdrop: Option<Backdrop>,
    sheet: Option<Sheet>,
    picture: Option<Picture>,
    /// Where and how strongly the picture was last shown.
    shown: (i32, i32, f64),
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
}

/// The widest layout for this many dials.
pub fn widest(count: usize) -> f64 {
    if count > 1 { Layout::Hero } else { Layout::Ring }.width(count)
}

impl Content<'_> {
    fn failure_height(&self) -> f64 {
        if self.failure.is_some() { FAILURE } else { 0.0 }
    }

    fn layout(&self) -> Layout {
        self.look.borrow().layout(self.readings.len())
    }

    fn width(&self) -> f64 {
        self.layout().width(self.readings.len())
    }

    /// The providers shown, in the order they are laid out.
    fn shown(&self) -> Vec<String> {
        let mut shown: Vec<String> = self.readings.iter().map(|r| r.id.clone()).collect();
        self.look.borrow().sort(&mut shown, |p| p);
        shown
    }

    /// The most room any layout may take.
    fn largest(&self, scale: f64) -> (f64, f64) {
        let is_narrow = self.readings.len() < 3;
        let detail = self.readings.iter().map(|r| detail_height(r, is_narrow)).fold(0.0, f64::max);
        (whole(widest(self.readings.len()), scale), whole(Layout::Hero.height() + FAILURE + detail, scale))
    }
}

fn is_full(hand: &Hand) -> bool {
    hand.remaining.is_some_and(|r| r >= 95.0)
}

impl Panel {
    pub fn new(window: HWND, pinned: bool, screen: &Screen, density: DesktopSize, content: &Content) -> Self {
        let now = Instant::now();
        unsafe { SetTimer(window, MINUTES, 30_000, None) };
        let mut panel = Self {
            window, pinned, left: 0, edge: 0, grows_up: false, scale: density.screen_scale(screen.scale), density, detail: None, is_open: false,
            stage: Spring::new(content.layout().height(), SPEED), extra: Spring::new(content.failure_height(), 16.0),
            width: Spring::new(content.width(), SPEED), from_right: false, movers: HashMap::new(), grab: None, pull: None,
            is_loose: false, on_edge: false, hovered: None, focus: None, springs: HashMap::new(), glow: Glow::default(), cheers: VecDeque::new(),
            low: HashSet::new(), warned: now, has_news: false, is_moving: true, last_step: now, shown_at: now,
            clock_until: None, festival: None, ink: None, backdrop: None, sheet: None,
            picture: None, shown: (0, 0, 0.0),
        };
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

    /// Look at new readings: a ring that just ran low blinks.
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
        self.is_open = detail.is_some();
        self.detail = detail.or(self.detail);
        if at_once {
            self.extra = Spring::new(self.reach(content), 16.0);
        }
        self.move_on();
    }

    /// How far below the dials the glass should go.
    fn reach(&self, content: &Content) -> f64 {
        let detail = self.detail.filter(|_| self.is_open).map_or(0.0, |i| {
            detail_height(&content.readings[i], content.readings.len() < 3 && content.layout() != Layout::Hero)
        });
        detail + content.failure_height()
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

    pub fn hover(&mut self, over: Hit) {
        let dial = if let Hit::Dial(i) = over { Some(i) } else { None };
        if (self.hovered, self.on_edge) != (dial, over == Hit::Edge) {
            (self.hovered, self.on_edge) = (dial, over == Hit::Edge);
            self.move_on();
        }
    }

    // ---- Dragging ----

    /// The button went down on a dial.
    pub fn grab(&mut self, i: usize, at: POINT, content: &Content) {
        let Some(dial) = self.dials(content).into_iter().nth(i).filter(|_| self.clock_until.is_none()) else { return };
        let Some(place) = self.movers.get(&dial.provider).map(Mover::place) else { return };
        let (x, y) = self.on_glass(at, content);
        self.grab = Some(Grab {
            provider: dial.provider,
            start: at,
            offset: (place.x - x, place.y - y),
            is_drag: false,
            before: content.look.borrow().clone(),
            trail: Trail::new(at),
        });
    }

    /// The button went down on the free edge.
    pub fn pull(&mut self, at: POINT) {
        self.pull = Some(Pull { start: at, height: self.stage.value, to: None, trail: Trail::new(at) });
    }

    /// Something follows the pointer, or will once it moves.
    pub fn is_held(&self) -> bool {
        self.grab.is_some() || self.pull.is_some()
    }

    pub fn is_dragging(&self) -> bool {
        self.pull.is_some() || self.grab.as_ref().is_some_and(|g| g.is_drag)
    }

    pub fn drag_to(&mut self, at: POINT) {
        if let Some(g) = &mut self.grab {
            g.trail.add(at);
            let far = ((at.x - g.start.x) as f64).hypot((at.y - g.start.y) as f64);
            if !g.is_drag && far >= 5.0 * self.scale {
                g.is_drag = true;
                self.hovered = None;
            }
        }
        if let Some(p) = &mut self.pull {
            p.trail.add(at);
            // An edge that is above the dials opens upward.
            let down = (at.y - p.start.y) as f64 / self.scale * if self.grows_up { -1.0 } else { 1.0 };
            p.to = Some(layout::pulled(p.height + down));
        }
        self.move_on();
    }

    /// Let go. What was moving goes on from there. Returns the dial that was only clicked.
    pub fn release(&mut self, content: &Content) -> Option<usize> {
        self.move_on();
        if let Some(p) = self.pull.take() {
            if let Some(to) = p.to {
                let speed = p.trail.speed().1 / self.scale * if self.grows_up { -1.0 } else { 1.0 };
                content.look.borrow_mut().choose(layout::released(to, speed), |_| 0.0);
            }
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
        self.move_on();
    }

    /// Move a dial one place from the keyboard. Returns where it is now.
    pub fn shift(&mut self, i: usize, left: bool, content: &Content) -> usize {
        let shown = content.shown();
        let Some(provider) = shown.get(i) else { return i };
        content.look.borrow_mut().shift(provider, left, &shown);
        content.shown().iter().position(|p| p == provider).unwrap_or(i)
    }

    /// A point on the screen, in points from the glass' upper left corner.
    fn on_glass(&self, at: POINT, content: &Content) -> (f64, f64) {
        let (left, top) = self.corner(content);
        ((at.x - left) as f64 / self.scale, (at.y - top) as f64 / self.scale)
    }

    /// The glass' upper left corner on the screen.
    fn corner(&self, content: &Content) -> (i32, i32) {
        let size = self.size();
        let pixels = |points: f64| (points * self.scale).round() as i32;
        let left = self.left + if self.from_right { pixels(content.largest(self.scale).0 - size.0) } else { 0 };
        (left, if self.grows_up { self.edge - pixels(size.1) } else { self.edge })
    }

    /// Bring every dial closer to its place. Returns whether anything still moves.
    fn arrange(&mut self, content: &Content, seconds: f64) -> bool {
        let still = reduce_motion();
        let dials = self.dials(content);
        let count = dials.len();
        let held = self.grab.as_ref().filter(|g| g.is_drag).map(|g| (g.provider.clone(), g.trail.last(), g.offset));
        if let Some((provider, at, offset)) = &held {
            let (x, y) = self.on_glass(*at, content);
            let shown = content.shown();
            content.look.borrow_mut().drag(provider, (x + offset.0, y + offset.1), &shown);
        }
        let layout = content.layout();
        let pull = self.pull.as_ref().and_then(|p| p.to);
        let (low, high) = (Layout::Gauge.height(), Layout::Ring.height());
        self.stage.target = pull.map_or(layout.height(), |t| low + (high - low) * t);
        self.width.target = content.width();
        if still || pull.is_some() {
            self.stage.settle();
        }
        if still {
            self.width.settle();
        }
        let mut moving = !self.stage.is_resting() || !self.width.is_resting();
        self.stage.step(seconds);
        self.width.step(seconds);

        let in_heart = self.clock_until.is_none() && self.festival.is_some_and(|f| f.shape == Shape::Heart);
        let mut ink = self.ink.take().unwrap_or_else(|| Ink::new(Fonts::default(), self.scale));
        // The order may just have changed.
        let mut dials = dials;
        content.look.borrow().sort(&mut dials, |d| &d.provider);
        for (i, dial) in dials.iter().enumerate() {
            let rows = rows_width(dial, &mut ink);
            let place = |layout| layout::place(layout, i, count, dial.hands.len(), rows, in_heart);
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
            let (x, y) = self.on_glass(at, content);
            let (width, height) = (self.width.value, self.stage.value);
            if let Some(mover) = self.movers.get_mut(&provider) {
                let reach = 52.0 * mover.place().scale + 9.0;
                let within = |v: f64, limit: f64| v.clamp(reach, (limit - reach).max(reach));
                mover.hold(within(x + offset.0, width), within(y + offset.1, height));
            }
            moving = true;
        }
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
        let size = content.largest(self.scale);
        let top = if self.grows_up { self.edge - (size.1 * self.scale).round() as i32 } else { self.edge };
        let margin = (MARGIN * self.scale).round() as i32;
        let (left, top) = (self.left - margin, top - margin);
        let picture = if on_screen {
            backdrop_behind(self.window, left, top, size, self.scale)
        } else {
            backdrop(left, top, size, self.scale)
        };
        // Mostly nothing has changed back there, and then there is nothing to draw.
        if picture.is_some() && picture != self.backdrop {
            self.backdrop = picture;
            self.sheet = None;
        }
    }

    pub fn forget_backdrop(&mut self) {
        self.backdrop = None;
        self.sheet = None;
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
    // 2. Little is left. It blinks three times.
    // 3. A reset has filled it. Its marks fly off once; a short window only sends a light round.
    // 4. You asked for a refresh. A light goes round until the answer is in.
    // 5. It is a festival. A few seconds after opening, or until you click.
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
        moving |= self.arrange(content, seconds);
        let is_dragging = self.is_dragging();

        self.extra.target = self.reach(content);
        if still {
            self.extra.settle();
        }
        moving |= !self.extra.is_resting();
        self.extra.step(seconds);

        let since_warning = now.duration_since(self.warned).as_secs_f64();
        let is_warning = !still && !is_clock && !self.low.is_empty() && since_warning < 3.0;
        let is_searching = !still && content.asked;
        let is_party = !still && self.festival.is_some() && !self.has_news && !is_dragging && !is_searching && !is_clock && !self.is_open
            && now.duration_since(self.shown_at).as_secs_f64() < PLAY_TIME;
        moving |= is_warning || is_searching || is_party;
        moving |= self.ease("party", "", 0.0, is_party as u8 as f64, 6.0, seconds);
        moving |= self.ease("search", "", 0.0, is_searching as u8 as f64, 8.0, seconds);
        let (party, search) = (self.value("party", "").unwrap_or(0.0), self.value("search", "").unwrap_or(0.0));
        self.glow = Glow {
            party,
            party_phase: self.glow.party_phase + seconds * party,
            search,
            search_phase: if search > 0.0 { self.glow.search_phase + seconds } else { 0.0 },
            warning: if is_warning { Glow::blink(since_warning) } else { 0.0 },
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
            let presence = if chosen.as_ref().is_none_or(|c| *c == dial.provider) { 1.0 } else { 0.64 };
            moving |= self.ease("presence", &dial.provider, 1.0, presence, 16.0, seconds);
            moving |= self.ease("lift", &dial.provider, 0.0, (self.hovered == Some(i) && !is_dragging) as u8 as f64, 20.0, seconds);
            let is_held = self.grab.as_ref().is_some_and(|g| g.is_drag && g.provider == dial.provider);
            moving |= self.ease("held", &dial.provider, 0.0, is_held as u8 as f64, 20.0, seconds);
        }
        moving |= self.celebrate(&arrived, still);
        let handle = (self.on_edge || self.pull.is_some()) as u8 as f64;
        moving |= self.ease("handle", "", 0.0, handle, 16.0, seconds);
        moving |= self.ease("detail", "", 1.0, 1.0, 16.0, seconds);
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

    fn confetti(&self, dials: &[Dial]) -> Option<Confetti> {
        let cheer = self.cheering().filter(|c| c.reset.is_some())?;
        Some(Confetti { dial: dials.iter().position(|d| d.provider == cheer.provider)?, time: cheer.time() })
    }

    /// The light on each ring of a dial.
    fn glows(&self, dial: &Dial) -> Vec<Glow> {
        let mut glows = vec![self.glow; dial.hands.len()];
        if let Some(cheer) = self.cheering().filter(|c| c.provider == dial.provider) {
            if cheer.reset.is_some() {
                let flash = Confetti { dial: 0, time: cheer.time() }.flash();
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
        let pose = |d: &Dial| Pose {
            levels: d.hands.iter().map(|h| self.value("level", &h.id).or(h.remaining).unwrap_or(0.0)).collect(),
            presence: self.value("presence", &d.provider).unwrap_or(1.0),
            // A dial in the hand comes a little closer still.
            lift: self.value("lift", &d.provider).unwrap_or(0.0) + 1.7 * self.value("held", &d.provider).unwrap_or(0.0),
            rows: 1.0 - self.value("held", &d.provider).unwrap_or(0.0),
            glows: self.glows(d),
            place: self.movers.get(&d.provider).map_or_else(|| layout::place(Layout::Ring, 0, 1, 1, 0.0, false), Mover::place),
        };
        let held = self.grab.as_ref().filter(|g| g.is_drag);
        use_scene(Scene {
            readings: content.readings,
            poses: &dials.iter().map(pose).collect::<Vec<_>>(),
            dials: &dials,
            size: self.size(),
            stage: self.stage.value,
            layout: content.layout(),
            is_loose: self.is_loose,
            held: held.and_then(|g| dials.iter().position(|d| d.provider == g.provider)),
            handle: self.value("handle", "").unwrap_or(0.0).max(0.0),
            grows_up: self.grows_up,
            detail: self.detail,
            clarity: self.value("detail", "").unwrap_or(1.0),
            is_open: self.is_open,
            focus: self.focus,
            updated: &if content.refreshing { "正在更新".to_owned() } else { updated_text(content.state, self.detail.and_then(|i| content.readings.get(i)).map(|r| r.id.as_str()), now()) },
            failure: content.failure,
            is_clock: self.clock_until.is_some(),
            festival: self.festival,
            confetti: self.confetti(&dials),
        })
    }

    /// Put the present moment on screen, drawing only what changed.
    pub fn draw(&mut self, content: &Content) {
        let size = self.size();
        let (width, height) = pixel_size(size, self.scale);
        if let Some(b) = &mut self.backdrop {
            let largest = content.largest(self.scale);
            b.offset = (if self.from_right { largest.0 - size.0 } else { 0.0 }, if self.grows_up { largest.1 - size.1 } else { 0.0 });
        }
        if self.picture.as_ref().is_none_or(|p| (p.width, p.height) != (width, height)) {
            self.picture = Picture::new(width, height);
        }
        // Taken out while the scene borrows the rest of the panel.
        let Some(mut picture) = self.picture.take() else { return };
        let mut ink = self.ink.take().unwrap_or_else(|| Ink::new(Fonts::default(), self.scale));
        let mut sheet = self.sheet.take();
        let touched = self.scene(content, |s| {
            s.paint(&mut ink, self.backdrop.as_ref(), &mut sheet, picture.pixels_mut())
        });
        (self.ink, self.sheet) = (Some(ink), sheet);

        let margin = (MARGIN * self.scale).round() as i32;
        let (left, top) = self.corner(content);
        let place = (left - margin, top - margin, self.alpha());
        if touched.is_some() || place != self.shown {
            present(self.window, &picture, place.0, place.1, place.2, touched);
            self.shown = place;
        }
        self.picture = Some(picture);
    }

    /// What lies at a point given in pixels from the window's corner.
    pub fn hit(&self, content: &Content, x: i32, y: i32) -> Hit {
        self.scene(content, |s| s.hit(x as f64 / self.scale, y as f64 / self.scale))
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

    /// A narrow panel grows away from the nearer side of the screen.
    pub fn lean(&mut self, screen: &Screen) {
        let middle = self.left + (self.size().0 * self.scale / 2.0) as i32;
        self.from_right = middle > (screen.work.left + screen.work.right) / 2;
    }

    pub fn right_anchored(&self) -> bool { self.from_right }
    pub fn restore_anchor(&mut self, right: bool) { self.from_right = right; }

    pub fn set_desktop_size(&mut self, density: DesktopSize, screen: &Screen, content: &Content) {
        self.density = density;
        self.fit_on(screen, content);
    }

    /// Keep the visible edge in place when DPI or density changes. All rendering,
    /// pointer input and drag thresholds use the same effective pixel-per-point scale.
    pub fn fit_on(&mut self, screen: &Screen, content: &Content) {
        let old_scale = self.scale;
        let old_size = self.size();
        let old_max = content.largest(old_scale).0;
        let old_left = self.left + if self.from_right { ((old_max-old_size.0)*old_scale).round() as i32 } else { 0 };
        let old_right = old_left + (old_size.0*old_scale).round() as i32;
        let right = (old_left + old_right) / 2 > (screen.work.left + screen.work.right) / 2;

        let new_scale = self.density.screen_scale(screen.scale);
        if self.scale != new_scale {
            self.scale = new_scale;
            self.ink = None;
            self.sheet = None;
            self.backdrop = None;
            self.picture = None;
        }
        let (width, height) = content.largest(self.scale);
        let pixels = |points: f64| (points * self.scale).round() as i32;
        let work = screen.work;
        let gap = pixels(width - self.size().0);
        self.from_right = right;
        self.left = if right {
            if old_scale != self.scale { old_right - pixels(width) } else { old_left - gap }
        } else { old_left };
        self.left = self.left.min(work.right - pixels(width)).max(work.left);
        self.edge = self.edge.min(work.bottom - pixels(height)).max(work.top);
    }
}

impl Drop for Panel {
    fn drop(&mut self) {
        unsafe { DestroyWindow(self.window) };
    }
}
