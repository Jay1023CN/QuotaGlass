//! One unique candidate owned by the tray. The downloader can never publish
//! it directly: only a successful child and a matching digest allow the tray
//! to replace the fixed staged file.
use std::fs::{self, OpenOptions};
use std::io::{self, Error, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const LIMIT: u64 = 4 << 20;

fn path_for(folder: &Path, token: &str) -> io::Result<PathBuf> {
    // A worker receives only an opaque token, not a destination path.
    if token.len() > 80 || token.split('-').count() != 3 ||
        token.split('-').any(|part| part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit())) {
        return Err(Error::other("invalid update ticket"));
    }
    Ok(folder.join(format!("QuotaGlass.{token}.download")))
}

pub(super) fn matches(path: &Path, digest: &str, hash: impl Fn(&[u8]) -> Option<String>) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_file() && m.len() <= LIMIT) &&
        fs::read(path).ok().filter(|bytes| bytes.len() as u64 <= LIMIT)
            .and_then(|bytes| hash(&bytes)).as_deref() == Some(digest)
}

pub struct Candidate {
    token: String,
    path: Option<PathBuf>,
}

impl Candidate {
    pub(super) fn reserve(folder: &Path) -> io::Result<Self> {
        static SERIAL: AtomicU64 = AtomicU64::new(0);
        let at = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
        let token = format!("{}-{}-{}", std::process::id(), at, SERIAL.fetch_add(1, Ordering::Relaxed));
        let path = path_for(folder, &token)?;
        fs::create_dir_all(folder)?;
        OpenOptions::new().write(true).create_new(true).open(&path)?;
        Ok(Self { token, path: Some(path) })
    }

    pub(super) fn token(&self) -> &str { &self.token }

    pub(super) fn publish(self, target: &Path, digest: &str, hash: impl Fn(&[u8]) -> Option<String>) -> io::Result<()> {
        self.publish_with(target, digest, hash, |from, to| fs::rename(from, to))
    }

    fn publish_with(mut self, target: &Path, digest: &str, hash: impl Fn(&[u8]) -> Option<String>,
                    rename: impl FnOnce(&Path, &Path) -> io::Result<()>) -> io::Result<()> {
        let path = self.path.as_deref().ok_or_else(|| Error::other("no candidate"))?;
        if path.parent() != target.parent() || !matches(path, digest, hash) {
            return Err(Error::other("candidate does not match selected update"));
        }
        // Do not remove the old file and retry: sharing/ACL failures leave it intact.
        rename(path, target)?;
        self.path = None;
        Ok(())
    }
}

impl Drop for Candidate {
    fn drop(&mut self) {
        if let Some(path) = self.path.take() {
            let _ = fs::remove_file(path);
        }
    }
}

pub(super) fn write(folder: &Path, token: &str, bytes: &[u8]) -> io::Result<()> {
    let path = path_for(folder, token)?;
    let metadata = fs::symlink_metadata(&path)?;
    if !metadata.file_type().is_file() || metadata.len() != 0 || bytes.len() as u64 > LIMIT {
        return Err(Error::other("not an empty reserved candidate"));
    }
    // The tray reserved this exact file with create_new. A failed worker can
    // leave partial candidate bytes, but it can never touch the fixed stage.
    let mut file = OpenOptions::new().write(true).open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Temp(PathBuf);
    impl Temp {
        fn new() -> Self {
            let folder = std::env::temp_dir().join(format!("quota-stage-test-{}-{}",
                std::process::id(), SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
            fs::create_dir(&folder).unwrap();
            Self(folder)
        }
        fn target(&self) -> PathBuf { self.0.join("QuotaGlass.exe") }
    }
    impl Drop for Temp {
        fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
    }
    fn hash(bytes: &[u8]) -> Option<String> {
        // Controlled stand-in for OS SHA in these file-operation tests.
        Some(bytes.iter().map(|b| format!("{b:02x}")).collect())
    }
    const OLD: &[u8] = b"verified old";
    const NEW: &[u8] = b"verified new";
    fn digest() -> String { hash(NEW).unwrap() }

    #[test]
    fn worker_never_replaces_stage_and_successful_parent_publish_does() {
        let tmp = Temp::new();
        let target = tmp.target();
        fs::write(&target, OLD).unwrap();
        let candidate = Candidate::reserve(&tmp.0).unwrap();
        write(&tmp.0, candidate.token(), NEW).unwrap();
        assert_eq!(fs::read(&target).unwrap(), OLD);
        candidate.publish(&target, &digest(), hash).unwrap();
        assert_eq!(fs::read(&target).unwrap(), NEW);
        assert_eq!(fs::read_dir(&tmp.0).unwrap().count(), 1);
    }

    #[test]
    fn failed_child_or_bad_digest_keeps_old_bytes() {
        let tmp = Temp::new();
        let target = tmp.target();
        fs::write(&target, OLD).unwrap();
        let candidate = Candidate::reserve(&tmp.0).unwrap();
        write(&tmp.0, candidate.token(), NEW).unwrap();
        drop(candidate); // child failed even though it finished writing
        assert_eq!(fs::read(&target).unwrap(), OLD);
        let candidate = Candidate::reserve(&tmp.0).unwrap();
        write(&tmp.0, candidate.token(), b"bad").unwrap();
        assert!(candidate.publish(&target, &digest(), hash).is_err());
        assert_eq!(fs::read(&target).unwrap(), OLD);
        assert_eq!(fs::read_dir(&tmp.0).unwrap().count(), 1);
    }

    #[test]
    fn rename_failure_does_not_delete_old_file() {
        let tmp = Temp::new();
        let target = tmp.target();
        fs::write(&target, OLD).unwrap();
        let candidate = Candidate::reserve(&tmp.0).unwrap();
        write(&tmp.0, candidate.token(), NEW).unwrap();
        // Simulates Windows sharing/ACL denial. The actual same-directory
        // rename success is tested separately; no native lock is claimed.
        assert!(candidate.publish_with(&target, &digest(), hash, |_, _|
            Err(Error::new(io::ErrorKind::PermissionDenied, "synthetic sharing failure"))).is_err());
        assert_eq!(fs::read(&target).unwrap(), OLD);
        assert_eq!(fs::read_dir(&tmp.0).unwrap().count(), 1);
    }

    #[test]
    fn tickets_are_unique_and_not_arbitrary_paths() {
        let tmp = Temp::new();
        let target = tmp.target();
        fs::write(&target, OLD).unwrap();
        let first = Candidate::reserve(&tmp.0).unwrap();
        let second = Candidate::reserve(&tmp.0).unwrap();
        assert_ne!(first.token(), second.token());
        assert!(write(&tmp.0, "../QuotaGlass.exe", NEW).is_err());
        assert!(write(&tmp.0, "1-2-3", NEW).is_err());
        write(&tmp.0, first.token(), NEW).unwrap();
        assert!(write(&tmp.0, first.token(), b"not ours").is_err());
        drop(first);
        assert_eq!(fs::read(&target).unwrap(), OLD);
        assert!(second.path.as_ref().unwrap().exists());
        drop(second);
        assert_eq!(fs::read_dir(&tmp.0).unwrap().count(), 1);
    }
}
