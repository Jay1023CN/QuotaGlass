import Foundation

// Pure synthetic fixtures; no account or actual quota access.
@main struct ResetScheduleHarness {
    static func main() throws {
        let now = ISO8601DateFormatter().date(from:"2027-01-01T00:00:00Z")!.timeIntervalSince1970*1000
        let hour = 3600000.0
        var utc = Calendar(identifier:.gregorian); utc.timeZone = TimeZone(secondsFromGMT:0)!
        let rangeStart = now+32*hour, finish = now+37.5*hour
        func range(_ time:Double) -> String? {
            scheduleText(now+40*hour, precision:"by", estimate:rangeStart, through:finish, now:time, calendar:utc)
        }
        precondition(range(now) == "明天 8:00–13:30（推算）")
        precondition(range(rangeStart+hour) == "今天 8:00–13:30（推算）")
        precondition(range(finish) == nil)
        func window(_ id:String, _ hours:Double, _ period:Int, observation:Double?=nil, unknown:Bool=false, group:String?=nil)->[String:Any] {
            var w:[String:Any] = ["id":id,"label":"window","remaining":50,"resetAt":now+hours*hour,"observedAt":observation ?? now,"durationMinutes":period,"resetUnknown":unknown]
            if let group {w["group"] = group}; return w
        }
        func provider(_ id:String,_ rows:[[String:Any]],status:String="live",global:Bool?=nil,at:Double=2,expires:Double=0.2, superseded:Bool=false,exact:Bool?=true)throws->Provider {
            var p:[String:Any] = ["id":id,"name":id,"status":status,"windows":rows,"bankPlan":["count":1,"plannedAt":now+1000]]
            if let global {
                var scenario: [String:Any] = ["at":now+at*hour,"validUntil":now+expires*hour,"global":global,"superseded":superseded]
                if let exact { scenario["exact"] = exact }
                p["announcementScenario"] = scenario
            }
            return try JSONDecoder().decode(Provider.self,from:JSONSerialization.data(withJSONObject:p))
        }
        let week=window("w",48,10080), short=window("h",10.5,300)
        let codex=try provider("codex",[week],global:true,at:8)
        let claude=try provider("claude",[week,short])
        let anti=try provider("antigravity",[window("lower",1,300,group:"Claude and GPT models"),window("upper",72,10080,group:"Gemini Models")])
        precondition(upcomingReset(codex,now:now,calendar:utc)?.label=="Codex 预计今天 8:00")
        precondition(upcomingReset(claude,now:now,calendar:utc)?.label=="Claude 后天 0:00")
        precondition(upcomingReset(anti.primaryScoped(now:now),now:now,calendar:utc)?.at==now+72*hour)
        let visible=[anti,claude,codex].map{Reading($0,event:nil,now:now)}
        let labels=resetSchedule(visible)
        precondition(labels.count==3 && labels[0].hasPrefix("Codex 预计") && labels[1].hasPrefix("Claude ") && labels[2].hasPrefix("Anti "))
        precondition(resetSchedule([visible[0]]).isEmpty)
        for p in [try provider("codex",[week],global:false),try provider("codex",[week],global:true,expires:0),try provider("codex",[week],global:true,superseded:true),try provider("codex",[week],global:true,exact:nil),try provider("codex",[week],global:true,exact:false)] {
            precondition(upcomingReset(p,now:now,calendar:utc)?.at==now+48*hour)
        }
        let earlyShort=try provider("codex",[week,window("h",1,300)],global:true)
        precondition(upcomingReset(earlyShort,now:now)?.estimated==true)
        for p in [try provider("codex",[week],status:"stale"),try provider("codex",[window("w",24,10080,observation:now-900000)]),try provider("codex",[window("w",24,10080,observation:now+1)]),try provider("codex",[window("w",24,10080,unknown:true)]),try provider("codex",[window("w",0,10080)])] {
            precondition(upcomingReset(p,now:now)==nil)
        }
        precondition(codex.windows[0].remaining==50 && codex.windows[0].resetAt==now+48*hour)
        var full = window("full",1,300); full["remaining"] = 100
        let weekOnly = try provider("codex",[full,week])
        precondition(upcomingReset(weekOnly,now:now)?.at == now+48*hour)
        let allFull = try provider("codex",[full])
        precondition(upcomingReset(allFull,now:now)==nil)
        var weeklyFull = week; weeklyFull["remaining"] = 100
        let fullWeek=try provider("codex",[weeklyFull])
        precondition(upcomingReset(fullWeek,now:now,calendar:utc)?.at==now+48*hour)
        let shortOnly=try provider("claude",[short])
        precondition(upcomingReset(shortOnly,now:now,calendar:utc)==nil)
        var by=try provider("codex",[week]); by.scheduledReset=now+16*hour
        by.scheduledResetPrecision="by"; by.scheduledResetEstimate=now+8*hour
        precondition(upcomingReset(by,now:now,calendar:utc)?.at==now+48*hour)
        let byReading=Reading(by,event:nil,now:now)
        precondition(byReading.notes.contains { if case .note("常规重置", _) = $0 {return true}; return false })
        precondition(byReading.notes.contains { if case .note("预计重置", let text) = $0 {return text.hasSuffix("（推算）")}; return false })
        precondition(!byReading.dial.hands[0].caption.hasPrefix("预计"))
        let estimate=now+8*hour
        let start=Calendar.current.startOfDay(for:Date(timeIntervalSince1970:now/1000))
        let end=Calendar.current.date(byAdding:.day,value:1,to:start)!
        var withPace=week
        withPace["dailyPace"]=["dayStart":start.timeIntervalSince1970*1000,"dayEnd":end.timeIntervalSince1970*1000,
            "resetAt":now+48*hour,"horizon":estimate,"early":true,"anchorAt":now,"anchorRemaining":50,"targetReserve":0] as [String:Any]
        var predicted=try provider("codex",[withPace])
        predicted.scheduledReset=by.scheduledReset
        predicted.scheduledResetPrecision="by";predicted.scheduledResetEstimate=estimate
        let scenario=try JSONDecoder().decode(AnnouncementScenario.self,from:JSONSerialization.data(withJSONObject:[
            "at":estimate,"validUntil":now+900000,"superseded":false,"global":false,"exact":false,"estimated":true]))
        predicted.announcementScenario=scenario
        let planned=Reading(predicted,event:nil,now:now)
        precondition(planned.conditionalResetAt==estimate && planned.dial.hands[0].caption.hasPrefix("预计"))
        precondition(planned.notes.contains {if case .note("若重置，今天可用","50%")=$0{return true};return false})
        precondition(upcomingReset(predicted,now:now,calendar:utc)?.at==estimate)
        precondition(planned.notes.contains {if case .note("常规重置",_)=$0{return true};return false})
        precondition(predicted.windows[0].resetAt==now+48*hour && predicted.windows[0].remaining==50)
        let expired=Reading(predicted,event:nil,now:estimate+1000)
        precondition(expired.conditionalResetAt==nil)
        precondition(expired.notes.contains {if case .note("常规重置",_)=$0{return true};return false})
        precondition(!expired.notes.contains {if case .note("预计重置",_)=$0{return true};return false})
        precondition(expired.notes.contains {if case .note("公开重置预告",_)=$0{return true};return false})
        var completed=try provider("codex",[window("w",176,10080)])
        completed.scheduledReset=predicted.scheduledReset
        completed.scheduledResetPrecision="by"
        completed.announcementScenario=try JSONDecoder().decode(AnnouncementScenario.self,from:JSONSerialization.data(withJSONObject:[
            "at":estimate,"validUntil":0,"superseded":true,"global":false,"exact":false,"estimated":true,"retiredResetAt":now+176*hour]))
        let landed=Reading(completed,event:nil,now:now)
        precondition(landed.conditionalResetAt==nil)
        precondition(landed.notes.contains {if case .note("常规重置",_)=$0{return true};return false})
        precondition(!landed.notes.contains {if case .note("预计重置",_)=$0{return true};return false})
        precondition(landed.notes.contains {if case .note("公开重置预告",_)=$0{return true};return false})
        precondition(landed.notes.contains {if case .note("本账号已观察到新周期","全局重置尚未证实")=$0{return true};return false})
        // A date-only notice never becomes a planning deadline, even after account rollover.
        var dateOnlyRow=window("w",176,10080)
        dateOnlyRow["plan"]=["state":"measuring","budgetToday":12.5] as [String:Any]
        var dateOnly=try provider("codex",[dateOnlyRow]);dateOnly.scheduledReset=now+16*hour;dateOnly.scheduledResetPrecision="by"
        precondition(Reading(dateOnly,event:nil,now:now).notes.contains {if case .note("公开重置预告",_)=$0{return true};return false})
        dateOnly.announcementScenario=try JSONDecoder().decode(AnnouncementScenario.self,from:JSONSerialization.data(withJSONObject:[
            "at":now+16*hour,"validUntil":0,"superseded":true,"global":true,"exact":false,"estimated":false,"retiredResetAt":now+176*hour]))
        let retired=Reading(dateOnly,event:nil,now:now)
        precondition(retired.conditionalResetAt==nil)
        precondition(retired.notes.contains {if case .note("常规重置",_)=$0{return true};return false})
        precondition(retired.notes.contains {if case .note("公开重置预告",_)=$0{return true};return false})
        precondition(retired.notes.contains {if case .note("本账号已观察到新周期","全局重置尚未证实")=$0{return true};return false})
        precondition(displayBudget(dateOnly,window:dateOnly.windows[0],now:now)==weeklyDayBudget(50,anchorAt:now,deadline:now+176*hour))
        let sleeping=Reading(dateOnly,event:nil,now:now+hour)
        precondition(sleeping.conditionalResetAt==nil)
        precondition(sleeping.notes.contains {if case .note("公开重置预告",_)=$0{return true};return false})
        precondition(!sleeping.notes.contains {if case .note("本账号已观察到新周期",_)=$0{return true};return false})
        by.scheduledResetPrecision=nil
        let legacyReading=Reading(by,event:nil,now:now)
        precondition(legacyReading.notes.contains { if case .note("预计重置", "时间未定") = $0 {return true}; return false })
        precondition(!legacyReading.dial.hands[0].caption.hasPrefix("预计"))
        // No user account data: the New Year preview reports a synthetic first observation.
        var beijing = Calendar(identifier:.gregorian); beijing.timeZone = TimeZone(identifier:"Asia/Shanghai")!
        let shot = 1798816972603.0
        for (remaining,deadline,budget) in [(38.0,1799031172603.0,9.5),(49.0,1799018572603.0,12.25),(61.0,1799140972603.0,12.2)] {
            precondition(abs(weeklyDayBudget(remaining,anchorAt:shot,deadline:deadline,calendar:beijing)-budget)<1e-9)
        }
        let midnight = ISO8601DateFormatter().date(from:"2027-01-04T00:00:00+08:00")!.timeIntervalSince1970*1000
        precondition(abs(weeklyDayBudget(38,anchorAt:shot,deadline:midnight,calendar:beijing)-38.0/3.0)<1e-9)
        let iso=ISO8601DateFormatter()
        let yearEnd=iso.date(from:"2026-12-31T23:59:00+08:00")!.timeIntervalSince1970*1000
        for (date,label) in [("2026-12-31T23:59:00+08:00","今天 23:59"),
            ("2027-01-01T00:00:00+08:00","明天 0:00"),("2027-01-02T08:00:00+08:00","后天 8:00"),
            ("2027-01-03T08:00:00+08:00","1月3日 8:00")] {
            let reset=iso.date(from:date)!.timeIntervalSince1970*1000
            precondition(resetClock(reset,now:yearEnd,calendar:beijing)==label)
            precondition(compactResetClock(reset,now:yearEnd,calendar:beijing)==label)
        }
        var losAngeles=Calendar(identifier:.gregorian);losAngeles.timeZone=TimeZone(identifier:"America/Los_Angeles")!
        for (nowString,resetString) in [("2027-03-13T23:59:00-08:00","2027-03-15T08:00:00-07:00"),
            ("2027-11-06T23:59:00-07:00","2027-11-08T08:00:00-08:00")] {
            let from=iso.date(from:nowString)!.timeIntervalSince1970*1000
            let until=iso.date(from:resetString)!.timeIntervalSince1970*1000
            precondition(resetClock(until,now:from,calendar:losAngeles)=="后天 8:00")
        }
        print("Reset schedule, precision, confirmed account deadline and compact caption checks passed")
    }
}
