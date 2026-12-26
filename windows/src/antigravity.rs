//! Only the desktop app's own hub on IPv4 loopback. Never start a client or follow redirects.
use crate::sources::{home, read_json};
use crate::system::fetch_desktop_quota;
use serde::Deserialize;
use serde_json::Value;
use std::fs;
use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::System::Threading::{OpenProcess, WaitForSingleObject};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Hub {
    pid: u32,
    subclient_type: String,
    http_port: u16,
    csrf_token: String,
}

/// The hubs still running, the one started last first. One that crashed leaves its file behind.
fn active_hubs() -> Vec<Hub> {
    let directory = home().join(".gemini/antigravity/daemon");
    let Ok(files) = fs::read_dir(directory) else { return Vec::new() };
    let mut hubs: Vec<_> = files.flatten().filter_map(|entry| {
        let name = entry.file_name();
        let name = name.to_str()?;
        if !name.starts_with("hub_") || !name.ends_with(".json") || !entry.file_type().ok()?.is_file()
            || entry.metadata().ok()?.len() > 16384 { return None }
        let hub: Hub = read_json(&entry.path())?;
        if hub.subclient_type != "hub" || hub.http_port == 0 || hub.csrf_token.is_empty()
            || !hub.csrf_token.bytes().all(|b| b.is_ascii_graphic()) { return None }
        unsafe {
            let process = OpenProcess(0x00100000, 0, hub.pid); // SYNCHRONIZE
            if process.is_null() { return None }
            let running = WaitForSingleObject(process, 0) == windows_sys::Win32::Foundation::WAIT_TIMEOUT;
            CloseHandle(process);
            running.then_some((entry.metadata().ok()?.modified().ok()?, hub))
        }
    }).collect();
    hubs.sort_by_key(|(written, _)| std::cmp::Reverse(*written));
    hubs.into_iter().map(|(_, hub)| hub).collect()
}

pub fn desktop_quota(mark_attempt: impl FnOnce() -> bool) -> Option<Value> {
    let hubs = active_hubs();
    if hubs.is_empty() || !mark_attempt() { return None }
    // Its number may belong to another program by now, which then does not answer.
    hubs.iter().take(3).find_map(|hub| serde_json::from_slice(&fetch_desktop_quota(hub.http_port, &hub.csrf_token)?).ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    #[test]
    fn asks_a_hub_on_this_computer() {
        let hub = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = hub.local_addr().unwrap().port();
        let heard = std::thread::spawn(move || {
            let (mut line, _) = hub.accept().unwrap();
            let mut request = String::new();
            while !request.ends_with("\r\n\r\n{}") {
                let mut some = [0; 1024];
                let read = line.read(&mut some).unwrap();
                request.push_str(std::str::from_utf8(&some[..read]).unwrap());
            }
            line.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 12\r\nConnection: close\r\n\r\n{\"quota\":{}}").unwrap();
            request.to_lowercase()
        });
        let answer = fetch_desktop_quota(port, "only-a-test");
        let last = std::io::Error::last_os_error();
        assert_eq!(answer.as_deref(), Some(&b"{\"quota\":{}}"[..]), "{last}");
        let request = heard.join().unwrap();
        assert!(request.starts_with("post /exa.language_server_pb.languageserverservice/retrieveuserquotasummary "));
        assert!(request.contains("x-codeium-csrf-token: only-a-test\r\n"));
    }
}
