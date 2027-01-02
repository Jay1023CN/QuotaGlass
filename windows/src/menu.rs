//! One real, transparent, layered context-menu window. The unchanged HMENU is
//! the source of commands and the accessibility fallback. A single in-place
//! page stack avoids the old chains of boxy Windows submenu windows.

use crate::paint::{Backdrop, Canvas, Font, Mask, Mood, Outline, Run, Type};
use crate::system::{self, Screen};
use crate::text::{Fonts, Picture};
use std::cell::Cell;
use std::collections::HashMap;
use std::ptr::{null, null_mut};
use std::time::Instant;
use windows_sys::core::w;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::INFINITE;
use windows_sys::Win32::UI::Accessibility::{HIGHCONTRASTW, HCF_HIGHCONTRASTON};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const CLASS: *const u16 = w!("QuotaGlassMenu");
const TITLE: *const u16 = w!("QuotaGlass context menu");
const RADIUS: f64 = 18.0;
const SHADOW: f64 = 24.0;
const PADDING: f64 = 7.0;
const ROW: f64 = 34.0;
const GAP: f64 = 13.0;
const HEADER: f64 = 38.0;
const HEADING: f64 = 29.0;
const WIDTH: f64 = 262.0;
/// The highlight sits this far inside the glass, so both corners share one center.
const HIGHLIGHT: f64 = RADIUS - PADDING;

const TEXT: [f64; 3] = [0.965, 0.975, 1.0];
const SECONDARY: [f64; 3] = [0.80, 0.85, 0.96];
const QUIET: [f64; 3] = [0.70, 0.75, 0.88];
const DISABLED: [f64; 3] = [0.53, 0.58, 0.72];
const ACCENT: [f64; 3] = [0.62, 0.86, 1.0];
const SWITCH: [f64; 3] = [0.25, 0.62, 1.0];
/// The quiet part of a dial on light paper.
const INK: [f64; 3] = [0.12, 0.14, 0.26];
const WHITE: [f64; 3] = [1.0; 3];

/// Everything that moves takes this long, in milliseconds.
const OPENING: f64 = 190.0;
const CLOSING: f64 = 135.0;
const TURNING: f64 = 260.0;
const GLIDING: f64 = 95.0;
const CHOICE: f64 = 175.0;
const PRESS: f64 = 75.0;

/// What the card looks like now, so the menu is made of the same glass and can show each color it offers.
#[derive(Default)]
pub struct Look {
    pub mood: Mood,
    /// Where the card is on the screen (retained for keyboard invocation and preview).
    pub card: Option<RECT>,
    pub swatches: HashMap<u32, Swatch>,
    /// The dials on the card from left to right: their colors, and how much is left from 0 to 1.
    pub dials: Vec<([[f64; 3]; 2], f64)>,
}

#[derive(Clone, Default)]
pub struct Swatch {
    /// From deep to light. A theme has a pair for each of its three dials.
    pub colors: Vec<[[f64; 3]; 2]>,
    /// The glass it comes with.
    pub mood: Option<Mood>,
    /// Bare dials made for a light desktop, so they are shown on one.
    pub bare: bool,
}

/// These change how the card looks or behaves and nothing else, so the menu stays open and the result shows at once.
fn stays(command: u32) -> bool {
    matches!(command, 3 | 4 | 10..=13 | 16 | 18..=23 | 30..=32 | 40..=44 | 49..=54 | 60..=75 | 80..=86 | 90..=92 | 96..)
}

/// On or off, rather than one of several.
fn is_switch(command: u32) -> bool { matches!(command, 2..=4 | 13 | 16 | 18 | 19 | 49) }

thread_local! {
    static ACTIVE: Cell<bool> = const { Cell::new(false) };
    static ARMED: Cell<bool> = const { Cell::new(false) };
    static CANCELED: Cell<bool> = const { Cell::new(false) };
    static CLOSING_WINDOW: Cell<HWND> = const { Cell::new(null_mut()) };
}

#[derive(Clone, Debug, Default)]
struct Item {
    label: String,
    shortcut: String,
    command: u32,
    child: Option<usize>,
    enabled: bool,
    checked: bool,
    separator: bool,
    /// What a page is set to now, next to its name.
    value: String,
    tile: Option<Tile>,
}

/// A choice shown as a picture, next to others in the same row.
#[derive(Clone, Copy, Debug)]
struct Tile { column: usize, columns: usize, height: f64, art: Art }

#[derive(Clone, Copy, Debug, PartialEq)]
enum Art { Layout, Theme, Slot, Orb, Size, Glass, Letter, Dot }

impl Art {
    /// How many stand next to each other, and how high they are.
    fn grid(self, count: usize) -> (usize, f64) {
        match self {
            Art::Layout => (count, 60.0),
            Art::Theme => (2, 77.0),
            Art::Slot | Art::Glass => (count, 54.0),
            Art::Orb | Art::Size | Art::Letter => (count, 52.0),
            Art::Dot => (if count > 16 { 5 } else { 8 }, if count > 16 { 38.0 } else { 33.0 }),
        }
    }
    /// Only a small round color. Its name stands in the header while it is chosen.
    fn is_nameless(self) -> bool { self == Art::Dot }
}

impl Item {
    fn height(&self) -> f64 {
        match self.tile {
            Some(t) if t.column == 0 => t.height,
            Some(_) => 0.0,
            None if self.separator && !self.label.is_empty() => HEADING,
            None if self.separator => GAP,
            None => ROW,
        }
    }
}

#[derive(Default)]
struct Page {
    title: String,
    items: Vec<Item>,
}

/// Read the real menu tree, without changing a command, check, disabled state
/// or accessibility attribute. On any failure the original native menu remains.
unsafe fn read_page(menu: HMENU, title: String, pages: &mut Vec<Page>) -> Option<usize> {
    let count = GetMenuItemCount(menu);
    if count < 0 { return None }
    let page = pages.len();
    pages.push(Page::default());
    let mut items = Vec::with_capacity(count as usize);
    for index in 0..count as u32 {
        let mut info = MENUITEMINFOW {
            cbSize: size_of::<MENUITEMINFOW>() as u32,
            fMask: MIIM_FTYPE | MIIM_STATE | MIIM_ID | MIIM_SUBMENU | MIIM_STRING,
            ..Default::default()
        };
        if GetMenuItemInfoW(menu, index, 1, &mut info) == 0 { return None }
        if info.fType & MFT_SEPARATOR != 0 {
            items.push(Item { separator: true, ..Default::default() });
            continue;
        }
        let mut text = vec![0u16; info.cch as usize + 1];
        info.dwTypeData = text.as_mut_ptr();
        info.cch = text.len() as u32;
        if GetMenuItemInfoW(menu, index, 1, &mut info) == 0 { return None }
        let text = String::from_utf16_lossy(&text[..info.cch as usize]);
        let (label, shortcut) = text.split_once('\t').unwrap_or((&text, ""));
        let child = if info.hSubMenu.is_null() { None } else {
            Some(read_page(info.hSubMenu, label.to_owned(), pages)?)
        };
        items.push(Item {
            label: label.to_owned(), shortcut: shortcut.to_owned(), command: info.wID, child,
            enabled: info.fState & (MFS_DISABLED | MFS_GRAYED) == 0,
            checked: info.fState & MFS_CHECKED != 0, ..Default::default()
        });
    }
    pages[page] = Page { title, items };
    Some(page)
}

/// What can be seen is shown as pictures, and as few pages deep as there is room for. Each remaining page says what it is set to.
fn arrange(pages: &mut [Page]) {
    let set: Vec<String> = pages.iter().map(|p| {
        let chosen = p.items.iter().find(|i| i.checked && !is_switch(i.command)).map_or("", |i| &i.label);
        short(chosen).to_owned()
    }).collect();
    for item in pages.iter_mut().flat_map(|p| &mut p.items) {
        if let Some(child) = item.child { item.value = set[child].clone(); }
    }
    for page in pages.iter_mut() {
        // A way to another page carries its handle there, which can be any number.
        let mut art = match page.items.first().filter(|i| i.child.is_none()).map_or(0, |i| i.command) {
            80 => Art::Theme,
            c if c >= 100 => Art::Dot,
            _ => continue,
        };
        // Colors are one field, without lines through it.
        if art == Art::Dot { page.items.retain(|i| !i.separator); }
        let commands: Vec<u32> = page.items.iter().map(|i| i.command).collect();
        let part = |range: std::ops::RangeInclusive<u32>| commands.iter().filter(|c| range.contains(c)).count();
        let (themes, slots) = (part(80..=89), part(90..=92));
        let (mut index, count) = (0, commands.len());
        for item in &mut page.items {
            if item.separator || item.child.is_some() { continue }
            if item.command == 90 { (art, index) = (Art::Slot, 0); }
            let count = match art { Art::Theme => themes, Art::Slot => slots, _ => count };
            lay(item, art, index, count);
            index += 1;
        }
    }
    hoist(pages, 0, "布局", Art::Layout, false);
    for (name, art) in [("大小", Art::Size), ("背景", Art::Orb), ("玻璃", Art::Glass)] {
        if let Some(page) = pages.iter().position(|p| p.items.iter().any(|i| i.child.is_some() && i.label == name)) { hoist(pages, page, name, art, true); }
    }
    if let Some(page) = pages.iter().position(|p| p.title == "字体") {
        hoist(pages, page, "字体大小", Art::Letter, true);
        hoist(pages, page, "字体颜色", Art::Dot, true);
    }
    // What is seen goes first, then the pages that lead further.
    if let Some(page) = pages.iter_mut().find(|p| p.title == "更多外观") {
        let (mut further, mut here): (Vec<Item>, Vec<Item>) = std::mem::take(&mut page.items).into_iter().partition(|i| i.child.is_some());
        if !further.is_empty() && !here.is_empty() { here.push(Item { separator: true, ..Default::default() }); }
        here.append(&mut further);
        page.items = here;
    }
}

/// Without what a name adds in brackets or behind a point.
fn short(name: &str) -> &str {
    let name = name.split('（').next().unwrap_or_default();
    name.split(" · ").next().unwrap_or_default()
}

fn lay(item: &mut Item, art: Art, index: usize, count: usize) {
    let (columns, height) = art.grid(count);
    item.tile = Some(Tile { column: index % columns, columns, height, art });
}

/// Put the choices of a page where the way to it was.
fn hoist(pages: &mut [Page], page: usize, name: &str, art: Art, titled: bool) {
    let Some(at) = pages[page].items.iter().position(|i| i.child.is_some() && i.label == name) else { return };
    let mut items = std::mem::take(&mut pages[pages[page].items[at].child.unwrap()].items);
    if art == Art::Dot { items.retain(|i| !i.separator); }
    let count = items.iter().filter(|i| !i.separator && !is_switch(i.command)).count();
    let mut index = 0;
    for item in items.iter_mut().filter(|i| !i.separator && !is_switch(i.command)) {
        lay(item, art, index, count);
        index += 1;
    }
    // A line between pictures and the switch that belongs to them would only part them.
    items.retain(|i| !i.separator);
    if titled { items.insert(0, Item { separator: true, label: name.to_owned(), ..Default::default() }); }
    pages[page].items.splice(at..=at, items);
}

impl Page {
    fn header(&self) -> f64 { if self.title.is_empty() { 0.0 } else { HEADER } }
    fn total(&self) -> f64 { self.items.iter().map(Item::height).sum() }
    fn first(&self) -> Option<usize> { self.items.iter().position(|i| !i.separator) }
    fn width(&self, max: f64) -> f64 {
        // Fixed, compact root. Only longer option pages grow, not the primary menu.
        let words = |s: &str| s.chars().map(|c| if c.is_ascii() { 7.0 } else { 14.0 }).sum::<f64>();
        let label = self.items.iter().filter(|i| !i.separator && i.tile.is_none())
            .map(|i| words(&i.label) + words(&i.shortcut) + words(&i.value) + if i.value.is_empty() { 78.0 } else { 90.0 })
            .fold(words(&self.title) + 58.0, f64::max);
        WIDTH.max(label).min(max)
    }
    fn height(&self, max: f64) -> f64 { (2.0 * PADDING + self.header() + self.total()).min(max) }
    fn room(&self, height: f64) -> f64 { (height - 2.0 * PADDING - self.header()).max(0.0) }
    fn last_scroll(&self, room: f64) -> usize {
        let mut used = 0.0;
        let mut first = self.items.len();
        while first > 0 && used + self.items[first - 1].height() <= room {
            first -= 1;
            used += self.items[first].height();
        }
        // Never in the middle of a row.
        while self.items.get(first).is_some_and(|i| i.tile.is_some_and(|t| t.column > 0)) { first += 1; }
        first.min(self.items.len().saturating_sub(1))
    }
    /// The first item in the row of this one.
    fn row_start(&self, index: usize) -> usize {
        index - self.items[index].tile.map_or(0, |t| t.column)
    }
    /// Every row that can be chosen from.
    fn rows(&self) -> Vec<std::ops::Range<usize>> {
        let mut rows: Vec<std::ops::Range<usize>> = Vec::new();
        for (i, item) in self.items.iter().enumerate().filter(|(_, i)| !i.separator) {
            match rows.last_mut() {
                Some(row) if item.tile.is_some_and(|t| t.column > 0) => row.end = i + 1,
                _ => rows.push(i..i + 1),
            }
        }
        rows
    }
    /// From left to right, inside the highlight.
    fn across(&self, index: usize, width: f64) -> (f64, f64) {
        let whole = width - 2.0 * PADDING;
        match self.items[index].tile {
            Some(t) => {
                let each = whole / t.columns as f64;
                (PADDING + each * t.column as f64, PADDING + each * (t.column + 1) as f64)
            }
            None => (PADDING, PADDING + whole),
        }
    }
    fn shown(&self, from: usize, room: f64) -> Vec<(usize, f64, f64)> {
        let mut y = PADDING + self.header();
        let end = y + room + 0.001;
        let mut shown = Vec::new();
        for (index, item) in self.items.iter().enumerate().skip(from) {
            let bottom = y + item.height();
            if bottom > end { break }
            if let Some(t) = item.tile.filter(|t| t.column > 0) {
                shown.push((index, y - t.height, y));
                continue;
            }
            shown.push((index, y, bottom));
            y = bottom;
        }
        shown
    }
}

