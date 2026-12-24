//! Short-lived Windows update workers. The tray keeps no network worker alive.
//! Anonymous native GitHub HTTPS first; optional authenticated CLI session is a fallback.
use crate::{sources, system, update_catalog::*};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::ffi::OsStr;
use std::fs;
use std::io::{self, Read};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows_sys::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
use windows_sys::Win32::System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};

const HIDDEN: u32 = 0x0800_0000;
const STAGE_PREFIX: &str = ".quotaglass-update-";
const REQUEST: &str = "request.json";
const READY: &str = "ready.json";
const PREVIOUS: &str = "previous.exe";
const HELPER: &str = "helper.exe";
const FINISHED: &str = "finished";
const RESULT: &str = "download.json";
const MAX_JSON: usize = 8 * 1024 * 1024;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Check {
    Update(Candidate),
    Current,
    Error(String),
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Download {
    Verified,
    Error(String),
}
#[derive(Clone, Serialize, Deserialize)]
struct Request {
    candidate: Candidate,
    target: String,
    original_digest: String,
}

fn other(message: &str) -> io::Error { io::Error::other(message.to_owned()) }
fn epoch_ms() -> u128 { SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() }
fn path_wide(path: &Path) -> Vec<u16> { path.as_os_str().encode_wide().chain([0]).collect() }

fn gh() -> Option<PathBuf> {
    // Use an explicitly resolved executable, not cmd.exe, a shell alias, or a file in the app directory.
    let mut choices = Vec::new();
    if let Some(p) = std::env::var_os("ProgramFiles") { choices.push(PathBuf::from(p).join("GitHub CLI/gh.exe")); }
    if let Some(p) = std::env::var_os("LOCALAPPDATA") {
        choices.push(PathBuf::from(p).join("Microsoft/WinGet/Links/gh.exe"));
        choices.push(PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default()).join("scoop/shims/gh.exe"));
    }
    if let Some(paths) = std::env::var_os("PATH") {
        choices.extend(std::env::split_paths(&paths).filter(|p| p.is_absolute()).map(|p| p.join("gh.exe")));
    }
    let own_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_owned));
    choices.into_iter().filter_map(|p| p.canonicalize().ok()).find(|p| p.is_file() && p.parent() != own_dir.as_deref())
}

fn gh_command() -> io::Result<Command> {
    let exe = gh().ok_or_else(|| other("GitHub 暂不可访问或仓库私有；可打开发布页手动更新"))?;
    let mut cmd = Command::new(exe);
    cmd.env("GH_HOST", "github.com").env("GH_PROMPT_DISABLED", "1")
        .env("GH_NO_UPDATE_NOTIFIER","1").env("GH_NO_EXTENSION_UPDATE_NOTIFIER","1")
        .env_remove("GH_DEBUG").env_remove("DEBUG").env_remove("GH_TOKEN").env_remove("GITHUB_TOKEN")
        .stdin(Stdio::null()).creation_flags(HIDDEN);
    Ok(cmd)
}

