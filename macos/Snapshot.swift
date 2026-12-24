import Foundation

struct Plan: Decodable {
    let state: String
    let eta: Double?
    let budgetToday: Double?
}

struct Quota: Decodable, Identifiable {
    let id: String
    let label: String
    let remaining: Double
    let resetAt: Double
    var observedAt: Double?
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
    /// When an official post says the next reset comes. Shown, never budgeted.
    var scheduledReset: Double?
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
        case "card-likely": return "\(name) 应该是用了重置券"
        case "card-added": return "\(name) 多了一张重置券"
        case "card-announced": return "\(name) 发了重置券"
        case "announcement": return provider == "codex" ? "Tibo 宣布重置 Codex 额度" : "官方宣布重置 \(name) 额度"
        case "scheduled": return "\(name) 预计 \(countdown(resetAt ?? now, now: now))重置"
        case "schedule-missed": return "预告的重置还没到账"
        case "schedule-cancelled": return "\(name) 的重置预告取消了"
        case "low": return "\(name) 只剩 \(percent(left ?? 0))"
        case "empty": return "\(name) \(durationMinutes.map(durationName) ?? "")额度用完了"
        case "card-expiring": return "\(name) 重置券快到期了"
        case "public-card-expiring": return "\(name) 官方重置券快到期了"
        default: return (to ?? 0) >= 95 ? "\(name) 额度提前重置了" : "\(name) 额度变多了"
        }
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
        case "scheduled": return "\(name) 预计 \(countdown(resetAt ?? now, now: now))重置"
        case "schedule-missed": return "\(name) 预告的重置还没到"
        case "schedule-cancelled": return "\(name) 的重置预告取消了"
        case "low":
            return "\(name) 只剩 \(percent(left ?? 0))" + (runsOutAt.map { "，约 \(countdown($0, now: now))用完" } ?? "")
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

    static var directory: URL? {
        // A widget runs in a sandbox, where its default home is the container.
        guard let account = getpwuid(getuid()), let home = account.pointee.pw_dir else { return nil }
        return URL(fileURLWithPath: String(cString: home))
            .appendingPathComponent("Library/Application Support/QuotaGlass")
    }

    static func load() -> Snapshot? {
        guard let directory, let data = try? Data(contentsOf: directory.appendingPathComponent("state.json")) else { return nil }
        return try? JSONDecoder().decode(Snapshot.self, from: data)
    }
}

struct ResetSignal: Decodable {
    struct Schedule: Decodable { let at: Double }
    let scheduled: Schedule?
}

let placeholderProviders = [("codex", "Codex"), ("claude", "Claude Code"), ("antigravity", "Antigravity")].map {
    Provider(id: $0.0, name: $0.1, status: "unavailable", windows: [], bankPlan: nil)
}

func durationName(_ minutes: Int) -> String {
    if minutes % 1440 == 0 { return "\(minutes / 1440) 天" }
    if minutes % 60 == 0 { return "\(minutes / 60) 小时" }
    return "\(minutes) 分钟"
}

private func shortDuration(_ minutes: Int) -> String {
    if minutes % 1440 == 0 { return "\(minutes / 1440)d" }
    return minutes % 60 == 0 ? "\(minutes / 60)h" : "\(minutes)m"
}

func percent(_ value: Double) -> String { "\(Int(value.rounded()))%" }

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
    if minutes < 60 { return "\(Int(minutes))分后" }
    let hours = (minutes / 60).rounded()
    return hours < 24 ? "\(Int(hours))小时后" : "\(Int((minutes / 1440).rounded()))天后"
}

func ago(_ ms: Double, now: Double) -> String {
    let minutes = Int((now - ms) / 60000)
    if minutes < 1 { return "刚刚" }
    if minutes < 60 { return "\(minutes) 分钟前" }
    return minutes < 1440 ? "\(minutes / 60) 小时前" : "\(minutes / 1440) 天前"
}

/// One window on a dial: a ring of marks and its three lines of text.
struct Hand {
    let id: String
    let remaining: Double?
    let value: String
    let title: String
    let caption: String
    /// Both again as short as they get, for three dials side by side.
    var shortTitle = "", shortCaption = ""
}

/// One provider. Its longest window is the outer ring, a shorter one goes inside.
struct Dial {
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
    static let inner = Ring(radius: 37, scale: 0.75, gaugeRadius: 40.5, merging: 2)
}

