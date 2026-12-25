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
    pub plan: Option<Plan>,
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
            plan: None,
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
    pub url: String,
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
    Plan { state: state.into(), deadline, eta, budget_today: budget }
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
    let budget = (left * ((next_midnight(now) - now) / (deadline - now)).min(1.0)).clamp(0.0, left);
    if left == 0.0 {
        return plan("empty", deadline, Some(now), Some(0.0));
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
    let Some(first) = keep_last_per_bin(&mut points).then(|| points[0]) else {
        return plan("measuring", deadline, None, Some(budget));
    };

    let span = (observed - first.observed_at) / HOUR;
    let used = window.used - first.used;
    let reliable = points.len() >= 2 && span >= 0.5 && used >= 2.0;
    let rough = points.len() == 1 && span >= 2.0 && used >= 3.0;
    if !reliable && !rough {
        return plan("measuring", deadline, None, Some(budget));
    }
    let eta = observed + left / (used / span) * HOUR;
    plan(if eta < deadline { "depleting" } else { "lasts-to-reset" }, deadline, Some(eta), Some(budget))
}

/// The quarter hour a reading belongs to.
pub fn bin(q: &Quota) -> i64 {
    (q.observed_at / (15.0 * MINUTE)).floor() as i64
}

/// Keep the last reading of each quarter hour; false when nothing is left.
fn keep_last_per_bin(points: &mut Vec<&Quota>) -> bool {
    let mut out: Vec<&Quota> = Vec::with_capacity(points.len());
    for p in points.drain(..) {
        match out.last_mut() {
            Some(last) if bin(last) == bin(p) => *last = p,
            _ => out.push(p),
        }
    }
    *points = out;
    !points.is_empty()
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
pub fn prune_history(history: Vec<Quota>, now: f64) -> Vec<Quota> {
    let mut rows: Vec<Quota> = history.into_iter().filter(|x| x.observed_at > now - DAY / 2.0).collect();
    rows.sort_by(|a, b| a.id.cmp(&b.id).then(a.observed_at.total_cmp(&b.observed_at)));
    let mut out: Vec<Quota> = Vec::with_capacity(rows.len());
    for mut row in rows {
        row.plan = None;
        let same = |x: &Quota| x.id == row.id && (x.reset_at - row.reset_at).abs() <= 120_000.0;
        // Never thin away a drop in use: that is where a forecast starts over.
        let replaces = match out.as_slice() {
            [.., before, last] if same(before) && before.used > last.used => false,
            [.., last] => same(last) && bin(last) == bin(&row) && last.used <= row.used,
            [] => false,
        };
        if replaces {
            out.pop();
        }
        out.push(row);
    }
    out
}
