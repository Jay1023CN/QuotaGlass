//! Small pieces of Windows used around the panel.

use crate::paint::{Area, Backdrop, Canvas, BLEED, CELL, MARGIN};
use crate::text::Picture;
use std::ffi::c_void;
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use windows_sys::core::w;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::DwmFlush;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::Networking::WinHttp::*;
use windows_sys::Win32::Security::Cryptography::{BCryptHash, BCRYPT_ALG_HANDLE, BCRYPT_SHA1_ALG_HANDLE, BCRYPT_SHA256_ALG_HANDLE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
use windows_sys::Win32::System::JobObjects::*;
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::SystemInformation::GetTickCount;
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// GET over HTTPS without following redirects. Uses the proxy set in Windows, if any.
pub fn fetch(host: &str, path: &str) -> Option<Vec<u8>> {
    fetch_https(host, path, WINHTTP_OPTION_REDIRECT_POLICY_NEVER).map(|(body, _)| body)
}

/// The address a page leads to in the end.
pub fn address_of(host: &str, path: &str) -> Option<String> {
    fetch_https(host, path, WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP).map(|(_, address)| address)
}

pub fn fetch_release_asset(host: &str, path: &str) -> Option<Vec<u8>> {
    fetch_https(host, path, WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP).map(|(body, _)| body)
}

/// What came back, and the address it came from after all redirects.
fn fetch_https(host: &str, path: &str, redirect_policy: u32) -> Option<(Vec<u8>, String)> {
    struct Handle(*mut c_void);
    impl Drop for Handle {
        fn drop(&mut self) {
            unsafe { WinHttpCloseHandle(self.0) };
        }
    }
    let handle = |h: *mut c_void| (!h.is_null()).then_some(Handle(h));
    unsafe {
        let session = handle(WinHttpOpen(w!("QuotaGlass"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, null(), null(), 0))?;
        WinHttpSetTimeouts(session.0, 5000, 5000, 5000, 5000);
        let connection = handle(WinHttpConnect(session.0, wide(host).as_ptr(), INTERNET_DEFAULT_HTTPS_PORT, 0))?;
        let request = handle(WinHttpOpenRequest(
            connection.0, w!("GET"), wide(path).as_ptr(), null(), null(), null(), WINHTTP_FLAG_SECURE,
        ))?;
        WinHttpSetOption(request.0, WINHTTP_OPTION_REDIRECT_POLICY, (&raw const redirect_policy).cast(), 4);
        if WinHttpSendRequest(request.0, null(), 0, null(), 0, 0, 0) == 0 || WinHttpReceiveResponse(request.0, null_mut()) == 0 {
            return None;
        }
        let (mut status, mut size) = (0u32, 4u32);
        let query = WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER;
        WinHttpQueryHeaders(request.0, query, null(), (&raw mut status).cast(), &mut size, null_mut());
        if status != 200 {
            return None;
        }
        let mut address = [0u16; 1024];
        let mut length = size_of_val(&address) as u32;
        if WinHttpQueryOption(request.0, WINHTTP_OPTION_URL, address.as_mut_ptr().cast(), &mut length) == 0 {
            return None;
        }
        let address = String::from_utf16_lossy(address.split(|c| *c == 0).next().unwrap_or_default());
        let mut body = Vec::new();
        let mut chunk = [0u8; 8192];
        loop {
            let mut read = 0;
            if WinHttpReadData(request.0, chunk.as_mut_ptr().cast(), chunk.len() as u32, &mut read) == 0 {
                return None;
            }
            if read == 0 {
                return Some((body, address));
            }
            body.extend_from_slice(&chunk[..read as usize]);
            if body.len() > 4 << 20 {
                return None;
            }
        }
    }
}

/// The folder a running program was started from.
pub fn program_folder(name: &str) -> Option<PathBuf> {
    unsafe {
        let list = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if list == INVALID_HANDLE_VALUE {
            return None;
        }
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..std::mem::zeroed() };
        let mut found = None;
        let mut more = Process32FirstW(list, &mut entry);
        while more != 0 && found.is_none() {
            let length = entry.szExeFile.iter().position(|c| *c == 0).unwrap_or(0);
            if String::from_utf16_lossy(&entry.szExeFile[..length]).eq_ignore_ascii_case(name) {
                let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, entry.th32ProcessID);
                if !process.is_null() {
                    let mut path = [0u16; 1024];
                    let mut size = path.len() as u32;
                    if QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut size) != 0 {
                        let path = PathBuf::from(std::ffi::OsString::from_wide(&path[..size as usize]));
                        found = path.parent().map(Path::to_owned);
                    }
                    CloseHandle(process);
                }
            }
            more = Process32NextW(list, &mut entry);
        }
        CloseHandle(list);
        found
    }
}

