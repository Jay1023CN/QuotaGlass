import SwiftUI
import WidgetKit

private struct QuotaEntry: TimelineEntry {
    let date: Date
    let snapshot: Snapshot?
    var pages: [WidgetSize: WidgetPage] = [:]
}

private struct QuotaTimeline: TimelineProvider {
    func placeholder(in context: Context) -> QuotaEntry {
        QuotaEntry(date: .now, snapshot: nil)
    }

    func getSnapshot(in context: Context, completion: @escaping (QuotaEntry) -> Void) {
        completion(QuotaEntry(date: .now, snapshot: Snapshot.load(), pages: WidgetPage.load()))
    }

    func getTimeline(in context: Context, completion: @escaping (Timeline<QuotaEntry>) -> Void) {
        let now = Date.now
        let refresh = now.addingTimeInterval(15 * 60)
        let snapshot = Snapshot.load()
        let pages = WidgetPage.load()
        let resets = snapshot?.providers.flatMap { $0.windows.map(\.resetAt) } ?? []
        let dates = Set(resets.map { Date(timeIntervalSince1970: $0 / 1000) })
            .filter { $0 > now && $0 < refresh }.sorted()
        completion(Timeline(entries: ([now] + dates).map { QuotaEntry(date: $0, snapshot: snapshot, pages: pages) }, policy: .after(refresh)))
    }
}

private func shortCountdown(_ caption: String) -> String {
    let parts = caption.split(separator: " ")
    if parts.count > 2, parts[1] == "天" || parts[1] == "时" { return "\(parts[0])\(parts[1])后" }
    return caption.replacingOccurrences(of: " ", with: "")
}

private struct DialLegend: View {
    let dial: Dial

    var body: some View {
        VStack(alignment: .leading, spacing: 3) {
            ForEach(dial.hands, id: \.id) { hand in
                let tint = Tint.of(dial.provider)
                let color = hand.id == dial.hands.last?.id ? tint.color(0) : tint.inner.color(0)
                HStack(spacing: 3) {
                    Capsule().fill(Color(nsColor: color)).frame(width: 2, height: 9)
                    Text(hand.title.replacingOccurrences(of: " 小时", with: "时").replacingOccurrences(of: " ", with: ""))
                    if hand.remaining != nil { Text(hand.value).fontWeight(.semibold) }
                    Text(dial.isStale ? "待刷新" : shortCountdown(hand.caption))
                        .foregroundStyle(.white.opacity(0.92))
                }
                .lineLimit(1)
                .minimumScaleFactor(0.94)
                .accessibilityElement(children: .combine)
            }
        }
        .font(.system(size: 12, weight: .medium)).monospacedDigit()
    }
}

private struct QuotaWidgetView: View {
    let entry: QuotaEntry
    let size: WidgetSize
    private var page: WidgetPage { entry.pages[size] ?? WidgetPage() }
    private var now: Double { entry.date.timeIntervalSince1970 * 1000 }
    private var readings: [Reading] {
        (entry.snapshot?.providers ?? placeholderProviders).map { provider in
            Reading(provider, event: entry.snapshot?.events?.last { $0.provider == provider.id }, now: now)
        }
    }
    private var look: Festival {
        Festival.on(entry.date, allFull: readings.allSatisfy { $0.isConnected && $0.dial.tightest.remaining == 100 }) ?? .none
    }

    private func action(_ path: String) -> URL { URL(string: "quotaglass://widget/\(size.rawValue)/\(path)")! }

    private var expanded: Reading? { readings.first { $0.id == page.provider } }

    var body: some View {
        VStack(spacing: size == .large ? 8 : 4) {
            if size == .small && expanded == nil {
                ForEach(readings) { reading in
                    Link(destination: action("details/\(reading.id)")) {
                        HStack(spacing: 5) {
                            artwork(reading.dial, width: 34)
                            DialLegend(dial: reading.dial)
                            Spacer(minLength: 0)
                        }
                    }
                    .accessibilityLabel("\(reading.name) 额度明细")
                }
            } else {
                dials
                if size != .small { layoutDots }
            }
            if let expanded { details(expanded) }
        }
        .foregroundStyle(.white)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .containerBackground(.black.opacity(0.14), for: .widget)
    }