/// Bound both output and wall time. The worker owns a job object which kills children
/// when a tray cancellation or process exit terminates the worker.
fn invoke(args: &[&str], seconds: u64) -> io::Result<Vec<u8>> {
    let mut child = gh_command()?.args(args).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()
        .map_err(|_| other("无法启动 GitHub CLI"))?;
    let stdout = child.stdout.take().ok_or_else(|| other("无法读取更新信息"))?;
    let stderr = child.stderr.take().ok_or_else(|| other("无法读取更新信息"))?;
    let out = std::thread::spawn(move || {
        let mut v = Vec::new(); stdout.take(MAX_JSON as u64 + 1).read_to_end(&mut v).map(|_| v)
    });
    let err = std::thread::spawn(move || {
        // Never write or show gh stderr or auth diagnostic output; only classify it.
        let mut v = Vec::new(); stderr.take(64 * 1024).read_to_end(&mut v).map(|_| v)
    });
    let began = Instant::now();
    let status = loop {
        if let Some(s) = child.try_wait()? { break s; }
        if began.elapsed() > Duration::from_secs(seconds) {
            let _ = child.kill(); let _ = child.wait();
            return Err(other("GitHub 请求超时，请稍后重试"));
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    let bytes = out.join().map_err(|_| other("更新输出异常"))??;
    let stderr = err.join().map_err(|_| other("更新输出异常"))??;
    if bytes.len() > MAX_JSON { return Err(other("发布信息过大，已停止")); }
    if !status.success() {
        return Err(other(classify_gh_error(&stderr)));
    }
    Ok(bytes)
}

fn classify_gh_error(stderr: &[u8]) -> &'static str {
    let error = String::from_utf8_lossy(stderr).to_ascii_lowercase();
    if ["http 401","http 403","http 404","gh auth login","not logged"].iter().any(|s| error.contains(s)) {
        "GitHub 登录或私有仓库权限不可用；可打开发布页手动更新"
    } else {
        "GitHub 网络或请求失败，请稍后重试"
    }
}

fn api(path: &str) -> io::Result<Vec<u8>> {
    if let Some(data) = system::fetch_public_update(&format!("/{path}"), MAX_JSON, false) {
        return Ok(data);
    }
    // Private or rate-limited releases may use an already-authorized CLI, without
    // looking up a token or requiring any installed CLI for public releases.
    invoke(&["api","--hostname","github.com","--method","GET",path], 25)
}

fn request_page(page: u32) -> io::Result<Vec<Value>> {
    let path = format!("repos/{REPO}/releases?per_page=100&page={page}");
    let body = api(&path)?;
    serde_json::from_slice::<Vec<Value>>(&body).map_err(|_| other("发布信息格式异常，未执行更新"))
}

fn check() -> io::Result<Check> {
    let mut all = Vec::new();
    for page in 1..=10 {
        let releases = request_page(page)?;
        let end = releases.len() < 100;
        all.extend(releases);
        if end { return choose_checked(&all, env!("CARGO_PKG_VERSION")).map(|r| r.map_or(Check::Current, Check::Update)).map_err(other); }
    }
    Err(other("发布历史过长，请在发布页查看"))
}

pub fn check_file(pid: u32) -> PathBuf { sources::data_dir().join(format!("update-check-{pid}.json")) }

pub fn start_check() -> io::Result<Child> {
    let path = check_file(std::process::id());
    let _ = fs::remove_file(&path);
    Command::new(std::env::current_exe()?).args(["--update-check",&std::process::id().to_string()]).creation_flags(HIDDEN).spawn()
}

pub fn check_worker(pid: u32) -> io::Result<()> {
    system::end_children_with_me();
    let result = check().unwrap_or_else(|e| Check::Error(e.to_string()));
    sources::write_json(&check_file(pid), &result)
}

pub fn read_check() -> Option<Check> {
    let file = check_file(std::process::id());
    let result = sources::read_json(&file);
    let _ = fs::remove_file(file);
    result
}

fn accepted_target(name: &str) -> bool {
    name.eq_ignore_ascii_case("QuotaGlass.exe") || name.eq_ignore_ascii_case(ASSET)
}

fn stage_root(path: &Path) -> io::Result<PathBuf> {
    let name = path.file_name().and_then(OsStr::to_str).ok_or_else(|| other("暂存目录无效"))?;
    if !name.starts_with(STAGE_PREFIX) || !name[STAGE_PREFIX.len()..].bytes().all(|b| b.is_ascii_digit() || b == b'-') {
        return Err(other("暂存目录无效"));
    }
    let meta = fs::symlink_metadata(path)?;
    // FILE_ATTRIBUTE_REPARSE_POINT covers junctions as well as symlinks.
    use std::os::windows::fs::MetadataExt;
    if !meta.is_dir() || meta.file_attributes() & 0x400 != 0 { return Err(other("暂存目录不是普通目录")); }
    path.canonicalize()
}

fn same_path(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().eq_ignore_ascii_case(&b.to_string_lossy())
}

fn target_for_stage(stage: &Path, req: &Request) -> io::Result<PathBuf> {
    if !accepted_target(&req.target) || !hash_valid(&req.original_digest) { return Err(other("安装目标信息无效")); }
    Ok(stage.parent().ok_or_else(|| other("暂存目录无父路径"))?.join(&req.target))
}

fn stage_request(stage: &Path) -> io::Result<Request> {
    let p = stage.join(REQUEST);
    if fs::metadata(&p)?.len() > 32 * 1024 { return Err(other("更新请求过大")); }
    sources::read_json(&p).ok_or_else(|| other("更新请求无效"))
}

#[link(name="bcrypt")]
extern "system" {
    fn BCryptOpenAlgorithmProvider(ph: *mut *mut core::ffi::c_void, id: *const u16, implementation: *const u16, flags: u32) -> i32;
    fn BCryptHash(h: *mut core::ffi::c_void, secret: *const u8, secret_len: u32, input: *const u8, input_len: u32, output: *mut u8, output_len: u32) -> i32;
    fn BCryptCloseAlgorithmProvider(h: *mut core::ffi::c_void, flags: u32) -> i32;
}
#[link(name="kernel32")]
extern "system" {
    fn ReplaceFileW(target: *const u16, replacement: *const u16, backup: *const u16, flags: u32,
        exclude: *mut core::ffi::c_void, reserved: *mut core::ffi::c_void) -> i32;
}

pub fn sha256(bytes: &[u8]) -> io::Result<String> {
    let input_len:u32 = bytes.len().try_into().map_err(|_| other("文件过大"))?;
    let mut digest = [0u8;32];
    let mut provider = null_mut();
    let result = unsafe {
        if BCryptOpenAlgorithmProvider(&mut provider, system::wide("SHA256").as_ptr(), null(), 0) != 0 {
            return Err(other("无法打开系统 SHA-256 校验器"));
        }
        let r = BCryptHash(provider, null(), 0, bytes.as_ptr(), input_len,digest.as_mut_ptr(),32);
        BCryptCloseAlgorithmProvider(provider,0);
        r
    };
    if result != 0 { return Err(other("系统 SHA-256 校验失败")); }
    Ok(digest.iter().map(|b| format!("{b:02x}")).collect())
}

fn bounded(path: &Path, size: u64) -> io::Result<Vec<u8>> {
    use std::os::windows::fs::MetadataExt;
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_file() || meta.file_attributes() & 0x400 != 0 || meta.len() != size { return Err(other("下载文件大小或类型不符")); }
    let mut data = Vec::new();
    fs::File::open(path)?.take(size+1).read_to_end(&mut data)?;
    if data.len() as u64 != size { return Err(other("下载文件不完整")); }
    Ok(data)
}

fn local_hash(path: &Path) -> io::Result<String> {
    let size = fs::metadata(path)?.len();
    if size > MAX_EXE_BYTES || size == 0 { return Err(other("现有程序大小异常")); }
    sha256(&bounded(path,size)?)
}

fn verify_download(stage: &Path, req: &Request) -> io::Result<()> {
    let c = &req.candidate;
    if !valid_candidate(c) { return Err(other("更新版本、平台或摘要无效")); }
    let sums = bounded(&stage.join(SUMS), c.sums_size)?;
    if sha256(&sums)? != c.sums_digest || !verify_sums(&sums,&c.digest) {
        return Err(other("SHA-256 校验文件不符；已拒绝更新"));
    }
    let exe = bounded(&stage.join(ASSET), c.size)?;
    if !x64_pe(&exe) || sha256(&exe)? != c.digest {
        return Err(other("安装包架构或 SHA-256 不符；已拒绝更新"));
    }
    Ok(())
}

pub fn create_download(candidate: &Candidate) -> io::Result<(Child,PathBuf)> {
    if !valid_candidate(candidate) { return Err(other("更新版本或平台无效")); }
    let me = std::env::current_exe()?.canonicalize()?;
    let name = me.file_name().and_then(OsStr::to_str).filter(|s| accepted_target(s)).ok_or_else(|| other("请从私有发布页手动更新此重命名程序"))?;
    let parent = me.parent().ok_or_else(|| other("程序目录无效"))?;
    let stage = parent.join(format!("{STAGE_PREFIX}{}-{}",std::process::id(),epoch_ms()));
    fs::create_dir(&stage).map_err(|_| other("程序目录无法创建同卷暂存文件，请手动更新"))?;
    let req = match local_hash(&me) {
        Ok(original_digest)=>Request { candidate: candidate.clone(), target: name.into(), original_digest },
        Err(e)=>{ cleanup(&stage); return Err(e); }
    };
    if let Err(e) = sources::write_json(&stage.join(REQUEST),&req) { cleanup(&stage); return Err(e); }
    match Command::new(&me).arg("--update-download").arg(&stage).creation_flags(HIDDEN).spawn() {
        Ok(child) => Ok((child,stage)),
        Err(e) => { cleanup(&stage); Err(e) }
    }
}

fn download(stage: &Path) -> io::Result<()> {
    let req = stage_request(stage)?;
    if !valid_candidate(&req.candidate) { return Err(other("更新版本无效")); }
    let own = std::env::current_exe()?.canonicalize()?;
    if !same_path(&own,&target_for_stage(stage,&req)?.canonicalize()?) {
        return Err(other("下载暂存目录不属于当前程序"));
    }
    // Recheck the explicit tag through the authenticated API. If its metadata changed after
    // the user saw the release notes, stop rather than substituting new bytes.
    let path = format!("repos/{REPO}/releases/tags/{}",req.candidate.tag);
    let body = api(&path)?;
    let release = serde_json::from_slice::<Value>(&body).map_err(|_| other("版本信息已变化"))?;
    if candidate(&release).as_ref() != Some(&req.candidate) { return Err(other("发布信息已变化，请重新检查")); }
    let output = stage.to_str().ok_or_else(|| other("暂存路径无效"))?;
    for (name, size) in [(ASSET, req.candidate.size), (SUMS, req.candidate.sums_size)] {
        let path = format!("/{REPO}/releases/download/{}/{name}",req.candidate.tag);
        if let Some(data) = system::fetch_public_update(&path, size as usize, true) {
            if data.len() as u64 != size { return Err(other("公开发布文件大小不匹配")); }
            fs::write(stage.join(name), data)?;
        } else {
            // Public GET could not complete. Do not inspect any secret; use the existing CLI
            // session if present, then require exactly the same size, digest and PE metadata.
            invoke(&["release","download",&req.candidate.tag,"--repo","github.com/Jay1023CN/QuotaGlass","--pattern",name,"--dir",output],90)?;
        }
    }
    verify_download(stage,&req)
}

pub fn download_worker(stage: &Path) -> io::Result<()> {
    system::end_children_with_me();
    let stage = stage_root(stage)?;
    let result = download(&stage).map_or_else(|e| Download::Error(e.to_string()), |_| Download::Verified);
    sources::write_json(&stage.join(RESULT),&result)
}

pub fn read_download(stage: &Path) -> Option<Download> { sources::read_json(&stage.join(RESULT)) }

pub fn staged_release() -> Option<(Candidate, PathBuf)> {
    let me = std::env::current_exe().ok()?.canonicalize().ok()?;
    let parent = me.parent()?;
    let mut found = Vec::new();
    for entry in fs::read_dir(parent).ok()?.flatten() {
        let Ok(stage) = stage_root(&entry.path()) else { continue };
        if stage.join(PREVIOUS).exists() || stage.join(FINISHED).exists() || !matches!(read_download(&stage),Some(Download::Verified)) { continue; }
        let Ok(req) = stage_request(&stage) else { continue };
        if !valid_candidate(&req.candidate) || !target_for_stage(&stage,&req).and_then(|p| p.canonicalize()).is_ok_and(|p| same_path(&p,&me)) { continue; }
        found.push((req.candidate,stage));
    }
    found.into_iter().max_by_key(|(c,_)| windows_version(&c.tag))
}

/// Delete only known scratch files, never directories provided by release metadata.
pub fn cleanup(stage: &Path) {
    let Ok(stage) = stage_root(stage) else { return };
    // Never discard a recovery copy, even when the user cancels.
    if stage.join(PREVIOUS).exists() { return; }
    for name in [ASSET,SUMS,REQUEST,RESULT,READY,HELPER,FINISHED] {
        let _ = fs::remove_file(stage.join(name));
    }
    let _ = fs::remove_dir(stage);
}

pub fn cleanup_finished() {
    let Ok(me) = std::env::current_exe() else { return };
    let Some(parent) = me.parent() else { return };
    if let Ok(entries) = fs::read_dir(parent) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.file_name().and_then(OsStr::to_str).is_some_and(|s| s.starts_with(STAGE_PREFIX)) && p.join(FINISHED).is_file() {
                cleanup(&p);
            }
        }
    }
}

