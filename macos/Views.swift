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

/// Deep at the start of a ring, bright at its leading edge.
private let ringTints: [String: [Color]] = [
    "codex": [rgb(0x1261FF), rgb(0x3AA2FF), rgb(0x7BE6FF)],
    "claude": [rgb(0xE2441F), rgb(0xFF7D4D), rgb(0xFFC48F)],
    "antigravity": [rgb(0x5A2BF0), rgb(0x9465FF), rgb(0xDCAEFF)],
]

private func rgb(_ hex: Int) -> Color {
    Color(
        red: Double(hex >> 16 & 0xFF) / 255,
        green: Double(hex >> 8 & 0xFF) / 255,
        blue: Double(hex & 0xFF) / 255
    )
}

private func ringTint(_ id: String, remaining: Double) -> [Color] {
    remaining <= 10 ? [rgb(0xC4001F), rgb(0xFF2D3D), rgb(0xFF8A80)] : ringTints[id] ?? [.white, .white, .white]
}

/// Part of a circle, measured clockwise from the top. The share animates.
private struct Arc: Shape {
    var from = 0.0
    var share: Double
    var inset = 0.0

    var animatableData: Double {
        get { share }
        set { share = newValue }
    }

    func path(in rect: CGRect) -> Path {
        var path = Path()
        path.addArc(
            center: CGPoint(x: rect.midX, y: rect.midY), radius: rect.width / 2 - inset,
            startAngle: .degrees(from * 360 - 90), endAngle: .degrees((from + share) * 360 - 90), clockwise: false
        )
        return path
    }
}

/// A glowing tube resting in a groove cut into the glass.
struct GlassRing: View {
    let id: String
    let remaining: Double

    private let radius = 36.5
    private let width = 10.0
    private var share: Double { min(remaining / 100, 0.9999) }
    private var line: StrokeStyle { StrokeStyle(lineWidth: width, lineCap: .round) }

    var body: some View {
        ZStack {
            groove
            if remaining > 0 {
                let colors = ringTint(id, remaining: remaining)
                Arc(share: share).stroke(colors[1], style: line).blur(radius: 6).opacity(0.5)
                tube(colors)
                glint
            }
        }
        .frame(width: radius * 2, height: radius * 2)
    }

    private var groove: some View {
        ZStack {
            Circle().stroke(rgb(0x080E32).opacity(0.2), lineWidth: width)
            // Shade under the upper lips, light caught by the lower ones.
            ZStack {
                Arc(from: 0.75, share: 0.5, inset: -width / 2 - 0.6).stroke(.black.opacity(0.42), lineWidth: 2.4)
                Arc(from: 0.25, share: 0.5, inset: width / 2 + 0.6).stroke(.black.opacity(0.42), lineWidth: 2.2)
            }
            .offset(y: 1.4)
            .blur(radius: 1.6)
            .mask(Circle().stroke(lineWidth: width))
            Arc(from: 0.325, share: 0.35, inset: -width / 2 - 0.2).stroke(.white.opacity(0.3), lineWidth: 0.6)
            Arc(from: 0.825, share: 0.35, inset: width / 2 + 0.2).stroke(.white.opacity(0.3), lineWidth: 0.6)
        }
    }

    private func tube(_ colors: [Color]) -> some View {
        // The round cap reaches back past the top, so the gradient starts there too.
        let cap = 0.035
        let end = min(share + cap * 2, 0.99)
        return ZStack {
            Arc(share: share).stroke(
                AngularGradient(
                    stops: [
                        .init(color: colors[0], location: 0),
                        .init(color: colors[1], location: end * 0.55),
                        .init(color: colors[2], location: end),
                        .init(color: colors[0], location: 1),
                    ],
                    center: .center,
                    startAngle: .degrees(-90 - cap * 360), endAngle: .degrees(270 - cap * 360)
                ),
                style: line
            )
            ZStack {
                Arc(share: share, inset: width / 2)
                    .stroke(rgb(0x00001E).opacity(0.3), style: StrokeStyle(lineWidth: 2.6, lineCap: .round))
                Arc(share: share, inset: 2.3 - width / 2)
                    .stroke(.white.opacity(0.42), style: StrokeStyle(lineWidth: 1.9, lineCap: .round))
            }
            .blur(radius: 1.3)
            Arc(share: share, inset: 0.3 - width / 2).stroke(.white.opacity(0.55), lineWidth: 0.7).blur(radius: 0.35)
        }
        .mask(Arc(share: share).stroke(style: line))
    }

    private var glint: some View {
        Circle()
            .fill(RadialGradient(
                stops: [
                    .init(color: .white.opacity(0.62), location: 0),
                    .init(color: .white.opacity(0.2), location: 0.45),
                    .init(color: .clear, location: 1),
                ],
                center: .center, startRadius: 0, endRadius: width * 0.62
            ))
            .frame(width: width, height: width)
            .offset(y: -radius)
            .rotationEffect(.degrees(share * 360))
    }
}

/// The same tube, laid flat.
struct LevelBar: View {
    let id: String
    let remaining: Double

    var body: some View {
        GeometryReader { proxy in
            Capsule().fill(.black.opacity(0.24).shadow(.inner(color: .black.opacity(0.4), radius: 1, y: 1)))
            Capsule()
                .fill(LinearGradient(colors: ringTint(id, remaining: remaining), startPoint: .leading, endPoint: .trailing))
                .overlay(Capsule().fill(LinearGradient(
                    colors: [.white.opacity(0.45), .clear], startPoint: .top, endPoint: UnitPoint(x: 0.5, y: 0.45)
                )))
                .frame(width: proxy.size.width * min(max(remaining, 0), 100) / 100)
        }
        .frame(height: 6)
    }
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
    // Spelled out because the Command Line Tools ship without the macro behind @State.
    private let hovering = State(initialValue: false)

    private var remaining: Double { min(max(reading.headline?.remaining ?? 0, 0), 100) }

    var body: some View {
        Button(action: toggle) {
            VStack(spacing: 4) {
                ZStack {
                    GlassRing(id: reading.id, remaining: remaining)
                    ProviderMark(id: reading.id, size: 29)
                        .foregroundStyle(LinearGradient(
                            colors: [.white, .white.opacity(0.86)], startPoint: .top, endPoint: .bottom
                        ))
                        .opacity(reading.headline == nil ? 0.55 : 1)
                }
                .frame(width: 96, height: 96)
                .animation(reduceMotion ? nil : .spring(duration: 0.8, bounce: 0.12), value: remaining)

                HStack(alignment: .firstTextBaseline, spacing: 1) {
                    if let headline = reading.headline {
                        Text("\(Int(headline.remaining.rounded()))").font(.system(size: 21, weight: .semibold))
                        Text("%").font(.system(size: 13, weight: .semibold)).opacity(0.8)
                    } else {
                        Text("—").font(.system(size: 21, weight: .semibold))
                    }
                }
                .monospacedDigit()
                .frame(height: 26)
            }
            .scaleEffect(hovering.wrappedValue && !reduceMotion ? 1.04 : 1)
            .opacity(isDimmed ? 0.45 : reading.isStale ? 0.6 : 1)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .onHover { inside in withAnimation(.easeOut(duration: 0.15)) { hovering.wrappedValue = inside } }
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
                LevelBar(id: id, remaining: quota.remaining)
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
            .padding(.horizontal, 11)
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
