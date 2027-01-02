//! New versions from the public GitHub releases: finding one, fetching it, and swapping the program.
//! Each step is a short run of this same program, so the one in the tray loads nothing for it.

use serde::{Deserialize, Serialize};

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

/// Public versions have a strict syntax. Only an installed Cargo version may omit the MMDD leading zero.
fn version_numbers(version: &str, internal: bool) -> Option<[u32; 3]> {
    let mut parts = version.split('.');
    let (major, middle, last) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() { return None; }
    let decimal = |p: &str| -> Option<u32> {
        (!p.is_empty() && p.bytes().all(|b| b.is_ascii_digit())
         && (p.len() == 1 || !p.starts_with('0'))).then(|| p.parse().ok()).flatten()
    };
    let (year, serial) = (decimal(major)?, decimal(last)?);
    if year < 2026 {
        return Some([year, decimal(middle)?, serial]);
    }
    if major.len() != 4 || serial == 0 { return None; }
    let month_day: u32 = if middle.len() == 4 && middle.bytes().all(|b| b.is_ascii_digit()) {
        middle.parse().ok()?
    } else if internal {
        decimal(middle)?
    } else { return None };
    let (month, day) = (month_day / 100, month_day % 100);
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month { 1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30, 2 if leap => 29, 2 => 28, _ => return None };
    (day > 0 && day <= days).then_some([year, month_day, serial])
}

fn public_numbers(version: &str) -> Option<[u32; 3]> { version_numbers(version, false) }
fn installed_numbers(version: &str) -> Option<[u32; 3]> { version_numbers(version, true) }

fn valid_digest(digest: &str) -> Option<String> {
    let hex = digest.strip_prefix("sha256:")?;
    (hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit())).then(|| hex.to_lowercase())
}

/// The newest release that has a file for Windows, if it is newer than what is installed.
pub fn newest(releases: &[u8], installed: &str) -> Answer {
    let Some(installed) = installed_numbers(installed) else { return Answer::Failed };
    let Ok(releases) = serde_json::from_slice::<Vec<Release>>(releases) else { return Answer::Failed };
    let found = releases.into_iter().filter(|r| !r.draft && !r.prerelease).filter_map(|r| {
        let version = r.tag_name.strip_prefix('v')?.to_owned();
        let parsed = public_numbers(&version)?;
        let mut assets = r.assets.into_iter().filter(|a| a.name == ASSET);
        let digest = valid_digest(&assets.next()?.digest?)?;
        if assets.next().is_some() { return None; }
        Some((parsed, Update { version, notes: r.body.unwrap_or_default(), tag: r.tag_name, digest }))
    });
    match found.max_by_key(|(version, _)| *version) {
        Some((version, update)) if version > installed => Answer::Found(update),
        _ => Answer::Current,
    }
}

/// The same from GitHub's pages. Match an exact asset link and complete digest in its own row.
enum PageAsset { Missing, Invalid, Found(Answer) }

fn page_asset(address: &str, files: &str, installed: &str) -> PageAsset {
    let Some(tag) = address.strip_prefix(&format!("https://github.com/{REPOSITORY}/releases/tag/")) else { return PageAsset::Invalid; };
    let Some(version) = tag.strip_prefix('v') else { return PageAsset::Invalid; };
    let (Some(version_numbers), Some(installed_numbers)) = (public_numbers(version), installed_numbers(installed)) else { return PageAsset::Invalid; };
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
        version: version.to_owned(), tag: tag.to_owned(), digest: digest.to_lowercase(), notes: "- 发布页面暂未提供详细正文。已找到符合条件的 Windows 安装包；下载后会核验 SHA-256。".into(),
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
        Some((public_numbers(tag.strip_prefix('v')?)?, tag))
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

/// Cargo cannot retain the leading zero in the MMDD part of a date-based version.
fn public_version(internal: &str) -> String {
    match installed_numbers(internal) {
        Some([year, month_day, serial]) if year >= 2026 =>
            format!("{year}.{month_day:04}.{serial}"),
        _ => internal.to_owned(),
    }
}

/// The day a version is from, which its number says since 2026.
pub fn day(version: &str) -> Option<String> {
    let [year, month_day, _] = installed_numbers(version)?;
    (year >= 2026 && (101..=1231).contains(&month_day)).then(|| format!("{}月{}日", month_day / 100, month_day % 100))
}

/// The notes of this very version, which it carries along.
pub fn own_notes() -> &'static str {
    notes_for_version(include_str!(concat!(env!("OUT_DIR"), "/changes.md")), &public_version(env!("CARGO_PKG_VERSION")))
}