/// Tie every tool this process starts to its own life, so none is left running after a refresh.
pub fn end_children_with_me() {
    unsafe {
        let job = CreateJobObjectW(null(), null());
        let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        SetInformationJobObject(
            job, JobObjectExtendedLimitInformation, (&raw const limits).cast(),
            size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        );
        // The handle stays open on purpose: closing it, at exit, is what ends the children.
        AssignProcessToJobObject(job, GetCurrentProcess());
        SetPriorityClass(GetCurrentProcess(), BELOW_NORMAL_PRIORITY_CLASS);
    }
}

fn hash<const N: usize>(kind: BCRYPT_ALG_HANDLE, data: &[u8]) -> Option<[u8; N]> {
    let mut hash = [0u8; N];
    let status = unsafe { BCryptHash(kind, null(), 0, data.as_ptr(), data.len() as u32, hash.as_mut_ptr(), N as u32) };
    (status == 0).then_some(hash)
}

/// SHA-256 as Windows works it out, in lower-case hexadecimal.
pub fn sha256(data: &[u8]) -> Option<String> {
    hash::<32>(BCRYPT_SHA256_ALG_HANDLE, data).map(|hash| hash.iter().map(|b| format!("{b:02x}")).collect())
}

pub fn sha1(data: &[u8]) -> Option<[u8; 20]> {
    hash(BCRYPT_SHA1_ALG_HANDLE, data)
}

// ---- Registry ----

const RUN: *const u16 = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const NAME: *const u16 = w!("QuotaGlass");

fn start_command(program: &Path) -> String {
    format!("\"{}\"", program.display())
}

pub fn starts_with_windows() -> Option<String> {
    let mut text = [0u16; 1024];
    let mut size = size_of_val(&text) as u32;
    let result = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, RUN, NAME, RRF_RT_REG_SZ, null_mut(), text.as_mut_ptr().cast(), &mut size)
    };
    let length = text.iter().position(|c| *c == 0).unwrap_or(0);
    (result == ERROR_SUCCESS).then(|| String::from_utf16_lossy(&text[..length]))
}

pub fn set_start_with_windows(program: Option<&Path>) {
    unsafe {
        match program {
            Some(program) => {
                let text = wide(&start_command(program));
                RegSetKeyValueW(HKEY_CURRENT_USER, RUN, NAME, REG_SZ, text.as_ptr().cast(), size_of_val(&text[..]) as u32);
            }
            None => {
                RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, NAME);
            }
        }
    }
}

/// Keep the start entry pointing here after the program was moved.
pub fn repair_start_entry(program: &Path) {
    if starts_with_windows().is_some_and(|c| c != start_command(program)) {
        set_start_with_windows(Some(program));
    }
}

pub fn light_taskbar() -> bool {
    let (mut value, mut size) = (0u32, 4u32);
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER, w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("SystemUsesLightTheme"), RRF_RT_REG_DWORD, null_mut(), (&raw mut value).cast(), &mut size,
        ) == ERROR_SUCCESS
            && value != 0
    }
}

