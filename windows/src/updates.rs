//! Read the public GitHub release, verify its asset, and replace the app after it exits.

use crate::sources::data_dir;
use crate::system::{fetch, fetch_release_asset, wide};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use windows_sys::Win32::Foundation::{CloseHandle, HWND, WAIT_OBJECT_0};
use windows_sys::Win32::System::Threading::{OpenProcess, WaitForSingleObject};
use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, PostMessageW, IDYES, MB_OK, MB_YESNO, WM_CLOSE};

pub const NOTES: &str = "https://github.com/Jay1023CN/QuotaGlass/releases/latest";
const ASSET: &str = "QuotaGlass-Windows-x64.exe";
const REPOSITORY: &str = "Jay1023CN/QuotaGlass";
static CHECKING: AtomicBool = AtomicBool::new(false);

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    body: Option<String>,
    assets: Vec<Asset>,
    draft: bool,
    prerelease: bool,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    digest: Option<String>,
}

fn version(value: &str) -> Option<[u32; 3]> {
    let value = value.strip_prefix("windows-").unwrap_or(value);
    let mut parts = value.strip_prefix('v').unwrap_or(value).split('.');
    let numbers = [parts.next()?.parse().ok()?, parts.next()?.parse().ok()?, parts.next()?.parse().ok()?];
    parts.next().is_none().then_some(numbers)
}

fn dialog(owner: HWND, title: &str, body: &str, kind: u32) -> i32 {
    unsafe { MessageBoxW(owner, wide(body).as_ptr(), wide(title).as_ptr(), kind) }
}

fn staged() -> PathBuf {
    data_dir().join("updates").join("QuotaGlass.exe")
}

pub fn check(owner: HWND, manual: bool, automatic: bool) {
    if CHECKING.swap(true, Ordering::Relaxed) { return; }
    let owner = owner as usize;
    std::thread::spawn(move || {
        let owner = owner as HWND;
        let result = run(owner, manual, automatic);
        CHECKING.store(false, Ordering::Relaxed);
        if let Err(problem) = result {
            if manual || automatic { dialog(owner, "QuotaGlass 更新", problem, MB_OK); }
        }
    });
}

fn run(owner: HWND, manual: bool, automatic: bool) -> Result<(), &'static str> {
    let data = fetch("api.github.com", &format!("/repos/{REPOSITORY}/releases?per_page=12"))
        .ok_or("无法读取 GitHub Releases，请检查网络连接。")?;
    let releases: Vec<Release> = serde_json::from_slice(&data).map_err(|_| "无法读取更新日志。")?;
    let latest = releases.into_iter().filter(|release| !release.prerelease && !release.draft
        && release.assets.iter().any(|asset| asset.name == ASSET && asset.digest.is_some()))
        .filter_map(|release| Some((version(&release.tag_name)?, release)))
        .max_by_key(|(version, _)| *version);
    let Some((_, release)) = latest.filter(|(latest, _)| *latest > version(env!("CARGO_PKG_VERSION")).unwrap()) else {
        if manual { dialog(owner, "QuotaGlass 更新", "没有可用的更新。", MB_OK); }
        return Ok(());
    };
    if !automatic {
        let notes: String = release.body.as_deref().unwrap_or("").chars().take(380).collect();
        let question = format!("QuotaGlass {} 可以更新。下载并安装吗？\n\n{notes}", release.tag_name);
        if dialog(owner, "QuotaGlass 更新", &question, MB_YESNO) != IDYES { return Ok(()); }
    }
    let digest = release.assets.iter().find(|asset| asset.name == ASSET).and_then(|asset| asset.digest.as_deref())
        .ok_or("这次发布没有可校验的 Windows 安装包。")?;
    let data = fetch_release_asset("github.com", &format!("/{REPOSITORY}/releases/download/{}/{ASSET}", release.tag_name))
        .ok_or("无法下载 Windows 更新。")?;
    if digest.to_ascii_lowercase() != format!("sha256:{:x}", Sha256::digest(&data)) {
        return Err("安装包的 SHA-256 和 GitHub Release 不一致。");
    }
    let file = staged();
    fs::create_dir_all(file.parent().unwrap()).map_err(|_| "无法建立更新目录。")?;
    fs::write(&file, data).map_err(|_| "无法保存 Windows 更新。")?;
    let installed = std::env::current_exe().map_err(|_| "无法找到现有的 QuotaGlass。")?;
    Command::new(file).arg("--apply-update").arg(std::process::id().to_string()).arg(installed)
        .spawn().map_err(|_| "无法启动更新程序。")?;
    unsafe { PostMessageW(owner, WM_CLOSE, 0, 0); }
    Ok(())
}

pub fn install(pid: u32, destination: &Path) -> std::io::Result<()> {
    let file = std::env::current_exe()?;
    if fs::canonicalize(&file)? != fs::canonicalize(staged())? {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "Unknown update file"));
    }
    // SYNCHRONIZE grants waiting for the running app to exit.
    let process = unsafe { OpenProcess(0x0010_0000, 0, pid) };
    if !process.is_null() {
        let result = unsafe { WaitForSingleObject(process, 15_000) };
        unsafe { CloseHandle(process); }
        if result != WAIT_OBJECT_0 { return Err(std::io::Error::other("QuotaGlass did not exit")); }
    }
    let next = destination.with_extension("update.exe");
    let previous = destination.with_extension("previous.exe");
    fs::copy(&file, &next)?;
    if previous.exists() { fs::remove_file(&previous)?; }
    fs::rename(destination, &previous)?;
    if let Err(error) = fs::rename(&next, destination) {
        let _ = fs::rename(&previous, destination);
        return Err(error);
    }
    if let Err(error) = Command::new(destination).spawn() {
        let _ = fs::remove_file(destination);
        let _ = fs::rename(&previous, destination);
        return Err(error);
    }
    let _ = fs::remove_file(previous);
    Ok(())
}

pub fn show_install_error(error: &std::io::Error) {
    dialog(std::ptr::null_mut(), "QuotaGlass 安装更新失败", &error.to_string(), MB_OK);
}
