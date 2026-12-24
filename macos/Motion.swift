import Foundation

/// The one way anything in the panel moves: toward its target, without overshoot, and from wherever it
/// already is, so a change halfway through never jumps.
struct Spring {
    var value: Double
    var target: Double
    private var velocity = 0.0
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

/// Light laid over a ring for a moment. Only one of these plays at a time; see `PanelView.step`.
struct Glow {
    /// A festival's own movement.
    var party = 0.0, partyPhase = 0.0
    /// A light going round while a refresh you asked for is running.
    var search = 0.0, searchPhase = 0.0
    /// Three slow blinks when little is left.
    var warning = 0.0

    /// How close the travelling light is to a mark.
    func searchLight(_ index: Int) -> Double {
        guard search > 0 else { return 0 }
        let behind = (searchPhase * 52 - Double(index)).truncatingRemainder(dividingBy: 72)
        return search * max(0, 1 - (behind < 0 ? behind + 72 : behind) / 18)
    }

    static func blink(_ seconds: Double) -> Double {
        guard seconds > 0, seconds < 3 else { return 0 }
        return pow(sin(seconds * .pi), 2)
    }
}
