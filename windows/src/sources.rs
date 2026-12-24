//! Reading quota from the tools already signed in on this computer. No tokens, prompts or model calls.

use crate::plan::{epoch_ms, Banked, Quota};
use crate::resets::Provider;
use crate::when::{days_from_civil, local, now, parse_iso, HOUR, MINUTE};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::env;
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

const STALE: f64 = 15.0 * MINUTE;

pub fn home() -> PathBuf {
    env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from).unwrap_or_default()
}

pub fn data_dir() -> PathBuf {
    if let Some(dir) = env::var_os("QUOTAGLASS_DATA_DIR").filter(|d| !d.is_empty()) {
        return dir.into();
    }
    env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(home).join("QuotaGlass")
}

pub fn read_json<T: DeserializeOwned>(path: &Path) -> Option<T> {
    let bytes = fs::read(path).ok()?;
    serde_json::from_slice(bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes)).ok()
}

/// Write beside the target, then swap it in, so a reader never sees half a file.
pub fn write_json(path: &Path, value: &impl Serialize) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&temporary, serde_json::to_vec(value)?)?;
    fs::rename(&temporary, path).inspect_err(|_| drop(fs::remove_file(&temporary)))
}

// ---- Parsing ----

fn label(minutes: Option<i64>, fallback: &str) -> String {
    match minutes {
        Some(300) => "5h".into(),
        Some(10080) => "7d".into(),
        Some(n) => format!("{n}m"),
        None => fallback.into(),
    }
}

pub fn parse_codex(raw: &Value, at: f64) -> Vec<Quota> {
    let by_id = &raw["rateLimitsByLimitId"]["codex"];
    let limits = if by_id.is_null() { &raw["rateLimits"] } else { by_id };
    ["primary", "secondary"]
        .into_iter()
        .filter_map(|key| {
            let w = &limits[key];
            let minutes = w["windowDurationMins"].as_i64();
            let id = minutes.map_or(format!("codex:{key}"), |n| format!("codex:{n}"));
            Quota::new(id, &label(minutes, key), w["usedPercent"].as_f64(), epoch_ms(&w["resetsAt"]), minutes, at)
        })
        .collect()
}

pub fn parse_banked(raw: &Value) -> Option<Banked> {
    let credits = &raw["rateLimitResetCredits"];
    let count = credits["availableCount"].as_i64().filter(|c| *c >= 0)?;
    let expiries = credits["credits"].as_array().into_iter().flatten()
        .filter(|c| c["status"] == "available" && c["resetType"] == "codexRateLimits")
        .filter_map(|c| epoch_ms(&c["expiresAt"]))
        .collect();
    Some(Banked { count, expiries })
}

pub fn parse_claude(raw: &Value, at: f64) -> Vec<Quota> {
    [("five_hour", 300, "5h"), ("seven_day", 10080, "7d")]
        .into_iter()
        .filter_map(|(key, minutes, label)| {
            let w = &raw["rate_limits"][key];
            Quota::new(format!("claude:{key}"), label, w["used_percentage"].as_f64(), epoch_ms(&w["resets_at"]), Some(minutes), at)
        })
        .collect()
}

fn pick<'a>(value: &'a Value, keys: &[&str]) -> &'a Value {
    keys.iter().map(|k| &value[*k]).find(|v| !v.is_null()).unwrap_or(&Value::Null)
}