#[derive(Clone, Copy)]
struct Cursor {
    page: usize,
    focus: Option<usize>,
    scroll: usize,
}

struct Navigation {
    pages: Vec<Page>,
    stack: Vec<Cursor>,
    pressed: bool,
    switches: HashMap<u32, f64>,
}

#[derive(Debug, PartialEq, Eq)]
enum Selection { None, Page, Command(u32) }

impl Navigation {
    fn new(pages: Vec<Page>) -> Self {
        Self { pages, stack: vec![Cursor { page: 0, focus: None, scroll: 0 }], pressed: false, switches: HashMap::new() }
    }
    fn cursor(&self) -> Cursor { *self.stack.last().unwrap() }
    fn current(&self) -> &Page { &self.pages[self.cursor().page] }
    fn focus(&mut self, focus: Option<usize>) { self.stack.last_mut().unwrap().focus = focus; }
    fn moved(&mut self, backwards: bool, edge: bool, height: f64) {
        let current = self.cursor();
        let page = self.current();
        let rows = page.rows();
        if rows.is_empty() { return }
        let at = current.focus.and_then(|f| rows.iter().position(|row| row.contains(&f)));
        let next = if edge || at.is_none() {
            if backwards { rows.len() - 1 } else { 0 }
        } else {
            (at.unwrap() + if backwards { rows.len() - 1 } else { 1 }) % rows.len()
        };
        let row = rows[next].clone();
        // Straight on within a field of pictures. Coming from outside, to the one in use.
        let within = at.is_some_and(|a| rows[a].start.abs_diff(row.start) > 0 && page.items[row.start].tile.is_some()
            && page.items[rows[a].start].tile.is_some() && (rows[a].end == row.start || row.end == rows[a].start));
        let column = current.focus.filter(|_| within).map_or(0, |f| f - page.row_start(f));
        let used = row.clone().find(|i| !within && page.items[*i].tile.is_some() && page.items[*i].checked);
        self.focus(Some(used.unwrap_or((row.start + column).min(row.end - 1))));
        self.reveal(height);
    }
    /// Through a field of tiles, on into its next row. False where that leads nowhere, or the focus is somewhere else.
    fn sideways(&mut self, backwards: bool) -> bool {
        let Some(focus) = self.cursor().focus else { return false };
        let items = &self.current().items;
        if items[focus].tile.is_none() { return false }
        let next = if backwards { focus.checked_sub(1) } else { Some(focus + 1) };
        let next = next.filter(|n| items.get(*n).is_some_and(|i| i.tile.is_some()));
        if next.is_some() { self.focus(next); }
        next.is_some() || !backwards
    }
    /// Back to the page that was open before the menu was read again.
    fn resume(&mut self, path: &[(String, Cursor)]) {
        for (step, (title, cursor)) in path.iter().enumerate() {
            if step > 0 {
                let Some(child) = self.current().items.iter().find(|i| i.label == *title).and_then(|i| i.child) else { return };
                self.stack.push(Cursor { page: child, focus: None, scroll: 0 });
            }
            let count = self.current().items.len();
            let here = self.stack.last_mut().unwrap();
            here.focus = cursor.focus.filter(|f| *f < count);
            here.scroll = cursor.scroll.min(count.saturating_sub(1));
        }
    }
    fn path(&self) -> Vec<(String, Cursor)> {
        self.stack.iter().map(|c| (self.pages[c.page].title.clone(), *c)).collect()
    }
    fn reveal(&mut self, height: f64) {
        let current = self.cursor();
        let Some(focus) = current.focus else { return };
        let page = self.current();
        let room = page.room(height);
        let mut scroll = page.row_start(current.scroll.min(focus));
        while scroll < focus && page.shown(scroll, room).last().is_none_or(|(i, _, _)| *i < focus) {
            scroll += 1;
            while page.items[scroll].tile.is_some_and(|t| t.column > 0) && scroll < focus { scroll += 1; }
        }
        scroll = page.row_start(scroll);
        // The name above the first row comes into sight with it.
        if scroll == 1 && page.items[0].separator { scroll = 0; }
        self.stack.last_mut().unwrap().scroll = scroll.min(page.last_scroll(room));
    }
    fn scroll(&mut self, steps: i32, height: f64) {
        let page = self.current();
        if page.items.is_empty() { return; }
        let max = page.row_start(page.last_scroll(page.room(height)));
        let mut next = self.cursor().scroll.min(max);
        // A row of swatches can contain more items than one wheel step.
        for _ in 0..steps.unsigned_abs() {
            if steps < 0 {
                if next == 0 { break; }
                next = page.row_start(next - 1);
            } else {
                if next == max { break; }
                next += 1;
                while next < max && page.items[next].tile.is_some_and(|t| t.column > 0) { next += 1; }
            }
        }
        if next != self.cursor().scroll {
            let current = self.stack.last_mut().unwrap();
            current.scroll = next;
            current.focus = None;
        }
    }
    fn enter(&mut self, index: usize, child_only: bool) -> Selection {
        let Some(item) = self.current().items.get(index) else { return Selection::None };
        if item.separator || !item.enabled { return Selection::None }
        if let Some(child) = item.child {
            self.focus(Some(index));
            let page = &self.pages[child];
            // On a field of pictures it starts with the one in use, if that is in the first row.
            let used = page.rows().first().and_then(|row| row.clone().find(|i| page.items[*i].tile.is_some() && page.items[*i].checked));
            self.stack.push(Cursor { page: child, focus: used.or(page.first()), scroll: 0 });
            Selection::Page
        } else if !child_only && item.command > 0 {
            Selection::Command(item.command)
        } else { Selection::None }
    }
    fn back(&mut self) -> bool {
        if self.stack.len() == 1 { false } else { self.stack.pop(); true }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hit { Outside, Empty, Back, Row(usize) }

#[derive(Clone, Copy)]
struct Placement {
    left: i32, top: i32, width: f64, height: f64, scale: f64,
}
impl Placement {
    fn margin(self) -> i32 { (SHADOW * self.scale).ceil() as i32 }
    fn outer(self) -> (i32, i32) { (self.left - self.margin(), self.top - self.margin()) }
    fn size(self) -> (usize, usize) {
        (((self.width * self.scale).round() as i32 + 2 * self.margin()) as usize,
         ((self.height * self.scale).round() as i32 + 2 * self.margin()) as usize)
    }
    fn local(self, at: POINT) -> (f64, f64) {
        ((at.x - self.left) as f64 / self.scale, (at.y - self.top) as f64 / self.scale)
    }
}

/// The corner of the first page that every page shares: to the right of `x` or, if `leftwards`, to its left, and so on.
#[derive(Clone, Copy)]
struct Positioner { screen: Screen, root: (i32, i32), leftwards: bool, upwards: bool }

impl Positioner {
    fn limit(screen: Screen) -> (f64, f64) {
        let inset = 2.0 * SHADOW + 12.0;
        ((screen.work.right - screen.work.left) as f64 / screen.scale - inset,
         (screen.work.bottom - screen.work.top) as f64 / screen.scale - inset)
    }
    fn new(screen: Screen, at: POINT, _card: Option<RECT>, root: &Page) -> Option<Self> {
        let (mw, mh) = Self::limit(screen);
        if mw < 168.0 || mh < 120.0 { return None }
        let px = |v: f64| (v * screen.scale).round() as i32;
        let (width, height) = (px(root.width(mw)), px(root.height(mh)));
        let margin = px(SHADOW + 5.0);
        // Both the desktop and the tray open at the pointer. Only screen
        // bounds may move the menu; each subsequent page keeps this corner.
        let leftwards = at.x + width + margin + px(5.0) > screen.work.right;
        let upwards = at.y + height + margin + px(5.0) > screen.work.bottom;
        let x = at.x + if leftwards { -px(5.0) } else { px(5.0) };
        let y = at.y + if upwards { -px(5.0) } else { px(5.0) };
        Some(Self { screen, root: (x, y), leftwards, upwards })
    }
    fn page(&self, page: &Page) -> Placement {
        let (mw, mh) = Self::limit(self.screen);
        let (width, height) = (page.width(mw), page.height(mh));
        let px = |v: f64| (v * self.screen.scale).round() as i32;
        let margin = px(SHADOW + 5.0);
        let work = self.screen.work;
        let left = if self.leftwards { self.root.0 - px(width) } else { self.root.0 };
        let top = if self.upwards { self.root.1 - px(height) } else { self.root.1 };
        Placement {
            left: left.clamp(work.left + margin, work.right - margin - px(width)),
            top: top.clamp(work.top + margin, work.bottom - margin - px(height)),
            width, height, scale: self.screen.scale,
        }
    }
}

/// The one low-resolution wallpaper sample needed for every page. Captured
/// before the menu exists, so changing page never frosts itself into the glass.
struct Frost { picture: Option<Backdrop>, origin: (i32, i32) }

impl Frost {
    fn new(positions: &Positioner, pages: &[Page]) -> Self {
        let mut bounds = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
        for page in pages {
            let p = positions.page(page);
            let (x, y) = p.outer();
            let (w, h) = p.size();
            bounds = (bounds.0.min(x), bounds.1.min(y), bounds.2.max(x + w as i32), bounds.3.max(y + h as i32));
        }
        let scale = positions.screen.scale;
        let size = ((bounds.2 - bounds.0) as f64 / scale, (bounds.3 - bounds.1) as f64 / scale);
        Self { picture: system::backdrop((bounds.0, bounds.1), size, scale), origin: (bounds.0, bounds.1) }
    }
}

/// The glass of the card in a shade that carries small text on any wallpaper: its color at the top, and at the bottom.
fn shade(mood: Mood) -> [[f64; 3]; 2] {
    match mood {
        Mood::Blue => [[0.095, 0.235, 0.555], [0.195, 0.130, 0.465]],
        Mood::Purple => [[0.195, 0.170, 0.550], [0.270, 0.105, 0.450]],
        Mood::Orange => [[0.420, 0.185, 0.200], [0.235, 0.115, 0.335]],
        Mood::Deep => [[0.130, 0.235, 0.600], [0.125, 0.145, 0.470]],
        Mood::Sakura => [[0.385, 0.205, 0.360], [0.215, 0.130, 0.320]],
    }
}

/// The two lights in it.
fn glow(mood: Mood) -> [[f64; 3]; 2] {
    match mood {
        Mood::Blue => [[0.20, 0.52, 1.0], [0.62, 0.30, 1.0]],
        Mood::Purple => [[0.42, 0.40, 1.0], [0.78, 0.30, 0.95]],
        Mood::Orange => [[1.0, 0.50, 0.28], [0.62, 0.28, 0.85]],
        Mood::Deep => [[0.24, 0.50, 1.0], [0.36, 0.32, 0.95]],
        Mood::Sakura => [[0.95, 0.50, 0.70], [0.55, 0.38, 0.85]],
    }
}

/// Real per-pixel rounded opacity and soft shadow, using the same continuous
/// outline and premultiplied BGRA composition as the quota card.
fn surface(p: Placement, frost: Option<&Frost>, mood: Mood) -> Canvas {
    let (left, top) = p.outer();
    let behind = frost.and_then(|f| Some((f.picture.as_ref()?, ((left - f.origin.0) as f64, (top - f.origin.1) as f64))));
    quotaglass_glass::sheet((p.width, p.height), RADIUS, p.scale, p.margin() as f64, p.size(), shade(mood), glow(mood), behind)
}

struct Typography {
    fonts: Fonts,
    masks: HashMap<(String, bool, i32), Mask>,
}
impl Typography {
    fn new(pages: &[Page]) -> Self {
        // Select only installed faces with the glyphs this real command tree
        // needs. Gather them once per popup, not on hover or each text draw.
        let labels = pages.iter().flat_map(|page| {
            std::iter::once(page.title.as_str()).chain(page.items.iter().flat_map(|item| [item.label.as_str(), item.shortcut.as_str()]))
        });
        Self { fonts: Fonts::menu(labels), masks: HashMap::new() }
    }
    fn mask(&mut self, text: &str, strong: bool, pixels: f64) -> &Mask {
        let eighths = (pixels * 8.0).round() as i32;
        self.masks.entry((text.to_owned(), strong, eighths)).or_insert_with(|| {
            self.fonts.draw(&[Run { text, font: if strong { Font::Strong } else { Font::Text }, size: 1.0, after: 0.0, alpha: 1.0 }], eighths as f64 / 8.0)
        })
    }
    fn text(&mut self, canvas: &mut Canvas, text: &str, strong: bool, size: f64,
        (x, y): (f64, f64), right: bool, limit: f64, color: [f64; 3]) {
        if text.is_empty() { return }
        let print = self.mask(text, strong, size);
        let excess = print.width as f64 / limit.max(1.0);
        let print = if excess > 1.0 { self.mask(text, strong, size / excess * 0.99) } else { print };
        let left = if right { x - print.width as f64 } else { x };
        canvas.mask(print, (left.round(), (y - print.height as f64 / 2.0).round()), color, 1.0);
    }
}

/// A shape with the corners of the card, lit a little from above.
fn rounded(canvas: &mut Canvas, p: Placement, area: (f64, f64, f64, f64), radius: f64, color: [f64; 3], alpha: (f64, f64)) {
    canvas.plate((p.margin() as f64, p.scale), area, radius, color, alpha);
}

/// Where the pointer or the keyboard is.
fn highlight(canvas: &mut Canvas, p: Placement, area: (f64, f64, f64, f64), share: f64) {
    rounded(canvas, p, area, HIGHLIGHT, WHITE, (0.18 * share, 0.11 * share));
    canvas.ridge((p.margin() as f64, p.scale), area, HIGHLIGHT, 0.36 * share);
}

fn line(canvas: &mut Canvas, p: Placement, a: (f64, f64), b: (f64, f64), weight: f64, color: [f64; 3], alpha: f64) {
    let point = |(x, y): (f64, f64)| (p.margin() as f64 + x * p.scale, p.margin() as f64 + y * p.scale);
    canvas.stroke(point(a), point(b), weight * p.scale, color, alpha);
}

/// Lines around a center. They are laid down together, so a corner is never darker than its sides.
fn trace(canvas: &mut Canvas, p: Placement, center: (f64, f64), paths: &[Vec<(f64, f64)>], weight: f64, color: [f64; 3], alpha: f64) {
    let point = |(x, y): &(f64, f64)| (p.margin() as f64 + (center.0 + x) * p.scale, p.margin() as f64 + (center.1 + y) * p.scale);
    let paths: Vec<Vec<_>> = paths.iter().map(|path| path.iter().map(point).collect()).collect();
    canvas.trace(&paths, weight * p.scale, color, alpha);
}

/// Part of a circle between two angles in degrees, clockwise from the right.
fn arc((x, y): (f64, f64), radius: f64, from: f64, to: f64) -> Vec<(f64, f64)> {
    let steps = ((to - from).abs() / 12.0).ceil().max(1.0);
    (0..=steps as usize).map(|i| {
        let angle = (from + (to - from) * i as f64 / steps).to_radians();
        (x + radius * angle.cos(), y + radius * angle.sin())
    }).collect()
}

/// A closed rectangle with round corners.
fn frame((left, top, right, bottom): (f64, f64, f64, f64), radius: f64) -> Vec<(f64, f64)> {
    let mut path = Vec::new();
    for (x, y, from) in [(right - radius, top + radius, -90.0), (right - radius, bottom - radius, 0.0),
        (left + radius, bottom - radius, 90.0), (left + radius, top + radius, 180.0)] {
        path.extend(arc((x, y), radius, from, from + 90.0));
    }
    path.push(path[0]);
    path
}

/// One family of small line drawings: 15 points wide, one weight, round ends and corners.
fn root_icon(canvas: &mut Canvas, p: Placement, item: &Item, center: (f64, f64), color: [f64; 3]) {
    let paths: Vec<Vec<(f64, f64)>> = match (item.command, item.label.as_str()) {
        (1, _) => vec![arc((0.0, 0.0), 6.0, -28.0, -332.0 + 14.0), vec![(6.4, -6.2), (6.0, -2.5), (2.3, -2.9)]],
        (14 | 17, _) => {
            let mut tray = vec![(-6.3, 3.0)];
            tray.extend(arc((-4.3, 4.4), 2.0, 180.0, 90.0));
            tray.extend(arc((4.3, 4.4), 2.0, 90.0, 0.0));
            tray.push((6.3, 3.0));
            vec![vec![(0.0, -6.8), (0.0, 2.0)], vec![(-3.4, -1.3), (0.0, 2.1), (3.4, -1.3)], tray]
        }
        (_, "更多外观") => {
            // A circle, one half of it filled with light.
            let half = (0..5).map(|i| { let x = 1.1 * i as f64 + 0.7; let y = (36.0 - x * x).max(0.0).sqrt() - 0.6; vec![(x, -y), (x, y)] });
            std::iter::once(arc((0.0, 0.0), 6.4, 0.0, 360.0)).chain(half).collect()
        }
        // One window over another.
        (3, _) => vec![frame((-6.8, -2.4, 3.2, 6.4), 2.0), vec![(-2.8, -4.4), (-2.8, -4.8), (-1.2, -6.4), (5.2, -6.4), (6.8, -4.8), (6.8, 1.6), (5.2, 3.2), (4.8, 3.2)]],
        (2, _) => vec![frame((-7.0, -5.8, 7.0, 3.6), 2.2), vec![(0.0, 3.6), (0.0, 6.4)], vec![(-3.0, 6.4), (3.0, 6.4)]],
        (_, "更多设置") => vec![
            vec![(-6.8, -3.4), (0.4, -3.4)], arc((2.6, -3.4), 2.2, 0.0, 360.0), vec![(4.8, -3.4), (6.8, -3.4)],
            vec![(-6.8, 3.4), (-4.8, 3.4)], arc((-2.6, 3.4), 2.2, 0.0, 360.0), vec![(-0.4, 3.4), (6.8, 3.4)],
        ],
        (_, "重置公告") => {
            let mut bell = vec![(-6.0, 3.6), (-4.6, 1.4), (-4.4, -2.2)];
            bell.extend(arc((0.0, -2.2), 4.4, 180.0, 360.0));
            bell.extend([(4.6, 1.4), (6.0, 3.6), (-6.0, 3.6)]);
            vec![bell, arc((0.0, 4.9), 1.9, 20.0, 160.0)]
        }
        (15, _) => {
            let mut sheet = vec![(1.6, -6.6), (5.0, -3.2)];
            sheet.extend(arc((3.2, 4.8), 1.8, 0.0, 90.0));
            sheet.extend(arc((-3.2, 4.8), 1.8, 90.0, 180.0));
            sheet.extend(arc((-3.2, -4.8), 1.8, 180.0, 270.0));
            sheet.push((1.6, -6.6));
            vec![sheet, vec![(-2.2, -0.4), (2.2, -0.4)], vec![(-2.2, 2.7), (0.8, 2.7)]]
        }
        (9, _) => vec![vec![(0.0, -6.8), (0.0, -0.6)], arc((0.0, 0.4), 6.0, -52.0, 232.0)],
        _ => return,
    };
    // A closed shape has a little body, so the drawings carry as much weight as the words beside them.
    for path in paths.iter().filter(|path| path.len() > 8 && path.first().zip(path.last()).is_some_and(|(a, b)| (a.0 - b.0).hypot(a.1 - b.1) < 0.01)) {
        let point = |(x, y): &(f64, f64)| (p.margin() as f64 + (center.0 + x) * p.scale, p.margin() as f64 + (center.1 + y) * p.scale);
        canvas.fill(&path.iter().map(point).collect::<Vec<_>>(), color, 0.20);
    }
    trace(canvas, p, center, &paths, 1.4, color, 1.0);
}

fn mixed(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] { std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t) }

/// A dial, small: the whole way round it quiet, and what is left of it lit, from deep to light like the real one.
fn dial(canvas: &mut Canvas, p: Placement, center: (f64, f64), radius: f64, (from, sweep): (f64, f64), weight: f64,
    ([deep, light], left): ([[f64; 3]; 2], f64), quiet: [f64; 3], alpha: f64) {
    trace(canvas, p, center, &[arc((0.0, 0.0), radius, from, from + sweep)], weight, quiet, 0.17 * alpha);
    let lit = sweep * left.clamp(0.0, 1.0);
    if lit < 1.0 { return }
    // It shines on dark glass. On paper that would only be a smudge.
    if quiet == WHITE { trace(canvas, p, center, &[arc((0.0, 0.0), radius, from, from + lit)], weight * 2.6, deep, 0.17 * alpha); }
    let steps = (lit / 24.0).ceil();
    for i in 0..steps as usize {
        let at = |i: f64| from + lit * i / steps;
        let color = mixed(deep, light, (i as f64 + 0.5) / steps * 0.85 + 0.15);
        trace(canvas, p, center, &[arc((0.0, 0.0), radius, at(i as f64), at(i as f64 + 1.0))], weight, color, alpha);
    }
}

/// A layout as it looks on the desktop, with as much left on each dial as there is now.
fn layout_art(canvas: &mut Canvas, p: Placement, command: u32, (x, y): (f64, f64), dials: &[([[f64; 3]; 2], f64)], alpha: f64) {
    const ROUND: (f64, f64) = (-90.0, 360.0);
    let places: [(f64, f64, f64, (f64, f64)); 3] = match command {
        10 => [-20.0, 0.0, 20.0].map(|dx| (dx, 0.0, 7.2, ROUND)),
        11 => [-20.0, 0.0, 20.0].map(|dx| (dx, 3.0, 7.6, (170.0, 200.0))),
        _ => [(-9.0, 0.0, 10.4, ROUND), (14.0, -6.0, 4.2, ROUND), (14.0, 6.0, 4.2, ROUND)],
    };
    for ((dx, dy, radius, turn), dial_) in places.into_iter().zip(dials) {
        dial(canvas, p, (x + dx, y + dy), radius, turn, if radius < 5.0 { 2.0 } else { 2.5 }, *dial_, WHITE, alpha);
    }
}

/// A piece of the glass itself in one of its moods.
fn glass_piece(canvas: &mut Canvas, p: Placement, (left, top, right, bottom): (f64, f64, f64, f64), radius: f64, mood: Mood, alpha: f64) {
    let outline = Outline::new((right - left, bottom - top), radius);
    let m = p.margin() as f64;
    let ([above, below], [first, second]) = (shade(mood), glow(mood));
    let (wide, high) = (right - left, bottom - top);
    for y in canvas.within(((top * p.scale + m).floor() as usize)..((bottom * p.scale + m).ceil() as usize).min(canvas.height)) {
        for x in ((left * p.scale + m).floor() as usize)..((right * p.scale + m).ceil() as usize).min(canvas.width) {
            let (px, py) = ((x as f64 + 0.5 - m) / p.scale - left, (y as f64 + 0.5 - m) / p.scale - top);
            let (inside, normal) = outline.at(px, py);
            let cover = (inside * p.scale + 0.5).clamp(0.0, 1.0) * alpha;
            if cover <= 0.0 { continue }
            let (u, v) = (px / wide, py / high);
            let body = mixed(above, below, 0.6 * v + 0.4 * u);
            let near = |a: f64, b: f64| (1.0 - ((u - a).powi(2) + (v - b).powi(2)) / 1.1).max(0.0).powi(2);
            let body = mixed(mixed(body, first, 0.72 * near(0.05, 0.0)), second, 0.60 * near(1.0, 1.0));
            canvas.blend(x, y, body, cover);
            let facing = -normal.0 * 0.55 - normal.1 * 0.84;
            let shine = if facing > 0.0 { 0.28 + 0.6 * facing * facing } else { 0.28 };
            let rim = (1.0 - (inside * p.scale - 0.5).abs() / p.scale.max(1.0)).clamp(0.0, 1.0);
            canvas.blend(x, y, WHITE, shine * rim * cover);
        }
    }
}

/// A round of color with light on its upper left. In use, it wears a ring.
fn bead(canvas: &mut Canvas, p: Placement, (x, y): (f64, f64), radius: f64, [deep, light]: [[f64; 3]; 2], chosen: bool) {
    let m = p.margin() as f64;
    let (cx, cy, r) = (x * p.scale + m, y * p.scale + m, radius * p.scale);
    for row in canvas.within(((cy - r - 1.0).max(0.0) as usize)..((cy + r + 2.0) as usize).min(canvas.height)) {
        for column in ((cx - r - 1.0).max(0.0) as usize)..((cx + r + 2.0) as usize).min(canvas.width) {
            let (dx, dy) = ((column as f64 + 0.5 - cx) / r, (row as f64 + 0.5 - cy) / r);
            let far = dx.hypot(dy);
            let cover = ((1.0 - far) * r + 0.5).clamp(0.0, 1.0);
            if cover <= 0.0 { continue }
            canvas.blend(column, row, mixed(light, deep, ((dx * 0.55 + dy * 0.84) * 0.5 + 0.5).clamp(0.0, 1.0)), cover);
            let spot = (1.0 - ((dx + 0.34).powi(2) + (dy + 0.44).powi(2)) / 0.42).max(0.0).powi(2);
            canvas.blend(column, row, WHITE, 0.34 * spot * cover);
            let rim = (1.0 - ((1.0 - far) * r - 0.5).abs() / p.scale.max(1.0)).clamp(0.0, 1.0);
            canvas.blend(column, row, WHITE, 0.30 * rim * cover);
        }
    }
    if chosen { trace(canvas, p, (x, y), &[arc((0.0, 0.0), radius + 3.2, 0.0, 360.0)], 1.7, WHITE, 0.95); }
}

fn chevron(canvas: &mut Canvas, p: Placement, center: (f64, f64), direction: f64, color: [f64; 3], alpha: f64) {
    trace(canvas, p, center, &[vec![(-2.0 * direction, -4.2), (2.2 * direction, 0.0), (-2.0 * direction, 4.2)]], 1.5, color, alpha);
}

fn tick(canvas: &mut Canvas, p: Placement, center: (f64, f64), color: [f64; 3]) {
    trace(canvas, p, center, &[vec![(-5.2, 0.4), (-1.7, 3.9), (5.4, -3.9)]], 1.8, color, 1.0);
}

fn switch(canvas: &mut Canvas, p: Placement, (right, y): (f64, f64), value: f64, enabled: bool) {
    let share = if enabled { 1.0 } else { 0.45 };
    let (left, reach) = (right - 30.0, 9.0);
    let value = value.clamp(0.0, 1.0);
    let (color, alpha) = (mixed(WHITE, SWITCH, value), (0.20 + 0.80 * value) * share);
    line(canvas, p, (left + reach, y), (right - reach, y), 2.0 * reach, color, alpha);
    let knob = left + reach + (right - left - 2.0 * reach) * value;
    line(canvas, p, (knob, y + 0.7), (knob, y + 0.7), 15.0, [0.0, 0.02, 0.10], 0.22 * share);
    line(canvas, p, (knob, y), (knob, y), 14.0, WHITE, (0.92 + 0.08 * value) * share);
}

/// The one in use wears a frame.
fn frame_line(canvas: &mut Canvas, p: Placement, (left, top, right, bottom): (f64, f64, f64, f64), radius: f64) {
    let (w, h) = ((right - left) / 2.0, (bottom - top) / 2.0);
    trace(canvas, p, (left + w, top + h), &[frame((-w, -h, w, h), radius)], 1.6, WHITE, 0.95);
}

fn hit(nav: &Navigation, p: Placement, at: POINT) -> Hit {
    let (x, y) = p.local(at);
    if Outline::new((p.width, p.height), RADIUS).at(x, y).0 < 0.0 { return Hit::Outside }
    let page = nav.current();
    if !(PADDING..p.width - PADDING).contains(&x) { return Hit::Empty }
    if page.header() > 0.0 && (PADDING..PADDING + HEADER).contains(&y) { return Hit::Back }
    for (i, top, bottom) in page.shown(nav.cursor().scroll, page.room(p.height)) {
        let (left, right) = page.across(i, p.width);
        if (top..bottom).contains(&y) && (left..right).contains(&x) && !page.items[i].separator { return Hit::Row(i) }
    }
    Hit::Empty
}

/// The area the highlight covers now, if anything is chosen.
fn chosen_area(nav: &Navigation, p: Placement, hovered: Hit) -> Option<(f64, f64, f64, f64)> {
    let page = nav.current();
    if hovered == Hit::Back { return Some((PADDING, PADDING, p.width - PADDING, PADDING + HEADER - 4.0)) }
    let focus = nav.cursor().focus?;
    let (_, top, bottom) = page.shown(nav.cursor().scroll, page.room(p.height)).into_iter().find(|(i, _, _)| *i == focus)?;
    let (left, right) = page.across(focus, p.width);
    Some((left, top, right, bottom))
}

fn paint(nav: &Navigation, p: Placement, typeface: &mut Typography, light: Option<(f64, f64, f64, f64)>, look: &Look, base: &Canvas) -> Canvas {
    let mut canvas = base.clone();
    draw(&mut canvas, nav, p, typeface, light, look);
    canvas
}

/// The same picture again after nothing but the light went from one place to another. Only the rows under it are painted.
fn relight(canvas: &mut Canvas, from: Option<(f64, f64, f64, f64)>, nav: &Navigation, p: Placement, typeface: &mut Typography, light: Option<(f64, f64, f64, f64)>, look: &Look, base: &Canvas) {
    let rows = |area: (f64, f64, f64, f64)| {
        let row = |y: f64| (p.margin() as f64 + y * p.scale).max(0.0) as usize;
        row(area.1 - 2.0).min(canvas.height)..row(area.3 + 3.0).min(canvas.height)
    };
    let mut parts: Vec<_> = [from, light].into_iter().flatten().map(rows).collect();
    if let [a, b] = &parts[..] {
        if a.start < b.end && b.start < a.end { parts = vec![a.start.min(b.start)..a.end.max(b.end)]; }
    }
    for rows in parts {
        let pixels = rows.start * canvas.width..rows.end * canvas.width;
        canvas.pixels[pixels.clone()].copy_from_slice(&base.pixels[pixels]);
        canvas.rows = rows;
        draw(canvas, nav, p, typeface, light, look);
    }
    canvas.rows = 0..canvas.height;
}

fn draw(canvas: &mut Canvas, nav: &Navigation, p: Placement, typeface: &mut Typography, light: Option<(f64, f64, f64, f64)>, look: &Look) {
    let page = nav.current();
    let root = page.header() == 0.0;
    let at = |x, y| (p.margin() as f64 + x * p.scale, p.margin() as f64 + y * p.scale);
    let shown = page.shown(nav.cursor().scroll, page.room(p.height));
    // Pictures that belong together lie in one shallow bed.
    let mut beds: Vec<(f64, f64)> = Vec::new();
    for (_, top, bottom) in shown.iter().filter(|(i, _, _)| page.items[*i].tile.is_some_and(|t| t.column == 0 && t.art != Art::Theme)) {
        match beds.last_mut() {
            Some(bed) if (bed.1 - top).abs() < 0.01 => bed.1 = *bottom,
            _ => beds.push((*top, *bottom)),
        }
    }
    for (top, bottom) in beds {
        rounded(canvas, p, (PADDING, top, p.width - PADDING, bottom), HIGHLIGHT, [0.0, 0.01, 0.10], (0.19, 0.13));
    }
    if let Some(area) = light { highlight(canvas, p, area, if nav.pressed { 1.28 } else { 1.0 }); }
    if !root {
        let y = PADDING + (HEADER - 4.0) / 2.0;
        chevron(canvas, p, (22.0, y), -1.0, SECONDARY, 1.0);
        typeface.text(canvas, &page.title, true, 14.5 * p.scale, at(37.0, y), false, (p.width - 54.0) * p.scale, TEXT);
        // Colors have no names of their own below. The one under the pointer is told here, or else the one in use.
        let nameless = |i: &&Item| i.tile.is_some_and(|t| t.art.is_nameless());
        let told = nav.cursor().focus.map(|f| &page.items[f]).filter(nameless).or_else(|| page.items.iter().find(|i| nameless(i) && i.checked));
        if let Some(item) = told {
            typeface.text(canvas, &item.label, false, 12.5 * p.scale, at(p.width - 18.0, y), true, 110.0 * p.scale, QUIET);
        }
    }
    for (i, top, bottom) in shown {
        // Nothing reaches further than this beyond its own row.
        let row = |y: f64| p.margin() as f64 + y * p.scale;
        if row(bottom + 6.0) < canvas.rows.start as f64 || row(top - 6.0) > canvas.rows.end as f64 { continue }
        let item = &page.items[i];
        let y = (top + bottom) / 2.0;
        if item.separator {
            if !item.label.is_empty() {
                typeface.text(canvas, &item.label, false, 11.5 * p.scale, at(18.0, y + 3.0), false, (p.width - 36.0) * p.scale, QUIET);
                continue;
            }
            // The bed of the pictures already sets them apart.
            let beside = |i: usize| page.items.get(i).is_some_and(|i| i.tile.is_some_and(|t| t.art == Art::Layout));
            if beside(i + 1) || i > 0 && beside(i - 1) { continue }
            line(canvas, p, (18.0, y), (p.width - 18.0, y), 1.0, WHITE, 0.09);
            continue;
        }
        let selected = nav.cursor().focus == Some(i);
        if let Some(tile) = item.tile {
            let (left, right) = page.across(i, p.width);
            let middle = (left + right) / 2.0;
            let marks_itself = matches!(tile.art, Art::Dot | Art::Theme);
            if item.checked && !marks_itself { highlight(canvas, p, (left, top, right, bottom), if selected { 0.6 } else { 0.9 }); }
            let alpha = if !item.enabled { 0.35 } else if item.checked || selected { 1.0 } else { 0.80 };
            let ink = if !item.enabled { DISABLED } else if item.checked || selected { TEXT } else { SECONDARY };
            let swatch = look.swatches.get(&item.command).cloned().unwrap_or_default();
            let art = top + (bottom - top - if tile.art.is_nameless() { 0.0 } else { 17.0 }) / 2.0 + if tile.art.is_nameless() { 0.0 } else { 1.5 };
            match tile.art {
                Art::Layout => layout_art(canvas, p, item.command, (middle, art), &look.dials, alpha),
                Art::Theme => {
                    let piece = (left + 6.0, top + 6.0, right - 6.0, bottom - 22.0);
                    let mood = swatch.mood.unwrap_or_default();
                    if swatch.bare {
                        let paper = mixed(glow(mood)[0], WHITE, 0.86);
                        rounded(canvas, p, piece, 10.0, paper, (0.95, 0.86));
                    } else {
                        glass_piece(canvas, p, piece, 10.0, mood, 1.0);
                    }
                    for (n, colors) in swatch.colors.iter().enumerate() {
                        let level = look.dials.get(n).map_or(0.7, |d| d.1.max(0.3));
                        dial(canvas, p, (middle + 27.0 * (n as f64 - 1.0), (piece.1 + piece.3) / 2.0), 8.8, (-90.0, 360.0), 2.9, (*colors, level), if swatch.bare { INK } else { WHITE }, 1.0);
                    }
                    if item.checked { frame_line(canvas, p, (piece.0 - 2.6, piece.1 - 2.6, piece.2 + 2.6, piece.3 + 2.6), 12.6); }
                }
                Art::Slot => {
                    if swatch.colors.is_empty() {
                        trace(canvas, p, (middle, art), &[vec![(-4.5, 0.0), (4.5, 0.0)], vec![(0.0, -4.5), (0.0, 4.5)]], 1.5, QUIET, 0.6);
                    }
                    for (n, colors) in swatch.colors.iter().enumerate() {
                        dial(canvas, p, (middle + 18.0 * (n as f64 - 1.0), art), 6.0, (-90.0, 360.0), 2.3, (*colors, 0.75), WHITE, alpha);
                    }
                }
                Art::Orb => glass_piece(canvas, p, (middle - 11.5, art - 11.5, middle + 11.5, art + 11.5), 11.5, swatch.mood.unwrap_or_default(), if item.enabled { 1.0 } else { 0.4 }),
                Art::Size => {
                    let grow = 0.62 + 0.20 * tile.column as f64;
                    let (w, h) = (13.0 * grow, 7.6 * grow);
                    rounded(canvas, p, (middle - w, art - h, middle + w, art + h), 4.4 * grow, WHITE, (0.20 * alpha, 0.10 * alpha));
                    trace(canvas, p, (middle, art), &[frame((-w, -h, w, h), 4.0 * grow)], 1.4, ink, alpha);
                }
                Art::Glass => {
                    // The same bright round behind each, seen through ever more glass.
                    let round = (middle - 6.5, art - 2.5);
                    bead(canvas, p, round, 7.0, [[0.98, 0.45, 0.30], [1.0, 0.74, 0.46]], false);
                    let cover = [0.12, 0.58, 0.94][tile.column.min(2)];
                    let area = (middle - 9.0, art - 5.5, middle + 14.0, art + 8.5);
                    glass_piece(canvas, p, area, 5.5, look.mood, cover);
                    let (w, h) = ((area.2 - area.0) / 2.0, (area.3 - area.1) / 2.0);
                    trace(canvas, p, (area.0 + w, area.1 + h), &[frame((-w, -h, w, h), 5.2)], 1.1, WHITE, 0.62 * alpha);
                }
                Art::Letter => {
                    let size = (12.0 + 2.6 * tile.column as f64) * p.scale;
                    let width = typeface.mask("字", false, size).width as f64;
                    let (x, y) = at(middle, art);
                    typeface.text(canvas, "字", false, size, (x - width / 2.0, y), false, 40.0 * p.scale, ink);
                }
                Art::Dot => {
                    let radius = if tile.columns > 5 { 7.8 } else { 9.6 } + if selected { 0.9 } else { 0.0 };
                    match swatch.colors.first() {
                        Some(colors) => bead(canvas, p, (middle, art), radius, *colors, item.checked),
                        None => {
                            trace(canvas, p, (middle, art), &[arc((0.0, 0.0), radius - 0.7, 0.0, 360.0), vec![(-4.6, 4.6), (4.6, -4.6)]], 1.4, SECONDARY, 0.9);
                            if item.checked { trace(canvas, p, (middle, art), &[arc((0.0, 0.0), radius + 3.2, 0.0, 360.0)], 1.7, WHITE, 0.95); }
                        }
                    }
                }
            }
            if !tile.art.is_nameless() {
                let size = 11.5 * p.scale;
                let room = (right - left - 6.0) * p.scale;
                let width = (typeface.mask(short(&item.label), false, size).width as f64).min(room * 0.99);
                let (x, y) = at(middle, bottom - if tile.art == Art::Theme { 11.0 } else { 12.0 });
                typeface.text(canvas, short(&item.label), false, size, (x - width / 2.0, y), false, room, ink);
            }
            continue;
        }
        let is_news = item.command == 17;
        let color = if !item.enabled { DISABLED } else if is_news { ACCENT } else { TEXT };
        let icon = if !item.enabled { DISABLED } else if is_news { ACCENT } else if selected { TEXT } else { SECONDARY };
        if root { root_icon(canvas, p, item, (25.0, y), icon); }
        let x = if root { 43.0 } else { 18.0 };
        let end = p.width - 18.0;
        let mut free = end;
        if !item.shortcut.is_empty() {
            let size = 11.0 * p.scale;
            let width = typeface.mask(&item.shortcut, false, size).width as f64 / p.scale;
            rounded(canvas, p, (end - width - 11.0, y - 8.5, end + 1.0, y + 8.5), 5.5, WHITE, (0.15, 0.11));
            typeface.text(canvas, &item.shortcut, false, size, at(end - 5.0, y), true, 40.0 * p.scale, icon);
            free -= width + 18.0;
        } else if item.child.is_some() {
            chevron(canvas, p, (end - 3.0, y), 1.0, icon, if selected { 0.95 } else { 0.6 });
            free -= 14.0;
            if !item.value.is_empty() {
                let size = 12.5 * p.scale;
                let width = typeface.mask(&item.value, false, size).width as f64 / p.scale;
                typeface.text(canvas, &item.value, false, size, at(free, y), true, 112.0 * p.scale, QUIET);
                free -= width.min(112.0) + 10.0;
            }
        } else if is_switch(item.command) {
            switch(canvas, p, (end + 1.0, y), nav.switches.get(&item.command).copied().unwrap_or(item.checked as u8 as f64), item.enabled);
            free -= 38.0;
        } else if item.checked {
            tick(canvas, p, (end - 6.0, y), if item.enabled { ACCENT } else { DISABLED });
            free -= 20.0;
        }
        typeface.text(canvas, &item.label, false, 14.0 * p.scale, at(x, y), false, (free - x).max(12.0) * p.scale, color);
    }
    let room = page.room(p.height);
    let max_scroll = page.last_scroll(room);
    if max_scroll > 0 {
        // A quiet proportional indicator, not a second scrollbar window.
        let top = PADDING + page.header() + 3.0;
        let travel = (room - 6.0).max(1.0);
        let thumb = (travel * room / page.total()).clamp(16.0_f64.min(travel), travel);
        let y = top + (travel - thumb) * nav.cursor().scroll as f64 / max_scroll as f64;
        line(canvas, p, (p.width - 3.6, y), (p.width - 3.6, y + thumb), 2.4, WHITE, 0.34);
    }
}

/// A page on its way out: what it was painted on, how it looked, and where.
struct Leaving { start: Instant, forward: bool, base: Canvas, full: Canvas, place: Placement }

/// How far a page is in, `t` from 0 to 1: a spring that comes to rest without swinging over, as the card's own on the Mac.
fn pushed(t: f64) -> f64 {
    let (t, pull) = (t.clamp(0.0, 1.0), 8.0);
    let at = |t: f64| 1.0 - (1.0 + pull * t) * (-pull * t).exp();
    at(t) / at(1.0)
}

/// Where the way back begins for a page that was `t` of its way in.
fn turned_back(t: f64) -> f64 {
    let (left, mut low, mut high) = (1.0 - pushed(t), 0.0, 1.0);
    for _ in 0..30 {
        let mid = (low + high) / 2.0;
        if pushed(mid) < left { low = mid } else { high = mid }
    }
    low
}

/// Between two pages. The next one comes in from the right over one that gives way a little and fades, and goes back out the way
/// it came; the glass grows or shrinks with them.
fn turning(leaving: &Leaving, t: f64, place: Placement, base: &Canvas, full: &Canvas) -> (Placement, Canvas) {
    let share = pushed(t);
    let mid = |a: f64, b: f64| a + (b - a) * share;
    let whole = |a: i32, b: i32| mid(a as f64, b as f64).round() as i32;
    // Between two pixels the rim would flicker.
    let even = |a: f64, b: f64| if a == b { a } else { (mid(a, b) * place.scale).round() / place.scale };
    let old = leaving.place;
    let now = Placement {
        left: whole(old.left, place.left), top: whole(old.top, place.top),
        width: even(old.width, place.width), height: even(old.height, place.height), scale: place.scale,
    };
    let (size, margin, rim) = (now.size(), now.margin() as usize, (2.0 * now.scale).ceil() as usize);
    let edge = margin + (40.0 * now.scale) as usize;
    let mut canvas = quotaglass_glass::stretched(&leaving.base, base, size, edge, share);
    // The page that lies deeper is the one that only gives way. `inward` is how far the other one is in.
    let inward = if leaving.forward { share } else { 1.0 - share };
    let under = (-0.3 * now.width * inward, 1.0 - inward * 1.1);
    let over = (now.width * (1.0 - inward), inward * 2.5);
    let (gone, come) = if leaving.forward { (under, over) } else { (over, under) };
    // Nothing leaves the glass, and its edge stays as it is.
    let inner = if share >= 1.0 || share <= 0.0 { (0, 0, size.0, size.1) }
        else { (margin + rim, margin + rim, size.0 - margin - rim, size.1 - margin - rim) };
    // Both are written on the same glass, so the one below ends where the other begins.
    let covered = (inner.0, inner.1, inner.2.min(margin + (over.0 * now.scale).round() as usize), inner.3);
    for (page, (shift, share), is_under) in
        [((&leaving.base, &leaving.full), gone, leaving.forward), ((base, full), come, !leaving.forward)]
    {
        let room = if is_under && share < 1.0 { covered } else { inner };
        quotaglass_glass::carry_over(&mut canvas, page, (shift * now.scale).round() as i32, share, room);
    }
    (now, canvas)
}

fn eased(t: f64) -> f64 { 1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3) }

