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

    /// In the points of a medium system widget, which the card is as large as. `Model.zoom` enlarges all of it.
    var height: Double {
        switch self {
        case .rings: return 164
        case .gauges: return 136
        case .spotlight: return 206
        }
    }

    static let fullWidth = 344.0

    /// One provider alone is a small widget.
    func width(_ count: Int) -> Double { count > 1 ? Self.fullWidth : 164 }
}

/// Where one provider's dial, figure, logo and words go. Changing the layout is sliding from one of these to another.
struct Spot {
    var x = 0.0, y = 0.0, scale = 0.86
    /// 0 is a full ring, 1 a gauge open at the bottom.
    var opening = 0.0
    /// These follow the dial's center and size.
    var logoY = 0.0, logoSize = 0.0, figureY = 0.0, figureSize = 0.0, figureAlpha = 1.0
    /// From the dial's center to the words' top left corner, in points.
    var wordsX = 0.0, wordsY = 0.0

    static let fields: [WritableKeyPath<Spot, Double>] = [
        \.x, \.y, \.scale, \.opening, \.logoY, \.logoSize, \.figureY, \.figureSize, \.figureAlpha, \.wordsX, \.wordsY,
    ]

    static let row = 17.5

    init(_ arrangement: Arrangement, index: Int, count: Int, rows: Int, wordsWidth: Double, isHeart: Bool) {
        if arrangement == .spotlight, index > 0 {
            x = 184
            y = count < 3 ? 96 : index == 1 ? 53 : 140
            scale = 0.52
            logoSize = 28
            figureSize = 20
            figureAlpha = 0
            wordsX = 34
            wordsY = -Self.row * Double(rows) / 2
        } else {
            let bottom: Double
            switch arrangement {
            case .spotlight:
                (x, y, scale, bottom) = (81, 82, 1.34, 159)
                (logoY, logoSize, figureY, figureSize) = (-16.5, 17, 8, 28)
            case .gauges:
                (y, scale, bottom) = (57, 0.9, 81)
                (opening, logoY, logoSize, figureY, figureSize) = (1, -19.5, 17, 5, 28)
            case .rings:
                (y, scale, bottom) = (56, 0.87, 106)
                (logoY, logoSize, figureY, figureSize) = (-16.5, 17, 8, 28)
            }
            if arrangement != .spotlight { x = Self.column(index, of: count, width: arrangement.width(count)) }
            wordsX = -wordsWidth / 2
            wordsY = bottom - y
        }
        // A heart narrows downward, so the figure moves up and the logo goes under it.
        // Two hearts leave room for the logo alone; the rows below still say every number.
        if isHeart, opening == 0, rows > 1 {
            (logoY, logoSize, figureY, figureSize, figureAlpha) = (1, 19, -1, 20, 0)
        } else if isHeart, opening == 0 {
            let isLarge = figureAlpha > 0
            (logoY, logoSize, figureY) = (isLarge ? 15 : 2, isLarge ? 10 : 19, -1)
            if isLarge { figureSize = 23 }
        }
    }

    /// Three columns stand a little apart from the edges, two and one in the middle of their share.
    private static func column(_ index: Int, of count: Int, width: Double) -> Double {
        let inset = count > 2 ? 4.0 : 0
        return inset + (width - inset * 2) * (Double(index) + 0.5) / Double(count)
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
        if now == .spotlight ? x < (place == 0 ? 138 : 107) : count > 1 && x < (count > 2 ? 34 : 50) {
            arrangement = .spotlight
            index = 0
        } else if now == .spotlight, place > 0 {
            index = count < 3 || y < 97 ? 1 : 2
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
    if height < low { return -0.18 * (1 - exp((height - low) / 25)) }
    if height > high { return 1 + 0.18 * (1 - exp((high - height) / 25)) }
    return (height - low) / (high - low)
}
