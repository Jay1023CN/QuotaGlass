import Foundation

// Pure notification regression harness, independent of AppKit or actual account files.
// swiftc macos/Snapshot.swift macos/tests/notice.swift -o /tmp/quotaglass-notice && /tmp/quotaglass-notice
@main struct NoticeHarness {
    static func main() throws {
        let now = 1_798_122_000_000.0
        let cycle = now + 3600000
        let decoder = JSONDecoder()
        func event(_ id: String? = "w", reset: Double? = nil, kind: String = "low") throws -> QuotaEvent {
            var fields: [String: Any] = ["id": "risk", "provider": "codex", "kind": kind,
                "at": now, "durationMinutes": 10080, "left": 15, "resetAt": cycle]
            if let id { fields["windowId"] = id; fields["windowResetAt"] = reset ?? cycle }
            return try decoder.decode(QuotaEvent.self, from: JSONSerialization.data(withJSONObject: fields))
        }
        func snapshot(_ id: String = "w", reset: Double? = nil, remaining: Double = 14, global: Bool? = nil, hasPlan: Bool = false, exact: Bool? = true) throws -> Snapshot {
            var window: [String: Any] = ["id": id, "label": "7d", "remaining": remaining,
                "resetAt": reset ?? cycle, "observedAt": now, "durationMinutes": 10080]
            if hasPlan {
                window["plan"] = ["state": "depleting", "eta": now+1800000, "deadline": reset ?? cycle,
                                  "budgetToday": 1, "confidence": "medium", "dailyRate": 30, "projectedRemainingAtReset": -10] as [String: Any]
            }
            var provider: [String: Any] = ["id": "codex", "name": "Codex", "status": "live", "windows": [window]]
            if let global {
                provider["scheduledReset"] = now+600000
                var scenario: [String:Any] = ["at": now+600000, "validUntil": now+900000,
                    "global": global, "superseded": false]
                if let exact { scenario["exact"]=exact; provider["scheduledResetPrecision"]=exact ? "exact" : "unknown" }
                provider["announcementScenario"] = scenario
            }
            return try decoder.decode(Snapshot.self, from: JSONSerialization.data(withJSONObject:
                ["updatedAt": now, "providers": [provider]]))
        }
        let queued = try event()
        let current = try snapshot()
        let actual = current.currentNotice(queued, now: now)
        precondition(actual?.left == 14 && queued.left == 15)
        precondition(actual?.notice(now: now).contains("14%") == true)
        let wrongPool = try snapshot("other-pool")
        precondition(wrongPool.currentNotice(queued, now: now) == nil)
        let newCycle = try snapshot(reset: cycle + 3600000)
        precondition(newCycle.currentNotice(queued, now: now) == nil)
        let rounded = try snapshot(reset: cycle + 60000)
        precondition(rounded.currentNotice(queued, now: now)?.resetAt == cycle + 60000)
        let restored = try snapshot(remaining: 100)
        precondition(restored.currentNotice(queued, now: now) == nil)
        precondition(current.currentNotice(queued, now: now + 15 * 60000) == nil)
        let old = try event(nil)
        precondition(current.currentNotice(old, now: now) == nil)
        let forecast = try event(kind:"depleting")
        let global = try snapshot(remaining:86,global:true,hasPlan:true)
        let unknown = try snapshot(remaining:86,global:false,hasPlan:true)
        precondition(global.currentNotice(forecast, now: now) == nil)
        precondition(unknown.currentNotice(forecast, now: now) != nil)
        let legacySchedule=try snapshot(remaining:86,global:true,hasPlan:true,exact:nil)
        precondition(legacySchedule.currentNotice(forecast, now:now) != nil)
        precondition(displayBudget(legacySchedule.providers[0], window:legacySchedule.providers[0].windows[0], now:now)==nil)
        for precision in [nil, "unknown", "by", "exact"] as [String?] {
            var scheduled=try event(kind:"scheduled")
            scheduled.schedulePrecision=precision
            scheduled.scheduleEstimate=now+300000
            let title=scheduled.title(now:now)
            if precision=="by" {precondition(title.hasSuffix("（推算）"))}
            else if precision=="exact" {precondition(title.contains("预计 " + resetClock(scheduled.resetAt!,now:now) + "重置"))}
            else {precondition(title.contains("时间未定"))}
            var missed=try event(kind:"schedule-missed"); missed.schedulePrecision=precision
            precondition((current.currentNotice(missed,now:now) != nil) == (precision=="exact"))
            var cancelled=try event(kind:"schedule-cancelled"); cancelled.schedulePrecision=precision
            precondition((current.currentNotice(cancelled,now:now) != nil) == (precision=="exact" || precision=="by"))
        }
        let lowGlobal = try snapshot(remaining:14,global:true,hasPlan:true)
        precondition(lowGlobal.currentNotice(queued, now: now) != nil)
        let empty = try event(kind:"empty")
        let emptyGlobal = try snapshot(remaining:0,global:true,hasPlan:true)
        precondition(emptyGlobal.currentNotice(empty, now: now) != nil)
        let provider=global.providers[0], w=provider.windows[0]
        precondition(planningCaption(provider,window:w,now:now)=="预计"+compactResetClock(now+600000,now:now))
        precondition(planningCaption(provider,window:w,now:now+600001) != compactResetClock(now+600000,now:now+600001))
        precondition(w.resetAt == cycle && w.remaining == 86 && w.plan?.budgetToday == 1)
        let activeReading=Reading(provider,event:nil,now:now)
        let activeTitles=activeReading.notes.compactMap { line -> String? in
            if case .note(let title, _) = line { return title }
            return nil
        }
        precondition(activeTitles.contains("预计重置") && activeTitles.contains("常规重置") && !activeTitles.contains("周额可用"))
        precondition(!activeTitles.contains("今日还可用"))
        let expiredReading=Reading(provider,event:nil,now:now+600001)
        precondition(expiredReading.notes.contains { if case .note("今日建议", _) = $0 { return true }; return false })
        let short = try decoder.decode(Quota.self, from: JSONSerialization.data(withJSONObject:[
            "id":"5h","label":"5h","remaining":1,"resetAt":now+3600000,"observedAt":now,"durationMinutes":300]))
        precondition(!planningCaption(provider,window:short,now:now).contains("86%"))
        precondition(short.remaining == 1)
        var beijing=Calendar(identifier:.gregorian)
        beijing.timeZone=TimeZone(identifier:"Asia/Shanghai")!
        let iso=ISO8601DateFormatter()
        let from=iso.date(from:"2026-12-27T13:22:00Z")!.timeIntervalSince1970*1000
        let at=iso.date(from:"2026-12-28T00:00:00Z")!.timeIntervalSince1970*1000
        precondition(resetClock(at,now:from,calendar:beijing)=="明天 8:00")
        precondition(resetClock(at+25*3600000,now:from,calendar:beijing)=="后天 9:00")
        var utc=Calendar(identifier:.gregorian)
        utc.timeZone=TimeZone(secondsFromGMT:0)!
        precondition(resetClock(at,now:from,calendar:utc)=="明天 0:00")
        let announcementNow=iso.date(from:"2026-12-29T04:48:00Z")!.timeIntervalSince1970*1000
        let deadline=iso.date(from:"2026-12-30T08:00:00Z")!.timeIntervalSince1970*1000
        let estimate=iso.date(from:"2026-12-30T00:00:00Z")!.timeIntervalSince1970*1000
        precondition(scheduleText(deadline,precision:"by",estimate:estimate,now:announcementNow,calendar:beijing)=="明天 8:00（推算）")
        precondition(compactResetClock(estimate,now:announcementNow,calendar:beijing)=="明天 8:00")
        precondition(scheduleText(deadline,precision:"by",estimate:nil,now:announcementNow,calendar:beijing)=="最晚明天 16:00")
        precondition(scheduleText(deadline,precision:nil,estimate:estimate,now:announcementNow,calendar:beijing)=="时间未定")
        precondition(scheduleText(deadline,precision:"by",estimate:deadline+1,now:announcementNow,calendar:beijing)=="最晚明天 16:00")
        precondition(scheduleText(deadline,precision:"by",estimate:estimate,now:estimate,calendar:beijing)=="最晚今天 16:00")
        precondition(scheduleText(deadline,precision:"by",estimate:estimate,now:deadline,calendar:beijing)==nil)
        // Daily reserve comes from a real, same-day anchor; stale, rotated cycle or next day must not draw a marker.
        let start=Calendar.current.startOfDay(for:Date(timeIntervalSince1970:now/1000))
        let dayStart=start.timeIntervalSince1970*1000
        let dayEnd=Calendar.current.date(byAdding:.day,value:1,to:start)!.timeIntervalSince1970*1000
        let paced = try snapshot(remaining:40,hasPlan:true).providers[0]
        var pacedWindow = paced.windows[0]
        pacedWindow.dailyPace=DailyPace(dayStart:dayStart,dayEnd:dayEnd,resetAt:cycle,horizon:cycle,early:false,
                                      anchorAt:now-1000,anchorRemaining:60,targetReserve:50)
        precondition(activePace(paced,window:pacedWindow,now:now)?.targetReserve == 50)
        precondition(planningCaption(paced,window:pacedWindow,now:now).contains("超计划"))
        precondition(activePace(paced,window:pacedWindow,now:now+900001)==nil)
        precondition(activePace(paced,window:pacedWindow,now:dayEnd+1)==nil)
        // A fresh but older sample must not show today's marker or pressure.
        let midnightNow=dayStart+2*60000
        var midnightWindow=try snapshot(reset:midnightNow+7*86400000,remaining:40,hasPlan:true).providers[0].windows[0]
        let midnightPace=DailyPace(dayStart:dayStart,dayEnd:dayEnd,resetAt:midnightWindow.resetAt,horizon:midnightWindow.resetAt,
                                  early:false,anchorAt:dayStart+60000,anchorRemaining:60,targetReserve:50)
        midnightWindow.dailyPace=midnightPace
        midnightWindow.observedAt=midnightNow
        precondition(activePace(paced,window:midnightWindow,now:midnightNow)?.targetReserve == 50)
        midnightWindow.observedAt=dayStart-1000
        precondition(activePace(paced,window:midnightWindow,now:midnightNow)==nil)
        precondition(!planningCaption(paced,window:midnightWindow,now:midnightNow).contains("超计划"))
        midnightWindow.observedAt=dayStart+1000
        precondition(activePace(paced,window:midnightWindow,now:midnightNow)==nil)
        midnightWindow.observedAt=midnightPace.anchorAt
        precondition(activePace(paced,window:midnightWindow,now:midnightNow) != nil)
        for value in [-1.0,101.0] {
            var invalid=try snapshot(reset:midnightWindow.resetAt,remaining:value).providers[0].windows[0]
            invalid.observedAt=midnightNow
            invalid.dailyPace=midnightPace
            precondition(activePace(paced,window:invalid,now:midnightNow)==nil)
        }
        var earlyWindow=w
        earlyWindow.dailyPace=DailyPace(dayStart:dayStart,dayEnd:dayEnd,resetAt:cycle,horizon:now+600000,
                                      early:true,anchorAt:now,anchorRemaining:86,targetReserve:0)
        precondition(activePace(provider,window:earlyWindow,now:now)?.targetReserve == 0)
        precondition(activePace(provider,window:earlyWindow,now:now+600001)==nil)
        let legacyProvider=legacySchedule.providers[0]
        precondition(activePace(legacyProvider,window:earlyWindow,now:now)==nil)
        precondition(displayBudget(legacyProvider,window:earlyWindow,now:now)==nil)
        precondition(!planningCaption(legacyProvider,window:earlyWindow,now:now).contains("今日"))
        var oldEarlyWithoutScenario=provider; oldEarlyWithoutScenario.announcementScenario=nil
        precondition(displayBudget(oldEarlyWithoutScenario,window:earlyWindow,now:now)==nil)
        precondition(activePace(provider,window:short,now:now)==nil)
        // A healthy weekly projection uses its actual daily average, not recent burn ETA.
        let weeklyReset=now+160*3600000
        func weekly(_ projected:Double?,_ rate:Double=2,_ status:String="live") throws -> Provider {
            var model:[String:Any]=["state": "lasts-to-reset", "deadline":weeklyReset,
                                    "budgetToday":14, "confidence":"low", "dailyRate":rate]
            if let projected { model["projectedRemainingAtReset"]=projected }
            let window:[String:Any]=["id":"weekly","label":"7d","remaining":98,
                "resetAt":weeklyReset,"observedAt":now,"durationMinutes":10080,"plan":model]
            return try decoder.decode(Provider.self,from:JSONSerialization.data(withJSONObject:[
                "id":"codex","name":"Codex","status":status,"windows":[window]]))
        }
        let healthy=try weekly(98.0-2.0*160.0/24.0)
        precondition(planningCaption(healthy,window:healthy.windows[0],now:now)=="今日建议 " + budgetPercent(weeklyDayBudget(98,anchorAt:now,deadline:weeklyReset)))
        precondition(Reading(healthy,event:nil,now:now).notes.contains {
            if case .note("重置时预计剩余","85%") = $0 { return true }; return false
        })
        let shortage=try weekly(-50,30)
        precondition(planningCaption(shortage,window:shortage.windows[0],now:now)=="可能不够用")
        let oldWeekly=try weekly(nil)
        precondition(planningCaption(oldWeekly,window:oldWeekly.windows[0],now:now)=="今日建议 " + budgetPercent(weeklyDayBudget(98,anchorAt:now,deadline:weeklyReset)))
        precondition(!planningCaption(healthy,window:healthy.windows[0],now:now+900000).contains("今日"))
        let first=healthy.windows[0]
        // With no same-day anchor, a number is a recommendation, never an observed daily-use claim.
        precondition(planningCaption(healthy,window:first,now:now).hasPrefix("今日建议"))
        let day=Calendar.current.startOfDay(for:Date(timeIntervalSince1970:now/1000))
        let midnight=day.timeIntervalSince1970*1000
        let end=Calendar.current.date(byAdding:.day,value:1,to:day)!.timeIntervalSince1970*1000
        let anchor=max(midnight,now-60000)
        var measured=first
        measured.dailyPace=DailyPace(dayStart:midnight,dayEnd:end,resetAt:weeklyReset,horizon:weeklyReset,
            early:false,anchorAt:anchor,anchorRemaining:99,targetReserve:99-weeklyDayBudget(99,anchorAt:anchor,deadline:weeklyReset))
        precondition(planningCaption(healthy,window:measured,now:now).hasPrefix(anchor==midnight ? "今日可用" : "今日建议"))
        // A full, confirmed fresh weekly cycle beginning locally this morning.
        let cycleStart=midnight+9*3600000+5*60000
        let fullAnchor=cycleStart+5*60000
        let newReset=cycleStart+7*86400000
        let sampleAt=midnight+23*3600000
        var currentWeekly=try snapshot(reset:newReset,remaining:90).providers[0].windows[0]
        currentWeekly.observedAt=sampleAt
        currentWeekly.dailyPace=DailyPace(dayStart:midnight,dayEnd:end,resetAt:newReset,horizon:newReset,
            early:false,anchorAt:fullAnchor,anchorRemaining:100,targetReserve:87.5)
        let p=try snapshot(reset:newReset,remaining:90).providers[0]
        precondition(planningCaption(p,window:currentWeekly,now:sampleAt)=="今日可用 2.5%")
        currentWeekly.dailyPace=DailyPace(dayStart:midnight,dayEnd:end,resetAt:newReset,horizon:newReset,
            early:false,anchorAt:sampleAt-60000,anchorRemaining:100,targetReserve:87.5)
        precondition(planningCaption(p,window:currentWeekly,now:sampleAt)=="今日建议 2.5%")
        for (value,expected) in [(12.25,"12.3%"),(2.5,"2.5%"),(10.0,"10%"),(0.0,"0%")] {
            precondition(budgetPercent(value)==expected)
        }
        print("Quota notice identity, local forecast text and daily reserve marker checks passed")
    }
}