pub fn parse_antigravity(raw: &Value, at: f64) -> Vec<Quota> {
    let inner = if raw["command"]["name"] == "usage" { &raw["command"]["data"] } else { pick(raw, &["result"]) };
    let inner = if inner.is_null() { raw } else { inner };
    let parsed: Value;
    let body = match inner.as_str() {
        Some(text) => {
            parsed = serde_json::from_str(text).unwrap_or_default();
            &parsed
        }
        None => inner,
    };
    let rows: Vec<(Option<&str>, &Value)> = if let Some(groups) = body["groups"].as_array() {
        groups.iter()
            .flat_map(|g| g["buckets"].as_array().into_iter().flatten().map(move |b| (g["name"].as_str(), b)))
            .collect()
    } else {
        let list = if body.is_array() { body } else { pick(body, &["quotas", "limits", "quotaLimits"]) };
        list.as_array().into_iter().flatten().map(|row| (None, row)).collect()
    };
    rows.into_iter()
        .filter_map(|(group, row)| {
            let group = pick(row, &["modelGroup"]).as_str().or(group)
                .or(pick(row, &["group", "model_group"]).as_str())?.trim();
            let window = row["window"].as_str().unwrap_or("").to_lowercase();
            let minutes = pick(row, &["windowDurationMins", "windowMinutes", "window_minutes"]).as_i64().or(match &*window {
                "weekly" => Some(10080),
                "5h" => Some(300),
                w if w.contains("hour") => Some(300),
                _ => None,
            });
            let label = match minutes {
                Some(10080) => "7d",
                Some(300) => "5h",
                _ => pick(row, &["window", "limitName"]).as_str()?,
            };
            let left = pick(row, &["remainingPercent", "remaining_percentage"]).as_f64()
                .or(pick(row, &["remainingFraction", "remaining_fraction"]).as_f64().map(|f| f * 100.0))?;
            let reset = epoch_ms(pick(row, &["resetsAt", "resetAt", "reset_time", "resetTime"]));
            if group.is_empty() {
                return None;
            }
            let quota = Quota::new(format!("antigravity:{group}:{label}"), label, Some(100.0 - left), reset, minutes, at)?;
            Some(Quota { group: Some(group.into()), ..quota })
        })
        .collect()
}

/// The optional, separately installed `usage` tool fills in a source that cannot be read directly.
pub fn parse_usage_status(raw: &Value, now: f64) -> HashMap<&'static str, Provider> {
    let mut out = HashMap::new();
    if raw["schema_version"] != 1 {
        return out;
    }
    for (key, id) in [("claude-code", "claude"), ("codex", "codex"), ("antigravity", "antigravity")] {
        let agent = &raw["agents"][key];
        let Some(at) = epoch_ms(&agent["updated_at"]).filter(|at| *at <= now + MINUTE) else { continue };
        if agent["available"] != true {
            continue;
        }
        let groups: Vec<&Value> = match agent["groups"].as_array() {
            Some(groups) if id == "antigravity" => groups.iter().collect(),
            _ => vec![agent],
        };
        let mut windows = Vec::new();
        for g in groups {
            let group = (!std::ptr::eq(g, agent)).then(|| pick(g, &["name", "label", "id"]).as_str().unwrap_or("group"));
            for (key, minutes, label) in [("five_hour", 300, "5h"), ("seven_day", 10080, "7d")] {
                let window_id = match id {
                    "claude" => format!("claude:{key}"),
                    "codex" => format!("codex:{minutes}"),
                    _ => format!("antigravity:{}:{label}", group.unwrap_or_default()),
                };
                let (used, reset) = (g[key]["used_percent"].as_f64(), epoch_ms(&g[key]["resets_at"]));
                if let Some(q) = Quota::new(window_id, label, used, reset, Some(minutes), at).filter(|q| q.reset_at > now) {
                    windows.push(Quota { group: group.map(str::to_owned), ..q });
                }
            }
        }
        if !windows.is_empty() {
            let status = if now - at > STALE { "stale" } else { "live" };
            out.insert(id, provider(id, status, windows));
        }
    }
    out
}

pub fn provider(id: &str, status: &str, windows: Vec<Quota>) -> Provider {
    let name = match id {
        "codex" => "Codex",
        "claude" => "Claude Code",
        _ => "Antigravity",
    };
    Provider { id: id.into(), name: name.into(), status: status.into(), windows, ..Default::default() }
}

// ---- Tools ----

fn find(name: &str, variable: &str, places: &[PathBuf]) -> Option<PathBuf> {
    let set = env::var_os(variable).map(PathBuf::from);
    if let Some(found) = set.iter().chain(places).find(|p| p.is_file()) {
        return Some(found.clone());
    }
    let extensions: &[&str] = if cfg!(windows) { &["exe", "cmd"] } else { &[""] };
    env::split_paths(&env::var_os("PATH")?)
        .flat_map(|dir| extensions.iter().map(move |e| dir.join(name).with_extension(e)))
        .find(|p| p.is_file())
}

