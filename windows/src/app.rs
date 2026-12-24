//! The tray icon, the panels it opens, and what happens when.

use crate::festival::{self, Festival};
use crate::capsule::Capsule;
use crate::paint::{tray, Hit, CAPSULE};
use crate::layout::{Arrangement, DesktopSize, Layout, LAYOUTS};
use crate::panel::{widest, Content, Panel, MINUTES};
use crate::refresh::{demo, state_file, State};
use crate::sources::{self, claude_connected, claude_settings, connect_claude, data_dir, read_json, write_json, Connected};
use crate::system::{self, wide, Screen};
use crate::view::{event_line, reasons_to_cheer, shown, summary, Reading};
use crate::when::{self, local, HOUR, MINUTE};
use crate::{updater, update_catalog};
use crate::updater::{Check, Download};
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
const UPDATE_SOON: usize = 14;
const UPDATE_CHECK: usize = 15;
const UPDATE_INTERVAL: u32 = 6 * 60 * 60_000;

const EVERY: u32 = 5 * 60_000;
const CAPSULE_TIME: u32 = 6_500;

static MAIN: AtomicPtr<core::ffi::c_void> = AtomicPtr::new(null_mut());
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Settings {
    last_event: f64,
    /// The last reset of each provider that was celebrated.
    cheered: HashMap<String, f64>,
    /// The last year whose end was counted down.
    counted_down: i64,
    opened: bool,
    pinned: Option<(i32, i32)>,
    desktop_size: Option<DesktopSize>,
    pinned_right: Option<bool>,
    in_front: bool,
    look: RefCell<Arrangement>,
    /// Also show providers that were never connected.
    show_all: bool,
    /// Seasonal animation is enabled unless the user explicitly disables it.
    disable_festive: bool,
    disable_update_checks: bool,
    skipped_update: Option<String>,
    deferred_update: Option<String>,
    prompted_update: Option<String>,
    last_update_check: f64,
}

struct Note {
    provider: String,
    text: String,
}

#[derive(Default)]
pub struct Options {
    pub demo: bool,
    pub state: Option<PathBuf>,
    /// Pretend it is this moment, to look at a festival.
    pub date: Option<f64>,
    pub layout: Option<Layout>,
    pub festive_preview: bool,
    pub updated_from_stage: Option<PathBuf>,
}

enum UpdateKind { Check(bool), Download(PathBuf, bool) }
struct UpdateJob { child: Child, kind: UpdateKind }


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
    /// What each ring showed last.
    seen: RefCell<HashMap<String, f64>>,
    popup: Option<Panel>,
    popup_closed: Option<Instant>,
    pinned: Option<Panel>,
    dragging: Option<POINT>,
    /// Escape just ended a drag. Until it comes up again it must not also close the panel.
    escaped: bool,
    capsule: Option<Capsule>,
    waiting: Vec<Note>,
    icon: HICON,
    update_job: Option<UpdateJob>,
    available_update: Option<update_catalog::Candidate>,
    staged_update: Option<PathBuf>,
    update_error: Option<String>,
    pending_update_prompt: Option<bool>,
    update_prompt_active: bool,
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
            asked: $app.asked && $app.refresh.is_some(),
            seen: &$app.seen,
            look: &$app.settings.look,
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

