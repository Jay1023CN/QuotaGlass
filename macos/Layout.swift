import Foundation

/// The three ways to lay out the dials. Rings and gauges are the two ends of one movement.
enum Arrangement: String, Codable, CaseIterable {
    case rings, gauges, spotlight

    var title: String {
        switch self {
        case .rings: return "三家等宽"
        case .gauges: return "半圆仪表"
        case .spotlight: return "一大两小"
        }
    }

    var height: Double {
        switch self {
        case .rings: return 236
        case .gauges: return 192
        case .spotlight: return 266
        }
    }

    func width(_ count: Int) -> Double {
        self == .spotlight || count > 2 ? 580 : count > 1 ? 420 : 300
    }
}

/// Where one provider's dial, figure, logo and words go. Changing the layout is sliding from one of these to another.
struct Spot {
    var x = 0.0, y = 0.0, scale = 1.29
    /// 0 is a full ring, 1 a gauge open at the bottom.
    var opening = 0.0
    /// These follow the dial's center and size.
    var logoY = 0.0, logoSize = 0.0, figureY = 0.0, figureSize = 0.0, figureAlpha = 1.0
    /// From the dial's center to the words' top left corner, in points.
    var wordsX = 0.0, wordsY = 0.0

    static let fields: [WritableKeyPath<Spot, Double>] = [
        \.x, \.y, \.scale, \.opening, \.logoY, \.logoSize, \.figureY, \.figureSize, \.figureAlpha, \.wordsX, \.wordsY,
    ]

    static let row = 19.0

    init(_ arrangement: Arrangement, index: Int, count: Int, rows: Int, wordsWidth: Double, isHeart: Bool) {
        if arrangement == .spotlight, index > 0 {
            x = 326
            y = count < 3 ? 116 : index == 1 ? 76 : 184
            scale = 0.76
            logoSize = 27
            figureSize = 16
            figureAlpha = 0
            wordsX = 60
            wordsY = -Self.row * Double(rows) / 2
        } else {
            let bottom: Double
            switch arrangement {
            case .spotlight:
                (x, y, scale, bottom) = (138, 108, 1.6, 204)
                (logoY, logoSize, figureY, figureSize) = (-17, 13.4, 7, 25)
            case .gauges:
                (y, scale, bottom) = (98, 1.44, 127)
                (opening, logoY, logoSize, figureY, figureSize) = (1, -20, 12, 3, 21.5)
            case .rings:
                (y, scale, bottom) = (92, 1.29, 174)
                (logoY, logoSize, figureY, figureSize) = (-14, 13, 6, 21.5)
            }
            if arrangement != .spotlight { x = arrangement.width(count) * (Double(index) + 0.5) / Double(count) }
            wordsX = -wordsWidth / 2
            wordsY = bottom - y
        }
        // A heart narrows downward, so the figure moves up and the logo goes under it.
        // Two hearts leave room for the logo alone; the rows below still say every number.
        if isHeart, opening == 0, rows > 1 {
            (logoY, logoSize, figureY, figureSize, figureAlpha) = (1, 19, -1, 18, 0)
        } else if isHeart, opening == 0 {
            let isLarge = figureAlpha > 0
            (logoY, logoSize, figureY) = (isLarge ? 15 : 2, isLarge ? 10 : 19, -1)
            if isLarge { figureSize = 18 }
        }
    }

    static func between(_ a: Spot, _ b: Spot, _ share: Double) -> Spot {
        var spot = a
        for field in fields { spot[keyPath: field] += (b[keyPath: field] - a[keyPath: field]) * share }
        return spot
    }
}

/// What someone chose: a layout and an order. Kept between launches.
struct Look: Codable, Equatable {
    private(set) var arrangement = Arrangement.rings
    /// Rings or gauges, whichever a spotlight goes back to.
    private(set) var base = Arrangement.rings
    private(set) var order = ["codex", "claude", "antigravity"]
    /// Until someone drags a dial, the spotlight goes to whoever has the least left.
    private(set) var isMine = false

    /// One provider alone has nobody to stand out from.
    func arrangement(for count: Int) -> Arrangement {
        arrangement == .spotlight && count < 2 ? base : arrangement
    }

    func sorted(_ providers: [String], left: (String) -> Double) -> [String] {
        if arrangement == .spotlight, !isMine { return providers.sorted { left($0) < left($1) } }
        return providers.sorted { (order.firstIndex(of: $0) ?? 9) < (order.firstIndex(of: $1) ?? 9) }
    }

    mutating func choose(_ arrangement: Arrangement) {
        self.arrangement = arrangement
        if arrangement != .spotlight { base = arrangement }
    }

    /// A dial is being held at `x`, `y`. Far left makes it the large one; elsewhere it takes the nearest place.
    mutating func drag(_ id: String, x: Double, y: Double, among providers: [String]) {
        guard let place = providers.firstIndex(of: id) else { return }
        let count = providers.count, now = arrangement(for: count)
        var others = providers.filter { $0 != id }
        let index: Int
        if now == .spotlight ? x < (place == 0 ? 232 : 180) : count > 1 && x < (count > 2 ? 58 : 64) {
            arrangement = .spotlight
            index = 0
        } else if now == .spotlight, place > 0 {
            index = count < 3 || y < 130 ? 1 : 2
        } else {
            index = min(count - 1, max(0, Int(x / now.width(count) * Double(count))))
            arrangement = base
        }
        others.insert(id, at: index)
        order = others + order.filter { !others.contains($0) }
        isMine = true
    }
}

/// How far the panel's lower edge has been pulled: 0 is gauges, 1 is rings, a little beyond either gives way.
func edgeShare(height: Double) -> Double {
    let low = Arrangement.gauges.height, high = Arrangement.rings.height
    if height < low { return -0.18 * (1 - exp((height - low) / 40)) }
    if height > high { return 1 + 0.18 * (1 - exp((high - height) / 40)) }
    return (height - low) / (high - low)
}