fn quiet(program: &Path) -> Command {
    let mut command = Command::new(program);
    command.stderr(Stdio::null());
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000); // CREATE_NO_WINDOW
    command
}

/// Run a tool and hand each line it prints to `on_line` until that returns a value or time is up.
fn ask<T: Send + 'static>(
    mut command: Command,
    first: Option<Value>,
    limit: Duration,
    mut on_line: impl FnMut(&str, &mut dyn FnMut(Value)) -> Option<T> + Send + 'static,
) -> Option<T> {
    let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().ok()?;
    let (mut stdin, stdout) = (child.stdin.take()?, child.stdout.take()?);
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        let mut send = |message: Value| drop(writeln!(stdin, "{message}"));
        if let Some(message) = first {
            send(message);
        }
        let mut reader = BufReader::new(stdout.take(4 << 20));
        let mut line = String::new();
        let mut answer = None;
        while answer.is_none() && matches!({ line.clear(); reader.read_line(&mut line) }, Ok(n) if n > 0) {
            answer = on_line(&line, &mut send);
        }
        let _ = sender.send(answer);
    });
    let answer = receiver.recv_timeout(limit).ok().flatten();
    let _ = child.kill();
    let _ = child.wait();
    answer
}

fn ask_json(command: Command, limit: Duration) -> Option<Value> {
    let mut text = String::new();
    // The answer may span lines, so try again as each one arrives.
    ask(command, None, limit, move |line, _| {
        text.push_str(line);
        serde_json::from_str(&text).ok()
    })
}

fn read_codex() -> Option<Provider> {
    #[allow(unused_mut)]
    let mut places = vec![home().join(".local/bin/codex.exe")];
    #[cfg(windows)]
    places.extend(crate::system::program_folder("ChatGPT.exe").map(|dir| dir.join("resources").join("codex.exe")));
    let mut command = quiet(&find("codex", "QUOTAGLASS_CODEX", &places)?);
    command.args(["app-server", "--listen", "stdio://"]);
    let hello = json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
        "clientInfo": { "name": "quotaglass", "title": "QuotaGlass", "version": env!("CARGO_PKG_VERSION") },
        "capabilities": { "experimentalApi": true },
    } });
    let raw = ask(command, Some(hello), Duration::from_secs(12), |line, send| {
        let message: Value = serde_json::from_str(line).ok()?;
        let failed = !message["error"].is_null();
        match message["id"].as_i64()? {
            1 if failed => Some(Value::Null),
            1 => {
                send(json!({ "method": "initialized", "params": {} }));
                send(json!({ "jsonrpc": "2.0", "id": 2, "method": "account/rateLimits/read", "params": {} }));
                None
            }
            2 => Some(message["result"].clone()),
            _ => None,
        }
    })?;
    let windows = parse_codex(&raw, now());
    (!windows.is_empty()).then(|| Provider { banked: parse_banked(&raw), ..provider("codex", "live", windows) })
}

/// What the Claude Code status line last reported.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ClaudeStatus {
    observed_at: f64,
    windows: Vec<Quota>,
}

fn claude_file() -> PathBuf {
    data_dir().join("claude-status.json")
}

fn read_claude() -> Option<Provider> {
    let now = now();
    let saved: ClaudeStatus = read_json(&claude_file())?;
    let windows: Vec<Quota> = saved.windows.into_iter().filter(|w| w.reset_at > now).collect();
    let status = if now - saved.observed_at > STALE { "stale" } else { "live" };
    (!windows.is_empty()).then(|| provider("claude", status, windows))
}

fn read_antigravity() -> Option<Provider> {
    let places = [data_dir().join("bin"), home().join(".local/bin"), home().join(".gemini/bin")].map(|dir| dir.join("agy.exe"));
    let mut command = quiet(&find("agy", "QUOTAGLASS_AGY", &places)?);
    command.args(["usage", "--json"]).env("AGY_CLI_DISABLE_AUTO_UPDATE", "true");
    let windows = parse_antigravity(&ask_json(command, Duration::from_secs(12))?, now());
    (!windows.is_empty()).then(|| provider("antigravity", "live", windows))
}

