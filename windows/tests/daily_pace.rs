use quotaglass::{plan::{daily_pace,forecast,Quota},resets::AnnouncementScenario,sources::provider,view::planning_caption,when::{at_hour,local,HOUR,parse_iso}};
fn sample()->(f64,f64,f64){let day=local(parse_iso("2026-12-27T12:00:00Z").unwrap()).day;(at_hour(day,12),at_hour(day,0),at_hour(day+1,0)+72.*HOUR)}
fn w(left:f64,t:f64,reset:f64)->Quota{
 let mut q=Quota::new("weekly".into(),"7d",Some(100.-left),Some(reset),Some(10080),t).unwrap();
 q.plan=Some(forecast(&q,&[],t));q
}
#[test] fn target_stays_fixed_with_same_day_and_cycle() {
 let (now,start,reset)=sample();
 let mut old=w(60.,now,reset);
 let initial=daily_pace(&old,None,&[],now,None,true).unwrap();
 assert_eq!(initial.anchor_at,now);
 assert_eq!(initial.day_start,start);
 assert!((initial.target_reserve-45.).abs()<1e-7);
 old.daily_pace=Some(initial.clone());
 let mut lower=w(42.,now+2.*HOUR,reset);
 let pace=daily_pace(&lower,Some(&old),&[],now+2.*HOUR,None,true).unwrap();
 assert_eq!(pace,initial);
 lower.daily_pace=Some(pace);
 let p=provider("codex","live",vec![lower]);
 assert!(planning_caption(&p,&p.windows[0],now+2.*HOUR).contains("超"));
}
#[test] fn equal_decimal_readings_keep_the_day_anchor() {
 let (now,_,reset)=sample();
 for n in 1..=1000 {
  let used=n as f64/10.;
  let current=Quota::new("weekly".into(),"7d",Some(used),Some(reset),Some(10080),now).unwrap();
  let first=Quota{observed_at:now-HOUR,..current.clone()};
  let pace=daily_pace(&current,None,&[first],now,None,true).unwrap();
  assert_eq!(pace.anchor_at,now-HOUR);
 }
}
#[test] fn history_observation_and_correction() {
 let (now,start,reset)=sample();
 let first=w(64.,start+HOUR,reset);
 let old=w(60.,now,reset);
 let baseline=daily_pace(&old,None,&[w(80.,start-1000.,reset),first.clone()],now,None,true).unwrap();
 assert_eq!(baseline.anchor_at,first.observed_at);
 let corrected=daily_pace(&old,None,&[w(69.,start+HOUR,reset),w(40.,now-2.*HOUR,reset),w(74.,now-HOUR,reset)],now,None,true).unwrap();
 assert_eq!(corrected.anchor_remaining,74.);
}
#[test] fn scenario_zero_then_preserve_actual_day_anchor_on_expiry() {
 let (now,_,reset)=sample();
 let mut old=w(60.,now,reset);
 old.daily_pace=daily_pace(&old,None,&[],now,None,true);
 let s=AnnouncementScenario{retired_reset_at:None,estimated:false,exact:true,at:at_hour(local(now).day+1,8),url:"test".into(),global:false,superseded:false,valid_until:now+HOUR};
 let mut later=w(58.,now+1000.,reset);
 later.daily_pace=daily_pace(&later,Some(&old),&[],now+1000.,Some(&s),true);
 assert_eq!(later.daily_pace.as_ref().unwrap().target_reserve,0.);
 assert!(later.daily_pace.as_ref().unwrap().early);
 let next=w(12.,now+2.*HOUR,reset);
 let missed=daily_pace(&next,Some(&later),&[old],now+2.*HOUR,Some(&s),true).unwrap();
 assert_eq!(missed.anchor_remaining,60.);
 assert!(!missed.early);
 assert!(missed.target_reserve>0.);
}
#[test] fn unknown_short_stale_and_next_day() {
 let (now,_,reset)=sample();
 let mut old=w(60.,now,reset);
 old.daily_pace=daily_pace(&old,None,&[],now,None,true);
 let mut short=old.clone();short.duration_minutes=Some(300);
 assert!(daily_pace(&short,None,&[],now,None,true).is_none());
 let mut unknown=old.clone();unknown.reset_unknown=true;
 assert!(daily_pace(&unknown,None,&[],now,None,true).is_none());
 assert!(daily_pace(&w(60.,now-900000.,reset),None,&[],now,None,true).is_none());
 let next=at_hour(local(now).day+1,0)+1000.;
 let later=daily_pace(&w(50.,next,reset),Some(&old),&[],next,None,true).unwrap();
 assert_eq!(later.anchor_remaining,50.);
 assert_eq!(later.day_start,next-1000.);
}

