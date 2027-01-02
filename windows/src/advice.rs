//! Quota-only advice; rules match src/advice.mjs, never imply model equivalence.
use crate::{plan::Quota, resets::{Event,Provider}, when::MINUTE};

pub fn fresh(w: &Quota, now: f64) -> bool {
    w.observed_at.is_finite() && w.observed_at <= now && now-w.observed_at < 15.0*MINUTE &&
    w.reset_at.is_finite() && w.reset_at > now && (0.0..=100.0).contains(&w.remaining)
}

pub fn depleting(w: &Quota, now: f64, trusted_only: bool) -> bool {
    !w.reset_unknown && w.plan.as_ref().is_some_and(|p|
        p.state == "depleting" && (!trusted_only || p.confidence.as_deref() == Some("medium")) &&
        (w.minutes()!=10080 || p.daily_rate.is_some_and(|v|(0.0..=100.0).contains(&v)) &&
            p.projected_remaining_at_reset.is_some_and(|v|(-700.0..0.0).contains(&v))) &&
        p.deadline == w.reset_at && p.eta.is_some_and(|eta| eta > w.observed_at && (!trusted_only || eta > now) && eta < w.reset_at))
}

pub fn risk(w: &Quota, now: f64) -> u8 {
    if !fresh(w,now) { 0 } else if w.remaining == 0.0 { 3 } else if w.remaining <= 15.0 { 2 }
    else if depleting(w,now,true) { 1 } else { 0 }
}

pub fn planning_risk(p: &Provider, w: &Quota, now: f64) -> u8 {
    let r = risk(w,now);
    if r==1 && p.id=="codex" && w.minutes()==10080 && p.announcement_scenario.as_ref().is_some_and(|s|
        s.exact && s.global && !s.superseded && s.at>now && s.valid_until>now &&
        w.plan.as_ref().and_then(|p|p.eta).is_some_and(|eta|eta>=s.at)) { 0 } else { r }
}

pub fn suggestion<'a>(current: &Provider, providers: &'a [Provider], omit: &str, now: f64) -> Option<&'a str> {
    if current.status != "live" || !current.windows.iter().any(|w| !w.reset_unknown && planning_risk(current,w,now)>0) { return None; }
    let score=|p: &Provider| p.windows.iter().map(|w| w.remaining).fold(100.0,f64::min);
    providers.iter().filter(|p|
        p.id != current.id && p.id != omit && p.status=="live" && !p.windows.is_empty() &&
        (!matches!(p.id.as_str(), "antigravity" | "gemini") || [300,10080].into_iter().all(|n|p.windows.iter().any(|w|w.duration_minutes==Some(n)))) &&
        p.windows.iter().all(|w| fresh(w,now) && !w.reset_unknown && w.remaining >= 40.0 && !depleting(w,now,false)))
        .max_by(|a,b| score(a).total_cmp(&score(b)).then_with(|| b.id.cmp(&a.id)))
        .map(|p| p.id.as_str())
}

pub fn major_notice(e: &Event)->bool {
    if e.kind=="schedule-missed"&&e.schedule_precision.as_deref()!=Some("exact")|| e.kind=="schedule-cancelled"&&e.schedule_precision.as_deref().is_none_or(|p|p=="unknown"){return false;}
    match e.kind.as_str() {
        "natural"|"early"|"announced"|"card"|"card-likely" =>
            e.to.unwrap_or(0.0)>=95.0 || e.to.unwrap_or(0.0)-e.from.unwrap_or(0.0)>=20.0,
        "low"|"empty"|"depleting"|"card-expiring"|"card-added"|"card-announced"|
        "announcement"|"scheduled"|"schedule-missed"|"schedule-cancelled" => true,
        _=>false,
    }
}

// Revalidate the exact quota window and cycle; rebuild the capsule from today's actual data.
pub fn current_notice(e: &Event, providers: &[Provider], now: f64) -> Option<Event> {
    if !(now-6.0*60.0*MINUTE < e.at && e.at <= now) || !major_notice(e) { return None; }
    let p = providers.iter().find(|p| p.id==e.provider && p.status=="live");
    match e.kind.as_str() {
        "low" | "empty" | "depleting" => {
            let id = e.window_id.as_deref()?;
            let cycle = e.window_reset_at.filter(|t| *t > now)?;
            let p = p?;
            let w = p.windows.iter().find(|w| w.id==id && w.duration_minutes==e.duration_minutes &&
                fresh(w,now) && (w.reset_at-cycle).abs() <= 2.0*MINUTE)?;
            let trusted = depleting(w,now,true);
            let still = match e.kind.as_str() {
                "low" => w.remaining>0.0 && w.remaining<=15.0,
                "empty" => w.remaining==0.0,
                _ => trusted && w.remaining>15.0 && planning_risk(p,w,now)==1,
            };
            still.then(|| Event { left:Some(w.remaining), reset_at:w.known_reset(),
                runs_out_at:if trusted {w.runs_out_at()} else {None}, ..e.clone() })
        },
        "scheduled" if e.provider=="codex" => p.filter(|p|e.reset_at.is_some_and(|t|t>now&&p.scheduled_reset==Some(t)) && !p.announcement_scenario.as_ref().is_some_and(|s|s.superseded||s.estimated&&s.at<=now)).map(|_|e.clone()),
        "card-expiring" => p.filter(|p| p.windows.iter().any(|w| fresh(w,now)) &&
            p.bank_plan.as_ref().is_some_and(|b| b.count>0 && b.expires_at==e.expires_at &&
                b.expires_at.is_some_and(|t| t>now))).map(|_|e.clone()),
        _ => Some(e.clone()),
    }
}

