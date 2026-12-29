//! The tray icon, the panels it opens, and what happens when.

use crate::festival::{self, Festival};
use crate::capsule::{About, Capsule};
use crate::layout::{Arrangement, Layout, GAP, LAYOUTS};
use crate::letter::{Choice, LetterWindow};
use crate::paint::{tray, Hit, CAPSULE, Mood, Tinge, MOODS, TextStyle, FONT_SIZES, FONT_COLORS, FONT_COLOR_MENU, RING_COLORS, THEMES};
use crate::panel::{Anchor, Content, Panel, Place, MINUTES};
use crate::refresh::{demo, state_file, State};
use crate::sources::{self, claude_connected, claude_settings, connect_claude, data_dir, read_json, write_json, Connected};
use crate::system::{self, wide, Screen};
use crate::updates::{self, Answer, Update};
use crate::view::{event_line, reasons_to_cheer, shown, summary, Reading, PROVIDERS};
use crate::when::{self, local, HOUR, MINUTE};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::HashMap;
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicPtr, AtomicU32, Ordering::Relaxed};
use std::time::{Duration, Instant};
use windows_sys::core::w;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{CreateMutexW, INFINITE};
use windows_sys::Win32::UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK};
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const CLASS: *const u16 = w!("QuotaGlass");
const TITLE: *const u16 = w!("QuotaGlass tray");

// Missing from the bindings.
const NIN_KEYSELECT: u32 = NIN_SELECT + 1;
const WM_MOUSELEAVE: u32 = 0x02A3;

const FROM_TRAY: u32 = WM_APP;
const LOST_FOCUS: u32 = WM_APP + 1;
/// Sent by a second copy, which then leaves.
const SHOW: u32 = WM_APP + 2;

const REFRESH: usize = 10;
const SOON: usize = 11;
const CAPSULE_ENDS: usize = 12;
const CAPSULE_WAITS: usize = 13;
const UPDATE_CHECK: usize = 14;
const FIRST_CHECK: usize = 15;
/// Another window came to the front; see whether the desktop now covers the card.
const DESKTOP: usize = 16;

/// The screens changed; Windows moves the taskbar and the other windows a moment later.
const SCREENS: usize = 17;

/// This version has run long enough to throw the one before away.
const PROVEN: usize = 18;
/// A new version is here and waits until nobody uses the card.
const RESTING: usize = 19;
/// Nobody has looked at the open detail for a while.
const UNREAD: usize = 20;
/// Antigravity may answer with what it knew and only then look for itself, so it is asked once more a little later.
const AGAIN: usize = 21;
/// Longer than one answer of it is kept (`DESKTOP_INTERVAL`).
const A_LITTLE_LATER: u32 = 8_000;

const EVERY: u32 = 5 * 60_000;
const CAPSULE_TIME: u32 = 6_500;
/// How long a detail on the desktop stays open once the pointer has left the card, and while it lies still on it.
const LEFT_OPEN: u32 = 8_000;
const HELD_OPEN: u32 = 20_000;
const HALF_A_DAY: u32 = 12 * 60 * 60_000;

/// How large the card can be chosen to be.
const SIZES: [(f64, &str); 4] = [(0.8, "小"), (1.0, "标准"), (1.25, "大"), (1.5, "特大")];
const GLASS: [&str; 3] = ["透一点", "适中", "实一点"];

static MAIN: AtomicPtr<core::ffi::c_void> = AtomicPtr::new(null_mut());
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);

