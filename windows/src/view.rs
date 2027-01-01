//! What the panel says: one reading per provider, and the wording for each situation.

use crate::plan::Quota;
use crate::refresh::State;
use crate::resets::{Event, Provider};
use crate::sources::provider;
use crate::when::{ago, countdown, duration_name, roughly, Local, MINUTE};

pub fn percent(value: f64) -> String {
    format!("{}%", value.round())
}
pub fn budget_percent(value:f64)->String {
    if !value.is_finite(){return "—".into();}
    let tenths=(value.max(0.)*10.).round() as u32;
    if tenths%10==0 {format!("{}%",tenths/10)}else{format!("{}.{}%",tenths/10,tenths%10)}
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
    pub target_reserve: Option<f64>,
    pub plan_pressure: bool,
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
            target_reserve:None, plan_pressure:false,
        }],
        is_stale: false,
    };
    providers.iter().zip(hands).map(dial).collect()
}

/// A timing only, never an increase to the account allowance.
#[derive(Clone, Debug, PartialEq)]
pub struct NextReset { pub at: f64, pub estimated: bool, pub label: String }

pub fn upcoming_reset(p: &Provider, now: f64) -> Option<NextReset> {
    if !matches!(p.status.as_str(), "live" | "demo") || !now.is_finite() { return None; }
    let weeks: Vec<_> = p.windows.iter().filter(|w| w.minutes()==10080 && w.known_reset().is_some() && w.reset_at.is_finite() &&
        w.reset_at > now && (0.0..=100.0).contains(&w.remaining) && w.observed_at.is_finite() &&
        w.observed_at > 0.0 && w.observed_at <= now && now-w.observed_at < 15.*MINUTE).collect();
    let global = p.announcement_scenario.as_ref().filter(|s| p.id=="codex" && (s.global||s.estimated) && s.at.is_finite() && s.valid_until.is_finite() &&
        scenario_valid(p, now) && weeks.len()==1 && s.at < weeks[0].reset_at).map(|s|s.at);
    let (at, estimated) = weeks.iter().map(|w| global.map_or((w.reset_at,false),|t|(t,true)))
        .min_by(|a,b|a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)))?;
    Some(NextReset { at, estimated, label:format!("{} {}{}",nickname(&p.id), if estimated{"预计"}else{""}, reset_clock(at,now)) })
}

/// The line with the next resets, under the dials.
pub const AGENDA: f64 = 22.0;

/// No extra height when every visible provider has no usable reset time, or the desktop is rings-only.
pub fn agenda_height(readings: &[Reading], rings_only: bool) -> f64 {
    crate::layout::HEIGHT + if !rings_only && readings.len()>1 && readings.iter().any(|r|r.next_reset.is_some()) {AGENDA}else{0.0}
}

pub fn reset_schedule<'a>(readings: impl Iterator<Item=&'a Reading>) -> Vec<String> {
    let visible: Vec<_> = readings.collect();
    if visible.len()<2 {return Vec::new();}
    let mut entries: Vec<_> = visible.iter().filter_map(|r|r.next_reset.as_ref().map(|n|(&r.id,n))).collect();
    entries.sort_by(|(a_id,a),(b_id,b)|a.at.total_cmp(&b.at).then(a_id.cmp(b_id)));
    entries.into_iter().map(|(_,n)|n.label.clone()).collect()
}

/// What one provider's rings show, and the lines under them once opened.
#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    pub id: String,
    pub name: &'static str,
    pub headline: Option<f64>,
    pub next_reset: Option<NextReset>,
    pub dial: Dial,
    /// The windows on the left of the detail, everything else on the right.
    pub windows: Vec<Line>,
    pub notes: Vec<Line>,
}

