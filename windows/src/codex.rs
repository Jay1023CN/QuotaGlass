//! Read-only account quota fallback for the official Windows Codex desktop package.
use crate::{
    plan::{Banked, Quota},
    sources::{self, data_dir, read_json, write_json},
    when::MINUTE,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    env,
    fs::{self, File},
    io::{BufRead, BufReader, Read, Write},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, INVALID_HANDLE_VALUE},
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
            TH32CS_SNAPPROCESS,
        },
        Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION},
    },
};

// Avoid running a new process for every click or after a failed request.
const INTERVAL: f64 = MINUTE;
const FRESH_LOCAL: f64 = 30_000.0;
const TIMEOUT: Duration = Duration::from_secs(8);
const MAX_REPLY: u64 = 1 << 20;

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct AccountQuota {
    attempted_at: f64,
    pub windows: Vec<Quota>,
    banked_count: Option<i64>,
    banked_expiries: Vec<f64>,
}
impl AccountQuota {
    pub fn banked(&self) -> Option<Banked> {
        Some(Banked {
            count: self.banked_count?,
            expiries: self.banked_expiries.clone(),
        })
    }
}
fn entitled_answer(raw: &Value, now: f64) -> Option<AccountQuota> {
    let limits = sources::codex_limits(raw)?;
    let mut windows = sources::codex_windows(limits, now, |w| {
        matches!(w.duration_minutes, Some(300 | 10080))
            && w.reset_at.is_finite()
            && w.reset_at > now
            && w.reset_at <= now + 366. * 24. * 60. * MINUTE
    });
    if windows.is_empty() {
        return None;
    }
    let membership = match limits["planType"].as_str() {
        Some("plus") => Some("Plus"),
        Some("pro") => Some("Pro"),
        Some("go") => Some("Go"),
        Some("business") => Some("Business"),
        Some("enterprise") => Some("Enterprise"),
        Some("edu") => Some("Edu"),
        _ => None,
    };
    for w in &mut windows {
        w.membership = membership.map(str::to_owned);
    }
    let banked = sources::parse_banked(raw);
    Some(AccountQuota {
        attempted_at: now,
        windows,
        banked_count: banked.as_ref().map(|b| b.count),
        banked_expiries: banked.map(|b| b.expiries).unwrap_or_default(),
    })
}

/// A package path from an active process, not an arbitrary look-alike on PATH.
fn trusted_package(exe: &Path, windows_apps: &Path) -> bool {
    let Some(resources) = exe.parent() else {
        return false;
    };
    let Some(app) = resources.parent() else {
        return false;
    };
    let Some(package) = app.parent() else {
        return false;
    };
    let package_name = package
        .file_name()
        .map(|s| s.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    exe.file_name()
        .is_some_and(|s| s.eq_ignore_ascii_case("codex.exe"))
        && resources
            .file_name()
            .is_some_and(|s| s.eq_ignore_ascii_case("resources"))
        && app
            .file_name()
            .is_some_and(|s| s.eq_ignore_ascii_case("app"))
        && package_name.starts_with("openai.codex_")
        && package_name.ends_with("__2p2nqsd0c76g0")
        && package.parent().is_some_and(|p| {
            p.to_string_lossy()
                .eq_ignore_ascii_case(&windows_apps.to_string_lossy())
        })
}

fn desktop_executable() -> Option<PathBuf> {
    let windows_apps = PathBuf::from(env::var_os("ProgramFiles")?).join("WindowsApps");
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return None;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(snapshot, &mut entry);
        let mut found = None;
        while ok != 0 {
            let length = entry
                .szExeFile
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(entry.szExeFile.len());
            if String::from_utf16_lossy(&entry.szExeFile[..length])
                .eq_ignore_ascii_case("codex.exe")
            {
                let process =
                    OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, entry.th32ProcessID);
                if !process.is_null() {
                    let mut path = vec![0u16; 32768];
                    let mut length = path.len() as u32;
                    let read =
                        QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut length);
                    CloseHandle(process);
                    if read != 0 {
                        use std::os::windows::ffi::OsStringExt;
                        let executable =
                            PathBuf::from(std::ffi::OsString::from_wide(&path[..length as usize]));
                        if trusted_package(&executable, &windows_apps) {
                            found = Some(executable);
                            break;
                        }
                    }
                }
            }
            ok = Process32NextW(snapshot, &mut entry);
        }
        CloseHandle(snapshot);
        found
    }
}

