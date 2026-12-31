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

    /// As high as a small system widget in every layout, so both edges line up with what is next to the card.
    /// `Model.zoom` enlarges or shrinks all of it.
    static let height = 164.0
    /// The line with the next resets, under the dials.
    static let footer = 20.0

    /// As wide as this many small system widgets with the gaps between them.
    static func width(cells: Int) -> Double { Double(cells) * (height + Widgets.gap) - Widgets.gap }
    static let fullWidth = width(cells: 3)

    func width(_ count: Int) -> Double { count == 2 && self == .spotlight ? Self.fullWidth : Self.width(cells: min(3, count)) }

    /// The least a detail needs under the dials.
    func openWidth(_ count: Int) -> Double { max(Self.width(cells: 2), width(count)) }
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

    static let row = 19.0

    init(_ arrangement: Arrangement, index: Int, count: Int, rows: Int, wordsWidth: Double, isHeart: Bool, isDressed: Bool = false) {
        if arrangement == .spotlight, index > 0 {
            x = 326
            y = count < 3 ? 82 : index == 1 ? 47 : 117
            scale = 0.6
            logoSize = 28
            figureSize = 20
            figureAlpha = 0
            wordsX = 36
            wordsY = -Self.row * Double(rows) / 2
        } else {
            // Where the words begin, under the dial or to its right.
            var words = NSPoint.zero
            switch arrangement {
            case .spotlight:
                (x, y, scale) = (79, 82, isDressed ? 1.1 : 1.21)
                words = NSPoint(x: 68, y: -Self.row * Double(rows) / 2)
                // Inside a second ring there is less room.
                (logoY, logoSize, figureY, figureSize) = rows > 1 ? (-16, 16.5, 6, 25.5) : (-16, 18, 8.5, 28)
            case .gauges:
                (y, scale) = (79, isDressed ? 1.04 : 1.15)
                words = NSPoint(x: -wordsWidth / 2, y: 36)
                (opening, logoY, logoSize, figureY, figureSize) = (1, -19.5, 17, 5, 27)
            case .rings:
                // What hangs around a dressed ring needs room above it and above the words.
                (y, scale) = isDressed ? (66, 0.84) : (64, 0.96)
                words = NSPoint(x: -wordsWidth / 2, y: 117 - y)
                (logoY, logoSize, figureY, figureSize) = (-16, 16.5, 6, 25.5)
            }
            if arrangement != .spotlight { x = Self.column(index, of: count, width: arrangement.width(count)) }
            (wordsX, wordsY) = (words.x, words.y)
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
        let inset = count > 2 ? 8.0 : 0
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
    private(set) var order = ["codex", "claude", "antigravity", "gemini"]
    /// Until someone drags a dial, the spotlight goes to whoever has the least left.
    private(set) var isMine = false
    /// The provider opened last, whose color the card then keeps if it is set to follow.
    var lit: String?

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
        if now == .spotlight ? x < (place == 0 ? 236 : 190) : count > 1 && x < 50 {
            arrangement = .spotlight
            index = 0
        } else if now == .spotlight, place > 0 {
            index = count < 3 || y < Arrangement.height / 2 ? 1 : 2
        } else {
            index = min(count - 1, max(0, Int(x / now.width(count) * Double(count))))
            arrangement = base
        }
        others.insert(id, at: index)
        let previous = order + ["codex", "claude", "antigravity", "gemini"].filter { !order.contains($0) }
        order = others + previous.filter { !others.contains($0) }
        isMine = true
    }
}

/// Pulling the panel's lower edge this far turns gauges into rings.
let pullLength = 44.0

/// How far that has come: 0 is gauges, 1 is rings, a little beyond either gives way.
func edgeShare(_ share: Double) -> Double {
    if share < 0 { return -0.18 * (1 - exp(share * 1.5)) }
    if share > 1 { return 1 + 0.18 * (1 - exp((1 - share) * 1.5)) }
    return share
}
