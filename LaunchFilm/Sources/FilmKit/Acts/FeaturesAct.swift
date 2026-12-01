import DesignSystem
import SwiftUI

/// 0:22 — One feature every three bars. The words take a column on the left: the headline, then a
/// sentence that says what's actually going on. The product rides a track on the right, full-bleed
/// and cropped close enough to read every detail. Panels never leave an empty frame: each one
/// slides off to the left as the next arrives from the right.
struct FeaturesAct: View {
    let t: Double

    static let viewport = CGRect(x: 690, y: 0, width: 1230, height: 1080)

    static let copy: [(eyebrow: String, lines: [String], body: String)] = [
        ("01  ATTENTION", ["See who", "needs you."],
         "When an agent stops for a permission or a question, its tile lights up. Answer with a single key, and it carries on."),
        ("02  WORKTREES", ["Every agent,", "its own branch."],
         "Each session runs in its own git worktree, so agents never touch each other's files. Merge back when the work is done."),
        ("03  HANDOFF", ["Hand off", "mid-conversation."],
         "Move a session from Claude Code to Codex without starting over. Flotilla rewrites the transcript into the new agent's own format: no summary, no model, no tokens spent."),
        ("04  BOARD", ["The whole fleet,", "at a glance."],
         "Every session on one board, sorted by what it needs from you: working, waiting for you, or ready for review."),
        ("05  REVIEW", ["Review it.", "Then ship it."],
         "Read every change before it lands, leave comments the agent picks up, and merge into main in one step."),
    ]

    /// How far either side of a change the track moves: the outgoing panel starts leaving a little
    /// before the downbeat, the incoming one settles a little after it.
    static let lead: Double = 18, settle: Double = 28

    var body: some View {
        let i = max(0, min(4, Cue.feature.lastIndex { $0 <= t } ?? 0))
        let start = Cue.feature[i], end = start + Cue.featureLength
        // The next panel is already on its way in during the last few frames of this one.
        let next = i < 4 && t >= end - Self.lead ? i + 1 : nil

        ZStack(alignment: .topLeading) {
            Backdrop(t: t, intensity: 0.8)
            LinearGradient(colors: [FC.canvas.opacity(0.9), FC.canvas.opacity(0.2)], startPoint: .leading, endPoint: .trailing)

            track(i)
            if let next { track(next) }

            VStack(alignment: .leading, spacing: 0) {
                Headline(text: Self.copy[i].eyebrow, t: t, at: start + 2, until: end - 2, size: 17, weight: .semibold,
                         color: FC.originalAccent, stagger: 1)
                    .padding(.bottom, 22)
                ForEach(Self.copy[i].lines.indices, id: \.self) { k in
                    Headline(text: Self.copy[i].lines[k], t: t, at: start + 6 + Double(k) * 6, until: end - 2, size: 68)
                }
                explanation(Self.copy[i].body, at: start + 30, until: end - 2)
                    .padding(.top, 30)
            }
            .frame(width: 560, alignment: .leading)
            .offset(x: 110, y: 330)

            progress
        }
        .frame(width: Film.width, height: Film.height, alignment: .topLeading)
    }

    /// The sentence under the headline: it rises in once the headline has landed, and stays long
    /// enough to read.
    private func explanation(_ text: String, at: Double, until: Double) -> some View {
        let p = ramp(t, at, at + 24, E.outQuint)
        let out = ramp(t, until - 14, until, E.inCubic)
        return Text(text)
            .font(.system(size: 26, weight: .medium))
            .lineSpacing(7)
            .foregroundStyle(FC.textSecondary)
            .fixedSize(horizontal: false, vertical: true)
            .frame(width: 520, alignment: .leading)
            .opacity(p * (1 - out))
            .offset(y: 14 * (1 - p))
            .blur(radius: 8 * (1 - p) + 12 * out)
    }

    /// Panel `k` on the track: in from the right, out to the left, turning slightly as it goes so
    /// the move reads as depth rather than a flat wipe.
    private func track(_ k: Int) -> some View {
        let start = Cue.feature[k], end = start + Cue.featureLength
        // The first panel is a match cut from the Grid's tile, so it resolves in place instead.
        let enter = k == 0 ? 1 : ramp(t, start - Self.lead + 6, start + Self.settle, E.outQuint)
        let resolve = k == 0 ? ramp(t, start, start + 16, E.outCubic) : 1
        let exit = k == 4 ? 0 : ramp(t, end - Self.lead, end + 12, E.inOutCubic)
        let x = 620 * (1 - enter) - 700 * exit
        return panel(k)
            .frame(width: Self.viewport.width, height: Self.viewport.height)
            .scaleEffect((0.93 + 0.07 * enter) * (1 - 0.08 * exit) * (1.1 - 0.1 * resolve))
            .rotation3DEffect(.degrees(16 * (1 - enter) - 18 * exit), axis: (x: 0, y: 1, z: 0), perspective: 0.4)
            .blur(radius: 10 * exit + 12 * (1 - resolve))
            .opacity(min(1, enter * 1.6) * (1 - exit) * resolve)
            .offset(x: Self.viewport.minX + x)
    }

    /// Five ticks under the copy: where we are in the tour of features.
    private var progress: some View {
        let show = ramp(t, Cue.feature[0] + 10, Cue.feature[0] + 30) * (1 - ramp(t, Act.features.range.upperBound - 16, Act.features.range.upperBound))
        return HStack(spacing: 8) {
            ForEach(0..<5, id: \.self) { k in
                let p = ramp(t, Cue.feature[k], Cue.feature[k] + Cue.featureLength, E.linear)
                Capsule().fill(Color.white.opacity(0.14))
                    .overlay(alignment: .leading) {
                        Capsule().fill(FC.originalAccent).frame(width: 44 * p)
                    }
                    .frame(width: 44, height: 4)
                    .clipShape(Capsule())
            }
        }
        .opacity(show)
        .offset(x: 112, y: 860)
    }

    @ViewBuilder
    private func panel(_ i: Int) -> some View {
        switch i {
        case 0: NeedsYouPanel(t: t)
        case 1: WorktreePanel(t: t)
        case 2: HandoffPanel(t: t)
        case 3: BoardPanel(t: t)
        default: DiffPanel(t: t)
        }
    }
}
