//! Persist the attempt before handing the app over, but undo it if no child
//! could be started. A real handoff (even if it later rolls back) stays tried.

use std::io;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum InstallAttempt {
    Started,
    CouldNotRecord,
    CouldNotStart,
    CouldNotRestore,
}

/// The save callback must atomically replace the persisted settings or report
/// an error without replacing them. The start callback only fails before
/// handing off to another process; its success is not proof of an update.
pub(crate) fn attempt_install<S>(
    settings: &mut S,
    version: &str,
    tried: impl Fn(&mut S) -> &mut String,
    mut save: impl FnMut(&S) -> io::Result<()>,
    start: impl FnOnce() -> io::Result<()>,
) -> InstallAttempt {
    let previous = std::mem::replace(tried(settings), version.to_owned());
    if save(settings).is_err() {
        // Never leave for a new version with an unrecorded attempt.
        *tried(settings) = previous;
        return InstallAttempt::CouldNotRecord;
    }
    if start().is_ok() {
        return InstallAttempt::Started;
    }

    // No child started, so this isn't a rollback. The same version should
    // remain eligible at the next automatic check unless it was tried before.
    if previous == version {
        return InstallAttempt::CouldNotStart; // The old refusal is already on disk.
    }
    *tried(settings) = previous;
    if save(settings).is_ok() {
        InstallAttempt::CouldNotStart
    } else {
        // Keep the restored value in memory; the next successful save can
        // persist it. Report the failure rather than claiming disk recovered.
        InstallAttempt::CouldNotRestore
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[derive(Debug, PartialEq, Eq)]
    struct Settings {
        tried: String,
        untouched: bool,
    }

    #[derive(Debug)]
    struct Observation {
        outcome: InstallAttempt,
        memory: String,
        disk: String,
        saved: Vec<String>,
        started: Vec<String>,
    }

    const NEW: &str = "0.6.21";

    fn trial(previous: &str, fail_save: Option<usize>, start_ok: bool) -> Observation {
        let mut settings = Settings { tried: previous.into(), untouched: true };
        let disk = RefCell::new(previous.to_owned());
        let mut saved = Vec::new();
        let mut started = Vec::new();
        let outcome = attempt_install(
            &mut settings,
            NEW,
            |s| &mut s.tried,
            |s| {
                assert!(s.untouched);
                saved.push(s.tried.clone());
                if fail_save == Some(saved.len()) {
                    return Err(io::Error::other("simulated write failure"));
                }
                *disk.borrow_mut() = s.tried.clone();
                Ok(())
            },
            || {
                started.push(disk.borrow().clone());
                if start_ok { Ok(()) } else { Err(io::Error::other("simulated spawn failure")) }
            },
        );
        assert!(settings.untouched);
        Observation { outcome, memory: settings.tried, disk: disk.into_inner(), saved, started }
    }

    #[test]
    fn a_failed_launch_restores_the_previous_remembered_attempt() {
        for previous in ["", "0.6.18"] {
            let o = trial(previous, None, false);
            assert_eq!(o.outcome, InstallAttempt::CouldNotStart);
            assert_eq!(o.memory, previous);
            assert_eq!(o.disk, previous);
            assert_eq!(o.saved, [NEW, previous]);
            assert_eq!(o.started, [NEW]);
        }
    }

    #[test]
    fn a_manual_retry_of_a_previously_refused_version_does_not_clear_the_refusal() {
        // A second save is unnecessary when the prior refusal is the same.
        let o = trial(NEW, Some(2), false);
        assert_eq!(o.outcome, InstallAttempt::CouldNotStart);
        assert_eq!(o.memory, NEW);
        assert_eq!(o.disk, NEW);
        assert_eq!(o.saved, [NEW]);
        assert_eq!(o.started, [NEW]);
    }

    #[test]
    fn a_started_handoff_leaves_the_attempt_on_disk_even_if_the_child_later_rolls_back() {
        let o = trial("0.6.18", None, true);
        assert_eq!(o.outcome, InstallAttempt::Started);
        assert_eq!(o.memory, NEW);
        assert_eq!(o.disk, NEW);
        assert_eq!(o.saved, [NEW]);
        assert_eq!(o.started, [NEW]);
    }

    #[test]
    fn an_unrecorded_attempt_never_starts() {
        let o = trial("0.6.18", Some(1), true);
        assert_eq!(o.outcome, InstallAttempt::CouldNotRecord);
        assert_eq!(o.memory, "0.6.18");
        assert_eq!(o.disk, "0.6.18");
        assert_eq!(o.saved, [NEW]);
        assert!(o.started.is_empty());
    }

    #[test]
    fn a_failed_restore_reports_it_and_keeps_the_prior_state_in_memory() {
        let o = trial("0.6.18", Some(2), false);
        assert_eq!(o.outcome, InstallAttempt::CouldNotRestore);
        assert_eq!(o.memory, "0.6.18");
        assert_eq!(o.disk, NEW);
        assert_eq!(o.saved, [NEW, "0.6.18"]);
        assert_eq!(o.started, [NEW]);
    }
}
