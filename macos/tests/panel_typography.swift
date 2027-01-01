import AppKit

@main struct PanelTypographyHarness {
    static func main() {
        func measure(_ value: String, _ size: Double, _ weight: NSFont.Weight = .medium) -> Double {
            Lettering.line(value, size: size, weight: weight, color: .white).size().width
        }
        let ordinary = ["Codex 预计今天 8:00", "Claude 今天 10:30"]
        let full = ResetFooterLayout.fit(ordinary, width: 488) { measure($0, $1) }!
        precondition(full.items == ordinary && full.label == "周额重置" && full.gap == 16 && full.width <= 488)
        let triple = ["Claude 1月4日 7:22", "Codex 1月4日 10:52", "Anti 1月5日 17:22"]
        let all = ResetFooterLayout.fit(triple,width:488) { measure($0,$1) }!
        precondition(all.items == triple && all.width <= 488)
        // Exact measurable case: the original preferred-gap formula would
        // discard a truthful second item, but spacing alone is enough.
        let necessary = full.labelWidth + full.itemWidths.reduce(0, +)
        let snug = ResetFooterLayout.fit(ordinary, width: necessary + 22) { measure($0, $1) }!
        precondition(snug.items == ordinary && snug.label == "周额重置" && snug.gap == 11 && snug.width <= necessary + 22)
        let long = ["Codex 预计12月31日 18:30", "Claude 明天 10:30"]
        let tight = ResetFooterLayout.fit(long, width: 308) { measure($0, $1) }!
        precondition(tight.items.first == long.first && tight.width <= 308 && tight.gap >= 6 && tight.itemSize >= 10)
        let only = ResetFooterLayout.fit(long, width: 180) { measure($0, $1) }
        precondition(only == nil || (only!.items == [long.first] && only!.width <= 180))

        for width in [300.0, 480.0] {
            let title = measure("Antigravity", 15, .bold)
            let state = measure("999 小时前更新", 12)
            let heading = DetailHeadingLayout.fit(width: width, title: title, status: state)
            precondition(heading.moreOffset + DetailHeadingLayout.buttonWidth == width)
            precondition(heading.refreshOffset + DetailHeadingLayout.buttonWidth == heading.moreOffset)
            precondition(heading.titleWidth + DetailHeadingLayout.textGap <= heading.statusOffset)
            precondition(heading.statusOffset + heading.statusWidth + DetailHeadingLayout.controlGap <= heading.refreshOffset)
            precondition(heading.titleWidth >= title && heading.statusWidth >= state)
        }
        let titles = ["5 小时", "7 天"].map { measure($0, 13.5, .bold) }
        let remaining = ["100%", "9%"].map { measure($0, Lettering.size(of: $0), .bold) }
        let countdowns = ["4 小时 59 分钟后重置", "6 天 23 小时后重置"].map { measure($0, 13.5) }
        for width in [226.0, 300.0] {
            let columns = DetailQuotaColumns.fit(width: width, titles: titles, values: remaining, captions: countdowns)!
            precondition(columns.valueWidth >= remaining.max()!)
            precondition(columns.titleWidth + columns.gap == columns.valueOffset)
            precondition(columns.valueOffset + columns.valueWidth + columns.gap == columns.captionOffset)
            precondition(columns.captionOffset + columns.captionWidth <= width + 0.001)
            precondition(columns.captionWidth >= countdowns.max()! || 13.5 * columns.captionWidth / countdowns.max()! >= 11.5)
        }
        let extreme = DetailQuotaColumns.fit(width: 226, titles: [300], values: [42], captions: [135])!
        precondition(extreme.titleWidth < 300 && extreme.valueWidth == 42 && extreme.captionWidth > 80)
        precondition(extreme.captionOffset + extreme.captionWidth <= 226 + 0.001)
        let budgetWidth=measure("今日建议 12.3%",11.5)
        let compact=measure("7 天",11.5,.bold)+measure("100%",Lettering.size(of:"100%",beside:11.5),.bold)+budgetWidth+13
        // Existing card fits all provider rows proportionally; even with a tenth
        // percentage point, the required size stays at least 10pt.
        precondition(11.5*146/max(compact,146)>=10)
        print("Mac panel typography: measured footer, header and quota columns passed")
    }
}
