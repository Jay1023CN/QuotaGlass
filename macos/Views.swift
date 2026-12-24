import SwiftUI

final class PanelState: ObservableObject {
    @Published private(set) var expanded: String?
    /// Stays set while the detail closes, so it does not go blank on the way out.
    @Published private(set) var shown: String?

    func open(_ id: String?) {
        expanded = id
        if let id { shown = id }
    }
}

private let ringTints: [String: [Color]] = [
    "codex": [Color(red: 0.56, green: 0.95, blue: 1), Color(red: 0.23, green: 0.63, blue: 1)],
    "claude": [Color(red: 1, green: 0.82, blue: 0.60), Color(red: 1, green: 0.48, blue: 0.35)],
    "antigravity": [Color(red: 0.89, green: 0.72, blue: 1), Color(red: 0.55, green: 0.42, blue: 1)],
]

private func tint(_ id: String, remaining: Double) -> LinearGradient {
    let colors: [Color] = remaining <= 10
        ? [Color(red: 1, green: 0.45, blue: 0.42), Color(red: 1, green: 0.18, blue: 0.22)]
        : ringTints[id] ?? [.white, .white]
    return LinearGradient(colors: colors, startPoint: .topLeading, endPoint: .bottomTrailing)
}

private let marks = Dictionary(uniqueKeysWithValues: ringTints.keys.compactMap { id in
    Bundle.main.url(forResource: id, withExtension: "svg").flatMap(NSImage.init(contentsOf:)).map { (id, $0) }
})

struct ProviderMark: View {
    let id: String
    let size: Double

    var body: some View {
        if let mark = marks[id] {
            Image(nsImage: mark).renderingMode(.template).resizable().scaledToFit().frame(width: size, height: size)
        }
    }
}

/// The small note that says why an allowance changed.
struct EventBubble: View {
    let event: QuotaEvent
    let open: () -> Void

    var body: some View {
        let now = Date().timeIntervalSince1970 * 1000
        Button(action: open) {
            HStack(spacing: 14) {
                ProviderMark(id: event.provider, size: 26)
                VStack(alignment: .leading, spacing: 3) {
                    Text(event.title(now: now)).font(.system(size: 13, weight: .semibold))
                    ForEach(event.body(now: now), id: \.self) {
                        Text($0).font(.system(size: 11.5, weight: .medium)).monospacedDigit()
                    }
                }
                .lineLimit(1)
                Spacer(minLength: 0)
            }
            .padding(.horizontal, 20)
            .frame(width: Metrics.width, height: Metrics.bubbleHeight)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .foregroundStyle(.white)
        .shadow(color: .black.opacity(0.3), radius: 2.5, y: 1)
    }
}

struct QuotaRing: View {
    let reading: Reading
    let isDimmed: Bool
    let toggle: () -> Void
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var hovering = false

    private var remaining: Double { min(max(reading.headline?.remaining ?? 0, 0), 100) }

    var body: some View {
        Button(action: toggle) {
            VStack(spacing: 8) {
                ZStack {
                    Circle().stroke(.black.opacity(0.2), lineWidth: 8)
                    if remaining > 0 {
                        Circle()
                            .trim(from: 0, to: remaining / 100)
                            .rotation(.degrees(-90))
                            .stroke(
                                tint(reading.id, remaining: remaining),
                                style: StrokeStyle(lineWidth: 8, lineCap: .round)
                            )
                    }
                    ProviderMark(id: reading.id, size: 27)
                        .opacity(reading.headline == nil ? 0.55 : 1)
                }
                .frame(width: 68, height: 68)
                .padding(4)
                .animation(reduceMotion ? nil : .easeInOut(duration: 0.5), value: remaining)

                Text(reading.headline.map { percent($0.remaining) } ?? "—")
                    .font(.system(size: 20, weight: .semibold))
                    .monospacedDigit()
                    .frame(height: 24)
            }
            .scaleEffect(hovering && !reduceMotion ? 1.04 : 1)
            .opacity(isDimmed ? 0.45 : reading.isStale ? 0.6 : 1)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .onHover { inside in withAnimation(.easeOut(duration: 0.15)) { hovering = inside } }
        .help(reading.name)
        .accessibilityLabel(reading.name)
        .accessibilityValue(reading.headline.map { "剩余 " + percent($0.remaining) } ?? "未连接")
        .accessibilityHint("展开或收起明细")
    }
}

struct DetailLine: View {
    let id: String
    let line: Reading.Line
    let now: Double