// ---- Session ----

/// Whether this window is the desktop itself or a part of it.
pub fn is_desktop(window: HWND) -> bool {
    let mut name = [0u16; 32];
    let length = unsafe { GetClassNameW(GetAncestor(window, GA_ROOT), name.as_mut_ptr(), name.len() as i32) };
    ["Progman", "WorkerW"].contains(&String::from_utf16_lossy(&name[..length.max(0) as usize]).as_str())
}

pub fn idle_minutes() -> u32 {
    let mut info = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    unsafe { if GetLastInputInfo(&mut info) != 0 { GetTickCount().wrapping_sub(info.dwTime) / 60_000 } else { 0 } }
}

/// A full-screen game, film or presentation is in front; a bubble can wait.
pub fn is_busy() -> bool {
    let mut state = 0;
    let known = unsafe { SHQueryUserNotificationState(&mut state) } == 0;
    known && [QUNS_BUSY, QUNS_RUNNING_D3D_FULL_SCREEN, QUNS_PRESENTATION_MODE].contains(&state)
}

pub fn reduce_motion() -> bool {
    let mut animate = 1i32;
    unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut animate).cast(), 0) };
    animate == 0
}

pub fn open_link(url: &str) {
    unsafe { ShellExecuteW(null_mut(), w!("open"), wide(url).as_ptr(), null(), null(), SW_SHOWNORMAL) };
}

/// Dark menus, like the card they open on. There is no documented call for plain menus.
pub fn allow_dark_menus() {
    unsafe {
        let library = LoadLibraryW(w!("uxtheme.dll"));
        if let Some(set_mode) = GetProcAddress(library, 135 as *const u8) {
            let set_mode: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(set_mode);
            set_mode(2); // always dark
        }
    }
}

// ---- Screen ----

#[derive(Clone, Copy)]
pub struct Screen {
    pub full: RECT,
    /// Without the taskbar.
    pub work: RECT,
    pub scale: f64,
    pub device: [u16; 32],
}

impl Screen {
    pub fn name(&self) -> String {
        String::from_utf16_lossy(self.device.split(|c| *c == 0).next().unwrap_or_default())
    }
}

pub fn screen_at(point: POINT) -> Screen {
    unsafe {
        screen(MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST))
    }
}

/// The screen of this name, or the main one while that is not connected.
pub fn screen_named(name: &str) -> Screen {
    unsafe extern "system" fn add(monitor: HMONITOR, _: HDC, _: *mut RECT, all: LPARAM) -> i32 {
        (*(all as *mut Vec<HMONITOR>)).push(monitor);
        1
    }
    let mut all: Vec<HMONITOR> = Vec::new();
    unsafe { EnumDisplayMonitors(null_mut(), null(), Some(add), &raw mut all as LPARAM) };
    all.into_iter().map(screen).find(|s| s.name() == name).unwrap_or_else(|| screen_at(POINT { x: 0, y: 0 }))
}

fn screen(monitor: HMONITOR) -> Screen {
    unsafe {
        let mut found = MONITORINFOEXW::default();
        found.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        GetMonitorInfoW(monitor, (&raw mut found).cast());
        let info = found.monitorInfo;
        let (mut x, mut y) = (96, 96);
        GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut x, &mut y);
        Screen { full: info.rcMonitor, work: info.rcWork, scale: x.max(96) as f64 / 96.0, device: found.szDevice }
    }
}

