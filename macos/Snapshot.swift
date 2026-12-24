import Foundation

struct Plan: Decodable {
    let budgetToday: Double?
}

struct Quota: Decodable, Identifiable {
    let id: String
    let label: String
    let remaining: Double
    let resetAt: Double
    let durationMinutes: Int?
    let plan: Plan?

    var name: String {
        durationMinutes.map(durationName) ?? label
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
}

struct Snapshot: Decodable {
    let providers: [Provider]
    let resetSignal: ResetSignal?

    static func load() -> Snapshot? {
        // A widget runs in a sandbox, where its default home is the container.
        guard let account = getpwuid(getuid()), let home = account.pointee.pw_dir else { return nil }
        let url = URL(fileURLWithPath: String(cString: home))
            .appendingPathComponent("Library/Application Support/QuotaGlass/state.json")
        guard let data = try? Data(contentsOf: url) else { return nil }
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

func percent(_ value: Double) -> String { "\(Int(value.rounded()))%" }

/// How long until `ms`, the way a countdown reads.
func countdown(_ ms: Double, now: Double) -> String {
    let minutes = max(1, Int(((ms - now) / 60000).rounded(.up)))
    let days = minutes / 1440, hours = minutes % 1440 / 60
    if days > 0 { return hours > 0 ? "\(days) 天 \(hours) 时后" : "\(days) 天后" }
    if hours > 0 { return minutes % 60 > 0 ? "\(hours) 时 \(minutes % 60) 分后" : "\(hours) 时后" }
    return "\(minutes) 分后"
}

/// One window on a dial: a ring of marks and its three lines of text.
struct Hand: Identifiable {
    let id: String
    let remaining: Double?
    let value: String
    let title: String
    let caption: String
}

/// One provider. Its longest window is the outer ring, a shorter one goes inside.
struct Dial {
    let provider: String
    let hands: [Hand]
    let isStale: Bool

    /// What the figure in the middle shows: the window with the least left.
    var tightest: Hand { hands.min { ($0.remaining ?? 101) < ($1.remaining ?? 101) }! }
}

/// Where a ring sits on its dial. The inner one has shorter marks, so both stay apart.
struct Ring {
    let radius: Double
    let scale: Double
    let merging: Int
    static let outer = Ring(radius: 52, scale: 0.95, merging: 3)
    static let inner = Ring(radius: 37, scale: 0.75, merging: 2)
}

extension Provider {
    func dial(at now: Double) -> Dial {
        let live = windows.filter { $0.resetAt > now }
            .sorted { ($0.durationMinutes ?? 0) < ($1.durationMinutes ?? 0) }
        let lengths = live.reduce(into: [String]()) { names, window in
            if !names.contains(window.name) { names.append(window.name) }
        }
        let hands = lengths.compactMap { length -> Hand? in
            guard let window = live.filter({ $0.name == length }).min(by: { $0.remaining < $1.remaining }) else { return nil }
            return Hand(
                id: id + length, remaining: min(max(window.remaining, 0), 100),
                value: percent(window.remaining), title: length, caption: countdown(window.resetAt, now: now)
            )
        }
        let shorter = hands.dropLast().min { ($0.remaining ?? 101) < ($1.remaining ?? 101) }
        let fallback = Hand(
            id: id, remaining: nil, value: "—", title: id == "claude" ? "Claude" : name,
            caption: windows.isEmpty ? "未连接" : "等待更新"
        )
        return Dial(provider: id, hands: hands.isEmpty ? [fallback] : [shorter, hands.last].compactMap { $0 }, isStale: status == "stale")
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

    /// Colors taken in turn, `run` marks at a time. Empty keeps each provider's own.
    var palette: [Int] = []
    var run = 1
    var shape = Shape.ring
    var reversed = false

    static func on(_ date: Date, allFull: Bool) -> Festival? {
        let day = Calendar(identifier: .gregorian).dateComponents([.month, .day, .hour], from: date)
        let lunar = Calendar(identifier: .chinese)
        let moon = lunar.dateComponents([.month, .day], from: date)
        let tomorrow = lunar.dateComponents([.month, .day], from: date.addingTimeInterval(86400))

        if tomorrow.month == 1, tomorrow.day == 1 { return newYearsEve }
        if moon.isLeapMonth != true {
            switch (moon.month, moon.day) {
            case (1, 1): return springFestival
            case (1, 15): return Festival(palette: [0xFFD27A, 0xFFF0C8], run: 3)
            case (5, 5): return Festival(palette: [0x3FCF7F, 0x8BE8A8], run: 2, shape: .wave)
            case (7, 7): return Festival(palette: [0xFF7AB8, 0xC89BFF], run: 4, shape: .heart)
            case (8, 15): return Festival(palette: [0xFFE08A, 0xFFF1C2], run: 6, shape: .crescent)
            case (9, 9): return Festival(palette: [0xFFB52E, 0xFFDD66], shape: .rays(2))
            default: break
            }
        }
        switch (day.month, day.day) {
        case (1, 1): return Festival(palette: [0xFFD96B, 0xFFFFFF], run: 6, shape: .rays(6))
        case (2, 14): return Festival(palette: [0xFF4D7D, 0xFF9DB8], run: 3, shape: .heart)
        case (3, 14): return Festival(shape: .digits(pi))
        case (4, 1): return Festival(reversed: true)
        case (5, 1): return Festival(palette: [0xFFC02E, 0xFFE27A], run: 3, shape: .rays(6))
        case (6, 1):
            return Festival(palette: [0xFF7FA5, 0xFFD95A, 0x6FE3B0, 0x6CC6FF, 0xC39BFF], run: 4, shape: .wave)
        case (10, 1): return Festival(palette: [0xFFD84A] + Array(repeating: 0xFF3B30, count: 8), shape: .rays(9))
        case (10, 24): return Festival(palette: [0x3BE37E], shape: .digits(bits))
        case (10, 31): return Festival(palette: [0xFF8A1F, 0xA45BFF], run: 6)
        case (12, 24), (12, 25):
            return Festival(palette: [0xFF4B4B, 0x3DDC7C, 0xFFD24D, 0x5AA9FF], run: 3)
        case (12, 31): return Festival(palette: [0xFFE3A0])
        default: break
        }
        if allFull {
            return Festival(
                palette: [0xFF6B6B, 0xFFB04D, 0xFFE45C, 0x5FE08C, 0x5CC8FF, 0xB58CFF], run: 12
            )
        }
        if (2..<5).contains(day.hour ?? 12) { return Festival(palette: [0x8FA0FF, 0xC4CCFF], run: 6) }
        return nil
    }

    /// An ordinary day.
    static let none = Festival()
    static let newYearsEve = Festival(palette: [0xFFD24D, 0xFF5B4A, 0xFF8FC0], shape: .rays(3))
    static let springFestival = Festival(palette: [0xFFD24D, 0xFF3B30, 0xFF3B30, 0xFF3B30], shape: .rays(4))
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

    func color(_ index: Int) -> Int? { palette.isEmpty ? nil : palette[index / run % palette.count] }

    /// Both ends of a mark from the ring's center, with y pointing down.
    func mark(_ index: Int, on ring: Ring, lead: Double) -> (inner: CGPoint, outer: CGPoint)? {
        let turn = Double(index) / 72 * 2 * .pi * (reversed ? -1 : 1)
        let size = ring.scale
        var outer = ring.radius, length = 8.5 + 2.5 * lead
        switch shape {
        case .ring: break
        case .heart:
            let full = Self.heart[index]
            let point = CGPoint(x: full.x * ring.radius / 42, y: full.y * ring.radius / 42)
            let scale = 1 - (7 + 2.5 * lead) * size / Double(hypot(point.x, point.y))
            // Marks crowd toward the tip.
            if index % 2 == 1, abs(index - 36) <= (ring.merging == 2 ? 8 : 5) { return nil }
            return (CGPoint(x: point.x * scale, y: point.y * scale), point)
        case .crescent: length = 4 + 9 * (1 + cos(turn - 1.25 * .pi)) / 2 + 2.5 * lead
        case .wave:
            outer += size * sin(turn * 6)
        case .rays(let every):
            if index % every == 0 { outer += 3 * size; length += 3 }
        case .digits(let digits):
            let digit = digits.utf8.dropFirst(index % digits.utf8.count).first ?? 48
            outer += 1
            length = 4 + Double(digit - 48) + 1.5 * lead
        }

        let inner = outer - length * size
        return (CGPoint(x: inner * sin(turn), y: -inner * cos(turn)), CGPoint(x: outer * sin(turn), y: -outer * cos(turn)))
    }
}