fn crossfade(from: &Canvas, to: &Canvas, share: f64) -> Canvas {
    if (from.width, from.height) != (to.width, to.height) || share >= 1.0 {
        return to.clone();
    }
    if share <= 0.0 { return from.clone(); }
    let weight = (share * 256.0).round() as u32;
    let mut result = to.clone();
    for (pixel, old) in result.pixels.iter_mut().zip(from.pixels.iter()) {
        for index in 0..4 {
            pixel[index] = ((old[index] as u32 * (256 - weight) + pixel[index] as u32 * weight + 128) >> 8) as u8;
        }
    }
    result
}

// The first few pixels of a menu move toward its chosen anchor, never across
// the edge of the work area, including monitors with negative coordinates.
fn opening_place(mut p: Placement, positions: &Positioner, amount: f64) -> Placement {
    let offset = (6.0 * p.scale * amount).round() as i32;
    let work = positions.screen.work;
    let margin = p.margin();
    p.top = (p.top + if positions.upwards { offset } else { -offset })
        .clamp(work.top + margin, work.bottom - margin - (p.height * p.scale).round() as i32);
    p
}


unsafe fn publish_picture(window: HWND, p: Placement, canvas: &Canvas, alpha: f64) -> bool {
    let Some(mut picture) = Picture::new(canvas.width, canvas.height) else { return false };
    picture.pixels_mut().copy_from_slice(&canvas.pixels);
    let dc = CreateCompatibleDC(null_mut());
    if dc.is_null() { return false }
    let old = SelectObject(dc, picture.bitmap);
    let (left, top) = p.outer();
    let position = POINT { x: left, y: top };
    let size = SIZE { cx: canvas.width as i32, cy: canvas.height as i32 };
    let source = POINT::default();
    let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: (alpha.clamp(0.0, 1.0) * 255.0) as u8, AlphaFormat: AC_SRC_ALPHA as u8 };
    let ok = UpdateLayeredWindow(window, null_mut(), &position, &size, dc, &source, 0, &blend, ULW_ALPHA) != 0;
    SelectObject(dc, old);
    DeleteDC(dc);
    ok
}

