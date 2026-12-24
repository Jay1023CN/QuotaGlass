import Foundation

struct Plan: Decodable {
    let state: String
    let conditional: Bool?
    let eta: Double?
    let budgetToday: Double?
}

struct Quota: Decodable, Identifiable {
    let id: String
    let label: String
    let remaining: Double
    let resetAt: Double
    let durationMinutes: Int?
    let group: String?
    let plan: Plan?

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

struct Provider: Decodable, Identifiable {
    let id: String
    let name: String
    let status: String
    let windows: [Quota]
    let bankPlan: BankPlan?
    var publicCard: PublicCard?
}

struct PublicCard: Decodable { let expiresAt: Double? }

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
    let resetAt: Double?
    let left: Double?
    let runsOutAt: Double?

    private var name: String { ["codex": "Codex", "claude": "Claude"][provider] ?? "Antigravity" }

    func title(now: Double) -> String {
        switch kind {
        case "natural": return "\(name) 到点重置了"
        case "announced": return provider == "codex" ? "Tibo 重置了 Codex 额度" : "官方重置了 \(name) 额度"
        case "card": return "已用重置券，\(name) 额度恢复"
        case "card-likely": return "\(name) 额度恢复，应该是用了重置券"
        case "card-added": return "\(name) 多了一张重置券"
        case "card-announced": return "\(name) 发了重置券"
        case "announcement": return provider == "codex" ? "Tibo 宣布重置 Codex 额度" : "官方宣布重置 \(name) 额度"
        case "scheduled": return "Codex 预计\(clock(resetAt ?? now, now: now)) 重置"
        case "schedule-missed": return "预告的重置还没到账"
        case "schedule-cancelled": return "Codex 的重置预告取消了"
        case "low": return "\(name) 只剩 \(percent(left ?? 0))"
        case "empty": return "\(name) \(durationMinutes.map(durationName) ?? "")额度用完了"
        case "card-expiring": return "\(name) 重置券快到期了"
        case "public-card-expiring": return "\(name) 官方重置券快到期了"
        default: return (to ?? 0) >= 95 ? "\(name) 额度提前重置了" : "\(name) 额度变多了"
        }
    }

    func body(now: Double) -> [String] {
        var lines: [String] = []
        switch kind {
        case "announcement": lines.append("你的账户更新后，会重新规划用量")
        case "card-announced":
            lines.append("符合条件的账户可以使用")
            if let expiresAt { lines.append(clock(expiresAt, now: now) + " 到期") }
        case "card-added":
            if let expiresAt { lines.append(clock(expiresAt, now: now) + " 到期") }
        case "scheduled": lines.append("来自公告，以账户实际重置为准")
        case "schedule-missed", "schedule-cancelled": lines.append("已按原来的重置时间安排用量")
        case "low":
            if let runsOutAt { lines.append("照现在的速度，\(clock(runsOutAt, now: now)) 用完") }
            if let resetAt { lines.append(clock(resetAt, now: now) + " 重置") }
        case "empty": if let resetAt { lines.append(clock(resetAt, now: now) + " 恢复") }
        case "card-expiring", "public-card-expiring":
            if let expiresAt { lines.append(clock(expiresAt, now: now) + " 到期") }
            lines.append(kind == "card-expiring" ? "需要你手动使用，过期作废" : "符合条件的话，记得去用")
        default: break
        }
        if let from, let to {
            lines.append("\(durationMinutes.map(durationName) ?? "")额度 \(percent(from)) → \(percent(to))")
        }
        if let budgetFrom, let budgetTo, percent(budgetFrom) != percent(budgetTo) {
            lines.append("今天建议用量 \(percent(budgetFrom)) → \(percent(budgetTo))")
        }
        return Array(lines.prefix(2))
    }
}

struct ResetSignal: Decodable {
    struct Schedule: Decodable { let at: Double }
    let scheduled: Schedule?
}

struct Snapshot: Decodable {
    let updatedAt: Double
    let providers: [Provider]
    let resetSignal: ResetSignal?
    let events: [QuotaEvent]?
    /// Only in the state files used for looking at the app.
    var failure: String?
}

let placeholderProviders = [("codex", "Codex"), ("claude", "Claude Code"), ("antigravity", "Antigravity")].map {
    Provider(id: $0.0, name: $0.1, status: "unavailable", windows: [], bankPlan: nil)
}

func durationName(_ minutes: Int) -> String {
    if minutes % 1440 == 0 { return "\(minutes / 1440) 天" }
    if minutes % 60 == 0 { return "\(minutes / 60) 小时" }
    return "\(minutes) 分钟"
}

func percent(_ value: Double) -> String { "\(Int(value.rounded()))%" }