pub(crate) fn short_name(id: &str) -> &'static str {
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
            .filter(|w| w.minutes()!=10080 || weekly_projection(p,w,now).is_some_and(|v|v<0.0))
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
            let text = [quota_name(w), percent(w.remaining), if let Some(t)=conditional_horizon(p,w,now){format!("预计{}",compact_reset_clock(t,now))}else{w.known_reset().map_or("重置时间未知".into(), |t| reset_clock(t, now) + "重置")}];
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
            if let Some((w,projection)) = main.filter(|w|conditional_horizon(p,w,now).is_none()).and_then(|w|weekly_projection(p,w,now).map(|v|(*w,v))) {
                if projection<0.0 {
                    lines.push(note("重置前预计缺口", format!("约 {:.1} 个百分点",-projection)));
                } else {
                    lines.push(note("重置时预计剩余",percent(projection)));
                }
                if let Some(rate)=w.plan.as_ref().and_then(|p|p.daily_rate) {
                    lines.push(note("周期日均消耗",format!("约 {rate:.1}%/天")));
                }
            }
            let short=live.iter().filter(|w|w.minutes()!=10080)
                .filter_map(|w|Some((w.runs_out_at()?,*w)))
                .min_by(|a,b|a.0.total_cmp(&b.0));
            if let Some((at,w))=short.filter(|(_,w)|w.remaining>0.0) {
                lines.push(note(if main.is_some_and(|w|w.minutes()==10080) {"短窗预计用完"} else {"预计用完"},countdown(at,now)));
                if let Some(rate)=recent_rate(w,now) { lines.push(note("近况用速",format!("约 {rate:.2}%/h"))); }
            } else if main.is_some_and(|w|w.minutes()!=10080&&w.plan.as_ref().is_some_and(|p|p.state=="lasts-to-reset")) {
                lines.push(note("照现在的速度","够用到重置"));
            }
            if let Some((w,pace))=main.and_then(|w|active_pace(p,w,now).map(|pace|(*w,pace))) {
                if pace.early {lines.push(note("若重置，今天可用",budget_percent((w.remaining-pace.target_reserve).max(0.))));}
                else {
                    lines.push(if w.remaining<pace.target_reserve-0.5 {
                        note("今日已超计划",budget_percent(pace.target_reserve-w.remaining))
                    } else {
                        note(if observed_day_spend(w,pace){"今日还可用"}else{"今日建议"},budget_percent((w.remaining-pace.target_reserve).max(0.)))
                    });
                    lines.push(note("今日建议留到",budget_percent(pace.target_reserve)));
                    if !observed_day_spend(w,pace) {lines.push(note("实测起点",reset_clock(pace.anchor_at,now)));}
                }
            } else if let Some(budget) = main.filter(|w|w.minutes()==10080&&conditional_horizon(p,w,now).is_none()).and_then(|w| display_budget(p,w,now)) {
                // After a change of plan, say what it was before.
                let before = event.filter(|e| e.budget_to.map(budget_percent) == Some(budget_percent(budget))).and_then(|e| e.budget_from);
                let value = match before.map(budget_percent).filter(|b| *b != budget_percent(budget)) {
                    Some(before) => format!("{before} → {}", budget_percent(budget)),
                    None => budget_percent(budget),
                };
                lines.push(note("今日建议", value));
            }
        }
        let observed_new_cycle=p.status=="live"&&live.iter().filter(|w|w.minutes()==10080).count()==1&&p.announcement_scenario.as_ref().filter(|s|s.superseded).and_then(|s|s.retired_reset_at)
            .is_some_and(|at|live.iter().any(|w|w.minutes()==10080&&!w.reset_unknown&&crate::advice::fresh(w,now)&&(w.reset_at-at).abs()<=120_000.));
        let expired_estimate=p.scheduled_reset_estimate_through.is_some_and(|e|e<=now)||p.announcement_scenario.as_ref()
            .is_some_and(|s|s.estimated&&p.scheduled_reset_estimate_through.unwrap_or(s.at)<=now);
        let public_only=p.id=="codex"&&(p.announcement_scenario.as_ref().is_some_and(|s|s.superseded)||expired_estimate||
            p.scheduled_reset_precision.as_deref()==Some("by")&&p.scheduled_reset_estimate.is_none());
        if let Some(at)=p.scheduled_reset.filter(|at|*at>now){
            lines.push(note(if public_only{"公开重置预告"}else{"预计重置"},announcement_clock(at,p.scheduled_reset_precision.as_deref(),
                if expired_estimate{None}else{p.scheduled_reset_estimate},if expired_estimate{None}else{p.scheduled_reset_estimate_through},now)));
            if observed_new_cycle {lines.push(note("本账号已观察到新周期","全局重置尚未证实"));}
            if let Some(w)=live.iter().find(|w|w.minutes()==10080&&!w.reset_unknown){lines.push(note("常规重置",reset_clock(w.reset_at,now)));}
        }
        else if p.id=="codex"&&p.status=="live" {
            if let Some(w)=live.iter().find(|w|w.minutes()==10080&&!w.reset_unknown){lines.push(note("常规重置",reset_clock(w.reset_at,now)));}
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
        const SAID: [&str; 7] = ["low", "empty", "depleting", "scheduled", "card-announced", "card-expiring", "public-card-expiring"];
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
                caption: planning_caption(p, w, now),
                target_reserve: active_pace(p,w,now).map(|p|p.target_reserve),
                plan_pressure: active_pace(p,w,now).is_some_and(|p|w.remaining < p.target_reserve-0.5),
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
                target_reserve:None, plan_pressure:false,
            });
        }
        let dial = Dial { provider: p.id.clone(), hands, is_stale };
        Self { id: p.id.clone(), name, headline: headline.map(|w| w.remaining), next_reset: upcoming_reset(p,now), dial, windows, notes: lines }
    }
}

