#![windows_subsystem = "windows"]

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    use quotaglass::{app, refresh, sources, system, updates, when};
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let value = |name: &str| arguments.iter().skip_while(|a| *a != name).nth(1).cloned();
    match arguments.first().map(String::as_str) {
        Some("--claude-status") => {
            use std::io::Write;
            let _ = writeln!(std::io::stdout(), "{}", sources::claude_status_line());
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
        Some("--download-update") if updates::download().is_err() => return 1.into(),
        Some("--check-update" | "--download-update") => {}
        Some("--refresh") => {
            system::end_children_with_me();
            if refresh::run(system::fetch, arguments.iter().any(|a| a == "--asked")).is_err() {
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