/// The window procedure only observes synchronous cancellation/focus events.
/// Menu interaction itself stays in the small native modal loop, out of the
/// App's borrow and without hooks, timer or polling. Capture cannot leak.
unsafe fn cancel(window: HWND) {
    if ARMED.with(Cell::get) && !CANCELED.with(|v| v.replace(true)) {
        // A synchronous sent activation/capture message can run inside
        // GetMessageW without making it return. Queue a wake so dismissal
        // releases capture even if the user never moves the pointer again.
        PostMessageW(window, WM_NULL, 0, 0);
    }
}

/// A dismissed window has no capture, actions, or focus. Its final image
/// fades independently while the real application message loop keeps running.
struct Dismissing {
    since: Instant,
    picture: Canvas,
    place: Placement,
    positions: Positioner,
    alpha: f64,
}
const DISMISS_TIMER: usize = 1;

unsafe fn stop_dismissal() {
    let old = CLOSING_WINDOW.with(|slot| slot.replace(null_mut()));
    if !old.is_null() && IsWindow(old) != 0 { DestroyWindow(old); }
}

unsafe fn dismiss(window: HWND, picture: Canvas, place: Placement, positions: Positioner, alpha: f64) {
    stop_dismissal();
    if !moves() || alpha <= 0.0 { DestroyWindow(window); return; }
    let style = GetWindowLongW(window, GWL_EXSTYLE) as u32;
    SetWindowLongW(window, GWL_EXSTYLE, (style | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE) as i32);
    let state = Box::new(Dismissing { since: Instant::now(), picture, place, positions, alpha });
    SetWindowLongPtrW(window, GWLP_USERDATA, Box::into_raw(state) as isize);
    CLOSING_WINDOW.with(|slot| slot.set(window));
    if SetTimer(window, DISMISS_TIMER, 15, None) == 0 { DestroyWindow(window); }
}