fn read_usage_tool() -> HashMap<&'static str, Provider> {
    let places = [home().join(".local/bin/usage.exe"), data_dir().join("usage-cli-venv/Scripts/usage.exe")];
    let Some(program) = find("usage", "QUOTAGLASS_USAGE", &places) else { return HashMap::new() };
    let mut command = quiet(&program);
    command.args(["status", "--json"]);
    ask_json(command, Duration::from_secs(8)).map(|raw| parse_usage_status(&raw, now())).unwrap_or_default()
}

pub fn read_providers() -> Vec<Provider> {
    let (codex, antigravity) = (std::thread::spawn(read_codex), std::thread::spawn(read_antigravity));
    let mut all: Vec<Provider> = [
        ("codex", codex.join().ok().flatten()),
        ("claude", read_claude()),
        ("antigravity", antigravity.join().ok().flatten()),
    ]
    .into_iter()
    .map(|(id, found)| found.unwrap_or_else(|| provider(id, "unavailable", Vec::new())))
    .collect();
    if all.iter().any(|p| p.status != "live") {
        let mut spare = read_usage_tool();
        for p in &mut all {
            let Some(other) = spare.remove(&*p.id) else { continue };
            if p.status == "unavailable" || (p.status == "stale" && other.status == "live") {
                *p = other;
            }
        }
    }
    all
}

/// Recent quota readings Codex already logged here. Only today's and yesterday's folders are looked at,
/// at most twelve files and the last 512 KiB of each, and no conversation text is kept.
pub fn recent_codex_history(root: &Path, now: f64) -> Vec<Quota> {
    let cutoff = now - 6.0 * HOUR;
    let mut folders = Vec::new();
    for t in [cutoff, now] {
        for day in [(t / (24.0 * HOUR)).floor() as i64, local(t).day] {
            let (year, month, date) = crate::when::civil(day);
            debug_assert_eq!(days_from_civil(year, month, date), day);
            let folder = root.join(year.to_string()).join(format!("{month:02}")).join(format!("{date:02}"));
            if !folders.contains(&folder) {
                folders.push(folder);
            }
        }
    }
    let mut files: Vec<(f64, PathBuf)> = folders
        .iter()
        .filter_map(|dir| fs::read_dir(dir).ok())
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "jsonl"))
        .filter_map(|e| {
            let modified = e.metadata().ok().filter(|m| m.is_file())?.modified().ok()?;
            let ms = modified.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis() as f64;
            (ms >= cutoff).then(|| (ms, e.path()))
        })
        .collect();
    files.sort_by(|a, b| b.0.total_cmp(&a.0));
    files.truncate(12);

    let mut out = Vec::new();
    for (_, path) in files {
        let _ = read_codex_log(&path, cutoff, now, &mut out);
    }
    out
}

fn read_codex_log(path: &Path, cutoff: f64, now: f64, out: &mut Vec<Quota>) -> io::Result<()> {
    const TAIL: u64 = 512 * 1024;
    let mut file = File::open(path)?;
    let skipped = file.metadata()?.len().saturating_sub(TAIL);
    file.seek(SeekFrom::Start(skipped))?;
    let mut bytes = Vec::new();
    file.take(TAIL).read_to_end(&mut bytes)?;
    let text = String::from_utf8_lossy(&bytes);
    // Starting midway usually lands inside a line.
    for line in text.lines().skip((skipped > 0) as usize) {
        if !line.contains("\"token_count\"") || !line.contains("\"rate_limits\"") {
            continue;
        }
        let Ok(entry) = serde_json::from_str::<Value>(line) else { continue };
        let limits = &entry["payload"]["rate_limits"];
        if entry["type"] != "event_msg" || entry["payload"]["type"] != "token_count" || limits["limit_id"] != "codex" {
            continue;
        }
        let Some(at) = entry["timestamp"].as_str().and_then(parse_iso).filter(|t| (cutoff..=now).contains(t)) else { continue };
        for key in ["primary", "secondary"] {
            let w = &limits[key];
            let Some(minutes) = w["window_minutes"].as_i64().filter(|n| *n > 0) else { continue };
            out.extend(Quota::new(
                format!("codex:{minutes}"), &label(Some(minutes), key),
                w["used_percent"].as_f64(), epoch_ms(&w["resets_at"]), Some(minutes), at,
            ));
        }
    }
    Ok(())
}

