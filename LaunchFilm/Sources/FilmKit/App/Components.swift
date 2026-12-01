import DesignSystem
import SessionKit
import SwiftUI

typealias FC = FlotillaColors

extension Line.Tone {
    var color: Color {
        switch self {
        case .user: FC.textPrimary
        case .tool: FC.textPrimary.opacity(0.9)
        case .dim: FC.textTertiary
        case .ok: FC.statusWorking
        case .add: FC.diffAdded
        case .del: FC.diffRemoved
        case .warn: FC.statusWaitingForInput
        }
    }
}

/// Terminal output streamed character by character: `chars` characters of `script` are visible,
/// scrolled so only the last `rows` lines show.
struct TerminalText: View {
    let script: [Line]
    let chars: Int
    var rows = 40
    var size: CGFloat = 10.5
    var cursor = true

    var body: some View {
        let lines = Self.visible(script, chars).suffix(rows)
        VStack(alignment: .leading, spacing: size * 0.42) {
            ForEach(Array(lines.enumerated()), id: \.offset) { i, line in
                let last = i == lines.count - 1
                (styled(line) + (cursor && last ? Text("█").foregroundStyle(FC.textPrimary.opacity(0.85)) : Text("")))
                    .lineLimit(1)
            }
        }
        .font(.system(size: size, weight: .regular, design: .monospaced))
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
    }

    private func styled(_ line: Line) -> Text {
        let t = line.text
        if line.tone == .tool, let first = t.first, "⏺•⚙".contains(first) {
            return Text(String(first)).foregroundStyle(FC.statusWorking) + Text(t.dropFirst()).foregroundStyle(line.tone.color)
        }
        let weight: Font.Weight = line.tone == .user ? .semibold : .regular
        return Text(t).foregroundStyle(line.tone.color).fontWeight(weight)
    }

    static func cost(of line: Line) -> Int { max(line.text.count, 6) }
    static func cost(of lines: some Sequence<Line>) -> Int { lines.reduce(0) { $0 + cost(of: $1) } }

    static func visible(_ script: [Line], _ chars: Int) -> [Line] {
        var budget = max(0, chars)
        var out: [Line] = []
        for line in script {
            let cost = cost(of: line)
            if budget >= cost {
                out.append(line)
                budget -= cost
            } else {
                out.append(Line(text: String(line.text.prefix(budget)), tone: line.tone))
                break
            }
        }
        return out
    }
}

struct StatusDot: View {
    let status: Status
    var size: CGFloat = 6
    var body: some View {
        Circle().fill(status.color).frame(width: size, height: size)
            .shadow(color: status.color.opacity(status == .working ? 0 : 0.8), radius: status.needsYou ? 4 : 0)
    }
}

/// The dark capsule behind a status dot in the tile bar.
struct StatusDotCapsule: View {
    let status: Status
    var body: some View {
        Capsule().fill(Color.white.opacity(0.06)).frame(width: 18, height: 12)
            .overlay(StatusDot(status: status, size: 6))
    }
}

struct AgentMark: View {
    let agent: AgentKind
    var size: CGFloat = 16
    var body: some View {
        ProviderLogo(agent: agent).frame(width: size, height: size)
    }
}

struct Keycap: View {
    let label: String
    var pressed: Double = 0
    var size: CGFloat = 44

    var body: some View {
        Text(label)
            .font(.system(size: size * 0.42, weight: .semibold))
            .foregroundStyle(FC.textPrimary)
            .frame(minWidth: size, minHeight: size)
            .padding(.horizontal, size * 0.18)
            .background(
                RoundedRectangle(cornerRadius: size * 0.22, style: .continuous)
                    .fill(FC.surfaceElevated)
                    .overlay(RoundedRectangle(cornerRadius: size * 0.22, style: .continuous)
                        .fill(FC.originalAccent.opacity(0.55 * pressed)))
                    .overlay(RoundedRectangle(cornerRadius: size * 0.22, style: .continuous)
                        .strokeBorder(FC.separatorStrong, lineWidth: 1))
                    .shadow(color: .black.opacity(0.5), radius: 0, y: 3 * (1 - pressed))
            )
            .offset(y: 2 * pressed)
    }
}

/// Words that rise into place one by one from `at` and leave blurred by `until` — the film's type voice.
struct Headline: View {
    let text: String
    let t: Double
    let at: Double
    var until: Double = .infinity
    var size: CGFloat = 72
    var weight: Font.Weight = .bold
    var color: Color = FC.textPrimary
    var stagger: Double = 3
    var align: HorizontalAlignment = .leading

    var body: some View {
        let words = text.split(separator: " ").map(String.init)
        let out = until.isFinite ? ramp(t, until - 14, until, E.inCubic) : 0
        HStack(alignment: .firstTextBaseline, spacing: size * 0.24) {
            ForEach(Array(words.enumerated()), id: \.offset) { i, word in
                let p = ramp(t, at + Double(i) * stagger, at + Double(i) * stagger + 20, E.outQuint)
                Text(word)
                    .offset(y: size * 0.45 * (1 - p))
                    .opacity(p)
                    .blur(radius: 10 * (1 - p))
            }
        }
        .font(.system(size: size, weight: weight))
        .tracking(-size * 0.028)
        .foregroundStyle(color)
        .opacity(1 - out)
        .blur(radius: 14 * out)
        .offset(x: size * 0.3 * out)
        .fixedSize()
    }
}

/// Type set too big for the frame, slammed in: it lands from 125% with a hard ease and a blur.
struct SlamType: View {
    let text: String
    let t: Double
    let at: Double
    var until: Double = .infinity
    var size: CGFloat = 360
    var color: Color = FC.textPrimary

    var body: some View {
        let p = ramp(t, at, at + 9, E.outExpo)
        let out = until.isFinite ? ramp(t, until - 10, until, E.inCubic) : 0
        Text(text)
            .font(.system(size: size, weight: .heavy))
            .tracking(-size * 0.045)
            .foregroundStyle(color)
            .fixedSize()
            .scaleEffect(1.25 - 0.25 * p + 0.04 * ramp(t, at + 9, at + 90, E.linear))
            .blur(radius: 18 * (1 - p) + 20 * out)
            .opacity(t >= at ? min(1, p * 1.5) * (1 - out) : 0)
    }
}

/// The permission prompt Claude Code draws in the terminal.
struct PermissionPrompt: View {
    let command: String
    let reason: String
    var pressed: Double = 0

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text("Bash command").fontWeight(.semibold).foregroundStyle(FC.statusWaitingForInput)
            VStack(alignment: .leading, spacing: 3) {
                Text("  \(command)").foregroundStyle(FC.textPrimary)
                Text("  \(reason)").foregroundStyle(FC.textTertiary)
            }
            Text("Do you want to proceed?").foregroundStyle(FC.textPrimary)
            VStack(alignment: .leading, spacing: 3) {
                Text("❯ 1. Yes")
                    .foregroundStyle(FC.statusReady)
                    .padding(.horizontal, 4)
                    .background(FC.statusReady.opacity(0.25 * pressed))
                Text("  2. Yes, and don't ask again for this command").foregroundStyle(FC.textSecondary)
                Text("  3. No, and tell Claude what to do differently").foregroundStyle(FC.textSecondary)
            }
        }
        .font(.system(size: 10.5, design: .monospaced))
        .padding(10)
        .frame(maxWidth: .infinity, alignment: .leading)
        .overlay(RoundedRectangle(cornerRadius: 6).strokeBorder(FC.statusWaitingForInput.opacity(0.7), lineWidth: 1))
    }
}
