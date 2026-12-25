import AppKit

/// How the words and numbers on the card are set.
enum Lettering {
    // TRIAL: one of these stays.
    static let trial = ProcessInfo.processInfo.environment["QG_LETTERS"] ?? "round"

    /// Numbers are a little larger than the 13.5 points of the words around them.
    static let value = trial == "old" ? 13.5 : 15.0

    private static var fonts: [String: NSFont] = [:]

    /// The system's letters. Numbers of one line of text are all equally wide, so columns line up and nothing jumps.
    static func font(_ size: Double, _ weight: NSFont.Weight, isEven: Bool = true) -> NSFont {
        let key = "\(size) \(weight.rawValue) \(isEven)"
        if let font = fonts[key] { return font }
        let plain = isEven ? NSFont.monospacedDigitSystemFont(ofSize: size, weight: weight) : NSFont.systemFont(ofSize: size, weight: weight)
        let font = trial == "round" ? plain.fontDescriptor.withDesign(.rounded).flatMap { NSFont(descriptor: $0, size: size) } ?? plain : plain
        // A long row asks for a size of its own; only a few are worth keeping.
        if fonts.count > 40 { fonts = [:] }
        fonts[key] = font
        return font
    }

    /// One line: a percent sign steps back behind its number, and the space between a number and a Chinese character is a thin one.
    static func line(_ string: String, size: Double, weight: NSFont.Weight, color: NSColor, style: NSParagraphStyle? = nil) -> NSAttributedString {
        if trial == "old" {
            var look: [NSAttributedString.Key: Any] = [.font: NSFont.monospacedDigitSystemFont(ofSize: size, weight: weight), .foregroundColor: color]
            look[.paragraphStyle] = style
            return NSAttributedString(string: string, attributes: look)
        }
        var look: [NSAttributedString.Key: Any] = [.font: font(size, weight), .foregroundColor: color]
        look[.paragraphStyle] = style
        let line = NSMutableAttributedString(string: string, attributes: look), units = Array(string.utf16)
        func isChinese(_ index: Int) -> Bool { units.indices.contains(index) && (0x2E80...0x9FFF).contains(units[index]) }
        func isNumber(_ index: Int) -> Bool { units.indices.contains(index) && (48...57).contains(units[index]) }
        for (index, unit) in units.enumerated() {
            let place = NSRange(location: index, length: 1)
            if unit == 32, isChinese(index - 1) && isNumber(index + 1) || isNumber(index - 1) && isChinese(index + 1) {
                line.addAttribute(.kern, value: -0.1 * size, range: place)
            } else if unit == 37, isNumber(index - 1) {
                line.addAttributes([
                    .font: font(size * 0.8, .semibold), .foregroundColor: color.withAlphaComponent(color.alphaComponent * 0.8),
                ], range: place)
            }
        }
        return line
    }

    /// Where the baseline goes for letters of `size` to look centered on `middle`: half a capital's height below it.
    static func baseline(_ middle: Double, size: Double) -> Double {
        middle + font(size, .bold).capHeight / 2
    }
}
