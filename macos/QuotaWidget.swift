import SwiftUI
import WidgetKit

private struct QuotaEntry: TimelineEntry {
    let date: Date
    let snapshot: Snapshot?
}

private struct QuotaTimeline: TimelineProvider {
    func placeholder(in context: Context) -> QuotaEntry {
        QuotaEntry(date: .now, snapshot: nil)
    }

    func getSnapshot(in context: Context, completion: @escaping (QuotaEntry) -> Void) {
        completion(QuotaEntry(date: .now, snapshot: Snapshot.load()))
    }

    func getTimeline(in context: Context, completion: @escaping (Timeline<QuotaEntry>) -> Void) {
        let now = Date.now
        let refresh = now.addingTimeInterval(15 * 60)
        let snapshot = Snapshot.load()
        let resets = snapshot?.providers.flatMap { $0.windows.map(\.resetAt) } ?? []
        let dates = Set(resets.map { Date(timeIntervalSince1970: $0 / 1000) })
            .filter { $0 > now && $0 < refresh }.sorted()
        completion(Timeline(entries: ([now] + dates).map { QuotaEntry(date: $0, snapshot: snapshot) }, policy: .after(refresh)))
    }
}

private struct DialView: View {
    let dial: Dial
    let look: Festival
    let size: CGFloat

    var body: some View {
        Image(nsImage: dialArtwork(dial, look: look))
            .resizable()
            .frame(width: size, height: size)
            .accessibilityHidden(true)
    }
}

private struct DialLegend: View {
    let dial: Dial

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            ForEach(dial.hands) { hand in
                let tint = Tint.of(dial.provider)
                let color = hand.id == dial.hands.last?.id ? tint.color(0) : tint.inner.color(0)
                HStack(spacing: 3) {
                    Capsule().fill(Color(nsColor: color)).frame(width: 2, height: 8)
                    Text(hand.title).foregroundStyle(.white.opacity(0.85))
                    if hand.remaining != nil { Text(hand.value).fontWeight(.semibold) }
                    Text(dial.isStale ? "待刷新" : hand.caption).foregroundStyle(.white.opacity(0.73))
                }
                .lineLimit(1)
                .minimumScaleFactor(0.75)
                .accessibilityElement(children: .combine)
            }
        }
        .font(.system(size: 9))
        .monospacedDigit()
    }
}

private struct QuotaWidgetView: View {
    let entry: QuotaEntry
    let family: WidgetFamily
    private var now: Double { entry.date.timeIntervalSince1970 * 1000 }
    private var providers: [Provider] { entry.snapshot?.providers ?? placeholderProviders }
    private var look: Festival {
        Festival.on(entry.date, allFull: providers.allSatisfy { !$0.windows.isEmpty && $0.windows.allSatisfy { $0.remaining == 100 } }) ?? .none
    }

    private var refreshURL: URL { URL(string: "quotaglass://refresh")! }

    private var reminder: String? {
        if let at = entry.snapshot?.resetSignal?.scheduled?.at, at > now {
            return "Codex 重置预告 · \(countdown(at, now: now))"
        }
        if let bank = providers.first(where: { $0.id == "codex" })?.bankPlan, bank.count > 0 {
            let detail = bank.expiresAt.map { $0 > now ? "\(countdown($0, now: now))到期" : "已到期" }
            return "Codex 重置券 \(bank.count) 张" + (detail.map { " · " + $0 } ?? "")
        }
        return nil
    }

    var body: some View {
        Group {
            if family == .systemSmall {
                VStack(alignment: .leading, spacing: 2) {
                    ForEach(providers) { provider in
                        let dial = provider.dial(at: now)
                        HStack(spacing: 5) {
                            DialView(dial: dial, look: look, size: 33)
                            DialLegend(dial: dial)
                        }
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .accessibilityElement(children: .contain)
                        .accessibilityLabel(provider.name)
                    }
                }
            } else {
                VStack(spacing: 10) {
                    HStack(alignment: .top, spacing: 5) {
                        ForEach(providers) { provider in
                            let dial = provider.dial(at: now)
                            VStack(spacing: 7) {
                                DialView(dial: dial, look: look, size: family == .systemLarge ? 98 : 85)
                                DialLegend(dial: dial)
                            }
                            .frame(maxWidth: .infinity)
                            .accessibilityElement(children: .contain)
                            .accessibilityLabel(provider.name)
                        }
                    }
                    if family == .systemLarge {
                        Divider().overlay(.white.opacity(0.16)).padding(.vertical, 3)
                        ForEach(providers) { provider in
                            let weekly = provider.windows.filter { $0.resetAt > now }.max { ($0.durationMinutes ?? 0) < ($1.durationMinutes ?? 0) }
                            let budget = provider.status == "stale" ? nil : weekly?.plan?.budgetToday
                            HStack {
                                Text(provider.id == "claude" ? "Claude" : provider.name).fontWeight(.medium)
                                Spacer()
                                Text("今日建议 \(budget.map(percent) ?? "—")").foregroundStyle(.white.opacity(0.78))
                            }
                        }
                        if let reminder {
                            Text(reminder).frame(maxWidth: .infinity, alignment: .leading).foregroundStyle(.white.opacity(0.78))
                        }
                    }
                }
            }
        }
        .font(.system(size: 12))
        .foregroundStyle(.white)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .containerBackground(for: .widget) {
            Rectangle().fill(.ultraThinMaterial)
                .environment(\.colorScheme, .dark)
        }
        .widgetURL(refreshURL)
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

    var body: some View { QuotaWidgetView(entry: entry, family: family) }
}
