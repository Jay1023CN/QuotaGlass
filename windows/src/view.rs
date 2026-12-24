//! What the panel says: one reading per provider, and the wording for each situation.

use crate::plan::Quota;
use crate::refresh::State;
use crate::resets::{Event, Provider};
use crate::sources::provider;
use crate::when::{clock, countdown, duration_name, Local, MINUTE};

pub fn percent(value: f64) -> String {
    format!("{}%", value.round())
}

pub fn quota_name(q: &Quota) -> String {
    q.duration_minutes.map_or_else(|| q.label.clone(), duration_name)
}

#[derive(Clone, Debug, PartialEq)]
pub enum Line {
    Pair(String, String),
    Group(String),
}

/// One ring with its three lines of text.
#[derive(Clone, Debug, PartialEq)]
pub struct Dial {
    pub id: String,
    pub provider: String,
    pub remaining: Option<f64>,
    pub value: String,
    pub title: String,
    pub caption: String,
    pub is_stale: bool,
}

/// Hours, minutes and seconds, for the hidden clock.
pub fn clock_dials(now: Local) -> Vec<Dial> {
    let (h, m, s) = (now.hour, now.minute, now.second);
    [("codex", "时", h, (h % 12 * 60 + m) as f64 / 7.2), ("claude", "分", m, m as f64 / 0.6), ("antigravity", "秒", s, s as f64 / 0.6)]
        .map(|(provider, title, digits, share)| Dial {
            id: format!("{provider}-clock"),
            provider: provider.into(),
            remaining: Some(share),
            value: format!("{digits:02}"),
            title: title.into(),
            caption: String::new(),
            is_stale: false,
        })
        .into()
}

/// What one provider's rings show, and the lines under them once opened.
#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    pub id: String,
    pub name: &'static str,
    pub headline: Option<f64>,
    /// One ring for each length of window.
    pub dials: Vec<Dial>,
    /// The windows on the left of the detail, everything else on the right.
    pub windows: Vec<Line>,
    pub notes: Vec<Line>,
}

fn short_name(id: &str) -> &'static str {
    match id {
        "codex" => "Codex",
        "claude" => "Claude",
        _ => "Antigravity",
    }
}

fn note(title: impl Into<String>, value: impl Into<String>) -> Line {
    Line::Pair(title.into(), value.into())
}