/// What one provider's dial shows, and the lines under them once opened.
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
    /// Has been read at least once. Others stay out of the way.
    let isConnected: Bool
    let dial: Dial
    /// The windows on the left of the detail, everything else on the right.
    let windows: [Line]
    let notes: [Line]

    init(_ provider: Provider, event: QuotaEvent?, now: Double) {
        id = provider.id
        name = provider.id == "claude" ? "Claude" : provider.name
        isStale = provider.status == "stale"
        isConnected = !provider.windows.isEmpty

        let live = provider.windows.filter { $0.resetAt > now }
            .sorted { ($0.durationMinutes ?? 0) < ($1.durationMinutes ?? 0) }
        // A window about to run out matters more than one that is merely lower.
        let runningOut = live.filter { $0.runsOutAt != nil }.min { $0.runsOutAt! < $1.runsOutAt! }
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
                value: percent(window.remaining), title: length, caption: countdown(window.resetAt, now: now),
                shortTitle: window.durationMinutes.map(shortDuration) ?? length, shortCaption: shortCountdown(window.resetAt, now: now)
            )
        }
        let shorter = hands.dropLast().min { $0.remaining! < $1.remaining! }
        dial = Dial(
            provider: provider.id,
            hands: hands.isEmpty
                ? [Hand(
                    id: provider.id, remaining: nil, value: "—", title: shortName,
                    caption: provider.windows.isEmpty ? "未连接" : "等待更新"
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
            if let runningOut, runningOut.remaining > 0 {
                lines.append(.note("预计用完", countdown(runningOut.runsOutAt!, now: now)))
            }
            if let budget = budgetWindow?.plan?.budgetToday {
                // For a day after a reset or a new credit, the plan also says where it came from.
                let before = event?.budgetFrom.map(percent)
                lines.append(.note(
                    "今天建议最多再用", before == nil || before == percent(budget) ? percent(budget) : "\(before!) → \(percent(budget))"
                ))
            }
        }
        if let scheduledReset = provider.scheduledReset, scheduledReset > now {
            lines.append(.note("公告预计重置", countdown(scheduledReset, now: now)))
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
        // Lines above already say these.
        if let event, !["low", "empty", "scheduled", "card-announced", "card-expiring", "public-card-expiring"].contains(event.kind) {
            lines.append(.note(event.title(now: now), ago(event.at, now: now)))
        }
        self.windows = windows
        notes = lines
    }

    private static let connectHint = [
        "codex": "登录 Codex 后会自动显示",
        "claude": "接上 Claude Code 状态栏后显示",
        "antigravity": "安装并登录 agy 后会自动显示",
    ]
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
    static let margin = 18.0
    static let detailHeader = 36.0
    static let line = 23.0
    static let detailBottom = 13.0
    static let failure = 28.0

    static func detail(_ reading: Reading) -> Double {
        detailHeader + Double(reading.windows.count + reading.notes.count) * line + detailBottom
    }
}

/// How the rings dress up on a day worth marking. The share that is lit never changes.
struct Festival {
    enum Shape {
        case ring, heart, crescent, wave
        /// Every nth mark is longer.
        case rays(Int)
        /// Each mark is as long as its digit.
        case digits(String)
    }
    enum Motion { case still, twinkle, chase, breathe }

    let name: String
    /// Colors taken in turn, `run` marks at a time. Empty keeps each provider's own.
    var palette: [Int] = []
    var run = 1
    /// Only every nth mark takes the color, like bulbs on a string; the others keep their provider's.
    var every = 1
    var shape = Shape.ring
    var motion = Motion.still
    var reversed = false

    /// The movement plays for this long when the panel opens, then the rings rest.
    static let playTime = 6.0

    static func on(_ date: Date, allFull: Bool) -> Festival? {
        let day = Calendar(identifier: .gregorian).dateComponents([.month, .day, .hour], from: date)
        let lunar = Calendar(identifier: .chinese)
        let moon = lunar.dateComponents([.month, .day], from: date)
        let tomorrow = lunar.dateComponents([.month, .day], from: date.addingTimeInterval(86400))

        if tomorrow.month == 1, tomorrow.day == 1 { return newYearsEve }
        if moon.isLeapMonth != true {
            switch (moon.month, moon.day) {
            case (1, 1): return springFestival
            case (1, 15): return Festival(name: "元宵", palette: [0xFFD27A, 0xFFF0C8], run: 3, motion: .breathe)
            case (5, 5): return Festival(name: "端午", palette: [0x3FCF7F, 0x8BE8A8], run: 2, shape: .wave)
            case (7, 7): return Festival(name: "七夕", palette: [0xFF7AB8, 0xC89BFF], run: 4, shape: .heart, motion: .breathe)
            case (8, 15): return Festival(name: "中秋", palette: [0xFFE08A, 0xFFF1C2], run: 6, shape: .crescent, motion: .breathe)
            case (9, 9): return Festival(name: "重阳", palette: [0xFFB52E, 0xFFDD66], shape: .rays(2))
            default: break
            }
        }
        switch (day.month, day.day) {
        case (1, 1): return Festival(name: "元旦", palette: [0xFFD96B, 0xFFFFFF], run: 6, shape: .rays(6), motion: .chase)
        case (2, 14): return Festival(name: "情人节", palette: [0xFF4D7D, 0xFF9DB8], run: 3, shape: .heart, motion: .breathe)
        case (3, 14): return Festival(name: "π 日", shape: .digits(pi), motion: .chase)
        case (4, 1): return Festival(name: "愚人节", reversed: true)
        case (5, 1): return Festival(name: "劳动节", palette: [0xFFC02E, 0xFFE27A], run: 3, shape: .rays(6), motion: .chase)
        case (6, 1):
            return Festival(name: "儿童节", palette: [0xFF7FA5, 0xFFD95A, 0x6FE3B0, 0x6CC6FF, 0xC39BFF], run: 4, shape: .wave)
        case (10, 1): return Festival(name: "国庆", palette: [0xFFD84A] + Array(repeating: 0xFF3B30, count: 8), shape: .rays(9), motion: .twinkle)
        case (10, 24): return Festival(name: "10 月 24 日", palette: [0x3BE37E], shape: .digits(bits), motion: .chase)
        case (10, 31): return Festival(name: "万圣节", palette: [0xFF8A1F, 0xA45BFF], run: 6, motion: .twinkle)
        case (12, 24), (12, 25):
            return Festival(name: "圣诞", palette: [0xFF4B4B, 0x3DDC7C, 0xFFD24D, 0x5AA9FF], every: 6, motion: .twinkle)
        case (12, 31): return Festival(name: "12 月 31 日", palette: [0xFFE3A0], motion: .chase)
        default: break
        }
        if allFull {
            return Festival(
                name: "三家都满格", palette: [0xFF6B6B, 0xFFB04D, 0xFFE45C, 0x5FE08C, 0x5CC8FF, 0xB58CFF], run: 12, motion: .chase
            )
        }
        if (2..<5).contains(day.hour ?? 12) { return Festival(name: "深夜", palette: [0x8FA0FF, 0xC4CCFF], run: 6, motion: .breathe) }
        return nil
    }

    /// An ordinary day.
    static let none = Festival(name: "")
    static let newYearsEve = Festival(name: "除夕", palette: [0xFFD24D, 0xFF5B4A, 0xFF8FC0], shape: .rays(3), motion: .twinkle)
    static let springFestival = Festival(name: "春节", palette: [0xFFD24D, 0xFF3B30, 0xFF3B30, 0xFF3B30], shape: .rays(4), motion: .chase)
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

    func color(_ index: Int) -> Int? {
        palette.isEmpty || index % every != 0 ? nil : palette[index / every / run % palette.count]
    }

    /// How much brighter (up to 1) or fainter (down to -1) a mark is. `strength` fades the movement in and out,
    /// and `phase` slows down with it, so everything comes to rest gently.
    func glow(_ index: Int, phase: Double, strength: Double) -> Double {
        guard strength > 0, index % every == 0 else { return 0 }
        let index = index / every
        switch motion {
        case .still: return 0
        case .twinkle: return strength * 0.7 * sin(phase * 5 + Double(index / run % 4) * 1.9 + Double(index / run) * 0.7)
        case .breathe: return strength * 0.55 * sin(phase * 2.6)
        case .chase:
            let behind = (phase * 40 - Double(index)).truncatingRemainder(dividingBy: 72)
            return strength * max(0, 1 - (behind < 0 ? behind + 72 : behind) / 16)
        }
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
            outer += size * (1 + 1.2 * strength) * sin(turn * 6 - phase * 5)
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