fn notes_for_version<'a>(all: &'a str, version: &str) -> &'a str {
    let mut offset = 0;
    let mut start = None;
    for line in all.split_inclusive('\n') {
        if let Some(heading) = line.strip_prefix("## ") {
            if let Some(start) = start {
                return &all[start..offset];
            }
            if heading.strip_prefix(version).is_some_and(|tail|
                tail.chars().next().map_or(true, |c| c.is_whitespace() || matches!(c, '（' | '('))) {
                start = Some(offset);
            }
        }
        offset += line.len();
    }
    start.map_or("", |start| &all[start..])
}

/// File transaction used by the helper. Until the new process proves liveness, the original is never deleted.
#[cfg(any(windows, test))]
mod install_files {
    use std::fs::{self, OpenOptions};
    use std::io::{self, Error, Write};
    use std::path::{Path, PathBuf};
    use std::time::Duration;

    #[derive(Debug)]
    pub(super) struct Failure {
        pub error: Error,
        pub recovery: PathBuf,
    }

    fn patiently<T>(mut attempt: impl FnMut() -> io::Result<T>) -> io::Result<T> {
        // Antivirus and indexing may hold an executable briefly.
        for _ in 0..20 {
            if let Ok(done) = attempt() { return Ok(done); }
            std::thread::sleep(Duration::from_millis(250));
        }
        attempt()
    }

    /// Prepare a complete replacement and proof marker before moving the original.
    /// If restoration is blocked, return the retained backup as the emergency launch path.
    pub(super) fn replace(
        source: &Path, target: &Path, marker: &Path, attempt: u32,
        start_and_prove: impl FnOnce(&Path) -> bool,
    ) -> Result<(), Failure> {
        let backup = target.with_extension(format!("previous-{attempt}.exe"));
        let candidate = target.with_extension(format!("candidate-{attempt}.exe"));
        let displaced = target.with_extension(format!("failed-{attempt}.bin"));
        let bad = |error| Failure { error, recovery: target.to_owned() };
        if backup.exists() || displaced.exists() || !target.is_file() {
            return Err(bad(Error::other("original or fresh backup path unavailable")));
        }
        let expected = fs::read(source).map_err(bad)?;
        // create_new prevents accidental overwrite of a file left by another helper.
        let mut output = OpenOptions::new().write(true).create_new(true).open(&candidate).map_err(bad)?;
        let prepared = output.write_all(&expected).and_then(|_| output.sync_all());
        drop(output);
        if let Err(error) = prepared.and_then(|_| fs::write(marker, b"")) {
            let _ = fs::remove_file(&candidate);
            return Err(bad(error));
        }
        if let Err(error) = patiently(|| fs::rename(target, &backup)) {
            let _ = fs::remove_file(&candidate);
            let _ = fs::remove_file(marker);
            return Err(bad(error));
        }
        let moved = patiently(|| fs::rename(&candidate, target));
        if moved.is_ok() && start_and_prove(target) {
            let _ = fs::remove_file(marker);
            let _ = fs::remove_file(&backup);
            return Ok(());
        }
        let _ = fs::remove_file(&candidate);
        let _ = fs::remove_file(marker);
        let restored = patiently(|| {
            if target.exists() {
                // Never delete an unexpected file. Move only our own failed candidate away first;
                // a concurrent replacement between reading and moving is retained and put back.
                if moved.is_err() || displaced.exists() || fs::read(target).ok().as_ref() != Some(&expected) {
                    return Err(Error::other("target occupied by a different file during recovery"));
                }
                fs::rename(target, &displaced)?;
                if fs::read(&displaced).ok().as_ref() != Some(&expected) {
                    if !target.exists() { let _ = fs::rename(&displaced, target); }
                    return Err(Error::other("target changed during recovery"));
                }
            }
            fs::rename(&backup, target)
        });
        match restored {
            Ok(()) => {
                if fs::read(&displaced).ok().as_ref() == Some(&expected) { let _ = fs::remove_file(displaced); }
                Err(bad(Error::other("new program did not start; original restored")))
            }
            Err(error) => Err(Failure { error, recovery: backup }),
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        struct Fixture { dir: PathBuf, source: PathBuf, target: PathBuf, marker: PathBuf }
        impl Fixture {
            fn new() -> Self {
                let id = NEXT.fetch_add(1, Ordering::Relaxed);
                let dir = std::env::temp_dir().join(format!("quotaglass-update-{}-{id}", std::process::id()));
                fs::create_dir(&dir).unwrap();
                let (source, target, marker) = (dir.join("staged.exe"), dir.join("QuotaGlass.exe"), dir.join("proof"));
                fs::write(&source, b"new").unwrap();
                fs::write(&target, b"old").unwrap();
                Self { dir, source, target, marker }
            }
            fn backup(&self) -> PathBuf { self.target.with_extension("previous-1.exe") }
            fn candidate(&self) -> PathBuf { self.target.with_extension("candidate-1.exe") }
        }
        impl Drop for Fixture { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.dir); } }