impl Reading {
    fn new(p: &Provider, scheduled: Option<f64>, event: Option<&Event>, now: f64) -> Self {
        let mut live: Vec<&Quota> = p.windows.iter().filter(|w| w.reset_at > now).collect();
        live.sort_by_key(|w| w.minutes());
        // A window about to run out matters more than one that is merely lower.
        let running_out = live
            .iter()
            .filter_map(|w| Some((w.runs_out_at()?, *w)))
            .min_by(|a, b| a.0.total_cmp(&b.0));
        let lowest = live.iter().copied().min_by(|a, b| a.remaining.total_cmp(&b.remaining));
        let headline = running_out.map(|r| r.1).or(lowest);
        let is_stale = p.status == "stale";

        let mut groups: Vec<&str> = Vec::new();
        for group in live.iter().filter_map(|w| w.group.as_deref()) {
            if !groups.contains(&group) {
                groups.push(group);
            }
        }
        let row = |w: &&Quota| {
            note(format!("{}  {}", quota_name(w), percent(w.remaining)), clock(w.reset_at, now) + " 重置")
        };
        let (mut windows, mut lines): (Vec<Line>, Vec<Line>) = (Vec::new(), Vec::new());
        if live.is_empty() {
            windows.push(note(
                match p.id.as_str() {
                    _ if !p.windows.is_empty() => "已到重置时间，等下次更新",
                    "codex" => "登录 Codex 后会自动显示",
                    "claude" => "接上 Claude Code 状态栏后显示",
                    _ => "安装并登录 agy 后会自动显示",
                },
                "",
            ));
        } else if groups.is_empty() {
            windows.extend(live.iter().map(row));
        } else {
            // The first pool goes on the left, any other on the right.
            for (i, group) in groups.iter().enumerate() {
                let side = if i == 0 { &mut windows } else { &mut lines };
                side.push(Line::Group(group.to_string()));
                side.extend(live.iter().filter(|w| w.group.as_deref() == Some(*group)).map(row));
            }
        }

        if is_stale {
            if !live.is_empty() {
                lines.push(note("上次读到的数据，还没更新", ""));
            }
        } else {
            if let Some((at, _)) = running_out.filter(|(_, w)| w.remaining > 0.0) {
                lines.push(note("预计用完", clock(at, now)));
            }
            let main = if groups.len() > 1 { None } else { live.last() };
            if let Some(budget) = main.and_then(|w| w.budget()) {
                lines.push(note("今天建议最多再用", percent(budget)));
            }
        }
        if let Some(at) = scheduled.filter(|at| *at > now) {
            lines.push(note("公告预计重置", clock(at, now)));
        }
        if let Some(bank) = &p.bank_plan {
            let expiry = bank.expires_at.map_or("到期时间未知".into(), |t| clock(t, now) + " 到期");
            lines.push(note(format!("重置券 {} 张", bank.count), expiry));
            if let Some(at) = bank.planned_at {
                lines.push(note("建议使用时间", clock(at, now) + " 前"));
            } else if bank.advice == "wait-for-public-reset" {
                lines.push(note("重置券先留着", "等官方重置"));
            } else if bank.advice == "wait-for-natural-reset" {
                lines.push(note("重置券先留着", "等到点重置"));
            }
        }
        if let Some(t) = p.public_card.as_ref().and_then(|c| c.expires_at).filter(|t| *t > now) {
            lines.push(note("官方重置券", clock(t, now) + " 到期"));
        }
        // The lines above already say these.
        const SAID: [&str; 6] = ["low", "empty", "scheduled", "card-announced", "card-expiring", "public-card-expiring"];
        if let Some(event) = event.filter(|e| !SAID.contains(&e.kind.as_str())) {
            lines.push(note(event_title(event, now), clock(event.at, now)));
        }

        let name = short_name(&p.id);
        let short = if p.id == "antigravity" { "Anti" } else { name };
        let mut dials: Vec<Dial> = Vec::new();
        for w in &live {
            let length = quota_name(w);
            let id = p.id.clone() + &length;
            let dial = Dial {
                provider: p.id.clone(),
                remaining: Some(w.remaining),
                value: percent(w.remaining),
                title: format!("{short} {length}"),
                caption: countdown(w.reset_at, now) + "重置",
                is_stale,
                id,
            };
            // Separate pools of the same length share a ring, which follows the tighter one.
            match dials.iter_mut().find(|d| d.id == dial.id) {
                Some(shared) if dial.remaining < shared.remaining => *shared = dial,
                Some(_) => {}
                None => dials.push(dial),
            }
        }
        if dials.is_empty() {
            dials.push(Dial {
                id: p.id.clone(),
                provider: p.id.clone(),
                remaining: None,
                value: "—".into(),
                title: short.into(),
                caption: if p.windows.is_empty() { "未连接" } else { "等待更新" }.into(),
                is_stale,
            });
        }
        Self { id: p.id.clone(), name, headline: headline.map(|w| w.remaining), dials, windows, notes: lines }
    }
}

pub fn readings(state: Option<&State>, now: f64) -> Vec<Reading> {
    ["codex", "claude", "antigravity"]
        .into_iter()
        .map(|id| {
            let found = state.and_then(|s| s.providers.iter().find(|p| p.id == id));
            let scheduled = state.and_then(|s| s.reset_signal.as_ref()?.scheduled.as_ref()).filter(|_| id == "codex");
            let event = state.and_then(|s| s.events.iter().rev().find(|e| e.provider == id));
            let missing;
            let p = match found {
                Some(p) => p,
                None => {
                    missing = provider(id, "unavailable", Vec::new());
                    &missing
                }
            };
            Reading::new(p, scheduled.map(|s| s.at), event, now)
        })
        .collect()
}

