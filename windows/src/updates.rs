//! New versions from the public GitHub releases: finding one, fetching it, and swapping the program.
//! Each step is a short run of this same program, so the one in the tray loads nothing for it.

use serde::{Deserialize, Serialize};

#[cfg(any(windows, test))]
mod attempt;
#[cfg(windows)]
pub(crate) use attempt::{attempt_install, InstallAttempt};

pub const REPOSITORY: &str = "Jay1023CN/QuotaGlass";
/// The Mac version looks for its own file in the same release.
const ASSET: &str = "QuotaGlass-Windows-x64.exe";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Update {
    pub version: String,
    pub notes: String,
    tag: String,
    /// SHA-256 of the file, as GitHub worked it out.
    digest: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Answer {
    Found(Update),
    Current,
    Failed,
}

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

fn numbers(version: &str) -> Option<[u32; 3]> {
    let mut parts = version.split('.').map(|p| p.parse().ok());
    let numbers = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(numbers)
}

impl Update {
    pub(crate) fn newer_than(&self, version: &str) -> bool {
        matches!((numbers(&self.version), numbers(version)), (Some(a), Some(b)) if a > b)
    }

    pub(crate) fn same_payload(&self, other: &Update) -> bool {
        self.version == other.version && self.digest == other.digest
    }
}

#[cfg(any(windows, test))]
mod staged;
#[cfg(windows)]
pub(crate) use staged::Candidate;

/// The newest release that has a file for Windows, if it is newer than what is installed.
pub fn newest(releases: &[u8], installed: &str) -> Answer {
    let Ok(releases) = serde_json::from_slice::<Vec<Release>>(releases) else { return Answer::Failed };
    let found = releases.into_iter().filter(|r| !r.draft && !r.prerelease).filter_map(|r| {
        let version = r.tag_name.strip_prefix('v')?.to_owned();
        let digest = r.assets.into_iter().find(|a| a.name == ASSET)?.digest?.strip_prefix("sha256:")?.to_lowercase();
        Some((numbers(&version)?, Update { version, notes: r.body.unwrap_or_default(), tag: r.tag_name, digest }))
    });
    match found.max_by_key(|(version, _)| *version) {
        Some((version, update)) if Some(version) > numbers(installed) => Answer::Found(update),
        _ => Answer::Current,
    }
}

/// The same from GitHub's pages. Match an exact asset link and complete digest in its own row.
enum PageAsset { Missing, Invalid, Found(Answer) }

fn page_asset(address: &str, files: &str, installed: &str) -> PageAsset {
    let Some(tag) = address.strip_prefix(&format!("https://github.com/{REPOSITORY}/releases/tag/")) else { return PageAsset::Invalid; };
    let Some(version) = tag.strip_prefix('v') else { return PageAsset::Invalid; };
    let (Some(version_numbers), Some(installed_numbers)) = (numbers(version), numbers(installed)) else { return PageAsset::Invalid; };
    let href = format!("href=\"/{REPOSITORY}/releases/download/{tag}/{ASSET}\"");
    // Reject a response that is not an asset listing, rather than mistaking an error page for a Mac-only release.
    if !files.contains("<li") || !files.contains("</li>") { return PageAsset::Invalid; }
    let mut rows = files.split("<li").skip(1)
        .filter(|row| row.contains(&href));
    let Some(row) = rows.next() else {
        let download = format!("href=\"/{REPOSITORY}/releases/download/{tag}/");
        let archive = format!("href=\"/{REPOSITORY}/archive/refs/tags/{tag}.");
        return if files.contains(&href) || !(files.contains(&download) || files.contains(&archive)) {
            PageAsset::Invalid
        } else { PageAsset::Missing };
    };
    if rows.next().is_some() { return PageAsset::Invalid; }
    let Some((row, _)) = row.split_once("</li>") else { return PageAsset::Invalid; };
    if !row.contains(&href) { return PageAsset::Invalid; }
    let mut digests = row.match_indices(">sha256:");
    let Some((offset, _)) = digests.next() else { return PageAsset::Invalid; };
    if digests.next().is_some() { return PageAsset::Invalid; }
    let Some((digest, _)) = row[offset+8..].split_once('<') else { return PageAsset::Invalid; };
    if digest.len() != 64 || !digest.bytes().all(|b| b.is_ascii_hexdigit()) { return PageAsset::Invalid; }
    let update = Update {
        version: version.to_owned(), tag: tag.to_owned(), digest: digest.to_lowercase(), notes: "- 改了什么，见全部日志".into(),
    };
    PageAsset::Found(if version_numbers > installed_numbers { Answer::Found(update) } else { Answer::Current })
}

pub fn newest_on_pages(address: &str, files: &str, installed: &str) -> Answer {
    match page_asset(address, files, installed) {
        PageAsset::Found(answer) => answer,
        _ => Answer::Failed,
    }
}

/// The global latest release can lack a Windows asset (e.g. a Mac-only release).
/// Only actual release sections count, not sidebar links or tags mentioned in notes.
fn recent_tags(list: &str) -> Vec<&str> {
    let mut tags: Vec<_> = list.split("<section id=\"release-").skip(1).filter_map(|section| {
        let (tag, body) = section.split_once('"')?;
        let body = body.split_once("</section>")?.0;
        let href = format!("href=\"/{REPOSITORY}/releases/tag/{tag}\"");
        if !body.contains(&href) || body.split('>').any(|text|
            text.split_once('<').is_some_and(|(text, _)| matches!(text.trim(), "Pre-release" | "Draft"))) {
            return None;
        }
        Some((numbers(tag.strip_prefix('v')?)?, tag))
    }).collect();
    tags.sort_unstable_by(|a, b| b.0.cmp(&a.0));
    tags.dedup();
    tags.into_iter().map(|(_, tag)| tag).collect()
}

fn newest_listed_on_pages(list: &str, installed: &str, skip_tag: Option<&str>,
                          mut files_for: impl FnMut(&str) -> Option<String>) -> Answer {
    for tag in recent_tags(list) {
        if Some(tag) == skip_tag { continue; }
        let Some(files) = files_for(tag) else { return Answer::Failed; };
        let address = format!("https://github.com/{REPOSITORY}/releases/tag/{tag}");
        match page_asset(&address, &files, installed) {
            PageAsset::Missing => continue,
            PageAsset::Invalid => return Answer::Failed,
            PageAsset::Found(answer) => return answer,
        }
    }
    Answer::Failed
}

/// What changed, as a heading and a text each, leaving out what is only about the Mac.
pub fn items(notes: &str) -> Vec<(String, String)> {
    let mut items: Vec<(String, String)> = Vec::new();
    // Another heading starts what to know before the first launch, which is over by now.
    let news = notes.lines().map(str::trim).take_while(|l| !l.starts_with("**"));
    for line in news.filter_map(|l| l.strip_prefix("- ")) {
        let (head, body) = line.strip_prefix("**").and_then(|l| l.split_once("**")).unwrap_or(("", line));
        let about = if head.is_empty() { line } else { head };
        if !about.starts_with("Mac") && !about.starts_with("macOS") {
            let body = body.trim_start_matches(['：', ':', ' ']).replace("**", "").replace('`', "");
            items.push((head.to_owned(), body));
        }
    }
    items
}

/// The notes of this very version, which it carries along.
pub fn own_notes() -> &'static str {
    let all = include_str!("../../CHANGELOG.md");
    let start = all.find(concat!("## ", env!("CARGO_PKG_VERSION"))).unwrap_or(0);
    let rest = &all[start..];
    &rest[..rest[1..].find("\n## ").map_or(rest.len(), |end| end + 1)]
}

