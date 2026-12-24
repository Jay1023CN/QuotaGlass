//! Independent release channel selection. No network or user credentials in this module.
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const REPO: &str = "Jay1023CN/QuotaGlass";
pub const ASSET: &str = "QuotaGlass-windows-x64.exe";
pub const SUMS: &str = "SHA256SUMS-windows.txt";
pub const MAX_EXE_BYTES: u64 = 32 * 1024 * 1024;
pub const MAX_SUM_BYTES: u64 = 64 * 1024;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Candidate {
    pub tag: String,
    pub notes: String,
    pub digest: String,
    pub size: u64,
    pub sums_digest: String,
    pub sums_size: u64,
}

/// The same tag may be re-published with different bytes. A prompt or deferral
/// applies to the exact verified candidate, never to an unrelated future asset.
pub fn identity(c: &Candidate) -> String { format!("{}:{}", c.tag, c.digest) }

pub fn automatic_offer(c: &Candidate, enabled: bool, skipped: Option<&str>, deferred: Option<&str>, prompted: Option<&str>) -> bool {
    let key = identity(c);
    enabled && skipped != Some(c.tag.as_str()) && deferred != Some(key.as_str()) && prompted != Some(key.as_str())
}

pub fn version(s: &str) -> Option<(u32, u32, u32)> {
    let mut parts = s.split('.');
    fn n(s: &str) -> Option<u32> {
        if s.is_empty() || s.len() > 10 || (s.len() > 1 && s.starts_with('0')) || !s.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        s.parse().ok()
    }
    let v = (n(parts.next()?)?, n(parts.next()?)?, n(parts.next()?)?);
    parts.next().is_none().then_some(v)
}

pub fn windows_version(tag: &str) -> Option<(u32, u32, u32)> {
    version(tag.strip_prefix("windows-v")?)
}

pub fn hash_valid(hash: &str) -> bool {
    hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit())
}

fn asset(assets: &[Value], name: &str, limit: u64) -> Option<(String, u64)> {
    let mut matches = assets.iter().filter(|v| v["name"] == name);
    let a = matches.next()?;
    if matches.next().is_some() || a["state"] != "uploaded" {
        return None;
    }
    let digest = a["digest"].as_str()?.strip_prefix("sha256:")?;
    let size = a["size"].as_u64()?;
    if !hash_valid(digest) || size == 0 || size > limit {
        return None;
    }
    Some((digest.to_ascii_lowercase(), size))
}

pub fn candidate(release: &Value) -> Option<Candidate> {
    // Require actual booleans; missing state is not equivalent to false.
    if release["draft"].as_bool() != Some(false) || release["prerelease"].as_bool() != Some(false) {
        return None;
    }
    let tag = release["tag_name"].as_str()?;
    windows_version(tag)?;
    let assets = release["assets"].as_array()?;
    let (digest, size) = asset(assets, ASSET, MAX_EXE_BYTES)?;
    let (sums_digest, sums_size) = asset(assets, SUMS, MAX_SUM_BYTES)?;
    let notes = release["body"].as_str().unwrap_or_default().chars()
        .filter(|c| !c.is_control() || matches!(c, '\r' | '\n' | '\t'))
        .take(5000).collect::<String>();
    Some(Candidate { tag: tag.into(), notes, digest, size, sums_digest, sums_size })
}

pub fn choose(releases: &[Value], current: &str) -> Option<Candidate> {
    let installed = version(current)?;
    releases.iter().filter_map(candidate).filter(|r| windows_version(&r.tag).is_some_and(|v| v > installed))
        .max_by_key(|r| windows_version(&r.tag))
}

/// Never silently report 'current' or offer an older valid package when a
/// newer stable Windows release exists but its published metadata is incomplete.
pub fn choose_checked(releases: &[Value], current: &str) -> Result<Option<Candidate>, &'static str> {
    let installed = version(current).ok_or("当前版本格式无效")?;
    let newest = releases.iter().filter(|r| r["draft"].as_bool()==Some(false) && r["prerelease"].as_bool()==Some(false))
        .filter_map(|r| windows_version(r["tag_name"].as_str()?))
        .filter(|v| *v > installed).max();
    let selected=choose(releases,current);
    if newest.is_some() && selected.as_ref().and_then(|c| windows_version(&c.tag)) != newest {
        return Err("最新 Windows 发布缺少完整校验文件，暂不提供更新");
    }
    Ok(selected)
}

pub fn verify_sums(text: &[u8], expected: &str) -> bool {
    let Ok(text) = std::str::from_utf8(text) else { return false };
    let mut found = None;
    for line in text.trim_start_matches('\u{feff}').lines() {
        let mut fields = line.split_whitespace();
        let (Some(hash), Some(name)) = (fields.next(), fields.next()) else { continue };
        if name.trim_start_matches('*') == ASSET {
            if found.is_some() || fields.next().is_some() || !hash_valid(hash) { return false; }
            found = Some(hash);
        }
    }
    found.is_some_and(|hash| hash.eq_ignore_ascii_case(expected)) && hash_valid(expected)
}

