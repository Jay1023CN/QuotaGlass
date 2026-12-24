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

/// What one provider's ring shows, and the lines under it once opened.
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
    let lines: [Line]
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

        var lines: [Line] = []
        let groups = live.reduce(into: [String]()) { names, window in
            if let group = window.group, !names.contains(group) { names.append(group) }
        }
        if live.isEmpty {
            lines.append(.note(provider.windows.isEmpty
                ? Self.connectHint[provider.id] ?? "登录后会自动显示"
                : "重置时间已过，下次更新后显示新额度", ""))
        } else if groups.isEmpty {
            lines = live.map(Line.window)
        } else {
            for group in groups {
                lines.append(.group(group))
                lines += live.filter { $0.group == group }.map(Line.window)
            }
        }

        let budgetWindow = groups.count > 1 ? nil : live.last
        if isStale {
            lines.append(.note("这是上次读到的数据，还没更新", ""))
        } else {
            if let runningOut, runningOut.remaining > 0 {
                lines.append(.note("预计用完", clock(runningOut.runsOutAt!, now: now)))
            }
            if let budget = budgetWindow?.plan?.budgetToday {
                lines.append(.note("今天建议最多用", percent(budget)))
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
            }
        }
        if let expiry = provider.publicCard?.expiresAt, expiry > now {
            lines.append(.note("官方重置券，符合条件可用", clock(expiry, now: now) + " 到期"))
        }
        if let event {
            lines.append(.note(event.title(now: now), clock(event.at, now: now)))
        }
        self.lines = lines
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

/// Fixed metrics, so the panel and its contents can grow together.
enum Metrics {
    static let bubbleHeight: Double = 84
    static let bubbleRadius: Double = 24
    static let width: Double = 320
    static let radius: Double = 36
    static let rings: Double = 168
    static let detailHeader: Double = 30
    static let line: Double = 26
    static let detailBottom: Double = 14
    static let failure: Double = 34

    static func detail(_ reading: Reading) -> Double {
        detailHeader + Double(reading.lines.count) * line + detailBottom
    }

    static func panel(_ readings: [Reading], expanded: String?, failed: Bool) -> Double {
        rings + (readings.first { $0.id == expanded }.map(detail) ?? 0) + (failed ? failure : 0)
    }
}