pub fn updated_text(state: Option<&State>, now: f64) -> String {
    let Some(state) = state else { return "正在读取额度".into() };
    match ((now - state.updated_at) / MINUTE) as i64 {
        ..1 => "刚刚更新".into(),
        m @ 1..60 => format!("{m} 分钟前更新"),
        m => format!("{} 小时前更新", m / 60),
    }
}

/// The tray tooltip, which Windows also reads aloud.
pub fn summary(readings: &[Reading]) -> String {
    let parts: Vec<String> =
        readings.iter().map(|r| format!("{} {}", r.name, r.headline.map_or("未连接".into(), percent))).collect();
    parts.join("\n")
}

pub fn event_title(e: &Event, now: f64) -> String {
    let name = short_name(&e.provider);
    let codex = e.provider == "codex";
    match e.kind.as_str() {
        "natural" => format!("{name} 到点重置了"),
        "announced" if codex => "Tibo 重置了 Codex 额度".into(),
        "announced" => format!("官方重置了 {name} 额度"),
        "card" => format!("已用重置券，{name} 额度恢复"),
        "card-likely" => format!("{name} 额度恢复，应该是用了重置券"),
        "card-added" => format!("{name} 多了一张重置券"),
        "card-announced" => format!("{name} 发了重置券"),
        "announcement" if codex => "Tibo 宣布重置 Codex 额度".into(),
        "announcement" => format!("官方宣布重置 {name} 额度"),
        "scheduled" => format!("Codex 预计{} 重置", clock(e.reset_at.unwrap_or(now), now)),
        "schedule-missed" => "预告的重置还没到账".into(),
        "schedule-cancelled" => "Codex 的重置预告取消了".into(),
        "low" => format!("{name} 只剩 {}", percent(e.left.unwrap_or(0.0))),
        "empty" => format!("{name} {}额度用完了", e.duration_minutes.map(duration_name).unwrap_or_default()),
        "card-expiring" => format!("{name} 重置券快到期了"),
        "public-card-expiring" => format!("{name} 官方重置券快到期了"),
        _ if e.to.unwrap_or(0.0) >= 95.0 => format!("{name} 额度提前重置了"),
        _ => format!("{name} 额度变多了"),
    }
}

pub fn event_body(e: &Event, now: f64) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    match e.kind.as_str() {
        "announcement" => lines.push("你的账户更新后，会重新规划用量".into()),
        "card-announced" => lines.push("符合条件的账户可以使用".into()),
        "scheduled" => lines.push("来自公告，以账户实际重置为准".into()),
        "schedule-missed" | "schedule-cancelled" => lines.push("已按原来的重置时间安排用量".into()),
        "low" => {
            lines.extend(e.runs_out_at.map(|t| format!("照现在的速度，{} 用完", clock(t, now))));
            lines.extend(e.reset_at.map(|t| clock(t, now) + " 重置"));
        }
        "empty" => lines.extend(e.reset_at.map(|t| clock(t, now) + " 恢复")),
        _ => {}
    }
    if let Some(t) = e.expires_at {
        lines.push(clock(t, now) + " 到期");
    }
    match e.kind.as_str() {
        "card-expiring" => lines.push("需要你手动使用，过期作废".into()),
        "public-card-expiring" => lines.push("符合条件的话，记得去用".into()),
        _ => {}
    }
    if let (Some(from), Some(to)) = (e.from, e.to) {
        let name = e.duration_minutes.map(duration_name).unwrap_or_default();
        lines.push(format!("{name}额度 {} → {}", percent(from), percent(to)));
    }
    if let (Some(from), Some(to)) = (e.budget_from.map(percent), e.budget_to.map(percent)) {
        if from != to {
            lines.push(format!("今天建议用量 {from} → {to}"));
        }
    }
    lines.truncate(2);
    lines
}