pub fn valid_candidate(c: &Candidate) -> bool {
    windows_version(&c.tag).is_some_and(|v| version(env!("CARGO_PKG_VERSION")).is_some_and(|old| v > old))
        && hash_valid(&c.digest) && hash_valid(&c.sums_digest)
        && c.size > 0 && c.size <= MAX_EXE_BYTES && c.sums_size > 0 && c.sums_size <= MAX_SUM_BYTES
}

pub fn x64_pe(data: &[u8]) -> bool {
    if data.get(..2) != Some(b"MZ") { return false; }
    let Some(offset) = data.get(0x3c..0x40).and_then(|b| b.try_into().ok()).map(u32::from_le_bytes) else { return false };
    let offset = offset as usize;
    data.get(offset..offset.saturating_add(6)) == Some(b"PE\0\0\x64\x86")
        && data.get(offset.saturating_add(84)..offset.saturating_add(88)).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn release(tag: &str) -> Value {
        let hash = format!("sha256:{}", "a".repeat(64));
        json!({"tag_name":tag,"draft":false,"prerelease":false,"body":"更新日志",
            "assets":[{"name":ASSET,"size":1234,"state":"uploaded","digest":hash},
                      {"name":SUMS,"size":100,"state":"uploaded","digest":hash}]})
    }

    #[test]
    fn auto_offer_is_once_per_exact_release_and_never_overrides_user_choice() {
        let c = candidate(&release("windows-v0.5.4")).unwrap();
        let key=identity(&c);
        assert!(automatic_offer(&c,true,None,None,None));
        assert!(!automatic_offer(&c,false,None,None,None));
        assert!(!automatic_offer(&c,true,Some(&c.tag),None,None));
        assert!(!automatic_offer(&c,true,None,Some(&key),None));
        assert!(!automatic_offer(&c,true,None,None,Some(&key)));
        let mut changed=c.clone();changed.digest="b".repeat(64);
        assert!(automatic_offer(&changed,true,None,None,Some(&key)));
    }
    #[test]
    fn selects_platform_numeric_latest_only() {
        let releases = vec![release("macos-v9.0.0"),release("windows-v0.2.10"),release("windows-v0.2.2"),
            release("windows-v0.2.1"),release("windows-v1.0.0-beta"),release("windows-v01.0.0")];
        assert_eq!(choose(&releases,"0.2.1").unwrap().tag,"windows-v0.2.10");
        assert!(choose(&releases,"0.2.10").is_none());
        assert!(version("1.2").is_none());
        assert!(version("1.2.3+metadata").is_none());
    }
    #[test]
    fn rejects_missing_digest_duplicate_wrong_arch_and_draft() {
        let mut r = release("windows-v1.0.0");
        r["draft"] = true.into();
        assert!(candidate(&r).is_none());
        r["draft"] = false.into();
        r["prerelease"] = true.into();
        assert!(candidate(&r).is_none());
        r["prerelease"] = false.into();
        r["assets"][0]["digest"] = Value::Null;
        assert!(candidate(&r).is_none());
        let mut r=release("windows-v1.0.0");
        r["assets"][0]["name"]="QuotaGlass-windows-arm64.exe".into();
        assert!(candidate(&r).is_none());
        let mut r=release("windows-v1.0.0");
        let duplicate = r["assets"][0].clone();
        r["assets"].as_array_mut().unwrap().push(duplicate);
        assert!(candidate(&r).is_none());
    }
    #[test]
    fn latest_incomplete_release_is_not_an_older_or_current_offer() {
        let mut invalid=release("windows-v0.7.0");
        invalid["assets"][1]["digest"]=Value::Null;
        assert!(choose_checked(&[release("windows-v0.6.0"),invalid],"0.5.1").is_err());
        assert!(choose_checked(&[release("v0.99.0"),release("macos-v9.0.0")],"0.5.1").unwrap().is_none());
        assert_eq!(choose_checked(&[release("windows-v0.5.2")],"0.5.1").unwrap().unwrap().tag,"windows-v0.5.2");
    }
    #[test]
    fn rejects_wrong_or_ambiguous_checksum() {
        let h = "a".repeat(64);
        let v = format!("{h}  {ASSET}\r\n");
        assert!(verify_sums(v.as_bytes(), &h));
        assert!(!verify_sums(v.as_bytes(), &"b".repeat(64)));
        assert!(!verify_sums(format!("{v}{v}").as_bytes(), &h));
        assert!(!verify_sums(format!("{h}  other.exe").as_bytes(), &h));
    }
    #[test]
    fn executable_arch_is_validated() {
        let mut bytes = vec![0; 256];
        bytes[..2].copy_from_slice(b"MZ");
        bytes[0x3c..0x40].copy_from_slice(&64u32.to_le_bytes());
        bytes[64..70].copy_from_slice(b"PE\0\0\x64\x86");
        assert!(x64_pe(&bytes));
        bytes[69] = 0xaa;
        assert!(!x64_pe(&bytes));
        assert!(!x64_pe(b"MZ"));
    }
}