unsafe extern "system" fn window_message(window: HWND, message: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let state = GetWindowLongPtrW(window, GWLP_USERDATA) as *mut Dismissing;
    if !state.is_null() {
        match message {
            WM_TIMER if wp == DISMISS_TIMER => {
                let state = &*state;
                let t = state.since.elapsed().as_secs_f64() * 1000.0 / CLOSING;
                let p = opening_place(state.place, &state.positions, eased(t));
                if t >= 1.0 || !moves() || !publish_picture(window, p, &state.picture, state.alpha * (1.0 - eased(t))) {
                    DestroyWindow(window);
                }
                return 0;
            }
            WM_SETTINGCHANGE | WM_DISPLAYCHANGE | WM_DPICHANGED | WM_CLOSE => {
                DestroyWindow(window);
                return 0;
            }
            WM_NCDESTROY => {
                KillTimer(window, DISMISS_TIMER);
                SetWindowLongPtrW(window, GWLP_USERDATA, 0);
                drop(Box::from_raw(state));
                CLOSING_WINDOW.with(|slot| if slot.get() == window { slot.set(null_mut()) });
                return DefWindowProcW(window, message, wp, lp);
            }
            WM_NCHITTEST => return HTTRANSPARENT as LRESULT,
            _ => return DefWindowProcW(window, message, wp, lp),
        }
    }
    match message {
        WM_ACTIVATE if wp & 0xffff == WA_INACTIVE as usize => {
            cancel(window);
            0
        }
        WM_CAPTURECHANGED | WM_CANCELMODE | WM_CLOSE | WM_DPICHANGED | WM_DISPLAYCHANGE | WM_SETTINGCHANGE => {
            cancel(window);
            0
        }
        WM_ERASEBKGND => 1,
        _ => DefWindowProcW(window, message, wp, lp),
    }
}

unsafe fn make_window(owner: HWND) -> HWND {
    let instance = GetModuleHandleW(null());
    let class = WNDCLASSW {
        lpfnWndProc: Some(window_message), hInstance: instance, hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        lpszClassName: CLASS, ..Default::default()
    };
    RegisterClassW(&class);
    CreateWindowExW(WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST, CLASS, TITLE, WS_POPUP,
        0, 0, 0, 0, owner, null_mut(), instance, null())
}