// ---- Claude Code status line ----

/// Claude Code runs this after a reply and shows the line it prints.
pub fn claude_status_line() -> String {
    let mut text = String::new();
    let unavailable = || "Quota unavailable".to_owned();
    if io::stdin().take(1 << 20).read_to_string(&mut text).is_err() {
        return unavailable();
    }
    let windows = parse_claude(&serde_json::from_str(&text).unwrap_or_default(), now());
    if windows.is_empty() {
        return unavailable();
    }
    let line = windows.iter().map(|w| format!("{} {}% left", w.label, w.remaining.round())).collect::<Vec<_>>().join(" · ");
    // Rewriting on every reply would be wasteful, but an unchanged reading must still count as fresh.
    let fresh = |old: &ClaudeStatus| {
        now() - old.observed_at < 5.0 * MINUTE
            && old.windows.iter().map(|w| (&w.id, w.used, w.reset_at)).eq(windows.iter().map(|w| (&w.id, w.used, w.reset_at)))
    };
    if !read_json(&claude_file()).as_ref().is_some_and(fresh) {
        let _ = write_json(&claude_file(), &ClaudeStatus { observed_at: now(), windows });
    }
    line
}

#[derive(Debug, PartialEq)]
pub enum Connected {
    Done,
    Already,
    /// Claude Code already runs another status line, which stays as it is.
    Occupied,
    Failed,
}

pub fn claude_settings() -> PathBuf {
    env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from).unwrap_or_else(|| home().join(".claude")).join("settings.json")
}

fn status_command(program: &Path) -> String {
    format!("\"{}\" --claude-status", program.display().to_string().replace('\\', "/"))
}

pub fn claude_connected(settings: &Path) -> bool {
    read_json::<Value>(settings).is_some_and(|s| {
        s["statusLine"]["command"].as_str().is_some_and(|c| c.ends_with("--claude-status") || c.contains("claude-status.mjs"))
    })
}

/// Add the status line to Claude Code's settings, after backing them up. An existing one is never replaced,
/// except our own from another folder.
pub fn connect_claude(settings: &Path, program: &Path) -> Connected {
    let original = match fs::read_to_string(settings) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => "{}\n".into(),
        Err(_) => return Connected::Failed,
    };
    let Ok(Value::Object(mut all)) = serde_json::from_str(original.trim_start_matches('\u{feff}')) else {
        return Connected::Failed;
    };
    let command = status_command(program);
    let current = all.get("statusLine").filter(|s| !s.is_null()).map(|s| s["command"].as_str().unwrap_or(""));
    match current {
        Some(c) if c == command => return Connected::Already,
        Some(c) if !(c.ends_with("--claude-status") && c.contains("QuotaGlass")) => return Connected::Occupied,
        _ => {}
    }
    if all.get("disableAllHooks") == Some(&Value::Bool(true)) {
        return Connected::Occupied;
    }
    all.insert("statusLine".into(), json!({ "type": "command", "command": command }));
    let save = || -> io::Result<()> {
        if let Some(dir) = settings.parent() {
            fs::create_dir_all(dir)?;
        }
        let beside = |suffix: String| settings.with_file_name(format!("settings.json.quotaglass{suffix}"));
        fs::write(beside(format!("-backup.{}", now())), &original)?;
        let temporary = beside(".tmp".into());
        fs::write(&temporary, serde_json::to_string_pretty(&all)? + "\n")?;
        if settings.exists() && fs::read_to_string(settings)? != original {
            fs::remove_file(&temporary)?;
            return Err(io::Error::other("settings changed meanwhile"));
        }
        fs::rename(&temporary, settings)
    };
    if save().is_ok() { Connected::Done } else { Connected::Failed }
}