    var body: some View {
        HStack(spacing: 8) {
            switch line {
            case .window(let quota):
                Text(quota.name).frame(width: 42, alignment: .leading)
                GeometryReader { proxy in
                    Capsule().fill(.black.opacity(0.2))
                    Capsule().fill(tint(id, remaining: quota.remaining))
                        .frame(width: proxy.size.width * min(max(quota.remaining, 0), 100) / 100)
                }
                .frame(height: 5)
                Text(percent(quota.remaining)).frame(width: 34, alignment: .trailing)
                Text(clock(quota.resetAt, now: now) + " 重置").frame(width: 102, alignment: .trailing)
            case .group(let name):
                Text(name).fontWeight(.semibold)
                Spacer(minLength: 0)
            case .note(let title, let value):
                Text(title)
                Spacer(minLength: 0)
                Text(value)
            }
        }
        .font(.system(size: 11.5, weight: .medium))
        .monospacedDigit()
        .lineLimit(1)
        .frame(height: Metrics.line)
    }
}

struct QuotaPanel: View {
    @ObservedObject var model: Model
    @ObservedObject var state: PanelState
    let resize: () -> Void
    let showMenu: () -> Void
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        TimelineView(.periodic(from: .now, by: 30)) { context in
            content(now: context.date.timeIntervalSince1970 * 1000)
        }
        .foregroundStyle(.white)
        .frame(width: Metrics.width)
        .frame(maxHeight: .infinity, alignment: .top)
    }

    private func content(now: Double) -> some View {
        let readings = model.readings(now: now)
        return VStack(spacing: 0) {
            HStack(spacing: 0) {
                ForEach(readings) { reading in
                    QuotaRing(
                        reading: reading,
                        isDimmed: state.expanded != nil && state.expanded != reading.id,
                        toggle: { toggle(reading.id) }
                    )
                    .frame(maxWidth: .infinity)
                }
            }
            .padding(.horizontal, 12)
            .frame(height: Metrics.rings)

            if let reading = readings.first(where: { $0.id == state.shown }) {
                let isOpen = state.expanded != nil
                detail(reading, now: now)
                    .frame(height: isOpen ? Metrics.detail(reading) : 0, alignment: .top)
                    .clipped()
                    .opacity(isOpen ? 1 : 0)
                    .accessibilityHidden(!isOpen)
            }

            if let failure = model.failure {
                Text(failure)
                    .font(.system(size: 11.5, weight: .medium))
                    .frame(height: Metrics.failure, alignment: .top)
            }
        }
        .shadow(color: .black.opacity(0.3), radius: 2.5, y: 1)
    }

    private func detail(_ reading: Reading, now: Double) -> some View {
        VStack(spacing: 0) {
            HStack(spacing: 8) {
                Text(reading.name).font(.system(size: 14, weight: .semibold))
                Spacer()
                Text(model.refreshing ? "正在更新" : updatedText(model.snapshot, now: now))
                    .font(.system(size: 11.5, weight: .medium))
                Button(action: showMenu) {
                    Image(systemName: "ellipsis")
                        .font(.system(size: 12, weight: .semibold))
                        .frame(width: 24, height: 24)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .help("更多")
                .accessibilityLabel("更多")
            }
            .frame(height: Metrics.detailHeader)
            ForEach(Array(reading.lines.enumerated()), id: \.offset) { _, line in
                DetailLine(id: reading.id, line: line, now: now)
            }
        }
        .padding(.horizontal, 24)
        .help(reading.help)
    }

    private func toggle(_ id: String) {
        withAnimation(reduceMotion ? nil : .easeInOut(duration: panelAnimation)) {
            state.open(state.expanded == id ? nil : id)
        }
        resize()
    }
}
