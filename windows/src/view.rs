//! What the panel says: one reading per provider, and the wording for each situation.

use crate::plan::Quota;
use crate::refresh::State;
use crate::resets::{Event, Provider};
use crate::sources::provider;
use crate::when::{ago, countdown, duration_name, roughly, Local, MINUTE};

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
    /// A window: its name, what is left, and when it resets. A short one belongs to the inner ring.
    Window { text: [String; 3], is_inner: bool, is_low: bool },
}

/// One allowance: a ring, and a line of small text.
#[derive(Clone, Debug, PartialEq)]
pub struct Hand {
    pub id: String,
    pub remaining: Option<f64>,
    pub value: String,
    pub title: String,
    pub caption: String,
}

/// One provider's dial. The last hand is the outer ring; a shorter window goes inside it.
#[derive(Clone, Debug, PartialEq)]
pub struct Dial {
    pub provider: String,
    pub hands: Vec<Hand>,
    pub is_stale: bool,
}

impl Dial {
    /// The hand with the least left, which the large number shows.
    pub fn tightest(&self) -> usize {
        let left = |i: &usize| self.hands[*i].remaining.unwrap_or(0.0);
        (0..self.hands.len()).min_by(|a, b| left(a).total_cmp(&left(b))).unwrap_or(0)
    }
}

/// Hours, minutes and seconds on these providers' dials, for the hidden clock.
pub fn clock_dials(now: Local, providers: &[String]) -> Vec<Dial> {
    let (h, m, s) = (now.hour, now.minute, now.second);
    let hands = [("时", h, (h % 12 * 60 + m) as f64 / 7.2), ("分", m, m as f64 / 0.6), ("秒", s, s as f64 / 0.6)];
    let dial = |(provider, (title, digits, share)): (&String, (&str, _, f64))| Dial {
        provider: provider.clone(),
        hands: vec![Hand {
            id: format!("{title}-clock"),
            remaining: Some(share),
            value: format!("{digits:02}"),
            title: title.into(),
            caption: String::new(),
        }],
        is_stale: false,
    };
    providers.iter().zip(hands).map(dial).collect()
}

/// What one provider's rings show, and the lines under them once opened.
#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    pub id: String,
    pub name: &'static str,
    pub headline: Option<f64>,
    pub dial: Dial,
    /// The windows on the left of the detail, everything else on the right.
    pub windows: Vec<Line>,
    pub notes: Vec<Line>,
}

fn short_name(id: &str) -> &'static str {
    match id {
        "codex" => "Codex",
        "claude" => "Claude",
        "gemini" => "Gemini",
        _ => "Antigravity",
    }
}

/// Where there is little room.
fn nickname(id: &str) -> &'static str {
    if id == "antigravity" { "Anti" } else { short_name(id) }
}

fn note(title: impl Into<String>, value: impl Into<String>) -> Line {
    Line::Pair(title.into(), value.into())
}

