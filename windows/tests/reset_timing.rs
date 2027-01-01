use quotaglass::{plan::{Quota,forecast,daily_pace,Banked},resets::{parse_announcement,announcement_scenario,announcement_observation,observe_cards,keep_announcement,Provider,Feed},when::parse_iso,view::{announcement_clock,planning_caption}};
use serde_json::{json,Value};
fn t(s:&str)->f64{parse_iso(s).unwrap()}
fn cases()->Vec<Value>{serde_json::from_str(include_str!("../../tests/reset-timing-cases.json")).unwrap()}
#[test]
fn same_public_precision_cases_as_js(){
 for c in cases(){
  let n=t(c["now"].as_str().unwrap());
  let s=parse_announcement("codex",&c["body"],None,n).scheduled.flatten();
  if c["absent"]==true {assert!(s.is_none(),"{}",c["name"]);continue;}
  let s=s.unwrap();assert_eq!(s.precision.as_deref(),c["precision"].as_str(),"{}",c["name"]);
  assert_eq!(s.estimate_at,c["estimate"].as_str().map(t),"{}",c["name"]);
  assert_eq!(s.scenario_eligible,c["scenario"].as_bool().unwrap(),"{}",c["name"]);
 }
}
#[test]
fn actual_estimate_relaxes_conditional_budget_not_account_quota(){
 let c=&cases()[0];let now=t(c["now"].as_str().unwrap());let reset=t("2027-01-05T00:10:45Z");
 let s=parse_announcement("codex",&c["body"],None,now).scheduled.flatten().unwrap();
 let mut w=Quota::new("codex:10080".into(),"7d",Some(4.),Some(reset),Some(10080),now).unwrap();w.plan=Some(forecast(&w,&[],now));
 let mut p=Provider{id:"codex".into(),name:"Codex".into(),status:"live".into(),windows:vec![w.clone()],scheduled_reset:Some(s.at),scheduled_reset_precision:s.precision.clone(),scheduled_reset_estimate:s.estimate_at,..Default::default()};
 let hint=announcement_scenario(&p,Some(&s),None,now).unwrap();assert!(!hint.exact);assert!(hint.estimated);assert!(hint.valid_until>now);
 let pace=daily_pace(&w,None,&[],now,Some(&hint),true).unwrap();
 assert!(pace.early);assert_eq!(pace.horizon,s.estimate_at.unwrap());assert_eq!(w.reset_at,reset);assert_eq!(w.remaining,96.);
 assert_eq!(pace.target_reserve,0.);assert_eq!(w.budget(),Some(96./((quotaglass::when::local(reset-1.).day-quotaglass::when::local(now).day+1) as f64)));
 p.announcement_scenario=Some(hint);
 assert!(planning_caption(&p,&w,now).starts_with("预计"));assert!(!announcement_clock(s.at,s.precision.as_deref(),s.estimate_at,None,now).contains("时间未定"));
 let legacy:Feed=serde_json::from_value(json!({"scheduled":{"at":s.at,"url":s.url,"checkedAt":now,"scenarioEligible":true,"global":true}})).unwrap();
 assert!(announcement_scenario(&p,legacy.scheduled.as_ref().unwrap().as_ref(),None,now).is_none());
 let retained=keep_announcement(Some(&legacy),now).scheduled.flatten().unwrap();assert_eq!(retained.precision.as_deref(),Some("unknown"));assert!(!retained.scenario_eligible);
 assert_eq!(announcement_clock(s.at,None,None,None,now),"时间未定");
 p.announcement_seen=announcement_observation(Some(&s),None,now);p.banked=Some(Banked{count:0,expiries:vec![]});p.observed_cards=observe_cards(&p,now);
 p.windows[0].remaining=93.;p.windows[0].used=7.;
 let changed=Provider{windows:vec![Quota{remaining:100.,used:0.,reset_at:now+1000.+168.*3600000.,observed_at:now+1000.,..w}],..p.clone()};
 assert!(announcement_scenario(&changed,Some(&s),Some(&p),now+1000.).unwrap().superseded);
}
#[test]
fn estimated_plan_changes_horizon_not_real_day_anchor_or_account_and_expires(){
 use quotaglass::{refresh::State,view::{readings,Line,upcoming_reset},when::HOUR};
 let c=&cases()[0];let now=t(c["now"].as_str().unwrap());let reset=t("2027-01-05T00:10:45Z");
 let s=parse_announcement("codex",&c["body"],None,now).scheduled.flatten().unwrap();
 let mut w=Quota::new("codex:10080".into(),"7d",Some(4.),Some(reset),Some(10080),now).unwrap();
 w.plan=Some(forecast(&w,&[],now));w.daily_pace=daily_pace(&w,None,&[],now,None,true);
 let mut p=Provider{id:"codex".into(),name:"Codex".into(),status:"live".into(),windows:vec![w.clone()],scheduled_reset:Some(s.at),scheduled_reset_precision:s.precision.clone(),scheduled_reset_estimate:s.estimate_at,..Default::default()};
 let sc=announcement_scenario(&p,Some(&s),None,now).unwrap();assert!(sc.estimated);assert!(!sc.global);
 p.announcement_seen=announcement_observation(Some(&s),None,now);p.banked=Some(Banked{count:0,expiries:vec![]});p.observed_cards=observe_cards(&p,now);
 p.announcement_scenario=Some(sc.clone());p.windows[0].daily_pace=daily_pace(&w,Some(&w),&[],now,Some(&sc),true);
 let first=readings(Some(&State{providers:vec![p.clone()],..Default::default()}),now).into_iter().find(|r|r.id=="codex").unwrap();
 assert_eq!(upcoming_reset(&p,now).unwrap().at,sc.at);
 let mut no_budget=p.windows[0].clone();no_budget.plan=None;
 assert!(planning_caption(&p,&no_budget,now).starts_with("预计"));
 assert!(first.notes.iter().any(|l|matches!(l,Line::Pair(a,b) if a=="若重置，今天可用"&&b=="96%")));
 assert!(first.notes.iter().any(|l|matches!(l,Line::Pair(a,_) if a=="常规重置")));
 assert!(first.windows.iter().any(|l|matches!(l,Line::Window{text,..} if text[2].starts_with("预计"))));
 let after=now+60000.;let mut lower=w.clone();lower.observed_at=after;lower.remaining=88.;lower.used=12.;
 let conditional=daily_pace(&lower,Some(&p.windows[0]),&[],after,Some(&sc),true).unwrap();
 assert_eq!(conditional.anchor_remaining,96.);assert_eq!(conditional.target_reserve,0.);
 lower.daily_pace=Some(conditional);
 let normal=daily_pace(&lower,Some(&lower),&[],after,None,true).unwrap();
 assert_eq!(normal.anchor_at,now);assert_eq!(normal.target_reserve,w.daily_pace.as_ref().unwrap().target_reserve);
 let overdue=sc.at+1000.;lower.observed_at=overdue;
 let late=parse_announcement("codex",&c["body"],None,overdue).scheduled.flatten().unwrap();
 let mut changed=p.clone();changed.windows=vec![lower.clone()];
 let late_hint=announcement_scenario(&changed,Some(&late),Some(&p),overdue).unwrap();
 assert_eq!(late_hint.valid_until,0.);assert_eq!(daily_pace(&lower,Some(&p.windows[0]),&[],overdue,Some(&late_hint),true).unwrap().horizon,reset);
 changed.announcement_scenario=Some(late_hint);
 changed.windows[0].daily_pace=daily_pace(&lower,Some(&p.windows[0]),&[],overdue,None,true);
 let status=readings(Some(&State{providers:vec![changed.clone()],..Default::default()}),overdue).into_iter().find(|r|r.id=="codex").unwrap();
 assert!(status.notes.iter().any(|x|matches!(x,Line::Pair(a,_)if a=="常规重置")));
 assert!(!status.notes.iter().any(|x|matches!(x,Line::Pair(a,_)if a=="若重置，今天可用"||a=="预计重置")));
 assert!(status.notes.iter().any(|x|matches!(x,Line::Pair(a,_)if a=="公开重置预告")));
 changed.windows[0].reset_at=sc.at+7.*24.*HOUR;changed.windows[0].remaining=100.;changed.windows[0].used=0.;
 let near=Provider{windows:vec![Quota{observed_at:overdue-2000.,..p.windows[0].clone()}],..p.clone()};
 let mut near=near;near.windows[0].remaining=93.;near.windows[0].used=7.;near.observed_cards=observe_cards(&near,overdue);
 let arrived=announcement_scenario(&changed,Some(&late),Some(&near),overdue).unwrap();assert!(arrived.superseded);
 changed.announcement_scenario=Some(arrived);
 use quotaglass::resets::{detect_events,Feeds};
 let feeds=Feeds::from([("codex".into(),Feed{scheduled:Some(Some(s.clone())),..Default::default()})]);
 let (baseline,events)=detect_events(&[p.clone()],Some(&feeds),None,&[],now);
 let (landed,events)=detect_events(&[changed.clone()],Some(&feeds),Some(&baseline),&events,overdue);
 assert!(landed["codex"].scheduled.is_none());
 let removed=Feeds::from([("codex".into(),Feed{scheduled:Some(None),..Default::default()})]);
 let mut clean=changed.clone();clean.announcement_scenario=None;
 let (_,events)=detect_events(&[clean],Some(&removed),Some(&landed),&events,overdue+1000.);
 assert!(!events.iter().any(|e|["schedule-cancelled","scheduled","schedule-missed"].contains(&e.kind.as_str())));
 let lost=quotaglass::plan::Schedule{estimate_at:None,scenario_eligible:false,..late};
 assert!(announcement_scenario(&changed,Some(&lost),Some(&changed),overdue+1000.).unwrap().superseded);
}

#[test]
fn estimate_range_uses_local_clock_until_its_end() {
 use quotaglass::when::{at_hour,local,HOUR};
 let today=local(t("2026-12-29T12:00:00Z")).day;
 let start=at_hour(today+1,8);
 let end=at_hour(today+1,13)+0.5*HOUR;
 let label=|now|announcement_clock(at_hour(today+1,16),Some("by"),Some(start),Some(end),now);
 assert_eq!(label(at_hour(today,12)),"明天 8:00–13:30（推算）");
 assert_eq!(label(start+HOUR),"今天 8:00–13:30（推算）");
 assert_eq!(announcement_clock(at_hour(today+1,16),Some("by"),None,None,start),"最晚今天 16:00");
}