/// Local calendar time, rather than an assumed timezone or hardcoded hour.
pub fn reset_clock(ms: f64, now: f64) -> String {
    let date=crate::when::local(ms);
    let current=crate::when::local(now);
    let clock=format!("{}:{:02}",date.hour,date.minute);
    match date.day-current.day {
        0=>format!("今天 {clock}"),
        1=>format!("明天 {clock}"),
        2=>format!("后天 {clock}"),
        _=>{let (month,day)=date.month_day();format!("{month}月{day}日 {clock}")}
    }
}
/// A source deadline is not a clock prediction. Old cached fields have no precision.
pub fn announcement_clock(at:f64,precision:Option<&str>,estimate:Option<f64>,through:Option<f64>,now:f64)->String {
    match precision {
        Some("exact") => reset_clock(at,now),
        Some("by") => if let Some((start,end))=estimate.zip(through).filter(|(a,b)|a<b && *b<=at && *b>now) {
            {
                let e=crate::when::local(end);
                let right=if e.day==crate::when::local(start).day {format!("{}:{:02}",e.hour,e.minute)}else{reset_clock(end,now)};
                format!("{}–{}（推算）",reset_clock(start,now),right)
            }
        } else if let Some(t)=estimate.filter(|t|t.is_finite()&&*t>now&&*t<at) {
            format!("{}（推算）",reset_clock(t,now))
        } else { format!("最晚{}",reset_clock(at,now)) },
        _ => "时间未定".into(),
    }
}
fn schedule_event_line(e:&Event,name:&str,now:f64)->String{
    if let Some(at)=e.reset_at.filter(|t|t.is_finite()&&*t>now) {
        match e.schedule_precision.as_deref(){
            Some("exact")=>return format!("{name} 预计 {}重置",reset_clock(at,now)),
            Some("by") if e.schedule_estimate_through.is_none_or(|end|end>now)=>return format!("{name} 重置预告：{}",announcement_clock(at,Some("by"),e.schedule_estimate,e.schedule_estimate_through,now)),
            _=>{}
        }
    }
    format!("{name} 有重置预告")
}
fn scenario_valid(p: &Provider, now: f64) -> bool {
    p.id == "codex" && p.announcement_scenario.as_ref().is_some_and(|s|
        (s.exact||s.estimated) && !s.superseded && s.at > now && s.valid_until > now)
}
fn conditional_horizon(p:&Provider,w:&Quota,now:f64)->Option<f64>{
    if p.status!="live"||w.minutes()!=10080||w.reset_unknown||w.observed_at>now||now-w.observed_at>=15.*MINUTE||!scenario_valid(p,now){return None;}
    p.announcement_scenario.as_ref().map(|s|s.at).filter(|t|*t<w.reset_at)
}
fn active_pace<'a>(p:&Provider,w:&'a Quota,now:f64)->Option<&'a crate::plan::DailyPace> {
    let pace=w.daily_pace.as_ref()?;
    if p.status!="live"||w.minutes()!=10080||w.observed_at>now||now-w.observed_at>=15.*MINUTE||
       w.reset_unknown||w.reset_at<=now||(w.reset_at-pace.reset_at).abs()>120_000.||
       !(0.0..=100.0).contains(&pace.target_reserve)||!(0.0..=100.0).contains(&w.remaining)||
       !(pace.anchor_at>=pace.day_start&&w.observed_at>=pace.day_start&&w.observed_at>=pace.anchor_at)||
       pace.day_start!=crate::when::at_hour(crate::when::local(now).day,0)||
       pace.day_end!=crate::when::next_midnight(now){return None;}
    let early=conditional_horizon(p,w,now).is_some();
    if pace.early!=early||early&&p.announcement_scenario.as_ref().is_some_and(|s|(s.at-pace.horizon).abs()>120_000.) {return None;}
    Some(pace)
}
pub fn compact_reset_clock(at:f64,now:f64)->String {
    reset_clock(at,now)
}
/// Positive reserve (or negative shortage) at the confirmed weekly reset.
pub fn weekly_projection(p:&Provider,w:&Quota,now:f64)->Option<f64> {
    if p.status!="live" || w.minutes()!=10080 || !crate::advice::fresh(w,now) || w.reset_unknown {return None;}
    let plan=w.plan.as_ref()?;
    let rate=plan.daily_rate.filter(|v| (0.0..=100.0).contains(v))?;
    let projected=plan.projected_remaining_at_reset?;
    (plan.deadline==w.reset_at && rate.is_finite() && projected.is_finite() && projected >= -700.0 && projected<=w.remaining).then_some(projected)
}
fn observed_day_spend(w:&Quota,pace:&crate::plan::DailyPace)->bool {
    if w.minutes()!=10080||w.reset_unknown||w.observed_at<pace.anchor_at||pace.anchor_at<pace.day_start||pace.anchor_at>=pace.day_end||
       !(0.0..=100.0).contains(&pace.anchor_remaining)||w.remaining>pace.anchor_remaining||(w.reset_at-pace.reset_at).abs()>120_000. {return false;}
    if pace.anchor_at==pace.day_start {return true;}
    let cycle=w.reset_at-7.*crate::when::DAY;
    cycle>=pace.day_start&&cycle<pace.day_end&&pace.anchor_remaining==100.&&
        pace.anchor_at>=cycle-120_000.&&pace.anchor_at<=cycle+15.*MINUTE
}
fn display_budget(p:&Provider,w:&Quota,now:f64)->Option<f64> {
    if w.minutes()!=10080 {return w.budget().filter(|v|v.is_finite());}
    if w.daily_pace.as_ref().is_some_and(|pace|pace.early) && active_pace(p,w,now).is_none() {return None;}
    if p.announcement_scenario.as_ref().is_some_and(|s|!s.superseded&&!s.exact&&!s.estimated) {return None;}
    if p.status!="live" || w.reset_unknown || !w.reset_at.is_finite() || w.reset_at<=now ||
       !(0.0..=100.0).contains(&w.remaining) || w.observed_at<=0. || !crate::advice::fresh(w,now) ||
       crate::when::local(w.observed_at).day!=crate::when::local(now).day {return None;}
    Some(crate::plan::weekly_day_budget(w.remaining,now,w.reset_at))
}
pub fn planning_caption(p: &Provider, w: &Quota, now: f64) -> String {
    let fallback = || w.known_reset().map(|t| if w.minutes()==10080{reset_clock(t,now)}else{roughly(t,now)}).unwrap_or_else(||"重置时间未知".into());
    if p.status != "live" || w.minutes() != 10080 || w.observed_at > now ||
       now-w.observed_at >= 15.0*MINUTE || w.known_reset().is_none() { return fallback(); }
    if let Some(at)=conditional_horizon(p,w,now) { return format!("预计{}",compact_reset_clock(at,now)); }
    let Some(budget) = display_budget(p,w,now) else { return fallback(); };
    let pace=active_pace(p,w,now);
    let pressure=pace.is_some_and(|p|w.remaining<p.target_reserve-0.5);
    let available=pace.map_or(budget,|p|(w.remaining-p.target_reserve).max(0.));
    // One message per row. The projected balance and the reserve stay in the detail.
    if w.remaining<=0.0 {return fallback();}
    if pressure {return "今日超计划".into();}
    if weekly_projection(p,w,now).is_some_and(|v|v<0.0) {return "可能不够用".into();}
    // When all of it may be used today, the balance beside this already says so.
    if budget_percent(available)==budget_percent(w.remaining) {fallback()} else {format!("{} {}",if pace.is_some_and(|p|observed_day_spend(w,p)){"今日可用"}else{"今日建议"},budget_percent(available))}
}
fn recent_rate(q: &Quota, now: f64) -> Option<f64> {
    if q.observed_at > now || now-q.observed_at >= 15.0*MINUTE || q.remaining <= 0.0 ||
       q.plan.as_ref()?.confidence.as_deref() != Some("medium") { return None; }
    let eta = q.plan.as_ref()?.eta.filter(|t| *t > now)?;
    let r = q.remaining * 3_600_000.0 / (eta-q.observed_at);
    r.is_finite().then_some(r)
}

