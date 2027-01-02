//! Read local files and the running Antigravity desktop hub.

use crate::plan::{epoch_ms, Banked, Quota};
use crate::resets::Provider;
use crate::when::{days_from_civil, local, now, parse_iso, HOUR, MINUTE};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::env;
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

const STALE: f64 = 15.0 * MINUTE;
/// Two refreshes at the same moment ask the Antigravity app only once.
const DESKTOP_INTERVAL: f64 = 5_000.0;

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

pub(crate) fn codex_limits(raw: &Value) -> Option<&Value> {
    // A pool map rules out falling back to some other service's default limits.
    let by_id = &raw["rateLimitsByLimitId"];
    let limits = if by_id.is_null() { &raw["rateLimits"] } else { &by_id["codex"] };
    (limits.is_object() && (limits["limitId"].is_null() || limits["limitId"] == "codex")).then_some(limits)
}

pub(crate) fn reconcile_codex(windows: &mut Vec<Quota>) {
    // Both slots can describe the same duration. Never choose between conflicting balances.
    if let [first, second] = windows.as_slice() {
        if first.id == second.id {
            let same = first.used == second.used && first.reset_at == second.reset_at;
            windows.truncate(if same { 1 } else { 0 });
        }
    }
}

// Match Number.isSafeInteger on both Codex inputs, including numbers written as 300.0.
fn codex_minutes(value: &Value) -> Option<i64> {
    let n = value.as_f64()?;
    (n > 0. && n.fract() == 0. && n <= 9_007_199_254_740_991.).then_some(n as i64)
}

pub(crate) fn codex_windows(limits: &Value, at: f64, accept: impl Fn(&Quota) -> bool) -> Vec<Quota> {
    let mut windows = ["primary", "secondary"]
        .into_iter()
        .filter_map(|key| {
            let w = &limits[key];
            // Legacy slots may omit the duration.
            let minutes = match &w["windowDurationMins"] {
                Value::Null => None,
                value => Some(codex_minutes(value)?),
            };
            let id = minutes.map_or(format!("codex:{key}"), |n| format!("codex:{n}"));
            Quota::new(id, &label(minutes, key), w["usedPercent"].as_f64(), epoch_ms(&w["resetsAt"]), minutes, at)
        })
        .filter(accept)
        .collect();
    reconcile_codex(&mut windows);
    windows
}

pub fn parse_codex(raw: &Value, at: f64) -> Vec<Quota> {
    codex_limits(raw).map(|limits| codex_windows(limits, at, |_| true)).unwrap_or_default()
}