func clock(_ ms: Double, now: Double) -> String {
    var calendar = Calendar(identifier: .gregorian)
    calendar.firstWeekday = 2
    let date = Date(timeIntervalSince1970: ms / 1000), today = Date(timeIntervalSince1970: now / 1000)
    let formatter = DateFormatter()
    formatter.locale = Locale(identifier: "zh_CN")
    formatter.dateFormat = "HH:mm"
    let time = formatter.string(from: date)
    switch calendar.dateComponents([.day], from: calendar.startOfDay(for: today), to: calendar.startOfDay(for: date)).day ?? 0 {
    case 0: return "今天 " + time
    case 1: return "明天 " + time
    case 2...7:
        let weekday = ["日", "一", "二", "三", "四", "五", "六"][calendar.component(.weekday, from: date) - 1]
        let sameWeek = calendar.isDate(date, equalTo: today, toGranularity: .weekOfYear)
        return (sameWeek ? "周" : "下周") + weekday + " " + time
    default:
        formatter.dateFormat = "M月d日"
        return formatter.string(from: date)
    }
}

/// How long until `ms`, the way a countdown reads.
func countdown(_ ms: Double, now: Double) -> String {
    let minutes = max(1, Int(((ms - now) / 60000).rounded(.up)))
    let days = minutes / 1440, hours = minutes % 1440 / 60
    if days > 0 { return hours > 0 ? "\(days) 天 \(hours) 时后" : "\(days) 天后" }
    if hours > 0 { return minutes % 60 > 0 ? "\(hours) 时 \(minutes % 60) 分后" : "\(hours) 时后" }
    return "\(minutes) 分后"
}

/// One ring with its three lines of text.
struct Dial {
    let id: String
    let provider: String
    let remaining: Double?
    let value: String
    let title: String
    let caption: String
    var isStale = false

    /// Hours, minutes and seconds, for the hidden clock.
    static func clock(_ date: Date) -> [Dial] {
        zip(clockHands(date), [("codex", "时"), ("claude", "分"), ("antigravity", "秒")]).map { hand, place in
            Dial(
                id: place.0 + "-clock", provider: place.0, remaining: hand.share * 100,
                value: hand.text, title: place.1, caption: ""
            )
        }
    }
}

/// What one provider's rings show, and the lines under them once opened.
struct Reading: Identifiable {
    enum Line {
        case window(Quota)
        case group(String)
        case note(String, String)
    }

    let id: String
    let name: String
    let headline: Quota?
    let isStale: Bool
    /// One ring for each length of window.
    let dials: [Dial]
    /// The windows on the left of the detail, everything else on the right.
    let windows: [Line]
    let notes: [Line]
    let help: String

    init(_ provider: Provider, scheduledReset: Double?, event: QuotaEvent?, now: Double) {
        id = provider.id
        name = provider.id == "claude" ? "Claude" : provider.name
        isStale = provider.status == "stale"

        let live = provider.windows.filter { $0.resetAt > now }
            .sorted { ($0.durationMinutes ?? 0) < ($1.durationMinutes ?? 0) }
        // A window about to run out matters more than one that is merely lower.
        let runningOut = live.filter { $0.runsOutAt != nil }.min { $0.runsOutAt! < $1.runsOutAt! }
        headline = runningOut ?? live.min { $0.remaining < $1.remaining }

        let shortName = provider.id == "antigravity" ? "Anti" : name
        let lengths = live.reduce(into: [String]()) { names, window in
            if !names.contains(window.name) { names.append(window.name) }
        }
        let stale = isStale
        dials = lengths.isEmpty
            ? [Dial(
                id: provider.id, provider: provider.id, remaining: nil, value: "—", title: shortName,
                caption: provider.windows.isEmpty ? "未连接" : "等待更新", isStale: stale
            )]
            : lengths.map { length in
                // Separate pools of the same length share a ring, which follows the tighter one.
                let window = live.filter { $0.name == length }.min { $0.remaining < $1.remaining }!
                return Dial(
                    id: provider.id + length, provider: provider.id, remaining: min(max(window.remaining, 0), 100),
                    value: percent(window.remaining), title: shortName + " " + length,
                    caption: countdown(window.resetAt, now: now) + "重置", isStale: stale
                )
            }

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
            if let runningOut, runningOut.remaining > 0 {
                lines.append(.note("预计用完", clock(runningOut.runsOutAt!, now: now)))
            }
            if let budget = budgetWindow?.plan?.budgetToday {
                lines.append(.note("今天建议最多再用", percent(budget)))
            }
        }
        if let scheduledReset, scheduledReset > now {
            lines.append(.note("公告预计重置", clock(scheduledReset, now: now)))
        }
        if let bank = provider.bankPlan {
            let expiry = bank.expiresAt.map { clock($0, now: now) + " 到期" } ?? "到期时间未知"
            lines.append(.note("重置券 \(bank.count) 张", expiry))
            if let planned = bank.plannedAt {
                lines.append(.note("建议使用时间", clock(planned, now: now) + " 前"))
            } else if bank.advice == "wait-for-public-reset" {
                lines.append(.note("重置券先留着", "等官方重置"))
            } else if bank.advice == "wait-for-natural-reset" {
                lines.append(.note("重置券先留着", "等到点重置"))
            }
        }
        if let expiry = provider.publicCard?.expiresAt, expiry > now {
            lines.append(.note("官方重置券", clock(expiry, now: now) + " 到期"))
        }
        // Lines above already say these.
        if let event, !["low", "empty", "scheduled", "card-announced", "card-expiring", "public-card-expiring"].contains(event.kind) {
            lines.append(.note(event.title(now: now), clock(event.at, now: now)))
        }
        self.windows = windows
        notes = lines
        help = budgetWindow?.plan?.conditional == true ? "建议按预计的重置时间计算，账户还没有确认重置" : ""
    }

    private static let connectHint = [
        "codex": "登录 Codex 后会自动显示",
        "claude": "接上 Claude Code 状态栏后显示",
        "antigravity": "安装并登录 agy 后会自动显示",
    ]
}

