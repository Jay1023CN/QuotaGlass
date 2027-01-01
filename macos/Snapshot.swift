import Foundation

struct Plan: Decodable {
    let state: String
    let eta: Double?
    let budgetToday: Double?
    var deadline: Double?
    var confidence: String?
    var dailyRate: Double?
    var projectedRemainingAtReset: Double?
}

struct DailyPace: Decodable {
    let dayStart, dayEnd, resetAt, horizon: Double
    let early: Bool
    let anchorAt, anchorRemaining, targetReserve: Double
}
struct Quota: Decodable, Identifiable {
    let id: String
    let label: String
    let remaining: Double
    let resetAt: Double
    var observedAt: Double?
    let durationMinutes: Int?
    let group: String?
    var resetUnknown: Bool?
    let plan: Plan?
    var dailyPace: DailyPace?

    var name: String {
        durationMinutes.map(durationName) ?? label
    }

    /// When the allowance runs out, if that comes before the reset.
    var runsOutAt: Double? {
        guard let eta = plan?.eta, eta < resetAt else { return nil }
        return eta
    }
}

struct BankPlan: Decodable {
    let count: Int
    let expiresAt: Double?
    let plannedAt: Double?
    let advice: String?
}

struct Suggestion: Decodable { let provider: String; let validUntil: Double }

struct Provider: Decodable, Identifiable {
    let id: String
    let name: String
    let status: String
    let windows: [Quota]
    let bankPlan: BankPlan?
    var publicCard: PublicCard?
    /// When an official post says the next reset comes. Shown, never budgeted.
    var scheduledReset: Double?
    var scheduledResetPrecision: String?
    var scheduledResetEstimate: Double?
    var scheduledResetEstimateThrough: Double?
    var announcementScenario: AnnouncementScenario?
    var suggestion: Suggestion?
}

/// v0.6.11 snapshots may persist both Antigravity account pools. The view
/// must never show a secondary pool while waiting for the first new refresh.
private func geminiPool(_ w: Quota) -> String {
    if let group = w.group, !group.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
        return group.split(whereSeparator: { $0.isWhitespace }).joined(separator: " ").lowercased()
    }
    let parts = w.id.split(separator: ":").map(String.init)
    guard parts.count == 3, parts[0] == "antigravity", ["5h", "7d"].contains(parts[2]) else { return "" }
    return parts[1].lowercased()
}

private func primaryWindows(_ windows: [Quota]) -> [Quota] {
    let primary = windows.filter { geminiPool($0) == "gemini models" }
    let candidates = primary.isEmpty ? windows.filter { geminiPool($0) == "gemini" } : primary
    return [300, 10080].compactMap { duration in
        let same = candidates.filter { $0.durationMinutes == duration && (0...100).contains($0.remaining) && $0.resetUnknown != true && $0.resetAt.isFinite && $0.resetAt > 0 && ($0.observedAt.map { $0.isFinite && $0 > 0 } ?? false) }
        guard let first = same.first, same.allSatisfy({ $0.remaining == first.remaining && $0.resetAt == first.resetAt }) else { return nil }
        return same.max { ($0.observedAt ?? 0) < ($1.observedAt ?? 0) }
    }
}