/// A provider that was never connected takes no room, unless there is nothing else to show.
pub fn shown(mut readings: Vec<Reading>) -> Vec<Reading> {
    let is_known = |r: &Reading| r.dial.is_stale || r.dial.hands[0].remaining.is_some() || r.dial.hands[0].caption != "未连接";
    if readings.iter().any(is_known) {
        readings.retain(is_known);
    }
    readings
}

pub(crate) const PROVIDERS: [&str; 4] = ["codex", "claude", "antigravity", "gemini"];

/// Keep the original three placeholders at first. A provider with an open window always takes priority.
pub(crate) fn missing_dial(state: Option<&State>, now: f64) -> Option<&'static str> {
    PROVIDERS.into_iter().rev().find(|id| {
        !state.is_some_and(|s| s.providers.iter().any(|p| p.id == *id && p.windows.iter().any(|w| w.reset_at > now)))
    })
}

pub fn readings(state: Option<&State>, now: f64) -> Vec<Reading> {
    readings_for(state, now, "claude")
}

pub(crate) fn readings_for(state: Option<&State>, now: f64, hidden_when_full: &str) -> Vec<Reading> {
    let omit = missing_dial(state, now).unwrap_or(hidden_when_full);
    PROVIDERS
        .into_iter()
        .filter(|id| *id != omit)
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
            let mut reading = Reading::new(p, event, now);
            if let Some(alternative) = state.and_then(|s| crate::advice::suggestion(p, &s.providers, omit, now)) {
                reading.notes.push(note(format!("额度紧张，可考虑 {}", nickname(alternative)), ""));
            }
            reading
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
        readings.iter().map(|r| {
            let value=r.headline.map_or("未连接".into(),percent);
            let pace=r.dial.hands.iter().find(|h|h.target_reserve.is_some()).map(|h|
                format!("，{}，今日建议留到 {}{}",h.caption,budget_percent(h.target_reserve.unwrap()),if h.plan_pressure{"，已超计划"}else{""})).unwrap_or_default();
            format!("{} {}{}",r.name,value,pace)
        }).collect();
    let mut summary = parts.join("\n");
    let schedule=reset_schedule(readings.iter());
    if !schedule.is_empty(){summary.push_str("\n周额重置 ");summary.push_str(&schedule.join(" · "));}
    summary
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
        "scheduled" => schedule_event_line(e,name,now),
        "schedule-missed" if e.schedule_precision.as_deref()==Some("exact") => "预告的重置还没到账".into(),
        "schedule-missed" => "旧重置预告已过期".into(),
        "schedule-cancelled" if e.schedule_precision.as_deref().is_some_and(|p|p!="unknown") => "重置预告取消了".into(),
        "schedule-cancelled" => "旧重置预告不再有效".into(),
        "depleting" if e.duration_minutes==Some(10080) => format!("{name} 周额预计不足"),
        "depleting" => format!("{name} 预计提前用完"),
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
        "scheduled" => schedule_event_line(e,name,now),
        "schedule-missed" if e.schedule_precision.as_deref()==Some("exact") => format!("{name} 预告的重置还没到"),
        "schedule-missed" => format!("{name} 旧重置预告已过期"),
        "schedule-cancelled" if e.schedule_precision.as_deref().is_some_and(|p|p!="unknown") => format!("{name} 的重置预告取消了"),
        "schedule-cancelled" => format!("{name} 旧重置预告不再有效"),
        "depleting" if e.duration_minutes==Some(10080) => format!("{name} 周额按日均预计不足"),
        "depleting" => format!("{name} 预计提前用完，约 {}", time(e.runs_out_at)),
        "low" if e.duration_minutes==Some(10080) => format!("{name} 只剩 {}",percent(e.left.unwrap_or(0.0))),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn daily_marker_requires_current_reading_after_anchor() {
        let day_start = crate::when::at_hour(crate::when::local(1_798_122_000_000.).day,0);
        let now = day_start + 2.*MINUTE;
        let cycle = now+7.*crate::when::DAY;
        let mut w = Quota::new("weekly".into(),"7d",Some(60.),Some(cycle),Some(10080),now).unwrap();
        let pace = crate::plan::DailyPace { day_start, day_end:crate::when::next_midnight(now),
            reset_at:cycle,horizon:cycle,early:false,anchor_at:day_start+MINUTE,anchor_remaining:60.,target_reserve:50. };
        w.daily_pace=Some(pace.clone());
        let p=provider("codex","live",vec![w.clone()]);
        assert_eq!(active_pace(&p,&w,now).map(|p|p.target_reserve),Some(50.));
        w.observed_at=day_start-1000.;
        assert!(active_pace(&p,&w,now).is_none(),"previous day, less than 15 minutes ago");
        w.observed_at=day_start+1000.;
        assert!(active_pace(&p,&w,now).is_none(),"today, but before the baseline");
        w.observed_at=pace.anchor_at;
        assert!(active_pace(&p,&w,now).is_some(),"exact baseline is valid");
        for remaining in [-1.,101.,f64::NAN] {
            w.remaining=remaining;
            assert!(active_pace(&p,&w,now).is_none());
        }
        w.remaining=40.;
        assert!(active_pace(&p,&w,now).is_some(),"a fresh valid reading restores the marker");
    }

    #[test]
    fn available_providers_take_priority_over_placeholders() {
        let now = 1_798_170_000_000.0;
        for mask in 0..16 {
            let mut state = State::default();
            let mut active = Vec::new();
            for (i, id) in PROVIDERS.into_iter().enumerate() {
                let open = mask & (1 << i) != 0;
                if open { active.push(id) }
                let end = if open { now + MINUTE } else { now };
                let q = Quota::new(id.into(), "7d", Some(20.0), Some(end), Some(10080), now).unwrap();
                state.providers.push(provider(id, "stale", vec![q]));
            }
            for hidden in PROVIDERS {
                let all = readings_for(Some(&state), now, hidden);
                let slots: Vec<_> = all.iter().map(|r| r.id.as_str()).collect();
                assert_eq!(slots.len(), 3);
                match active.len() {
                    0 => assert_eq!(slots, &PROVIDERS[..3]),
                    4 => assert!(!slots.contains(&hidden)),
                    _ => assert!(active.iter().all(|id| slots.contains(id)), "{active:?} -> {slots:?}"),
                }
            }
        }
    }
}

