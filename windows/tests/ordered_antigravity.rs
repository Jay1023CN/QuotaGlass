use quotaglass::refresh::{self,State};
use quotaglass::sources::read_json;
use quotaglass::when::{now,HOUR,MINUTE};
use serde_json::{json,Value};
use std::{fs,path::Path};
const WEEK:&str="antigravity:Gemini Models:7d";
const SHORT:&str="antigravity:Gemini Models:5h";
fn put(home:&Path,name:&str,value:Value) {fs::write(home.join(name),serde_json::to_vec(&value).unwrap()).unwrap();}
#[test]
fn real_refresh_with_two_sources_and_carried_weekly_times() {
    // One standalone test process, all ordinary source folders redirected.
    let home=std::env::temp_dir().join(format!("qg-ordered-test-{}-{}",std::process::id(),now() as u64));
    let data=home.join("data");
    fs::create_dir_all(home.join(".usage")).unwrap();
    fs::create_dir_all(&data).unwrap();
    struct Clean(std::path::PathBuf);impl Drop for Clean {fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
    let _cleanup=Clean(home.clone());
    for name in ["HOME","USERPROFILE","APPDATA","LOCALAPPDATA","CLAUDE_CONFIG_DIR"] {std::env::set_var(name,&home);}
    std::env::set_var("QUOTAGLASS_DATA_DIR",&data);
    std::env::set_var("CODEX_HOME",home.join("codex"));
    std::env::set_var("QUOTAGLASS_DISABLE_RESET_FEED","1");
    std::env::set_var("QUOTAGLASS_DISABLE_CODEX_RPC","1");
    let t=now();let week_end=t+36.*HOUR;let short_end=t+HOUR;
    let snapshot=|at,observed,remaining:f64,deadline,group:&str|json!({"schema_version":1,"generated_at":at,"agents":{"antigravity":{"available":true,"updated_at":at,"groups":[{"name":group,"five_hour":{"used_percent":20,"resets_at":short_end,"updated_at":at},"seven_day":{"used_percent":100.-remaining,"resets_at":deadline,"updated_at":observed}}]}}});
    let cache=|at,observed,remaining|json!({"fetched_at":at,"groups":[{"name":"Gemini Models","five_hour":{"remaining_percent":80,"resets_at":short_end},"weekly":{"remaining_percent":remaining,"resets_at":week_end},"weekly_fetched_at":observed}]});
    let run=||{refresh::run(|_,_|panic!("network must stay disabled"),false).unwrap();read_json::<State>(&data.join("state.json")).unwrap()};
    let left=|s:&State,id:&str|s.providers.iter().find(|p|p.id=="antigravity").unwrap().windows.iter().find(|w|w.id==id).map(|w|w.remaining);
    let events=|s:&State|s.events.iter().filter(|e|e.provider=="antigravity"&&e.to.is_some()).map(|e|(e.kind.clone(),e.from,e.to)).collect::<Vec<_>>();
    put(&home,".usage/quota_snapshot.json",snapshot(t-2.*MINUTE,t-2.*MINUTE,20.,week_end,"Gemini Models"));
    let initial=run();assert_eq!(left(&initial,WEEK),Some(20.));assert!(events(&initial).is_empty());
    for at in [t-MINUTE,t-MINUTE/2.,t-20_000.] {
        put(&home,".usage/agy_quota_cache.json",cache(at,t-3.*MINUTE,95.));
        let state=run();assert_eq!(left(&state,WEEK),None,"regressed weekly must be unknown");assert_eq!(left(&state,SHORT),Some(80.));assert!(events(&state).is_empty());
        let history=read_json::<Vec<quotaglass::plan::Quota>>(&data.join("history.json")).unwrap();
        assert!(history.iter().any(|w|w.id==WEEK&&w.observed_at==t-2.*MINUTE&&w.used==80.));
        assert!(!history.iter().any(|w|w.id==WEEK&&w.observed_at==t-3.*MINUTE));
    }
    for (at,left_value) in [(t-10_000.,30.),(t-5_000.,25.),(t-1_000.,90.)] {
        put(&home,".usage/quota_snapshot.json",snapshot(at,at,left_value,t+48.*HOUR,"Gemini Models"));
        let state=run();assert_eq!(left(&state,WEEK),Some(left_value));
        if left_value<90. {assert!(events(&state).is_empty());}else{assert_eq!(events(&state),[("early".into(),Some(25.),Some(90.))]);}
    }
    assert_eq!(events(&run()).len(),1);
    put(&home,".usage/quota_snapshot.json",snapshot(t-500.,t-500.,95.,t+48.*HOUR,"Claude and GPT Models"));
    let after=run();assert_eq!(left(&after,WEEK),None);assert_eq!(left(&after,SHORT),None);

    // Source files still go through production parsing/selection; explicit
    // assemble times deterministically exercise a cycle expiry and clock rollback.
    let assemble=|at,previous,history:&[quotaglass::plan::Quota]|refresh::assemble(refresh::Readings{
        providers:quotaglass::sources::read_providers(&[],at,false),feeds:Default::default()},previous,history,at);
    put(&home,".usage/quota_snapshot.json",snapshot(t-2.*MINUTE,t-2.*MINUTE,20.,t+MINUTE,"Gemini Models"));
    put(&home,".usage/agy_quota_cache.json",cache(t-3.*MINUTE,t-3.*MINUTE,95.));
    let first=assemble(t,None,&[]);assert_eq!(left(&first,WEEK),Some(20.));
    let history=first.providers.iter().find(|p|p.id=="antigravity").unwrap().windows.clone();
    put(&home,".usage/agy_quota_cache.json",cache(t+MINUTE,t-3.*MINUTE,10.));
    let expired=assemble(t+2.*MINUTE,Some(first),&history);assert_eq!(left(&expired,WEEK),Some(10.));
    let mut future=expired.providers.iter().find(|p|p.id=="antigravity").unwrap().windows.clone();
    future.push(quotaglass::plan::Quota::new(WEEK.into(),"7d",Some(0.),Some(week_end),Some(10080),t+5.*MINUTE).unwrap());
    put(&home,".usage/quota_snapshot.json",snapshot(t-10.*MINUTE,t-10.*MINUTE,90.,week_end,"Gemini Models"));
    put(&home,".usage/agy_quota_cache.json",cache(t-11.*MINUTE,t-11.*MINUTE,99.));
    let rolled=assemble(t-9.*MINUTE,Some(expired),&future);
    assert_eq!(left(&rolled,WEEK),Some(90.));assert!(events(&rolled).is_empty(),"backwards clock must re-seed the Anti baseline");

    // Recreate a normal same-bin unchanged observation, whose actual time
    // exists in state but not in compact history. Quarantine must advance
    // that watermark once, not grow the weekly history or rewrite it again.
    for file in ["state.json","history.json"] {fs::remove_file(data.join(file)).unwrap();}
    let bin_start=(t/(15.*MINUTE)).floor()*15.*MINUTE;
    let anchor=if t-bin_start>10_000. {t}else{bin_start};
    let (first_at,middle_at,last_at)=(anchor-9_000.,anchor-6_000.,anchor-3_000.);
    put(&home,".usage/quota_snapshot.json",snapshot(first_at,first_at,20.,week_end,"Gemini Models"));
    put(&home,".usage/agy_quota_cache.json",cache(first_at-1.,first_at-1.,95.));
    assert_eq!(left(&run(),WEEK),Some(20.));
    let hist_file=data.join("history.json");let first_bytes=fs::read(&hist_file).unwrap();let first_stamp=fs::metadata(&hist_file).unwrap().modified().unwrap();
    put(&home,".usage/quota_snapshot.json",snapshot(last_at,last_at,20.,week_end,"Gemini Models"));
    assert_eq!(left(&run(),WEEK),Some(20.));assert_eq!(fs::read(&hist_file).unwrap(),first_bytes);assert_eq!(fs::metadata(&hist_file).unwrap().modified().unwrap(),first_stamp);
    put(&home,".usage/agy_quota_cache.json",cache(t-1_000.,middle_at,95.));
    let missing=run();assert_eq!(left(&missing,WEEK),None);let after_bytes=fs::read(&hist_file).unwrap();let saved_stamp=fs::metadata(&hist_file).unwrap().modified().unwrap();
    let rows=read_json::<Vec<quotaglass::plan::Quota>>(&hist_file).unwrap().into_iter().filter(|w|w.id==WEEK).collect::<Vec<_>>();
    assert_eq!(rows.len(),1);assert_eq!(rows[0].observed_at,first_at);assert_eq!(rows[0].used,80.);
    assert_eq!(missing.providers.iter().find(|p|p.id=="antigravity").unwrap().antigravity_order[WEEK].observed_at,last_at);
    for _ in 0..3 {let state=run();assert_eq!(left(&state,WEEK),None);assert!(events(&state).is_empty());assert_eq!(fs::read(&hist_file).unwrap(),after_bytes);assert_eq!(fs::metadata(&hist_file).unwrap().modified().unwrap(),saved_stamp);}
    put(&home,".usage/quota_snapshot.json",snapshot(t-10.,t-10.,90.,week_end,"Gemini Models"));let state=run();assert_eq!(left(&state,WEEK),Some(90.));assert!(events(&state).is_empty());

    // Old version state lacks the new field; an unfamiliar field is ignored.
    // A proven equal-time conflict is sticky even if the original value reappears.
    for file in ["state.json","history.json"] {fs::remove_file(data.join(file)).unwrap();}
    put(&home,".usage/quota_snapshot.json",snapshot(t-2.*MINUTE,t-2.*MINUTE,20.,week_end,"Gemini Models"));
    put(&home,".usage/agy_quota_cache.json",cache(t-3.*MINUTE,t-3.*MINUTE,95.));
    assert_eq!(left(&run(),WEEK),Some(20.));
    let state_file=data.join("state.json");let mut legacy=read_json::<Value>(&state_file).unwrap();
    let old=legacy["providers"].as_array_mut().unwrap().iter_mut().find(|p|p["id"]=="antigravity").unwrap();
    old.as_object_mut().unwrap().remove("antigravityOrder");old["unrecognizedField"]=json!(true);
    fs::write(&state_file,serde_json::to_vec(&legacy).unwrap()).unwrap();
    put(&home,".usage/agy_quota_cache.json",cache(t-MINUTE,t-2.*MINUTE,95.));
    let conflict=run();assert_eq!(left(&conflict,WEEK),None);let p=conflict.providers.iter().find(|p|p.id=="antigravity").unwrap();assert!(p.antigravity_order[WEEK].conflicted);assert!(p.antigravity_order.len()<=2);assert!(events(&conflict).is_empty());
    let mark=serde_json::to_value(&p.antigravity_order[WEEK]).unwrap();assert_eq!(mark.as_object().unwrap().keys().map(String::as_str).collect::<Vec<_>>(),["conflicted","observedAt","resetAt"]);
    put(&home,".usage/quota_snapshot.json",snapshot(t-30_000.,t-2.*MINUTE,20.,week_end,"Gemini Models"));assert_eq!(left(&run(),WEEK),None);
    put(&home,".usage/agy_quota_cache.json",cache(t-20_000.,t-2.*MINUTE,95.));assert_eq!(left(&run(),WEEK),None);
    put(&home,".usage/quota_snapshot.json",snapshot(t-10_000.,t-10_000.,30.,week_end,"Gemini Models"));assert_eq!(left(&run(),WEEK),Some(30.));assert_eq!(left(&run(),WEEK),Some(30.));
    put(&home,".usage/quota_snapshot.json",snapshot(t-5_000.,t-5_000.,25.,week_end,"Gemini Models"));assert_eq!(left(&run(),WEEK),Some(25.));
    put(&home,".usage/quota_snapshot.json",snapshot(t-1_000.,t-1_000.,90.,week_end,"Gemini Models"));let state=run();assert_eq!(events(&state),[("early".into(),Some(25.),Some(90.))]);
    put(&home,".usage/quota_snapshot.json",snapshot(t-500.,t-500.,95.,week_end,"Claude and GPT Models"));let lower=run();assert_eq!(left(&lower,WEEK),None);
    put(&home,".usage/quota_snapshot.json",snapshot(t-6.*MINUTE,t-6.*MINUTE,35.,week_end,"Gemini Models"));put(&home,".usage/agy_quota_cache.json",cache(t-7.*MINUTE,t-7.*MINUTE,99.));let rolled=assemble(t-5.*MINUTE,Some(lower),&[]);assert_eq!(left(&rolled,WEEK),Some(35.));
}