fn current_readings(state: Option<&State>, show_all: bool) -> Vec<Reading> {
    let all = crate::view::readings(state, when::now());
    if show_all { all } else { shown(all) }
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
        let staged = if still { None } else { updater::staged_release() };
        let (available_update, staged_update) = staged.map_or((None,None), |(release,path)| (Some(release),Some(path)));
        Self {
            main,
            settings: if still { sample_settings(options.layout, options.festive_preview) } else { read_json(&settings_file()).unwrap_or_default() },
            readings: Vec::new(),
            failure: state.as_ref().and_then(|s: &State| s.failure.clone()),
            state,
            options,
            refresh: None,
            asked: false,
            seen: RefCell::default(),
            popup: None,
            popup_closed: None,
            pinned: None,
            dragging: None,
            escaped: false,
            capsule: None,
            waiting: Vec::new(),
            icon: null_mut(),
            update_job: None,
            available_update,
            staged_update,
            update_error: None,
            pending_update_prompt: None,
            update_prompt_active: false,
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

    // ---- Software updates (independent from AI quota refresh) ----

    fn check_update(&mut self, manual: bool) {
        if self.still() || self.update_prompt_active { return; }
        if let Some(job) = &mut self.update_job {
            if manual {
                if let UpdateKind::Check(ref mut asked) = job.kind { *asked = true; }
                self.tell("更新检查或下载正在进行");
            }
            return;
        }
        if !manual {
            // Do not make live network calls from demo or test data directories.
            if self.settings.disable_update_checks || std::env::var_os("QUOTAGLASS_DATA_DIR").is_some() { return; }
            let now = when::now();
            let last = self.settings.last_update_check;
            if last <= now && now-last < 6.0*HOUR { return; }
        }
        self.settings.last_update_check = when::now();
        self.save();
        match updater::start_check() {
            Ok(child) => self.update_job = Some(UpdateJob { child, kind: UpdateKind::Check(manual) }),
            Err(_) => { self.update_error = Some("无法启动更新检查".into()); if manual { self.tell("无法启动更新检查"); } }
        }
    }

    fn automatic_offer(&self, candidate: &update_catalog::Candidate) -> bool {
        update_catalog::automatic_offer(candidate, !self.settings.disable_update_checks,
            self.settings.skipped_update.as_deref(), self.settings.deferred_update.as_deref(),
            self.settings.prompted_update.as_deref())
    }

    fn start_download(&mut self, candidate: &update_catalog::Candidate, manual: bool) {
        if self.update_job.is_some() { return; }
        match updater::create_download(candidate) {
            Ok((child,stage)) => {
                self.update_job=Some(UpdateJob { child,kind:UpdateKind::Download(stage,manual) });
                if manual { self.tell("正在下载并校验新版，右键可取消"); }
            }
            Err(e) => {
                self.update_error=Some(e.to_string());
                if manual { self.tell(&format!("无法下载：{e}")); }
            }
        }
    }

    fn update_finished(&mut self) {
        let Some(UpdateJob { mut child, kind }) = self.update_job.take() else { return };
        let ok = child.wait().is_ok_and(|s|s.success());
        match kind {
            UpdateKind::Check(manual) => {
                let result = updater::read_check().filter(|_|ok).unwrap_or(Check::Error("更新检查异常".into()));
                match result {
                    Check::Update(candidate) => {
                        let tag = candidate.tag.clone();
                        let same_staged = self.available_update.as_ref() == Some(&candidate);
                        if !same_staged {
                            self.pending_update_prompt=None;
                            if let Some(stage) = self.staged_update.take() { updater::cleanup(&stage); }
                        }
                        self.update_error = None;
                        if !manual && self.settings.skipped_update.as_deref() == Some(tag.as_str()) {
                            self.available_update = None;
                            return;
                        }
                        let auto=self.automatic_offer(&candidate);
                        self.available_update = Some(candidate.clone());
                        if auto {
                            if self.staged_update.is_some() { self.pending_update_prompt=Some(false); }
                            else { self.start_download(&candidate,false); }
                        } else if manual {
                            self.tell(&format!("发现新版 {}，右键选择立即更新",tag.trim_start_matches("windows-")));
                        }
                    }
                    Check::Current => {
                        if let Some(stage) = self.staged_update.take() { updater::cleanup(&stage); }
                        self.available_update = None; self.update_error = None; self.pending_update_prompt=None;
                        if manual { self.tell("当前已是 Windows 最新稳定版"); }
                    },
                    Check::Error(message) => {
                        self.update_error = Some(message.clone());
                        if manual { self.tell(&message); }
                    }
                }
            }
            UpdateKind::Download(stage,manual) => {
                match updater::read_download(&stage).filter(|_|ok) {
                    Some(Download::Verified) => {
                        self.staged_update = Some(stage);
                        self.update_error = None;
                        // No executable is started here. The dialog is deferred to the outer
                        // message loop and only after every held drag has been released.
                        self.pending_update_prompt=Some(manual);
                    }
                    result => {
                        let message = match result { Some(Download::Error(e)) => e, _ => "下载未完成，当前程序未改动".into() };
                        updater::cleanup(&stage);
                        self.update_error = Some(message.clone());
                        if manual { self.tell(&message); }
                    }
                }
            }
        }
    }

    fn cancel_update(&mut self, notify: bool) {
        if let Some(UpdateJob { mut child, kind }) = self.update_job.take() {
            let _=child.kill(); let _=child.wait();
            match kind {
                UpdateKind::Check(_) => { let _=updater::read_check(); }
                UpdateKind::Download(stage,_) => {
                    updater::cleanup(&stage);
                    if notify {
                        self.settings.deferred_update=self.available_update.as_ref().map(update_catalog::identity);
                        self.save();
                    }
                }
            }
            if notify { self.tell("已取消，现有程序未改动，可稍后立即更新"); }
        }
    }

    /// Explicit menu gesture begins the in-app update. Download and verification
    /// happen before a single install consent, never before the user can see it.
    fn request_update(&mut self) {
        let Some(candidate) = self.available_update.clone() else { self.check_update(true); return; };
        if self.update_job.is_some() || self.update_prompt_active { return; }
        self.settings.skipped_update=None;
        self.settings.deferred_update=None;
        self.save();
        if self.staged_update.is_some() { self.pending_update_prompt=Some(true); }
        else { self.start_download(&candidate,true); }
    }

    fn take_update_prompt(&mut self) -> Option<update_catalog::Candidate> {
        let manual=self.pending_update_prompt?;
        if self.update_prompt_active || self.dragging.is_some() || [&self.popup,&self.pinned].into_iter().flatten().any(Panel::is_held) { return None; }
        let Some(candidate)=self.available_update.clone() else { self.pending_update_prompt=None; return None };
        if self.staged_update.is_none() || (!manual && !self.automatic_offer(&candidate)) {
            self.pending_update_prompt=None;return None;
        }
        self.pending_update_prompt=None;
        self.update_prompt_active=true;
        // Persist before showing the window: close, reject and restart all count as
        // already offered. A manual menu gesture can still reopen the prompt.
        self.settings.prompted_update=Some(update_catalog::identity(&candidate));
        self.save();
        Some(candidate)
    }

    fn finish_update_prompt(&mut self, candidate: &update_catalog::Candidate, yes: bool) {
        self.update_prompt_active=false;
        if !yes || self.available_update.as_ref()!=Some(candidate) { return; }
        let Some(stage)=self.staged_update.as_ref() else { return };
        // This is the sole production call site of start_install, after affirmative
        // explicit consent; digest or HTTPS alone are not publisher signatures.
        match updater::start_install(stage) {
            Ok(())=> { self.save(); unsafe { PostQuitMessage(0); } }
            Err(e)=>self.tell(&format!("无法安装：{e}")),
        }
    }

    fn skip_update(&mut self) {
        if let Some(candidate)=self.available_update.as_ref() {
            self.settings.skipped_update=Some(candidate.tag.clone());
            if let Some(stage)=self.staged_update.take() { updater::cleanup(&stage); }
            self.available_update=None;
            self.pending_update_prompt=None;
            self.save(); self.tell("已忽略此版本，下个新版仍会提醒");
        }
    }

    // ---- Refresh ----

    fn refresh(&mut self, asked: bool) {
        if self.still() || self.refresh.is_some() {
            return;
        }
        // A short process of its own does the reading, so its memory goes back to Windows each time.
        let started = std::env::current_exe().and_then(|me| Command::new(me).arg("--refresh").creation_flags(0x0800_0000).spawn());
        match started {
            Ok(child) => (self.refresh, self.asked) = (Some((child, Instant::now())), asked),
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
            self.refresh(false);
        }
    }

    fn reload(&mut self) {
        self.readings = current_readings(self.state.as_ref(), self.settings.show_all);
        if ![&self.popup, &self.pinned].into_iter().flatten().any(Panel::is_held) {
            self.settings.look.borrow_mut().follow(|p| self.left(p));
        }
        self.update_icon(NIM_MODIFY);
        if let Some(p) = &mut self.pinned {
            p.fit_on(&system::screen_at(POINT { x: p.left, y: p.edge }), &content!(self));
        }
        for panel in [&mut self.popup, &mut self.pinned].into_iter().flatten() {
            panel.notice(&content!(self));
        }
        self.cheer();
        self.redraw();
    }

    fn is_moving(&self) -> bool {
        [&self.popup, &self.pinned].into_iter().flatten().any(Panel::is_moving) || self.capsule.as_ref().is_some_and(Capsule::is_moving)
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
        if is_new {
            self.save();
        }
        if self.capsule.as_mut().is_some_and(|c| c.is_moving() && !c.step()) {
            self.capsule = None;
            self.show_capsule();
        }
    }

    fn redraw(&mut self) {
        for panel in [&mut self.popup, &mut self.pinned].into_iter().flatten() {
            panel.draw(&content!(self));
        }
    }

    // ---- Tray icon ----

    fn update_icon(&mut self, action: NOTIFY_ICON_MESSAGE) -> bool {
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
            let added = Shell_NotifyIconW(action, &data) != 0;
            if action == NIM_ADD {
                data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
                Shell_NotifyIconW(NIM_SETVERSION, &data);
            }
            DestroyIcon(std::mem::replace(&mut self.icon, icon));
            added
        }
    }

    fn lowest(&self) -> Option<f64> {
        self.readings.iter().filter_map(|r| r.headline).min_by(f64::total_cmp)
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
        self.escaped = false;
        self.capsule = None;
        self.popup = None;
        system::wait_for_screen();
        self.readings = current_readings(self.state.as_ref(), self.settings.show_all);

        let (left, edge, grows_up, screen) = self.place(widest(self.readings.len()));
        let window = create_window(WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST, w!("QuotaGlass"));
        let mut panel = Panel::new(window, false, &screen, DesktopSize::Standard, &content!(self));
        (panel.left, panel.edge, panel.grows_up) = (left, edge, grows_up);
        panel.lean(&screen);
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
        if self.settings.disable_festive { return None; }
        let all_full = self.readings.iter().all(|r| r.headline.is_some_and(|h| h >= 99.5));
        festival::on(local(self.today()), all_full)
    }

    /// In the year's last hour, the first opening counts the seconds for a minute.
    fn count_down_year(&mut self, panel: &mut Panel) {
        if self.settings.disable_festive { return; }
        let Some(year) = festival::ending_year(local(self.today())).filter(|y| self.settings.counted_down != *y) else { return };
        self.settings.counted_down = year;
        self.save();
        panel.show_clock(60);
    }

    fn pin(&mut self, on: bool) {
        self.pinned = None;
        if !on {
            self.settings.pinned = None;
            self.settings.pinned_right = None;
            return self.save();
        }
        let screen = match self.settings.pinned {
            Some((x, y)) => system::screen_at(POINT { x, y }),
            None => system::screen_at(POINT { x: 0, y: 0 }),
        };
        let (x, y) = self.settings.pinned.unwrap_or((screen.work.left + 24, screen.work.top + 24));
        let window = create_window(WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, w!("QuotaGlass"));
        let size = self.settings.desktop_size.unwrap_or_default();
        // Old settings stored a standard-size max-width origin. Restore its visible
        // edge in standard density once, then migrate to the compact default.
        let legacy = self.settings.desktop_size.is_none() && self.settings.pinned.is_some();
        let initial = if legacy { DesktopSize::Standard } else { size };
        let mut panel = Panel::new(window, true, &screen, initial, &content!(self));
        (panel.left, panel.edge) = (x, y);
        if let Some(right) = self.settings.pinned_right { panel.restore_anchor(right); }
        else if legacy {
            let middle = x + (widest(self.readings.len()) * screen.scale / 2.0) as i32;
            panel.restore_anchor(middle > (screen.work.left + screen.work.right) / 2);
        }
        panel.wear(self.festival());
        panel.set_desktop_size(size, &screen, &content!(self));
        self.settings.desktop_size = Some(size);
        self.settings.pinned_right = Some(panel.right_anchored());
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

    fn change_desktop_size(&mut self, size: DesktopSize) {
        if self.dragging.is_some() || self.pinned.as_ref().is_some_and(Panel::is_held) { return; }
        self.settings.desktop_size = Some(size);
        if let Some(p) = &mut self.pinned {
            let screen = system::screen_at(POINT{x:p.left,y:p.edge});
            p.set_desktop_size(size, &screen, &content!(self));
            self.settings.pinned = Some((p.left,p.edge));
            self.settings.pinned_right = Some(p.right_anchored());
            p.settle(&content!(self));
            p.draw(&content!(self));
        }
        self.save();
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
        for e in news.iter().filter(|e| e.at > oldest) {
            let text = event_line(e, now);
            if self.waiting.iter().all(|n| n.text != text) {
                self.waiting.push(Note { provider: e.provider.clone(), text });
            }
        }
        self.show_capsule();
    }

    /// Celebrate each reset once, on a panel that is open now or on the next one to open.
    fn cheer(&mut self) {
        let (Some(panel), Some(state)) = (self.popup.as_mut().or(self.pinned.as_mut()), &self.state) else { return };
        for e in reasons_to_cheer(&state.events, |provider| self.settings.cheered.get(provider).copied().unwrap_or(0.0)) {
            // Some of it may be used again by now.
            if state.providers.iter().any(|p| p.id == e.provider && p.windows.iter().any(|w|
                w.duration_minutes == e.duration_minutes && w.remaining >= 95.0 && w.reset_at > when::now())) {
                panel.cheer(&e.provider, e.at);
            }
        }
    }

    fn tell(&mut self, text: &str) {
        self.capsule = None;
        self.waiting.insert(0, Note { provider: "claude".into(), text: text.into() });
        self.show_capsule();
    }

    fn show_capsule(&mut self) {
        if self.capsule.is_some() || self.waiting.is_empty() {
            return;
        }
        let is_dragging = [&self.popup, &self.pinned].into_iter().flatten().any(Panel::is_dragging);
        if is_dragging || (system::is_busy() && self.popup.is_none()) {
            unsafe { SetTimer(self.main, CAPSULE_WAITS, if is_dragging { 500 } else { 60_000 }, None) };
            return;
        }
        let note = self.waiting.remove(0);
        let (left, mut edge, up, screen) = self.place(CAPSULE);
        let pixels = |points: f64| (points * screen.scale).round() as i32;
        if let Some(p) = &self.popup {
            // Clear of the open panel, on the side it grows toward.
            edge = if up { p.glass_top() - pixels(8.0) } else { p.glass_bottom() + pixels(8.0) };
        }
        let top = if up { edge - pixels(CAPSULE) } else { edge };
        let window = create_window(WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE, wide(&note.text).as_ptr());
        self.capsule = Some(Capsule::new(window, (note.provider, note.text), self.lowest(), (left, top), &screen));
        unsafe {
            ShowWindow(window, SW_SHOWNOACTIVATE);
            SetTimer(self.main, CAPSULE_ENDS, CAPSULE_TIME, None);
        }
    }

    // ---- Messages ----

    fn timer(&mut self, window: HWND, id: usize) {
        match id {
            REFRESH => self.on_clock(),
            UPDATE_SOON => { unsafe { KillTimer(self.main, UPDATE_SOON) }; self.check_update(false); }
            UPDATE_CHECK => self.check_update(false),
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
            CAPSULE_WAITS => {
                unsafe { KillTimer(self.main, CAPSULE_WAITS) };
                self.show_capsule();
            }
            MINUTES => {
                self.readings = current_readings(self.state.as_ref(), self.settings.show_all);
                let festival = self.festival();
                if let Some(p) = self.panel(window) {
                    p.wear(festival);
                }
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
        if self.capsule.as_ref().is_some_and(|b| b.window == window) {
            let provider = self.capsule.take().map(|mut b| std::mem::take(&mut b.provider));
            self.open_popup(provider.as_deref());
            return After::Nothing;
        }
        match self.hit(window, at) {
            Hit::Dial(i) => {
                let alt = unsafe { GetKeyState(VK_MENU as i32) } < 0;
                if alt {
                    self.press(window, i, true);
                } else {
                    self.hold(window, |p, at, content| p.grab(i, at, content));
                }
            }
            Hit::Edge => self.hold(window, |p, at, _| p.pull(at)),
            Hit::Dot(layout) => self.lay_out(layout),
            Hit::More => return After::Menu(window),
            Hit::Glass if self.pinned.as_ref().is_some_and(|p| p.window == window) => {
                unsafe { SetCapture(window) };
                self.dragging = Some(at);
            }
            _ => {}
        }
        After::Nothing
    }

    /// Something is held until the button comes up, wherever that is.
    fn hold(&mut self, window: HWND, take: impl FnOnce(&mut Panel, POINT, &Content)) {
        let content = content!(self);
        let Some(p) = [&mut self.popup, &mut self.pinned].into_iter().flatten().find(|p| p.window == window) else { return };
        let mut at = POINT::default();
        self.escaped = false;
        unsafe {
            GetCursorPos(&mut at);
            // Forget an Escape from before.
            GetAsyncKeyState(VK_ESCAPE as i32);
            SetCapture(window);
        }
        take(p, at, &content);
    }

    fn let_go(&mut self) {
        self.drop_panel();
        let content = content!(self);
        let Some(p) = [&mut self.popup, &mut self.pinned].into_iter().flatten().find(|p| p.is_held()) else { return };
        if let Some(clicked) = p.release(&content) {
            p.toggle(clicked, &content);
        }
        unsafe { ReleaseCapture() };
        self.laid_out();
    }

    /// Give up what is being dragged. Returns whether there was anything.
    fn cancel(&mut self) -> bool {
        let content = content!(self);
        let Some(p) = [&mut self.popup, &mut self.pinned].into_iter().flatten().find(|p| p.is_held()) else { return false };
        p.cancel(&content);
        self.escaped = true;
        unsafe { ReleaseCapture() };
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
        if let Some(p) = self.popup.iter_mut().chain(&mut self.pinned).find(|p| p.is_held()) {
            let mut at = POINT::default();
            unsafe { GetCursorPos(&mut at) };
            p.drag_to(at);
            // The other panel, if there is one, follows along.
            self.popup.iter_mut().chain(&mut self.pinned).for_each(Panel::move_on);
            return;
        }
        let hit = self.hit(window, at);
        let is_capsule = self.capsule.as_ref().is_some_and(|b| b.window == window);
        unsafe {
            let cursor = match hit {
                Hit::Edge => IDC_SIZENS,
                Hit::Dial(_) | Hit::Dot(_) | Hit::More => IDC_HAND,
                _ if is_capsule => IDC_HAND,
                _ => IDC_ARROW,
            };
            SetCursor(LoadCursorW(null_mut(), cursor));
            let mut leave = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: window, dwHoverTime: 0 };
            TrackMouseEvent(&mut leave);
        }
        self.hover(window, hit);
    }

    fn hover(&mut self, window: HWND, over: Hit) {
        if let Some(p) = self.panel(window) {
            p.hover(over);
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
            self.settings.pinned_right = Some(p.right_anchored());
        }
        self.save();
        self.redraw();
        self.look_behind_pinned();
    }

    fn key(&mut self, window: HWND, key: VIRTUAL_KEY) -> After {
        match key {
            VK_ESCAPE => {
                if !self.escaped && !self.cancel() {
                    self.close_popup();
                }
            }
            VK_F5 => self.refresh(true),
            VK_APPS => return After::Menu(window),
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

    fn command(&mut self, command: u32) {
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
                    Connected::Done | Connected::Already => self.tell("Claude Code 已接上，下次用过后显示额度"),
                    Connected::Occupied => self.tell("没有改动，Claude Code 已有自己的状态栏或关掉了钩子"),
                    Connected::Failed => self.tell("没接上，Claude Code 的设置文件读不了"),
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
            14 => {
                self.settings.disable_festive = !self.settings.disable_festive;
                self.save();
                let festival = self.festival();
                for panel in [&mut self.popup, &mut self.pinned].into_iter().flatten() {
                    panel.wear(festival);
                }
                self.redraw();
            }
            15 => self.check_update(true),
            16 => self.request_update(),
            17 => self.cancel_update(true),
            18 => self.skip_update(),
            19 => { self.settings.disable_update_checks = !self.settings.disable_update_checks; self.save(); if !self.settings.disable_update_checks { self.settings.last_update_check=0.0; self.check_update(false); } }
            21 => self.change_desktop_size(DesktopSize::Compact),
            22 => self.change_desktop_size(DesktopSize::Standard),
            20 => system::open_link("https://github.com/Jay1023CN/QuotaGlass/releases"),
            10..=12 => self.lay_out(LAYOUTS[command as usize - 10].0),
            _ => {}
        }
    }
}

fn sample_settings(layout: Option<Layout>, festive: bool) -> Settings {
    let settings = Settings { opened: true, disable_festive: !festive, ..Default::default() };
    settings.look.borrow_mut().choose(layout.unwrap_or_default(), |_| 0.0);
    settings
}

#[cfg(test)]
#[test]
fn settings_migration_keeps_explicit_motion_opt_out_and_disables_unverified_autoinstall() {
    let old: Settings = serde_json::from_str(r#"{"opened":true,"autoUpdate":true,"pinned":[300,60],"inFront":true}"#).unwrap();
    assert!(!old.disable_festive && !Settings::default().disable_festive);
    assert_eq!(old.desktop_size.unwrap_or_default(), DesktopSize::Compact);
    assert_eq!(old.pinned, Some((300,60)));
    assert!(old.in_front);
    let disabled: Settings = serde_json::from_str(r#"{"disableFestive":true,"disableUpdateChecks":true}"#).unwrap();
    assert!(disabled.disable_festive && disabled.disable_update_checks);
    assert!(!sample_settings(None, true).disable_festive);
    assert!(sample_settings(None, false).disable_festive);
    let restored: Settings=serde_json::from_str(r#"{"desktopSize":"standard","pinnedRight":true,"promptedUpdate":"windows-v0.5.4:hash"}"#).unwrap();
    assert_eq!(restored.desktop_size,Some(DesktopSize::Standard));
    assert_eq!(restored.pinned_right,Some(true));
    assert_eq!(restored.prompted_update.as_deref(),Some("windows-v0.5.4:hash"));
}

fn settings_file() -> PathBuf {
    data_dir().join("settings.json")
}

fn show_menu(owner: HWND) {
    let Some((busy, pinned, in_front, count, layout, show_all, festive, check_auto, update_busy, available, staged, update_enabled, desktop_size)) = with_app(|app| {
        let count = app.readings.len();
        (app.refresh.is_some() || app.still(), app.pinned.is_some(), app.settings.in_front, count, app.settings.look.borrow().layout(count), app.settings.show_all, !app.settings.disable_festive, !app.settings.disable_update_checks, app.update_job.is_some(), app.available_update.as_ref().map(|c|c.tag.clone()), app.staged_update.is_some(), !app.still(), app.settings.desktop_size.unwrap_or_default())
    }) else {
        return;
    };
    unsafe {
        let mut at = POINT::default();
        GetCursorPos(&mut at);
        let mut menu = crate::glass_menu::Menu::new(at);
        menu.add(1, "刷新额度\tF5", false, !busy);
        menu.line();
        for (i, (each, name)) in LAYOUTS.into_iter().enumerate() {
            menu.add(10 + i, name, each == layout, each != Layout::Hero || count > 1);
        }
        menu.line();
        menu.add(2, "固定在桌面", pinned, true);
        menu.add(3, "桌面面板保持在最前", in_front, pinned);
        menu.add(21, "桌面尺寸：紧凑", desktop_size == DesktopSize::Compact, true);
        menu.add(22, "桌面尺寸：标准", desktop_size == DesktopSize::Standard, true);
        menu.add(13, "显示未连接的", show_all, true);
        menu.add(14, "节日动效", festive, true);
        menu.add(4, "开机自动启动", system::starts_with_windows().is_some(), true);
        if !claude_connected(&claude_settings()) {
            menu.add(5, "接上 Claude Code 状态栏", false, true);
        }
        menu.line();
        menu.add(6, "Codex 重置公告", false, true);
        menu.add(7, "Claude 重置公告", false, true);
        menu.add(8, "Antigravity 重置公告", false, true);
        menu.line();
        menu.add(15, "检查软件更新", false, update_enabled && !update_busy);
        if let Some(tag)=available {
            menu.add(16, &format!("{} {}",if staged { "立即更新（已校验）" } else { "立即更新" },tag.trim_start_matches("windows-")),false,update_enabled && !update_busy);
            menu.add(18, "忽略此版本", false, update_enabled && !update_busy);
        }
        if update_busy { menu.add(17, "取消更新任务", false, true); }
        menu.add(19, "自动检查软件更新", check_auto, update_enabled);
        menu.add(20, "打开 GitHub 发布页", false, true);
        menu.line();
        menu.add(9, "退出 QuotaGlass", false, true);

        let chosen = menu.show(owner, at);
        if chosen > 0 {
            with_app(|app| app.command(chosen as u32));
        }
    }
}

fn point(lparam: LPARAM) -> POINT {
    POINT { x: lparam as i16 as i32, y: (lparam >> 16) as i16 as i32 }
}

unsafe extern "system" fn on_message(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if message==WM_MEASUREITEM && wparam==0 && crate::glass_menu::measure(lparam) {return 1;}
    if message==WM_DRAWITEM && wparam==0 && crate::glass_menu::draw(lparam) {return 1;}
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
        WM_LBUTTONUP => with_app(|app| app.let_go()).map(|_| After::Nothing),
        WM_CAPTURECHANGED => with_app(|app| {
            app.drop_panel();
            app.cancel();
        })
        .map(|_| After::Nothing),
        WM_MOUSEMOVE => with_app(|app| app.pointer(window, point(lparam))).map(|_| After::Nothing),
        WM_MOUSELEAVE => with_app(|app| app.hover(window, Hit::Outside)).map(|_| After::Nothing),
        WM_RBUTTONUP if !main => with_app(|app| if app.panel(window).is_some() { After::Menu(window) } else { After::Nothing }),
        WM_KEYDOWN => with_app(|app| app.key(window, wparam as VIRTUAL_KEY)),
        WM_KEYUP if wparam as VIRTUAL_KEY == VK_ESCAPE => with_app(|app| app.escaped = false).map(|_| After::Nothing),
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
        if !still { updater::cleanup_finished(); }
        with_app(|app| {
            app.readings = current_readings(app.state.as_ref(), app.settings.show_all);
            app.settings.look.borrow_mut().follow(|p| app.left(p));
            let tray_ready = app.update_icon(NIM_ADD);
            if app.settings.pinned.is_some() {
                app.pin(true);
            }
            if tray_ready && !app.still() && !main.is_null() {
                if let Some(stage) = &app.options.updated_from_stage { updater::signal_ready(stage); }
            }
            app.refresh(false);
            if app.still() {
                let provider = app.state.as_ref().and_then(|s| s.provider.clone());
                app.open_popup(provider.as_deref());
            } else if !app.settings.opened {
                app.settings.opened = true;
                app.save();
                app.open_popup(None);
            }
            app.announce();
            // Windows may shift this by half a minute to wake up for several things at once.
            SetCoalescableTimer(main, REFRESH, EVERY, None, 30_000);
            if !app.still() {
                if app.staged_update.is_some() && app.available_update.as_ref().is_some_and(|c|app.automatic_offer(c)) {
                    app.pending_update_prompt=Some(false);
                }
                SetCoalescableTimer(main, UPDATE_SOON, 15_000, None, 5_000);
                SetCoalescableTimer(main, UPDATE_CHECK, UPDATE_INTERVAL, None, 60_000);
            }
        });
        listen();
        with_app(|app| {
            app.cancel_update(false);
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

/// Show a single consent outside APP's borrow. Win32 can deliver messages while
/// the dialog is running, so the app stays responsive and has no active drag.
fn maybe_show_update_prompt() {
    let Some(candidate)=with_app(|app|app.take_update_prompt()).flatten() else { return };
    let title=format!("QuotaGlass {} | 安装更新",candidate.tag.trim_start_matches("windows-"));
    let prompt=format!("新版已自动下载，并通过官方 GitHub 摘要、独立校验文件及 x64 架构校验。尚未独立验证发布者签名。是否立即安装并重启？启动失败将恢复旧版。选择“否”或关闭可稍后手动更新。\n\n{}",
        if candidate.notes.is_empty() { "此版本没有发布说明" } else { &candidate.notes });
    let yes=unsafe {MessageBoxW(MAIN.load(Relaxed),wide(&prompt).as_ptr(),wide(&title).as_ptr(),MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2)==IDYES};
    with_app(|app|app.finish_update_prompt(&candidate,yes));
}

/// Wait for messages and for a running refresh to end, on one thread and without polling.
/// While something moves, go round once for every picture the screen shows.
fn listen() {
    unsafe {
        loop {
            let (refresh,update) = with_app(|app| (app.refresh.as_ref().map(|(c,_)|c.as_raw_handle() as HANDLE),app.update_job.as_ref().map(|job|job.child.as_raw_handle() as HANDLE))).unwrap_or((None,None));
            let mut handles: [HANDLE; 2] = [std::ptr::null_mut(); 2];
            let mut count = 0u32;
            for handle in [refresh, update].into_iter().flatten() { handles[count as usize] = handle; count += 1; }
            let moving = with_app(|app| app.is_moving()).unwrap_or(false);
            let wait = if moving { 0 } else { INFINITE };
            let woke = MsgWaitForMultipleObjectsEx(count, handles.as_ptr(), wait, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            if count > 0 && woke == WAIT_OBJECT_0 {
                if refresh.is_some() { with_app(|app|app.refreshed()); }
                else { with_app(|app|app.update_finished()); }
            } else if count == 2 && woke == WAIT_OBJECT_0 + 1 {
                with_app(|app|app.update_finished());
            }
            let mut message = MSG::default();
            while PeekMessageW(&mut message, null_mut(), 0, 0, PM_REMOVE) != 0 {
                if message.message == WM_QUIT {
                    return;
                }
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
            maybe_show_update_prompt();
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
