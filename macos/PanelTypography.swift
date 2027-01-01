import Foundation

/// Layout measured in the card's logical points. These helpers decide only
/// typography/spacing: they never change a reading, a reset time, or a label.
struct ResetFooterLayout {
    let label: String
    let items: [String]
    let labelWidth: Double
    let itemWidths: [Double]
    let gap: Double
    let labelSize = 10.5
    let itemSize: Double

    var width: Double { labelWidth + itemWidths.reduce(0, +) + gap * Double(items.count) }

    static func fit(_ entries: [String], width: Double, measure: (String, Double) -> Double) -> Self? {
        guard !entries.isEmpty, width > 0 else { return nil }
        // Preserve all real entries and their full wording first. Shrink the
        // decorative gutters before a shorter heading or a dropped entry.
        for count in stride(from: entries.count, through: 1, by: -1) {
            let items = Array(entries.prefix(count))
            // Keep all real timestamps before reducing emphasis or falling back.
            for itemSize in [11.5,11.0,10.5,10.0] {
                for label in ["周额重置", "周重置"] {
                    let labelWidth = measure(label, 10.5).rounded(.up)
                    let itemWidths = items.map { measure($0, itemSize).rounded(.up) }
                    let gap = min(16, ((width - labelWidth - itemWidths.reduce(0, +)) / Double(count)).rounded(.down))
                    if gap >= (itemSize==11.5 ? 8 : 6) {
                        return Self(label: label, items: items, labelWidth: labelWidth, itemWidths: itemWidths, gap: gap, itemSize:itemSize)
                    }
                }
            }
        }
        // During a narrow transition there may be no readable full entry yet.
        // Never make a phantom timestamp or draw half a reset time.
        return nil
    }
}

/// The two existing 28-point controls are aligned with the detail's right
/// content margin. The status caption fits between the measured title and
/// the controls, so it cannot overprint either.
struct DetailHeadingLayout {
    static let buttonWidth = 28.0
    static let controlGap = 10.0
    static let textGap = 12.0
    let titleWidth: Double
    let statusOffset: Double
    let statusWidth: Double
    let refreshOffset: Double
    let moreOffset: Double

    static func fit(width: Double, title: Double, status: Double) -> Self {
        let more = max(0, width - buttonWidth)
        let refresh = max(0, more - buttonWidth)
        let right = max(0, refresh - controlGap)
        let title = min(title.rounded(.up), right)
        let statusWidth = min(status.rounded(.up), max(0, right - title - textGap))
        return Self(titleWidth: title, statusOffset: right - statusWidth, statusWidth: statusWidth,
                    refreshOffset: refresh, moreOffset: more)
    }
}

/// Stable title, value and caption columns within each group of detail rows.
/// Use one measurement for all of the visible windows, not ad-hoc offsets
/// that shift when 100% turns into 9%. Reserve the numeric column first;
/// allow narrower gaps, then constrain genuinely long custom titles.
struct DetailQuotaColumns {
    let titleWidth: Double
    let valueOffset: Double
    let valueWidth: Double
    let captionOffset: Double
    let captionWidth: Double
    let gap: Double

    static func fit(width: Double, titles: [Double], values: [Double], captions: [Double]) -> Self? {
        guard !titles.isEmpty, width > 8 else { return nil }
        let minimumGap = 4.0, preferredGap = 8.0
        let titleNeed = max(0, titles.max() ?? 0).rounded(.up)
        let value = min(max(0, values.max() ?? 0).rounded(.up), max(0, width - 2 * minimumGap))
        let captionNeed = max(0, captions.max() ?? 0).rounded(.up)
        var title = min(max(36, titleNeed), max(0, width - value - 2 * minimumGap))
        // Drop only unused padding before making an actual label compete.
        if title + value + captionNeed + 2 * minimumGap > width {
            title = min(title, titleNeed)
        }
        if title + value + captionNeed + 2 * minimumGap > width {
            let room = max(0, width - value - 2 * minimumGap)
            let protectedCaption = min(captionNeed, room * 0.60)
            title = min(title, max(0, room - protectedCaption))
        }
        let gap = max(minimumGap, min(preferredGap, ((width - title - value - captionNeed) / 2).rounded(.down)))
        let valueOffset = title + gap
        let captionOffset = valueOffset + value + gap
        return Self(titleWidth: title, valueOffset: valueOffset, valueWidth: value,
                    captionOffset: captionOffset, captionWidth: max(0, width - captionOffset), gap: gap)
    }
}
