//! Read local files and the running Antigravity desktop hub.

use crate::plan::{epoch_ms, Banked, Quota};
use crate::resets::Provider;
use crate::when::{days_from_civil, local, now, parse_iso, DAY, MINUTE};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::env;
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

const STALE: f64 = 15.0 * MINUTE;
const DESKTOP_INTERVAL: f64 = 30.0 * MINUTE;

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
    if let Some(quota) = raw["quota"].as_object() {
        let rows: Vec<Value> = quota.iter().filter_map(|(key, w)| {
            let (pool, period) = key.split_once('-')?;
            let group = match pool { "gemini" => "Gemini Models", "3p" => "Claude and GPT Models", "argon" => "Argon", _ => return None };
            if !matches!(period, "5h" | "weekly") { return None }
            let seconds = w["reset_in_seconds"].as_f64().filter(|s| *s > 0.0)?;
            Some(json!({"group":group, "window":period, "remainingFraction":w["remaining_fraction"], "resetAt":at+seconds*1000.0}))
        }).collect();
        return parse_antigravity(&Value::Array(rows), at);
    }
    let inner = if raw["command"]["name"] == "usage" { &raw["command"]["data"] } else { pick(raw, &["response", "result"]) };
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
            .flat_map(|g| g["buckets"].as_array().into_iter().flatten().map(move |b| (pick(g, &["name", "displayName"]).as_str(), b)))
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

/// Optional on-disk quota_snapshot.json from Usage.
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

// ---- Files already written on this computer ----

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LocalStatus {
    observed_at: f64,
    windows: Vec<Quota>,
}

fn status_file(agy: bool) -> PathBuf {
    data_dir().join(if agy { "antigravity-status.json" } else { "claude-status.json" })
}

fn claude_desktop_dirs() -> Vec<PathBuf> {
    let roaming = env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| home().join("AppData/Roaming"));
    let local = env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|| home().join("AppData/Local"));
    let mut dirs = vec![roaming.join("Claude")];
    for (parent, suffix) in [("Packages", "LocalCache/Roaming/Claude"), ("Claude-Data", "")] {
        if let Ok(entries) = fs::read_dir(local.join(parent)) {
            for entry in entries.flatten() {
                if entry.file_name().to_string_lossy().to_ascii_lowercase().starts_with("claude_") {
                    dirs.push(entry.path().join(suffix));
                }
            }
        }
    }
    dirs
}

// Address only the active organization's usage entries in Chromium Simple Cache.
fn desktop_entry(dir: &Path, key: &str) -> Option<Vec<Quota>> {
    use sha1::{Digest, Sha1};
    let hash = Sha1::digest(key.as_bytes());
    let name = format!("{:016x}_0", u64::from_le_bytes(hash[..8].try_into().ok()?));
    let path = dir.join("Cache/Cache_Data").join(name);
    let info = fs::metadata(&path).ok().filter(|m| m.len() <= 1 << 20)?;
    let at = info.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis() as f64;
    let bytes = fs::read(path).ok()?;
    if u32::from_le_bytes(bytes.get(12..16)?.try_into().ok()?) as usize != key.len() {
        return None;
    }
    let body = bytes.get(24..)?.strip_prefix(key.as_bytes())?;
    let decoded = &mut Vec::new();
    let data = if body.starts_with(&[0x28, 0xb5, 0x2f, 0xfd]) {
        ruzstd::decoding::StreamingDecoder::new(body).ok()?.take(1 << 20).read_to_end(decoded).ok()?;
        decoded.as_slice()
    } else {
        body
    };
    let raw = serde_json::Deserializer::from_slice(data).into_iter::<Value>().next()?.ok()?;
    Some([("five_hour", 300, "5h"), ("seven_day", 10080, "7d")].into_iter().filter_map(|(k, n, label)| {
        Quota::new(format!("claude:{k}"), label, raw[k]["utilization"].as_f64(), epoch_ms(&raw[k]["resets_at"]), Some(n), at)
    }).collect())
}

fn claude_desktop(dir: &Path) -> Vec<Vec<Quota>> {
    let Some(history) = read_json::<Value>(&dir.join("plan-usage-history.json")) else { return vec![] };
    let Some(org) = history["samples"].as_array().and_then(|rows| rows.last()).and_then(|s| s["org"].as_str()) else { return vec![] };
    if org.len() != 36 || !org.bytes().all(|c| c.is_ascii_hexdigit() || c == b'-') {
        return vec![];
    }
    ["?via=plan&pace=1", "?cedar_ember=1&skip_spend=1", "?starry_waterfall=code_usage_band&skip_spend=1", ""]
        .into_iter().filter_map(|query| desktop_entry(dir, &format!("1/0/https://claude.ai/api/organizations/{org}/usage{query}")))
        .collect()
}