impl Reading {
    fn new(p: &Provider, event: Option<&Event>, now: f64) -> Self {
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
            let text = [quota_name(w), percent(w.remaining), w.known_reset().map_or("重置时间未知".into(), |t| countdown(t, now) + "重置")];
            Line::Window { text, is_inner: w.minutes() < 10080, is_low: w.remaining <= 10.0 }
        };
        let (mut windows, mut lines): (Vec<Line>, Vec<Line>) = (Vec::new(), Vec::new());
        if live.is_empty() {
            windows.push(note(
                match p.id.as_str() {
                    _ if !p.windows.is_empty() => "已到重置时间，等下次更新",
                    "codex" => "使用 Codex 后读取本机记录",
                    "claude" => "打开 Claude 桌面版后会自动显示",
                    _ => "打开 Antigravity 桌面版后刷新",
                },
                "",
            ));
        } else if groups.is_empty() {
            windows.extend(live.iter().map(row));
            if p.id == "codex" {
                if let Some(plan) = live.iter().max_by(|a,b| a.observed_at.total_cmp(&b.observed_at)).and_then(|w| w.membership.as_deref()) {
                    windows.push(note(format!("来自您的 {plan} 会员"), ""));
                }
            } else if p.id == "gemini" {
                windows.push(note("来源：Gemini · 用量限额", ""));
            }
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
                lines.push(note(if p.id == "gemini" { "上次读数 · 打开 Gemini 后可手动刷新" } else { "上次读到的数据，还没更新" }, ""));
            }
        } else {
            let main = if groups.len() > 1 { None } else { live.last() };
            if let Some((at, _)) = running_out.filter(|(_, w)| w.remaining > 0.0) {
                lines.push(note("预计用完", countdown(at, now)));
            } else if running_out.is_none() && main.and_then(|w| w.plan.as_ref()).is_some_and(|p| p.state == "lasts-to-reset") {
                lines.push(note("照现在的速度", "够用到重置"));
            }
            if let Some(budget) = main.and_then(|w| w.budget()) {
                // After a change of plan, say what it was before.
                let before = event.filter(|e| e.budget_to.map(percent) == Some(percent(budget))).and_then(|e| e.budget_from);
                let value = match before.map(percent).filter(|b| *b != percent(budget)) {
                    Some(before) => format!("{before} → {}", percent(budget)),
                    None => percent(budget),
                };
                lines.push(note("今天建议最多再用", value));
            }
        }
        if let Some(at) = p.scheduled_reset.filter(|at| *at > now) {
            lines.push(note("公告预计重置", countdown(at, now)));
        }
        if let Some(bank) = &p.bank_plan {
            let expiry = bank.expires_at.map_or("到期时间未知".into(), |t| if t > now { countdown(t, now) + "到期" } else { "已到期".into() });
            lines.push(note(format!("重置券 {} 张", bank.count), expiry));
            if bank.advice == "wait-for-natural-reset" {
                lines.push(note("重置券先留着", "等到点重置"));
            } else if let Some(at) = bank.planned_at {
                let when = if at > now { countdown(at, now) } else { "现在".into() };
                lines.push(note("建议核查", when));
            }
        }
        if let Some(t) = p.public_card.as_ref().and_then(|c| c.expires_at).filter(|t| *t > now) {
            lines.push(note("官方重置券", countdown(t, now) + "到期"));
        }
        // The lines above already say these.
        const SAID: [&str; 6] = ["low", "empty", "scheduled", "card-announced", "card-expiring", "public-card-expiring"];
        if let Some(event) = event.filter(|e| !SAID.contains(&e.kind.as_str())) {
            lines.push(note(event_title(event, now), ago(event.at, now)));
        }

        let name = short_name(&p.id);
        let mut hands: Vec<Hand> = Vec::new();
        for w in &live {
            let title = quota_name(w);
            let hand = Hand {
                id: p.id.clone() + &title,
                remaining: Some(w.remaining),
                value: percent(w.remaining),
                title,
                caption: w.known_reset().map(|t| roughly(t, now)).unwrap_or_default(),
            };
            // Separate pools of the same length share a ring, which follows the tighter one.
            match hands.iter_mut().find(|h| h.id == hand.id) {
                Some(shared) if hand.remaining < shared.remaining => *shared = hand,
                Some(_) => {}
                None => hands.push(hand),
            }
        }
        // A dial has room for two rings: the shortest and the longest window.
        if hands.len() > 2 {
            hands.drain(1..hands.len() - 1);
        }
        if hands.is_empty() {
            let waiting = if p.windows.is_empty() { "未连接" } else { "等待更新" };
            hands.push(Hand {
                id: p.id.clone(),
                remaining: None,
                value: "—".into(),
                title: nickname(&p.id).into(),
                caption: waiting.into(),
            });
        }
        let dial = Dial { provider: p.id.clone(), hands, is_stale };
        Self { id: p.id.clone(), name, headline: headline.map(|w| w.remaining), dial, windows, notes: lines }
    }
}

/// A provider that was never connected takes no room, unless there is nothing else to show.
pub fn shown(mut readings: Vec<Reading>) -> Vec<Reading> {
    let is_known = |r: &Reading| r.dial.is_stale || r.dial.hands[0].remaining.is_some() || r.dial.hands[0].caption != "未连接";
    if readings.iter().any(is_known) {
        readings.retain(is_known);
    }
    readings
}

pub fn readings(state: Option<&State>, now: f64) -> Vec<Reading> {
    // Keep the two Google products separate in the three-slot layout.
    let has = |id: &str| state.is_some_and(|s| s.providers.iter().any(|p| p.id == id && p.windows.iter().any(|w| w.reset_at > now)));
    let slots = match (has("gemini"), has("antigravity")) {
        (true, true) => ["codex", "antigravity", "gemini"],
        (true, false) => ["codex", "claude", "gemini"],
        _ => ["codex", "claude", "antigravity"],
    };
    slots
        .into_iter()
        .map(|id| {
            let found = state.and_then(|s| s.providers.iter().find(|p| p.id == id));
            let event = state.and_then(|s| s.events.iter().rev().find(|e| e.provider == id));
            let missing;
            let p = match found {
                Some(p) => p,
                None => {
                    missing = provider(id, "unavailable", Vec::new());
                    &missing
                }
            };
            Reading::new(p, event, now)
        })
        .collect()
}