/// User confirmation is collected in the tray before this function is called.
pub fn start_install(stage: &Path) -> io::Result<()> {
    let stage = stage_root(stage)?;
    let req = stage_request(&stage)?;
    let me = std::env::current_exe()?.canonicalize()?;
    if !same_path(&me,&target_for_stage(&stage,&req)?.canonicalize()?) {
        return Err(other("安装目标没有匹配当前程序"));
    }
    if local_hash(&me)? != req.original_digest { return Err(other("当前程序已变化，请重新下载")); }
    // The heavy SHA verification runs again in the short-lived helper after the tray exits.
    fs::copy(&me,stage.join(HELPER))?;
    let _ = Command::new(stage.join(HELPER)).arg("--update-install").arg(std::process::id().to_string())
        .creation_flags(HIDDEN).spawn()?;
    Ok(())
}

fn wait_parent(pid: u32, target: &Path) -> io::Result<()> {
    unsafe {
        let h = OpenProcess(0x0010_0000 | PROCESS_QUERY_LIMITED_INFORMATION,0,pid); // SYNCHRONIZE
        if h.is_null() { return Ok(()); } // the parent may already have exited
        let mut buffer = [0u16;32768];
        let mut len=buffer.len() as u32;
        let ok = QueryFullProcessImageNameW(h,0,buffer.as_mut_ptr(),&mut len);
        let path = PathBuf::from(String::from_utf16_lossy(&buffer[..len.min(buffer.len() as u32) as usize]));
        if ok == 0 || !path.canonicalize().is_ok_and(|p| same_path(&p,target)) {
            CloseHandle(h); return Err(other("要退出的进程不是当前程序"));
        }
        let waited = WaitForSingleObject(h,30_000);
        CloseHandle(h);
        if waited != WAIT_OBJECT_0 { return Err(other("程序尚未退出，已取消更新")); }
    }
    Ok(())
}