/// A shrunken picture of the screen where a canvas will be, frosted. `left` and `top` are the canvas corner.
pub fn backdrop((left, top): (i32, i32), size: (f64, f64), scale: f64) -> Option<Backdrop> {
    let (width, rows) = Backdrop::size(size.0, size.1);
    let picture = Picture::new(width, rows)?;
    let pixels = |points: f64| (points * scale).round() as i32;
    unsafe {
        let screen = GetDC(null_mut());
        let memory = CreateCompatibleDC(screen);
        let old = SelectObject(memory, picture.bitmap);
        SetStretchBltMode(memory, HALFTONE);
        SetBrushOrgEx(memory, 0, 0, null_mut());
        let done = StretchBlt(
            memory, 0, 0, width as i32, rows as i32, screen, left - pixels(BLEED), top - pixels(BLEED),
            pixels(width as f64 * CELL), pixels(rows as f64 * CELL), SRCCOPY,
        );
        GdiFlush();
        SelectObject(memory, old);
        DeleteDC(memory);
        ReleaseDC(null_mut(), screen);
        (done != 0).then(|| Backdrop::new(width, rows, picture.pixels()))
    }
}

/// The same for a panel that is already on screen, leaving the panel itself out of the picture.
/// `None` when something covers it, or on versions of Windows that cannot leave a window out.
pub fn backdrop_behind(window: HWND, corner: (i32, i32), size: (f64, f64), scale: f64) -> Option<Backdrop> {
    let mut frame = RECT::default();
    unsafe {
        GetWindowRect(window, &mut frame);
        let inset = (MARGIN * scale) as i32 + 4;
        for i in 0..9 {
            let across = |from: i32, to: i32, step: i32| from + inset + (to - from - 2 * inset) * step / 2;
            let point = POINT { x: across(frame.left, frame.right, i % 3), y: across(frame.top, frame.bottom, i / 3) };
            if WindowFromPoint(point) != window {
                return None;
            }
        }
        if SetWindowDisplayAffinity(window, WDA_EXCLUDEFROMCAPTURE) == 0 {
            return None;
        }
        DwmFlush();
        let picture = backdrop(corner, size, scale);
        SetWindowDisplayAffinity(window, WDA_NONE);
        picture
    }
}

/// Wait until the screen shows what was drawn last. False when the desktop is not composed right now.
pub fn wait_for_screen() -> bool {
    unsafe { DwmFlush() == 0 }
}

/// Show a picture as the whole content of a layered window. `touched` is the part that changed since last time.
pub fn present(window: HWND, picture: &Picture, left: i32, top: i32, alpha: f64, touched: Option<Area>) {
    unsafe {
        let memory = CreateCompatibleDC(null_mut());
        let old = SelectObject(memory, picture.bitmap);
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: (alpha.clamp(0.0, 1.0) * 255.0) as u8,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let part = touched.unwrap_or(Area { left: 0, top: 0, right: 0, bottom: 0 });
        let dirty = RECT { left: part.left as i32, top: part.top as i32, right: part.right as i32, bottom: part.bottom as i32 };
        UpdateLayeredWindowIndirect(window, &UPDATELAYEREDWINDOWINFO {
            cbSize: size_of::<UPDATELAYEREDWINDOWINFO>() as u32,
            hdcDst: null_mut(),
            pptDst: &POINT { x: left, y: top },
            psize: &SIZE { cx: picture.width as i32, cy: picture.height as i32 },
            hdcSrc: memory,
            pptSrc: &POINT { x: 0, y: 0 },
            crKey: 0,
            pblend: &blend,
            dwFlags: ULW_ALPHA,
            prcDirty: &dirty,
        });
        SelectObject(memory, old);
        DeleteDC(memory);
    }
}

pub fn icon(canvas: &Canvas) -> HICON {
    let Some(mut picture) = Picture::new(canvas.width, canvas.height) else { return null_mut() };
    picture.pixels_mut().copy_from_slice(&canvas.pixels);
    unsafe {
        let empty = vec![0u8; canvas.width.div_ceil(16) * 2 * canvas.height];
        let mask = CreateBitmap(canvas.width as i32, canvas.height as i32, 1, 1, empty.as_ptr().cast());
        let icon = CreateIconIndirect(&ICONINFO { fIcon: 1, xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: picture.bitmap });
        DeleteObject(mask);
        icon
    }
}
