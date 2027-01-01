import Foundation
import CoreGraphics

/// The one way anything in the panel moves: toward its target, without overshoot, and from wherever it
/// already is, so a change halfway through never jumps.
struct Spring {
    var value: Double
    var target: Double
    /// Set when something thrown is let go.
    var velocity = 0.0
    /// Higher is quicker; the move takes about 6 / speed seconds.
    let speed: Double

    init(_ value: Double, speed: Double) {
        self.value = value
        target = value
        self.speed = speed
    }

    var isResting: Bool { value == target }

    mutating func settle() {
        value = target
        velocity = 0
    }

    /// Exact for any frame length, so it looks the same at 60 and 120 Hz.
    mutating func step(_ seconds: Double) {
        let offset = value - target
        let drift = (velocity + speed * offset) * seconds
        let decay = exp(-speed * seconds)
        velocity = (velocity - speed * drift) * decay
        value = target + (offset + drift) * decay
        if abs(value - target) < 0.0015, abs(velocity) < 0.02 { settle() }
    }
}

/// Small policies shared by the menu and its model tests.
enum MenuInteraction {
    static func acceptsClick(count: Int, age: Double) -> Bool {
        // Only the accidental second half of the click that changed pages is ignored.
        count <= 1 || age > 0.3
    }

    static func advanceVisibility(_ spring: inout Spring, elapsed: Double) {
        spring.step(elapsed)
        // Retargeting a critically damped spring can briefly extrapolate beyond the
        // old endpoint. Visibility is physically bounded and cannot overshoot.
        if spring.value < 0 { spring.value = 0; spring.velocity = max(0, spring.velocity) }
        if spring.value > 1 { spring.value = 1; spring.velocity = min(0, spring.velocity) }
    }

    static func lit(follows: Bool, opened: String?, selected: String?) -> String? {
        follows ? opened ?? selected : selected
    }
}

/// Positioning lives in screen coordinates (AppKit's bottom-left origin).
/// The chosen edge stays tethered to the actual click, not to the desktop card.
struct MenuAnchor {
    let x: Double, y: Double, opensUp: Bool
    let room: CGRect

    init(pointer: CGPoint, size: CGSize, room: CGRect, forceDown: Bool) {
        self.room = room
        let width = min(size.width, room.width), height = min(size.height, room.height)
        let px = min(room.maxX, max(room.minX, pointer.x))
        y = min(room.maxY, max(room.minY, pointer.y))
        let right = room.maxX - px, left = px - room.minX
        let proposed = right >= width || right >= left ? px : px - width
        x = min(room.maxX - width, max(room.minX, proposed))
        let below = y - room.minY, above = room.maxY - y
        opensUp = !forceDown && below < height && above > below
    }

    func top(for height: Double) -> Double {
        let actual = min(height, room.height)
        return min(room.maxY, max(room.minY + actual, opensUp ? y + actual : y))
    }

    func animatedTop(for height: Double, progress: Double) -> Double {
        let actual = min(height, room.height)
        let target = top(for: actual)
        let preferred = opensUp ? -8.0 : 8.0
        // At the menu bar the normal entrance direction is clipped. Use the
        // inward alternative, so the menu can still move without covering it.
        let available = preferred > 0 ? room.maxY - target : target - room.minY - actual
        let direction = available >= 4 ? preferred : -preferred
        let shift = (1 - min(1, max(0, progress))) * direction
        return min(room.maxY, max(room.minY + actual, target + shift))
    }
}

/// Light laid over a ring for a moment. Only one of these plays at a time; see `PanelView.step`.
struct Glow {
    /// A festival's own movement.
    var party = 0.0, partyPhase = 0.0
    /// Seconds since the festival began to dress the rings.
    var age = Double.infinity
    /// A light going round while a refresh you asked for is running.
    var search = 0.0, searchPhase = 0.0
    /// One slow swell when little is left.
    var warning = 0.0
    /// A flash at the moment a ring fills up after a reset.
    var flash = 0.0

    /// How close the travelling light is to a mark.
    func searchLight(_ index: Int) -> Double {
        guard search > 0 else { return 0 }
        let behind = (searchPhase * 52 - Double(index)).truncatingRemainder(dividingBy: 72)
        return search * max(0, 1 - (behind < 0 ? behind + 72 : behind) / 18)
    }

    static func blink(_ seconds: Double) -> Double {
        guard seconds > 0, seconds < 3 else { return 0 }
        return pow(sin(seconds / 3 * .pi), 2)
    }
}