func updatedText(_ snapshot: Snapshot?, now: Double) -> String {
    guard let snapshot else { return "正在读取额度" }
    let minutes = Int((now - snapshot.updatedAt) / 60000)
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
    static let bubbleHeight: Double = 84
    static let bubbleRadius: Double = 24
    static let bubbleWidth: Double = 320
    static let gap: Double = 14
    static let radius: Double = 38
    static let rings: Double = 196
    static let detailHeader: Double = 30
    static let line: Double = 26
    static let detailBottom: Double = 14
    static let failure: Double = 34

    static func detail(_ reading: Reading) -> Double {
        detailHeader + Double(max(reading.windows.count, reading.notes.count)) * line + detailBottom
    }

    /// Room for five rings, more when a sixth shows up.
    static func width(_ readings: [Reading]) -> Double {
        24 + gap * 2 + Double(max(5, readings.reduce(0) { $0 + $1.dials.count })) * 96
    }

    static func panel(_ readings: [Reading], expanded: String?, failed: Bool) -> Double {
        rings + (readings.first { $0.id == expanded }.map(detail) ?? 0) + (failed ? failure : 0)
    }
}

/// A small surprise the first time the panel opens on a day worth marking.
struct Festival {
    let name: String
    let greeting: String
    let symbol: String

    static func on(_ date: Date, allFull: Bool) -> Festival? {
        let day = Calendar(identifier: .gregorian).dateComponents([.month, .day, .hour], from: date)
        let lunar = Calendar(identifier: .chinese)
        let moon = lunar.dateComponents([.month, .day], from: date)
        let tomorrow = lunar.dateComponents([.month, .day], from: date.addingTimeInterval(86400))

        if tomorrow.month == 1, tomorrow.day == 1 { return Festival(name: "除夕快乐", greeting: "辛苦一年，额度明年再用", symbol: "fireworks") }
        if moon.isLeapMonth != true {
            switch (moon.month, moon.day) {
            case (1, 1): return Festival(name: "新年好", greeting: "祝你今年额度常满", symbol: "fireworks")
            case (1, 15): return Festival(name: "元宵快乐", greeting: "圆环也是圆的", symbol: "circle.fill")
            case (5, 5): return Festival(name: "端午安康", greeting: "吃个粽子再写", symbol: "leaf.fill")
            case (7, 7): return Festival(name: "七夕快乐", greeting: "今天可以少写一点代码", symbol: "heart.fill")
            case (8, 15): return Festival(name: "中秋快乐", greeting: "月亮满格，额度也是", symbol: "moon.fill")
            case (9, 9): return Festival(name: "重阳快乐", greeting: "登高望远，歇歇眼睛", symbol: "leaf.fill")
            default: break
            }
        }
        switch (day.month, day.day) {
        case (1, 1): return Festival(name: "元旦快乐", greeting: "新的一年，从满格开始", symbol: "sparkles")
        case (2, 14): return Festival(name: "情人节快乐", greeting: "代码可以等，人不能等", symbol: "heart.fill")
        case (3, 14): return Festival(name: "π 日快乐", greeting: "今天的圆环多转了 0.14 圈", symbol: "circle")
        case (4, 1): return Festival(name: "愚人节快乐", greeting: "圆环倒着转，数字是真的", symbol: "theatermasks.fill")
        case (5, 1): return Festival(name: "劳动节快乐", greeting: "让 AI 劳动，你休息", symbol: "sun.max.fill")
        case (6, 1): return Festival(name: "儿童节快乐", greeting: "今天的 bug 可以明天修", symbol: "balloon.fill")
        case (10, 1): return Festival(name: "国庆快乐", greeting: "放假也有额度", symbol: "star.fill")
        case (10, 24): return Festival(name: "程序员节快乐", greeting: "1024，一切正常", symbol: "chevron.left.forwardslash.chevron.right")
        case (10, 31): return Festival(name: "万圣节快乐", greeting: "不给额度就捣蛋", symbol: "moon.stars.fill")
        case (12, 24): return Festival(name: "平安夜快乐", greeting: "今晚早点休息", symbol: "snowflake")
        case (12, 25): return Festival(name: "圣诞快乐", greeting: "愿你收到一张重置券", symbol: "snowflake")
        case (12, 31): return Festival(name: "今年最后一天", greeting: "一起倒数", symbol: "sparkles")
        default: break
        }
        if allFull { return Festival(name: "三家都满格", greeting: "难得一见，放手去用", symbol: "sparkles") }
        if (2..<5).contains(day.hour ?? 12) { return Festival(name: "夜深了", greeting: "额度会恢复，你也需要", symbol: "moon.zzz.fill") }
        return nil
    }
}