#[cfg(test)]
mod reset_schedule_tests {
    use super::*;
    use crate::{plan::Quota, resets::AnnouncementScenario, sources::provider, when::HOUR};
    #[test]
    fn next_reset_is_sorted_fresh_and_never_counts_banked() {
        let now=1_798_122_000_000.;
        let w=|id:&str,h:f64,m:i64|Quota::new(id.into(),"window",Some(50.),Some(now+h*HOUR),Some(m),now).unwrap();
        let mut codex=provider("codex","live",vec![w("w",48.,10080)]);
        codex.announcement_scenario=Some(AnnouncementScenario {retired_reset_at:None,estimated:false,at:now+8.*HOUR,exact:true,url:"https://example.invalid".into(),global:true,superseded:false,valid_until:now+12.*MINUTE});
        let claude=provider("claude","live",vec![w("w",48.,10080),w("h",10.5,300)]);
        let anti=provider("antigravity","live",vec![w("h",18.,300),w("w",72.,10080)]);
        let readings=[Reading::new(&anti,None,now),Reading::new(&claude,None,now),Reading::new(&codex,None,now)];
        let ordered=reset_schedule(readings.iter());
        assert_eq!(ordered.len(),3);assert!(ordered[0].starts_with("Codex 预计"));assert!(ordered[1].starts_with("Claude "));assert!(ordered[2].starts_with("Anti "));
        assert!(reset_schedule(readings[..1].iter()).is_empty());
        assert_eq!(agenda_height(&readings,false),crate::layout::HEIGHT+AGENDA);
        assert_eq!(agenda_height(&readings,true),crate::layout::HEIGHT);
        assert_eq!(agenda_height(&readings[..1],false),crate::layout::HEIGHT);
        let mut no_entries=readings.clone();for r in &mut no_entries{r.next_reset=None;}
        assert_eq!(agenda_height(&no_entries,false),crate::layout::HEIGHT);
        let next=upcoming_reset(&codex,now).unwrap();assert_eq!(next.at,now+8.*HOUR);assert!(next.estimated);
        assert_eq!(codex.windows[0].remaining,50.);assert_eq!(codex.windows[0].reset_at,now+48.*HOUR);
        codex.windows.push(w("h",1.,300));assert!(upcoming_reset(&codex,now).unwrap().estimated);codex.windows.pop();
        { let mut p=codex.clone();
            p.announcement_scenario.as_mut().unwrap().global=false;
            assert_eq!(upcoming_reset(&p,now).unwrap().at,now+48.*HOUR);
        }
        codex.announcement_scenario.as_mut().unwrap().superseded=true;
        assert_eq!(upcoming_reset(&codex,now).unwrap().at,now+48.*HOUR);
        codex.announcement_scenario.as_mut().unwrap().superseded=false;
        assert_eq!(upcoming_reset(&codex,now+12.*MINUTE).unwrap().at,now+48.*HOUR);
        let mut bad=codex.clone();bad.status="stale".into();assert!(upcoming_reset(&bad,now).is_none());
        let mut bad=codex.clone();bad.windows[0].observed_at=now-15.*MINUTE;assert!(upcoming_reset(&bad,now).is_none());
        let mut bad=codex.clone();bad.windows[0].observed_at=now+1.;assert!(upcoming_reset(&bad,now).is_none());
        let mut bad=codex.clone();bad.windows[0].reset_unknown=true;assert!(upcoming_reset(&bad,now).is_none());
        let mut bad=codex.clone();bad.windows[0].reset_at=now;assert!(upcoming_reset(&bad,now).is_none());
        let mut full=w("full",1.,300);full.remaining=100.;full.used=0.;
        let restored=provider("codex","live",vec![full.clone(),w("w",48.,10080)]);
        assert_eq!(upcoming_reset(&restored,now).unwrap().at,now+48.*HOUR);
        assert!(upcoming_reset(&provider("codex","live",vec![full]),now).is_none());
        let mut full_week=w("w",48.,10080);full_week.remaining=100.;full_week.used=0.;
        assert_eq!(upcoming_reset(&provider("codex","live",vec![full_week]),now).unwrap().at,now+48.*HOUR);
    }
}