fn manual_codex(raw: &Value, observed_at: f64, now: f64) -> Vec<Quota> {
    // An old slot may have expired since the file was written.
    codex_limits(raw).map(|limits| codex_windows(limits, observed_at, |w| w.reset_at > now)).unwrap_or_default()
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

/// A successful quota-format response is evidence even when its target group is absent.
fn antigravity_response(raw: &Value) -> bool {
    if raw["quota"].is_object() {return true;}
    let inner=if raw["command"]["name"]=="usage" { &raw["command"]["data"] } else {pick(raw,&["response","result"])};
    let inner=if inner.is_null() {raw} else {inner};
    let parsed:Value;
    let body=if let Some(text)=inner.as_str() {
        parsed=serde_json::from_str(text).unwrap_or_default(); &parsed
    } else {inner};
    body.is_array() || ["groups","quotas","limits","quotaLimits"].into_iter().any(|key|body[key].is_array())
}

fn quota_text(value:&Value)->Option<&str>{value.as_str().map(str::trim).filter(|v|!v.is_empty())}
fn normalized_quota_group(name:&str)->String{
    let lower=name.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    if lower=="gemini" {"gemini models".into()} else {lower}
}
fn inferred_minutes(window:&Value)->Option<i64>{
    let name=quota_text(window)?.to_lowercase().replace(['-','_']," ");
    match name.split_whitespace().collect::<Vec<_>>().join(" ").as_str(){
        "5h"|"five hour"|"five hours"|"5 hour"|"5 hours"=>Some(300),
        "weekly"|"7d"|"seven day"|"seven days"|"7 day"|"7 days"=>Some(10080),
        _=>None,
    }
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
            .filter_map(|g| Some((quota_text(&g["name"]).or_else(||quota_text(&g["displayName"]))?,g["buckets"].as_array()?)))
            .flat_map(|(name,buckets)|buckets.iter().map(move |b|(Some(name),b)))
            .collect()
    } else {
        let list = if body.is_array() { body } else { pick(body, &["quotas", "limits", "quotaLimits"]) };
        list.as_array().into_iter().flatten().map(|row| (None, row)).collect()
    };
    rows.into_iter()
        .filter_map(|(group, row)| {
            let identities=["modelGroup","group","model_group"].into_iter().filter_map(|k|quota_text(&row[k])).collect::<Vec<_>>();
            let group=group.or_else(||identities.first().copied())?;
            let normalized=normalized_quota_group(group);
            if identities.iter().any(|v|normalized_quota_group(v)!=normalized) {return None;}
            let inferred=inferred_minutes(&row["window"]);
            let mut minutes=None;
            for value in ["windowDurationMins","windowMinutes","window_minutes"].into_iter().filter_map(|k|row.get(k)){
                let n=value.as_f64().filter(|n|n.fract()==0.&&*n>0.&&*n<=9_007_199_254_740_991.)? as i64;
                if minutes.is_some_and(|old|old!=n)||inferred.is_some_and(|old|old!=n){return None;}
                minutes=Some(n);
            }
            let minutes=minutes.or(inferred);
            let label = match minutes {
                Some(10080) => "7d",
                Some(300) => "5h",
                _ => quota_text(&row["window"]).or_else(||quota_text(&row["limitName"]))?,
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

// Match usage's grouped Antigravity snapshot contract. Its generated_at is
// truncated to a whole second, while carried weekly observations can be older.
fn usage_antigravity_reset(w:&Value,generated:Option<f64>,agent_at:f64,observed:f64,minutes:i64,now:f64)->Option<f64>{
    if let Some(reset)=w.get("resets_at") {return epoch_ms(reset).filter(|r|r.is_finite()&&*r<=8.64e15)}
    let generated=generated.filter(|g|g.is_finite()&&*g>0.&&*g<=now&&agent_at<=*g+999.&&observed<=*g+999.)?;
    let seconds=w["resets_in_seconds"].as_f64().filter(|s|s.is_finite()&&*s>0.&&*s<=minutes as f64*60.)?;
    let end=generated+seconds*1000.;
    (end>now&&end<=observed+minutes as f64*MINUTE+999.).then_some(end)
}

/// The optional, separately installed `usage` tool fills in a source that cannot be read directly.
pub fn parse_usage_status(raw: &Value, now: f64) -> HashMap<&'static str, Provider> {
    let mut out = HashMap::new();
    if raw["schema_version"] != 1 {
        return out;
    }
    let generated=epoch_ms(&raw["generated_at"]);
    for (key, id) in [("claude-code", "claude"), ("codex", "codex"), ("antigravity", "antigravity")] {
        let agent = &raw["agents"][key];
        let Some(at) = epoch_ms(&agent["updated_at"]).filter(|at| *at <= now + MINUTE) else { continue };
        if agent["available"] != true {
            continue;
        }
        let grouped=id=="antigravity"&&agent["groups"].is_array();
        if grouped&&(!at.is_finite()||at<=0.||at>now) {continue;}
        let groups: Vec<&Value> = match agent["groups"].as_array() {
            Some(groups) if id == "antigravity" => groups.iter().collect(),
            _ => vec![agent],
        };
        let mut windows = Vec::new();
        for g in groups {
            let group = (!std::ptr::eq(g, agent)).then(|| ["name", "label", "id"].iter().filter_map(|k|g[*k].as_str()).find(|s|!s.trim().is_empty()).unwrap_or("group"));
            for (key, minutes, label) in [("five_hour", 300, "5h"), ("seven_day", 10080, "7d")] {
                let window_id = match id {
                    "claude" => format!("claude:{key}"),
                    "codex" => format!("codex:{minutes}"),
                    _ => format!("antigravity:{}:{label}", group.unwrap_or_default()),
                };
                let w=&g[key];
                let observed=if grouped&&w.get("updated_at").is_some(){
                    let Some(value)=epoch_ms(&w["updated_at"]) else {continue;}; value
                } else {at};
                if grouped&&(!observed.is_finite()||observed<=0.||observed>now) {continue;}
                let reset=if grouped {usage_antigravity_reset(w,generated,at,observed,minutes,now)} else {epoch_ms(&w["resets_at"])};
                if let Some(q) = Quota::new(window_id, label, w["used_percent"].as_f64(), reset, Some(minutes), observed).filter(|q| q.reset_at > now) {
                    windows.push(Quota { group: group.map(str::to_owned), ..q });
                }
            }
        }
        if !windows.is_empty() || id=="antigravity" && agent["groups"].is_array() {
            let status = if windows.is_empty() {"unavailable"} else if if grouped {windows.iter().any(|w|now-w.observed_at>=STALE)} else {now-at>STALE} {"stale"} else {"live"};
            let mut p=provider(id,status,windows);
            if id=="antigravity" {p.primary_observed_at=Some(at);}
            out.insert(id,p);
        }
    }
    out
}

pub fn provider(id: &str, status: &str, windows: Vec<Quota>) -> Provider {
    let name = match id {
        "codex" => "Codex",
        "claude" => "Claude Code",
        "gemini" => "Gemini",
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

/// Where the Claude app keeps its files, installed from the Store or not.
#[cfg(windows)]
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

/// One answer the Claude app got from its usage page and kept. The name of the file follows from the address,
/// so nothing else in there is looked at.
#[cfg(windows)]
fn desktop_entry(dir: &Path, key: &str) -> Option<Vec<Quota>> {
    let hash = crate::system::sha1(key.as_bytes())?;
    let name = format!("{:016x}_0", u64::from_le_bytes(hash[..8].try_into().ok()?));
    let path = dir.join("Cache/Cache_Data").join(name);
    let info = fs::metadata(&path).ok().filter(|m| m.len() <= 1 << 20)?;
    let at = info.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis() as f64;
    let bytes = fs::read(path).ok()?;
    if u32::from_le_bytes(bytes.get(12..16)?.try_into().ok()?) as usize != key.len() {
        return None;
    }
    claude_answer(bytes.get(24..)?.strip_prefix(key.as_bytes())?, at)
}

/// One answer of Claude's usage page.
#[cfg(any(windows, test))]
fn claude_answer(body: &[u8], at: f64) -> Option<Vec<Quota>> {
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

/// What the app itself wrote down last. Its notes hold only percentages, so the reset times come from `known`,
/// its answers that are still at hand. A window that is still open is the one the percentage is about.
#[cfg(any(windows, test))]
fn claude_noted(sample: &Value, known: &[Quota], now: f64) -> Vec<Quota> {
    let Some(at) = sample["t"].as_f64() else { return vec![] };
    [("five_hour", "fh", 300, "5h"), ("seven_day", "sd", 10080, "7d")].into_iter().filter_map(|(key, used, minutes, label)| {
        let id = format!("claude:{key}");
        let length = minutes as f64 * MINUTE;
        let open = known.iter().filter(|w| w.id == id && w.reset_at > now && at >= w.reset_at - length - MINUTE);
        let reset = open.map(|w| w.reset_at).max_by(f64::total_cmp);
        let noted = Quota::new(id, label, sample["u"][used].as_f64(), Some(reset.unwrap_or(at + length)), Some(minutes), at)?;
        Some(Quota { reset_unknown: reset.is_none(), ..noted })
    }).collect()
}

#[cfg(windows)]
fn claude_desktop(dir: &Path) -> Vec<Vec<Quota>> {
    let Some(history) = read_json::<Value>(&dir.join("plan-usage-history.json")) else { return vec![] };
    let Some(sample) = history["samples"].as_array().and_then(|rows| rows.last()) else { return vec![] };
    let Some(org) = sample["org"].as_str() else { return vec![] };
    if org.len() != 36 || !org.bytes().all(|c| c.is_ascii_hexdigit() || c == b'-') {
        return vec![];
    }
    let mut found: Vec<Vec<Quota>> = ["?via=plan&pace=1", "?cedar_ember=1&skip_spend=1", "?starry_waterfall=code_usage_band&skip_spend=1", ""]
        .into_iter().filter_map(|query| desktop_entry(dir, &format!("1/0/https://claude.ai/api/organizations/{org}/usage{query}")))
        .collect();
    // Newer apps keep their cache in a database, and lock it while they run.
    let answers = crate::cache::answers(&dir.join("Cache/Cache_Data"), &format!("/api/organizations/{org}/usage"));
    let kept = answers.iter().filter_map(|a| claude_answer(a, 0.0)).flatten();
    let known: Vec<Quota> = found.iter().flatten().cloned().chain(kept).collect();
    found.push(claude_noted(sample, &known, now()));
    found.retain(|rows| !rows.is_empty());
    found
}

/// What the usage tool saved for Antigravity.
fn valid_quota_flags(raw:&Value,key:&str)->bool{
    raw.get(key).is_none_or(|v|v.as_array().is_some_and(|rows|rows.iter().all(|v|quota_text(v).is_some())))
}
pub fn agy_cache(raw: &Value) -> Vec<Quota> {
    let Some(at) = epoch_ms(&raw["fetched_at"]) else { return vec![] };
    if !valid_quota_flags(raw,"carried_groups"){return vec![];}
    let contains = |list: &Value, item: &str| list.as_array().is_some_and(|rows| rows.iter().any(|v| v == item));
    let mut out = Vec::new();
    for group in raw["groups"].as_array().into_iter().flatten() {
        let Some(name) = group["name"].as_str().filter(|s| !s.trim().is_empty()) else { continue };
        if contains(&raw["carried_groups"], name)||!valid_quota_flags(group,"unknown_periods") { continue }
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

pub(crate) fn primary_antigravity_id(id:&str)->bool {
    let parts=id.split(':').collect::<Vec<_>>();
    parts.len()==3 && parts[0]=="antigravity" && (parts[1].eq_ignore_ascii_case("Gemini Models")||parts[1].eq_ignore_ascii_case("Gemini")) && matches!(parts[2],"5h"|"7d")
}

/// Keep only the explicitly identified Gemini pool used for Antigravity.
/// The older cache names the same pool "Gemini". Never combine aliases or other pools.
pub fn primary_antigravity(windows: &[Quota]) -> Vec<Quota> {
    let group = |w: &Quota, name: &str| {
        if let Some(g)=w.group.as_deref().filter(|g|!g.trim().is_empty()) {
            return g.split_whitespace().collect::<Vec<_>>().join(" ").eq_ignore_ascii_case(name);
        }
        let id=w.id.split(':').collect::<Vec<_>>();
        id.len()==3 && id[0]=="antigravity" && id[1].eq_ignore_ascii_case(name) && matches!(id[2],"5h"|"7d")
    };
    let name = if windows.iter().any(|w| group(w, "Gemini Models")) { "Gemini Models" } else { "Gemini" };
    let mut out = Vec::new();
    for (minutes,label) in [(300,"5h"),(10080,"7d")] {
        let mut rows = windows.iter().filter(|w| group(w,name) && w.duration_minutes==Some(minutes) && w.reset_at.is_finite() && w.reset_at>0. && w.observed_at.is_finite() && w.observed_at>0. && !w.reset_unknown && (0.0..=100.0).contains(&w.remaining));
        let Some(first)=rows.next() else {continue;};
        let mut best=first;
        let mut valid=true;
        for row in rows {
            if row.remaining!=first.remaining || row.reset_at!=first.reset_at || row.reset_unknown!=first.reset_unknown {
                valid=false; break;
            }
            if row.observed_at>best.observed_at {best=row;}
        }
        if valid && (0.0..=100.0).contains(&best.remaining) {
            let mut w=best.clone();
            w.id=format!("antigravity:Gemini Models:{label}");
            w.group=Some("Gemini Models".into());
            w.label=label.into(); w.used=100.-w.remaining;
            out.push(w);
        }
    }
    out
}

/// The newest of these readings that is still about the present.
fn newest(id: &str, sources: Vec<Vec<Quota>>, now: f64) -> Provider {
    let (mut windows, mut time) = (Vec::new(), 0.0);
    for mut rows in sources {
        rows.retain(|w| w.reset_at > now && w.observed_at > 0.0 && w.observed_at <= now + MINUTE);
        let read = latest_open(&rows, now);
        if read > time {
            (windows, time) = (rows, read);
        }
    }
    // The Claude app writes its percentages down every fifteen minutes.
    let stale = if id == "claude" { 2.0 * STALE } else { STALE };
    provider(id, if windows.is_empty() { "unavailable" } else if windows.iter().any(|w| now - w.observed_at >= stale) { "stale" } else { "live" }, windows)
}

pub(crate) fn latest_open(windows: &[Quota], now: f64) -> f64 {
    windows.iter().filter(|w| w.reset_at > now && w.observed_at <= now + MINUTE).map(|w| w.observed_at).fold(0.0, f64::max)
}

#[derive(Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct DesktopQuota {
    attempted_at: f64,
    #[serde(default)]
    attempt_id: Option<String>,
    #[serde(default)]
    observed_at: Option<f64>,
    windows: Vec<Quota>,
}

fn read_antigravity(
    mut sources: Vec<(Vec<Quota>, Option<f64>)>, file: &Path, now: f64,
    query: impl FnOnce(&mut dyn FnMut() -> bool) -> Option<Value>,
) -> Provider {
    let load=||read_json::<DesktopQuota>(file).unwrap_or_default();
    let paused=|at:f64|(0.0..DESKTOP_INTERVAL).contains(&(now-at));
    // The OS releases this lock on process exit. Hold it for cache I/O only.
    let lock=||{
        if let Some(dir)=file.parent(){fs::create_dir_all(dir).ok()?;}
        let f=File::options().write(true).create(true).truncate(false).open(file.with_extension("lock")).ok()?;
        f.try_lock().ok()?;
        Some(f)
    };
    let initial=load();
    if !paused(initial.attempted_at){
        static GENERATION:std::sync::atomic::AtomicU64=std::sync::atomic::AtomicU64::new(0);
        let id=format!("{}-{}-{}",std::process::id(),now.to_bits(),GENERATION.fetch_add(1,std::sync::atomic::Ordering::Relaxed));
        let mut marked=false;
        let raw=query(&mut ||{
            let Some(_lock)=lock() else{return false;};
            let mut saved=load();
            if marked||paused(saved.attempted_at){return false;}
            saved.attempted_at=now;
            saved.attempt_id=Some(id.clone());
            marked=write_json(file,&saved).is_ok();
            marked
        });
        if marked {
            if let (Some(raw),Some(_lock))=(raw.filter(antigravity_response),lock()){
                let mut saved=load();
                if saved.attempt_id.as_deref()==Some(id.as_str()){
                    saved.windows=parse_antigravity(&raw,now);
                    saved.windows.retain(|w|w.reset_at>now);
                    saved.observed_at=Some(now);
                    let _=write_json(file,&saved);
                }
            }
        }
    }
    // Re-read after the request: a later attempt may have committed while
    // ours was in flight, and must win both on disk and in the returned view.
    let cached=load();
    sources.push((cached.windows,cached.observed_at));
    let mut current=provider("antigravity","unavailable",vec![]);
    let mut latest=0.;
    for (mut rows,at) in sources {
        rows.retain(|w|w.reset_at>now && w.observed_at>0. && w.observed_at<=now+MINUTE);
        let Some(at)=at.filter(|at|at.is_finite() && *at>0. && *at<=now+MINUTE)
            .or_else(||Some(latest_open(&rows,now)).filter(|at|*at>0.)) else {continue;};
        if at>latest {
            latest=at;
            current=provider("antigravity",if rows.is_empty() {"unavailable"} else if rows.iter().any(|w|now-w.observed_at>=STALE) {"stale"} else {"live"},rows);
            current.primary_observed_at=Some(at);
        }
    }
    current
}

// Read only the visible usage cycles via Windows accessibility, never browser storage.
#[cfg(windows)]
fn gemini_windows(at: f64) -> Vec<Quota> {
    read_gemini_window(at, true)
}

#[cfg(windows)]
fn read_gemini_window(at: f64, retry: bool) -> Vec<Quota> {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};
    use windows_sys::{core::w, Win32::UI::WindowsAndMessaging::FindWindowW};
    // MainWindowHandle is zero while the desktop app is in the tray.
    let hwnd = unsafe { FindWindowW(w!("Chrome_WidgetWin_1"), w!("Gemini")) };
    if hwnd.is_null() { return vec![] }
    let Some(root) = env::var_os("SystemRoot") else { return vec![] };
    let shell = PathBuf::from(root).join("System32/WindowsPowerShell/v1.0/powershell.exe");
    let Ok(mut child) = Command::new(shell)
        .args(["-NoProfile", "-NonInteractive", "-Command", include_str!("gemini.ps1")])
        .env("QG_GEMINI_HWND", (hwnd as usize).to_string())
        .creation_flags(0x08000000).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()
        else { return vec![] };
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if started.elapsed() < Duration::from_secs(32) => std::thread::sleep(Duration::from_millis(50)),
            _ => { let _ = child.kill(); let _ = child.wait(); return vec![]; }
        }
    }
    let Ok(output) = child.wait_with_output() else { return vec![] };
    if retry && output.status.code() == Some(3) && started.elapsed() < Duration::from_secs(20) {
        std::thread::sleep(Duration::from_millis(500));
        return read_gemini_window(at, false);
    }
    if !output.status.success() { return vec![] }
    parse_gemini(&String::from_utf8_lossy(&output.stdout), at)
}

#[cfg(any(windows, test))]
fn parse_gemini(text: &str, at: f64) -> Vec<Quota> {
    text.lines().filter_map(|line| {
        let mut fields = line.split_whitespace();
        let mins = fields.next()?.parse::<i64>().ok()?;
        let used = fields.next()?.parse::<f64>().ok()?;
        let reset = fields.next()?.parse::<f64>().ok()?;
        if !matches!(mins, 300 | 10080) || reset <= at || reset > at + (mins + 2) as f64 * MINUTE { return None }
        Quota::new(format!("gemini:{mins}"), if mins == 300 { "5h" } else { "7d" }, Some(used), Some(reset), Some(mins), at)
    }).collect()
}

pub fn cached_gemini(old: &Provider, now: f64) -> Provider {
    let mut cache = newest("gemini", vec![old.windows.clone()], now);
    if old.status == "stale" && !cache.windows.is_empty() { cache.status = "stale".into() }
    cache
}

pub fn read_providers(recent: &[Quota], now: f64, query_gemini: bool) -> Vec<Provider> {
    let usage = home().join(".usage");
    let file = |path: PathBuf| read_json::<Value>(&path).unwrap_or_default();
    let mut snapshots = parse_usage_status(&file(usage.join("quota_snapshot.json")), now);
    let mut snapshot = |id: &str| snapshots.remove(id).map(|p| p.windows).unwrap_or_default();
    let latest = latest_open(recent, now);
    let mut logged: Vec<Quota> = Vec::new();
    for w in recent.iter().filter(|w| w.observed_at == latest) {
        logged.retain(|old| old.id != w.id);
        logged.push(w.clone());
    }
    let raw = file(data_dir().join("codex-status.json"));
    let at = epoch_ms(&raw["observedAt"]).unwrap_or_default();
    let local = manual_codex(&raw, at, now);
    let manual_wins = latest_open(&local, now) > latest_open(&logged, now);
    let snap = snapshot("codex");
    #[cfg(windows)]
    let local_at = latest_open(&logged,now).max(latest_open(&local,now)).max(latest_open(&snap,now));
    #[cfg(windows)]
    let account = crate::codex::read(now, local_at);
    #[cfg(windows)]
    let account_at=latest_open(&account.windows,now);
    let mut candidates=vec![logged,local,snap];
    #[cfg(windows)]
    candidates.push(account.windows.clone());
    let mut codex = newest("codex", candidates, now);
    if manual_wins && codex.status == "live" && codex.windows[0].observed_at == at {
        codex.banked = parse_banked(&raw);
    }
    #[cfg(windows)]
    if codex.status == "live" && codex.banked.is_none() && account_at>local_at && codex.windows[0].observed_at==account_at {
        codex.banked=account.banked();
    }

    let saved = read_json::<LocalStatus>(&status_file(false)).map(|s| s.windows).unwrap_or_default();
    let hook = file(claude_settings().with_file_name("usage-status.json"));
    let mut claude = vec![saved, parse_claude(&hook, epoch_ms(&hook["_received_at_ts"]).unwrap_or_default())];
    #[cfg(windows)]
    for dir in claude_desktop_dirs() {
        claude.extend(claude_desktop(&dir));
    }
    claude.push(snapshot("claude"));
    let local_anti=read_json::<LocalStatus>(&status_file(true)).map(|s|(s.windows,Some(s.observed_at))).unwrap_or_default();
    let raw_cache=file(usage.join("agy_quota_cache.json"));
    let cache_at=raw_cache["groups"].is_array().then(||epoch_ms(&raw_cache["fetched_at"])).flatten();
    let snap=snapshots.remove("antigravity").map(|p|(p.windows,p.primary_observed_at)).unwrap_or_default();
    let anti=vec![local_anti,(agy_cache(&raw_cache),cache_at),snap];
    let antigravity = read_antigravity(anti, &data_dir().join("antigravity-desktop.json"), now, |_mark| {
        #[cfg(windows)]
        { crate::antigravity::desktop_quota(_mark) }
        #[cfg(not(windows))]
        { None }
    });
    let mut providers = vec![codex, newest("claude", claude, now), antigravity];
    #[cfg(windows)]
    if query_gemini && env::var_os("LOCALAPPDATA").is_some_and(|dir| PathBuf::from(dir).join("Google/Gemini").is_dir()) {
        providers.push(newest("gemini", vec![gemini_windows(now)], now));
    }
    providers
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
    let mut bytes = Vec::new();
    for (_, path) in files {
        let _ = read_codex_log(&path, cutoff, now, &mut bytes, &mut out);
    }
    out
}

fn read_codex_log(path: &Path, cutoff: f64, now: f64, bytes: &mut Vec<u8>, out: &mut Vec<Quota>) -> io::Result<()> {
    const TAIL: u64 = 512 * 1024;
    let mut file = File::open(path)?;
    let len = file.metadata()?.len();
    let skipped = len.saturating_sub(TAIL);
    file.seek(SeekFrom::Start(skipped))?;
    bytes.resize((len - skipped) as usize, 0);
    file.read_exact(bytes)?;
    // Skip a partial first line and decode only quota events.
    let mut start = if skipped > 0 { memchr::memchr(b'\n', bytes).map_or(bytes.len(), |i| i + 1) } else { 0 };
    let token = memchr::memmem::Finder::new(b"\"token_count\"");
    let mut slots = Vec::with_capacity(2);
    while let Some(hit) = token.find(&bytes[start..]) {
        let from = memchr::memrchr(b'\n', &bytes[start..start + hit]).map_or(start, |i| start + i + 1);
        start = memchr::memchr(b'\n', &bytes[start + hit..]).map_or(bytes.len(), |i| start + hit + i + 1);
        let line = &bytes[from..start];
        if memchr::memmem::find(line, b"\"rate_limits\"").is_none() {
            continue;
        }
        let Ok(entry) = serde_json::from_slice::<Value>(line) else { continue };
        let limits = &entry["payload"]["rate_limits"];
        if entry["type"] != "event_msg" || entry["payload"]["type"] != "token_count" || limits["limit_id"] != "codex" {
            continue;
        }
        let Some(at) = entry["timestamp"].as_str().and_then(parse_iso).filter(|t| (cutoff..=now).contains(t)) else { continue };
        for key in ["primary", "secondary"] {
            let w = &limits[key];
            let Some(minutes) = codex_minutes(&w["window_minutes"]) else { continue };
            if let Some(mut quota) = Quota::new(
                format!("codex:{minutes}"), &label(Some(minutes), key),
                w["used_percent"].as_f64(), epoch_ms(&w["resets_at"]), Some(minutes), at,
            ) {
                quota.membership = match limits["plan_type"].as_str() {
                    Some("plus") => Some("Plus"),
                    Some("pro") => Some("Pro"),
                    Some("go") => Some("Go"),
                    Some("business") => Some("Business"),
                    Some("enterprise") => Some("Enterprise"),
                    Some("edu") => Some("Edu"),
                    _ => None,
                }.map(str::to_owned);
                slots.push(quota);
            }
        }
        // Reconcile only this event. Keep expired history unless it competes with a live slot.
        if let [first, second] = slots.as_slice() {
            if first.id == second.id && (first.reset_at > now || second.reset_at > now) {
                slots.retain(|q| q.reset_at > now);
            }
        }
        reconcile_codex(&mut slots);
        out.append(&mut slots);
    }
    Ok(())
}

// ---- Claude Code status line ----

/// Claude Code runs this after a reply and shows the line it prints.
pub fn status_line(agy: bool) -> String {
    let mut text = String::new();
    let unavailable = || "Quota unavailable".to_owned();
    if io::stdin().take(1 << 20).read_to_string(&mut text).is_err() {
        return unavailable();
    }
    let at = now();
    let parse = if agy { parse_antigravity } else { parse_claude };
    let raw=serde_json::from_str(text.trim_start_matches('\u{feff}')).unwrap_or_default();
    let mut windows=parse(&raw,at);
    windows.retain(|w|w.reset_at>at);
    if windows.is_empty() {
        if agy && antigravity_response(&raw) {
            let _=write_json(&status_file(true),&LocalStatus{observed_at:at,windows});
        }
        return unavailable();
    }
    let line = windows.iter().map(|w| {
        let group = w.group.as_ref().map(|name| format!("{name} ")).unwrap_or_default();
        format!("{group}{} {}% left", w.label, w.remaining.round())
    }).collect::<Vec<_>>().join(" · ");
    // Rewriting on every reply would be wasteful, but an unchanged reading must still count as fresh.
    let fresh = |old: &LocalStatus| {
        (0.0..5.0 * MINUTE).contains(&(at-old.observed_at))
            && old.observed_at>0.
            && old.windows.iter().all(|w|!w.reset_unknown&&w.reset_at>at&&w.observed_at>0.&&w.observed_at<=at)
            && old.windows.iter().map(|w| (&w.id,&w.label,w.used,w.remaining,w.reset_at,w.duration_minutes,&w.group)).eq(
                windows.iter().map(|w| (&w.id,&w.label,w.used,w.remaining,w.reset_at,w.duration_minutes,&w.group)))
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
    fn every_refresh_asks_the_running_desktop_app() {
        let dir = env::temp_dir().join(format!("quota-hub-test-{}", std::process::id()));
        let file = dir.join("antigravity-desktop.json");
        let start = now();
        // The hub answers with this share, or fails to.
        let read = |seconds: f64, share: Option<f64>| {
            read_antigravity(vec![], &file, start + seconds * 1000.0, |mark| {
                assert!(mark());
                Some(json!({ "response": { "groups": [{ "displayName": "Gemini Models", "buckets": [
                    { "window": "weekly", "remainingFraction": share?, "resetTime": start + 24.0 * HOUR }
                ] }] } }))
            })
        };
        let seen = |p: &Provider| (p.windows[0].remaining.round(), p.status.clone());
        assert_eq!(read(0.0, Some(0.98)).windows[0].id, "antigravity:Gemini Models:7d");
        // A reading a few seconds old is still live, and is replaced all the same.
        assert_eq!(seen(&read(6.0, Some(0.9))), (90.0, "live".into()));
        // Twice at the same moment is once too often.
        let again = read_antigravity(vec![], &file, start + 8_000.0, |_| panic!("asked twice at once"));
        assert_eq!(seen(&again), (90.0, "live".into()));
        // Without an answer the last one stays, and is old after a quarter of an hour.
        assert_eq!(seen(&read(12.0, None)), (90.0, "live".into()));
        assert_eq!(seen(&read(6.0 + 15.0 * 60.0, None)), (90.0, "stale".into()));
        assert_eq!(seen(&read(20.0 * 60.0, Some(0.4))), (40.0, "live".into()));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn confirmed_empty_desktop_response_blocks_older_cache_even_when_hub_closes() {
        let dir=env::temp_dir().join(format!("quota-hub-empty-{}",std::process::id()));
        let file=dir.join("antigravity-desktop.json");
        let start=now();
        let rows=parse_antigravity(&json!({"quota":{"gemini-weekly":{"remaining_fraction":1.,"reset_in_seconds":85000}}}),start-MINUTE);
        let get=|at,reply|read_antigravity(vec![(rows.clone(),None)],&file,at,|mark| {
            assert!(mark()); reply
        });
        let empty=get(start,Some(json!({"response":{"groups":[]}})));
        assert!(empty.windows.is_empty());
        assert_eq!(empty.primary_observed_at,Some(start));
        let closed=get(start+6000.,None);
        assert!(closed.windows.is_empty());
        assert_eq!(closed.primary_observed_at,Some(start));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn earlier_desktop_response_cannot_replace_a_newer_attempt() {
        let dir=env::temp_dir().join(format!("quota-hub-race-{}",std::process::id()));
        let file=dir.join("antigravity-desktop.json");
        let start=now();
        let raw=|remaining:f64|json!({"groups":[{"name":"Gemini Models","buckets":[{"window":"5h","remainingFraction":remaining,"resetAt":start+HOUR}]}]});
        let earlier=read_antigravity(vec![],&file,start,|mark|{
            assert!(mark());
            let later=read_antigravity(vec![],&file,start+6000.,|mark|{
                assert!(mark());
                Some(raw(0.85))
            });
            assert_eq!(later.windows[0].remaining,85.);
            Some(raw(0.50))
        });
        assert_eq!(earlier.windows[0].remaining,85.);
        let disk=read_json::<DesktopQuota>(&file).unwrap();
        assert_eq!(disk.attempted_at,start+6000.);
        assert_eq!(disk.observed_at,Some(start+6000.));
        assert_eq!(disk.windows[0].remaining,85.);
        // A future cache attempt does not prevent polling after clock rollback.
        let rollback=read_antigravity(vec![],&file,start-1000.,|mark|{
            assert!(mark());
            Some(raw(0.7))
        });
        assert_eq!(rollback.windows[0].remaining,70.);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_newer_reading_from_the_command_line_wins_when_the_desktop_app_is_closed() {
        let file = env::temp_dir().join(format!("quota-hub-none-{}.json", std::process::id()));
        let start = now();
        let cli = |share: f64, at: f64| parse_antigravity(&json!({ "quota": { "gemini-weekly": { "remaining_fraction": share, "reset_in_seconds": 85000 } } }), at);
        let read = read_antigravity(vec![(cli(0.8, start - MINUTE),None), (cli(0.7, start),None)], &file, start, |_| None);
        assert_eq!((read.windows[0].remaining.round(), read.status.as_str()), (70.0, "live"));
        // Nothing was asked, so nothing is written down.
        assert!(!file.exists());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manual_codex_rejects_malformed_durations_without_losing_a_valid_sibling() {
        let now = 1_798_000_000_000.;
        let read = |a: &Value, b: &Value| manual_codex(&json!({"rateLimits":{"primary":a,"secondary":b}}), now, now);
        let slot = |minutes: Value, used| json!({"usedPercent":used,"windowDurationMins":minutes,"resetsAt":now+HOUR});
        let valid = slot(json!(300), 25);
        for n in [json!(-300),json!(0),json!(0.5),json!("300"),json!(false),json!({}),json!([]),json!(1_i64 << 53)] {
            let bad = slot(n, 0);
            assert!(read(&bad, &Value::Null).is_empty());
            for rows in [read(&valid, &bad),read(&bad, &valid)] {
                assert_eq!(rows.len(),1);
                assert_eq!((rows[0].id.as_str(),rows[0].remaining),("codex:300",75.));
            }
        }
        let legacy = json!({"usedPercent":25,"resetsAt":now+HOUR});
        let rows = read(&legacy, &slot(Value::Null, 10));
        assert_eq!(rows.iter().map(|q| q.id.as_str()).collect::<Vec<_>>(), ["codex:primary","codex:secondary"]);
        assert_eq!(read(&slot(json!(60),25), &Value::Null)[0].id, "codex:60");
        assert_eq!(read(&slot(json!(300.0),25), &Value::Null)[0].id, "codex:300");
    }

    #[test]
    fn manual_codex_ignores_expired_slots_before_reconciling_the_current_balance() {
        let now = 1_798_000_000_000.;
        let at = now - 2. * MINUTE;
        let slot = |used, reset| json!({"usedPercent":used,"windowDurationMins":300,"resetsAt":reset});
        let live = slot(25, now + MINUTE);
        let expired = slot(99, now - MINUTE);
        let read = |a: &Value, b: &Value| manual_codex(&json!({"rateLimits":{"primary":a,"secondary":b}}), at, now);
        for rows in [read(&live, &expired), read(&expired, &live), read(&live, &slot(99, now))] {
            assert_eq!(rows.len(), 1);
            assert_eq!((rows[0].remaining, rows[0].observed_at), (75., at));
        }
        assert!(read(&live, &slot(99, now + 1000.)).is_empty());
    }

    #[test]
    fn manual_codex_imports_require_the_right_pool_and_unambiguous_windows() {
        let now = 1_798_000_000_000.;
        let window = |minutes, used| json!({"windowDurationMins":minutes,"usedPercent":used,"resetsAt":now+HOUR});
        let primary = window(300, 0);
        let read = |raw| parse_codex(&raw, now);
        assert!(read(json!({"rateLimits":{"limitId":"other","primary":primary}})).is_empty());
        assert!(read(json!({"rateLimitsByLimitId":{"other":{}},"rateLimits":{"primary":primary}})).is_empty());
        assert!(read(json!({"rateLimitsByLimitId":{"codex":{"limitId":"other","primary":primary}}})).is_empty());
        assert_eq!(read(json!({"rateLimits":{"primary":primary}}))[0].remaining,100.);
        assert_eq!(read(json!({"rateLimits":{"primary":primary,"secondary":primary}})).len(),1);
        assert!(read(json!({"rateLimits":{"primary":primary,"secondary":window(300,99)}})).is_empty());
        let mut later = primary.clone();
        later["resetsAt"] = json!(now+2.*HOUR);
        assert!(read(json!({"rateLimits":{"primary":primary,"secondary":later}})).is_empty());
        let both = read(json!({"rateLimitsByLimitId":{"codex":{"primary":primary,"secondary":window(10080,40)}}}));
        assert_eq!(both.iter().map(|q| q.remaining).collect::<Vec<_>>(), [100.,60.]);
    }

    #[test]
    fn codex_log_reconciles_slots_per_event_before_building_history() {
        let path = env::temp_dir().join(format!("quota-tail-pair-{}.jsonl", std::process::id()));
        let stamp = "2026-12-24T12:00:00Z";
        let now = parse_iso(stamp).unwrap();
        let slot = |used: i32, until: f64, minutes: i64| json!({
            "window_minutes":minutes, "used_percent":used, "resets_at":now+until
        });
        let event = |at: &str, a: &Value, b: &Value| json!({"timestamp":at, "type":"event_msg",
            "payload":{"type":"token_count","rate_limits":{"limit_id":"codex","primary":a,"secondary":b}}});
        let read = |lines: String| {
            fs::write(&path, lines).unwrap();
            let mut out = Vec::new();
            read_codex_log(&path, now - HOUR, now, &mut Vec::new(), &mut out).unwrap();
            out.into_iter().map(|w| (w.observed_at, w.duration_minutes.unwrap(), w.used)).collect::<Vec<_>>()
        };
        let valid = slot(25, MINUTE, 300);
        let one = [(now, 300, 25.)];
        // Preserve the numeric spelling in the log, including the decimal point.
        let raw = |minutes: &str, other: &Value| {
            let mut primary = slot(99, MINUTE, 300);
            primary["window_minutes"] = json!("DURATION");
            event(stamp, &primary, other).to_string().replace(r#""DURATION""#, minutes)
        };
        assert!(read(raw("300.0", &slot(0, MINUTE, 300))).is_empty());
        assert_eq!(read(raw("300.0", &Value::Null)), [(now, 300, 99.)]);
        for invalid in ["9007199254740992", "300.5", "0", "-300", "null", r#""300""#] {
            assert_eq!(read(raw(invalid, &valid)), one);
        }
        assert_eq!(read(raw("9007199254740991", &Value::Null)), [(now, 9_007_199_254_740_991, 99.)]);
        for other in [slot(99, MINUTE, 300), slot(25, 2.*MINUTE, 300)] {
            assert!(read(event(stamp, &valid, &other).to_string()).is_empty());
            assert!(read(event(stamp, &other, &valid).to_string()).is_empty());
        }
        let identical = event(stamp, &valid, &valid);
        assert_eq!(read(identical.to_string()), one);
        for expired in [slot(99, -1., 300), slot(99, 0., 300)] {
            assert_eq!(read(event(stamp, &expired, &valid).to_string()), one);
            assert_eq!(read(event(stamp, &valid, &expired).to_string()), one);
        }
        let separate = event(stamp, &valid, &slot(99, -1., 10080));
        assert_eq!(read(separate.to_string()), [one[0], (now, 10080, 99.)]);
        let earlier = event("2026-12-24T11:59:59Z", &slot(10, MINUTE, 300), &slot(20, MINUTE, 10080));
        assert_eq!(read(format!("{earlier}\n{identical}")), [(now-1000., 300, 10.), (now-1000., 10080, 20.), one[0]]);
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn codex_log_reuses_bytes_and_skips_partial_lines() {
        let path = env::temp_dir().join(format!("quota-tail-{}.jsonl", std::process::id()));
        let stamp = "2026-12-24T12:00:00Z";
        let at = parse_iso(stamp).unwrap();
        let event = json!({"timestamp": stamp, "type": "event_msg", "payload": {"type": "token_count",
            "rate_limits": {"limit_id": "codex", "plan_type": "plus", "primary": {"window_minutes": 300,
                "used_percent": 10, "resets_at": at + HOUR}}}});
        let (mut bytes, mut out) = (vec![], vec![]);
        fs::write(&path, format!("{}\n{event}\n{event}", "测".repeat(180_000))).unwrap();
        read_codex_log(&path, at - HOUR, at, &mut bytes, &mut out).unwrap();
        fs::write(&path, "unrelated").unwrap();
        read_codex_log(&path, at - HOUR, at, &mut bytes, &mut out).unwrap();
        fs::remove_file(path).unwrap();
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].used, 10.0);
        assert_eq!(out[0].membership.as_deref(), Some("Plus"));
    }

    #[test]
    fn cached_gemini_keeps_the_original_time_and_expires_each_cycle() {
        let old = provider("gemini", "live", parse_gemini("300 20 60000\n10080 30 1800000", 1000.0));
        let cache = cached_gemini(&old, 70000.0);
        assert_eq!(cache.windows.len(), 1);
        assert_eq!(cache.windows[0].observed_at, 1000.0);
        assert_eq!(cached_gemini(&cache, 1000000.0).status, "stale");
        assert!(cached_gemini(&cache, 1800000.0).windows.is_empty());
    }

    #[test]
    fn gemini_shows_remaining_and_rejects_invalid_rows() {
        let rows = parse_gemini("300 25 60000\n10080 0 180000\n300 101 20000\n300 10 0", 1000.0);
        assert_eq!(rows.iter().map(|q| q.remaining).collect::<Vec<_>>(), [75.0, 100.0]);
    }

    #[test]
    fn antigravity_primary_pool_is_explicit_complete_and_order_independent() {
        let at=1_798_122_000_000.;
        let raw=json!({"response":{"groups":[
            {"displayName":"Claude and GPT models","buckets":[
                {"window":"weekly","remainingFraction":0.5,"resetAt":at+600000000.},
                {"window":"5h","remainingFraction":0.3,"resetAt":at+9000000.}]},
            {"displayName":"Gemini Models","buckets":[
                {"window":"weekly","remainingFraction":1.0,"resetAt":at+500000000.},
                {"window":"5h","remainingFraction":1.0,"resetAt":at+7000000.}]}
        ]}});
        let all=parse_antigravity(&raw,at);
        assert_eq!(all.len(),4);
        let primary=primary_antigravity(&all);
        assert_eq!(primary.iter().map(|w|(w.remaining,w.reset_at)).collect::<Vec<_>>(),[(100.,at+7000000.),(100.,at+500000000.)]);
        let mut reversed=all.clone(); reversed.reverse();
        assert_eq!(primary_antigravity(&reversed),primary);
        let only_other:Vec<_>=all.iter().filter(|w|w.group.as_deref()!=Some("Gemini Models")).cloned().collect();
        assert!(primary_antigravity(&only_other).is_empty());
        let mut partial=all.clone(); partial.retain(|w| w.group.as_deref()!=Some("Gemini Models")||w.duration_minutes==Some(300));
        assert_eq!(primary_antigravity(&partial).len(),1);
        let mut ambiguous=all.clone(); let mut duplicate=primary[1].clone(); duplicate.remaining=90.; ambiguous.push(duplicate);
        assert_eq!(primary_antigravity(&ambiguous),vec![primary[0].clone()]);
        for bad in [Quota{reset_unknown:true,..primary[1].clone()},Quota{reset_at:f64::NAN,..primary[1].clone()},Quota{observed_at:f64::NAN,..primary[1].clone()},Quota{reset_at:0.,..primary[1].clone()},Quota{observed_at:0.,..primary[1].clone()}] {
            assert_eq!(primary_antigravity(&[primary[0].clone(),bad]),vec![primary[0].clone()]);
        }
        let mut legacy=primary.clone(); for w in &mut legacy {w.group=Some("Gemini".into());}
        assert_eq!(primary_antigravity(&legacy),primary);
        let mut mixed=partial.clone(); mixed.extend(legacy);
        assert_eq!(primary_antigravity(&mixed),vec![primary[0].clone()]);
        let cli=parse_antigravity(&json!({"quota":{
            "gemini-weekly":{"remaining_fraction":1.,"reset_in_seconds":500000},
            "gemini-5h":{"remaining_fraction":1.,"reset_in_seconds":7000},
            "3p-weekly":{"remaining_fraction":0.5,"reset_in_seconds":600000}
        }}),at);
        assert_eq!(primary_antigravity(&cli),primary);
    }

    #[test]
    fn grouped_antigravity_rejects_untrusted_pool_and_duration_metadata() {
        let at=1_798_122_000_000.;
        let bucket=json!({"window":"5h","remainingFraction":0.9,"resetAt":at+HOUR});
        for parent in [json!({"name":["Claude and GPT Models"]}),json!({}),json!({"name":"Claude and GPT Models"})]{
            for k in ["group","modelGroup","model_group"]{
                let mut group=parent.clone();
                let mut child=bucket.clone();
                child[k]="Gemini Models".into();
                group["buckets"]=json!([child]);
                assert!(primary_antigravity(&parse_antigravity(&json!({"groups":[group]}),at)).is_empty());
            }
        }
        for invalid in [json!("10080"),json!(10080),json!(0),json!(-1),json!({}),Value::Null]{
            let mut child=bucket.clone(); child["windowDurationMins"]=invalid;
            assert!(parse_antigravity(&json!({"groups":[{"name":"Gemini Models","buckets":[child]}]}),at).is_empty());
        }
        let mut child=bucket.clone();child["windowDurationMins"]=300.into();child["windowMinutes"]=10080.into();
        assert!(parse_antigravity(&json!({"groups":[{"name":"Gemini Models","buckets":[child]}]}),at).is_empty());
        let mut child=bucket.clone();child["window"]="one_hour".into();
        assert!(primary_antigravity(&parse_antigravity(&json!({"groups":[{"name":"Gemini Models","buckets":[child]}]}),at)).is_empty());
        let mut child=bucket.clone();child["modelGroup"]="Gemini".into();child["windowDurationMins"]=300.into();
        assert_eq!(parse_antigravity(&json!({"groups":[{"name":"","displayName":"Gemini Models","buckets":[child]}]}),at)[0].remaining,90.);
    }

    #[test]
    fn malformed_antigravity_cache_flags_do_not_claim_known_quota() {
        let at=1_798_122_000_000.;
        let group=json!({"name":"Gemini Models","five_hour":{"remaining_percent":75,"resets_at":at+HOUR}});
        for invalid in [json!("session"),json!(true),json!({}),json!([1]),Value::Null]{
            let mut raw=json!({"fetched_at":at,"groups":[group.clone()]});
            raw["carried_groups"]=invalid.clone();
            assert!(agy_cache(&raw).is_empty());
            let mut child=group.clone();child["unknown_periods"]=invalid;
            assert!(agy_cache(&json!({"fetched_at":at,"groups":[child]})).is_empty());
        }
        assert_eq!(agy_cache(&json!({"fetched_at":at,"groups":[group]}))[0].remaining,75.);
    }

    #[test]
    fn a_saved_antigravity_reading_leaves_out_what_it_does_not_know() {
        let at = "2026-12-24T12:00:00Z";
        let raw = json!({ "fetched_at": at, "carried_groups": ["Old"], "groups": [
            { "name": "Gemini", "five_hour": { "remaining_percent": 60, "resets_at": "2026-12-24T14:00:00Z" },
              "weekly": { "remaining_percent": 30, "resets_at": "2026-12-28T12:00:00Z" }, "unknown_periods": ["weekly"] },
            { "name": "Old", "five_hour": { "remaining_percent": 1, "resets_at": "2026-12-24T14:00:00Z" } },
        ] });
        let windows = agy_cache(&raw);
        assert_eq!(windows.len(), 1);
        assert_eq!((windows[0].remaining, windows[0].minutes(), windows[0].observed_at), (60.0, 300, parse_iso(at).unwrap()));
    }

    #[test]
    fn the_newest_reading_that_still_counts_wins() {
        let now = 1_798_122_000_000.0;
        let window = |used, reset, at| vec![Quota::new("claude:seven_day".into(), "7d", Some(used), Some(reset), Some(10080), at).unwrap()];
        let (old, new) = (window(10.0, now + 9e6, now - 60.0 * MINUTE), window(20.0, now + 9e6, now - MINUTE));
        let over = window(30.0, now - 1.0, now);
        let p = newest("claude", vec![old.clone(), over.clone(), new], now);
        assert_eq!((&*p.status, p.windows[0].used), ("live", 20.0));
        assert_eq!(newest("claude", vec![over.clone(), old], now).status, "stale");
        assert_eq!(newest("claude", vec![over], now).status, "unavailable");
    }

    #[test]
    fn the_claude_app_noted_percentages() {
        let now = parse_iso("2026-12-25T03:43:00Z").unwrap();
        let sample = json!({ "t": now - 7.0 * MINUTE, "org": "", "u": { "fh": 44, "sd": 41 } });
        let older = br#"{"five_hour":{"utilization":12,"resets_at":"2026-12-25T02:00:00Z"},"seven_day":{"utilization":35,"resets_at":"2026-12-31T03:00:00Z"}}"#;
        let newer = br#"{"five_hour":{"utilization":40,"resets_at":"2026-12-25T07:00:00Z"},"seven_day":null}"#;
        let read = |answers: &[&[u8]]| {
            let known: Vec<Quota> = answers.iter().filter_map(|a| claude_answer(a, 0.0)).flatten().collect();
            claude_noted(&sample, &known, now).into_iter().map(|w| (w.remaining, w.known_reset())).collect::<Vec<_>>()
        };
        let (soon, thursday) = (parse_iso("2026-12-25T07:00:00Z"), parse_iso("2026-12-31T03:00:00Z"));
        assert_eq!(read(&[older, newer]), [(56.0, soon), (59.0, thursday)]);
        assert_eq!(read(&[older]), [(56.0, None), (59.0, thursday)]);
        assert_eq!(read(&[]), [(56.0, None), (59.0, None)]);
    }

    /// The Claude app is a browser, and this is how it keeps one answer.
    #[cfg(windows)]
    #[test]
    fn the_claude_app_left_its_last_answer() {
        let dir = env::temp_dir().join(format!("quotaglass-claude-{}", std::process::id()));
        fs::create_dir_all(dir.join("Cache/Cache_Data")).unwrap();
        let org = "00000000-0000-4000-8000-000000000000";
        fs::write(dir.join("plan-usage-history.json"), json!({ "samples": [{ "org": org }] }).to_string()).unwrap();
        let key = format!("1/0/https://claude.ai/api/organizations/{org}/usage");
        let hash = crate::system::sha1(key.as_bytes()).unwrap();
        let mut entry = vec![0u8; 24];
        entry[12..16].copy_from_slice(&(key.len() as u32).to_le_bytes());
        entry.extend(key.as_bytes());
        entry.extend(br#"{"five_hour":{"utilization":22,"resets_at":"2026-12-24T14:00:00Z"},"seven_day":null}more"#);
        fs::write(dir.join(format!("Cache/Cache_Data/{:016x}_0", u64::from_le_bytes(hash[..8].try_into().unwrap()))), entry).unwrap();
        let found = claude_desktop(&dir);
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!((found.len(), found[0].len(), found[0][0].remaining), (1, 1, 78.0));
    }
}