unsafe fn native_needed() -> bool {
    let mut high = HIGHCONTRASTW { cbSize: size_of::<HIGHCONTRASTW>() as u32, ..Default::default() };
    let mut reader = 0i32;
    std::env::var_os("QUOTAGLASS_NATIVE_MENU").is_some()
        || (SystemParametersInfoW(SPI_GETHIGHCONTRAST, high.cbSize, (&raw mut high).cast(), 0) != 0
            && high.dwFlags & HCF_HIGHCONTRASTON != 0)
        || (SystemParametersInfoW(SPI_GETSCREENREADER, 0, (&raw mut reader).cast(), 0) != 0 && reader != 0)
}

fn cursor_position() -> POINT {
    let mut point = POINT::default();
    unsafe { GetCursorPos(&mut point) };
    point
}

/// Whether Windows itself is set to show things moving.
unsafe fn moves() -> bool {
    let mut on = 1i32;
    SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut on).cast(), 0) == 0 || on != 0
}

/// The open menu, kept while the card takes over what was chosen in it.
pub struct Session {
    window: HWND,
    positions: Positioner,
    frost: Frost,
    typeface: Typography,
    path: Vec<(String, Cursor)>,
    hovered: Hit,
    picture: Canvas,
    place: Placement,
    switches: HashMap<u32, f64>,
}

impl Session {
    pub fn close(self) { unsafe { DestroyWindow(self.window); } }

    /// The card looks at the desktop behind it when its glass changes. The menu steps out of that picture meanwhile.
    pub fn aside(&self, on: bool) {
        unsafe {
            let style = GetWindowLongW(self.window, GWL_EXSTYLE) as u32;
            let style = if on { style | WS_EX_TRANSPARENT } else { style & !WS_EX_TRANSPARENT };
            SetWindowLongW(self.window, GWL_EXSTYLE, style as i32);
            SetWindowDisplayAffinity(self.window, if on { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE });
        }
    }
}

unsafe fn custom(menu: HMENU, owner: HWND, anchor: POINT, look: &Look, session: &mut Option<Session>) -> Option<u32> {
    let before = session.take();
    let resumed = before.is_some();
    let answer = modal(menu, owner, anchor, look, before, session);
    // The system's own menu must not come up in the middle of a choice.
    if resumed { Some(answer.unwrap_or(0)) } else { answer }
}

