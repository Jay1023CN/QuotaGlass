//! The tray icon, the panels it opens, and what happens when.

use crate::festival::{self, Festival};
use crate::paint::{bubble, pixel_size, tray, Backdrop, Hit, Icon, BUBBLE, MARGIN};
use crate::panel::{Content, Panel, MINUTES, MOTION};
use crate::refresh::{demo, state_file, State};
use crate::sources::{self, claude_connected, claude_settings, connect_claude, data_dir, read_json, write_json, Connected};
use crate::system::{self, wide, Screen};
use crate::text::Fonts;
use crate::view::{event_body, event_title, readings, summary, Reading};
use crate::when::{self, local, HOUR, MINUTE};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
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
const BUBBLE_ENDS: usize = 12;
const BUBBLE_WAITS: usize = 13;

const EVERY: u32 = 5 * 60_000;
const BUBBLE_TIME: u32 = 8_000;

static MAIN: AtomicPtr<core::ffi::c_void> = AtomicPtr::new(null_mut());
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Settings {
    last_event: f64,
    greeted: String,
    opened: bool,
    pinned: Option<(i32, i32)>,
    in_front: bool,
}

struct Note {
    provider: Option<String>,
    symbol: &'static str,
    title: String,
    body: Vec<String>,
}

struct Bubble {
    window: HWND,
    provider: Option<String>,
}

impl Drop for Bubble {
    fn drop(&mut self) {
        unsafe { DestroyWindow(self.window) };
    }
}

#[derive(Default)]
pub struct Options {
    pub demo: bool,
    pub state: Option<PathBuf>,
    /// Pretend it is this moment, to look at a festival.
    pub date: Option<f64>,
}

struct App {
    main: HWND,
    options: Options,
    settings: Settings,
    state: Option<State>,
    readings: Vec<Reading>,
    failure: Option<String>,
    refresh: Option<(Child, Instant)>,
    popup: Option<Panel>,
    popup_closed: Option<Instant>,
    pinned: Option<Panel>,
    dragging: Option<POINT>,
    bubble: Option<Bubble>,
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
            refreshing: $app.refresh.is_some(),
            failure: $app.failure.as_deref(),
        }
    };
}