        #[test]
        fn failed_preflight_never_moves_original() {
            let f = Fixture::new();
            fs::create_dir(&f.marker).unwrap();
            let failure = replace(&f.source, &f.target, &f.marker, 1, |_| panic!("preflight failed")).unwrap_err();
            assert_eq!(failure.recovery, f.target);
            assert_eq!(fs::read(&f.target).unwrap(), b"old");
            assert!(!f.backup().exists());
            assert!(!f.candidate().exists());
        }

        #[test]
        fn failed_launch_restores_original() {
            let f = Fixture::new();
            let failure = replace(&f.source, &f.target, &f.marker, 1, |target| {
                assert_eq!(fs::read(target).unwrap(), b"new");
                assert_eq!(fs::read(f.backup()).unwrap(), b"old");
                false
            }).unwrap_err();
            assert_eq!(failure.recovery, f.target);
            assert_eq!(fs::read(&f.target).unwrap(), b"old");
            assert!(!f.backup().exists());
            assert!(!f.marker.exists());
        }

        #[test]
        fn successful_launch_discards_backup_only_after_proof() {
            let f = Fixture::new();
            replace(&f.source, &f.target, &f.marker, 1, |target| {
                assert_eq!(fs::read(target).unwrap(), b"new");
                assert_eq!(fs::read(f.backup()).unwrap(), b"old");
                fs::remove_file(&f.marker).unwrap();
                true
            }).unwrap();
            assert_eq!(fs::read(&f.target).unwrap(), b"new");
            assert!(!f.backup().exists());
            assert!(!f.candidate().exists());
        }

        #[test]
        fn unrelated_replacement_is_never_removed() {
            let f = Fixture::new();
            let failure = replace(&f.source, &f.target, &f.marker, 1, |target| {
                fs::write(target, b"not our release").unwrap();
                false
            }).unwrap_err();
            assert_eq!(failure.recovery, f.backup());
            assert_eq!(fs::read(&failure.recovery).unwrap(), b"old");
            assert_eq!(fs::read(&f.target).unwrap(), b"not our release");
        }

