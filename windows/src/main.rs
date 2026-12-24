#![windows_subsystem = "windows"]

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    use quotaglass::{app, refresh, sources, updater, when};
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let value = |name: &str| arguments.iter().skip_while(|a| *a != name).nth(1).cloned();
    match arguments.first().map(String::as_str) {
        Some("--connect-antigravity") => {
            let settings = sources::home().join(".gemini/antigravity-cli/settings.json");
            let Ok(program) = std::env::current_exe() else { return 1.into() };
            if !matches!(sources::connect_status(&settings, &program, true), sources::Connected::Done | sources::Connected::Already) {
                return 1.into();
            }
        }
        Some("--claude-status" | "--antigravity-status") => {
            use std::io::Write;
            let _ = writeln!(std::io::stdout(), "{}", sources::status_line(arguments[0] == "--antigravity-status"));
        }
        // Legacy updater allowed a caller-supplied replacement target. Do not execute it.
        Some("--apply-update") => return 1.into(),
        Some("--refresh") => {
            if refresh::run().is_err() {
                return 1.into();
            }
        }
        Some("--update-check") => {
            let Some(pid)=arguments.get(1).and_then(|p|p.parse().ok()) else { return 1.into(); };
            if updater::check_worker(pid).is_err() { return 1.into(); }
        }
        Some("--update-download") => {
            let Some(path)=arguments.get(1) else { return 1.into(); };
            if updater::download_worker(std::path::Path::new(path)).is_err() { return 1.into(); }
        }
        Some("--update-install") => {
            let Some(pid)=arguments.get(1).and_then(|p|p.parse().ok()) else { return 1.into(); };
            if updater::install_worker(pid).is_err() { return 1.into(); }
        }
        _ => app::run(app::Options {
            demo: arguments.iter().any(|a| a == "--demo"),
            updated_from_stage: value("--updated-from-stage").map(Into::into),
            festive_preview: arguments.iter().any(|a| a == "--festive"),
            state: value("--state").map(Into::into),
            layout: value("--layout").and_then(|l| serde_json::from_value(l.into()).ok()),
            date: value("--date").and_then(|d| when::parse_iso(&if d.contains('T') { d } else { d + "T12:00" })),
        }),
    }
    0.into()
}

#[cfg(not(windows))]
fn main() {
    eprintln!("QuotaGlass for Windows runs on Windows only.");
}