    private var dials: some View {
        let height: CGFloat = size == .large ? (expanded == nil ? 105 : 95) : expanded == nil ? 76 : size == .small ? 39 : 52
        return HStack(alignment: .top, spacing: 3) {
            ForEach(readings) { reading in
                let main = reading.id == readings.first?.id
                let width = page.layout == .spotlight && !main ? height * 0.74 : height
                Link(destination: action("details/\(reading.id)")) {
                    VStack(spacing: 3) {
                        artwork(reading.dial, width: width, gauge: page.layout == .gauges)
                            .frame(height: height)
                        if expanded == nil { DialLegend(dial: reading.dial) }
                    }
                    .frame(maxWidth: .infinity)
                }
                .accessibilityElement(children: .contain)
                .accessibilityLabel("\(reading.name) 额度明细")
                .accessibilityAddTraits(expanded?.id == reading.id ? .isSelected : [])
            }
        }
    }

    private var layoutDots: some View {
        HStack(spacing: 4) {
            ForEach(Arrangement.allCases, id: \.rawValue) { layout in
                Link(destination: action("layout/\(layout.rawValue)")) {
                    Circle().fill(.white.opacity(page.layout == layout ? 1 : 0.48))
                        .frame(width: 5, height: 5).frame(width: 25, height: 13)
                }
                .accessibilityLabel(layout.title)
                .accessibilityAddTraits(page.layout == layout ? .isSelected : [])
            }
        }
    }

    private func details(_ reading: Reading) -> some View {
        VStack(alignment: .leading, spacing: size == .large ? 6 : 3) {
            Divider().overlay(.white.opacity(0.18))
            HStack(spacing: 5) {
                Text(reading.name).fontWeight(.semibold).lineLimit(1)
                Spacer(minLength: 0)
                Link(destination: URL(string: "quotaglass://refresh")!) {
                    Image(systemName: "arrow.clockwise").frame(width: 24)
                }
                .accessibilityLabel("刷新额度")
            }
            ForEach(reading.dial.hands, id: \.id) { hand in
                HStack(spacing: 5) {
                    Text(hand.title)
                    if hand.remaining != nil { Text(hand.value).fontWeight(.semibold) }
                    Spacer(minLength: 1)
                    Text(reading.isStale ? "待刷新" : hand.caption).foregroundStyle(.white.opacity(0.9))
                }
                .lineLimit(1)
                .minimumScaleFactor(0.92)
            }
            if size == .large {
                ForEach(Array(reading.notes.enumerated()), id: \.offset) { _, row in
                    if case .note(let label, let value) = row {
                        HStack {
                            Text(label).foregroundStyle(.white.opacity(0.84))
                            Spacer(minLength: 2)
                            Text(value).fontWeight(.medium)
                        }
                        .lineLimit(1)
                    }
                }
            }
        }
        .font(.system(size: size == .small ? 11 : 13))
        .monospacedDigit()
    }

    @ViewBuilder private func artwork(_ dial: Dial, width: CGFloat, gauge: Bool = false) -> some View {
        let image = Image(nsImage: dialArtwork(dial, look: look, gauge: gauge)).resizable()
        Group {
            if #available(macOS 15.0, *) {
                image.widgetAccentedRenderingMode(.fullColor)
            } else {
                image
            }
        }
        .scaledToFit().frame(width: width)
        .accessibilityHidden(true)
    }
}

@main
struct QuotaGlassWidget: Widget {
    var body: some WidgetConfiguration {
        StaticConfiguration(kind: "QuotaGlass", provider: QuotaTimeline()) { entry in
            QuotaWidgetContent(entry: entry)
        }
        .configurationDisplayName("额度计划")
        .description("查看 Codex、Claude 和 Antigravity 的额度表盘和重置倒计时。")
        .supportedFamilies([.systemSmall, .systemMedium, .systemLarge])
    }
}

private struct QuotaWidgetContent: View {
    let entry: QuotaEntry
    @Environment(\.widgetFamily) private var family

    var body: some View {
        QuotaWidgetView(entry: entry, size: family == .systemSmall ? .small : family == .systemMedium ? .medium : .large)
    }
}