fn replace(target: &Path,new: &Path,backup: Option<&Path>) -> io::Result<()> {
    let target = path_wide(target);
    let new = path_wide(new);
    let backup = backup.map(path_wide);
    let result = unsafe { ReplaceFileW(target.as_ptr(),new.as_ptr(),backup.as_ref().map_or(null(),|v|v.as_ptr()),0,null_mut(),null_mut()) };
    if result == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

fn recover(target: &Path, backup: &Path, old_digest: &str) -> io::Result<()> {
    if !backup.is_file() || local_hash(backup)? != old_digest { return Err(other("恢复副本不完整，已保留暂存目录")); }
    for _ in 0..30 {
        let result = if target.exists() { replace(target,backup,None) } else { fs::rename(backup,target) };
        if result.is_ok() {
            return if local_hash(target)? == old_digest { Ok(()) } else { Err(other("恢复后校验失败")) };
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    Err(other("无法自动恢复，上一版已保存在暂存目录"))
}

fn tell_error(text: &str) {
    unsafe { MessageBoxW(null_mut(),system::wide(text).as_ptr(),system::wide("QuotaGlass 更新").as_ptr(),MB_OK|MB_ICONERROR); }
}

fn launch_old(target: &Path) {
    let _ = Command::new(target).creation_flags(HIDDEN).spawn();
}

fn install(stage: &Path, pid: u32) -> io::Result<()> {
    let req = stage_request(stage)?;
    let target = target_for_stage(stage,&req)?;
    let canon = target.canonicalize()?;
    wait_parent(pid,&canon)?;
    let verify = (|| {
        if local_hash(&target)? != req.original_digest { return Err(other("旧程序已变化，已取消替换")); }
        verify_download(stage,&req)
    })();
    if let Err(e) = verify { launch_old(&target); return Err(e); }
    let backup = stage.join(PREVIOUS);
    let candidate = stage.join(ASSET);
    if backup.exists() { launch_old(&target); return Err(other("发现未处理的上一版恢复副本")); }
    if let Err(e) = replace(&target,&candidate,Some(&backup)) {
        // ReplaceFileW may leave the backup under its final name on some error paths.
        if backup.exists() && local_hash(&target).ok().as_deref() != Some(&req.original_digest) {
            recover(&target,&backup,&req.original_digest)?;
        }
        if local_hash(&target).ok().as_deref() == Some(&req.original_digest) { launch_old(&target); }
        return Err(other(&format!("无法替换程序，已保留旧版：{e}")));
    }
    let _=fs::remove_file(stage.join(READY));
    let next = Command::new(&target).arg("--updated-from-stage").arg(stage).creation_flags(HIDDEN).spawn();
    let mut child = match next {
        Ok(child) => child,
        Err(_) => { recover(&target,&backup,&req.original_digest)?; launch_old(&target); return Err(other("新版无法启动，已恢复上一版")); }
    };
    let expected = req.candidate.tag.strip_prefix("windows-v").unwrap_or("");
    let healthy = await_ready(&mut child,&stage.join(READY),expected,Duration::from_secs(25),Duration::from_secs(3));
    if healthy {
        // The running version confirmed its own version and local tray registration.
        // Provider quota/network state is deliberately not part of readiness.
        fs::remove_file(&backup)?;
        fs::write(stage.join(FINISHED),b"ok")?;
        return Ok(());
    }
    let _=child.kill(); let _=child.wait();
    recover(&target,&backup,&req.original_digest)?;
    launch_old(&target);
    fs::write(stage.join(FINISHED),b"rolled-back")?;
    Err(other("新版未完成本地启动，已自动恢复上一版"))
}

fn await_ready(child: &mut Child, marker: &Path, expected: &str, timeout: Duration, grace: Duration) -> bool {
    let started=Instant::now();
    let mut ready_at=None;
    loop {
        match child.try_wait() { Ok(None)=>{}, _=>return false }
        if sources::read_json::<String>(marker).as_deref() == Some(expected) {
            let first = *ready_at.get_or_insert_with(Instant::now);
            if first.elapsed() >= grace { return true; }
        } else {
            ready_at=None;
        }
        if started.elapsed() >= timeout { return false; }
        std::thread::sleep(Duration::from_millis(150));
    }
}

pub fn install_worker(pid: u32) -> io::Result<()> {
    let me = std::env::current_exe()?.canonicalize()?;
    if me.file_name().and_then(OsStr::to_str) != Some(HELPER) { return Err(other("更新助手路径无效")); }
    let stage = stage_root(me.parent().ok_or_else(|| other("暂存目录无效"))?)?;
    let result=install(&stage,pid);
    if let Err(e)=&result { tell_error(&format!("{e}\n暂存目录：{}",stage.display())); }
    result
}

/// Called only after the new tray window and notification icon were registered.
pub fn signal_ready(stage: &Path) {
    let Ok(stage)=stage_root(stage) else { return };
    let Ok(req)=stage_request(&stage) else { return };
    let Ok(target)=target_for_stage(&stage,&req) else { return };
    let actual=std::env::current_exe().and_then(|p|p.canonicalize());
    if actual.is_ok_and(|p|target.canonicalize().is_ok_and(|t|same_path(&p,&t)))
        && req.candidate.tag == format!("windows-v{}",env!("CARGO_PKG_VERSION")) && stage.join(PREVIOUS).is_file() {
        let _=sources::write_json(&stage.join(READY),&env!("CARGO_PKG_VERSION"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn real_windows_replace_preserves_old_and_recovers_on_early_exit() {
        let root=std::env::temp_dir().join(format!("quotaglass-update-fixture-{}-{}",std::process::id(),epoch_ms()));
        fs::create_dir(&root).unwrap();
        let target=root.join("QuotaGlass.exe");
        let new=root.join("candidate.exe");
        let backup=root.join(PREVIOUS);
        let settings=root.join("settings.json");
        fs::write(&target,b"original").unwrap();
        fs::write(&settings,b"original settings").unwrap();
        fs::write(&new,b"new").unwrap();
        let old=local_hash(&target).unwrap();
        replace(&target,&new,Some(&backup)).unwrap();
        assert_eq!(fs::read(&target).unwrap(),b"new");
        assert_eq!(local_hash(&backup).unwrap(),old);
        // Process launches but exits before its version-matched readiness marker.
        let mut early=Command::new(std::env::var_os("COMSPEC").unwrap_or_else(|| "cmd.exe".into()))
            .args(["/d","/c","exit","1"]).creation_flags(HIDDEN).spawn().unwrap();
        assert!(!await_ready(&mut early,&root.join(READY),"0.2.3",Duration::from_secs(3),Duration::from_millis(100)));
        let _=early.wait();
        recover(&target,&backup,&old).unwrap();
        assert_eq!(local_hash(&target).unwrap(),old);
        assert_eq!(fs::read(&settings).unwrap(),b"original settings");
        fs::remove_file(&target).unwrap();
        fs::remove_file(&settings).unwrap();
        fs::remove_dir(&root).unwrap();
    }

    /// Explicit integration test on the actual Windows runner, no CLI or token involved.
    /// Tests the already-published baseline, and never executes downloaded bytes.
    #[test]
    #[ignore = "requires public GitHub network; execute explicitly in Windows CI"]
    fn public_release_transport_works() {
        let raw=system::fetch_public_update(&format!("/repos/{REPO}/releases/tags/v0.5.0"),MAX_JSON,false)
            .expect("public metadata via native WinHTTP");
        let release: Value=serde_json::from_slice(&raw).unwrap();
        assert_eq!(release["tag_name"],"v0.5.0");
        let assets=release["assets"].as_array().unwrap();
        let asset=assets.iter().find(|a|a["name"] == "QuotaGlass-Windows-x64.exe").expect("baseline Windows asset");
        let size=asset["size"].as_u64().unwrap();
        assert!(size>0 && size<=MAX_EXE_BYTES);
        let digest=asset["digest"].as_str().unwrap().strip_prefix("sha256:").unwrap();
        let data=system::fetch_public_update(&format!("/{REPO}/releases/download/v0.5.0/QuotaGlass-Windows-x64.exe"),size as usize,true)
            .expect("public asset via native WinHTTP");
        assert_eq!(size,data.len() as u64);
        assert_eq!(digest.to_ascii_lowercase(),sha256(&data).unwrap());
        assert!(x64_pe(&data));
    }

    #[test]
    fn failures_never_expose_cli_output() {
        assert!(classify_gh_error(b"HTTP 401 private-value").contains("登录"));
        assert!(classify_gh_error(b"Please run gh auth login").contains("登录"));
        assert!(classify_gh_error(b"connection reset private-value").contains("网络"));
        assert!(!classify_gh_error(b"HTTP 401 private-value").contains("private-value"));
    }

    #[test]
    fn rejects_corrupt_incomplete_or_wrong_platform_downloads() {
        let root=std::env::temp_dir().join(format!("quotaglass-update-package-{}-{}",std::process::id(),epoch_ms()));
        fs::create_dir(&root).unwrap();
        let mut exe=vec![0u8;256];
        exe[..2].copy_from_slice(b"MZ");
        exe[0x3c..0x40].copy_from_slice(&64u32.to_le_bytes());
        exe[64..70].copy_from_slice(b"PE\0\0\x64\x86");
        let digest=sha256(&exe).unwrap();
        let sums=format!("{digest}  {ASSET}\r\n").into_bytes();
        let mut req=Request{candidate:Candidate{tag:"windows-v999.0.0".into(),notes:"更新".into(),digest,
            size:exe.len() as u64,sums_digest:sha256(&sums).unwrap(),sums_size:sums.len() as u64},
            target:"QuotaGlass.exe".into(),original_digest:"a".repeat(64)};
        fs::write(root.join(ASSET),&exe).unwrap();
        fs::write(root.join(SUMS),&sums).unwrap();
        assert!(verify_download(&root,&req).is_ok());
        fs::write(root.join(ASSET),&exe[..255]).unwrap();
        assert!(verify_download(&root,&req).is_err());
        exe[200]=1; fs::write(root.join(ASSET),&exe).unwrap();
        assert!(verify_download(&root,&req).is_err());
        exe[200]=0; exe[69]=0xaa;
        req.candidate.digest=sha256(&exe).unwrap();
        let sums=format!("{}  {ASSET}\r\n",req.candidate.digest).into_bytes();
        req.candidate.sums_digest=sha256(&sums).unwrap();
        fs::write(root.join(ASSET),&exe).unwrap();
        fs::write(root.join(SUMS),&sums).unwrap();
        assert!(verify_download(&root,&req).is_err());
        req.candidate.tag="macos-v999.0.0".into();
        assert!(verify_download(&root,&req).is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn uses_system_sha256_and_target_allowlist() {
        assert_eq!(sha256(b"abc").unwrap(),"ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert!(accepted_target("QuotaGlass.exe"));
        assert!(accepted_target(ASSET));
        assert!(!accepted_target("..\\QuotaGlass.exe"));
        assert!(!accepted_target("Anything.exe"));
    }
}