pub fn quiet(hour: u32, muted: bool) -> bool { muted || !(8..23).contains(&hour) }

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::{Quota,Plan};
    const NOW:f64=1_798_122_000_000.0;
    fn window(left:f64)->Quota { Quota::new("w".into(),"7d",Some(100.0-left),Some(NOW+3600000.0),Some(10080),NOW).unwrap() }
    fn provider(id:&str, vals:&[f64])->Provider { Provider {id:id.into(), status:"live".into(),windows:vals.iter().copied().map(window).collect(),..Default::default()} }
    #[test]
    fn alternatives_use_only_all_fresh_visible_windows_and_minimum() {
        let source=provider("codex",&[15.0]);
        let mut other=[provider("claude",&[90.0,40.0]),provider("antigravity",&[80.0,50.0]),provider("gemini",&[100.0,39.0])];
        other[1].windows[0].duration_minutes=Some(300);
        for w in &mut other[1].windows {w.group=Some("Gemini Models".into());}
        assert_eq!(suggestion(&source,&other,"",NOW),Some("antigravity"));
        assert_eq!(suggestion(&source,&other,"antigravity",NOW),Some("claude"));
        let mut incomplete=other.clone();
        incomplete[1].windows.pop();
        assert_eq!(suggestion(&source,&incomplete,"",NOW),Some("claude"));
        other[1].windows[1].observed_at-=15.0*MINUTE;
        other[0].windows[0].reset_unknown=true;
        assert_eq!(suggestion(&source,&other,"",NOW),None);
    }
    #[test]
    fn gemini_recommendation_requires_both_healthy_cycles() {
        let source=provider("codex",&[15.0]);
        let only_weekly=provider("gemini",&[70.0]);
        assert_eq!(suggestion(&source,&[only_weekly],"",NOW),None);
        let mut only_short=provider("gemini",&[70.0]);
        only_short.windows[0].duration_minutes=Some(300);
        assert_eq!(suggestion(&source,&[only_short],"",NOW),None);
        let duplicate_weekly=provider("gemini",&[80.0,70.0]);
        assert_eq!(suggestion(&source,&[duplicate_weekly],"",NOW),None);
        let mut complete=provider("gemini",&[70.0,40.0]);
        complete.windows[0].duration_minutes=Some(300);
        assert_eq!(suggestion(&source,&[complete.clone()],"",NOW),Some("gemini"));
        assert_eq!(suggestion(&source,&[complete],"gemini",NOW),None);
    }
    #[test]
    fn trusted_predictions_require_current_cycle_and_are_not_cost() {
        let mut w=window(65.0);
        w.plan=Some(Plan { state:"depleting".into(),deadline:w.reset_at,eta:Some(NOW+1800000.0),confidence:Some("low".into()),budget_today:None,daily_rate:Some(30.),projected_remaining_at_reset:Some(-10.) });
        assert_eq!(risk(&w,NOW),0);
        w.plan.as_mut().unwrap().confidence=Some("medium".into());
        assert_eq!(risk(&w,NOW),1);
        w.plan.as_mut().unwrap().deadline+=120000.0;
        assert_eq!(risk(&w,NOW),0);
        assert_eq!(risk(&window(0.0),NOW),3);
    }
    #[test]
    fn pending_warning_is_revalidated_when_displayed() {
        let cycle=NOW+60.0*MINUTE;
        let event=Event {kind:"low".into(), provider:"codex".into(), at:NOW, duration_minutes:Some(10080),
            window_id:Some("w".into()), window_reset_at:Some(cycle), left:Some(15.0), ..Default::default()};
        let latest=provider("codex",&[14.0]);
        let got=current_notice(&event,&[latest.clone()],NOW).unwrap();
        assert_eq!(got.left,Some(14.0));
        assert_eq!(event.left,Some(15.0)); // stored event is immutable
        assert!(current_notice(&event,&[provider("codex",&[100.0])],NOW).is_none());
        assert!(current_notice(&event,&[latest.clone()],NOW+15.0*MINUTE).is_none());

        let mut other=latest.clone();
        other.windows[0].id="other-pool".into(); // same 7d duration may belong to another pool
        assert!(current_notice(&event,&[other],NOW).is_none());
        let mut next=latest.clone();
        next.windows[0].reset_at+=6.0*60.0*MINUTE; // new cycle or material correction
        assert!(current_notice(&event,&[next],NOW).is_none());
        let mut rounded=latest.clone();
        rounded.windows[0].reset_at+=MINUTE;
        assert_eq!(current_notice(&event,&[rounded],NOW).unwrap().reset_at,Some(cycle+MINUTE));

        let old:Event=serde_json::from_str(r#"{"kind":"low","provider":"codex","at":1798122000000,"durationMinutes":10080,"left":15}"#).unwrap();
        assert!(current_notice(&old,&[latest],NOW).is_none()); // backward compatible decode, no unsafe replay

        let e=Event {kind:"early".into(),from:Some(60.0),to:Some(70.0),..Default::default()};
        assert!(!major_notice(&e));
        assert!(major_notice(&Event {to:Some(95.0),..e}));
    }
    #[test]
    fn quiet_is_local_and_does_not_change_quotas() {
        for (hour, expected) in [(7,true),(8,false),(22,false),(23,true),(0,true)] {
            assert_eq!(quiet(hour,false),expected);
            assert!(quiet(hour,true));
        }
    }
}