fn agy_cache(raw: &Value) -> Vec<Quota> {
    let Some(at) = epoch_ms(&raw["fetched_at"]) else { return vec![] };
    let contains = |list: &Value, item: &str| list.as_array().is_some_and(|rows| rows.iter().any(|v| v == item));
    let mut out = Vec::new();
    for group in raw["groups"].as_array().into_iter().flatten() {
        let Some(name) = group["name"].as_str().filter(|s| !s.is_empty()) else { continue };
        if contains(&raw["carried_groups"], name) { continue }
        for (k, period, n, label) in [("five_hour", "session", 300, "5h"), ("weekly", "weekly", 10080, "7d")] {
            if contains(&group["unknown_periods"], period) { continue }
            let Some(left) = group[k]["remaining_percent"].as_f64() else { continue };
            let mut reset = epoch_ms(&group[k]["resets_at"]);
            let mut observed = at;
            if k == "weekly" {
                reset = reset.or_else(|| epoch_ms(&group["weekly_resets_at"]));
                observed = epoch_ms(&group["weekly_fetched_at"]).unwrap_or(at);
            }
            if let Some(q) = Quota::new(format!("antigravity:{name}:{label}"), label, Some(100.0-left), reset, Some(n), observed) {
                out.push(Quota { group: Some(name.into()), ..q });
            }
        }
    }
    out
}

fn select(id: &str, mut sources: Vec<Vec<Quota>>, now: f64) -> Provider {
    let mut windows = Vec::new();
    let mut time = 0.0;
    for rows in &mut sources {
        rows.retain(|w| w.reset_at > now && w.observed_at > 0.0 && w.observed_at <= now + MINUTE);
        let updated = rows.iter().map(|w| w.observed_at).fold(0.0, f64::max);
        if updated > time {
            windows = std::mem::take(rows);
            time = updated;
        }
    }
    let freshness = if id == "antigravity" { DESKTOP_INTERVAL } else { STALE };
    let status = if windows.is_empty() { "unavailable" } else if windows.iter().any(|w| now-w.observed_at >= freshness) { "stale" } else { "live" };
    provider(id, status, windows)
}

#[derive(Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct DesktopQuota {
    attempted_at: f64,
    windows: Vec<Quota>,
}

fn read_antigravity(
    mut sources: Vec<Vec<Quota>>, file: &Path, now: f64,
    query: impl FnOnce(&mut dyn FnMut() -> bool) -> Option<Value>,
) -> Provider {
    let mut cached = read_json::<DesktopQuota>(file).unwrap_or_default();
    sources.push(cached.windows.clone());
    let current = select("antigravity", sources, now);
    if current.status == "live" || now - cached.attempted_at < DESKTOP_INTERVAL { return current }
    cached.attempted_at = now;
    // Only a running hub consumes the attempt. Save it before sending, including on failure.
    let Some(raw) = query(&mut || write_json(file, &cached).is_ok()) else { return current };
    let mut windows = parse_antigravity(&raw, now);
    windows.retain(|w| w.reset_at > now);
    if windows.is_empty() { return current }
    cached.windows = windows;
    let _ = write_json(file, &cached);
    provider("antigravity", "live", cached.windows)
}

pub fn read_providers(recent: &[Quota], now: f64) -> Vec<Provider> {
    let usage = home().join(".usage");
    let file = |path: PathBuf| read_json::<Value>(&path).unwrap_or_default();
    let mut snapshots = parse_usage_status(&file(usage.join("quota_snapshot.json")), now);
    let mut snapshot = |id: &str| snapshots.remove(id).map(|p| p.windows).unwrap_or_default();
    let latest = recent.iter().map(|w| w.observed_at).fold(0.0, f64::max);
    let mut logged: Vec<Quota> = Vec::new();
    for w in recent.iter().filter(|w| w.observed_at == latest) {
        logged.retain(|old| old.id != w.id);
        logged.push(w.clone());
    }
    let raw = file(data_dir().join("codex-status.json"));
    let at = epoch_ms(&raw["observedAt"]).unwrap_or_default();
    let mut codex = select("codex", vec![logged, parse_codex(&raw, at), snapshot("codex")], now);
    if codex.status == "live" && codex.windows[0].observed_at == at {
        codex.banked = parse_banked(&raw);
    }

    let saved = read_json::<LocalStatus>(&status_file(false)).map(|s| s.windows).unwrap_or_default();
    let hook = file(claude_settings().with_file_name("usage-status.json"));
    let mut claude = vec![saved, parse_claude(&hook, epoch_ms(&hook["_received_at_ts"]).unwrap_or_default())];
    for dir in claude_desktop_dirs() {
        claude.extend(claude_desktop(&dir));
    }
    claude.push(snapshot("claude"));
    let anti = vec![
        read_json::<LocalStatus>(&status_file(true)).map(|s| s.windows).unwrap_or_default(),
        agy_cache(&file(usage.join("agy_quota_cache.json"))),
        snapshot("antigravity"),
    ];
    let antigravity = read_antigravity(anti, &data_dir().join("antigravity-desktop.json"), now, |_mark| {
        #[cfg(windows)]
        { crate::antigravity::desktop_quota(_mark) }
        #[cfg(not(windows))]
        { None }
    });
    vec![codex, select("claude", claude, now), antigravity]
}