fn create_window(extra: WINDOW_EX_STYLE, title: *const u16) -> HWND {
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
            None => read_json(&state_file()),
        };
        Self {
            main,
            settings: if still { Settings { opened: true, ..Default::default() } } else { read_json(&settings_file()).unwrap_or_default() },
            readings: readings(state.as_ref(), now),
            failure: state.as_ref().and_then(|s: &State| s.failure.clone()),
            state,
            options,
            refresh: None,
            popup: None,
            popup_closed: None,
            pinned: None,
            dragging: None,
            bubble: None,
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

    fn refresh(&mut self) {
        if self.still() || self.refresh.is_some() {
            return;
        }
        // A short process of its own does the reading, so its memory goes back to Windows each time.
        let started = std::env::current_exe().and_then(|me| Command::new(me).arg("--refresh").creation_flags(0x0800_0000).spawn());
        match started {
            Ok(child) => self.refresh = Some((child, Instant::now())),
            Err(_) => self.failed(),
        }
        self.redraw();
    }

    fn failed(&mut self) {
        self.failure = Some("更新失败，右键面板可以重新刷新".into());
    }

    fn refreshed(&mut self) {
        let Some((mut child, _)) = self.refresh.take() else { return };
        if child.wait().is_ok_and(|status| status.success()) {
            self.failure = None;
            self.state = read_json(&state_file()).or(self.state.take());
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
        // Away from the computer, half an hour between looks is enough.
        let age = self.state.as_ref().map_or(f64::MAX, |s| when::now() - s.updated_at);
        if system::idle_minutes() < 30 || age > 29.0 * MINUTE {
            self.refresh();
        }
    }

    fn reload(&mut self) {
        self.readings = readings(self.state.as_ref(), when::now());
        self.update_icon(NIM_MODIFY);
        if let Some(p) = &mut self.pinned {
            p.fit_on(&system::screen_at(POINT { x: p.left, y: p.edge }), &content!(self));
        }
        for panel in [&mut self.popup, &mut self.pinned].into_iter().flatten() {
            panel.move_on();
        }
        self.redraw();
    }

    fn redraw(&mut self) {
        for panel in [&mut self.popup, &mut self.pinned].into_iter().flatten() {
            panel.draw(&content!(self));
        }
    }

    // ---- Tray icon ----

    fn update_icon(&mut self, action: NOTIFY_ICON_MESSAGE) {
        unsafe {
            let size = GetSystemMetricsForDpi(SM_CXSMICON, GetDpiForSystem()).max(16) as usize;
            let lowest = self.readings.iter().filter_map(|r| r.headline).min_by(f64::total_cmp);
            let icon = system::icon(&tray(size, lowest, system::light_taskbar()));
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

    fn icon_data(&self) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: self.main, uID: 1, ..Default::default() }
    }

    /// Where a panel of this width goes: beside the tray icon, away from the taskbar.
    fn place(&self, width: f64) -> (i32, i32, bool, Screen) {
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
        let (work, gap) = (screen.work, pixels(12.0));
        let left = (middle.x - pixels(width) / 2).min(work.right - gap - pixels(width)).max(work.left + gap);
        let grows_up = middle.y > (screen.full.top + screen.full.bottom) / 2;
        // An icon in the overflow window sits above the taskbar; clear that too.
        let edge = if grows_up { icon.top.min(work.bottom) - gap } else { icon.bottom.max(work.top) + gap };
        (left, edge, grows_up, screen)
    }

    // ---- Panels ----

    fn open_popup(&mut self, provider: Option<&str>) {
        self.bubble = None;
        self.popup = None;
        system::settle();
        self.readings = readings(self.state.as_ref(), when::now());

        let (left, edge, grows_up, screen) = self.place(crate::paint::panel_width(&self.readings));
        let window = create_window(WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST, w!("QuotaGlass"));
        let mut panel = Panel::new(window, false, &screen);
        (panel.left, panel.edge, panel.grows_up) = (left, edge, grows_up);
        panel.look_behind(&content!(self), false);
        panel.turn(provider.and_then(|id| self.readings.iter().position(|r| r.id == id)), true);
        self.greet(&mut panel);
        panel.draw(&content!(self));
        unsafe {
            SetWindowTextW(window, wide(&format!("QuotaGlass {}", summary(&self.readings).replace('\n', "，"))).as_ptr());
            ShowWindow(window, SW_SHOW);
            SetForegroundWindow(window);
        }
        self.popup = Some(panel);
        self.show_bubble();
        if self.state.as_ref().is_none_or(|s| when::now() - s.updated_at > 2.0 * MINUTE) {
            self.refresh();
        }
    }

    fn close_popup(&mut self) {
        if self.popup.take().is_some() {
            self.popup_closed = Some(Instant::now());
        }
    }

    /// Festivals show once a day, the first time the panel opens.
    fn greet(&mut self, panel: &mut Panel) {
        let today = local(self.today());
        let all_full = self.readings.iter().all(|r| r.headline.is_some_and(|h| h >= 99.5));
        let Some(festival) = festival::on(today, all_full) else { return };
        let key = format!("{} {}", today.day, festival.name);
        if self.options.date.is_none() {
            if self.settings.greeted == key || self.still() {
                return;
            }
            self.settings.greeted = key;
            self.save();
        }
        panel.celebrate(&festival, festival::is_april_fools(today));
        if festival::is_last_hour(today) {
            panel.show_clock(60);
        }
        let Festival { name, greeting, symbol } = festival;
        self.waiting.push(Note { provider: None, symbol, title: name.into(), body: vec![greeting.into()] });
    }

    fn pin(&mut self, on: bool) {
        self.pinned = None;
        if !on {
            self.settings.pinned = None;
            return self.save();
        }
        let screen = match self.settings.pinned {
            Some((x, y)) => system::screen_at(POINT { x, y }),
            None => system::screen_at(POINT { x: 0, y: 0 }),
        };
        let (x, y) = self.settings.pinned.unwrap_or((screen.work.left + 24, screen.work.top + 24));
        let window = create_window(WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, w!("QuotaGlass"));
        let mut panel = Panel::new(window, true, &screen);
        (panel.left, panel.edge) = (x, y);
        panel.fit_on(&screen, &content!(self));
        self.settings.pinned = Some((panel.left, panel.edge));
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
            let level = if self.settings.in_front { HWND_TOPMOST } else { HWND_BOTTOM };
            unsafe { SetWindowPos(p.window, level, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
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

    // ---- Bubbles ----

    /// Queue a bubble for everything that happened since the last one shown.
    fn announce(&mut self) {
        let Some(state) = &self.state else { return };
        let now = when::now();
        let news: Vec<_> = state.events.iter().filter(|e| e.at > self.settings.last_event).cloned().collect();
        let Some(newest) = news.iter().map(|e| e.at).max_by(f64::total_cmp) else { return };
        self.settings.last_event = newest;
        self.save();
        // After a night asleep, yesterday's news is only noise.
        let fresh = |at: f64| self.still() || now - at < 6.0 * HOUR;
        let notes: Vec<Note> = news.iter().filter(|e| fresh(e.at)).map(|e| Note {
            provider: Some(e.provider.clone()),
            symbol: "",
            title: event_title(e, now),
            body: event_body(e, now),
        }).collect();
        self.waiting.extend(notes);
        self.show_bubble();
    }

    fn tell(&mut self, title: &str, body: &str) {
        self.bubble = None;
        self.waiting.insert(0, Note { provider: Some("claude".into()), symbol: "", title: title.into(), body: vec![body.into()] });
        self.show_bubble();
    }

    fn show_bubble(&mut self) {
        if self.bubble.is_some() || self.waiting.is_empty() {
            return;
        }
        if system::is_busy() && self.popup.is_none() {
            unsafe { SetTimer(self.main, BUBBLE_WAITS, 60_000, None) };
            return;
        }
        let note = self.waiting.remove(0);
        let (mut left, mut edge, up, screen) = self.place(BUBBLE.0);
        let pixels = |points: f64| (points * screen.scale).round() as i32;
        if let Some(p) = &self.popup {
            // Beside the open panel, on the side it grows toward.
            left = p.left;
            edge = if up { p.glass_top() - pixels(8.0) } else { p.glass_bottom() + pixels(8.0) };
        }
        let top = if up { edge - pixels(BUBBLE.1) } else { edge };
        let (x, y) = (left - pixels(MARGIN), top - pixels(MARGIN));
        let behind: Option<Backdrop> = system::backdrop(x, y, BUBBLE, screen.scale);
        let icon = note.provider.as_deref().map_or(Icon::Symbol(note.symbol), Icon::Provider);
        let canvas = bubble(icon, &note.title, &note.body, screen.scale, &mut Fonts::default(), behind.as_ref());
        debug_assert_eq!((canvas.width, canvas.height), pixel_size(BUBBLE, screen.scale));
        let title = format!("{}，{}", note.title, note.body.join("，"));
        let window = create_window(WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE, wide(&title).as_ptr());
        system::present(window, &canvas, x, y, 1.0);
        unsafe {
            ShowWindow(window, SW_SHOWNOACTIVATE);
            SetTimer(self.main, BUBBLE_ENDS, BUBBLE_TIME, None);
        }
        self.bubble = Some(Bubble { window, provider: note.provider });
    }

    // ---- Messages ----

    fn timer(&mut self, window: HWND, id: usize) {
        match id {
            REFRESH => self.on_clock(),
            SOON => {
                unsafe { KillTimer(self.main, SOON) };
                self.refresh();
            }
            BUBBLE_ENDS => {
                unsafe { KillTimer(self.main, BUBBLE_ENDS) };
                self.bubble = None;
                self.show_bubble();
            }
            BUBBLE_WAITS => {
                unsafe { KillTimer(self.main, BUBBLE_WAITS) };
                self.show_bubble();
            }
            MOTION => {
                let content = content!(self);
                if let Some(p) = [&mut self.popup, &mut self.pinned].into_iter().flatten().find(|p| p.window == window) {
                    p.step(&content);
                    p.draw(&content);
                }
            }
            MINUTES => {
                self.readings = readings(self.state.as_ref(), when::now());
                if self.pinned.as_ref().is_some_and(|p| p.window == window) && self.dragging.is_none() {
                    self.look_behind_pinned();
                } else {
                    self.redraw();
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
        if self.bubble.as_ref().is_some_and(|b| b.window == window) {
            let provider = self.bubble.take().and_then(|mut b| b.provider.take());
            match provider {
                Some(id) => self.open_popup(Some(&id)),
                None => self.show_bubble(),
            }
            return After::Nothing;
        }
        match self.hit(window, at) {
            Hit::Ring(i) => {
                let alt = unsafe { GetKeyState(VK_MENU as i32) } < 0;
                self.press(window, i, alt);
            }
            Hit::More => return After::Menu(window),
            Hit::Glass if self.pinned.as_ref().is_some_and(|p| p.window == window) => {
                unsafe { SetCapture(window) };
                self.dragging = Some(at);
            }
            _ => {}
        }
        After::Nothing
    }

    fn press(&mut self, window: HWND, ring: usize, alt: bool) {
        let content = content!(self);
        let Some(p) = [&mut self.popup, &mut self.pinned].into_iter().flatten().find(|p| p.window == window) else { return };
        if alt {
            p.show_clock(10);
        } else {
            p.toggle(ring, &content);
        }
        p.draw(&content);
    }

    fn pointer(&mut self, window: HWND, at: POINT) {
        if let (Some(from), Some(p)) = (self.dragging, &mut self.pinned) {
            p.left += at.x - from.x;
            p.edge += at.y - from.y;
            p.draw(&content!(self));
            return;
        }
        let hit = self.hit(window, at);
        let is_bubble = self.bubble.as_ref().is_some_and(|b| b.window == window);
        unsafe {
            let hand = is_bubble || matches!(hit, Hit::Ring(_) | Hit::More);
            SetCursor(LoadCursorW(null_mut(), if hand { IDC_HAND } else { IDC_ARROW }));
            let mut leave = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: window, dwHoverTime: 0 };
            TrackMouseEvent(&mut leave);
        }
        self.hover(window, if let Hit::Ring(i) = hit { Some(i) } else { None });
    }

    fn hover(&mut self, window: HWND, ring: Option<usize>) {
        let content = content!(self);
        if let Some(p) = [&mut self.popup, &mut self.pinned].into_iter().flatten().find(|p| p.window == window) {
            if p.hovered != ring {
                p.hovered = ring;
                p.draw(&content);
            }
        }
    }

    fn drop_panel(&mut self) {
        if self.dragging.take().is_none() {
            return;
        }
        unsafe { ReleaseCapture() };
        if let Some(p) = &mut self.pinned {
            p.fit_on(&system::screen_at(POINT { x: p.left + 100, y: p.edge + 60 }), &content!(self));
            p.forget_backdrop();
            self.settings.pinned = Some((p.left, p.edge));
        }
        self.save();
        self.redraw();
        self.look_behind_pinned();
    }

    fn key(&mut self, window: HWND, key: VIRTUAL_KEY) -> After {
        match key {
            VK_ESCAPE => self.close_popup(),
            VK_F5 => self.refresh(),
            VK_APPS => return After::Menu(window),
            VK_LEFT | VK_RIGHT | VK_TAB => {
                let back = key == VK_LEFT || (key == VK_TAB && unsafe { GetKeyState(VK_SHIFT as i32) } < 0);
                let content = content!(self);
                if let Some(p) = &mut self.popup {
                    let count = p.ring_count(&content);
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

    fn command(&mut self, command: u32) {
        match command {
            1 => self.refresh(),
            2 => {
                let on = self.pinned.is_none();
                if on {
                    self.close_popup();
                    system::settle();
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
                    Connected::Done | Connected::Already => self.tell("Claude Code 已接上", "下次用 Claude Code 后就会显示额度"),
                    Connected::Occupied => self.tell("没有改动 Claude Code", "你已经有自己的状态栏，或关掉了钩子"),
                    Connected::Failed => self.tell("没接上 Claude Code", "它的设置文件读不了，没有改动"),
                }
            }
            6 => system::open_link("https://codex-resets.com/zh-CN"),
            7 => system::open_link("https://claude-resets.com/?lang=zh-Hans"),
            8 => unsafe { PostQuitMessage(0) },
            _ => {}
        }
    }
}

fn settings_file() -> PathBuf {
    data_dir().join("settings.json")
}

fn show_menu(owner: HWND) {
    let Some((busy, pinned, in_front)) =
        with_app(|app| (app.refresh.is_some() || app.still(), app.pinned.is_some(), app.settings.in_front))
    else {
        return;
    };
    unsafe {
        let menu = CreatePopupMenu();
        let add = |id: usize, text: &str, on: bool, enabled: bool| {
            let flags = MF_STRING | if on { MF_CHECKED } else { 0 } | if enabled { 0 } else { MF_GRAYED };
            AppendMenuW(menu, flags, id, wide(text).as_ptr());
        };
        let line = || AppendMenuW(menu, MF_SEPARATOR, 0, null());
        add(1, "刷新额度\tF5", false, !busy);
        line();
        add(2, "固定在桌面", pinned, true);
        add(3, "桌面面板保持在最前", in_front, pinned);
        add(4, "开机自动启动", system::starts_with_windows().is_some(), true);
        if !claude_connected(&claude_settings()) {
            add(5, "接上 Claude Code 状态栏", false, true);
        }
        line();
        add(6, "Codex 重置公告", false, true);
        add(7, "Claude 和 Antigravity 重置公告", false, true);
        line();
        add(8, "退出 QuotaGlass", false, true);

        let mut at = POINT::default();
        GetCursorPos(&mut at);
        // Without this the menu would not close when something else is clicked.
        SetForegroundWindow(owner);
        let chosen = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, at.x, at.y, 0, owner, null());
        DestroyMenu(menu);
        if chosen > 0 {
            with_app(|app| app.command(chosen as u32));
        }
    }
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
            if app.popup.as_ref().is_some_and(|p| p.window != unsafe { GetForegroundWindow() }) {
                app.close_popup();
            }
        })
        .map(|_| After::Nothing),
        WM_ACTIVATE if !main && wparam & 0xFFFF == WA_INACTIVE as usize => {
            unsafe { PostMessageW(MAIN.load(Relaxed), LOST_FOCUS, 0, 0) };
            None
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => with_app(|app| app.click(window, point(lparam))),
        WM_LBUTTONUP | WM_CAPTURECHANGED => with_app(|app| app.drop_panel()).map(|_| After::Nothing),
        WM_MOUSEMOVE => with_app(|app| app.pointer(window, point(lparam))).map(|_| After::Nothing),
        WM_MOUSELEAVE => with_app(|app| app.hover(window, None)).map(|_| After::Nothing),
        WM_RBUTTONUP if !main => with_app(|app| if app.panel(window).is_some() { After::Menu(window) } else { After::Nothing }),
        WM_KEYDOWN => with_app(|app| app.key(window, wparam as VIRTUAL_KEY)),
        WM_MOUSEACTIVATE if unsafe { GetWindowLongW(window, GWL_EXSTYLE) } as u32 & WS_EX_NOACTIVATE != 0 => {
            return MA_NOACTIVATE as LRESULT;
        }
        WM_SETTINGCHANGE | WM_DISPLAYCHANGE if main => with_app(|app| {
            app.reload();
            if let Some(p) = &mut app.pinned {
                p.forget_backdrop();
            }
            app.redraw();
        })
        .map(|_| After::Nothing),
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
            with_app(|app| app.update_icon(NIM_ADD)).map(|_| After::Nothing)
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
        if GetLastError() == ERROR_ALREADY_EXISTS && !still {
            let other = FindWindowW(CLASS, TITLE);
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
            app.update_icon(NIM_ADD);
            if app.settings.pinned.is_some() {
                app.pin(true);
            }
            app.refresh();
            app.announce();
            if app.still() {
                let provider = app.state.as_ref().and_then(|s| s.provider.clone());
                app.open_popup(provider.as_deref());
            } else if !app.settings.opened {
                app.settings.opened = true;
                app.save();
                app.open_popup(None);
            }
            // Windows may shift this by half a minute to wake up for several things at once.
            SetCoalescableTimer(main, REFRESH, EVERY, None, 30_000);
        });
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
fn listen() {
    unsafe {
        loop {
            let child = with_app(|app| app.refresh.as_ref().map(|(c, _)| c.as_raw_handle() as HANDLE)).flatten();
            let handles = [child.unwrap_or(null_mut())];
            let count = child.is_some() as u32;
            let woke = MsgWaitForMultipleObjectsEx(count, handles.as_ptr(), INFINITE, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            if count == 1 && woke == WAIT_OBJECT_0 {
                with_app(|app| app.refreshed());
            }
            let mut message = MSG::default();
            while PeekMessageW(&mut message, null_mut(), 0, 0, PM_REMOVE) != 0 {
                if message.message == WM_QUIT {
                    return;
                }
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    }
}