fn ask(executable: &Path) -> Option<Value> {
    let mut child = Command::new(executable)
        .args(["app-server", "--listen", "stdio://"])
        .current_dir(data_dir())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(0x0800_0000)
        .spawn()
        .ok()?;
    let result = (|| {
        let mut input = child.stdin.take()?;
        let stdout = child.stdout.take()?;
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            // Bound the total bytes, irrespective of line length. Do not log any raw replies.
            let mut reader = BufReader::new(stdout.take(MAX_REPLY));
            let mut line = Vec::new();
            while reader.read_until(b'\n', &mut line).is_ok_and(|n| n > 0) {
                if let Ok(message) = serde_json::from_slice::<Value>(&line) {
                    if matches!(message["id"].as_u64(), Some(1 | 2)) && tx.send(message).is_err() {
                        break;
                    }
                }
                line.clear();
            }
        });
        let deadline = Instant::now() + TIMEOUT;
        let mut send = |message: Value| -> Option<()> {
            serde_json::to_writer(&mut input, &message).ok()?;
            input.write_all(b"\n").ok()?;
            input.flush().ok()
        };

        send(
            json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"clientInfo":{"name":"quotaglass","title":"QuotaGlass","version":env!("CARGO_PKG_VERSION")},"capabilities":{"experimentalApi":true}}}),
        )?;
        receive_reply(&rx, 1, deadline)?;
        send(json!({"method":"initialized","params":{}}))?;
        // The sole authenticated operation is the existing account's current rate-limit metadata.
        send(json!({"jsonrpc":"2.0","id":2,"method":"account/rateLimits/read","params":{}}))?;
        receive_reply(&rx, 2, deadline)?.get("result").cloned()
    })();
    // Only stop the child we started, never the user's existing desktop process.
    let _ = child.kill();
    let _ = child.wait();
    result
}

fn receive_reply(rx: &mpsc::Receiver<Value>, id: u64, deadline: Instant) -> Option<Value> {
    loop {
        if Instant::now() >= deadline {
            return None;
        }
        let message = rx
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .ok()?;
        if message["id"] == id {
            return message["error"].is_null().then_some(message);
        }
    }
}

fn cached_account(file: &Path, now: f64) -> Option<AccountQuota> {
    let mut cached: AccountQuota = read_json(file)?;
    // A previous cycle in a legacy cache must not conflict with the live slot.
    cached.windows.retain(|w| w.reset_at > now);
    sources::reconcile_codex(&mut cached.windows);
    Some(cached)
}

fn not_due(state: &AccountQuota, now: f64, local_at: f64) -> bool {
    (0.0..INTERVAL).contains(&(now - state.attempted_at))
        || (0.0..FRESH_LOCAL).contains(&(now - local_at)) && local_at > 0.
}
fn refresh_cached(
    file: &Path,
    now: f64,
    local_at: f64,
    query: impl FnOnce() -> Option<Value>,
) -> AccountQuota {
    let old = cached_account(file, now).unwrap_or_default();
    if not_due(&old, now, local_at) {
        return old;
    }
    if let Some(dir) = file.parent() {
        if fs::create_dir_all(dir).is_err() {
            return old;
        }
    }
    let Ok(lock) = File::options()
        .write(true)
        .create(true)
        .truncate(false)
        .open(file.with_extension("lock"))
    else {
        return old;
    };
    if lock.try_lock().is_err() {
        return old;
    }
    let mut current = cached_account(file, now).unwrap_or(old);
    if not_due(&current, now, local_at) {
        return current;
    }
    current.attempted_at = now;
    // Commit the attempt before running a network-backed read. Failure keeps the old observation.
    if write_json(file, &current).is_err() {
        return current;
    }
    if let Some(answer) = query().as_ref().and_then(|raw| entitled_answer(raw, now)) {
        let _ = write_json(file, &answer);
        return answer;
    }
    current
}