        #[test]
        fn blocked_restoration_keeps_verified_backup() {
            let f = Fixture::new();
            let failure = replace(&f.source, &f.target, &f.marker, 1, |target| {
                fs::remove_file(target).unwrap();
                fs::create_dir(target).unwrap();
                false
            }).unwrap_err();
            assert_eq!(failure.recovery, f.backup());
            assert_eq!(fs::read(&failure.recovery).unwrap(), b"old");
        }
    }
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
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_INVALID_PARAMETER, WAIT_OBJECT_0};
    use windows_sys::Win32::System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE};

    /// The version running, or the one a test pretends to be.
    pub fn installed() -> String {
        std::env::var("QUOTAGLASS_VERSION").unwrap_or_else(|_| public_version(env!("CARGO_PKG_VERSION")))
    }

    fn folder() -> PathBuf {
        data_dir().join("updates")
    }

    /// Legacy installations (including 0.6.23) use this path when launching the new helper.
    fn legacy_staged_in(dir: &Path) -> PathBuf {
        dir.join("QuotaGlass.exe")
    }

    #[derive(Clone, Debug, Serialize, Deserialize)]
    struct Ready {
        version: String,
        digest: String,
        nonce: u64,
    }

    impl Ready {
        fn path_in(&self, dir: &Path) -> Option<PathBuf> {
            public_numbers(&self.version)?;
            if valid_digest(&format!("sha256:{}", self.digest)).as_deref() != Some(self.digest.as_str()) { return None; }
            Some(dir.join(format!("QuotaGlass-{}-{}-{}.exe", self.version, self.digest, self.nonce)))
        }
        fn matches(&self, update: &Update) -> bool {
            self.version == update.version && self.digest == update.digest
        }
        fn verified_path_in(&self, dir: &Path) -> Option<PathBuf> {
            let path = self.path_in(dir)?;
            (sha256(&fs::read(&path).ok()?).as_deref() == Some(self.digest.as_str())).then_some(path)
        }
    }

    fn ready_receipt_in(dir: &Path) -> PathBuf { dir.join("ready.json") }
    fn ready_for_in(update: &Update, dir: &Path) -> Option<PathBuf> {
        let receipt: Ready = read_json(&ready_receipt_in(dir))?;
        if !receipt.matches(update) { return None; }
        receipt.verified_path_in(dir)
    }
    fn allowed_stage_in(me: &Path, dir: &Path) -> bool {
        let Ok(actual) = fs::canonicalize(me) else { return false };
        // Path recognition must not depend on a currently valid hash or available release answer:
        // a known helper with a damaged payload must still wait and restart the untouched original.
        let known = read_json::<Ready>(&ready_receipt_in(dir)).and_then(|r| r.path_in(dir));
        known.and_then(|path| fs::canonicalize(path).ok()).as_ref() == Some(&actual)
            || fs::canonicalize(legacy_staged_in(dir)).ok().as_ref() == Some(&actual)
    }

    /// There until the new version has run for a moment.
    fn unproven() -> PathBuf {
        // Old helpers use the original marker. New helpers give each replacement a numeric token.
        std::env::var("QUOTAGLASS_UPDATE_PROOF").ok().and_then(|token| token.parse::<u32>().ok())
            .map_or_else(|| folder().join("unproven"), |token| folder().join(format!("unproven-{token}")))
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

    pub fn start_download() -> Result<Child> {
        start("--download-update")
    }

    pub fn check() -> Result<()> {
        end_children_with_me();
        fs::create_dir_all(folder())?;
        // Keep the last verified stage intact even if this check fails or finds another release.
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
        let installed = installed();
        let files_for = |tag: &str| fetch("github.com", &format!("/{REPOSITORY}/releases/expanded_assets/{tag}"))
            .map(|files| String::from_utf8_lossy(&files).into_owned());
        if let Some(list) = fetch("github.com", &format!("/{REPOSITORY}/releases")) {
            return Some(newest_listed_on_pages(&String::from_utf8_lossy(&list), &installed, None, files_for));
        }
        let address = address_of("github.com", &format!("/{REPOSITORY}/releases/latest"));
        let latest_tag = address.as_deref().and_then(|address|
            address.strip_prefix(&format!("https://github.com/{REPOSITORY}/releases/tag/")))
            .filter(|tag| tag.strip_prefix('v').and_then(public_numbers).is_some());
        let (tag, address) = (latest_tag?, address.as_deref()?);
        Some(newest_on_pages(address, &files_for(tag)?, &installed))
    }

    pub fn download() -> Result<()> {
        end_children_with_me();
        let update = checked_update()?;
        if ready_for_in(&update, &folder()).is_some() { return Ok(()); }
        let file = fetch_release_asset("github.com", &format!("/{REPOSITORY}/releases/download/{}/{ASSET}", update.tag))
            .ok_or_else(|| Error::other("not reachable"))?;
        save_verified_stage_in(&update, &file, &folder())
    }

    fn save_verified_stage_in(update: &Update, file: &[u8], dir: &Path) -> Result<()> {
        use std::io::Write;
        if sha256(file).as_deref() != Some(update.digest.as_str()) {
            return Err(Error::other("not the file that was released"));
        }
        // A unique immutable candidate is not visible to start_install until its receipt is committed.
        // A failed write, bad hash, or failed receipt never destroys the previous verified package.
        let previous: Option<Ready> = read_json(&ready_receipt_in(dir));
        let seed = u64::from(std::process::id()) << 32;
        for nonce in seed..seed+32 {
            let receipt = Ready { version: update.version.clone(), digest: update.digest.clone(), nonce };
            let path = receipt.path_in(dir).ok_or_else(|| Error::other("invalid stage version"))?;
            let mut output = match fs::OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(file) => file,
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error),
            };
            let written = output.write_all(file).and_then(|_| output.sync_all());
            drop(output);
            let stored = written.and_then(|_| {
                receipt.verified_path_in(dir).ok_or_else(|| Error::other("written stage hash mismatch"))?;
                write_json(&ready_receipt_in(dir), &receipt)
            });
            if let Err(error) = stored {
                // The candidate belongs to us, but leave a displaced/unexpected path untouched.
                if fs::read(&path).ok().as_deref() == Some(file) { let _ = fs::remove_file(&path); }
                return Err(error);
            }
            // Previous verified stage is no longer needed only after the new receipt is committed.
            if let Some(old) = previous.and_then(|old| old.verified_path_in(dir)).filter(|old| *old != path) {
                let _ = fs::remove_file(old);
            }
            return Ok(());
        }
        Err(Error::other("cannot allocate a fresh stage"))
    }

    fn checked_receipt() -> Result<Update> {
        let Answer::Found(update) = answer() else { return Err(Error::other("nothing to fetch")) };
        if update.tag.strip_prefix('v') != Some(update.version.as_str())
            || public_numbers(&update.version).is_none()
            || valid_digest(&format!("sha256:{}", update.digest)).as_deref() != Some(update.digest.as_str()) {
            return Err(Error::other("invalid update"));
        }
        Ok(update)
    }

    fn checked_update() -> Result<Update> {
        let update = checked_receipt()?;
        if public_numbers(&update.version).zip(installed_numbers(&installed())).is_none_or(|(new, old)| new <= old) {
            return Err(Error::other("update is not newer than installed"));
        }
        Ok(update)
    }

    /// Hand over to the new program, which waits for this one to leave.
    pub fn start_install() -> Result<()> {
        let me = std::env::current_exe()?;
        let update = checked_update()?;
        let stage = ready_for_in(&update, &folder()).ok_or_else(|| Error::other("no matching verified stage"))?;
        // Better to find out now, while there is still a panel to say so on.
        let trial = me.with_extension("trial");
        fs::OpenOptions::new().write(true).create_new(true).open(&trial)?;
        fs::remove_file(trial)?;
        Command::new(stage).arg("--apply-update").arg(std::process::id().to_string()).arg(me).spawn().map(drop)
    }

    /// The new version is up and runs.
    pub fn proven() {
        let _ = fs::remove_file(unproven());
    }

    fn wait_for(process: u32) -> bool {
        if process == 0 { return false; }
        unsafe {
            let handle = OpenProcess(PROCESS_SYNCHRONIZE, 0, process);
            if handle.is_null() {
                return GetLastError() == ERROR_INVALID_PARAMETER;
            }
            let ended = WaitForSingleObject(handle, 20_000) == WAIT_OBJECT_0;
            CloseHandle(handle);
            ended
        }
    }

    fn works(mut child: Child, marker: &Path) -> bool {
        let begun = Instant::now();
        while begun.elapsed() < Duration::from_secs(20) {
            if !matches!(child.try_wait(), Ok(None)) {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
            if matches!(marker.try_exists(), Ok(false)) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        let _ = child.kill();
        let _ = child.wait();
        false
    }

    #[cfg(test)]
    #[test]
    fn staged_receipt_preserves_verified_package_on_failed_download_or_publish() {
        let dir = std::env::temp_dir().join(format!("quotaglass-staged-receipt-test-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        struct Cleanup(PathBuf);
        impl Drop for Cleanup { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }
        let _cleanup = Cleanup(dir.clone());
        let update = |version: &str, bytes: &[u8]| Update {
            version: version.into(), tag: format!("v{version}"), notes: String::new(), digest: sha256(bytes).unwrap(),
        };
        let first = update("2027.0101.1", b"verified-v1");
        let next = update("2027.0101.10", b"verified-v10");
        save_verified_stage_in(&first, b"verified-v1", &dir).unwrap();
        let original = ready_for_in(&first, &dir).unwrap();
        let receipt = fs::read(ready_receipt_in(&dir)).unwrap();
        assert!(allowed_stage_in(&original, &dir));
        assert!(ready_for_in(&next, &dir).is_none());
        // A bad new payload cannot replace the valid, exact earlier stage.
        assert!(save_verified_stage_in(&next, b"wrong", &dir).is_err());
        assert_eq!(fs::read(ready_receipt_in(&dir)).unwrap(), receipt);
        assert_eq!(fs::read(&original).unwrap(), b"verified-v1");
        // A valid new download whose receipt cannot be written leaves the old one intact.
        let blocked = ready_receipt_in(&dir).with_extension(format!("{}.tmp", std::process::id()));
        fs::create_dir(&blocked).unwrap();
        assert!(save_verified_stage_in(&next, b"verified-v10", &dir).is_err());
        assert_eq!(fs::read(ready_receipt_in(&dir)).unwrap(), receipt);
        assert_eq!(ready_for_in(&first, &dir).unwrap(), original);
        fs::remove_dir(blocked).unwrap();
        save_verified_stage_in(&next, b"verified-v10", &dir).unwrap();
        let selected = ready_for_in(&next, &dir).unwrap();
        assert_ne!(selected, original);
        assert!(!original.exists());
        assert_eq!(fs::read(&selected).unwrap(), b"verified-v10");
        // The helper must recognise old 0.6.23 staging and known-but-corrupted candidates.
        let legacy = legacy_staged_in(&dir);
        fs::write(&legacy, b"old protocol stage").unwrap();
        assert!(allowed_stage_in(&legacy, &dir));
        fs::write(&selected, b"corrupted").unwrap();
        assert!(allowed_stage_in(&selected, &dir));
        assert!(ready_for_in(&next, &dir).is_none());
        let unrelated = dir.join("unrelated.exe");
        fs::write(&unrelated, b"not a stage").unwrap();
        assert!(!allowed_stage_in(&unrelated, &dir));
    }

    #[cfg(test)]
    #[test]
    fn early_exit_never_proves_update() {
        use std::os::windows::process::CommandExt;
        assert!(!wait_for(0));
        let marker = std::env::temp_dir().join(format!("quotaglass-child-test-{}", std::process::id()));
        fs::write(&marker, b"").unwrap();
        let child = Command::new("cmd.exe").args(["/C", "exit", "7"]).creation_flags(0x0800_0000).spawn().unwrap();
        assert!(!works(child, &marker));
        assert!(marker.exists());
        fs::remove_file(marker).unwrap();
    }

    /// Runs as the new program: take the place of the old one, and give it back if this one does not start.
    pub fn apply(process: u32, target: &Path) -> Result<()> {
        let me = std::env::current_exe()?;
        if !allowed_stage_in(&me, &folder()) { return Err(Error::other("not a fetched update")); }
        if !wait_for(process) {
            return Err(Error::other("still running"));
        }
        // v0.6.23 also calls this helper, so recheck the downloaded payload here, not only in the old app.
        let verified = (|| -> Result<()> {
            let update = checked_receipt()?;
            if public_numbers(&update.version) != installed_numbers(env!("CARGO_PKG_VERSION"))
                || sha256(&fs::read(&me)?).as_deref() != Some(update.digest.as_str()) {
                return Err(Error::other("download no longer matches release"));
            }
            Ok(())
        })();
        if let Err(error) = verified {
            restart_original(target);
            return Err(error);
        }
        let attempt = std::process::id();
        let marker = folder().join(format!("unproven-{attempt}"));
        match super::install_files::replace(&me, target, &marker, attempt, |path|
            Command::new(path).arg("--updated").env("QUOTAGLASS_UPDATE_PROOF", attempt.to_string())
                .spawn().is_ok_and(|child| works(child, &marker))) {
            Ok(()) => Ok(()),
            Err(failure) => {
                restart_original(&failure.recovery);
                Err(failure.error)
            }
        }
    }

    /// Only launch the known original, either at the restored path or the retained backup.
    fn restart_original(target: &Path) {
        let _ = Command::new(target).arg("--not-updated").env_remove("QUOTAGLASS_UPDATE_PROOF").spawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(tag: &str, asset: &str, more: &str) -> String {
        format!(r#"{{"tag_name":"{tag}","body":"- **更新**：说明","draft":false,"prerelease":false,"assets":[{{"name":"{asset}","digest":"sha256:{}"}}]{more}}}"#, "AB".repeat(32))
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
            release("v0.15.0", ASSET, "").replace(&format!("\"sha256:{}\"", "AB".repeat(32)), "null"),
        ];
        let all = format!("[{}]", all.join(","));
        let Answer::Found(update) = newest(all.as_bytes(), "0.6.0") else { panic!("nothing found") };
        assert_eq!(update.version, "0.10.0");
        assert_eq!(update.digest, "ab".repeat(32));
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
    fn public_date_version_is_zero_padded() {
        for (internal, public) in [
            ("0.6.23", "0.6.23"), ("2026.1231.10", "2026.1231.10"),
            ("2027.101.1", "2027.0101.1"), ("2027.101.10", "2027.0101.10"),
            ("2027.102.1", "2027.0102.1"), ("2027.901.4", "2027.0901.4"),
            ("2027.0101.1", "2027.0101.1"),
        ] {
            assert_eq!(public_version(internal), public);
        }
    }

    #[test]
    fn notes_match_the_exact_version() {
        let all = "# 更新日志\n\n## 2027.0101.10（仅 Windows）\n- 十\n\n## 2027.0101.1\n- 一\n\n## 0.6.23（macOS / Windows）\n- 旧\n";
        let notes = notes_for_version(all, "2027.0101.1");
        assert!(notes.starts_with("## 2027.0101.1\n"));
        assert_eq!(items(notes), [(String::new(), "一".to_owned())]);
        assert!(notes_for_version(all, "2027.0101.10").contains("- 十"));
        assert!(notes_for_version(all, "0.6.23").contains("- 旧"));
        assert_eq!(notes_for_version(all, "2027.0101.2"), "");
        assert_eq!(notes_for_version("", "2027.0101.2"), "");
        assert_eq!(notes_for_version("## 2027.0101.1", "2027.0101.1"), "## 2027.0101.1");
    }

    #[test]
    fn strict_public_versions_and_installed_compatibility() {
        for (tag, valid) in [
            ("0.6.23", true), ("2026.1230.1", true), ("2027.0101.10", true),
            ("2028.0229.1", true), ("2027.101.1", false), ("2026.0230.1", false),
            ("2027.0229.1", false), ("2100.0229.1", false), ("2026.0001.1", false),
            ("2026.1230.0", false), ("2026.1230.01", false), ("2026.1230.+1", false),
            ("0.06.23", false), ("20266.1230.1", false), ("2026.1230.1.2", false),
            ("2026.1230.4294967296", false), ("2026.1230.1-rc", false),
        ] { assert_eq!(public_numbers(tag).is_some(), valid, "{tag}"); }
        assert_eq!(installed_numbers("2027.101.10"), public_numbers("2027.0101.10"));
        assert_eq!(installed_numbers("2027.229.1"), None);
        assert_eq!(newest(b"[]", "unknown"), Answer::Failed);
    }

    #[test]
    fn bad_or_duplicate_assets_are_not_updates() {
        let good = release("v2027.0101.1", ASSET, "");
        let invalid = release("v2027.101.99", ASSET, "");
        let digest = "AB".repeat(32);
        let short = release("v2027.0102.1", ASSET, "").replace(&digest, "AB");
        let nonhex = release("v2027.0103.1", ASSET, "").replace(&digest, &"Z".repeat(64));
        let duplicate = release("v2027.0104.1", ASSET, "").replace("}]", &format!(
            "}},{{\"name\":\"{ASSET}\",\"digest\":\"sha256:{digest}\"}}]"));
        let all = format!("[{}]", [good, invalid, short, nonhex, duplicate].join(","));
        let Answer::Found(update) = newest(all.as_bytes(), "0.6.23") else { panic!("valid date update missing") };
        assert_eq!(update.version, "2027.0101.1");
        assert_eq!(newest(all.as_bytes(), "2027.0101.1"), Answer::Current);
        let at = |tag: &str| format!("https://github.com/{REPOSITORY}/releases/tag/{tag}");
        assert_eq!(newest_on_pages(&at("v2027.101.99"), &row("v2027.101.99", ASSET, &digest), "0.6.23"), Answer::Failed);
        assert_eq!(newest_on_pages(&at("v2027.0101.1"), &row("v2027.0101.1", ASSET, &digest), "2027.101.1"), Answer::Current);
        assert!(matches!(newest_on_pages(&at("v2027.0101.10"), &row("v2027.0101.10", ASSET, &digest), "2027.0101.9"), Answer::Found(u) if u.version == "2027.0101.10"));
    }

    #[test]
    fn date_versions_sort_numerically() {
        let tags = ["v0.6.23", "v2026.1231.10", "v2027.0101.9", "v2027.0101.10"];
        let releases = format!("[{}]", tags.iter().map(|tag| release(tag, ASSET, "")).collect::<Vec<_>>().join(","));
        let Answer::Found(update) = newest(releases.as_bytes(), "0.6.23") else { panic!("missing date update") };
        assert_eq!(update.version, "2027.0101.10");
        assert!(matches!(newest(releases.as_bytes(), "2027.101.9"), Answer::Found(u) if u.version == "2027.0101.10"));
        assert_eq!(newest(releases.as_bytes(), "2027.101.10"), Answer::Current);
    }

    #[test]
    fn notes_leave_out_the_mac() {
        let notes = "## 1.0.0\n\n- **Mac 面板**：甲\n- **两端更新**：乙 `x`\n- 丙\n\n其他说明";
        assert_eq!(items(notes), [("两端更新".into(), "乙 x".into()), (String::new(), "丙".to_owned())]);
        assert!(own_notes().contains(public_version(env!("CARGO_PKG_VERSION")).as_str()));
        assert!(!items(own_notes()).is_empty());
    }
}