unsafe fn modal(menu: HMENU, owner: HWND, anchor: POINT, look: &Look, before: Option<Session>, session: &mut Option<Session>) -> Option<u32> {
    if before.as_ref().is_some_and(|b| IsWindow(b.window) == 0) { return None }
    let discard = |before: &Option<Session>| if let Some(b) = before { DestroyWindow(b.window); };
    let mut pages = Vec::new();
    if read_page(menu, String::new(), &mut pages).is_none() || pages[0].items.is_empty() { discard(&before); return None }
    arrange(&mut pages);
    let animated = moves();
    let is_new = before.is_none();
    let (mut kept, path, mut hovered, previous) = match before {
        Some(b) => ((b.window, b.positions, b.frost, b.typeface), b.path, b.hovered, Some((b.picture, b.place, b.switches))),
        None => {
            let positions = Positioner::new(system::screen_at(anchor), anchor, look.card, &pages[0])?;
            let frost = Frost::new(&positions, &pages);
            let mut typeface = Typography::new(&pages);
            // Verify each font role separately, so a valid Latin half cannot hide a
            // failed CJK or title face. The native menu remains usable if any role is
            // unavailable; successful masks/handles are cached for this session.
            for (sample, strong, pixels) in [("额度", false, 14.0), ("QuotaGlass", false, 14.0),
                ("更多外观", true, 14.5), ("Claude", true, 14.5), ("F5", false, 11.0)]
            {
                if typeface.mask(sample, strong, pixels * positions.screen.scale).width == 0 { return None }
            }
            let window = make_window(owner);
            if window.is_null() { return None }
            ((window, positions, frost, typeface), Vec::new(), Hit::Outside, None)
        }
    };
    let (window, positions, frost, typeface) = (kept.0, &kept.1, &kept.2, &mut kept.3);
    let mut nav = Navigation::new(pages);
    nav.resume(&path);
    let mut placement = positions.page(nav.current());
    nav.reveal(placement.height);
    let mut switch_motion = Vec::new();
    if animated {
        if let Some((_, _, old)) = &previous {
            for item in &nav.current().items {
                let target = item.checked as u8 as f64;
                if is_switch(item.command) {
                    if let Some(from) = old.get(&item.command).copied().filter(|from| *from != target) {
                        switch_motion.push((item.command, from, target));
                    }
                }
            }
        }
    }
    nav.switches.extend(switch_motion.iter().map(|(id, from, _)| (*id, *from)));
    let mut switched = (!switch_motion.is_empty()).then(Instant::now);
    let mut base = surface(placement, Some(frost), look.mood);
    let mut last_pointer = cursor_position();
    let mut pressed = None;
    let mut light = chosen_area(&nav, placement, hovered);
    let initial = paint(&nav, placement, typeface, light, look, &base);
    let opening = is_new && animated;
    let start_place = if opening { opening_place(placement, positions, 1.0) } else { placement };
    let mut fade = previous.filter(|(picture, at, _)| animated && switched.is_none() && picture.width == initial.width && picture.height == initial.height
        && at.left == placement.left && at.top == placement.top)
        .map(|(picture, _, _)| (Instant::now(), CHOICE, picture));
    let mut displayed = fade.as_ref().map_or_else(|| initial.clone(), |(_, _, old)| old.clone());
    let mut display_place = start_place;
    let mut display_alpha = if opening { 0.0 } else { 1.0 };
    if !publish_picture(window, display_place, &displayed, display_alpha) {
        DestroyWindow(window);
        return None;
    }
    // What still moves: the menu coming up, a page coming in from one side, the highlight on its way to another row.
    let mut opened = opening.then(Instant::now);
    let mut turned: Option<Leaving> = None;
    let mut glided: Option<(Instant, (f64, f64, f64, f64))> = None;
    let mut full = initial;
    CANCELED.with(|v| v.set(false));
    if is_new {
        ShowWindow(window, SW_SHOW);
        SetForegroundWindow(window);
        SetFocus(window);
    }
    SetCapture(window);
    if GetForegroundWindow() != window || GetCapture() != window {
        if GetCapture() == window { ReleaseCapture(); }
        DestroyWindow(window);
        return None;
    }
    ARMED.with(|v| v.set(true));
    let mut command = 0;
    let mut stay = false;
    let mut restore_focus = true;
    let mut message = MSG::default();
    while !CANCELED.with(Cell::get) && IsWindow(window) != 0 {
        let frame_started = Instant::now();
        let (moving_behind, handles, handle_count) = crate::app::animate_while_menu();
        if CANCELED.with(Cell::get) { break; }
        let moving_menu = opened.is_some() || turned.is_some() || glided.is_some() || fade.is_some() || switched.is_some();
        if moving_menu {
            let since = |start: Instant, whole: f64| start.elapsed().as_secs_f64() * 1000.0 / whole;
            let mut p = placement;
            let mut alpha = 1.0;
            if let Some(start) = opened {
                let t = since(start, OPENING);
                alpha = eased(t);
                p = opening_place(p, positions, 1.0 - eased(t));
                if t >= 1.0 { opened = None; }
            }
            if let Some((start, from)) = glided {
                let t = since(start, GLIDING);
                let to = chosen_area(&nav, placement, hovered);
                let before = light;
                light = to.map(|to| {
                    let e = eased(t);
                    let mid = |a: f64, b: f64| a + (b - a) * e;
                    (mid(from.0, to.0), mid(from.1, to.1), mid(from.2, to.2), mid(from.3, to.3))
                });
                if t >= 1.0 || to.is_none() { glided = None; light = to; }
                relight(&mut full, before, &nav, placement, typeface, light, look, &base);
            }
            if let Some(start) = switched {
                let t = since(start, CHOICE);
                for (id, from, to) in &switch_motion {
                    nav.switches.insert(*id, from + (to - from) * eased(t));
                }
                if t >= 1.0 {
                    nav.switches.clear();
                    switched = None;
                }
                full = paint(&nav, placement, typeface, light, look, &base);
            }
            if turned.as_ref().is_some_and(|l| since(l.start, TURNING) >= 1.0) { turned = None; }
            if let Some(leaving) = &turned {
                let (now, canvas) = turning(leaving, since(leaving.start, TURNING), placement, &base, &full);
                display_place = now;
                displayed = canvas;
            } else {
                display_place = p;
                displayed = if let Some((start, duration, old)) = &fade {
                    let t = since(*start, *duration);
                    let picture = crossfade(old, &full, eased(t));
                    if t >= 1.0 { fade = None; }
                    picture
                } else { full.clone() };
            }
            display_alpha = alpha;
            let ok = publish_picture(window, display_place, &displayed, display_alpha);
            if !ok { break }
        }
        if moving_menu || moving_behind {
            // One step for each picture the screen shows. Anything the hand does comes first.
            if PeekMessageW(&mut message, null_mut(), 0, 0, PM_NOREMOVE) == 0 {
                let flush_started = Instant::now();
                let showed = system::wait_for_screen();
                // A DwmFlush that returns immediately does not pace this
                // window. Bound fallback frame rate, but don't penalize an
                // actual high-refresh display which is waiting for v-sync.
                if !showed || flush_started.elapsed() < std::time::Duration::from_millis(2) {
                    if let Some(left) = std::time::Duration::from_millis(12).checked_sub(frame_started.elapsed()) {
                        std::thread::sleep(left);
                    }
                }
                continue;
            }
        } else if handle_count > 0 {
            // With no moving pixels, wake only for input or child completion;
            // otherwise a quiet menu could defer a completed refresh until it
            // closes. The next iteration reaps whichever child has finished.
            let woke = MsgWaitForMultipleObjectsEx(handle_count as u32, handles.as_ptr(), INFINITE, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            if woke.wrapping_sub(WAIT_OBJECT_0) < handle_count as u32 { continue; }
            if woke == WAIT_FAILED { break; }
            if CANCELED.with(Cell::get) { break; }
        }
        let got = if handle_count > 0 || moving_menu || moving_behind {
            // MsgWait can wake for a synchronous sent message; do not enter
            // an uninterruptible GetMessage wait in that case.
            if PeekMessageW(&mut message, null_mut(), 0, 0, PM_REMOVE) == 0 { continue; }
            if message.message == WM_QUIT { 0 } else { 1 }
        } else {
            GetMessageW(&mut message, null_mut(), 0, 0)
        };
        if got == 0 { restore_focus = false; PostQuitMessage(message.wParam as i32); break }
        if got < 0 || CANCELED.with(Cell::get) { restore_focus = false; break }
        if message.hwnd != window {
            TranslateMessage(&message);
            DispatchMessageW(&message);
            continue;
        }
        let mut redraw = false;
        let mut changed_page = false;
        let depth = nav.stack.len();
        let mut selected = Selection::None;
        let hit_now = |at: POINT| {
            if let Some(leaving) = &turned {
                if matches!(hit(&nav, display_place, at), Hit::Outside) { return Hit::Outside; }
                let share = pushed(leaving.start.elapsed().as_secs_f64() * 1000.0 / TURNING);
                let inward = if leaving.forward { share } else { 1.0 - share };
                let mut p = placement;
                p.left = display_place.left + (if leaving.forward { display_place.width * (1.0 - inward) } else { -0.3 * display_place.width * inward } * p.scale).round() as i32;
                p.top = display_place.top;
                // Back may be visible on the new page immediately, but don't
                // activate any covered row or the old page underneath it.
                let local_x = (at.x - display_place.left) as f64 / p.scale;
                if !leaving.forward && local_x >= display_place.width * (1.0 - inward) {
                    return Hit::Empty;
                }
                match hit(&nav, p, at) { Hit::Outside => Hit::Empty, hit => hit }
            } else {
                hit(&nav, display_place, at)
            }
        };
        match message.message {
            WM_MOUSEMOVE => {
                let at = message.pt;
                if (at.x, at.y) != (last_pointer.x, last_pointer.y) {
                    last_pointer = at;
                    let over = hit_now(at);
                    if over != hovered || matches!(over, Hit::Row(i) if nav.cursor().focus != Some(i)) {
                        hovered = over;
                        nav.focus(if let Hit::Row(i) = over { Some(i) } else { None });
                        redraw = true;
                    }
                }
            }
            WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN => {
                let over = hit_now(message.pt);
                if over == Hit::Outside { restore_focus = false; break }
                pressed = match message.message {
                    WM_LBUTTONDOWN => Some((WM_LBUTTONUP, over)),
                    WM_RBUTTONDOWN => Some((WM_RBUTTONUP, over)),
                    _ => None,
                };
                hovered = over;
                nav.focus(if let Hit::Row(i) = over { Some(i) } else { None });
                nav.pressed = pressed.is_some() && match over {
                    Hit::Row(i) => nav.current().items[i].enabled,
                    Hit::Back => true,
                    _ => false,
                };
                redraw = true;
            }
            WM_LBUTTONUP | WM_RBUTTONUP => {
                let over = hit_now(message.pt);
                nav.pressed = false;
                redraw = true;
                if pressed.take() == Some((message.message, over)) {
                    match over {
                        Hit::Back => changed_page = nav.back(),
                        Hit::Row(i) => selected = nav.enter(i, false),
                        _ => {}
                    }
                }
            }
            WM_MOUSEWHEEL => {
                let delta = (message.wParam >> 16) as i16;
                if delta != 0 {
                    nav.scroll(if delta > 0 { -3 } else { 3 }, placement.height);
                    redraw = true;
                }
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => match message.wParam as VIRTUAL_KEY {
                VK_ESCAPE => break,
                VK_LEFT | VK_RIGHT if nav.sideways(message.wParam as VIRTUAL_KEY == VK_LEFT) => {
                    hovered = Hit::Empty;
                    redraw = true;
                }
                VK_LEFT | VK_BACK => changed_page = nav.back(),
                VK_RIGHT | VK_RETURN | VK_SPACE => {
                    if let Some(i) = nav.cursor().focus {
                        selected = nav.enter(i, message.wParam as VIRTUAL_KEY == VK_RIGHT);
                    }
                }
                VK_DOWN | VK_UP | VK_HOME | VK_END | VK_TAB => {
                    let key = message.wParam as VIRTUAL_KEY;
                    let backwards = key == VK_UP || key == VK_END || key == VK_TAB && GetKeyState(VK_SHIFT as i32) < 0;
                    nav.moved(backwards, key == VK_HOME || key == VK_END, placement.height);
                    hovered = Hit::Empty;
                    redraw = true;
                }
                VK_PRIOR | VK_NEXT => {
                    nav.scroll(if message.wParam as VIRTUAL_KEY == VK_PRIOR { -6 } else { 6 }, placement.height);
                    redraw = true;
                }
                VK_F5 if nav.current().title.is_empty() => {
                    if let Some(i) = nav.current().items.iter().position(|i| i.command == 1) { selected = nav.enter(i, false); }
                }
                _ => { TranslateMessage(&message); DispatchMessageW(&message); }
            },
            _ => { TranslateMessage(&message); DispatchMessageW(&message); }
        }
        match selected {
            Selection::Command(id) => {
                command = id;
                stay = stays(id);
                break
            }
            Selection::Page => changed_page = true,
            Selection::None => {}
        }
        if changed_page {
            let old = placement;
            placement = positions.page(nav.current());
            nav.reveal(placement.height);
            let old_base = std::mem::replace(&mut base, surface(placement, Some(frost), look.mood));
            hovered = Hit::Empty;
            glided = None;
            if animated {
                let forward = nav.stack.len() > depth;
                // Turned back halfway, it goes back from where it is.
                let interrupted = turned.take();
                let (done, place, base, full) = match interrupted {
                    Some(l) if l.forward != forward => (
                        turned_back(l.start.elapsed().as_secs_f64() * 1000.0 / TURNING), old, old_base, full.clone(),
                    ),
                    Some(_) => (0.0, display_place, surface(display_place, Some(frost), look.mood), displayed.clone()),
                    None => (0.0, old, old_base, full.clone()),
                };
                let start = Instant::now().checked_sub(std::time::Duration::from_secs_f64(done * TURNING / 1000.0)).unwrap_or_else(Instant::now);
                turned = Some(Leaving { start, forward, base, full, place });
            }
            pressed = None;
            nav.pressed = false;
            fade = None;
            nav.switches.clear();
            switched = None;
            redraw = true;
        }
        if redraw && !CANCELED.with(Cell::get) {
            let to = chosen_area(&nav, placement, hovered);
            // To the next row it glides. Over a whole page, or from nowhere, it is simply there.
            glided = light.zip(to).filter(|(a, b)| animated && !changed_page && !nav.pressed && a != b && (a.1 - b.1).abs() < 3.0 * ROW)
                .map(|(from, _)| (Instant::now(), from));
            if glided.is_none() {
                light = to;
                full = paint(&nav, placement, typeface, light, look, &base);
                if opened.is_none() && turned.is_none() {
                    if animated && switched.is_none() && displayed.width == full.width && displayed.height == full.height && displayed.pixels != full.pixels {
                        fade = Some((Instant::now(), PRESS, displayed.clone()));
                    } else {
                        display_place = placement;
                        display_alpha = 1.0;
                        displayed = full.clone();
                        if !publish_picture(window, display_place, &displayed, display_alpha) { break }
                    }
                } else if changed_page { fade = None; }
            }
        }
    }
    if stay && !CANCELED.with(Cell::get) && IsWindow(window) != 0 {
        ARMED.with(|v| v.set(false));
        // The next modal round begins at the actual last visible frame, so a
        // fast reversal of a choice never flickers back to an old selection.
        let path = nav.path();
        let switches = nav.current().items.iter().filter(|item| is_switch(item.command)).map(|item|
            (item.command, nav.switches.get(&item.command).copied().unwrap_or(item.checked as u8 as f64))).collect();
        let (window, positions, frost, typeface) = kept;
        *session = Some(Session { window, positions, frost, typeface, path, hovered, picture: displayed, place: display_place, switches });
        return Some(command);
    }
    // Releasing capture itself sends WM_CAPTURECHANGED; disarm first.
    // Canceled while nothing else has taken the focus: the card gets it back. Left without an owner it would fall to the
    // desktop, which then covers the card and swallows the next click.
    let restore_focus = restore_focus || CANCELED.with(Cell::get);
    ARMED.with(|v| v.set(false));
    let was_active = GetForegroundWindow() == window;
    if GetCapture() == window { ReleaseCapture(); }
    if IsWindow(window) != 0 {
        if animated && message.message != WM_QUIT {
            dismiss(window, displayed, display_place, *positions, display_alpha);
        } else { DestroyWindow(window); }
    }
    if restore_focus && was_active && IsWindow(owner) != 0 { SetForegroundWindow(owner); }
    Some(command)
}

/// Shows the menu and answers with what was chosen. When that keeps the menu open, `session` holds it for the next call.
pub unsafe fn track(menu: HMENU, owner: HWND, at: POINT, look: &Look, session: &mut Option<Session>) -> u32 {
    if menu.is_null() { return 0 }
    if ACTIVE.with(|active| active.replace(true)) { DestroyMenu(menu); return 0 }
    stop_dismissal();
    let chosen = if native_needed() && session.is_none() { None } else { custom(menu, owner, at, look, session) }.unwrap_or_else(|| {
        SetForegroundWindow(owner);
        TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, at.x, at.y, 0, owner, null()) as u32
    });
    DestroyMenu(menu);
    ACTIVE.with(|v| v.set(false));
    PostMessageW(owner, WM_NULL, 0, 0);
    chosen
}

/// Each page of a menu as it would look over a wallpaper, for the gallery.
pub unsafe fn preview(menu: HMENU, look: &Look, scale: f64, behind: impl Fn(f64, f64) -> [u8; 4]) -> Vec<(String, Canvas)> {
    let mut pages = Vec::new();
    if read_page(menu, String::new(), &mut pages).is_none() { return Vec::new() }
    arrange(&mut pages);
    let mut typeface = Typography::new(&pages);
    let mut nav = Navigation::new(pages);
    (0..nav.pages.len()).filter_map(|page| {
        if nav.pages[page].items.is_empty() { return None }
        nav.stack = vec![Cursor { page, focus: None, scroll: 0 }];
        nav.moved(false, false, 9999.0);
        let current = nav.current();
        let p = Placement { left: 0, top: 0, width: current.width(400.0), height: current.height(760.0), scale };
        let (w, h) = Backdrop::size(p.width, p.height);
        let cells: Vec<_> = (0..w * h).map(|i| behind((i % w) as f64 * crate::paint::CELL, (i / w) as f64 * crate::paint::CELL)).collect();
        let frost = Frost { picture: Some(Backdrop::new(w, h, &cells)), origin: (0, 0) };
        let base = surface(p, Some(&frost), look.mood);
        let light = chosen_area(&nav, p, Hit::Empty);
        Some((nav.current().title.clone(), paint(&nav, p, &mut typeface, light, look, &base)))
    }).collect()
}

/// The way from the first page to the one called `title`, or back, in `count` steps, for the gallery.
pub unsafe fn preview_turn(menu: HMENU, look: &Look, scale: f64, title: &str, forward: bool, count: usize,
    behind: impl Fn(f64, f64) -> [u8; 4]) -> Vec<Canvas> {
    let mut pages = Vec::new();
    if read_page(menu, String::new(), &mut pages).is_none() { return Vec::new() }
    arrange(&mut pages);
    let mut typeface = Typography::new(&pages);
    let mut nav = Navigation::new(pages);
    let Some(target) = nav.pages.iter().position(|p| p.title == title) else { return Vec::new() };
    let (w, h) = Backdrop::size(400.0, 760.0);
    let cells: Vec<_> = (0..w * h).map(|i| behind((i % w) as f64 * crate::paint::CELL, (i / w) as f64 * crate::paint::CELL)).collect();
    let frost = Frost { picture: Some(Backdrop::new(w, h, &cells)), origin: (0, 0) };
    let mut show = |page: usize| {
        nav.stack = vec![Cursor { page, focus: None, scroll: 0 }];
        let current = nav.current();
        let p = Placement { left: 0, top: 0, width: current.width(400.0), height: current.height(760.0), scale };
        let base = surface(p, Some(&frost), look.mood);
        let full = paint(&nav, p, &mut typeface, None, look, &base);
        (p, base, full)
    };
    let (from, to) = if forward { (0, target) } else { (target, 0) };
    let ((place, base, full), (p, new_base, new_full)) = (show(from), show(to));
    let leaving = Leaving { start: Instant::now(), forward, base, full, place };
    (0..count).map(|i| turning(&leaving, i as f64 / (count - 1).max(1) as f64, p, &new_base, &new_full).1).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_turning_page_starts_as_the_old_one_ends_as_the_new_one_and_stays_on_the_glass() {
        let words = |title: &str, count: u32| Page { title: title.into(), items: (0..count).map(|i| action("更多设置", 200 + i, true)).collect() };
        let frost = Frost { picture: None, origin: (0, 0) };
        for (scale, old, new) in [(1.0, words("", 9), words("更多设置", 5)), (1.5, words("更多设置", 4), words("", 8))] {
            let show = |page: &Page| {
                let p = Placement { left: 40, top: 60, width: 262.0, height: page.height(900.0), scale };
                let nav = Navigation::new(vec![Page { title: page.title.clone(), items: page.items.clone() }]);
                let base = surface(p, Some(&frost), Mood::Blue);
                let full = paint(&nav, p, &mut Typography::new(std::slice::from_ref(page)), None, &Look::default(), &base);
                (p, base, full)
            };
            let ((place, base, full), (p, new_base, new_full)) = (show(&old), show(&new));
            let (first, last) = (full.pixels.clone(), new_full.pixels.clone());
            let leaving = Leaving { start: Instant::now(), forward: new.title.len() > old.title.len(), base, full, place };
            let at = |t: f64| turning(&leaving, t, p, &new_base, &new_full);
            assert!(at(0.0).1.pixels == first && at(1.0).1.pixels == last, "no jump at either end");
            for t in [0.05, 0.2, 0.5, 0.9] { assert!((pushed(t) + pushed(turned_back(t)) - 1.0).abs() < 1e-6); }
            let mut before = place.height;
            for i in 1..=20 {
                let (now, canvas) = at(i as f64 / 20.0);
                assert!((now.height - before) * (p.height - place.height) >= 0.0, "it only grows or only shrinks");
                before = now.height;
                let bare = surface(now, Some(&frost), Mood::Blue);
                assert!(canvas.pixels.iter().zip(&bare.pixels).all(|(a, b)| a[3].abs_diff(b[3]) <= 40), "nothing leaves the glass");
            }
        }
    }

    fn action(label: &str, command: u32, enabled: bool) -> Item {
        Item { label: label.into(), command, enabled, ..Default::default() }
    }
    fn page(items: Vec<Item>) -> Page { Page { title: String::new(), items } }

    #[test]
    fn navigation_preserves_checked_and_disabled_commands_and_back_state() {
        let mut nav = Navigation::new(vec![
            page(vec![action("刷新额度", 1, false), Item { separator: true, ..Default::default() },
                Item { label: "布局".into(), child: Some(1), enabled: true, ..Default::default() }]),
            Page { title: "布局".into(), items: vec![Item { checked: true, ..action("三家等宽", 10, true) },
                action("半圆仪表", 11, true), action("一大两小", 12, false)] },
        ]);
        nav.moved(false, false, 300.0);
        assert_eq!(nav.cursor().focus, Some(0));
        assert_eq!(nav.enter(0, false), Selection::None);
        nav.moved(false, false, 300.0);
        assert_eq!(nav.cursor().focus, Some(2));
        assert_eq!(nav.enter(2, true), Selection::Page);
        assert!(nav.current().items[0].checked);
        assert_eq!(nav.cursor().focus, Some(0));
        assert_eq!(nav.enter(0, true), Selection::None, "right arrow never accidentally executes commands");
        nav.moved(false, false, 250.0);
        assert_eq!(nav.enter(1, false), Selection::Command(11));
        nav.moved(false, false, 250.0);
        assert_eq!(nav.enter(2, false), Selection::None);
        assert!(nav.back());
        assert_eq!(nav.cursor().focus, Some(2));
        assert!(!nav.back());
    }

    #[test]
    fn layouts_stand_in_the_first_page_and_the_menu_comes_back_to_where_it_was() {
        let build = || {
            let mut pages = vec![
                page(vec![action("刷新额度", 1, true), Item { label: "布局".into(), child: Some(1), enabled: true, ..Default::default() },
                    Item { label: "更多外观".into(), child: Some(2), enabled: true, ..Default::default() }]),
                Page { title: "布局".into(), items: vec![action("三家等宽", 10, true), Item { checked: true, ..action("半圆仪表", 11, true) }, action("一大两小", 12, true)] },
                Page { title: "更多外观".into(), items: vec![Item { label: "大小".into(), child: Some(3), enabled: true, ..Default::default() }] },
                Page { title: "大小".into(), items: vec![action("小", 20, true), Item { checked: true, ..action("标准", 21, true) }] },
            ];
            arrange(&mut pages);
            pages
        };
        let mut nav = Navigation::new(build());
        assert_eq!(nav.current().items.len(), 5);
        assert_eq!(nav.current().total(), 2.0 * ROW + 60.0);
        let p = Placement { left: 0, top: 0, width: WIDTH, height: nav.current().height(900.0), scale: 1.0 };
        let y = (PADDING + ROW + 20.0) as i32;
        assert_eq!([30, 131, 230].map(|x| hit(&nav, p, POINT { x, y })), [Hit::Row(1), Hit::Row(2), Hit::Row(3)]);
        nav.moved(false, false, 900.0);
        nav.moved(false, false, 900.0);
        assert_eq!(nav.cursor().focus, Some(2), "the layout in use");
        assert!(nav.sideways(false));
        assert_eq!(nav.enter(nav.cursor().focus.unwrap(), false), Selection::Command(12));
        nav.moved(false, false, 900.0);
        assert_eq!(nav.cursor().focus, Some(4), "past the whole row of tiles");
        assert!(!nav.sideways(false));
        nav.enter(4, false);
        assert_eq!((nav.current().items[0].separator, nav.current().items[0].label.as_str()), (true, "大小"), "its choices stand here themselves");
        assert_eq!(nav.cursor().focus, Some(2), "the size in use");
        let path = nav.path();
        let mut again = Navigation::new(build());
        again.resume(&path);
        assert_eq!((again.stack.len(), again.current().title.as_str(), again.cursor().focus), (2, "更多外观", Some(2)));
        assert!(stays(21) && stays(100) && !stays(1) && !stays(9) && !stays(17) && !stays(93));
    }

    #[test]
    fn colors_are_a_field_to_walk_through_in_every_direction() {
        let mut items: Vec<Item> = (0..20).map(|i| action("颜色", 100 + i, true)).collect();
        items[7].checked = true;
        items.insert(1, Item { separator: true, ..Default::default() });
        let mut pages = vec![page(vec![action("刷新额度", 1, true)]), Page { title: "Codex".into(), items }];
        arrange(&mut pages);
        let mut nav = Navigation::new(pages);
        nav.stack.push(Cursor { page: 1, focus: None, scroll: 0 });
        assert_eq!(nav.current().rows().len(), 4);
        nav.moved(false, false, 900.0);
        assert!(nav.sideways(false) && nav.sideways(false));
        nav.moved(false, false, 900.0);
        assert_eq!(nav.cursor().focus, Some(7), "straight down");
        for _ in 0..3 { nav.sideways(false); }
        assert_eq!(nav.cursor().focus, Some(10), "on into the next row");
        // In a window too low for all rows, a row is never cut or entered in its middle.
        let low = 2.0 * PADDING + HEADER + 80.0;
        nav.moved(true, true, low);
        let scroll = nav.cursor().scroll;
        assert_eq!(scroll % 5, 0);
        assert!(nav.current().shown(scroll, nav.current().room(low)).iter().any(|(i, _, _)| Some(*i) == nav.cursor().focus));
        nav.scroll(-3, low);
        assert_eq!(nav.cursor().scroll % 5, 0);
        nav.focus(Some(0));
        assert!(!nav.sideways(true), "left of the first leads back to the page before");
    }

    #[test]
    fn moving_the_light_paints_the_same_picture_as_starting_over() {
        let tile = |i: usize| Item { tile: Some(Tile { column: i % 4, columns: 4, height: 52.0, art: Art::Size }), ..action("大", 20 + i as u32, true) };
        let mut items: Vec<Item> = (0..8).map(tile).collect();
        items.extend((0..6).map(|i| action("刷新额度", 200 + i, true)));
        items[2].checked = true;
        items[9].checked = true;
        let page = Page { title: "更多外观".into(), items };
        for scale in [1.0, 1.25, 2.0] {
            let p = Placement { left: 0, top: 0, width: 262.0, height: page.height(900.0), scale };
            let mut typeface = Typography::new(std::slice::from_ref(&page));
            let mut nav = Navigation::new(vec![Page { title: page.title.clone(), items: page.items.clone() }]);
            nav.focus(Some(12));
            let (look, base) = (Look::default(), surface(p, None, Mood::Blue));
            let area = |t: f64| Some((7.0 + 60.0 * t, 40.0 + 260.0 * t * t, 255.0, 92.0 + 243.0 * t * t));
            let mut light = area(0.0);
            let mut picture = paint(&nav, p, &mut typeface, light, &look, &base);
            for i in 1..=20 {
                let before = std::mem::replace(&mut light, area(i as f64 / 20.0));
                relight(&mut picture, before, &nav, p, &mut typeface, light, &look, &base);
                assert!(picture.pixels == paint(&nav, p, &mut typeface, light, &look, &base).pixels, "{scale}, step {i}");
            }
        }
    }

    #[test]
    fn wheel_crosses_a_wide_tile_row_in_both_directions() {
        let mut items = (0..3).map(|i| action("设置", i, true)).collect::<Vec<_>>();
        items.extend((0..5).map(|column| Item {
            tile: Some(Tile { column, columns: 5, height: 54.0, art: Art::Glass }),
            ..action("背景", 40 + column as u32, true)
        }));
        items.extend((0..6).map(|i| action("设置", 50 + i, true)));
        items.push(action("退出 QuotaGlass", 9, true));
        let mut nav = Navigation::new(vec![page(items)]);
        let height = 160.0;
        nav.scroll(3, height);
        assert_eq!(nav.cursor().scroll, 3);
        nav.scroll(3, height);
        assert_eq!(nav.cursor().scroll, 10);
        nav.scroll(-3, height);
        assert_eq!(nav.cursor().scroll, 3);
        for _ in 0..5 { nav.scroll(3, height); }
        let visible = nav.current().shown(nav.cursor().scroll, nav.current().room(height));
        assert_eq!(visible.last().unwrap().0, nav.current().items.len() - 1);
        for _ in 0..5 { nav.scroll(-3, height); }
        assert_eq!(nav.cursor().scroll, 0);
    }

    #[test]
    fn tall_pages_scroll_to_each_focused_command_without_clipping() {
        let mut nav = Navigation::new(vec![Page {
            title: "轮盘颜色".into(),
            items: (0..24).map(|i| action("颜色", 200 + i, true)).collect(),
        }]);
        let height = 200.0;
        nav.moved(true, true, height);
        let end = nav.cursor();
        assert_eq!(end.focus, Some(23));
        let shown = nav.current().shown(end.scroll, nav.current().room(height));
        assert_eq!(shown.last().unwrap().0, 23);
        assert!(shown.last().unwrap().2 <= height - PADDING + 0.001);
        nav.moved(false, true, height);
        assert_eq!(nav.cursor().focus, Some(0));
        assert_eq!(nav.cursor().scroll, 0);
        nav.scroll(3, height);
        assert_eq!(nav.cursor().scroll, 3);
        assert_eq!(nav.cursor().focus, None);
    }

    #[test]
    fn menu_fits_negative_origin_and_right_bottom_edges_at_multiple_dpis() {
        let root = page((0..9).map(|i| action("选项", i + 1, true)).collect());
        let long = Page { title: "颜色".into(), items: (0..20).map(|i| action("字体颜色", i + 100, true)).collect() };
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let work = RECT { left: -1920, top: -120, right: 0, bottom: 960 };
            let screen = Screen { full: work, work, scale, device: [0; 32] };
            for at in [POINT { x: -2, y: 958 }, POINT { x: -1918, y: -118 }] {
                let positioner = Positioner::new(screen, at, None, &root).unwrap();
                for page in [&root, &long] {
                    let p = positioner.page(page);
                    let (x, y) = p.outer();
                    let (w, h) = p.size();
                    assert!(x >= work.left && y >= work.top);
                    assert!(x + w as i32 <= work.right && y + h as i32 <= work.bottom);
                }
            }
        }
    }

    #[test]
    fn desktop_and_tray_use_the_same_pointer_anchor_at_multiple_dpis() {
        let root = page((0..9).map(|i| action("选项", i + 1, true)).collect());
        let wide = Page { title: "颜色".into(), items: vec![action("一个长得多的名字，比第一页的都要长，还要更长", 100, true)] };
        for scale in [1.0, 1.5, 2.0] {
            let px = |v: f64| (v * scale).round() as i32;
            let work = RECT { left: -px(1920.0), top: 0, right: 0, bottom: px(1040.0) };
            let screen = Screen { full: work, work, scale, device: [0; 32] };
            let card = RECT { left: -px(1100.0), top: px(180.0), right: -px(576.0), bottom: px(370.0) };
            let at = POINT { x: -px(850.0), y: px(250.0) };
            let desktop = Positioner::new(screen, at, Some(card), &root).unwrap();
            let tray = Positioner::new(screen, at, None, &root).unwrap();
            for page in [&root, &wide] {
                let p = desktop.page(page);
                let q = tray.page(page);
                assert_eq!((p.left, p.top), (at.x + px(5.0), at.y + px(5.0)));
                assert_eq!((p.left, p.top), (q.left, q.top));
                assert!(opening_place(p, &desktop, 1.0).outer().1 >= work.top);
            }
        }
    }

    #[test]
    fn choice_fade_preserves_endpoints_and_premultiplied_alpha() {
        let p = Placement { left: 40, top: 40, width: WIDTH, height: 160.0, scale: 1.0 };
        let a = surface(p, None, Mood::Blue);
        let b = surface(p, None, Mood::Orange);
        assert_eq!(crossfade(&a, &b, 0.0).pixels, a.pixels);
        assert_eq!(crossfade(&a, &b, 1.0).pixels, b.pixels);
        for t in [0.1, 0.5, 0.9] {
            let c = crossfade(&a, &b, t);
            assert!(c.pixels.iter().all(|p| p[..3].iter().all(|&color| color <= p[3])));
        }
    }

    #[test]
    fn real_layered_surface_has_transparent_corners_readable_body_and_soft_shadow() {
        let p = Placement { left: 40, top: 40, width: WIDTH, height: 160.0, scale: 1.0 };
        let c = surface(p, None, Mood::Blue);
        let pixel = |x: usize, y: usize| c.pixels[y * c.width + x];
        let margin = p.margin() as usize;
        assert_eq!(pixel(0, 0), [0; 4]);
        assert_eq!(pixel(c.width - 1, c.height - 1), [0; 4]);
        let corner = pixel(margin, margin)[3];
        assert!(corner < 64, "body corner is not an opaque rectangular pixel");
        let center = pixel(c.width / 2, c.height / 2);
        assert_eq!(center[3], 255);
        for mood in [Mood::Blue, Mood::Purple, Mood::Orange, Mood::Deep, Mood::Sakura] {
            let white = Frost { picture: Some(Backdrop::new(1, 1, &[[255; 4]])), origin: (0, 0) };
            let c = surface(p, Some(&white), mood);
            for y in [margin + 6, c.height / 2, c.height - margin - 6] {
                let [b, g, r, _] = c.pixels[y * c.width + c.width / 2].map(|v| (v as f64 / 255.0).powf(2.2));
                let contrast = 1.05 / (0.2126 * r + 0.7152 * g + 0.0722 * b + 0.05);
                assert!(contrast > 6.0, "white text stays easy to read over a white desktop: {mood:?} {contrast}");
            }
        }
        let shadow = pixel(c.width / 2, c.height - margin + 4)[3];
        assert!(shadow > 0 && shadow < 110);
        assert!(c.pixels.iter().all(|p| p[..3].iter().all(|&color| color <= p[3])));
        let nav = Navigation::new(vec![page(vec![action("测试", 1, true)])]);
        assert_eq!(hit(&nav, p, POINT { x: p.left, y: p.top }), Hit::Outside);
        assert_eq!(hit(&nav, p, POINT { x: p.left + 25, y: p.top + 25 }), Hit::Row(0));
    }
}