#[cfg(windows)]
pub use swap::*;

#[cfg(windows)]
mod swap {
    use super::*;
    use crate::sources::{data_dir, read_json, write_json};
    use crate::system::{address_of, end_children_with_me, fetch, fetch_release_asset, sha256};
    use std::fs;
    use std::io::{Error, Result};
    use std::path::{Path, PathBuf};
    use std::process::{Child, Command};
    use std::time::{Duration, Instant};
    use windows_sys::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
    use windows_sys::Win32::System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE};

    /// The version running, or the one a test pretends to be.
    pub fn installed() -> String {
        std::env::var("QUOTAGLASS_VERSION").unwrap_or_else(|_| env!("CARGO_PKG_VERSION").into())
    }

    fn folder() -> PathBuf {
        data_dir().join("updates")
    }

    /// Version 0.5.0 starts the new program from this very place, with `--apply-update`.
    fn staged() -> PathBuf {
        folder().join("QuotaGlass.exe")
    }

    /// There until the new version has run for a moment.
    fn unproven() -> PathBuf {
        folder().join("unproven")
    }

    pub fn answer() -> Answer {
        read_json(&folder().join("answer.json")).unwrap_or(Answer::Failed)
    }

    fn start(what: &str) -> Result<Child> {
        use std::os::windows::process::CommandExt;
        Command::new(std::env::current_exe()?).arg(what).creation_flags(0x0800_0000).spawn()
    }

    pub fn start_check() -> Result<Child> {
        start("--check-update")
    }

    pub(crate) fn start_download(update: &Update) -> Result<(Child, Candidate)> {
        use std::os::windows::process::CommandExt;
        let candidate = Candidate::reserve(&folder())?;
        let child = Command::new(std::env::current_exe()?).arg("--download-update")
            .arg(&update.version).arg(&update.digest).arg(candidate.token()).creation_flags(0x0800_0000).spawn()?;
        Ok((child, candidate))
    }

    pub fn check() -> Result<()> {
        end_children_with_me();
        fs::create_dir_all(folder())?;
        // Discovery never changes a verified staged payload.
        // Tests look what happens without it.
        let has_api = std::env::var_os("QUOTAGLASS_WITHOUT_API").is_none();
        let releases = has_api.then(|| fetch("api.github.com", &format!("/repos/{REPOSITORY}/releases?per_page=20"))).flatten();
        let answer = match releases.map_or(Answer::Failed, |r| newest(&r, &installed())) {
            Answer::Failed => ask_pages().unwrap_or(Answer::Failed),
            answer => answer,
        };
        write_json(&folder().join("answer.json"), &answer)
    }

    /// The API answers only 60 times an hour for everyone behind one address, which a shared proxy uses up.
    /// The pages have no such limit.
    fn ask_pages() -> Option<Answer> {
        let address = address_of("github.com", &format!("/{REPOSITORY}/releases/latest"));
        let latest_tag = address.as_deref().and_then(|address|
            address.strip_prefix(&format!("https://github.com/{REPOSITORY}/releases/tag/")))
            .filter(|tag| tag.strip_prefix('v').and_then(numbers).is_some());
        let files_for = |tag: &str| fetch("github.com", &format!("/{REPOSITORY}/releases/expanded_assets/{tag}"))
            .map(|files| String::from_utf8_lossy(&files).into_owned());
        let installed = installed();
        let mut checked = None;
        if let (Some(tag), Some(address)) = (latest_tag, address.as_deref()) {
            let files = files_for(tag)?;
            match page_asset(address, &files, &installed) {
                PageAsset::Missing => checked = Some(tag),
                PageAsset::Invalid => return Some(Answer::Failed),
                PageAsset::Found(answer) => return Some(answer),
            }
        }
        let list = fetch("github.com", &format!("/{REPOSITORY}/releases"))?;
        Some(newest_listed_on_pages(&String::from_utf8_lossy(&list), &installed, checked, files_for))
    }

    pub fn download(version: &str, digest: &str, token: &str) -> Result<()> {
        end_children_with_me();
        let Answer::Found(update) = answer() else { return Err(Error::other("nothing to fetch")) };
        // A worker must download the exact release chosen by its parent, not a
        // different answer.json written between discovery and worker start.
        if update.version != version || update.digest != digest || !update.newer_than(&installed()) {
            return Err(Error::other("update selection changed"));
        }
        let file = fetch_release_asset("github.com", &format!("/{REPOSITORY}/releases/download/{}/{ASSET}", update.tag))
            .ok_or_else(|| Error::other("not reachable"))?;
        if sha256(&file).as_deref() != Some(update.digest.as_str()) {
            return Err(Error::other("not the file that was released"));
        }
        staged::write(&folder(), token, &file)
    }

    pub(crate) fn publish_download(candidate: Candidate, update: &Update) -> Result<()> {
        // The tray calls this only after a successful worker exit.
        candidate.publish(&staged(), &update.digest, sha256)
    }

    pub fn staged_matches(update: &Update) -> bool {
        staged::matches(&staged(), &update.digest, sha256)
    }

    /// Hand over to the new program, which waits for this one to leave.
    pub fn start_install(update: &Update) -> Result<()> {
        if !staged_matches(update) {
            return Err(Error::other("staged update no longer matches"));
        }
        let me = std::env::current_exe()?;
        // Better to find out now, while there is still a panel to say so on.
        let trial = me.with_extension("trial");
        fs::write(&trial, b"")?;
        fs::remove_file(trial)?;
        Command::new(staged()).arg("--apply-update").arg(std::process::id().to_string()).arg(me).spawn().map(drop)
    }

    /// The new version is up and runs.
    pub fn proven() {
        let _ = fs::remove_file(unproven());
    }

    fn patiently<T>(mut attempt: impl FnMut() -> Result<T>) -> Result<T> {
        // A virus scanner may hold a fresh file for a moment.
        for _ in 0..20 {
            if let Ok(done) = attempt() {
                return Ok(done);
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        attempt()
    }

    fn wait_for(process: u32) -> bool {
        unsafe {
            let handle = OpenProcess(PROCESS_SYNCHRONIZE, 0, process);
            if handle.is_null() {
                return true;
            }
            let ended = WaitForSingleObject(handle, 20_000) == WAIT_OBJECT_0;
            CloseHandle(handle);
            ended
        }
    }

    fn works(mut child: Child) -> bool {
        let begun = Instant::now();
        while begun.elapsed() < Duration::from_secs(20) {
            if child.try_wait().is_ok_and(|ended| ended.is_some()) {
                return false;
            }
            if !unproven().exists() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        let _ = child.kill();
        let _ = child.wait();
        false
    }

    /// Runs as the new program: take the place of the old one, and give it back if this one does not start.
    pub fn apply(process: u32, target: &Path) -> Result<()> {
        let me = std::env::current_exe()?;
        if fs::canonicalize(&me)? != fs::canonicalize(staged())? {
            return Err(Error::other("not a fetched update"));
        }
        if !wait_for(process) {
            return Err(Error::other("still running"));
        }
        let previous = target.with_extension("previous.exe");
        let _ = fs::remove_file(&previous);
        patiently(|| fs::rename(target, &previous))?;
        fs::write(unproven(), b"")?;
        let begun = patiently(|| fs::copy(&me, target)).and_then(|_| Command::new(target).arg("--updated").spawn());
        if begun.is_ok_and(works) {
            let _ = fs::remove_file(previous);
            return Ok(());
        }
        let _ = fs::remove_file(target);
        patiently(|| fs::rename(&previous, target))?;
        Err(Error::other("did not start"))
    }

    /// The old version stays or is back. Say so, and start it.
    pub fn failed(target: &Path) {
        let _ = Command::new(target).arg("--not-updated").spawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(tag: &str, asset: &str, more: &str) -> String {
        format!(r#"{{"tag_name":"{tag}","body":"- **更新**：说明","draft":false,"prerelease":false,"assets":[{{"name":"{asset}","digest":"sha256:AB"}}]{more}}}"#)
    }

    #[test]
    fn finds_the_newest_release_for_windows() {
        let all = [
            release("v0.9.0", ASSET, ""),
            release("v0.10.0", ASSET, ""),
            release("v0.11.0", "QuotaGlass-macOS-arm64.zip", ""),
            release("windows-v0.12.0", ASSET, ""),
            release("v0.13.0", ASSET, "").replace("\"draft\":false", "\"draft\":true"),
            release("v0.14.0", ASSET, "").replace("\"prerelease\":false", "\"prerelease\":true"),
            release("v0.15.0", ASSET, "").replace("\"sha256:AB\"", "null"),
        ];
        let all = format!("[{}]", all.join(","));
        let Answer::Found(update) = newest(all.as_bytes(), "0.6.0") else { panic!("nothing found") };
        assert_eq!((update.version.as_str(), update.digest.as_str()), ("0.10.0", "ab"));
        assert_eq!(newest(all.as_bytes(), "0.10.0"), Answer::Current);
        assert_eq!(newest(b"[]", "0.6.0"), Answer::Current);
        assert_eq!(newest(b"{\"message\":\"Not Found\"}", "0.6.0"), Answer::Failed);
    }

    fn row(tag: &str, asset: &str, digest: &str) -> String {
        format!("<li class=\"Box-row\"><a href=\"/{REPOSITORY}/releases/download/{tag}/{asset}\"><span>{asset}</span></a><span>sha256:{digest}</span></li>")
    }

    #[test]
    fn finds_the_newest_release_on_the_pages() {
        let (mac, windows) = ("a".repeat(64), "B".repeat(64));
        let files = row("v0.10.0", "QuotaGlass-macOS-arm64.zip", &mac) + &row("v0.10.0", ASSET, &windows);
        let at = |tag: &str| format!("https://github.com/{REPOSITORY}/releases/tag/{tag}");
        let Answer::Found(update) = newest_on_pages(&at("v0.10.0"), &files, "0.9.0") else { panic!("nothing found") };
        assert_eq!((update.version, update.tag, update.digest), ("0.10.0".into(), "v0.10.0".into(), "b".repeat(64)));
        assert_eq!(newest_on_pages(&at("v0.10.0"), &files, "0.10.0"), Answer::Current);
        assert_eq!(newest_on_pages(&at("windows-v0.12.0"), &files, "0.9.0"), Answer::Failed);
        assert_eq!(newest_on_pages(&at("v0.10.0"), &files[..100], "0.9.0"), Answer::Failed);
        assert_eq!(newest_on_pages("https://github.com/login", &files, "0.9.0"), Answer::Failed);
        for digest in ["", "bad", &"b".repeat(65), &"z".repeat(64)] {
            let invalid = row("v0.10.0", ASSET, digest) + &row("v0.10.0", "another.exe", &mac);
            assert_eq!(newest_on_pages(&at("v0.10.0"), &invalid, "0.9.0"), Answer::Failed);
        }
        let missing = format!("<li><a href=\"/{REPOSITORY}/releases/download/v0.10.0/{ASSET}\">{ASSET}</a></li>") +
            &row("v0.10.0", "another.exe", &mac);
        assert_eq!(newest_on_pages(&at("v0.10.0"), &missing, "0.9.0"), Answer::Failed);
        let wrong = row("v0.10.0", &format!("{ASSET}.sig"), &mac);
        assert_eq!(newest_on_pages(&at("v0.10.0"), &wrong, "0.9.0"), Answer::Failed);
    }

    #[test]
    fn pages_fallback_finds_latest_compatible_stable_release_without_api() {
        let release = |tag: &str, badge: &str| format!("<section id=\"release-{tag}\"><a href=\"/{REPOSITORY}/releases/tag/{tag}\">Release</a><span class=\"Label\">{badge}</span></section>");
        let list = [
            release("v0.9.0", "Latest"), release("v0.10.0", ""), release("v0.11.0", ""),
            release("v0.12.0", "  Draft\n"), release("v0.13.0", "\n Pre-release "),
            release("v0.14.0-rc1", ""), "<section id=\"release-v99.0.0\"></section>".into(),
        ].concat();
        let mut seen = vec![];
        let answer = newest_listed_on_pages(&list, "0.9.0", Some("v0.11.0"), |tag| {
            seen.push(tag.to_owned());
            Some(row(tag, ASSET, &"f".repeat(64)))
        });
        assert_eq!(seen, ["v0.10.0"]);
        assert!(matches!(answer, Answer::Found(update) if update.version == "0.10.0"));
        let mut seen = vec![];
        let answer = newest_listed_on_pages(&list, "0.9.0", None, |tag| {
            seen.push(tag.to_owned());
            Some(row(tag, if tag=="v0.11.0" {"QuotaGlass-macOS-arm64.zip"} else {ASSET}, &"f".repeat(64)))
        });
        assert_eq!(seen, ["v0.11.0", "v0.10.0"]);
        assert!(matches!(answer, Answer::Found(update) if update.version == "0.10.0"));
        assert_eq!(newest_listed_on_pages(&list, "0.9.0", None, |_| None), Answer::Failed);
        let mut seen = vec![];
        let invalid = newest_listed_on_pages(&list, "0.9.0", None, |tag| {
            seen.push(tag.to_owned());
            Some(row(tag, ASSET, if tag == "v0.11.0" {"bad"} else { "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef" }))
        });
        assert_eq!(invalid, Answer::Failed);
        assert_eq!(seen, ["v0.11.0"]);
        let mut seen = vec![];
        let unavailable = newest_listed_on_pages(&list, "0.9.0", None, |tag| {
            seen.push(tag.to_owned());
            if tag == "v0.11.0" { None } else { Some(row(tag, ASSET, &"f".repeat(64))) }
        });
        assert_eq!(unavailable, Answer::Failed);
        assert_eq!(seen, ["v0.11.0"]);
        assert_eq!(newest_listed_on_pages(&list, "0.9.0", None, |_| Some("<li>Unavailable</li>".into())), Answer::Failed);
    }

    #[test]
    fn notes_leave_out_the_mac() {
        let notes = "## 1.0.0\n\n- **Mac 面板**：甲\n- **两端更新**：乙 `x`\n- 丙\n\n其他说明";
        assert_eq!(items(notes), [("两端更新".into(), "乙 x".into()), (String::new(), "丙".to_owned())]);
        assert!(own_notes().contains(env!("CARGO_PKG_VERSION")));
        assert!(!items(own_notes()).is_empty());
    }
}