/// Recent quota readings Codex already logged here. Only the past week is checked,
/// at most twelve files and the last 512 KiB of each, and no conversation text is kept.
pub fn recent_codex_history(root: &Path, now: f64) -> Vec<Quota> {
    let cutoff = now - 7.0 * DAY;
    let mut folders = Vec::new();
    for offset in 0..=7 {
        let t = now - offset as f64 * DAY;
        for day in [(t / DAY).floor() as i64, local(t).day] {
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

// ---- Status lines ----

pub fn status_line(agy: bool) -> String {
    let mut text = String::new();
    let unavailable = || "Quota unavailable".to_owned();
    if io::stdin().take(1 << 20).read_to_string(&mut text).is_err() {
        return unavailable();
    }
    let at = now();
    let parse = if agy { parse_antigravity } else { parse_claude };
    let mut windows = parse(&serde_json::from_str(&text).unwrap_or_default(), at);
    windows.retain(|w| w.reset_at > at);
    if windows.is_empty() {
        return unavailable();
    }
    let line = windows.iter().map(|w| {
        let group = w.group.as_ref().map(|name| format!("{name} ")).unwrap_or_default();
        format!("{group}{} {}% left", w.label, w.remaining.round())
    }).collect::<Vec<_>>().join(" · ");
    // Rewriting on every reply would be wasteful, but an unchanged reading must still count as fresh.
    let fresh = |old: &LocalStatus| {
        now() - old.observed_at < 5.0 * MINUTE
            && old.windows.iter().map(|w| (&w.id, w.used, w.reset_at)).eq(windows.iter().map(|w| (&w.id, w.used, w.reset_at)))
    };
    if !read_json(&status_file(agy)).as_ref().is_some_and(fresh) {
        let _ = write_json(&status_file(agy), &LocalStatus { observed_at: at, windows });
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

fn status_command(program: &Path, option: &str) -> String {
    format!("\"{}\" {option}", program.display().to_string().replace('\\', "/"))
}

pub fn claude_connected(settings: &Path) -> bool {
    read_json::<Value>(settings).is_some_and(|s| {
        s["statusLine"]["command"].as_str().is_some_and(|c| c.ends_with("--claude-status") || c.contains("claude-status.mjs"))
    })
}

/// Add the status line to Claude Code's settings, after backing them up. An existing one is never replaced,
/// except our own from another folder.
pub fn connect_claude(settings: &Path, program: &Path) -> Connected {
    connect_status(settings, program, false)
}

pub fn connect_status(settings: &Path, program: &Path, agy: bool) -> Connected {
    let original = match fs::read_to_string(settings) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => "{}\n".into(),
        Err(_) => return Connected::Failed,
    };
    let Ok(Value::Object(mut all)) = serde_json::from_str(original.trim_start_matches('\u{feff}')) else {
        return Connected::Failed;
    };
    let option = if agy { "--antigravity-status" } else { "--claude-status" };
    let command = status_command(program, option);
    let current = all.get("statusLine").filter(|s| !s.is_null()).map(|s| s["command"].as_str().unwrap_or(""));
    match current {
        Some(c) if c == command => return Connected::Already,
        Some(c) if !(c.ends_with(option) && c.contains("QuotaGlass")) => return Connected::Occupied,
        _ => {}
    }
    if all.get("disableAllHooks") == Some(&Value::Bool(true)) {
        return Connected::Occupied;
    }
    let mut line = json!({ "type": "command", "command": command });
    if agy { line["enabled"] = true.into() }
    all.insert("statusLine".into(), line);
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

#[cfg(test)]
mod desktop_tests {
    use super::*;

    #[test]
    fn desktop_and_cli_share_a_cooldown_and_one_reading() {
        let dir = env::temp_dir().join(format!("quota-hub-test-{}",std::process::id()));
        let file = dir.join("antigravity-desktop.json");
        let start = now();
        let read = |minutes: f64, cli: Vec<Quota>, success: bool| {
            read_antigravity(vec![cli], &file, start+minutes*MINUTE, |mark| {
                assert!(mark());
                if !success { return None }
                Some(json!({"response":{"groups":[{"displayName":"Gemini Models","buckets":[
                    {"window":"weekly","remainingFraction":0.58,"resetTime":start+DAY}
                ]}]}}))
            })
        };
        let first = read(0.0,vec![],true);
        assert_eq!(first.windows[0].id,"antigravity:Gemini Models:7d");
        assert_eq!(first.windows[0].remaining.round(),58.0);
        let cli = parse_antigravity(&json!({"quota":{"gemini-weekly":{"remaining_fraction":0.5,"reset_in_seconds":85000}}}),start+29.0*MINUTE);
        let cached = |minutes: f64| read_antigravity(vec![cli.clone()], &file, start+minutes*MINUTE, |_| panic!("unexpected hub request"));
        assert_eq!(cached(31.0).windows[0].remaining,50.0);
        assert_eq!(read(60.0,cli.clone(),false).status,"stale");
        assert_eq!(cached(89.0).windows[0].observed_at,start+29.0*MINUTE);
        assert_eq!(read(90.0,cli.clone(),true).status,"live");
        fs::remove_dir_all(dir).unwrap();
    }
}