#[test] fn beijing_screenshot_and_old_cache_migrate_without_forgetting_use() {
 let at=parse_iso("2026-12-28T15:25:00+08:00").unwrap();
 let reset=parse_iso("2027-01-04T08:48:00+08:00").unwrap();
 let mut a=w(99.,at,reset);
 let mut p=daily_pace(&a,None,&[],at,None,true).unwrap();
 assert_eq!((a.remaining-p.target_reserve).round(),14.);
 assert_eq!(a.budget(),Some(99./7.));
 let earlier=w(99.,at-HOUR,reset);
 assert_eq!(daily_pace(&earlier,None,&[],at-HOUR,None,true).unwrap().target_reserve,p.target_reserve);
 let correct_reserve=p.target_reserve;
 p.target_reserve=93.;
 a.daily_pace=Some(p);
 let mut later=w(95.,at+HOUR,reset);
 let migrated=daily_pace(&later,Some(&a),&[],at+HOUR,None,true).unwrap();
 assert_eq!(migrated.anchor_at,at);
 assert_eq!(migrated.anchor_remaining,99.);
 assert_eq!(migrated.target_reserve,correct_reserve);
 assert!((later.remaining-migrated.target_reserve-(99./7.-4.)).abs()<1e-9);
 later.daily_pace=Some(migrated);
 let pr=provider("codex","live",vec![later]);
 assert_eq!(planning_caption(&pr,&pr.windows[0],at+HOUR), "今日可用 10%");
}
#[test] fn final_24_hours_releases_the_fixed_daily_reserve() {
 let (_,start,_)=sample();
 let anchor=start+6.*HOUR;
 let expiration=at_hour(local(anchor).day+1,12);
 let mut earlier=w(90.,anchor,expiration);
 let p=daily_pace(&earlier,None,&[],anchor,None,true).unwrap();
 assert_eq!(p.target_reserve,45.);
 earlier.daily_pace=Some(p);
 let current=w(80.,expiration-24.*HOUR,expiration);
 let released=daily_pace(&current,Some(&earlier),&[],current.observed_at,None,true).unwrap();
 assert_eq!(released.anchor_at,anchor);
 assert_eq!(released.target_reserve,0.);
 assert_eq!(current.budget(),Some(80.));
 // All of it may go today, so the row gives the reset instead of repeating the balance.
 let now=current.observed_at;
 let p=provider("codex","live",vec![Quota{daily_pace:Some(released),..current.clone()}]);
 assert!(!planning_caption(&p,&p.windows[0],now).contains("今日"));
 assert_eq!(forecast(&w(80.,current.observed_at,current.observed_at),&[],current.observed_at).budget_today,None);
}
#[test] fn conditional_horizon_uses_day_slots_then_releases_without_adding_balance() {
 let (_,start,_)=sample();
 let at=start+8.*HOUR;
 let mut a=w(84.,at,at+7.*24.*HOUR);
 let mut s=AnnouncementScenario{retired_reset_at:None,estimated:false,exact:true,at:at+30.*HOUR,url:"test".into(),global:true,superseded:false,valid_until:at+15.*60000.};
 assert_eq!(a.budget(),Some(12.));
 let p=daily_pace(&a,None,&[],at,Some(&s),true).unwrap();
 assert_eq!(p.target_reserve,42.);
 assert_eq!(p.horizon,s.at);
 assert_eq!(p.reset_at,a.reset_at);
 a.daily_pace=Some(p);
 let current=w(78.,at+6.*HOUR,a.reset_at);
 s.valid_until=current.observed_at+15.*60000.;
 let released=daily_pace(&current,Some(&a),&[],current.observed_at,Some(&s),true).unwrap();
 assert_eq!(released.target_reserve,0.);
 assert_eq!(released.anchor_remaining,84.);
 assert_eq!(current.budget(),Some(78./7.));
}
#[test] fn nighttime_whole_day_share_while_short_window_is_unchanged() {
 let (_,start,_)=sample();
 let at=at_hour(local(start).day+1,0)-HOUR;
 let a=w(99.,at,at+168.*HOUR);
 assert_eq!(a.budget(),Some(99./7.));
 let short=Quota::new("short".into(),"5h",Some(1.),Some(at+5.*HOUR),Some(300),at).unwrap();
 assert_eq!(forecast(&short,&[],at).budget_today,Some(99./5.));
}