private func primaryQuotaEvent(_ event: QuotaEvent) -> Bool {
    guard event.hasTrustworthyScheduleEvent else { return false }
    if event.provider != "antigravity" { return true }
    if ["announcement","scheduled","schedule-missed","schedule-cancelled","card-announced","public-card-expiring"].contains(event.kind) { return true }
    guard let id = event.windowId else { return false }
    return id.range(of: #"^antigravity:Gemini(?: Models)?:(?:5h|7d)$"#, options: [.regularExpression, .caseInsensitive]) != nil
}

extension Provider {
    func primaryScoped(now: Double) -> Provider {
        if id == "gemini", status != "demo" {
            let selected = windows.filter { w in
                let period = w.durationMinutes ?? 0
                return [300, 10080].contains(period) && w.id == (period == 300 ? "gemini:5h" : "gemini:7d") &&
                    w.group == nil && w.resetUnknown != true && (0...100).contains(w.remaining) &&
                    w.resetAt.isFinite && w.resetAt > now &&
                    w.observedAt.map { t in t.isFinite && t > 0 && t <= now && w.resetAt <= t + Double(period + 1) * 60000 } == true
            }
            let valid = status == "unavailable" || Set(selected.map(\.id)).count != selected.count ? [] : selected
            let state = valid.isEmpty ? "unavailable" : status == "stale" || valid.contains { now - ($0.observedAt ?? 0) >= 15*60000 } ? "stale" : status
            return Provider(id: id, name: name, status: state, windows: valid, bankPlan: nil,
                            suggestion: state == "live" && valid.count == 2 ? suggestion : nil)
        }
        guard id == "antigravity", status != "demo" else { return self }
        let selected = primaryWindows(windows)
        let unchanged = selected.count == windows.count && Set(selected.map(\.id)) == Set(windows.map(\.id))
        let state = selected.isEmpty ? "unavailable" : status == "stale" || selected.contains { $0.resetAt <= now || ($0.observedAt ?? 0) > now || now - ($0.observedAt ?? 0) >= 15*60000 } ? "stale" : status
        return Provider(id: id, name: name, status: state, windows: selected, bankPlan: bankPlan, publicCard: publicCard,
                        scheduledReset: scheduledReset, scheduledResetPrecision: scheduledResetPrecision,
                        scheduledResetEstimate: scheduledResetEstimate, scheduledResetEstimateThrough: scheduledResetEstimateThrough, announcementScenario: announcementScenario, suggestion: unchanged ? suggestion : nil)
    }
}

struct PublicCard: Decodable { let expiresAt: Double? }
struct AnnouncementScenario: Decodable {
    let at: Double
    let validUntil: Double
    let superseded: Bool
    var global: Bool?
    // Missing precision in an older state file is not evidence of an exact clock.
    var exact: Bool?
    var estimated: Bool?
    var retiredResetAt: Double?
    func valid(now: Double) -> Bool { (exact == true || estimated == true) && !superseded && validUntil.isFinite && at.isFinite && validUntil > now && at > now }
}


/// Why an allowance or its plan changed, as found by `src/resets.mjs`.
struct QuotaEvent: Decodable, Identifiable {
    let id: String
    let provider: String
    let kind: String
    let at: Double
    let durationMinutes: Int?
    let from: Double?
    let to: Double?
    let budgetFrom: Double?
    let budgetTo: Double?
    let count: Int?
    let expiresAt: Double?
    var resetAt: Double?
    var schedulePrecision: String?
    var scheduleEstimate: Double?
    var scheduleEstimateThrough: Double?
    var left: Double?
    var runsOutAt: Double?
    // Optional for old snapshots: an unidentifiable queued risk must not be replayed.
    var windowId: String?
    var windowResetAt: Double?

    var hasTrustworthyScheduleEvent: Bool {
        if kind == "schedule-missed" { return schedulePrecision == "exact" }
        if kind == "schedule-cancelled" { return ["exact", "by"].contains(schedulePrecision ?? "") }
        return true
    }

    private var name: String { ["codex": "Codex", "claude": "Claude", "antigravity": "Antigravity", "gemini": "Gemini"][provider] ?? provider }

    /// A line in the provider's own detail, which already says its name.
    func title(now: Double) -> String {
        switch kind {
        case "natural": return "到点重置了"
        case "announced": return provider == "codex" ? "Tibo 重置了额度" : "官方重置了额度"
        case "card": return "用重置券恢复了"
        case "card-likely": return "应该是用了重置券"
        case "card-added": return "多了一张重置券"
        case "card-announced": return "官方发了重置券"
        case "announcement": return provider == "codex" ? "Tibo 宣布重置额度" : "官方宣布重置额度"
        case "scheduled":
            if schedulePrecision == "exact", let at = resetAt, at.isFinite, at > now {
                return "\(name) 预计 \(resetClock(at, now: now))重置"
            }
            return "\(name) 重置预告：" + (scheduleText(resetAt, precision: schedulePrecision, estimate: scheduleEstimate, through: scheduleEstimateThrough, now: now) ?? "时间未定")
        case "schedule-missed": return "预告的重置还没到账"
        case "schedule-cancelled": return "重置预告取消了"
        case "depleting": return durationMinutes == 10080 ? "\(name) 周额预计不足" : "\(name) 预计提前用完"
        case "low": return "\(name) 只剩 \(percent(left ?? 0))"
        case "empty": return "\(name) \(durationMinutes.map(durationName) ?? "")额度用完了"
        case "card-expiring": return "\(name) 重置券快到期了"
        case "public-card-expiring": return "\(name) 官方重置券快到期了"
        default: return (to ?? 0) >= 95 ? "额度提前重置了" : "额度变多了"
        }
    }

    /// Keep the capsule for meaningful changes; smaller corrections remain in detail.
    var isMajorNotice: Bool {
        guard hasTrustworthyScheduleEvent else { return false }
        if ["natural", "early", "announced", "card", "card-likely"].contains(kind) {
            return (to ?? 0) >= 95 || (to ?? 0) - (from ?? 0) >= 20
        }
        return ["low", "empty", "depleting", "card-expiring", "card-added", "card-announced",
                "announcement", "scheduled", "schedule-missed", "schedule-cancelled"].contains(kind)
    }

    /// The allowance came back, which is worth a cheer. A five-hour window on schedule never gets an event.
    var isReset: Bool {
        ["natural", "early", "announced", "card", "card-likely"].contains(kind) && (to ?? 0) >= 95
    }

    /// One line for the menu bar: what happened, then why.
    func notice(now: Double) -> String {
        let name = provider == "antigravity" ? "Anti" : self.name
        switch kind {
        case "natural": return "\(name) 回满了，到点重置"
        case "announced": return provider == "codex" ? "Codex 回满了，Tibo 重置" : "\(name) 回满了，官方重置"
        case "card": return "\(name) 回满了，用了重置券"
        case "card-likely": return "\(name) 回满了，应该是用了重置券"
        case "card-added": return "\(name) 多了一张重置券"
        case "card-announced": return "\(name) 官方发了重置券"
        case "announcement": return (provider == "codex" ? "Tibo " : "官方") + "宣布重置 \(name)，等到账"
        case "scheduled":
            if schedulePrecision == "exact", let at = resetAt, at.isFinite, at > now {
                return "\(name) 预计 \(resetClock(at, now: now))重置"
            }
            return "\(name) 重置预告：" + (scheduleText(resetAt, precision: schedulePrecision, estimate: scheduleEstimate, through: scheduleEstimateThrough, now: now) ?? "时间未定")
        case "schedule-missed": return "\(name) 预告的重置还没到"
        case "schedule-cancelled": return "\(name) 的重置预告取消了"
        case "depleting":
            return durationMinutes == 10080 ? "\(name) 周额按日均预计不足" :
                "\(name) 预计提前用完" + (runsOutAt.map { "，约 \(countdown($0, now: now))" } ?? "")
        case "low":
            return "\(name) 只剩 \(percent(left ?? 0))" + (durationMinutes == 10080 ? "" : (runsOutAt.map { "，约 \(countdown($0, now: now))用完" } ?? ""))
        case "empty":
            let length = durationMinutes.map(durationName) ?? "额度"
            return "\(name) \(length)用完了" + (resetAt.map { "，\(countdown($0, now: now))恢复" } ?? "")
        case "card-expiring", "public-card-expiring":
            return "\(name) 重置券" + (expiresAt.map { " " + countdown($0, now: now) + "到期" } ?? "快到期了")
        default: return isReset ? "\(name) 提前回满了" : "\(name) 额度变多了"
        }
    }
}

struct Snapshot: Decodable {
    let updatedAt: Double
    let providers: [Provider]
    let events: [QuotaEvent]?
    let resetSignal: ResetSignal?
    /// Only in the state files used for looking at the app.
    var failure: String?

    /// Revalidate the exact quota window and cycle, then render current values rather than a frozen message.
    func currentNotice(_ event: QuotaEvent, now: Double) -> QuotaEvent? {
        guard primaryQuotaEvent(event), event.isMajorNotice, event.at <= now, event.at > now - 6 * 3600000 else { return nil }
        let provider = providers.first { $0.id == event.provider && $0.status == "live" }?.primaryScoped(now: now)
        let fresh = provider?.windows.filter { window in
            guard let observed = window.observedAt else { return false }
            return observed <= now && now - observed < 15 * 60000 && window.resetAt > now &&
                   (0...100).contains(window.remaining)
        } ?? []
        switch event.kind {
        case "low", "empty", "depleting":
            guard let id = event.windowId, let cycle = event.windowResetAt, cycle > now,
                  let w = fresh.first(where: { $0.id == id && $0.durationMinutes == event.durationMinutes &&
                      abs($0.resetAt - cycle) <= 120000 }) else { return nil }
            let plan = w.plan
            let eta = plan?.eta
            let trusted = plan?.state == "depleting" && plan?.confidence == "medium" &&
                (w.durationMinutes != 10080 || (plan?.dailyRate.map { (0...100).contains($0) } == true &&
                    plan?.projectedRemainingAtReset.map { $0 >= -700 && $0 < 0 } == true)) &&
                plan?.deadline == w.resetAt && eta.map { $0 > now && $0 < w.resetAt } == true
            switch event.kind {
            case "low": guard w.remaining > 0 && w.remaining <= 15 else { return nil }
            case "empty": guard w.remaining == 0 else { return nil }
            default:
                guard w.remaining > 15 && trusted else { return nil }
                if let scenario = provider?.announcementScenario, scenario.global == true, scenario.exact == true,
                   provider?.id == "codex", w.durationMinutes == 10080, scenario.valid(now: now),
                   let eta, eta >= scenario.at { return nil }
            }
            var updated = event
            updated.left = w.remaining
            updated.resetAt = w.resetAt
            updated.runsOutAt = trusted ? eta : nil
            return updated
        case "scheduled":
            // An expired cached schedule must not replay as an impending reset.
            guard let reset = event.resetAt, reset.isFinite, reset > now else { return nil }
            if event.provider == "codex" {
                guard let provider, provider.scheduledReset == reset, provider.announcementScenario?.superseded != true,
                      !(provider.announcementScenario?.estimated == true && (provider.scheduledResetEstimateThrough ?? provider.announcementScenario!.at) <= now) else {return nil}
            }
            return event
        case "card-expiring":
            guard let bank = provider?.bankPlan, let expires = bank.expiresAt,
                  !fresh.isEmpty && bank.count > 0 && expires == event.expiresAt && expires > now else { return nil }
            return event
        default: return event
        }
    }

    func primaryScoped(now: Double) -> Snapshot {
        let scoped = providers.map { $0.primaryScoped(now: now) }
        let anti = scoped.first { $0.id == "antigravity" }
        let original = providers.first { $0.id == "antigravity" }
        let migrated = anti?.windows.count != original?.windows.count
        let gemini = scoped.first { $0.id == "gemini" }
        let geminiEligible = gemini?.status == "live" && Set(gemini?.windows.compactMap(\.durationMinutes) ?? []).isSuperset(of: [300,10080])
        let eligible = anti?.status == "live" && Set(anti?.windows.compactMap(\.durationMinutes) ?? []).isSuperset(of: [300,10080])
        let clean = scoped.map { p -> Provider in
            var result = p
            if p.suggestion?.provider == "antigravity" && (migrated || !eligible) || p.suggestion?.provider == "gemini" && !geminiEligible { result.suggestion = nil }
            return result
        }
        return Snapshot(updatedAt: updatedAt, providers: clean, events: events?.filter(primaryQuotaEvent), resetSignal: resetSignal, failure: failure)
    }

    static var directory: URL? {
        // A widget runs in a sandbox, where its default home is the container.
        guard let account = getpwuid(getuid()), let home = account.pointee.pw_dir else { return nil }
        return URL(fileURLWithPath: String(cString: home))
            .appendingPathComponent("Library/Application Support/QuotaGlass")
    }

    static func load() -> Snapshot? {
        guard let directory, let data = try? Data(contentsOf: directory.appendingPathComponent("state.json")) else { return nil }
        return try? JSONDecoder().decode(Snapshot.self, from: data).primaryScoped(now: Date().timeIntervalSince1970 * 1000)
    }
}

struct ResetSignal: Decodable {
    struct Schedule: Decodable { let at: Double }
    let scheduled: Schedule?
}

let providerIDs = ["codex", "claude", "antigravity", "gemini"]
let geminiPlaceholder = Provider(id: "gemini", name: "Gemini", status: "unavailable", windows: [], bankPlan: nil)
let placeholderProviders = [("codex", "Codex"), ("claude", "Claude Code"), ("antigravity", "Antigravity")].map {
    Provider(id: $0.0, name: $0.1, status: "unavailable", windows: [], bankPlan: nil)
}

/// At most three dials. A connected provider wins over an empty placeholder;
/// the chosen hidden provider only loses a place when all four are connected.
func visibleProviderIDs(_ readings: [Reading], showsAll: Bool, hidden: String, including: String? = nil) -> [String] {
    let connected = readings.filter(\.isConnected).map(\.id)
    let all = readings.map(\.id)
    if connected.count >= 4 {
        var excluded = providerIDs.contains(hidden) ? hidden : "claude"
        if including == excluded {
            // An explicitly opened hidden detail is visible in the popup only;
            // the user's saved desktop choice is never changed.
            excluded = connected.contains("claude") && including != "claude"
                ? "claude" : connected.last(where: { $0 != including }) ?? excluded
        }
        return Array(connected.filter { $0 != excluded }.prefix(3))
    }
    if showsAll || connected.isEmpty {
        let placeholders = all.filter { !connected.contains($0) }
        let selected = Set((connected + placeholders).prefix(3))
        return all.filter { selected.contains($0) }
    }
    return connected
}

func durationName(_ minutes: Int) -> String {
    if minutes % 1440 == 0 { return "\(minutes / 1440) 天" }
    if minutes % 60 == 0 { return "\(minutes / 60) 小时" }
    return "\(minutes) 分钟"
}

func percent(_ value: Double) -> String { "\(Int(value.rounded()))%" }
func budgetPercent(_ value:Double)->String {
    guard value.isFinite else {return "—"}
    let tenths=Int((max(0,value)*10).rounded())
    return tenths%10 == 0 ? "\(tenths/10)%" : "\(tenths/10).\(tenths%10)%"
}


/// How long until `ms`, the way a countdown reads.
func countdown(_ ms: Double, now: Double) -> String {
    let minutes = max(1, Int(((ms - now) / 60000).rounded(.up)))
    let days = minutes / 1440, hours = minutes % 1440 / 60
    if days > 0 { return hours > 0 ? "\(days) 天 \(hours) 小时后" : "\(days) 天后" }
    if hours > 0 { return minutes % 60 > 0 ? "\(hours) 小时 \(minutes % 60) 分钟后" : "\(hours) 小时后" }
    return "\(minutes) 分钟后"
}

/// The same to the nearest day, hour or minute, for the narrow rows under a dial.
func shortCountdown(_ ms: Double, now: Double) -> String {
    let minutes = max(1, ((ms - now) / 60000).rounded(.up))
    if minutes < 60 { return "\(Int(minutes)) 分钟后" }
    let hours = (minutes / 60).rounded()
    return hours < 24 ? "\(Int(hours)) 小时后" : "\(Int((minutes / 1440).rounded())) 天后"
}

func ago(_ ms: Double, now: Double) -> String {
    let minutes = Int((now - ms) / 60000)
    if minutes < 1 { return "刚刚" }
    if minutes < 60 { return "\(minutes) 分钟前" }
    return minutes < 1440 ? "\(minutes / 60) 小时前" : "\(minutes / 1440) 天前"
}

/// One window on a dial: a ring of marks and its three lines of text.
struct Hand: Equatable {
    let id: String
    let remaining: Double?
    let value: String
    let title: String
    let caption: String
    var targetReserve: Double?
    var planPressure = false
}

/// One provider. Its longest window is the outer ring, a shorter one goes inside.
struct Dial: Equatable {
    let provider: String
    let hands: [Hand]
    var isStale = false

    /// What the figure in the middle shows: the window with the least left.
    var tightest: Hand { hands.min { ($0.remaining ?? 101) < ($1.remaining ?? 101) }! }

    /// Hours, minutes and seconds from left to right, for the hidden clock.
    static func clock(_ date: Date, on providers: [String]) -> [Dial] {
        zip(zip(clockHands(date), ["时", "分", "秒"]), providers).map { hand, provider in
            Dial(provider: provider, hands: [Hand(
                id: provider + "-clock", remaining: hand.0.share * 100, value: hand.0.text, title: hand.1, caption: ""
            )])
        }
    }
}

/// Where a ring sits on its dial. The inner one has shorter marks, so both stay apart.
struct Ring {
    let radius: Double
    let scale: Double
    /// As a gauge it has less room for marks, so one in every so many merges with its neighbor.
    let gaugeRadius: Double
    let merging: Int
    static let outer = Ring(radius: 52, scale: 0.95, gaugeRadius: 52, merging: 3)
    static let inner = Ring(radius: 38.5, scale: 0.75, gaugeRadius: 40.5, merging: 2)
}

/// What one provider's dial shows, and the lines under them once opened.
/// A scheduled weekly account refresh, not a balance change. Short windows and banked credits never enter this list.
struct NextReset: Equatable {
    let at: Double
    let estimated: Bool
    let label: String
}

func upcomingReset(_ provider: Provider, now: Double, calendar: Calendar = .current) -> NextReset? {
    guard ["live", "demo"].contains(provider.status), now.isFinite else { return nil }
    let weeks = provider.windows.filter { w in
        w.durationMinutes == 10080 && w.resetUnknown != true && w.resetAt.isFinite && w.resetAt > now &&
        (0...100).contains(w.remaining) && w.observedAt.map { $0.isFinite && $0 > 0 && $0 <= now && now-$0 < 15*60000 } == true
    }
    let global = provider.announcementScenario.flatMap { scenario in
        provider.id == "codex" && (scenario.global == true || scenario.estimated == true) && scenario.at.isFinite && scenario.validUntil.isFinite && scenario.valid(now: now) && weeks.count == 1 && scenario.at < weeks[0].resetAt ? scenario.at : nil
    }
    let dates = weeks.map { w -> (Double, Bool) in
        if let global { return (global, true) }
        return (w.resetAt, false)
    }
    // A known natural reset wins the tie; no announcement changes the actual balance.
    guard let first = dates.min(by: { $0.0 == $1.0 ? !$0.1 && $1.1 : $0.0 < $1.0 }) else { return nil }
    let name = ["codex":"Codex", "claude":"Claude", "antigravity":"Anti", "gemini":"Gemini"][provider.id] ?? provider.name
    let clock = resetClock(first.0, now: now, calendar: calendar)
    return NextReset(at:first.0, estimated:first.1, label:name + (first.1 ? " 预计" : " ") + clock)
}

func resetSchedule(_ readings: [Reading]) -> [String] {
    guard readings.count > 1 else { return [] }
    let entries: [(id: String, reset: NextReset)] = readings.compactMap { reading in
        guard let reset = reading.nextReset else { return nil }
        return (reading.id, reset)
    }
    let sorted = entries.sorted { a, b in
        if a.reset.at == b.reset.at { return a.id < b.id }
        return a.reset.at < b.reset.at
    }
    return sorted.map { $0.reset.label }
}

struct Reading: Identifiable {
    enum Line {
        case window(Quota)
        case group(String)
        case note(String, String)
    }

    let id: String
    let name: String
    let headline: Quota?
    let nextReset: NextReset?
    let conditionalResetAt: Double?
    let isStale: Bool
    /// Has been read at least once. Others stay out of the way.
    let isConnected: Bool
    let dial: Dial
    /// The windows on the left of the detail, everything else on the right.
    let windows: [Line]
    let notes: [Line]

    init(_ input: Provider, event inputEvent: QuotaEvent?, now: Double) {
        let provider = input.primaryScoped(now: now)
        let event = inputEvent.flatMap { primaryQuotaEvent($0) ? $0 : nil }
        id = provider.id
        name = provider.id == "claude" ? "Claude" : provider.name
        isStale = provider.status == "stale"
        isConnected = !provider.windows.isEmpty
        nextReset = upcomingReset(provider, now: now)
        conditionalResetAt = provider.windows.first(where: {$0.durationMinutes == 10080}).flatMap {conditionalHorizon(provider, window:$0, now:now)}

        let live = provider.windows.filter { $0.resetAt > now }
            .sorted { ($0.durationMinutes ?? 0) < ($1.durationMinutes ?? 0) }
        // A window about to run out matters more than one that is merely lower.
        let runningOut = live.filter { $0.runsOutAt != nil &&
            ($0.durationMinutes != 10080 || weeklyProjection(provider, window: $0, now: now).map { $0 < 0 } == true)
        }.min { $0.runsOutAt! < $1.runsOutAt! }
        headline = runningOut ?? live.min { $0.remaining < $1.remaining }

        let shortName = provider.id == "antigravity" ? "Anti" : name
        let lengths = live.reduce(into: [String]()) { names, window in
            if !names.contains(window.name) { names.append(window.name) }
        }
        // Two rings are as many as a dial can hold. The detail lists every window.
        let hands = lengths.map { length in
            // Separate pools of the same length share a ring, which follows the tighter one.
            let window = live.filter { $0.name == length }.min { $0.remaining < $1.remaining }!
            return Hand(
                id: provider.id + length, remaining: min(max(window.remaining, 0), 100),
                value: percent(window.remaining), title: length, caption: planningCaption(provider, window: window, now: now),
                targetReserve: activePace(provider, window: window, now: now)?.targetReserve,
                planPressure: activePace(provider, window: window, now: now).map { window.remaining < $0.targetReserve - 0.5 } ?? false
            )
        }
        let shorter = hands.dropLast().min { $0.remaining! < $1.remaining! }
        dial = Dial(
            provider: provider.id,
            hands: hands.isEmpty
                ? [Hand(
                    id: provider.id, remaining: nil, value: "—", title: shortName,
                    caption: provider.windows.isEmpty ? (["antigravity", "gemini"].contains(provider.id) ? "额度未知" : "未连接") : "等待更新"
                )]
                : [shorter, hands.last].compactMap { $0 },
            isStale: isStale
        )

        var windows: [Line] = [], lines: [Line] = []
        let groups = live.reduce(into: [String]()) { names, window in
            if let group = window.group, !names.contains(group) { names.append(group) }
        }
        if live.isEmpty {
            windows.append(.note(provider.windows.isEmpty
                ? Self.connectHint[provider.id] ?? "登录后会自动显示"
                : "已到重置时间，等下次更新", ""))
        } else if groups.isEmpty {
            windows = live.map(Line.window)
        } else {
            // The first pool goes on the left, any other on the right.
            for group in groups {
                let pool = [.group(group)] + live.filter { $0.group == group }.map(Line.window)
                if group == groups.first { windows += pool } else { lines += pool }
            }
        }

        let budgetWindow = groups.count > 1 ? nil : live.last
        if isStale {
            if !live.isEmpty { lines.append(.note("上次读到的数据，还没更新", "")) }
        } else {
            if let w = budgetWindow, conditionalHorizon(provider,window:w,now:now) == nil, let projection = weeklyProjection(provider, window: w, now: now) {
                lines.append(projection < 0
                    ? .note("重置前预计缺口", String(format: "约 %.1f 个百分点", -projection))
                    : .note("重置时预计剩余", percent(projection)))
                if let rate = w.plan?.dailyRate {
                    lines.append(.note("周期日均消耗", String(format: "约 %.1f%%/天", rate)))
                }
            }
            // Keep the short-window forecast independent from the weekly day-rate projection.
            if let short = live.filter({ $0.durationMinutes != 10080 && $0.runsOutAt != nil })
                .min(by: { $0.runsOutAt! < $1.runsOutAt! }), short.remaining > 0 {
                lines.append(.note(budgetWindow?.durationMinutes == 10080 ? "短窗预计用完" : "预计用完", countdown(short.runsOutAt!, now: now)))
                if let rate = recentRate(short, now: now) {
                    lines.append(.note("近况用速", String(format: "约 %.2f%%/h", rate)))
                }
            } else if budgetWindow?.durationMinutes != 10080, budgetWindow?.plan?.state == "lasts-to-reset" {
                lines.append(.note("照现在的速度", "够用到重置"))
            }
            if let w = budgetWindow, let pace = activePace(provider, window: w, now: now) {
                if pace.early { lines.append(.note("若重置，今天可用", budgetPercent(max(0,w.remaining-pace.targetReserve)))) }
                else {
                    lines.append(w.remaining < pace.targetReserve - 0.5
                        ? .note("今日已超计划", budgetPercent(pace.targetReserve-w.remaining))
                        : .note(observedDaySpend(w, pace:pace) ? "今日还可用" : "今日建议", budgetPercent(max(0,w.remaining-pace.targetReserve))))
                    lines.append(.note("今日建议留到", budgetPercent(pace.targetReserve)))
                    if !observedDaySpend(w,pace:pace) {
                        lines.append(.note("实测起点", resetClock(pace.anchorAt,now:now)))
                    }
                }
            } else if conditionalResetAt == nil,
               let w = budgetWindow, w.durationMinutes == 10080, let budget = displayBudget(provider, window: w, now: now) {
                // For a day after a reset or a new credit, the plan also says where it came from.
                let before = event?.budgetFrom.map(budgetPercent)
                lines.append(.note(
                    "今日建议", before == nil || before == budgetPercent(budget) ? budgetPercent(budget) : "\(before!) → \(budgetPercent(budget))"
                ))
            }
        }
        let observedNewCycle = provider.status == "live" && live.filter { $0.durationMinutes == 10080 }.count == 1 && (provider.announcementScenario.flatMap { scenario in
            scenario.superseded ? scenario.retiredResetAt : nil
        }.map { retired in live.contains { w in
            w.durationMinutes == 10080 && w.resetUnknown != true && abs(w.resetAt-retired)<=120000 &&
            w.observedAt.map { $0.isFinite && $0>0 && $0<=now && now-$0<15*60000 } == true && (0...100).contains(w.remaining)
        } } ?? false)
        let expiredEstimate = provider.scheduledResetEstimateThrough.map { $0<=now } == true ||
            (provider.announcementScenario?.estimated == true && (provider.scheduledResetEstimateThrough ?? provider.announcementScenario!.at)<=now)
        let publicOnly = provider.id == "codex" && (provider.announcementScenario?.superseded == true || expiredEstimate ||
            (provider.scheduledResetPrecision == "by" && provider.scheduledResetEstimate == nil))
        if let text = scheduleText(provider.scheduledReset, precision: provider.scheduledResetPrecision,
                                   estimate: expiredEstimate ? nil : provider.scheduledResetEstimate,
                                   through: expiredEstimate ? nil : provider.scheduledResetEstimateThrough, now: now) {
            lines.append(.note(publicOnly ? "公开重置预告" : "预计重置", text))
            if observedNewCycle { lines.append(.note("本账号已观察到新周期", "全局重置尚未证实")) }
            if let w = live.first(where: { $0.durationMinutes == 10080 && $0.resetUnknown != true }) {
                lines.append(.note("常规重置", resetClock(w.resetAt, now: now)))
            }
        }
        else if provider.id == "codex", provider.status == "live", let w = live.first(where: {$0.durationMinutes == 10080 && $0.resetUnknown != true}) {
            lines.append(.note("常规重置", resetClock(w.resetAt, now:now)))
        }
        if let bank = provider.bankPlan {
            let expiry = bank.expiresAt.map { $0 > now ? countdown($0, now: now) + "到期" : "已到期" } ?? "到期时间未知"
            lines.append(.note("重置券 \(bank.count) 张", expiry))
            if bank.advice == "wait-for-natural-reset" {
                lines.append(.note("重置券先留着", "等到点重置"))
            } else if let planned = bank.plannedAt {
                lines.append(.note("建议核查", planned > now ? String(countdown(planned, now: now).dropLast()) + "内" : "现在"))
            }
        }
        if let expiry = provider.publicCard?.expiresAt, expiry > now {
            lines.append(.note("官方重置券", countdown(expiry, now: now) + "到期"))
        }
        if let suggestion = provider.suggestion, suggestion.validUntil > now,
           provider.status == "live",
           let alternative = ["codex": "Codex", "claude": "Claude", "antigravity": "Anti", "gemini": "Gemini"][suggestion.provider] {
            lines.append(.note("额度紧张，可考虑 " + alternative, ""))
        }
        // Lines above already say these.
        if let event, !["low", "empty", "depleting", "scheduled", "card-announced", "card-expiring", "public-card-expiring"].contains(event.kind) {
            lines.append(.note(event.title(now: now), ago(event.at, now: now)))
        }
        self.windows = windows
        notes = lines
    }

    private static let connectHint = [
        "codex": "使用 Codex 后读取本机记录",
        "claude": "接上 Claude Code 状态栏后显示",
        "antigravity": "Gemini Models 额度未知，请打开 Antigravity 刷新",
        "gemini": "打开 Gemini 用量限额页，并在那里重新加载",
    ]
}

/// Local calendar time, not a baked-in date or timezone.
func resetClock(_ ms: Double, now: Double, calendar: Calendar = .current) -> String {
    let date = Date(timeIntervalSince1970: ms / 1000)
    let current = Date(timeIntervalSince1970: now / 1000)
    let parts = calendar.dateComponents([.month, .day, .hour, .minute], from: date)
    let hour = parts.hour ?? 0
    let clock = String(format: "%d:%02d", hour, parts.minute ?? 0)
    let today=calendar.startOfDay(for:current), resetDay=calendar.startOfDay(for:date)
    switch calendar.dateComponents([.day],from:today,to:resetDay).day ?? -1 {
    case 0: return "今天 " + clock
    case 1: return "明天 " + clock
    case 2: return "后天 " + clock
    default: return "\(parts.month ?? 0)月\(parts.day ?? 0)日 " + clock
    }
}

/// A deadline or inferred clock is not an exact appointment.
func scheduleText(_ at: Double?, precision: String?, estimate: Double?, through: Double? = nil, now: Double,
                  calendar: Calendar = .current) -> String? {
    guard let at, at.isFinite, at > now else { return nil }
    switch precision {
    case "exact": return resetClock(at, now: now, calendar: calendar)
    case "by":
        if let estimate, let through, estimate < through, through <= at {
            guard through > now else { return nil }
            let start = resetClock(estimate, now: now, calendar: calendar)
            let endDate=Date(timeIntervalSince1970:through/1000)
            let startDate=Date(timeIntervalSince1970:estimate/1000)
            let endParts=calendar.dateComponents([.hour,.minute],from:endDate)
            let end=calendar.isDate(startDate,inSameDayAs:endDate)
                ? String(format:"%d:%02d",endParts.hour ?? 0,endParts.minute ?? 0)
                : resetClock(through,now:now,calendar:calendar)
            return start + "–" + end + "（推算）"
        }
        if let estimate, estimate.isFinite, estimate > now, estimate <= at {
            return resetClock(estimate, now: now, calendar: calendar) + "（推算）"
        }
        return "最晚" + resetClock(at, now: now, calendar: calendar)
    default: return "时间未定"
    }
}

/// The day budget is based on today's real local-date slot, not the cached rolling-day estimate.
func weeklyDayBudget(_ remaining: Double, anchorAt: Double, deadline: Double, calendar: Calendar = .current) -> Double {
    if deadline-anchorAt<=24*3600000 { return remaining }
    let start = calendar.startOfDay(for: Date(timeIntervalSince1970:anchorAt/1000))
    let last = calendar.startOfDay(for: Date(timeIntervalSince1970:(deadline-1)/1000))
    return remaining / Double(max(1,(calendar.dateComponents([.day], from:start,to:last).day ?? 0)+1))
}
func observedDaySpend(_ w:Quota,pace:DailyPace)->Bool {
    guard w.durationMinutes==10080,w.resetUnknown != true,let seen=w.observedAt,
          seen>=pace.anchorAt,pace.anchorAt>=pace.dayStart,pace.anchorAt<pace.dayEnd,
          (0...100).contains(pace.anchorRemaining),w.remaining<=pace.anchorRemaining,
          abs(w.resetAt-pace.resetAt)<=120000 else {return false}
    if pace.anchorAt==pace.dayStart {return true}
    // A confirmed full weekly cycle beginning today also proves the start of
    // today's usable pool. Two arbitrarily late samples do not.
    let cycleStart=w.resetAt-7*24*3600000
    return cycleStart>=pace.dayStart && cycleStart<pace.dayEnd &&
        pace.anchorRemaining==100 && pace.anchorAt>=cycleStart-120000 && pace.anchorAt<=cycleStart+15*60000
}

/// Never revive a relaxed early budget from an older snapshot or expired scenario.
/// The next refresh will compute the baseline budget from the real account cycle.
func displayBudget(_ provider: Provider, window: Quota, now: Double) -> Double? {
    if window.durationMinutes == 10080 {
        if window.dailyPace?.early == true && activePace(provider, window: window, now: now) == nil { return nil }
        if let scenario = provider.announcementScenario, !scenario.superseded && scenario.exact != true && scenario.estimated != true { return nil }
        guard provider.status == "live", window.resetUnknown != true, (0...100).contains(window.remaining),
              window.resetAt.isFinite, window.resetAt>now, let seen=window.observedAt,
              seen>0, seen<=now, now-seen<15*60000,
              Calendar.current.isDate(Date(timeIntervalSince1970:seen/1000),inSameDayAs:Date(timeIntervalSince1970:now/1000)) else {return nil}
        return weeklyDayBudget(window.remaining,anchorAt:now,deadline:window.resetAt)
    }
    guard let budget = window.plan?.budgetToday, budget.isFinite else { return nil }
    return budget
}

/// The compact line replaces only the weekly clock; account countdown stays in detail.
func conditionalHorizon(_ provider: Provider, window: Quota, now:Double) -> Double? {
    guard provider.id == "codex", provider.status == "live", window.durationMinutes == 10080, window.resetUnknown != true,
          let seen=window.observedAt, seen<=now, now-seen<15*60000, let s=provider.announcementScenario, s.valid(now:now), s.at<window.resetAt else {return nil}
    return s.at
}
func activePace(_ provider: Provider, window: Quota, now: Double) -> DailyPace? {
    guard provider.status == "live", window.durationMinutes == 10080,
          let observed = window.observedAt, observed <= now, now-observed < 15*60000,
          let p = window.dailyPace, (0...100).contains(p.targetReserve),
          p.anchorAt >= p.dayStart, observed >= p.dayStart, observed >= p.anchorAt,
          (0...100).contains(window.remaining),
          abs(window.resetAt-p.resetAt)<=120000, window.resetAt>now else { return nil }
    let clock = Calendar.current, date = Date(timeIntervalSince1970: now/1000)
    let start = clock.startOfDay(for: date)
    guard let end = clock.date(byAdding:.day,value:1,to:start),
          p.dayStart == start.timeIntervalSince1970*1000, p.dayEnd == end.timeIntervalSince1970*1000 else { return nil }
    let scenario = provider.announcementScenario
    let early = conditionalHorizon(provider,window:window,now:now) != nil
    guard p.early == early, !early || abs(p.horizon-scenario!.at)<=120000 else { return nil }
    return p
}
func compactResetClock(_ at: Double, now: Double, calendar: Calendar = .current) -> String {
    resetClock(at,now:now,calendar:calendar)
}
/// Positive reserve (or signed shortage) at the confirmed weekly reset.
func weeklyProjection(_ provider: Provider, window: Quota, now: Double) -> Double? {
    guard provider.status == "live", window.durationMinutes == 10080, window.resetUnknown != true,
          window.resetAt > now, let seen = window.observedAt, seen <= now, now-seen < 15*60000,
          let plan = window.plan, plan.deadline == window.resetAt,
          let rate = plan.dailyRate, rate.isFinite, (0...100).contains(rate),
          let projected = plan.projectedRemainingAtReset, projected.isFinite,
          (0...100).contains(window.remaining), projected >= -700, projected <= window.remaining else { return nil }
    return projected
}
func planningCaption(_ provider: Provider, window: Quota, now: Double) -> String {
    let countdown = window.resetUnknown == true ? "重置时间未知" : (window.durationMinutes == 10080 ? resetClock(window.resetAt,now:now) : shortCountdown(window.resetAt, now: now))
    guard provider.status == "live", window.durationMinutes == 10080,
          let seen = window.observedAt, seen <= now, now-seen < 15*60000 else { return countdown }
    if let at=conditionalHorizon(provider,window:window,now:now) { return "预计" + compactResetClock(at,now:now) }
    guard let budget = displayBudget(provider, window: window, now: now) else { return countdown }
    let pace=activePace(provider,window:window,now:now)
    let pressure=pace.map {window.remaining < $0.targetReserve-0.5} ?? false
    let available=pace.map {max(0,window.remaining-$0.targetReserve)} ?? budget
    let caption = pace.map { observedDaySpend(window,pace:$0) } == true ? "今日可用 " : "今日建议 "
    // One message per row. The projected balance and the reserve stay in the detail.
    if window.remaining <= 0 { return countdown }
    if pressure { return "今日超计划" }
    if let projected = weeklyProjection(provider, window: window, now: now), projected < 0 { return "可能不够用" }
    // When all of it may be used today, the balance beside this already says so.
    return budgetPercent(available) == budgetPercent(window.remaining) ? countdown : caption + budgetPercent(available)
}
func recentRate(_ q: Quota, now: Double) -> Double? {
    guard let at = q.observedAt, at <= now, now-at < 15*60000,
          q.plan?.confidence == "medium", let eta = q.plan?.eta, eta > now,
          q.remaining > 0 else { return nil }
    let r = q.remaining * 3600000 / (eta-at)
    return r.isFinite ? r : nil
}

/// When the numbers of `provider` were true, which can be well before the last look at them.
func updatedText(_ snapshot: Snapshot?, provider: String, now: Double) -> String {
    guard let snapshot else { return "正在读取额度" }
    let read = snapshot.providers.first { $0.id == provider }?.windows.compactMap(\.observedAt).max()
    let minutes = Int((now - (read ?? snapshot.updatedAt)) / 60000)
    if minutes < 1 { return "刚刚更新" }
    return minutes < 60 ? "\(minutes) 分钟前更新" : "\(minutes / 60) 小时前更新"
}

/// Hours, minutes and seconds as shares of a dial.
func clockHands(_ date: Date) -> [(share: Double, text: String)] {
    let time = Calendar.current.dateComponents([.hour, .minute, .second], from: date)
    let hour = time.hour ?? 0, minute = time.minute ?? 0, second = time.second ?? 0
    return [
        (Double(hour % 12 * 60 + minute) / 720, String(format: "%02d", hour)),
        (Double(minute) / 60, String(format: "%02d", minute)),
        (Double(second) / 60, String(format: "%02d", second)),
    ]
}

/// Fixed metrics, so the panel and its contents can grow together.
enum Metrics {
    static let radius = 29.0
    static let margin = 22.0
    static let gap = 18.0
    static let detailHeader = 44.0
    static let line = 24.0
    static let detailBottom = 22.0
    /// From the rim of the glass to the well with the detail.
    static let well = 9.0
    static let failure = 28.0

    /// Next to each other if there is room for it.
    static func detail(_ reading: Reading, width: Double) -> Double {
        let windows = reading.windows.count, notes = reading.notes.count
        return detailHeader + Double(isWide(width) ? max(windows, notes) : windows + notes) * line + detailBottom
    }

    static func isWide(_ width: Double) -> Bool { width > 500 }
}

/// How the rings dress up on a day worth marking. The lit share and its color are always the quota's; what a day adds hangs
/// around the ring or bends its marks.
struct Festival {
    /// What hangs around the ring, and flies about when the card is shaken.
    enum Charm {
        case bulb, glint, heart, coin, snow, mark, glyphs(String)
        /// The drawings of this day, each in its turn.
        case drawn(String)
    }
    enum Crown { case star, ears, moon, drawn(String) }
    enum Shape {
        case ring, heart, crescent, wave
        /// Every nth mark is longer.
        case rays(Int)
        /// Each mark is as long as its digit.
        case digits(String)
    }

    let name: String
    var palette: [Int] = []
    /// Eight of these around the ring, in the palette's colors.
    var hangs: Charm?
    var crown: Crown?
    var hasSnow = false
    var shape = Shape.ring
    var reversed = false
    /// What a shaken card is full of. An ordinary day has the marks of its own dials.
    var shaken = Charm.mark

    /// Everything is in place this long after opening, and then rests.
    static let playTime = 2.4

    static func on(_ date: Date, allFull: Bool) -> Festival? {
        let day = Calendar(identifier: .gregorian).dateComponents([.year, .month, .day, .hour, .weekday], from: date)
        let lunar = Calendar(identifier: .chinese)
        let moon = lunar.dateComponents([.month, .day], from: date)
        let tomorrow = lunar.dateComponents([.month, .day], from: date.addingTimeInterval(86400))

        if tomorrow.month == 1, tomorrow.day == 1 { return newYearsEve }
        if moon.isLeapMonth != true {
            switch (moon.month, moon.day) {
            case (1, 1): return springFestival
            case (1, 15): return drawn("元宵")
            case (5, 5): return drawn("端午", shape: .wave)
            case (7, 7): return Festival(name: "七夕", palette: [0xFF7AB8, 0xC89BFF], shape: .heart, shaken: .heart)
            case (8, 15): return drawn("中秋", shape: .crescent)
            case (9, 9): return Festival(name: "重阳", palette: [0xFFB52E, 0xFFDD66], shape: .rays(2), shaken: .coin)
            default: break
            }
        }
        if let moving = moving(day) { return moving }
        switch (day.month, day.day) {
        case (1, 1): return drawn("元旦")
        case (2, 14): return Festival(name: "情人节", palette: [0xFF4D7D, 0xFF9DB8], shape: .heart, shaken: .heart)
        case (3, 14): return Festival(name: "π 日", palette: [0xFFFFFF, 0x9FD8FF], shape: .digits(pi), shaken: .glyphs(pi))
        case (4, 1): return Festival(name: "愚人节", palette: [0xFFFFFF, 0xFFD24D], reversed: true, shaken: .glyphs("??!"))
        case (5, 1): return Festival(name: "劳动节", palette: [0xFFC02E, 0xFFE27A], shape: .rays(6), shaken: .coin)
        case (6, 1): return drawn("儿童节", shape: .wave)
        case (10, 1): return drawn("国庆")
        case (10, 24): return Festival(name: "10 月 24 日", palette: [0x3BE37E], shape: .digits(bits), shaken: .glyphs("01"))
        case (10, 31): return Festival(name: "万圣节", palette: [0xFF8A1F, 0xA45BFF], crown: .ears, shaken: .bulb)
        case (12, 24), (12, 25):
            return Festival(
                name: "圣诞", palette: [0xFFD24D, 0xFF5A52, 0x3DDC7C, 0x5AA9FF], hangs: .bulb, crown: .star, hasSnow: true, shaken: .snow
            )
        case (12, 31): return drawn("12 月 31 日")
        default: break
        }
        if allFull {
            return Festival(
                name: "三家都满格", palette: [0xFF6B6B, 0xFFB04D, 0xFFE45C, 0x5FE08C, 0x5CC8FF, 0xB58CFF], hangs: .bulb, shaken: .bulb
            )
        }
        if (2..<5).contains(day.hour ?? 12) { return Festival(name: "深夜", palette: [0xC4CCFF, 0xFFFFFF], crown: .moon, shaken: .glint) }
        return nil
    }

    /// A day with drawings of its own. See `docs/art`.
    private static func drawn(_ name: String, shape: Shape = .ring) -> Festival {
        Festival(name: name, hangs: .drawn(name), crown: .drawn(name), shape: shape, shaken: .drawn(name))
    }

    /// Days that fall on another date each year.
    private static func moving(_ today: DateComponents) -> Festival? {
        guard let year = today.year, let month = today.month, let day = today.day, let weekday = today.weekday else { return nil }
        // Sunday is 1. In Beijing, whatever the time zone here; holds for this century.
        let y = year - 2000, solstice = (y * 2422 + 219_400) / 10_000 - y / 4
        switch (month, weekday, (day - 1) / 7) {
        case (5, 1, 1): return drawn("母亲节")
        case (6, 1, 2): return drawn("父亲节")
        case (11, 5, 3): return drawn("感恩节")
        case (12, _, _) where (2026..<2100).contains(year) && day == solstice: return drawn("冬至")
        case (3...4, 1, _) where month * 100 + day == easter(year):
            return drawn("复活节")
        default: return nil
        }
    }

    /// Easter Sunday of the western churches, as month and day.
    private static func easter(_ year: Int) -> Int {
        let a = year % 19, b = year / 100, c = year % 100
        let h = (19 * a + b - b / 4 - (b - (b + 8) / 25 + 1) / 3 + 15) % 30
        let l = (32 + 2 * (b % 4) + 2 * (c / 4) - h - c % 4) % 7
        let n = h + l - 7 * ((a + 11 * h + 22 * l) / 451) + 114
        return n / 31 * 100 + n % 31 + 1
    }

    /// An ordinary day.
    static let none = Festival(name: "")
    static let newYearsEve = drawn("除夕")
    static let springFestival = drawn("春节")
    private static let pi = "314159265358979323846264338327950288419716939937510582097494459230781640"
    /// "1024" in ASCII, where a one is a long mark.
    private static let bits = "00110001001100000011001000110100".map { $0 == "1" ? "8" : "1" }.joined()

    /// Seventy-two evenly spaced points around a heart, clockwise from its notch.
    private static let heart: [CGPoint] = {
        let outline = (0...720).map { step -> CGPoint in
            let turn = Double(step) / 720 * 2 * .pi
            let x: Double = 16 * pow(sin(turn), 3)
            var y: Double = 13 * cos(turn) + 2.5
            y -= 5 * cos(2 * turn)
            y -= 2 * cos(3 * turn)
            y -= cos(4 * turn)
            return CGPoint(x: x * 2.7, y: y * -2.7)
        }
        var lengths = [0.0]
        for (a, b) in zip(outline, outline.dropFirst()) { lengths.append(lengths.last! + Double(hypot(b.x - a.x, b.y - a.y))) }
        return (0..<72).map { index in
            let goal = lengths.last! * Double(index) / 72
            return outline[lengths.firstIndex { $0 >= goal } ?? 0]
        }
    }()

    /// How much brighter a mark is while the light passes it. `strength` fades it in and out.
    func glow(_ index: Int, phase: Double, strength: Double) -> Double {
        guard strength > 0 else { return 0 }
        let behind = phase * 44 - Double(index)
        return behind < 0 ? 0 : strength * 0.6 * max(0, 1 - behind / 20)
    }

    /// Both ends of a mark, from the ring's center with y pointing down. `lead` is 1 for the leading mark.
    /// `opening` unrolls the ring into a gauge: some marks merge with a neighbor, and those passing the bottom fade.
    func mark(
        _ index: Int, on ring: Ring, opening: Double, lead: Double, phase: Double, strength: Double
    ) -> (inner: CGPoint, outer: CGPoint, opacity: Double) {
        var turn = Double(index) / 72 * 2 * .pi * (reversed ? -1 : 1)
        let size = ring.scale
        var outer = ring.radius, length = 8.5 + 2.5 * lead
        var heart: (inner: CGPoint, outer: CGPoint)?
        switch shape {
        case .ring: break
        case .heart:
            let full = Self.heart[index]
            let point = CGPoint(x: full.x * ring.radius / 42, y: full.y * ring.radius / 42)
            let scale = 1 - (7 + 2.5 * lead) * size / Double(hypot(point.x, point.y))
            heart = (CGPoint(x: point.x * scale, y: point.y * scale), point)
        case .crescent: length = 4 + 9 * (1 + cos(turn - 1.25 * .pi)) / 2 + 2.5 * lead
        case .wave:
            outer += size * sin(turn * 6 - phase)
        case .rays(let every):
            if index % every == 0 { outer += 3 * size; length += 3 }
        case .digits(let digits):
            let digit = digits.utf8.dropFirst(index % digits.utf8.count).first ?? 48
            outer += 1
            length = 4 + Double(digit - 48) + 1.5 * lead
        }

        var opacity = 1.0
        if opening > 0 {
            let merges = index % ring.merging == ring.merging - 1
            let place = index - index / ring.merging - (merges ? 1 : 0), count = 72 - 72 / ring.merging
            let open = (-105 + 210 * Double(place) / Double(count - 1)) * .pi / 180
            turn += (open - turn) * opening
            outer += (ring.gaugeRadius - ring.radius) * opening
            let degrees = (turn * 180 / .pi).truncatingRemainder(dividingBy: 360)
            let around = degrees < 0 ? degrees + 360 : degrees
            let low = max(0, min(1, (around - 104) / 18, (256 - around) / 18))
            opacity = (merges ? 1 - opening : 1) * (1 - low * min(1, opening * 4))
        }
        let inner = outer - length * size
        let from = CGPoint(x: inner * sin(turn), y: -inner * cos(turn)), to = CGPoint(x: outer * sin(turn), y: -outer * cos(turn))
        guard let heart else { return (from, to, opacity) }
        // Marks crowd toward the tip, so every other one there steps aside.
        if index % 2 == 1, abs(index - 36) <= (ring.merging == 2 ? 8 : 5) { opacity *= opening }
        func between(_ a: CGPoint, _ b: CGPoint) -> CGPoint {
            CGPoint(x: a.x + (b.x - a.x) * opening, y: a.y + (b.y - a.y) * opening)
        }
        return (between(heart.inner, from), between(heart.outer, to), opacity)
    }
}
