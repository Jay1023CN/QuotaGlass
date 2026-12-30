//! Public-announcement clock precision. The tracker can encode a "by"
//! deadline as ISO time. Only explicit clock evidence supports exact planning.
//! US Pacific calendar rules for recent (2007–2100) announcements; rendering
//! uses the device's own local zone, not this source zone.
use crate::plan::epoch_ms;
use crate::when::{civil,days_from_civil,DAY,HOUR,MINUTE};
use serde_json::Value;

#[derive(Clone,Copy)]
struct Clock { minute:i64, zone: &'static str }
fn offset(at:f64, zone:&str)->Option<i64>{
    match zone { "utc"|"gmt"=>return Some(0),"pst"=>return Some(-8),"pdt"=>return Some(-7),_=>{} }
    let (year,_,_)=civil((at/DAY).floor() as i64);
    if !(2007..=2100).contains(&year){return None;}
    let sun=|day:i64|day+(7-(day+4).rem_euclid(7))%7;
    let start=(sun(days_from_civil(year,3,1))+7) as f64*DAY+10.*HOUR;
    let end=sun(days_from_civil(year,11,1)) as f64*DAY+9.*HOUR;
    Some(if at>=start&&at<end{-7}else{-8})
}
fn local_day(at:f64,zone:&str)->Option<i64>{Some(((at+offset(at,zone)? as f64*HOUR)/DAY).floor() as i64)}
fn wall_minute(at:f64,zone:&str)->Option<i64>{
    Some((((at+offset(at,zone)? as f64*HOUR)/MINUTE).floor() as i64).rem_euclid(1440))
}
fn pacific_at(day:i64,minute:i64)->Option<f64>{
    let mut v=[7.,8.].into_iter().map(|h|day as f64*DAY+minute as f64*MINUTE+h*HOUR)
        .filter(|at|local_day(*at,"pt")==Some(day)&&wall_minute(*at,"pt")==Some(minute));
    let first=v.next()?; if v.next().is_none(){Some(first)}else{None}
}
fn texts(raw:&Value)->Vec<&str>{
    [&raw["text"],&raw["tweet_text"],&raw["tweetText"],&raw["source"]["text"],&raw["source"]["tweet_text"],&raw["source"]["tweetText"]]
        .into_iter().filter_map(Value::as_str).collect()
}
fn token_words(text:&str)->Vec<&str>{text.split(|c:char|!c.is_ascii_alphanumeric()&&c!=':').filter(|t|!t.is_empty()).collect()}
fn words(text:&str)->Vec<&str>{text.split(|c:char|!c.is_ascii_alphanumeric()).filter(|t|!t.is_empty()).collect()}
fn word(text:&str,w:&str)->bool{words(text).iter().any(|t|t.eq_ignore_ascii_case(w))}
fn has_by(text:&str)->bool{
    let l=text.to_ascii_lowercase();
    word(&l,"by")||word(&l,"before")||word(&l,"eod")||l.contains("no later than")||l.contains("end of day")||l.contains("end of the day")
}
fn approximate(text:&str)->bool {["around","approximately","about","aim","sometime"].iter().any(|w|word(text,w))}
fn date_only(text:&str)->bool {
    let lower=text.to_ascii_lowercase();
    let terms=words(&lower);
    let reset_tomorrow=terms.windows(2).any(|w|w==["reset","tomorrow"])||terms.windows(3).any(|w|w==["reset","again","tomorrow"]);
    let other_clock=token_words(&lower).iter().any(|t|t.split_once(':').is_some_and(|(h,m)|!h.is_empty()&&h.bytes().all(|b|b.is_ascii_digit())&&m.as_bytes().first().is_some_and(u8::is_ascii_digit))||*t=="am"||*t=="pm"||t.ends_with("am")&&t[..t.len()-2].bytes().all(|b|b.is_ascii_digit())||t.ends_with("pm")&&t[..t.len()-2].bytes().all(|b|b.is_ascii_digit()))||
        ["morning","afternoon","evening","night","noon","midnight","not","cancelled","canceled"].iter().any(|w|word(&lower,w))||lower.contains("won't");
    reset_tomorrow&&!other_clock
}
fn clocks(text:&str)->Vec<Clock>{
    let lower=text.to_ascii_lowercase();
    let words=token_words(&lower);
    let mut out=Vec::new();
    for (i,w) in words.iter().enumerate(){
        let zone=match *w{"pt"=>"pt","pst"=>"pst","pdt"=>"pdt","utc"=>"utc","gmt"=>"gmt",_=>continue};
        if i==0{continue;}
        let mut clock=words[i-1];
        let mut ampm=None;
        if clock=="am"||clock=="pm"{
            if i<2{continue;}
            ampm=Some(clock);clock=words[i-2];
        }else if let Some(t)=clock.strip_suffix("am"){ampm=Some("am");clock=t;}
        else if let Some(t)=clock.strip_suffix("pm"){ampm=Some("pm");clock=t;}
        let (h,m,has_min)=if let Some((h,m))=clock.split_once(':'){
            if m.len()!=2{continue;}
            (h,m,true)
        }else{(clock,"0",false)};
        if h.is_empty()||h.len()>2||!h.bytes().all(|b|b.is_ascii_digit())||!m.bytes().all(|b|b.is_ascii_digit()){continue;}
        let (Ok(mut hour),Ok(min))=(h.parse::<i64>(),m.parse::<i64>())else{continue;};
        if !(0..60).contains(&min){continue;}
        if let Some(ampm)=ampm{if !(1..=12).contains(&hour){continue;}hour=hour%12+if ampm=="pm"{12}else{0};}
        else if !has_min||hour>23{continue;}
        out.push(Clock{minute:hour*60+min,zone});
    }
    out
}
// A post can take a reset back while the feed still lists it, with its old time, as announced.
const DENY: &[&str] = &["not","no","never","won","isn","aren","cannot","wont"];
const CANCEL: &[&str] = &["cancel","cancelling","canceling","cancels","cancelled","canceled","scrap","scrapping","scrapped","withdraw","withdrawing","withdraws","withdrawn","revoke","revoking","revoked","abort","aborting","aborted"];
const BETWEEN: &[&str] = &["t","be","been","going","to","a","an","any","the","do","doing","does","planning","plan","have","having","longer","another","further","more","issue","issuing","perform","performing","run","running","get","getting","able","s","this","that","tomorrow","today","tonight","planned","scheduled","upcoming","next","codex","usage","rate","limit","limits","quota","weekly","your","our","global","regular","extra","additional","again"];
const RESET: &[&str] = &["reset","resets","resetting"];
const HAPPEN: &[&str] = &["happen","happening","occur","occurring","proceed","proceeding","ahead","place","coming","planned","scheduled"];
const AFTER: &str = "a the this next regular weekly global again today tomorrow tonight morning afternoon evening night noon midnight at on by for to pt pst pdt utc gmt am pm monday tuesday wednesday thursday friday saturday sunday january february march april may june july august september october november december is are was were has have had been being be will would due expected scheduled set planned originally previously announced slated definitely";
const DENIED_ZH: &[&str] = &["取消重置","重置取消","重置已取消","重置已经取消","不重置","不会重置","不再重置"];
fn denies_reset(text:&str)->bool {
    if DENIED_ZH.iter().any(|x|text.contains(x)){return true;}
    let lower=text.to_ascii_lowercase();
    lower.split(['.','!','?',';',',','\n']).any(|clause|{
        let t=words(clause);
        let near=|i:usize,list:&[&str]|t.get(i).is_some_and(|x|list.contains(x));
        // Dated postponement and "not resetting until tomorrow" still promise one.
        let delayed=t.windows(2).any(|w|(w[0]=="until"||w[0]=="till")&&(["tomorrow","today","tonight","at"].contains(&w[1])||w[1].as_bytes()[0].is_ascii_digit()));
        let past=t.contains(&"yesterday")&&!t.iter().any(|x|["tomorrow","today","tonight","next","will"].contains(x));
        if past{return false;}
        let forward=|i:usize,targets:&[&str]|t[i+1..].iter().find(|w|targets.contains(w)||!BETWEEN.contains(w)).is_some_and(|w|targets.contains(w));
        let negated=|mut i:usize|{
            while i>0&&BETWEEN.contains(&t[i-1]){i-=1;}
            i>0&&DENY.contains(&t[i-1])
        };
        t.iter().enumerate().any(|(i,x)|{
            // Link denial to the actual reset, not an arbitrary cancellation in another clause.
            if DENY.contains(x)&&!delayed&&!(i>0&&t[i-1]=="did")&&forward(i,RESET){return true;}
            if CANCEL.contains(x)&&!negated(i)&&forward(i,RESET){return true;}
            if !RESET.contains(x){return false;}
            let mut j=i+1;
            while j<t.len(){
                let w=t[j];
                let digits=w.strip_suffix("am").or_else(||w.strip_suffix("pm")).unwrap_or(w);
                if !AFTER.split_ascii_whitespace().any(|x|x==w)&&!(!digits.is_empty()&&digits.bytes().all(|b|b.is_ascii_digit())){break;}
                j+=1;
            }
            if near(j,CANCEL){return true;}
            if near(j,&["postponed"]){return !near(j+1,&["to","until","till"]);}
            if near(j,&["called"])&&near(j+1,&["off"]){return true;}
            !delayed&&near(j,DENY)&&forward(j,HAPPEN)
        })
    })
}
pub(crate) fn withdrawn(raw:&Value)->bool {texts(raw).into_iter().any(denies_reset)}
/// Reject date/time strings with no offset: JS and Rust previously
/// interpreted them differently. Numeric instants still require clock proof.
pub(crate) fn announcement_epoch(value:&Value)->Option<f64>{
    if let Some(s)=value.as_str(){
        let rest=s.split_once('T')?.1;
        let zoned=rest.ends_with('Z')||rest.rfind(['+','-']).is_some_and(|i|{
            let suffix=&rest[i+1..];let digits:String=suffix.chars().filter(|c|*c!=':').collect();
            digits.len()==4&&digits.bytes().all(|b|b.is_ascii_digit())&&digits[..2].parse::<u32>().is_ok_and(|h|h<24)&&digits[2..].parse::<u32>().is_ok_and(|m|m<60)
        });
        if !zoned{return None;}
    }
    epoch_ms(value).filter(|v|v.is_finite())
}
pub(crate) fn schedule_timing(id:&str,next:&Value,last:&Value,latest_at:Option<f64>,latest_regular:bool,latest_url:Option<&str>,at:f64,said:f64,_now:f64)->(&'static str,Option<f64>){
    let lines=texts(next);let words=lines.join(" ");
    let explicit_by=next["scheduled_for"].is_null()&&!next["expectedBy"].is_null()||
        next["precision"]=="by"||next["time_precision"]=="by"||has_by(&words);
    let proof=lines.iter().any(|text|!has_by(text)&&!approximate(text)&&!(word(text,"today")&&word(text,"tomorrow"))&&clocks(text).iter().any(|clock|{
        if wall_minute(at,clock.zone)!=Some(clock.minute){return false;}
        let today=local_day(said,clock.zone);let day=local_day(at,clock.zone);
        if word(text,"tomorrow"){return today.is_some()&&day==today.map(|t|t+1);}
        if word(text,"today"){return today.is_some()&&day==today;}
        true
    }));
    if !explicit_by&&proof{return ("exact",None);}
    let target=local_day(said,"pt").map(|d|d+1);
    let end=target.and_then(|d|pacific_at(d+1,0));
    let dated=id=="codex"&&word(&words,"reset")&&word(&words,"tomorrow")&&end.is_some_and(|t|(at-t).abs()<MINUTE);
    let mut estimate=None;
    if dated&&date_only(&words)&&latest_regular&&latest_at.is_some_and(|t|t<=said&&said-t<3.*DAY)&&
        latest_url!=[&next["source"]["url"],&next["tweet_url"],&next["url"]].into_iter().find_map(Value::as_str)&&
        (next["reset_type"]=="regular"||next["reset_type"].is_null()&&next["type"]=="regular")&&
        next["status"].as_str().is_some_and(|s|["scheduled","announced","confirmed"].contains(&s))&&clocks(&words).is_empty(){
        let candidates:Vec<_>=texts(last).into_iter().filter(|t|!has_by(t)&&!approximate(t)&&!denies_reset(t)).flat_map(clocks)
            .filter(|c|["pst","pdt","pt"].contains(&c.zone)).collect();
        if let [c]=candidates.as_slice(){
            let actual=latest_at.and_then(|t|local_day(t,"pt"));
            if let (Some(old),Some(guess),Some(latest))=(actual.and_then(|d|pacific_at(d,c.minute)),target.and_then(|d|pacific_at(d,c.minute)),latest_at){
                if wall_minute(old,c.zone)==Some(c.minute)&&latest>=old&&latest-old<=30.*MINUTE&&guess<at{estimate=Some(guess);}
            }
        }
    }
    (if explicit_by||dated{"by"}else{"unknown"},estimate)
}