/// When this provider was last heard of, which may be earlier than the last refresh.
pub fn updated_text(state: Option<&State>, id: &str, now: f64) -> String {
    let Some(state) = state else { return "正在读取额度".into() };
    let windows = state.providers.iter().filter(|p| p.id == id).flat_map(|p| &p.windows);
    let read = windows.map(|w| w.observed_at).max_by(f64::total_cmp).unwrap_or(state.updated_at);
    match ((now - read) / MINUTE) as i64 {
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

/// A line in the provider's own detail, which already says its name.
pub fn event_title(e: &Event, now: f64) -> String {
    let name = short_name(&e.provider);
    let codex = e.provider == "codex";
    match e.kind.as_str() {
        "natural" => "到点重置了".into(),
        "announced" if codex => "Tibo 重置了额度".into(),
        "announced" => "官方重置了额度".into(),
        "card" => "用重置券恢复了".into(),
        "card-likely" => "应该是用了重置券".into(),
        "card-added" => "多了一张重置券".into(),
        "card-announced" => "官方发了重置券".into(),
        "announcement" if codex => "Tibo 宣布重置额度".into(),
        "announcement" => "官方宣布重置额度".into(),
        "scheduled" => format!("{name} 预计 {}重置", countdown(e.reset_at.unwrap_or(now), now)),
        "schedule-missed" => "预告的重置还没到账".into(),
        "schedule-cancelled" => "重置预告取消了".into(),
        "low" => format!("{name} 只剩 {}", percent(e.left.unwrap_or(0.0))),
        "empty" => format!("{name} {}额度用完了", e.duration_minutes.map(duration_name).unwrap_or_default()),
        "card-expiring" => format!("{name} 重置券快到期了"),
        "public-card-expiring" => format!("{name} 官方重置券快到期了"),
        _ if e.to.unwrap_or(0.0) >= 95.0 => "额度提前重置了".into(),
        _ => "额度变多了".into(),
    }
}

/// The one line on the capsule: what happened, and the one thing worth knowing about it.
pub fn event_line(e: &Event, now: f64) -> String {
    let name = nickname(&e.provider);
    let codex = e.provider == "codex";
    let time = |t: Option<f64>| countdown(t.unwrap_or(now), now);
    let full = |why: &str| if e.to.unwrap_or(0.0) >= 95.0 { format!("{name} 回满了{why}") } else { format!("{name} 额度变多了{why}") };
    match e.kind.as_str() {
        "natural" => full("，到点重置"),
        "announced" => full(if codex { "，Tibo 重置" } else { "，官方重置" }),
        "card" => full("，用了重置券"),
        "card-likely" => full("，应该是用了重置券"),
        "early" if e.to.unwrap_or(0.0) >= 95.0 => format!("{name} 提前回满了"),
        "card-added" => format!("{name} 多了一张重置券"),
        "card-announced" => format!("{name} 官方发了重置券"),
        "announcement" => format!("{}宣布重置 {name}，等到账", if codex { "Tibo " } else { "官方" }),
        "scheduled" => format!("{name} 预计 {}重置", time(e.reset_at)),
        "schedule-missed" => format!("{name} 预告的重置还没到"),
        "schedule-cancelled" => format!("{name} 的重置预告取消了"),
        "low" => match e.runs_out_at {
            Some(t) => format!("{name} 只剩 {}，约 {}用完", percent(e.left.unwrap_or(0.0)), countdown(t, now)),
            None if e.reset_at.is_none() => format!("{name} 只剩 {}", percent(e.left.unwrap_or(0.0))),
            None => format!("{name} 只剩 {}，{}重置", percent(e.left.unwrap_or(0.0)), time(e.reset_at)),
        },
        "empty" if e.reset_at.is_none() => event_title(e, now),
        "empty" => format!("{name} {}用完了，{}恢复", e.duration_minutes.map(duration_name).unwrap_or_default(), time(e.reset_at)),
        "card-expiring" => format!("{name} 重置券 {}到期", time(e.expires_at)),
        "public-card-expiring" => format!("{name} 重置券 {}到期", time(e.expires_at)),
        _ => full(""),
    }
}

/// The last reset of each provider that is newer than what `cheered` has for it.
/// An announcement alone is no reset. A five-hour window on schedule gets no event at all.
pub fn reasons_to_cheer(events: &[Event], cheered: impl Fn(&str) -> f64) -> Vec<&Event> {
    const RESETS: [&str; 5] = ["natural", "announced", "card", "card-likely", "early"];
    let mut found: Vec<&Event> = Vec::new();
    for e in events.iter().filter(|e| RESETS.contains(&e.kind.as_str()) && e.at > cheered(&e.provider)) {
        found.retain(|f| f.provider != e.provider);
        found.push(e);
    }
    found
}
