use quotaglass::{plan::{forecast,Quota},advice::{risk,depleting},view::{planning_caption,weekly_projection,budget_percent},sources::provider,when::{HOUR,DAY}};
const NOW:f64=1_798_444_800_000.;
fn w(used:f64,elapsed:f64)->Quota{
 Quota::new("weekly".into(),"7d",Some(used),Some(NOW+7.*DAY-elapsed),Some(10080),NOW).unwrap()
}
fn near(x:f64,y:f64){assert!((x-y).abs()<1e-8,"{x} != {y}")}
#[test]fn real_98_percent_case_projects_85_percent_at_reset(){
 let mut q=w(2.,8.*HOUR);let mut first=q.clone();first.used=0.;first.observed_at-=1.5*HOUR;
 let mut next=first.clone();next.used=1.;next.observed_at+=0.75*HOUR;
 let p=forecast(&q,&[first,next],NOW);
 assert_eq!(p.state,"lasts-to-reset");assert_eq!(p.eta,None);near(p.daily_rate.unwrap(),2.);
 near(p.projected_remaining_at_reset.unwrap(),98.-2.*160./24.);
 assert_eq!(p,forecast(&q,&[],NOW));q.plan=Some(p);assert_eq!(risk(&q,NOW),0);
 let provider=provider("codex","live",vec![q.clone()]);
 assert_eq!(planning_caption(&provider,&q,NOW),format!("今日建议 {}",budget_percent(q.budget().unwrap())));
 assert_eq!(weekly_projection(&provider,&q,NOW+15.*60_000.),None);
}
#[test]fn shortage_and_correction(){
 let mut q=w(60.,2.5*DAY);let p=forecast(&q,&[],NOW);
 near(p.daily_rate.unwrap(),20.);near(p.projected_remaining_at_reset.unwrap(),-50.);
 assert_eq!(p.state,"depleting");assert_eq!(p.eta,Some(NOW+2.*DAY));q.plan=Some(p);
 assert_eq!(risk(&q,NOW),1);let provider=provider("codex","live",vec![q.clone()]);
 assert_eq!(planning_caption(&provider,&q,NOW),"可能不够用");
 let corrected=w(12.,2.5*DAY);let p=forecast(&corrected,&[q],NOW);
 near(p.daily_rate.unwrap(),4.);near(p.projected_remaining_at_reset.unwrap(),70.);assert_eq!(p.eta,None);
}
#[test]fn boundaries_stale_unknown_and_old_plan(){
 for (elapsed,rate) in [(HOUR/10.,2.),(DAY,2.),(DAY+1.,1.)]{near(forecast(&w(2.,elapsed),&[],NOW).daily_rate.unwrap(),rate);}
 let zero=forecast(&w(0.,0.),&[],NOW);assert_eq!(zero.eta,None);assert_eq!(zero.projected_remaining_at_reset,Some(100.));
 assert_eq!(forecast(&w(100.,HOUR),&[],NOW).state,"empty");
 let mut stale=w(2.,8.*HOUR);stale.observed_at-=15.*60_000.;
 let mut future=w(2.,8.*HOUR);future.observed_at+=1.;
 let mut unknown=w(2.,8.*HOUR);unknown.reset_unknown=true;
 let mut invalid=w(2.,8.*HOUR);invalid.used=3.;
 for q in [stale,future,unknown,w(2.,-HOUR),invalid]{let p=forecast(&q,&[],NOW);assert_eq!(p.projected_remaining_at_reset,None);assert_eq!(p.eta,None);}
 let mut old=w(2.,8.*HOUR);let mut p=forecast(&old,&[],NOW);
 p.state="depleting".into();p.confidence=Some("medium".into());p.eta=Some(NOW+3.*DAY);p.projected_remaining_at_reset=None;
 old.plan=Some(p);assert!(!depleting(&old,NOW,true));assert_eq!(risk(&old,NOW),0);
 let mut tentative=w(40.,8.*HOUR);tentative.plan=Some(forecast(&tentative,&[],NOW));assert_eq!(risk(&tentative,NOW),0);
}
#[test]fn short_window_algorithm_unchanged(){
 let mut q=w(62.,8.*HOUR);q.duration_minutes=Some(300);q.reset_at=NOW+3.*HOUR;
 let history=[(4.,38.),(2.,50.),(1.,56.)].map(|(h,used)|{let mut q=q.clone();q.used=used;q.remaining=100.-used;q.observed_at-=h*HOUR;q});
 let p=forecast(&q,&history,NOW);assert_eq!(p.state,"lasts-to-reset");near(p.eta.unwrap(),NOW+38./6.*HOUR);assert_eq!(p.daily_rate,None);
}