pub(crate) fn read(now: f64, local_at: f64) -> AccountQuota {
    if env::var_os("QUOTAGLASS_DISABLE_CODEX_RPC").is_some_and(|v| v == "1") {
        return AccountQuota::default();
    }
    let file = data_dir().join("codex-account-quota.json");
    let old = cached_account(&file, now).unwrap_or_default();
    if not_due(&old, now, local_at) {
        return old;
    }
    let Some(exe) = desktop_executable() else {
        return old;
    };
    refresh_cached(&file, now, local_at, || ask(&exe))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn duplicate_account_windows_must_agree() {
        let now = 1_798_000_000_000.;
        let w = |used, reset| json!({"usedPercent":used,"windowDurationMins":300,"resetsAt":reset});
        let read = |secondary| entitled_answer(&json!({"rateLimits":{"limitId":"codex",
            "primary":w(0,now+MINUTE),"secondary":secondary}}), now);
        assert!(read(w(99,now+MINUTE)).is_none());
        assert!(read(w(0,now+2.*MINUTE)).is_none());
        assert_eq!(read(w(0,now+MINUTE)).unwrap().windows.len(), 1);
        assert_eq!(read(w(99,now-MINUTE)).unwrap().windows[0].remaining, 100.);
    }
    fn raw(used: f64, now: f64) -> Value {
        json!({"rateLimitsByLimitId":{"codex":{"limitId":"codex","planType":"pro","primary":{"usedPercent":used,"windowDurationMins":10080,"resetsAt":(now+5.*MINUTE)/1000.}},"other":{"primary":{"usedPercent":1,"windowDurationMins":300,"resetsAt":(now+MINUTE)/1000.}}}})
    }
    #[test]
    fn account_reply_is_codex_only_and_does_not_fill_missing_windows() {
        let now = 1_798_000_000_000.;
        let result = entitled_answer(&raw(42., now), now).unwrap();
        assert_eq!(result.windows.len(), 1);
        assert_eq!(
            (
                result.windows[0].remaining,
                result.windows[0].duration_minutes,
                result.windows[0].observed_at
            ),
            (58., Some(10080), now)
        );
        assert_eq!(result.windows[0].membership.as_deref(), Some("Pro"));
        assert!(entitled_answer(&raw(101., now), now).is_none());
        assert!(entitled_answer(&json!({"rateLimitsByLimitId":{"other":{}},"rateLimits":{"primary":{"usedPercent":25,"windowDurationMins":300,"resetsAt":(now+MINUTE)/1000.}}}),now).is_none());
        assert!(entitled_answer(&raw(25., now - MINUTE * 6.), now).is_none());
    }
    #[test]
    fn rpc_errors_and_timeouts_cannot_become_readings() {
        let (tx, rx) = mpsc::channel();
        tx.send(json!({"id":1,"result":{}})).unwrap();
        tx.send(json!({"id":2,"error":{"code":-1}})).unwrap();
        assert!(receive_reply(&rx, 2, Instant::now() + Duration::from_millis(100)).is_none());
        let started = Instant::now();
        assert!(receive_reply(&rx, 2, started + Duration::from_millis(20)).is_none());
        assert!(started.elapsed() < Duration::from_secs(1));
        drop(tx);
    }
    #[test]
    fn package_discovery_never_accepts_path_lookalikes() {
        let root = Path::new(r"C:\Program Files\WindowsApps");
        let trusted =
            root.join(r"OpenAI.Codex_26.1218.6710.0_x64__2p2nqsd0c76g0\app\resources\codex.exe");
        assert!(trusted_package(&trusted, root));
        assert!(!trusted_package(
            Path::new(
                r"C:\Temp\WindowsApps\OpenAI.Codex_26.1218.6710.0_x64__2p2nqsd0c76g0\app\resources\codex.exe"
            ),
            root
        ));
        assert!(!trusted_package(
            &root.join(r"Other.Codex__2p2nqsd0c76g0\app\resources\codex.exe"),
            root
        ));
    }
    #[test]
    fn expired_cache_slot_cannot_hide_a_live_codex_window() {
        let now = 1_798_000_000_000.;
        let dir = env::temp_dir().join(format!("qg-expired-slot-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("account.json");
        let mut saved = entitled_answer(&raw(25., now), now).unwrap();
        let mut expired = entitled_answer(&raw(99., now), now).unwrap().windows.remove(0);
        expired.reset_at = now + 1.;
        saved.windows.insert(0, expired);
        write_json(&file, &saved).unwrap();
        for at in [now + 1., now + 2., now + INTERVAL] {
            let cached = refresh_cached(&file, at, 0., || {
                assert_eq!(at, now + INTERVAL, "still cooling down");
                None
            });
            assert_eq!(cached.windows.len(), 1);
            assert_eq!(cached.windows[0].remaining, 75.);
            assert_eq!(cached.windows[0].observed_at, now);
        }
        let _ = fs::remove_file(&file);
        let _ = fs::remove_file(file.with_extension("lock"));
        let _ = fs::remove_dir(dir);
    }
    #[test]
    fn attempts_are_bounded_and_failed_refreshes_keep_the_original_reading() {
        let dir = env::temp_dir().join(format!(
            "qg-account-test-{}-{}",
            std::process::id(),
            crate::when::now()
        ));
        let file = dir.join("account.json");
        let now = 1_798_000_000_000.;
        let calls = Cell::new(0);
        let first = refresh_cached(&file, now, 0., || {
            calls.set(calls.get() + 1);
            Some(raw(42., now))
        });
        assert_eq!(first.windows[0].remaining, 58.);
        let cached = refresh_cached(&file, now + 1., 0., || {
            calls.set(calls.get() + 1);
            None
        });
        assert_eq!(cached.windows[0].observed_at, now);
        assert_eq!(calls.get(), 1);
        let stale = refresh_cached(&file, now + INTERVAL, 0., || {
            calls.set(calls.get() + 1);
            None
        });
        assert_eq!(calls.get(), 2);
        assert_eq!(stale.windows[0].observed_at, now);
        let local = refresh_cached(&file, now + 2. * INTERVAL, now + 2. * INTERVAL, || {
            calls.set(calls.get() + 1);
            None
        });
        assert_eq!(calls.get(), 2);
        assert_eq!(local.windows[0].observed_at, now);
        // Caches written by earlier releases can contain both conflicting slots.
        let mut old = first;
        old.windows.push(entitled_answer(&raw(99., now), now).unwrap().windows.remove(0));
        write_json(&file, &old).unwrap();
        let cached = refresh_cached(&file, now + 1., 0., || panic!("still cooling down"));
        assert!(cached.windows.is_empty());
        let _ = fs::remove_file(&file);
        let _ = fs::remove_file(file.with_extension("lock"));
        let _ = fs::remove_dir(dir);
    }
}