/// What a reset sets off once its ring is full. A big one throws the marks off the dial, once per reset;
/// a five-hour window coming back only gets a light going round.
struct Cheer {
    let provider: String
    let hand: String
    let isBig: Bool
    let start: Double

    var length: Double { isBig ? Piece.longest : 1.7 }

    func glow(_ time: Double, over glow: Glow) -> Glow {
        var glow = glow
        if isBig {
            glow.flash = exp(-3.2 * time)
        } else {
            glow.search = min(1, max(0, length - time) * 4)
            glow.searchPhase = time * 0.9
        }
        return glow
    }
}

/// One mark thrown off a dial. Its place depends only on the time, so a dropped frame never bends its path.
struct Piece {
    static let count = 144
    static let longest = 2.6

    let x, y, turn, length, opacity: Double
    /// Picks one of four colors.
    let color: Int

    /// Where piece `index` is, from the middle of the dial with y pointing down. Nothing once it has faded.
    init?(_ index: Int, at time: Double) {
        func random(_ seed: Double) -> Double {
            let value = sin(Double(index) * 127.1 + seed * 311.7) * 43758.5453
            return value - value.rounded(.down)
        }
        let life = 1.5 + 1.1 * random(1)
        guard time < life else { return nil }
        let angle = Double(index) / 72 * 2 * .pi, dx = sin(angle), dy = -cos(angle)
        let radius: Double = index < 72 ? 47 : index < 108 ? 33 : 40
        let speed = 130 + 270 * random(2), drift = (random(3) - 0.5) * 90
        // Air slows the throw, then the piece sinks at its own pace.
        let drag = 2.6, thrown = (1 - exp(-drag * time)) / drag
        let fallen = 105 * (time - thrown) * (1 + 0.5 * random(4))
        x = dx * radius + (dx * speed - dy * drift) * thrown
        y = dy * radius + (dy * speed + dx * drift - 70) * thrown + fallen
        turn = angle + (random(5) - 0.5) * 9 * time
        let flutter = abs(cos((3 + 5 * random(6)) * time))
        length = (3.8 + 2 * random(7)) * (0.25 + 0.75 * flutter)
        opacity = min(1, (life - time) / (life * 0.4)) * (0.6 + 0.4 * flutter)
        color = min(3, Int(random(8) * 4))
    }
}

/// One thing in a card that was shaken: whirled up, then sinking like snow in a globe. In shares of the card.
struct Flake {
    static let count = 90
    static let longest = 5.0

    let x, y, size, turn, opacity: Double
    let color: Int

    init(_ index: Int, at time: Double) {
        func random(_ seed: Double) -> Double {
            let value = sin(Double(index) * 91.7 + seed * 269.5) * 43758.5453
            return value - value.rounded(.down)
        }
        let whirl = exp(-1.5 * time), rise = 0.9 * random(1)
        let sway = 0.035 * sin(time * (1 + random(2)) + random(3) * 6.3) + 0.16 * (random(4) - 0.5) * sin(time * 7) * whirl
        // Evenly spread, where chance would leave gaps.
        x = (Double(index) * 0.618034).truncatingRemainder(dividingBy: 1) + sway
        // It leaves the bottom at once and comes back down slowly.
        let height = rise * (1 - exp(-6 * time)) + 0.1, sunk = (0.13 + 0.16 * random(6)) * max(0, time - 0.35)
        y = min(0.985, 1.05 - height + sunk)
        size = 0.7 + 0.6 * random(7)
        turn = random(8) * 6.3 + time * (random(9) - 0.5) * 5
        opacity = min(1, time * 8) * min(1, max(0, (Self.longest - 0.6 * random(10) - time) / 1.1))
        color = Int(random(11) * 12)
    }
}

/// Notices a card being shaken: a few quick turns from side to side.
struct ShakeSense {
    private var last = 0.0, extreme = 0.0, heading = 0.0
    private var turns: [Double] = []

    init(_ x: Double) {
        last = x
        extreme = x
    }

    mutating func moved(to x: Double, at time: Double) -> Bool {
        let step = x - last
        last = x
        if step * heading > 0 || heading == 0 {
            if step != 0 { heading = step > 0 ? 1 : -1 }
            extreme = x
        } else if abs(x - extreme) > 24 {
            heading = -heading
            extreme = x
            turns = turns.filter { time - $0 < 1 } + [time]
        }
        guard turns.count >= 3 else { return false }
        turns = []
        return true
    }
}