const THEME_SLOTS: usize = 3;
const FIRST_HIDDEN: u32 = 96;
const LAST_HIDDEN: u32 = FIRST_HIDDEN + PROVIDERS.len() as u32 - 1;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PersonalTheme {
    background: Mood,
    background_follows: bool,
    glass: usize,
    rings_only: bool,
    text_style: TextStyle,
    ring_colors: HashMap<String, usize>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Settings {
    last_event: f64,
    mute_quota_reminders: bool,
    /// The last reset of each provider that was celebrated.
    cheered: HashMap<String, f64>,
    /// The last year whose end was counted down.
    counted_down: i64,
    opened: bool,
    /// Where version 0.5 kept the card.
    #[serde(skip_serializing)]
    pinned: Option<(i32, i32)>,
    /// Where someone put the card on the desktop.
    place: Option<Place>,
    /// Someone took it off.
    off_desktop: bool,
    in_front: bool,
    zoom: Option<f64>,
    /// How clear the glass is, one of `GLASS`.
    glass: Option<usize>,
    background: Mood,
    /// The card turns to the color of whoever is opened, and keeps it.
    background_follows: bool,
    look: RefCell<Arrangement>,
    /// Also show providers that were never connected.
    show_all: bool,
    hidden_when_full: Option<String>,
    rings_only: bool,
    text_style: TextStyle,
    ring_colors: HashMap<String, usize>,
    personal_themes: [Option<PersonalTheme>; THEME_SLOTS],
    /// New versions wait for a click instead of installing themselves.
    manual_updates: bool,
    /// The version last announced, and the one last installed or tried.
    told: String,
    tried: String,
}

impl Settings {
    fn hidden_when_full(&self) -> &str {
        self.hidden_when_full.as_deref().filter(|id| PROVIDERS.contains(id)).unwrap_or("claude")
    }

    fn appearance(&self) -> PersonalTheme {
        PersonalTheme {
            background: self.background,
            background_follows: self.background_follows,
            glass: self.glass(),
            rings_only: self.rings_only,
            text_style: self.text_style,
            ring_colors: self.ring_colors.clone(),
        }
    }

    fn apply_theme(&mut self, theme: PersonalTheme) {
        self.background = theme.background;
        self.background_follows = theme.background_follows;
        self.glass = Some(theme.glass);
        self.rings_only = theme.rings_only;
        self.text_style = theme.text_style;
        self.ring_colors = theme.ring_colors;
    }

    fn zoom(&self) -> f64 {
        self.zoom.unwrap_or(1.0)
    }

    /// For the capsule and the sheet, whose words are no larger than they need to be.
    fn letter_zoom(&self) -> f64 {
        1.1 * self.zoom().clamp(1.0, 1.25)
    }

    fn glass(&self) -> usize {
        self.glass.unwrap_or(1).min(GLASS.len() - 1)
    }
}

#[cfg(test)]
mod theme_tests {
    use super::*;

    #[test]
    fn legacy_settings_start_with_empty_slots() {
        let s: Settings = serde_json::from_str(r#"{"ringsOnly":true,"ringColors":{"codex":4}}"#).unwrap();
        assert!(s.personal_themes.iter().all(Option::is_none));
        assert!(s.rings_only);
        assert_eq!(s.ring_colors["codex"], 4);
        assert_eq!(s.hidden_when_full(), "claude");
    }

    #[test]
    fn personal_themes_survive_restart_and_only_restore_appearance() {
        let mut s = Settings::default();
        s.personal_themes[0] = Some(s.appearance());
        s.background = MOODS[1].0;
        s.background_follows = true;
        s.glass = Some(0);
        s.rings_only = true;
        s.text_style = TextStyle { size: 4, color: 3 };
        s.ring_colors.insert("gemini".into(), 12);
        let saved = s.appearance();
        s.personal_themes[2] = Some(saved.clone());
        s.apply_theme(s.personal_themes[0].clone().unwrap());
        s.zoom = Some(1.5);
        s.show_all = true;
        let mut loaded: Settings = serde_json::from_slice(&serde_json::to_vec(&s).unwrap()).unwrap();
        assert_ne!(loaded.appearance(), saved);
        loaded.apply_theme(loaded.personal_themes[2].clone().unwrap());
        assert_eq!(loaded.appearance(), saved);
        assert!(loaded.personal_themes[1].is_none());
        assert_eq!(loaded.zoom(), 1.5);
        assert!(loaded.show_all);
    }
}

struct Note {
    about: About,
    text: String,
    quota_event: Option<crate::resets::Event>,
}

/// What a short run of this program is doing about updates.
enum Job {
    Check { asked: bool },
    Download { asked: bool, update: Update, candidate: updates::Candidate, check_after: bool },
}

#[derive(Default)]
pub struct Options {
    pub demo: bool,
    pub state: Option<PathBuf>,
    /// Pretend it is this moment, to look at a festival.
    pub date: Option<f64>,
    pub layout: Option<Layout>,
    pub zoom: Option<f64>,
    pub background: Mood,
    /// Started by an update, to show that it works.
    pub updated: bool,
    /// The new version did not start, and this one is back.
    pub not_updated: bool,
}

struct App {
    main: HWND,
    options: Options,
    settings: Settings,
    state: Option<State>,
    readings: Vec<Reading>,
    failure: Option<String>,
    refresh: Option<(Child, Instant)>,
    /// The running refresh was asked for, as opposed to the one every five minutes.
    asked: bool,
    /// The running refresh is the second look at Antigravity, which nobody is told of.
    is_second: bool,
    /// How many refreshes in a row found the same as before.
    quiet: u32,
    /// What each ring showed last.
    seen: RefCell<HashMap<String, f64>>,
    popup: Option<Panel>,
    popup_closed: Option<Instant>,
    pinned: Option<Panel>,
    /// "Show desktop" would hide the card, so it is above everything for now.
    is_raised: bool,
    /// How often to look again whether it does.
    looks: u32,
    job: Option<(Child, Job)>,
    found: Option<Update>,
    /// Exact metadata for the verified staged file, separate from discovery.
    ready: Option<Update>,
    /// A failed handoff can be attempted explicitly, or after a later check.
    auto_install_paused: bool,
    installing: bool,
    /// Where the pointer last was on the screen. Windows also tells of moves that are none.
    pointed: (i32, i32),
    is_in_menu: bool,
    /// Since when nobody has been at the card.
    resting: Option<Instant>,
    letter: Option<LetterWindow>,
    /// Escape just ended a drag. Until it comes up again it must not also close the panel.
    escaped: bool,
    capsule: Option<Capsule>,
    waiting: Vec<Note>,
    icon: HICON,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// Windows can call back in while the app is busy; those calls get `None` and the default handling.
fn with_app<T>(f: impl FnOnce(&mut App) -> T) -> Option<T> {
    APP.with(|app| app.try_borrow_mut().ok()?.as_mut().map(f))
}

/// Things that run their own message loop, so they must happen after the app is let go.
enum After {
    Nothing,
    Menu(HWND),
}

macro_rules! content {
    ($app:expr) => {
        Content {
            readings: &$app.readings,
            state: $app.state.as_ref(),
            refreshing: $app.refresh.is_some() && !$app.is_second,
            asked: $app.asked && $app.refresh.is_some(),
            seen: &$app.seen,
            look: &$app.settings.look,
            tint: Tinge { clear: $app.settings.glass(), mood: $app.settings.background },
            follows: $app.settings.background_follows,
            rings_only: $app.settings.rings_only,
            text_style: $app.settings.text_style,
            ring_colors: &$app.settings.ring_colors,
            failure: $app.failure.as_deref(),
        }
    };
}

pub fn create_window(extra: WINDOW_EX_STYLE, title: *const u16) -> HWND {
    unsafe {
        let style = if extra == 0 { 0 } else { WS_POPUP };
        CreateWindowExW(extra, CLASS, title, style, 0, 0, 0, 0, null_mut(), null_mut(), GetModuleHandleW(null()), null())
    }
}

fn corner(rect: RECT) -> POINT {
    POINT { x: (rect.left + rect.right) / 2, y: (rect.top + rect.bottom) / 2 }
}

impl App {
    fn new(main: HWND, options: Options) -> Self {
        let now = when::now();
        let still = options.demo || options.state.is_some();
        let state = match &options.state {
            Some(file) => read_json(file),
            None if options.demo => Some(demo(now)),
            None => read_json::<State>(&state_file()).map(|s|s.with_primary_antigravity(when::now())),
        };
        Self {
            main,
            settings: if still { sample_settings(&options) } else { read_json(&settings_file()).unwrap_or_default() },
            readings: Vec::new(),
            failure: state.as_ref().and_then(|s: &State| s.failure.clone()),
            state,
            options,
            refresh: None,
            is_second: false,
            asked: false,
            quiet: 0,
            seen: RefCell::default(),
            popup: None,
            popup_closed: None,
            pinned: None,
            is_raised: false,
            looks: 0,
            job: None,
            found: None,
            ready: None,
            auto_install_paused: false,
            installing: false,
            pointed: (0, 0),
            is_in_menu: false,
            resting: None,
            letter: None,
            escaped: false,
            capsule: None,
            waiting: Vec::new(),
            icon: null_mut(),
        }
    }

    /// Showing sample data: nothing is read, saved or refreshed.
    fn still(&self) -> bool {
        self.options.demo || self.options.state.is_some()
    }

    fn save(&self) {
        if !self.still() {
            let _ = write_json(&settings_file(), &self.settings);
        }
    }

    fn today(&self) -> f64 {
        self.options.date.unwrap_or_else(when::now)
    }

    // ---- Refresh ----

    fn refresh(&mut self, asked: bool) {
        self.read(asked, false, asked);
    }

    fn read(&mut self, asked: bool, is_second: bool, gemini: bool) {
        if self.still() {
            return;
        }
        if self.refresh.is_some() {
            // Whoever asks during the quiet second look sees it from then on.
            if asked && self.is_second {
                (self.asked, self.is_second) = (true, false);
                self.redraw();
            }
            return;
        }
        unsafe { KillTimer(self.main, AGAIN) };
        // A short process of its own does the reading, so its memory goes back to Windows each time.
        let started = std::env::current_exe().and_then(|me| Command::new(me).arg("--refresh").args(gemini.then_some("--gemini")).creation_flags(0x0800_0000).spawn());
        match started {
            Ok(child) => (self.refresh, self.asked, self.is_second) = (Some((child, Instant::now())), asked, is_second),
            Err(_) => self.failed(),
        }
        self.redraw();
    }

    fn failed(&mut self) {
        self.failure = Some("更新失败，右键面板可以重新刷新".into());
    }

    fn refreshed(&mut self) {
        let Some((mut child, _)) = self.refresh.take() else { return };
        let is_second = std::mem::take(&mut self.is_second);
        if child.wait().is_ok_and(|status| status.success()) {
            self.failure = None;
            let old = self.state.take();
            self.state = read_json::<State>(&state_file()).map(|s|s.with_primary_antigravity(when::now()));
            let shares = |s: &Option<State>| -> Vec<(String, f64)> {
                s.iter().flat_map(|s| &s.providers).flat_map(|p| &p.windows).map(|w| (w.id.clone(), w.used)).collect()
            };
            self.quiet = if shares(&self.state) == shares(&old) { self.quiet + u32::from(!is_second) } else { 0 };
            self.state = self.state.take().or(old);
            let is_live = self.state.iter().flat_map(|s| &s.providers).any(|p| p.id == "antigravity" && p.status == "live");
            if is_live && !is_second {
                unsafe { SetTimer(self.main, AGAIN, A_LITTLE_LATER, None) };
            }
        } else {
            self.failed();
        }
        self.reload();
        self.announce();
    }

    fn on_clock(&mut self) {
        if let Some((child, started)) = &mut self.refresh {
            if started.elapsed() > Duration::from_secs(60) {
                let _ = child.kill();
            }
            return;
        }
        // Away from the computer, half an hour between looks is enough, and ten minutes while nothing is used.
        let age = self.state.as_ref().map_or(f64::MAX, |s| when::now() - s.updated_at);
        let pause = if system::idle_minutes() >= 30 { 29.0 } else if self.quiet >= 6 { 9.0 } else { 0.0 };
        if age > pause * MINUTE {
            self.refresh(false);
        }
    }

    fn update_readings(&mut self) {
        let all = crate::view::readings_for(self.state.as_ref(), when::now(), self.settings.hidden_when_full());
        let before = content!(self).shown();
        let old = std::mem::replace(&mut self.readings, if self.settings.show_all { all } else { shown(all) });
        if ![&self.popup, &self.pinned].into_iter().flatten().any(Panel::is_held) {
            self.settings.look.borrow_mut().follow(|p| self.left(p));
        }
        let after = content!(self).shown();
        if before != after {
            for panel in [&mut self.popup, &mut self.pinned].into_iter().flatten() {
                panel.remap(&old, &self.readings, &before, &after);
            }
        }
        // A window can expire between refreshes and bring a different provider onto the card.
        let changed = before != after || old.iter().map(|r| r.headline).ne(self.readings.iter().map(|r| r.headline));
        if changed && !self.icon.is_null() {
            self.update_icon(NIM_MODIFY);
        }
    }

    fn reload(&mut self) {
        self.update_readings();
        match &mut self.pinned {
            // Opening may have turned it to grow the other way.
            Some(p) if p.is_open() && !p.is_held() && !p.is_carried() => {
                p.fit_on(&system::screen_at(corner(p.frame())), self.settings.zoom(), &content!(self));
            }
            _ => self.place_pinned(),
        }
        for panel in [&mut self.popup, &mut self.pinned].into_iter().flatten() {
            panel.notice(&content!(self));
        }
        self.cheer();
        self.redraw();
    }

    fn is_moving(&self) -> bool {
        [&self.popup, &self.pinned].into_iter().flatten().any(Panel::is_moving) || self.capsule.as_ref().is_some_and(Capsule::is_moving)
            || self.letter.as_ref().is_some_and(LetterWindow::is_moving)
    }

    /// Show the next moment of everything that moves.
    fn next_frame(&mut self) {
        // A panel on the desktop never has the keyboard, so ask for the key itself.
        let is_held = [&self.popup, &self.pinned].into_iter().flatten().any(Panel::is_held);
        if is_held && unsafe { GetAsyncKeyState(VK_ESCAPE as i32) } != 0 {
            self.cancel();
        }
        let mut is_new = false;
        for panel in [&mut self.popup, &mut self.pinned].into_iter().flatten().filter(|p| p.is_moving()) {
            panel.step(&content!(self));
            if let Some((provider, at)) = panel.cheered().filter(|(p, at)| self.settings.cheered.get(*p) != Some(at)) {
                self.settings.cheered.insert(provider.to_owned(), at);
                is_new = true;
            }
            panel.draw(&content!(self));
        }
        if self.pinned.as_mut().is_some_and(Panel::has_landed) {
            self.layer_pinned();
            self.settle_pinned();
            self.save();
        }
        if is_new {
            self.save();
        }
        if self.capsule.as_mut().is_some_and(|c| c.is_moving() && !c.step()) {
            self.capsule = None;
            self.show_capsule();
        }
        if let Some(l) = self.letter.as_mut().filter(|l| l.is_moving()) {
            l.step();
        }
    }

    fn redraw(&mut self) {
        for panel in [&mut self.popup, &mut self.pinned].into_iter().flatten() {
            panel.draw(&content!(self));
        }
    }

    /// Back to the color of choice, until the next one is opened.
    fn recolor(&mut self) {
        self.settings.look.borrow_mut().lit = None;
        self.save();
        self.redraw();
        for panel in [&mut self.popup, &mut self.pinned].into_iter().flatten() {
            panel.move_on();
        }
    }

    // ---- Tray icon ----

    fn update_icon(&mut self, action: NOTIFY_ICON_MESSAGE) {
        unsafe {
            let size = GetSystemMetricsForDpi(SM_CXSMICON, GetDpiForSystem()).max(16) as usize;
            let icon = system::icon(&tray(size, self.lowest(), system::light_taskbar()));
            let mut data = self.icon_data();
            data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP;
            data.uCallbackMessage = FROM_TRAY;
            data.hIcon = icon;
            for (to, from) in data.szTip.iter_mut().zip(summary(&self.readings).encode_utf16().take(127)) {
                *to = from;
            }
            Shell_NotifyIconW(action, &data);
            if action == NIM_ADD {
                data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
                Shell_NotifyIconW(NIM_SETVERSION, &data);
            }
            DestroyIcon(std::mem::replace(&mut self.icon, icon));
        }
    }

    fn lowest(&self) -> Option<f64> {
        self.readings.iter().filter_map(|r| r.headline).min_by(f64::total_cmp)
    }

    fn icon_data(&self) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: self.main, uID: 1, ..Default::default() }
    }

    /// Where something of this width, in points of the screen, goes: beside the tray icon, away from the taskbar.
    /// Returns its left end and the edge toward the taskbar.
    fn place(&self, width: impl FnOnce(&Screen) -> f64) -> (i32, i32, bool, Screen) {
        let id = NOTIFYICONIDENTIFIER { cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32, hWnd: self.main, uID: 1, ..Default::default() };
        let mut icon = RECT::default();
        if unsafe { Shell_NotifyIconGetRect(&id, &mut icon) } != 0 {
            let mut pointer = POINT::default();
            unsafe { GetCursorPos(&mut pointer) };
            icon = RECT { left: pointer.x, top: pointer.y, right: pointer.x, bottom: pointer.y };
        }
        let middle = corner(icon);
        let screen = system::screen_at(middle);
        let pixels = |points: f64| (points * screen.scale).round() as i32;
        let (work, gap, width) = (screen.work, pixels(12.0), pixels(width(&screen)));
        let left = (middle.x - width / 2).min(work.right - gap - width).max(work.left + gap);
        let grows_up = middle.y > (screen.full.top + screen.full.bottom) / 2;
        // An icon in the overflow window sits above the taskbar; clear that too.
        let edge = if grows_up { icon.top.min(work.bottom) - gap } else { icon.bottom.max(work.top) + gap };
        (left, edge, grows_up, screen)
    }

    // ---- Panels ----

    fn open_popup(&mut self, provider: Option<&str>) {
        self.escaped = false;
        self.capsule = None;
        self.popup = None;
        system::wait_for_screen();
        self.update_readings();

        let zoom = self.settings.zoom();
        let points = if provider.is_some() { content!(self).open_width() } else { content!(self).width() };
        let (left, y, grows_up, screen) = self.place(|screen| points * content!(self).zoom_on(screen, zoom));
        let width = (points * screen.scale * content!(self).zoom_on(&screen, zoom)).round() as i32;
        let from_right = 2 * left + width > screen.work.left + screen.work.right;
        let anchor = Anchor { x: if from_right { left + width } else { left }, y, from_right, grows_up };
        let window = create_window(WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST, w!("QuotaGlass"));
        let mut panel = Panel::new(window, false, anchor, &screen, zoom, &content!(self));
        panel.look_behind(&content!(self), false);
        panel.turn(provider.and_then(|id| self.readings.iter().position(|r| r.id == id)), &content!(self), true);
        panel.wear(self.festival());
        self.count_down_year(&mut panel);
        panel.draw(&content!(self));
        unsafe {
            SetWindowTextW(window, wide(&format!("QuotaGlass {}", summary(&self.readings).replace('\n', "，"))).as_ptr());
            ShowWindow(window, SW_SHOW);
            SetForegroundWindow(window);
        }
        self.popup = Some(panel);
        self.cheer();
        self.show_capsule();
        if self.state.as_ref().is_none_or(|s| when::now() - s.updated_at > 2.0 * MINUTE) {
            self.refresh(false);
        }
    }

    fn close_popup(&mut self) {
        if self.popup.take().is_some() {
            self.popup_closed = Some(Instant::now());
        }
    }

    fn festival(&self) -> Option<Festival> {
        let all_full = self.readings.iter().all(|r| r.headline.is_some_and(|h| h >= 99.5));
        festival::on(local(self.today()), all_full)
    }

    /// In the year's last hour, the first opening counts the seconds for a minute.
    fn count_down_year(&mut self, panel: &mut Panel) {
        let Some(year) = festival::ending_year(local(self.today())).filter(|y| self.settings.counted_down != *y) else { return };
        self.settings.counted_down = year;
        self.save();
        panel.show_clock(60);
    }

    /// Put the card on the desktop, or take it off.
    fn pin(&mut self, on: bool) {
        self.pinned = None;
        self.is_raised = false;
        self.settings.off_desktop = !on;
        if !on {
            return self.save();
        }
        let (anchor, screen) = match (&self.settings.place, self.settings.pinned) {
            (Some(place), _) => {
                let screen = system::screen_named(&place.screen);
                (place.on(&screen), screen)
            }
            (None, Some((x, y))) => (Anchor { x, y, ..Default::default() }, system::screen_at(POINT { x: x + 40, y: y + 40 })),
            (None, None) => {
                // Desktop icons start at the left, so the upper right corner is free.
                let screen = system::screen_at(POINT { x: 0, y: 0 });
                let gap = (GAP * screen.scale).round() as i32;
                (Anchor { x: screen.work.right - gap, y: screen.work.top + gap, from_right: true, grows_up: false }, screen)
            }
        };
        let window = create_window(WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, w!("QuotaGlass"));
        let mut panel = Panel::new(window, true, anchor, &screen, self.settings.zoom(), &content!(self));
        panel.wear(self.festival());
        panel.fit_on(&screen, self.settings.zoom(), &content!(self));
        // On a stand-in for its own screen, or with less room than usual, it still belongs where it was put.
        self.settings.place.get_or_insert_with(|| Place::of(panel.anchor, &screen));
        self.save();
        panel.settle(&content!(self));
        panel.draw(&content!(self));
        self.pinned = Some(panel);
        self.layer_pinned();
        unsafe { ShowWindow(window, SW_SHOWNOACTIVATE) };
        self.layer_pinned();
        self.look_behind_pinned();
    }

    fn layer_pinned(&self) {
        if let Some(p) = &self.pinned {
            let level = if self.settings.in_front || self.is_raised || p.is_carried() { HWND_TOPMOST } else { HWND_BOTTOM };
            unsafe { SetWindowPos(p.window, level, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
        }
    }

    /// "Show desktop" lifts the desktop over every ordinary window, the card too.
    /// Then the card goes above it, and back down once a program comes to the front.
    fn watch_desktop(&mut self, foreground: HWND) {
        let Some(p) = &self.pinned else { return };
        // TrackPopupMenu pumps timers while its owner temporarily has focus.
        // Lowering the card here puts it behind the Show Desktop surface.
        if self.is_in_menu || foreground.is_null() || foreground == p.window || foreground == self.main {
            return;
        }
        let is_in_front = system::is_desktop(foreground);
        let is_raised = is_in_front && (self.is_raised || system::is_desktop(unsafe { WindowFromPoint(corner(p.frame())) }));
        if is_raised != self.is_raised {
            self.is_raised = is_raised;
            self.layer_pinned();
        }
        // The desktop slides in a moment after it was told to.
        if self.looks > 0 && is_in_front && !is_raised {
            self.looks -= 1;
            unsafe { SetTimer(self.main, DESKTOP, 250, None) };
        }
    }

    fn look_behind_pinned(&mut self) {
        if let Some(p) = &mut self.pinned {
            p.look_behind(&content!(self), true);
            p.draw(&content!(self));
        }
    }

    fn panel(&mut self, window: HWND) -> Option<&mut Panel> {
        [&mut self.popup, &mut self.pinned].into_iter().flatten().find(|p| p.window == window)
    }

    // ---- News ----

    /// Say what happened since the last time, one line for each thing.
    fn announce(&mut self) {
        let Some(state) = &self.state else { return };
        let now = when::now();
        let news: Vec<_> = state.events.iter().filter(|e| e.at > self.settings.last_event).cloned().collect();
        let Some(newest) = news.iter().map(|e| e.at).max_by(f64::total_cmp) else { return };
        self.settings.last_event = newest;
        self.save();
        // After a night asleep, yesterday's news is only noise.
        let oldest = if self.still() { 0.0 } else { now - 6.0 * HOUR };
        if !self.still() && crate::advice::quiet(when::local(now).hour, self.settings.mute_quota_reminders) {
            return;
        }
        let still = self.still();
        for e in news.iter().filter(|e| e.at > oldest && (still || crate::advice::major_notice(e))) {
            let text = event_line(e, now);
            if self.waiting.iter().all(|n| n.text != text) {
                self.waiting.push(Note { about: About::Provider(e.provider.clone()), text, quota_event: Some(e.clone()) });
            }
        }
        self.show_capsule();
    }

    /// Celebrate each reset once, on a panel that is open now or on the next one to open.
    fn cheer(&mut self) {
        let (Some(panel), Some(state)) = (self.popup.as_mut().or(self.pinned.as_mut()), &self.state) else { return };
        for e in reasons_to_cheer(&state.events, |provider| self.settings.cheered.get(provider).copied().unwrap_or(0.0)) {
            // Some of it may be used again by now.
            let is_full = |r: &Reading| r.id == e.provider && r.dial.hands.iter().any(|h| h.remaining.is_some_and(|left| left >= 95.0));
            if self.readings.iter().any(is_full) {
                panel.cheer(&e.provider, e.at);
            }
        }
    }

    fn tell(&mut self, about: About, text: &str) {
        self.capsule = None;
        self.waiting.insert(0, Note { about, text: text.into(), quota_event: None });
        self.show_capsule();
    }

    fn show_capsule(&mut self) {
        if !self.still() {
            let now=when::now();
            let quiet=crate::advice::quiet(when::local(now).hour,self.settings.mute_quota_reminders);
            let state=self.state.as_ref();
            self.waiting.retain_mut(|note| {
                let Some(e)=note.quota_event.as_ref() else { return true };
                if quiet { return false; }
                let Some(current)=state.and_then(|s| crate::advice::current_notice(e,&s.providers,now)) else { return false };
                note.text=event_line(&current,now);
                true
            });
        }
        if self.capsule.is_some() || self.waiting.is_empty() {
            return;
        }
        let is_dragging = [&self.popup, &self.pinned].into_iter().flatten().any(Panel::is_dragging);
        if is_dragging || (system::is_busy() && self.popup.is_none()) {
            unsafe { SetTimer(self.main, CAPSULE_WAITS, if is_dragging { 500 } else { 60_000 }, None) };
            return;
        }
        let note = self.waiting.remove(0);
        let zoom = self.settings.letter_zoom();
        let (left, mut edge, up, screen) = self.place(|_| CAPSULE * zoom);
        let screen = Screen { scale: screen.scale * zoom, ..screen };
        let pixels = |points: f64| (points * screen.scale).round() as i32;
        if let Some(p) = &self.popup {
            // Clear of the open panel, on the side it grows toward.
            edge = if up { p.frame().top - pixels(8.0) } else { p.frame().bottom + pixels(8.0) };
        }
        let top = if up { edge - pixels(CAPSULE) } else { edge };
        let window = create_window(WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE, wide(&note.text).as_ptr());
        self.capsule = Some(Capsule::new(window, (note.about, note.text), self.lowest(), (left, top), &screen));
        unsafe {
            ShowWindow(window, SW_SHOWNOACTIVATE);
            SetTimer(self.main, CAPSULE_ENDS, CAPSULE_TIME, None);
        }
    }

    // ---- Updates ----

    fn check_for_update(&mut self, asked: bool) {
        if self.still() || self.installing {
            return;
        }
        self.resting = None;
        match &mut self.job {
            // One is on its way already; now someone waits for it.
            Some((_, Job::Check { asked: before })) => *before |= asked,
            // An explicit request to check the latest release while an older
            // download is in flight must not turn that download into an install.
            Some((_, Job::Download { check_after, .. })) => *check_after |= asked,
            None => self.job = updates::start_check().ok().map(|child| (child, Job::Check { asked })),
        }
        if asked {
            self.tell_progress();
        }
    }

    /// Whoever asked for an update hears at once what is going on.
    fn tell_progress(&mut self) {
        let text = match (&self.job, &self.ready) {
            (Some((_, Job::Download { update, check_after: true, .. })), _) => format!("正在下载 {}，随后检查最新版本", update.version),
            (Some((_, Job::Download { update, .. })), _) => format!("正在下载 {}，装好会自己回来", update.version),
            (Some(_), _) => "正在检查更新".into(),
            (None, Some(update)) => format!("更新没有开始，已保留 {}，稍后再试", update.version),
            (None, None) => "更新没有开始，稍后再试".into(),
        };
        self.tell(About::Card, &text);
    }

    fn job_done(&mut self) {
        let Some((mut child, job)) = self.job.take() else { return };
        let went_well = child.wait().is_ok_and(|status| status.success());
        if self.installing { return; }
        self.resting = None;
        match job {
            Job::Check { asked } => match if went_well { updates::answer() } else { Answer::Failed } {
                Answer::Found(update) => {
                    if self.ready.as_ref().is_some_and(|old| !update.newer_than(&old.version)) {
                        // Same or older releases cannot replace a verified file.
                        self.found = self.ready.clone();
                        if asked {
                            self.install();
                        } else if self.ready.as_ref().is_some_and(|old| self.settings.tried != old.version) {
                            self.auto_install_paused = false;
                            if !self.settings.manual_updates {
                                unsafe { SetCoalescableTimer(self.main, RESTING, 10_000, None, 2_000) };
                            }
                        }
                        return;
                    }
                    let version = update.version.clone();
                    self.found = Some(update);
                    // One that did not start here is not tried again by itself.
                    if asked || (!self.settings.manual_updates && self.settings.tried != version) {
                        self.download(asked);
                    } else if self.settings.manual_updates && self.settings.told != version {
                        self.settings.told = version.clone();
                        self.save();
                        self.waiting.push(Note { about: About::Update, text: format!("QuotaGlass {version} 可以更新了，点开看看"), quota_event: None });
                        self.show_capsule();
                    }
                }
                Answer::Current => {
                    self.found = self.ready.clone();
                    if asked {
                        if let Some(update) = &self.ready {
                            self.tell(About::Card, &format!("没有发现更高的 Windows 版本，已保留 {}，可安装已下载版本", update.version));
                        } else {
                            self.tell(About::Notes, &format!("已经是最新版 {}", updates::installed()));
                        }
                    }
                }
                Answer::Failed if asked => {
                    let text = self.ready.as_ref().map_or_else(|| "连不上 GitHub，稍后再试".into(),
                        |update| format!("无法检查最新版，已保留 {}，可安装已下载版本", update.version));
                    self.tell(About::Card, &text);
                }
                _ => {}
            },
            Job::Download { asked, update, candidate, check_after } => {
                // A failed/aborted child never publishes the candidate. The
                // tray alone verifies its bytes and atomically replaces the stage.
                let published = went_well && updates::publish_download(candidate, &update).is_ok();
                if published {
                    self.ready = Some(update);
                    self.auto_install_paused = false;
                    if check_after || !asked {
                        unsafe { SetCoalescableTimer(self.main, RESTING, 10_000, None, 2_000) };
                    }
                } else if self.ready.as_ref().is_some_and(|old| !updates::staged_matches(old)) {
                    // If anything else changed the staged file, don't keep metadata
                    // for bytes that are no longer there.
                    self.ready = None;
                }
                if check_after {
                    // The latest request supersedes the earlier install intent.
                    self.check_for_update(true);
                } else if published && asked {
                    self.install();
                } else if !published && asked {
                    let text = self.ready.as_ref().map_or_else(|| "新版本没有下载完整，稍后再试".into(),
                        |old| format!("新版本没有下载完整，已保留 {}，可安装已下载版本", old.version));
                    self.tell(About::Card, &text);
                }
            }
        }
    }

    fn download(&mut self, asked: bool) {
        if self.still() || self.installing { return; }
        if self.job.is_some() {
            if asked { self.tell_progress(); }
            return;
        }
        let Some(update) = self.found.clone() else {
            if asked { self.check_for_update(true); }
            return;
        };
        if let Some(old) = &self.ready {
            if !update.newer_than(&old.version) {
                if asked && update.same_payload(old) { self.install(); }
                return;
            }
        }
        self.resting = None;
        self.job = updates::start_download(&update).ok().map(|(child, candidate)| (child, Job::Download { asked, update, candidate, check_after: false }));
        if asked {
            self.tell_progress();
        }
    }

    /// A new version takes over once the card has been closed, still and without the pointer for a minute.
    fn install_if_resting(&mut self) {
        if self.ready.is_none() || self.settings.manual_updates || self.installing || self.auto_install_paused ||
            self.ready.as_ref().is_some_and(|update| self.settings.tried == update.version) {
            unsafe { KillTimer(self.main, RESTING) };
            self.resting = None;
            return;
        }
        if self.job.is_some() {
            self.resting = None;
            return;
        }
        let mut pointer = POINT::default();
        unsafe { GetCursorPos(&mut pointer) };
        let is_at = |r: RECT| (r.left..r.right).contains(&pointer.x) && (r.top..r.bottom).contains(&pointer.y);
        let is_used = self.is_in_menu || self.popup.is_some() || self.letter.is_some() || self.capsule.is_some() || self.refresh.is_some() || system::is_busy()
            || self.pinned.as_ref().is_some_and(|p| p.is_open() || p.is_held() || p.is_moving() || is_at(p.frame()));
        if is_used {
            self.resting = None;
        } else if self.resting.get_or_insert_with(Instant::now).elapsed() >= Duration::from_secs(60) {
            self.install();
        }
    }

    /// Everything stops here and comes back as the verified, staged version.
    fn install(&mut self) {
        if self.still() || self.installing { return; }
        if self.job.is_some() {
            self.tell_progress();
            return;
        }
        let Some(update) = self.ready.take() else { return };
        let attempt = updates::attempt_install(
            &mut self.settings, &update.version, |settings| &mut settings.tried,
            |settings| write_json(&settings_file(), settings), || updates::start_install(&update),
        );
        if attempt == updates::InstallAttempt::Started {
            self.installing = true;
            unsafe { PostQuitMessage(0) };
            return;
        }
        // Preserve a still-verified payload for an explicit retry, but avoid
        // hammering a failed save/spawn on every idle tick.
        if updates::staged_matches(&update) {
            self.ready = Some(update);
        }
        self.auto_install_paused = true;
        self.resting = None;
        unsafe { KillTimer(self.main, RESTING) };
        match attempt {
            updates::InstallAttempt::Started => unreachable!(),
            updates::InstallAttempt::CouldNotRecord => self.tell(About::Card, "更新状态无法保存，稍后再试"),
            updates::InstallAttempt::CouldNotStart => self.tell(About::Card, "新版本暂时没有启动，稍后再试"),
            updates::InstallAttempt::CouldNotRestore => self.tell(About::Card, "新版本没有启动，旧的更新状态暂时无法保存，稍后再试"),
        }
    }

    /// The sheet with what changed, in the middle of the screen.
    fn open_letter(&mut self, about: About) {
        self.close_popup();
        self.letter = None;
        self.capsule = None;
        system::wait_for_screen();
        let mut pointer = POINT::default();
        unsafe { GetCursorPos(&mut pointer) };
        let screen = system::screen_at(pointer);
        let screen = Screen { scale: screen.scale * self.settings.letter_zoom(), ..screen };
        let installed = updates::installed();
        let window = create_window(WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST, w!("QuotaGlass"));
        let letter = match self.found.as_ref().filter(|_| about == About::Update) {
            Some(u) => LetterWindow::new(
                window, &format!("QuotaGlass {} 可以更新了", u.version), &format!("现在用的是 {installed}"), &updates::items(&u.notes),
                &[("全部日志", Choice::All), ("以后再说", Choice::Close), ("下载并安装", Choice::Install)], &screen,
            ),
            None => LetterWindow::new(
                window, &format!("QuotaGlass {installed}"), "这个版本的变化", &updates::items(updates::own_notes()),
                &[("全部日志", Choice::All), ("好", Choice::Close)], &screen,
            ),
        };
        unsafe {
            ShowWindow(window, SW_SHOW);
            SetForegroundWindow(window);
        }
        self.letter = Some(letter);
    }

    fn choose(&mut self, choice: Choice) {
        self.letter = None;
        match choice {
            Choice::Close => {}
            Choice::All => system::open_link(&format!("https://github.com/{}/releases", updates::REPOSITORY)),
            Choice::Install => self.download(true),
        }
    }

    // ---- Messages ----

    fn timer(&mut self, window: HWND, id: usize) {
        match id {
            REFRESH => self.on_clock(),
            UPDATE_CHECK => self.check_for_update(false),
            FIRST_CHECK => {
                unsafe { KillTimer(self.main, FIRST_CHECK) };
                self.check_for_update(false);
            }
            DESKTOP => {
                unsafe { KillTimer(self.main, DESKTOP) };
                self.watch_desktop(unsafe { GetForegroundWindow() });
            }
            PROVEN => {
                unsafe { KillTimer(self.main, PROVEN) };
                updates::proven();
            }
            RESTING => self.install_if_resting(),
            SCREENS => {
                unsafe { KillTimer(self.main, SCREENS) };
                self.screens_changed();
            }
            SOON => {
                unsafe { KillTimer(self.main, SOON) };
                self.refresh(false);
            }
            CAPSULE_ENDS => {
                unsafe { KillTimer(self.main, CAPSULE_ENDS) };
                if let Some(c) = &mut self.capsule {
                    c.leave();
                }
            }
            AGAIN => {
                unsafe { KillTimer(self.main, AGAIN) };
                self.read(false, true, false);
            }
            UNREAD => self.close_unread(),
            CAPSULE_WAITS => {
                unsafe { KillTimer(self.main, CAPSULE_WAITS) };
                self.show_capsule();
            }
            MINUTES => {
                self.update_readings();
                let festival = self.festival();
                if let Some(p) = self.panel(window) {
                    p.wear(festival);
                }
                if self.pinned.as_ref().is_some_and(|p| p.window == window && !p.is_held() && !p.is_carried()) {
                    self.look_behind_pinned();
                } else {
                    self.redraw();
                }
                if let Some(p) = self.panel(window) {
                    p.rest();
                }
            }
            _ => {}
        }
    }

    fn hit(&mut self, window: HWND, at: POINT) -> Hit {
        let content = content!(self);
        [&self.popup, &self.pinned].into_iter().flatten().find(|p| p.window == window).map_or(Hit::Outside, |p| p.hit(&content, at.x, at.y))
    }

    fn click(&mut self, window: HWND, at: POINT) -> After {
        if self.capsule.as_ref().is_some_and(|b| b.window == window) {
            match self.capsule.take().map(|c| c.about.clone()) {
                Some(About::Provider(id)) => self.open_popup(Some(&id)),
                Some(about @ (About::Update | About::Notes)) => self.open_letter(about),
                _ => {}
            }
            return After::Nothing;
        }
        if let Some(l) = self.letter.as_ref().filter(|l| l.window == window) {
            if let Some(choice) = l.choice(at) {
                self.choose(choice);
            }
            return After::Nothing;
        }
        let is_pinned = self.pinned.as_ref().is_some_and(|p| p.window == window);
        self.keep_open();
        match self.hit(window, at) {
            Hit::Dial(i) => {
                let alt = unsafe { GetKeyState(VK_MENU as i32) } < 0;
                if alt {
                    self.press(window, i, true);
                } else if is_pinned && self.settings.rings_only {
                    self.hold(window, |p, at, screen, _| p.carry(at, Some(i), screen, true));
                } else {
                    self.hold(window, |p, at, _, content| p.grab(i, at, content));
                }
            }
            // The small text belongs to the card, so it carries it. A click still opens the detail.
            Hit::Words(i) if is_pinned => self.hold(window, |p, at, screen, _| p.carry(at, Some(i), screen, false)),
            Hit::Words(i) => self.hold(window, |p, at, _, content| p.grab(i, at, content)),
            Hit::Edge => self.hold(window, |p, at, _, content| p.pull(at, content)),
            Hit::Corner => self.hold(window, |p, at, screen, _| p.stretch(at, screen)),
            Hit::Dot(layout) => self.lay_out(layout),
            Hit::Refresh => self.refresh(true),
            Hit::More => return After::Menu(window),
            Hit::Glass if is_pinned => self.hold(window, |p, at, screen, content| p.carry(at, None, screen, content.rings_only)),
            _ => {}
        }
        After::Nothing
    }

    /// Something is held until the button comes up, wherever that is.
    fn hold(&mut self, window: HWND, take: impl FnOnce(&mut Panel, POINT, &Screen, &Content)) {
        let content = content!(self);
        let Some(p) = [&mut self.popup, &mut self.pinned].into_iter().flatten().find(|p| p.window == window) else { return };
        let at = message_point();
        self.escaped = false;
        unsafe {
            // Forget an Escape from before.
            GetAsyncKeyState(VK_ESCAPE as i32);
            SetCapture(window);
        }
        take(p, at, &system::screen_at(at), &content);
    }

    fn let_go(&mut self) {
        let content = content!(self);
        let Some(p) = [&mut self.popup, &mut self.pinned].into_iter().flatten().find(|p| p.is_held()) else { return };
        // The button may come up before Windows has told of the last bit of the way.
        let at = message_point();
        p.drag_to(at, &system::screen_at(at), self.settings.zoom(), &content);
        let zoom = p.zoom();
        let is_stretched = p.is_stretching() && zoom != content.zoom_on(&system::screen_at(corner(p.frame())), self.settings.zoom());
        let clicked = p.release(&content);
        let window = p.window;
        if let Some(clicked) = clicked {
            self.toggle(window, clicked);
        }
        if is_stretched {
            self.settings.zoom = Some((zoom * 100.0).round() / 100.0);
        }
        unsafe { ReleaseCapture() };
        // A card that was carried still slides to where it lines up.
        if self.pinned.as_ref().is_some_and(|p| !p.is_carried()) {
            self.layer_pinned();
            self.settle_pinned();
        }
        self.laid_out();
        self.keep_open();
    }

    /// The card is where it was put: keep it on its screen, remember it, and look at what is behind it there.
    fn settle_pinned(&mut self) {
        let Some(p) = &mut self.pinned else { return };
        let screen = p.take_landing_screen().map(|name| system::screen_named(&name))
            .unwrap_or_else(|| system::screen_at(corner(p.frame())));
        p.fit_on(&screen, self.settings.zoom(), &content!(self));
        self.settings.place = Some(Place::of(p.anchor, &screen));
        self.look_behind_pinned();
    }

    /// Whatever became of the screens, the card goes back to where it was put.
    fn place_pinned(&mut self) {
        let (Some(p), Some(place)) = (&mut self.pinned, &self.settings.place) else { return };
        if !p.is_held() && !p.is_carried() {
            p.return_to(place, &system::screen_named(&place.screen), self.settings.zoom(), &content!(self));
        }
    }

    fn screens_changed(&mut self) {
        self.reload();
        self.place_pinned();
        if let Some(p) = &mut self.pinned {
            p.forget_backdrop();
        }
        self.look_behind_pinned();
        self.redraw();
    }

    fn toggle(&mut self, window: HWND, dial: usize) {
        let content = content!(self);
        let Some(p) = [&mut self.popup, &mut self.pinned].into_iter().flatten().find(|p| p.window == window) else { return };
        if p.pinned && !p.is_open() {
            // Now is the time to see on which side there is room.
            p.lean(&system::screen_at(corner(p.frame())), &content);
        }
        p.toggle(dial, &content);
        self.save();
        self.keep_open();
    }

    /// Someone is at the card, or has just left it: the time an open detail has starts again.
    fn keep_open(&self) {
        let mut pointer = POINT::default();
        unsafe {
            // A menu may have kept the card from hearing that the pointer left.
            GetCursorPos(&mut pointer);
            let is_at = |r: RECT| (r.left..r.right).contains(&pointer.x) && (r.top..r.bottom).contains(&pointer.y);
            match self.pinned.as_ref().filter(|p| p.is_open()) {
                Some(p) => _ = SetTimer(self.main, UNREAD, if p.is_near() && is_at(p.frame()) { HELD_OPEN } else { LEFT_OPEN }, None),
                None => _ = KillTimer(self.main, UNREAD),
            }
        }
    }

    fn close_unread(&mut self) {
        if !self.is_in_menu && !self.pinned.as_ref().is_some_and(|p| p.is_held() || p.is_carried()) {
            let content = content!(self);
            if let Some(p) = &mut self.pinned {
                p.close(&content);
            }
        }
        self.keep_open();
    }

    /// Give up what is being dragged. Returns whether there was anything.
    fn cancel(&mut self) -> bool {
        let content = content!(self);
        let Some(p) = [&mut self.popup, &mut self.pinned].into_iter().flatten().find(|p| p.is_held()) else { return false };
        p.cancel(&content);
        self.escaped = true;
        unsafe { ReleaseCapture() };
        if self.pinned.as_ref().is_some_and(|p| !p.is_carried()) {
            self.look_behind_pinned();
        }
        self.laid_out();
        true
    }

    /// What this provider has left, in its tighter window.
    fn left(&self, provider: &str) -> f64 {
        let dial = self.readings.iter().find(|r| r.id == provider).map(|r| &r.dial);
        dial.and_then(|d| d.hands[d.tightest()].remaining).unwrap_or(f64::MAX)
    }

    fn lay_out(&mut self, layout: Layout) {
        self.settings.look.borrow_mut().choose(layout, |p| self.left(p));
        self.laid_out();
    }

    /// Both panels follow the same layout, now and next time.
    fn laid_out(&mut self) {
        self.save();
        [&mut self.popup, &mut self.pinned].into_iter().flatten().for_each(Panel::move_on);
    }

    fn press(&mut self, window: HWND, ring: usize, alt: bool) {
        if alt {
            self.show_clock(window);
        } else {
            self.toggle(window, ring);
        }
        self.redraw();
    }

    fn show_clock(&mut self, window: HWND) {
        // From the tray, whichever panel there is.
        let is_one = self.panel(window).is_some();
        if let Some(p) = [&mut self.popup, &mut self.pinned].into_iter().flatten().find(|p| !is_one || p.window == window) {
            p.show_clock(10);
        }
    }

    fn pointer(&mut self, window: HWND, at: POINT) {
        if let Some(l) = self.letter.as_mut().filter(|l| l.window == window) {
            let cursor = if l.hover(Some(at)) { IDC_HAND } else { IDC_ARROW };
            unsafe { SetCursor(LoadCursorW(null_mut(), cursor)) };
            return track_leave(window);
        }
        if let Some(p) = self.popup.iter_mut().chain(&mut self.pinned).find(|p| p.is_held()) {
            let mut at = POINT::default();
            unsafe { GetCursorPos(&mut at) };
            let was_carried = p.is_carried();
            p.drag_to(at, &system::screen_at(at), self.settings.zoom(), &content!(self));
            if p.is_carried() && !was_carried {
                self.layer_pinned();
            }
            // The other panel, if there is one, follows along.
            self.popup.iter_mut().chain(&mut self.pinned).for_each(Panel::move_on);
            return;
        }
        let hit = self.hit(window, at);
        let is_capsule = self.capsule.as_ref().is_some_and(|b| b.window == window);
        unsafe {
            let cursor = match hit {
                Hit::Edge => IDC_SIZENS,
                Hit::Corner => {
                    let anchor = self.panel(window).map(|p| p.anchor).unwrap_or_default();
                    if anchor.from_right == anchor.grows_up { IDC_SIZENWSE } else { IDC_SIZENESW }
                }
                Hit::Dial(_) | Hit::Words(_) | Hit::Dot(_) | Hit::Refresh | Hit::More => IDC_HAND,
                _ if is_capsule => IDC_HAND,
                _ => IDC_ARROW,
            };
            SetCursor(LoadCursorW(null_mut(), cursor));
        }
        track_leave(window);
        let mut pointed = POINT::default();
        unsafe { GetCursorPos(&mut pointed) };
        let has_moved = std::mem::replace(&mut self.pointed, (pointed.x, pointed.y)) != (pointed.x, pointed.y);
        self.hover(window, hit);
        if has_moved {
            self.keep_open();
        }
    }

    fn hover(&mut self, window: HWND, over: Hit) {
        if let Some(p) = self.panel(window) {
            p.hover(over);
        } else if let Some(l) = self.letter.as_mut().filter(|l| l.window == window) {
            l.hover(None);
        }
    }

    fn key(&mut self, window: HWND, key: VIRTUAL_KEY) -> After {
        if let Some(l) = self.letter.as_ref().filter(|l| l.window == window) {
            match key {
                VK_ESCAPE => self.choose(Choice::Close),
                VK_RETURN => {
                    let choice = l.main_choice();
                    self.choose(choice);
                }
                _ => {}
            }
            return After::Nothing;
        }
        match key {
            VK_ESCAPE => {
                if !self.escaped && !self.cancel() {
                    self.close_popup();
                }
            }
            VK_F5 => self.refresh(true),
            VK_APPS => return After::Menu(window),
            VK_F10 if unsafe { GetKeyState(VK_SHIFT as i32) } < 0 => return After::Menu(window),
            VK_LEFT | VK_RIGHT | VK_TAB => {
                let back = key == VK_LEFT || (key == VK_TAB && unsafe { GetKeyState(VK_SHIFT as i32) } < 0);
                let content = content!(self);
                let arrange = key != VK_TAB && unsafe { GetKeyState(VK_CONTROL as i32) } < 0;
                if let Some(p) = &mut self.popup {
                    let count = p.dial_count(&content);
                    if arrange {
                        // Move the chosen dial itself.
                        if let Some(focus) = p.focus.filter(|f| *f < count) {
                            p.focus = Some(p.shift(focus, back, &content));
                            self.laid_out();
                        }
                        return After::Nothing;
                    }
                    p.focus = Some(match p.focus.filter(|f| *f < count) {
                        None if back => count - 1,
                        None => 0,
                        Some(f) => (f + if back { count - 1 } else { 1 }) % count,
                    });
                    p.draw(&content);
                }
            }
            VK_RETURN | VK_SPACE => {
                if let Some(ring) = self.popup.as_ref().and_then(|p| p.focus) {
                    self.press(window, ring, false);
                }
            }
            _ => {}
        }
        After::Nothing
    }

    fn from_tray(&mut self, event: u32) -> After {
        match event {
            NIN_SELECT | NIN_KEYSELECT => {
                // Pressing the icon already took the focus, and so closed the panel; that click means close.
                let just_closed = self.popup_closed.take().is_some_and(|t| t.elapsed() < Duration::from_millis(350));
                if self.popup.is_some() || just_closed {
                    self.close_popup();
                } else {
                    self.open_popup(None);
                }
                After::Nothing
            }
            WM_CONTEXTMENU => {
                self.close_popup();
                After::Menu(self.main)
            }
            _ => After::Nothing,
        }
    }

    fn command(&mut self, command: u32, owner: HWND) {
        match command {
            1 => self.refresh(true),
            2 => {
                let on = self.pinned.is_none();
                if on {
                    self.close_popup();
                    system::wait_for_screen();
                }
                self.pin(on);
            }
            3 => {
                self.settings.in_front = !self.settings.in_front;
                self.save();
                self.layer_pinned();
            }
            4 => {
                let program = std::env::current_exe().ok().filter(|_| system::starts_with_windows().is_none());
                system::set_start_with_windows(program.as_deref());
            }
            5 => {
                let result = std::env::current_exe().map_or(Connected::Failed, |me| connect_claude(&claude_settings(), &me));
                match result {
                    Connected::Done | Connected::Already => self.tell(About::Provider("claude".into()), "Claude Code 已接上，下次用过后显示额度"),
                    Connected::Occupied => self.tell(About::Card, "没有改动，Claude Code 已有自己的状态栏或关掉了钩子"),
                    Connected::Failed => self.tell(About::Card, "没接上，Claude Code 的设置文件读不了"),
                }
            }
            6 => system::open_link("https://codex-resets.com/zh-CN"),
            7 => system::open_link("https://claude-reset.com/"),
            8 => system::open_link("https://antigravity-resets.com/"),
            9 => unsafe { PostQuitMessage(0) },
            13 => {
                self.settings.show_all = !self.settings.show_all;
                self.save();
                self.reload();
            }
            FIRST_HIDDEN..=LAST_HIDDEN => {
                self.settings.hidden_when_full = Some(PROVIDERS[(command - FIRST_HIDDEN) as usize].into());
                self.save();
                self.reload();
            }
            14 => self.check_for_update(true),
            15 => self.open_letter(About::Notes),
            16 => {
                self.settings.manual_updates = !self.settings.manual_updates;
                self.save();
                if !self.settings.manual_updates {
                    self.check_for_update(false);
                    if self.ready.is_some() {
                        unsafe { SetCoalescableTimer(self.main, RESTING, 10_000, None, 2_000) };
                    }
                }
            }
            17 => if self.ready.is_some() { self.install(); } else { self.download(true); },
            10..=12 => self.lay_out(LAYOUTS[command as usize - 10].0),
            20..=23 => {
                self.settings.zoom = Some(SIZES[command as usize - 20].0);
                self.settle_pinned();
                self.save();
            }
            18 => {
                self.settings.rings_only ^= true;
                if let Some(p) = &mut self.pinned {
                    p.forget_backdrop();
                }
                self.look_behind_pinned();
                self.save();
                self.redraw();
            }
            50..=54 | 60..=75 => {
                if command < 60 {
                    self.settings.text_style.size = command as usize - 50;
                } else {
                    self.settings.text_style.color = command as usize - 60;
                }
                self.save();
                for p in [&mut self.pinned, &mut self.popup].into_iter().flatten() {
                    p.repaint();
                    p.move_on();
                }
                self.redraw();
            }
            80..=86 | 90..=92 => {
                let theme = if command >= 90 {
                    self.settings.personal_themes[command as usize - 90].clone()
                } else {
                    THEMES.get(command as usize - 80).map(|t| PersonalTheme {
                        background: t.mood,
                        background_follows: t.background_follows,
                        glass: t.glass,
                        rings_only: t.rings_only,
                        text_style: TextStyle { color: t.text_color, ..self.settings.text_style },
                        ring_colors: t.ring_colors.iter().map(|(id, color)| ((*id).to_owned(), *color)).collect(),
                    })
                };
                if let Some(theme) = theme {
                    self.settings.apply_theme(theme);
                    if let Some(p) = &mut self.pinned {
                        p.forget_backdrop();
                    }
                    self.look_behind_pinned();
                    for p in [&mut self.pinned, &mut self.popup].into_iter().flatten() {
                        p.repaint();
                    }
                    self.recolor();
                }
            }
            30..=32 => {
                self.settings.glass = Some(command as usize - 30);
                self.save();
                self.redraw();
            }
            40..=44 => {
                if let Some((mood, _)) = MOODS.get(command as usize - 40) {
                    self.settings.background = *mood;
                    self.recolor();
                }
            }
            49 => {
                self.settings.background_follows ^= true;
                self.recolor();
            }
            19 => {
                self.settings.mute_quota_reminders ^= true;
                if self.settings.mute_quota_reminders { self.waiting.retain(|note| note.quota_event.is_none()); }
                self.save();
            }
            26 => self.show_clock(owner),
            _ => {}
        }
    }
}

#[cfg(test)]
mod desktop_tests {
    use super::*;

    // Keep the user's foreground window while exercising the real drawing path.
    fn hidden_window() -> HWND {
        let window = unsafe {
            CreateWindowExW(WS_EX_TOOLWINDOW, w!("STATIC"), null(), WS_POPUP, 0, 0, 0, 0,
                null_mut(), null_mut(), null_mut(), null())
        };
        assert!(!window.is_null());
        window
    }

    #[test]
    fn hiding_placeholders_keeps_the_open_provider() {
        let mut app = App::new(null_mut(), Options { demo: true, ..Default::default() });
        app.state.as_mut().unwrap().providers.retain(|p| p.id == "antigravity");
        app.settings.show_all = true;
        app.update_readings();
        let card = hidden_window();
        let screen = system::screen_at(POINT::default());
        let mut panel = Panel::new(card, true, Anchor::default(), &screen, 1.0, &content!(app));
        panel.toggle(2, &content!(app));
        panel.focus = Some(2);
        app.pinned = Some(panel);
        app.command(13, card);
        assert_eq!(app.readings.len(), 1);
        let panel = app.pinned.as_mut().unwrap();
        assert!(panel.is_open());
        assert_eq!(panel.focus, Some(0));
        panel.toggle(0, &content!(app));
        assert!(!panel.is_open());
        // The closing animation still draws the old detail.
        app.command(13, card);
        app.command(13, card);
        assert!(!app.pinned.as_ref().unwrap().is_open());
    }

    #[test]
    fn focus_follows_the_provider_when_the_large_dial_changes() {
        let mut app = App::new(null_mut(), Options { demo: true, layout: Some(Layout::Hero), ..Default::default() });
        app.state.as_mut().unwrap().providers[2].windows[0].remaining = 15.0;
        app.update_readings();
        let screen = system::screen_at(POINT::default());
        let mut panel = Panel::new(hidden_window(), false, Anchor::default(), &screen, 1.0, &content!(app));
        assert_eq!(content!(app).shown()[0], "antigravity");
        panel.toggle(0, &content!(app));
        panel.focus = Some(0);
        app.popup = Some(panel);
        app.state.as_mut().unwrap().providers[0].windows[0].remaining = 5.0;
        app.update_readings();
        let panel = app.popup.as_mut().unwrap();
        assert_eq!(panel.focus, Some(1));
        assert!(panel.is_open());
        panel.toggle(1, &content!(app));
        assert!(!panel.is_open());
    }

    #[test]
    fn changing_the_hidden_dial_closes_only_its_own_detail() {
        let mut app = App::new(null_mut(), Options { demo: true, ..Default::default() });
        let state = app.state.as_mut().unwrap();
        let windows = state.providers[0].windows.clone();
        state.providers.push(sources::provider("gemini", "live", windows));
        app.update_readings();
        let card = hidden_window();
        let screen = system::screen_at(POINT::default());
        let mut panel = Panel::new(card, false, Anchor::default(), &screen, 1.0, &content!(app));
        panel.toggle(1, &content!(app));
        panel.focus = Some(1);
        app.popup = Some(panel);
        app.command(FIRST_HIDDEN, card); // Hide Codex. Antigravity stays in the middle.
        assert!(app.popup.as_ref().unwrap().is_open());
        assert_eq!(app.readings[0].id, "claude");
        app.command(FIRST_HIDDEN + 2, card); // Hide Antigravity with its detail still open.
        let panel = app.popup.as_ref().unwrap();
        assert!(!panel.is_open());
        assert_eq!(panel.focus, None);
        let saved: Settings = serde_json::from_slice(&serde_json::to_vec(&app.settings).unwrap()).unwrap();
        assert_eq!(saved.hidden_when_full(), "antigravity");
        app.state.as_mut().unwrap().providers.retain(|p| p.id != "codex");
        app.update_readings();
        assert!(app.readings.iter().any(|r| r.id == "antigravity"));
    }

    #[test]
    fn show_desktop_keeps_the_card_above_the_wallpaper_until_another_app_takes_focus() {
        let (card, other) = (hidden_window(), hidden_window());
        let mut app = App::new(null_mut(), Options { demo: true, ..Default::default() });
        app.update_readings();
        let screen = system::screen_at(POINT::default());
        app.pinned = Some(Panel::new(card, true, Anchor::default(), &screen, 1.0, &content!(app)));
        app.is_raised = true;
        app.is_in_menu = true;
        app.watch_desktop(other);
        assert!(app.is_raised, "a transient menu must not lower the card");
        app.is_in_menu = false;
        app.watch_desktop(card);
        assert!(app.is_raised, "the card itself can still own focus after the menu closes");
        app.watch_desktop(other);
        assert!(!app.is_raised, "switching to another program should restore normal layering");
        unsafe { DestroyWindow(other) };
    }
}

/// Hear when the pointer leaves this window.
fn track_leave(window: HWND) {
    let mut leave = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: window, dwHoverTime: 0 };
    unsafe { TrackMouseEvent(&mut leave) };
}

/// Another program, or the desktop, came to the front.
unsafe extern "system" fn on_foreground(_: HWINEVENTHOOK, _: u32, _: HWND, _: i32, _: i32, _: u32, _: u32) {
    with_app(|app| {
        app.looks = 3;
        unsafe { SetTimer(app.main, DESKTOP, 60, None) };
    });
}

fn sample_settings(options: &Options) -> Settings {
    let settings = Settings { opened: true, zoom: options.zoom, background: options.background, ..Default::default() };
    settings.look.borrow_mut().choose(options.layout.unwrap_or_default(), |_| 0.0);
    settings
}

fn settings_file() -> PathBuf {
    data_dir().join("settings.json")
}

fn show_menu(owner: HWND) {
    if with_app(|app| app.is_in_menu).unwrap_or(true) { return }
    // Keep the menu's provider IDs stable even if a refresh completes while it is open.
    let Some(dials) = with_app(|app| {
        let mut all = crate::view::readings_for(app.state.as_ref(), when::now(), app.settings.hidden_when_full());
        app.settings.look.borrow().sort(&mut all, |r| &r.id);
        all.into_iter().map(|r| {
            let color = app.settings.ring_colors.get(&r.id).copied().unwrap_or_default();
            (r.id, r.name, color)
        }).collect::<Vec<_>>()
    }) else { return };
    const FIRST_COLOR: usize = 100;
    let Some((busy, pinned, still, count, layout, zoom)) = with_app(|app| {
        let count = app.readings.len();
        let layout = app.settings.look.borrow().layout(count);
        (app.refresh.is_some() && !app.is_second || app.still(), app.pinned.is_some(), app.still(), count, layout, app.settings.zoom())
    }) else {
        return;
    };
    let Some((in_front, show_all, rings_only, text_style, auto_update, glass, mood, follows, found, ready, active_theme, mute_reminders)) = with_app(|app| {
        let s = &app.settings;
        let active_theme = THEMES.iter().position(|t| t.matches(s.background, s.background_follows, s.glass(), s.rings_only, s.text_style.color, &s.ring_colors));
        (s.in_front, s.show_all, s.rings_only, s.text_style, !s.manual_updates, s.glass(), s.background, s.background_follows, app.found.as_ref().map(|u| u.version.clone()), app.ready.as_ref().map(|u| u.version.clone()), active_theme, s.mute_quota_reminders)
    })
    else {
        return;
    };
    unsafe {
        let menu = CreatePopupMenu();
        let add = |parent: HMENU, id: usize, text: &str, on: bool, enabled: bool| {
            let flags = MF_STRING | if on { MF_CHECKED } else { 0 } | if enabled { 0 } else { MF_GRAYED };
            AppendMenuW(parent, flags, id, wide(text).as_ptr());
        };
        let line = |parent| AppendMenuW(parent, MF_SEPARATOR, 0, null());
        let group = |parent: HMENU, name: &str, enabled: bool| {
            let part = CreatePopupMenu();
            AppendMenuW(parent, MF_POPUP | if enabled { 0 } else { MF_GRAYED }, part as usize, wide(name).as_ptr());
            part
        };
        let choices = |parent: HMENU, name: &str, first: usize, names: &[&str], chosen: Option<usize>| {
            let part = group(parent, name, true);
            for (i, name) in names.iter().enumerate() {
                add(part, first + i, name, chosen == Some(i), true);
            }
            part
        };

        // The first two commands are the glance-and-go actions. Everything else is grouped
        // by intent, not by how many settings the card happens to support.
        add(menu, 1, "刷新额度	F5", false, !busy);
        add(menu, 14, if found.is_some() || ready.is_some() { "检查最新版本" } else { "立即更新" }, false, !still);
        if let Some(version) = ready {
            add(menu, 17, &format!("安装已下载 {version}"), false, !still);
        } else if let Some(version) = found {
            add(menu, 17, &format!("立即更新到 {version}"), false, !still);
        }
        line(menu);

        let layouts = group(menu, "布局", true);
        for (i, (each, name)) in LAYOUTS.into_iter().enumerate() {
            add(layouts, 10 + i, name, each == layout, each != Layout::Hero || count > 1);
        }

        let appearance = group(menu, "外观", true);
        choices(appearance, "组件大小", 20, &SIZES.map(|s| s.1), SIZES.iter().position(|s| (s.0 - zoom).abs() < 0.01));
        let themes = choices(appearance, "配色方案", 80, &THEMES.map(|t| t.name), active_theme);
        let slots = with_app(|app| {
            let current = app.settings.appearance();
            app.settings.personal_themes.each_ref().map(|slot| (slot.is_some(), slot.as_ref() == Some(&current)))
        }).unwrap_or_default();
        line(themes);
        for (i, (used, selected)) in slots.iter().copied().enumerate() {
            let name = format!("个人主题 {}{}", i + 1, if used { "" } else { "（空）" });
            add(themes, 90 + i, &name, selected, used);
        }
        let save_menu = group(themes, "保存当前外观到", !still);
        for (i, (used, selected)) in slots.iter().copied().enumerate() {
            let name = format!("个人主题 {}{}", i + 1, if used { "" } else { "（空）" });
            add(save_menu, 93 + i, &name, false, !selected);
        }
        let part = choices(appearance, "背景", 40, &MOODS.map(|m| m.1), MOODS.iter().position(|m| m.0 == mood));
        line(part);
        add(part, 49, "点开时换颜色", follows, mood.provider().is_some());
        choices(appearance, "玻璃", 30, &GLASS, Some(glass));
        let fonts = group(appearance, "字体", true);
        choices(fonts, "字体大小", 50, &FONT_SIZES.map(|s| s.0), Some(text_style.size));
        let font_menu = group(fonts, "字体颜色", true);
        for (index, sep) in FONT_COLOR_MENU {
            add(font_menu, 60 + index, FONT_COLORS[index].0, text_style.color == index, true);
            if sep { line(font_menu); }
        }
        let colors = group(appearance, "轮盘颜色", !dials.is_empty());
        for (index, (_, name, selected)) in dials.iter().enumerate() {
            let ring_menu = group(colors, name, true);
            let first = FIRST_COLOR + index * RING_COLORS.len();
            for (ci, (label, _)) in RING_COLORS.iter().enumerate() {
                add(ring_menu, first + ci, label, *selected == ci, true);
                if ci == 0 || ci == 10 { line(ring_menu); }
            }
        }

        let display = group(menu, "显示", true);
        add(display, 2, "放在桌面上", pinned, !still);
        add(display, 3, "保持在其他窗口前面", in_front, pinned);
        line(display);
        add(display, 18, "桌面只显示圆环和数字", rings_only, true);
        add(display, 13, "显示还没连接的", show_all, true);
        let hidden = with_app(|app| {
            if crate::view::missing_dial(app.state.as_ref(), when::now()).is_some() { return None }
            PROVIDERS.iter().position(|id| *id == app.settings.hidden_when_full())
        }).flatten();
        if let Some(i) = hidden {
            choices(display, "四家同时连接时隐藏", FIRST_HIDDEN as usize, &PROVIDERS.map(crate::view::short_name), Some(i));
        }
        line(display);
        add(display, 26, "暂时显示秒数（10 秒）", false, true);

        line(menu);
        let preferences = group(menu, "偏好设置", true);
        add(preferences, 19, "静音额度提醒（23–8 点自动静音）", mute_reminders, !still);
        add(preferences, 4, "开机自动启动", system::starts_with_windows().is_some(), true);
        if !claude_connected(&claude_settings()) {
            add(preferences, 5, "接上 Claude Code 状态栏", false, true);
        }
        add(preferences, 16, "自动安装更新", auto_update, !still);

        line(menu);
        let news = group(menu, "重置公告", true);
        for (id, label) in [(6, "Codex"), (7, "Claude"), (8, "Antigravity")] {
            add(news, id, label, false, true);
        }
        add(menu, 15, "查看更新日志", false, true);
        line(menu);
        add(menu, 9, "退出 QuotaGlass", false, true);

        let mut at = POINT::default();
        GetCursorPos(&mut at);
        // Apps/Shift+F10 can arrive with the pointer on a different screen.
        // In that case anchor the menu to the card, not wherever the pointer was left.
        let mut card = RECT::default();
        if owner != MAIN.load(Relaxed) && GetWindowRect(owner, &mut card) != 0
            && (at.x < card.left || at.x >= card.right || at.y < card.top || at.y >= card.bottom)
        {
            at = POINT { x: (card.left + card.right) / 2, y: (card.top + card.bottom) / 2 };
        }
        with_app(|app| app.is_in_menu = true);
        // Without this the menu would not close when something else is clicked.
        SetForegroundWindow(owner);
        let chosen = crate::menu::track(menu, owner, at);
        if (93..=95).contains(&chosen) && !still {
            let i = chosen as usize - 93;
            let prompt = format!("要用当前外观覆盖个人主题 {} 吗？", i + 1);
            if !slots[i].0 || MessageBoxW(owner, wide(&prompt).as_ptr(), w!("QuotaGlass"), MB_YESNO | MB_DEFBUTTON2 | MB_ICONQUESTION) == IDYES {
                let saved = with_app(|app| {
                    let current = app.settings.appearance();
                    let previous = app.settings.personal_themes[i].replace(current);
                    if write_json(&settings_file(), &app.settings).is_err() {
                        app.settings.personal_themes[i] = previous;
                        return false;
                    }
                    true
                });
                if saved == Some(false) {
                    MessageBoxW(owner, w!("无法保存个人主题，请检查设置目录的写入权限和磁盘空间。"), w!("QuotaGlass"), MB_ICONERROR);
                }
            }
        }
        with_app(|app| {
            app.is_in_menu = false;
            // The modal menu temporarily owns focus itself. An actual switch
            // to another app still dismisses an open tray card afterwards.
            if app.popup.as_ref().is_some_and(|p| p.window != GetForegroundWindow()) {
                app.close_popup();
            }
            app.keep_open();
            // An outside click can change focus while desktop checks are suspended.
            SetTimer(app.main, DESKTOP, 60, None);
        });
        if let Some(offset) = (chosen as usize).checked_sub(FIRST_COLOR) {
            if let Some((id, _, _)) = dials.get(offset / RING_COLORS.len()) {
                with_app(|app| {
                    let color = offset % RING_COLORS.len();
                    if color == 0 {
                        app.settings.ring_colors.remove(id);
                    } else {
                        app.settings.ring_colors.insert(id.clone(), color);
                    }
                    app.save();
                    for p in [&mut app.pinned, &mut app.popup].into_iter().flatten() {
                        p.repaint();
                        p.move_on();
                    }
                    app.redraw();
                });
            }
        } else if chosen > 0 {
            with_app(|app| app.command(chosen as u32, owner));
        }
    }
}

/// Where on the screen the pointer was when the button went down or came up. On a busy computer it has moved on since.
fn message_point() -> POINT {
    point(unsafe { GetMessagePos() } as LPARAM)
}

fn point(lparam: LPARAM) -> POINT {
    POINT { x: lparam as i16 as i32, y: (lparam >> 16) as i16 as i32 }
}

unsafe extern "system" fn on_message(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let main = window == MAIN.load(Relaxed);
    let after = match message {
        WM_TIMER => with_app(|app| app.timer(window, wparam)).map(|_| After::Nothing),
        FROM_TRAY if main => with_app(|app| app.from_tray(lparam as u32 & 0xFFFF)),
        SHOW if main => with_app(|app| app.open_popup(None)).map(|_| After::Nothing),
        LOST_FOCUS if main => with_app(|app| {
            // The popup may have been opened again since.
            if !app.is_in_menu && app.popup.as_ref().is_some_and(|p| p.window != unsafe { GetForegroundWindow() }) {
                app.close_popup();
            }
        })
        .map(|_| After::Nothing),
        WM_ACTIVATE if !main && wparam & 0xFFFF == WA_INACTIVE as usize => {
            unsafe { PostMessageW(MAIN.load(Relaxed), LOST_FOCUS, 0, 0) };
            None
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => with_app(|app| app.click(window, point(lparam))),
        WM_LBUTTONUP => with_app(|app| app.let_go()).map(|_| After::Nothing),
        WM_CAPTURECHANGED => with_app(|app| app.cancel()).map(|_| After::Nothing),
        WM_MOUSEMOVE => with_app(|app| app.pointer(window, point(lparam))).map(|_| After::Nothing),
        WM_MOUSELEAVE => with_app(|app| {
            app.hover(window, Hit::Outside);
            app.keep_open();
        })
        .map(|_| After::Nothing),
        WM_RBUTTONUP if !main => with_app(|app| if app.panel(window).is_some() { After::Menu(window) } else { After::Nothing }),
        WM_KEYDOWN => with_app(|app| app.key(window, wparam as VIRTUAL_KEY)),
        WM_KEYUP if wparam as VIRTUAL_KEY == VK_ESCAPE => with_app(|app| app.escaped = false).map(|_| After::Nothing),
        WM_MOUSEACTIVATE if unsafe { GetWindowLongW(window, GWL_EXSTYLE) } as u32 & WS_EX_NOACTIVATE != 0 => {
            return MA_NOACTIVATE as LRESULT;
        }
        WM_SETTINGCHANGE | WM_DISPLAYCHANGE if main => with_app(|app| {
            if message == WM_DISPLAYCHANGE {
                app.close_popup();
                app.letter = None;
                unsafe { SetTimer(app.main, SCREENS, 800, None) };
            }
            app.screens_changed();
        })
        .map(|_| After::Nothing),
        // Also comes while a card is carried to another screen, so nothing moves before the timer.
        WM_DPICHANGED => {
            unsafe { SetTimer(MAIN.load(Relaxed), SCREENS, 300, None) };
            Some(After::Nothing)
        }
        WM_POWERBROADCAST if main && wparam as u32 == PBT_APMRESUMEAUTOMATIC => {
            // Give the network a moment to come back.
            unsafe { SetTimer(window, SOON, 8_000, None) };
            None
        }
        WM_CLOSE | WM_ENDSESSION if main => {
            unsafe { PostQuitMessage(0) };
            return 0;
        }
        m if main && m != 0 && m == TASKBAR_CREATED.load(Relaxed) => {
            with_app(|app| {
                app.update_icon(NIM_ADD);
                app.layer_pinned();
            })
            .map(|_| After::Nothing)
        }
        _ => None,
    };
    match after {
        Some(After::Menu(owner)) => {
            show_menu(owner);
            0
        }
        Some(After::Nothing) => 0,
        None => unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
}

pub fn run(options: Options) {
    unsafe {
        let still = options.demo || options.state.is_some();
        CreateMutexW(null(), 0, w!("Local\\QuotaGlassTray"));
        let running = GetLastError() == ERROR_ALREADY_EXISTS;
        let other = FindWindowW(CLASS, TITLE);
        if running && !other.is_null() && !still {
            let mut process = 0;
            GetWindowThreadProcessId(other, &mut process);
            AllowSetForegroundWindow(process);
            PostMessageW(other, SHOW, 0, 0);
            return;
        }
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        system::allow_dark_menus();
        TASKBAR_CREATED.store(RegisterWindowMessageW(w!("TaskbarCreated")), Relaxed);

        let class = WNDCLASSW {
            lpfnWndProc: Some(on_message),
            hInstance: GetModuleHandleW(null()),
            lpszClassName: CLASS,
            ..Default::default()
        };
        RegisterClassW(&class);
        let main = create_window(0, TITLE);
        MAIN.store(main, Relaxed);
        APP.set(Some(App::new(main, options)));

        if let (false, Ok(me)) = (still, std::env::current_exe()) {
            system::repair_start_entry(&me);
            repair_claude(&me);
        }
        with_app(|app| {
            app.update_readings();
            app.update_icon(NIM_ADD);
            if app.options.updated {
                // The old version is only thrown away once this one has run for a moment.
                SetTimer(main, PROVEN, 3_000, None);
                app.waiting.push(Note { about: About::Notes, text: format!("已更新到 {}", updates::installed()), quota_event: None });
            }
            if app.options.not_updated {
                app.waiting.push(Note { about: About::Card, text: "新版本没有装上，已换回原来的版本".into(), quota_event: None });
            }
            if !app.still() && !app.settings.off_desktop {
                app.pin(true);
            }
            app.read(false, false, true);
            if app.still() {
                let provider = app.state.as_ref().and_then(|s| s.provider.clone());
                app.open_popup(provider.as_deref());
            } else if !app.settings.opened {
                app.settings.opened = true;
                app.save();
                app.tell(About::Card, "额度放在桌面右上角了，拖到哪里都行，右键可以调大小");
            }
            app.announce();
            if !app.still() {
                SetTimer(main, FIRST_CHECK, 20_000, None);
                SetCoalescableTimer(main, UPDATE_CHECK, HALF_A_DAY, None, 30_000);
            }
            // Windows may shift this by half a minute to wake up for several things at once.
            SetCoalescableTimer(main, REFRESH, EVERY, None, 30_000);
        });
        SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, null_mut(), Some(on_foreground), 0, 0, WINEVENT_OUTOFCONTEXT);
        listen();
        with_app(|app| {
            Shell_NotifyIconW(NIM_DELETE, &app.icon_data());
        });
        APP.set(None);
    }
}

/// After the program was moved, its own status line would point at nothing.
fn repair_claude(me: &std::path::Path) {
    let settings = claude_settings();
    let ours = read_json::<serde_json::Value>(&settings)
        .and_then(|s| Some(s["statusLine"]["command"].as_str()?.to_owned()))
        .is_some_and(|c| c.contains("QuotaGlass") && c.ends_with("--claude-status"));
    if ours {
        sources::connect_claude(&settings, me);
    }
}

/// Wait for messages and for a running refresh to end, on one thread and without polling.
/// While something moves, go round once for every picture the screen shows.
fn listen() {
    unsafe {
        loop {
            let (refresh, job) = with_app(|app| {
                (app.refresh.as_ref().map(|(c, _)| c.as_raw_handle() as HANDLE), app.job.as_ref().map(|(c, _)| c.as_raw_handle() as HANDLE))
            })
            .unwrap_or_default();
            let handles: Vec<HANDLE> = refresh.into_iter().chain(job).collect();
            let count = handles.len() as u32;
            let moving = with_app(|app| app.is_moving()).unwrap_or(false);
            let wait = if moving { 0 } else { INFINITE };
            let woke = MsgWaitForMultipleObjectsEx(count, handles.as_ptr(), wait, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            if let Some(ended) = handles.get(woke.wrapping_sub(WAIT_OBJECT_0) as usize) {
                with_app(|app| if Some(*ended) == refresh { app.refreshed() } else { app.job_done() });
            }
            let mut message = MSG::default();
            while PeekMessageW(&mut message, null_mut(), 0, 0, PM_REMOVE) != 0 {
                if message.message == WM_QUIT {
                    return;
                }
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
            if moving {
                let started = Instant::now();
                with_app(|app| app.next_frame());
                if !system::wait_for_screen() || started.elapsed() < Duration::from_millis(2) {
                    std::thread::sleep(Duration::from_millis(12));
                }
            }
        }
    }
}
