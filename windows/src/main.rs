#![windows_subsystem = "windows"]

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    use quotaglass::{app, refresh, sources, system, updates, when};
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
        Some("--apply-update") => {
            let result = arguments.get(1).and_then(|p| p.parse().ok()).zip(arguments.get(2));
            let Some((pid, path)) = result else { return 1.into() };
            let target = std::path::Path::new(path);
            if updates::apply(pid, target).is_err() {
                updates::failed(target);
                return 1.into();
            }
        }
        Some("--check-update") if updates::check().is_err() => return 1.into(),
        Some("--download-update") => {
            let Some(((version, digest), token)) = arguments.get(1).zip(arguments.get(2)).zip(arguments.get(3)) else { return 1.into() };
            if updates::download(version, digest, token).is_err() {
                return 1.into();
            }
        }
        Some("--check-update") => {}
        Some("--refresh") => {
            if refresh::run(system::fetch, arguments.iter().any(|arg| arg == "--gemini")).is_err() {
                return 1.into();
            }
        }
        _ => app::run(app::Options {
            updated: arguments.iter().any(|a| a == "--updated"),
            not_updated: arguments.iter().any(|a| a == "--not-updated"),
            demo: arguments.iter().any(|a| a == "--demo"),
            state: value("--state").map(Into::into),
            background: value("--background").and_then(|b| serde_json::from_value(b.into()).ok()).unwrap_or_default(),
            zoom: value("--zoom").and_then(|z| z.parse().ok()),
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
