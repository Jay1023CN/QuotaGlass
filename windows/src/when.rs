//! Clock text in the user's own time zone. Times are Unix milliseconds.

pub const MINUTE: f64 = 60_000.0;
pub const HOUR: f64 = 60.0 * MINUTE;
pub const DAY: f64 = 24.0 * HOUR;

/// A local wall-clock moment. `day` counts days since 1970-01-01.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Local {
    pub day: i64,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
}

impl Local {
    /// Sunday is 0.
    pub fn weekday(self) -> usize {
        (self.day + 4).rem_euclid(7) as usize
    }

    pub fn month_day(self) -> (u32, u32) {
        let (_, month, day) = civil(self.day);
        (month, day)
    }
}

/// Days since 1970-01-01 for a Gregorian date (Howard Hinnant's algorithm).
pub fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * ((month as i64 + 9) % 12) + 2) / 5 + day as i64 - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

pub fn civil(day: i64) -> (i64, u32, u32) {
    let z = day + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + (month <= 2) as i64, month, (doy - (153 * mp + 2) / 5 + 1) as u32)
}

#[cfg(windows)]
mod zone {
    use super::*;
    use std::ptr::null;
    use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows_sys::Win32::System::Time::*;

    fn split(ms: f64) -> SYSTEMTIME {
        let day = (ms / DAY).floor();
        let rest = (ms - day * DAY) as u64;
        let (year, month, date) = civil(day as i64);
        SYSTEMTIME {
            wYear: year as u16,
            wMonth: month as u16,
            wDay: date as u16,
            wHour: (rest / 3_600_000) as u16,
            wMinute: (rest / 60_000 % 60) as u16,
            wSecond: (rest / 1000 % 60) as u16,
            ..Default::default()
        }
    }

    pub fn local(ms: f64) -> Local {
        let utc = split(ms);
        let mut out = utc;
        unsafe { SystemTimeToTzSpecificLocalTime(null(), &utc, &mut out) };
        Local {
            day: days_from_civil(out.wYear as i64, out.wMonth as u32, out.wDay as u32),
            hour: out.wHour as u32,
            minute: out.wMinute as u32,
            second: out.wSecond as u32,
        }
    }

    pub fn at_hour(day: i64, hour: u32) -> f64 {
        let (year, month, day) = civil(day);
        let wall = SYSTEMTIME { wYear: year as u16, wMonth: month as u16, wDay: day as u16, wHour: hour as u16, ..Default::default() };
        let mut utc = wall;
        let mut file = FILETIME::default();
        unsafe {
            TzSpecificLocalTimeToSystemTime(null(), &wall, &mut utc);
            SystemTimeToFileTime(&utc, &mut file);
        }
        let ticks = (file.dwHighDateTime as u64) << 32 | file.dwLowDateTime as u64;
        ticks as f64 / 10_000.0 - 11_644_473_600_000.0
    }
}

/// Only the tests run off Windows, and they use UTC.
#[cfg(not(windows))]
mod zone {
    use super::*;

    pub fn local(ms: f64) -> Local {
        let minutes = (ms / MINUTE).floor() as i64;
        Local {
            day: minutes.div_euclid(1440),
            hour: (minutes.rem_euclid(1440) / 60) as u32,
            minute: minutes.rem_euclid(60) as u32,
            second: (ms / 1000.0).rem_euclid(60.0) as u32,
        }
    }

    pub fn at_hour(day: i64, hour: u32) -> f64 {
        day as f64 * DAY + hour as f64 * HOUR
    }
}

pub use zone::{at_hour, local};

pub fn next_midnight(ms: f64) -> f64 {
    at_hour(local(ms).day + 1, 0)
}

pub fn now() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |d| d.as_millis() as f64)
}

/// How long until `ms`, the way a countdown reads.
pub fn countdown(ms: f64, now: f64) -> String {
    span(ms - now) + "后"
}

/// The same to the nearest day, hour or minute, for the narrow rows under a dial.
pub fn roughly(ms: f64, now: f64) -> String {
    let minutes = ((ms - now) / MINUTE).ceil().max(1.0);
    let hours = (minutes / 60.0).round();
    match minutes {
        ..60.0 => format!("{minutes}分后"),
        _ if hours < 24.0 => format!("{hours}小时后"),
        _ => format!("{}天后", (minutes / 1440.0).round()),
    }
}

/// How long ago something was.
pub fn ago(ms: f64, now: f64) -> String {
    match ((now - ms) / MINUTE) as i64 {
        ..1 => "刚刚".into(),
        m @ 1..60 => format!("{m} 分钟前"),
        m @ 60..1440 => format!("{} 小时前", m / 60),
        m => format!("{} 天前", m / 1440),
    }
}

fn span(ms: f64) -> String {
    let minutes = (ms / MINUTE).ceil().max(1.0) as i64;
    match (minutes / 1440, minutes % 1440 / 60, minutes % 60) {
        (0, 0, m) => format!("{m} 分钟"),
        (0, h, 0) => format!("{h} 小时"),
        (0, h, m) => format!("{h} 小时 {m} 分钟"),
        (d, 0, _) => format!("{d} 天"),
        (d, h, _) => format!("{d} 天 {h} 小时"),
    }
}

pub fn duration_name(minutes: i64) -> String {
    match minutes {
        m if m % 1440 == 0 => format!("{} 天", m / 1440),
        m if m % 60 == 0 => format!("{} 小时", m / 60),
        m => format!("{m} 分钟"),
    }
}

/// As short as it gets, the way the services write it themselves.
pub fn duration_mark(minutes: i64) -> String {
    match minutes {
        m if m % 1440 == 0 => format!("{}d", m / 1440),
        m if m % 60 == 0 => format!("{}h", m / 60),
        m => format!("{m}m"),
    }
}

/// ISO 8601 as the quota services write it. Without a zone it is read as UTC.
pub fn parse_iso(text: &str) -> Option<f64> {
    let (date, rest) = text.split_once('T')?;
    let mut parts = date.split('-');
    let year: i64 = parts.next().filter(|p| p.len() == 4)?.parse().ok()?;
    let month: u32 = parts.next()?.parse().ok()?;
    let day: u32 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let (time, offset) = match rest.find(['Z', '+', '-']) {
        Some(at) if rest.as_bytes()[at] == b'Z' => (&rest[..at], 0.0),
        Some(at) => {
            let digits: String = rest[at + 1..].chars().filter(|c| *c != ':').collect();
            let value: u32 = digits.parse().ok().filter(|_| digits.len() == 4)?;
            let minutes = (value / 100 * 60 + value % 100) as f64;
            (&rest[..at], if rest.as_bytes()[at] == b'-' { -minutes } else { minutes })
        }
        None => (rest, 0.0),
    };
    let mut fields = time.split(':');
    let hour: f64 = fields.next()?.parse().ok()?;
    let minute: f64 = fields.next()?.parse().ok()?;
    let second: f64 = fields.next().map_or(Some(0.0), |s| s.parse().ok())?;
    if hour > 24.0 || minute >= 60.0 || second >= 61.0 {
        return None;
    }
    let ms = days_from_civil(year, month, day) as f64 * DAY + hour * HOUR + (minute - offset) * MINUTE;
    Some(ms + (second * 1000.0).round())
}
