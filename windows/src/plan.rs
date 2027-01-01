//! Quota windows, depletion forecasts and reset-credit advice. The rules match `src/core.mjs`.

use crate::when::{at_hour, local, next_midnight, parse_iso, DAY, HOUR, MINUTE};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Plan {
    pub state: String,
    pub deadline: f64,
    pub eta: Option<f64>,
    pub budget_today: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub confidence: Option<String>,
    /// Used percentage points per elapsed quota spending day, weekly only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub daily_rate: Option<f64>,
    /// Signed remaining percentage at the confirmed reset; negative means deficit.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub projected_remaining_at_reset: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Quota {
    pub id: String,
    pub label: String,
    pub used: f64,
    pub remaining: f64,
    pub reset_at: f64,
    pub duration_minutes: Option<i64>,
    pub observed_at: f64,
    /// Nobody said when it resets: `reset_at` is only the latest moment it can be.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reset_unknown: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub membership: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<Plan>,
    #[serde(default,skip_serializing_if = "Option::is_none")]
    pub daily_pace: Option<DailyPace>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DailyPace {
    pub day_start:f64, pub day_end:f64, pub reset_at:f64, pub horizon:f64,
    pub early:bool, pub anchor_at:f64, pub anchor_remaining:f64, pub target_reserve:f64,
}

/// Same stable local-day baseline as JS. No assumed daily consumption.
// Count local calendar spending dates. A reset at local midnight does not
// consume another date. The established final-24-hour allowance stays intact.
pub(crate) fn weekly_day_budget(remaining:f64,anchor_at:f64,deadline:f64)->f64 {
    if deadline-anchor_at<=DAY {return remaining;}
    let dates=(local(deadline-1.).day-local(anchor_at).day+1).max(1);
    remaining/dates as f64
}
fn weekly_day_reserve(remaining:f64,anchor_at:f64,deadline:f64,now:f64)->f64 {
    if deadline-now<=DAY {0.} else {remaining-weekly_day_budget(remaining,anchor_at,deadline)}
}

pub fn daily_pace(w:&Quota, old:Option<&Quota>, history:&[Quota], now:f64,
    scenario:Option<&crate::resets::AnnouncementScenario>, live:bool) -> Option<DailyPace> {
    if w.duration_minutes!=Some(10080)||w.reset_unknown { return None; }
    let day_start=at_hour(local(now).day,0);
    let day_end=next_midnight(now);
    let previous=old.and_then(|w|w.daily_pace.as_ref());
    let same_day=previous.is_some_and(|p|p.day_start==day_start&&p.day_end==day_end);
    let same_cycle=previous.is_some_and(|p|(w.reset_at-p.reset_at).abs()<=120_000.);
    if !live||!w.observed_at.is_finite()||w.observed_at>now||now-w.observed_at>=15.*MINUTE||w.observed_at<day_start||
       !(0.0..=100.0).contains(&w.remaining)||!w.reset_at.is_finite()||w.reset_at<=now {
        return previous.filter(|_|same_day&&same_cycle).cloned();
    }
    let early=scenario.filter(|s|(s.exact||s.estimated)&&!s.superseded&&s.at>now&&s.valid_until>now&&s.at<w.reset_at);
    let horizon=early.map_or(w.reset_at,|s|s.at);
    let correction=old.is_some_and(|p|w.remaining>p.remaining&&w.observed_at>p.observed_at);
    if let Some(p)=previous.filter(|p|same_day&&same_cycle&&!correction&&(0.0..=100.0).contains(&p.target_reserve)&&p.anchor_at>=day_start&&
        p.anchor_at<=w.observed_at&&(p.target_reserve..=100.).contains(&p.anchor_remaining)) {
        // Preserve the real anchor, while migrating old hourly reserves and releasing the last 24h.
        return Some(DailyPace {horizon,early:early.is_some(),target_reserve:weekly_day_reserve(p.anchor_remaining,p.anchor_at,horizon,now),..p.clone()});
    }
    let mut samples:Vec<&Quota>=if correction{vec![]}else{
        history.iter().filter(|x|x.id==w.id&&x.duration_minutes==Some(10080)&&(x.reset_at-w.reset_at).abs()<=120_000.&&
          x.observed_at.is_finite()&&x.observed_at>=day_start&&x.observed_at<w.observed_at&&
          (0.0..=100.0).contains(&x.used)).collect()
    };
    samples.sort_by(|a,b|a.observed_at.total_cmp(&b.observed_at));
    let mut begin=0;
    for i in 1..samples.len(){if samples[i].used<samples[i-1].used{begin=i;}}
    if samples.last().is_some_and(|x|x.used>w.used){begin=samples.len();}
    let observed=samples.get(begin).copied();
    let anchor_at=observed.map_or(w.observed_at,|x|x.observed_at);
    let anchor_remaining=observed.map_or(w.remaining,|x|100.-x.used);
    let target_reserve=weekly_day_reserve(anchor_remaining,anchor_at,horizon,now);
    Some(DailyPace { day_start,day_end,reset_at:w.reset_at,horizon,early:early.is_some(),anchor_at,anchor_remaining,target_reserve })
}

impl Quota {
    pub fn new(id: String, label: &str, used: Option<f64>, reset: Option<f64>, minutes: Option<i64>, at: f64) -> Option<Self> {
        let used = used.filter(|u| (0.0..=100.0).contains(u))?;
        Some(Self {
            id,
            label: label.into(),
            used,
            remaining: 100.0 - used,
            reset_at: reset.filter(|r| *r > 0.0)?,
            duration_minutes: minutes,
            observed_at: at,
            reset_unknown: false,
            group: None,
            membership: None,
            plan: None,
            daily_pace: None,
        })
    }

    /// When the allowance runs out, if that comes before the reset.
    pub fn runs_out_at(&self) -> Option<f64> {
        self.plan.as_ref()?.eta.filter(|eta| *eta < self.reset_at)
    }

    pub fn known_reset(&self) -> Option<f64> {
        (!self.reset_unknown).then_some(self.reset_at)
    }

    pub fn budget(&self) -> Option<f64> {
        self.plan.as_ref()?.budget_today
    }

    pub fn minutes(&self) -> i64 {
        self.duration_minutes.unwrap_or(0)
    }
}

/// Reset credits the account reports. `expiries` is empty when the account does not list them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Banked {
    pub count: i64,
    pub expiries: Vec<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BankPlan {
    pub count: i64,
    pub expires_at: Option<f64>,
    pub advice: String,
    pub planned_at: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Schedule {
    pub at: f64,
    #[serde(default)]
    pub precision: Option<String>,
    #[serde(default, rename = "estimateAt")]
    pub estimate_at: Option<f64>,
    #[serde(default, rename = "estimateThrough", skip_serializing_if = "Option::is_none")]
    pub estimate_through: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allowed: Option<bool>,
    #[serde(default)]
    pub url: String,
    #[serde(default, rename = "checkedAt")]
    pub checked_at: Option<f64>,
    #[serde(default, rename = "scenarioEligible")]
    pub scenario_eligible: bool,
    #[serde(default)]
    pub global: bool,
}

/// Seconds, milliseconds or ISO text, as milliseconds.
pub fn epoch_ms(value: &Value) -> Option<f64> {
    match value {
        Value::Number(n) => n.as_f64().map(|v| if v < 1e12 { v * 1000.0 } else { v }),
        Value::String(s) => parse_iso(s),
        _ => None,
    }
}

fn plan(state: &str, deadline: f64, eta: Option<f64>, budget: Option<f64>) -> Plan {
    Plan { state: state.into(), deadline, eta, budget_today: budget, ..Default::default() }
}

/// Only the account's own balance and reset time decide the budget. Announcements and credits never do.
pub fn forecast(window: &Quota, history: &[Quota], now: f64) -> Plan {
    let (left, deadline) = (window.remaining, window.reset_at);
    if deadline <= now {
        return plan("awaiting-reset", deadline, None, None);
    }
    if window.reset_unknown && left > 0.0 {
        return plan("measuring", deadline, None, None);
    }
    let budget = if window.duration_minutes==Some(10080) {
        (!window.reset_unknown&&deadline.is_finite()&&(0.0..=100.0).contains(&left)&&window.observed_at.is_finite()&&
            window.observed_at>0.&&window.observed_at<=now&&now-window.observed_at<15.*MINUTE&&
            local(window.observed_at).day==local(now).day).then(||weekly_day_budget(left,now,deadline))
    } else { Some((left * ((next_midnight(now) - now) / (deadline - now)).min(1.0)).clamp(0.0, left)) };
    if left == 0.0 {
        return plan("empty", deadline, Some(now),budget);
    }

    if window.duration_minutes == Some(10080) {
        // Actual cycle-total use, never a short recent burst or invented midnight balance.
        // Count the elapsed partial quota day as a spending day; use actual future time.
        let observed = window.observed_at;
        let elapsed = (observed - (deadline - 7.0*DAY))/DAY;
        if !observed.is_finite() || observed > now || now-observed >= 15.0*MINUTE ||
           !elapsed.is_finite() || !(0.0..7.0).contains(&elapsed) ||
           !(0.0..=100.0).contains(&left) || !(0.0..=100.0).contains(&window.used) ||
           (window.used+left-100.0).abs() > 1e-6 {
            return plan("measuring", deadline, None, budget);
        }
        let daily_rate = window.used / elapsed.ceil().max(1.0);
        let projected = left-daily_rate*(deadline-observed)/DAY;
        let eta = (projected<0.0).then(|| observed+left/daily_rate*DAY);
        return Plan {
            daily_rate: Some(daily_rate),
            projected_remaining_at_reset: Some(projected),
            confidence: Some(if elapsed>=1.0 {"medium"} else {"low"}.into()),
            ..plan(if projected<0.0 {"depleting"} else {"lasts-to-reset"}, deadline, eta, budget)
        };
    }
    let observed = now.min(window.observed_at);
    let mut points: Vec<&Quota> = history
        .iter()
        .filter(|x| {
            x.id == window.id
                && (x.reset_at - deadline).abs() <= 120_000.0
                && x.observed_at < observed
                && x.observed_at >= observed - 6.0 * HOUR
        })
        .collect();
    points.sort_by(|a, b| a.observed_at.total_cmp(&b.observed_at));
    // Any drop in use may be a correction or a reset, even when the reset time did not move.
    if let Some(i) = (1..points.len()).rev().find(|&i| points[i - 1].used > points[i].used) {
        points.drain(..i);
    }
    if points.last().is_some_and(|last| last.used > window.used) {
        points.clear();
    }
    points.dedup_by(|later, earlier| {
        if bin(later) != bin(earlier) { return false; }
        *earlier = *later;
        true
    });
    let Some(first) = points.first() else {
        return plan("measuring", deadline, None, budget);
    };

    let span = (observed - first.observed_at) / HOUR;
    let used = window.used - first.used;
    let reliable = points.len() >= 2 && span >= 0.5 && used >= 2.0;
    let rough = points.len() == 1 && span >= 2.0 && used >= 3.0;
    if !reliable && !rough {
        return plan("measuring", deadline, None, budget);
    }
    let eta = observed + left / (used / span) * HOUR;
    Plan { confidence: Some(if reliable { "medium" } else { "low" }.into()), ..plan(if eta < deadline { "depleting" } else { "lasts-to-reset" }, deadline, Some(eta), budget) }
}

/// The quarter hour a reading belongs to.
pub fn bin(q: &Quota) -> i64 {
    (q.observed_at / (15.0 * MINUTE)).floor() as i64
}

/// Nobody redeems a credit asleep, and little is used overnight: wait for morning,
/// or go the evening before if that is too late.
fn waking_time(t: f64, latest: f64, now: f64) -> f64 {
    let at = local(t);
    if at.hour >= 8 {
        return t;
    }
    let morning = at_hour(at.day, 8);
    if morning <= latest { morning } else { now.max(at_hour(at.day - 1, 23)) }
}

/// A reset credit is not quota until the user redeems it and the account confirms a new window.
pub fn bank_plan(weekly: Option<&Quota>, banked: Option<&Banked>, history: &[Quota], now: f64) -> Option<BankPlan> {
    let (weekly, banked) = (weekly?, banked.filter(|b| b.count > 0)?);
    let expiry = banked.expiries.iter().copied().filter(|t| *t > now).min_by(f64::total_cmp);
    let advise = |advice: &str, planned_at| {
        Some(BankPlan { count: banked.count, expires_at: expiry, advice: advice.into(), planned_at })
    };
    let Some(expiry) = expiry else { return advise("expiry-unknown", None) };
    let forecast = forecast(weekly, history, now);
    let last_safe = expiry - (2.0 * HOUR).min((expiry - now) / 2.0);
    if weekly.reset_at <= last_safe && forecast.eta.is_none_or(|eta| eta >= weekly.reset_at) {
        return advise("wait-for-natural-reset", Some(last_safe));
    }
    let target = match forecast.eta {
        Some(eta) if forecast.state == "depleting" => last_safe.min(now.max(eta - 0.5 * HOUR)),
        _ => last_safe,
    };
    advise(if expiry - now < 2.0 * HOUR { "review-now" } else { "manual-review-before-expiry" }, Some(waking_time(target, last_safe, now)))
}

/// History the forecasts can still use: half a day of readings, one per quarter hour.
pub fn prune_history(mut rows: Vec<Quota>, now: f64) -> Vec<Quota> {
    rows.retain_mut(|x| {
        x.plan = None;
        x.daily_pace = None;
        x.membership = None;
        x.observed_at > now - DAY / 2.0
    });
    rows.sort_by(|a, b| a.id.cmp(&b.id).then(a.observed_at.total_cmp(&b.observed_at)));
    // Keep both sides of a correction, even within one quarter hour.
    let mut after_drop = false;
    rows.dedup_by(|later, earlier| {
        let same = earlier.id == later.id && (earlier.reset_at - later.reset_at).abs() <= 120_000.0;
        let drop = same && earlier.used > later.used;
        let replace = same && !drop && !after_drop && bin(earlier) == bin(later);
        after_drop = drop;
        if replace { std::mem::swap(earlier, later); }
        replace
    });
    rows
}
