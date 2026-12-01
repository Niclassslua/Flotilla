import DesignSystem
import SessionKit
import SwiftUI

/// 0:00 — An orange field irises down to a cursor. One terminal opens: easy. Then they rain in,
/// "Six is chaos." slams in too big for the frame, and under the pile one agent is waiting on you.
/// Everything implodes into its orange dot.
struct ScatterAct: View {
    let t: Double

    // Window centers, sizes and resting tilt. Index 9 is the one waiting for input.
    static let windows: [(x: CGFloat, y: CGFloat, w: CGFloat, h: CGFloat, rot: Double)] = [
        (960, 470, 760, 440, 0), (470, 300, 640, 400, -4), (1440, 310, 660, 420, 3), (560, 780, 700, 420, 2),
        (1400, 790, 640, 400, -3), (270, 560, 560, 380, 5), (1680, 560, 560, 400, -5), (860, 230, 600, 360, 2),
        (1120, 880, 620, 360, -2), (1160, 610, 640, 390, 1), (380, 900, 580, 360, -6), (1580, 200, 560, 340, 4),
        (740, 600, 600, 380, -3), (1540, 960, 560, 340, 2), (220, 210, 520, 340, -2), (1020, 400, 620, 380, 3),
    ]
    static let waitingIndex = 9

    static var waitingDot: CGPoint {
        let w = windows[waitingIndex]
        return CGPoint(x: w.x - w.w / 2 + 28, y: w.y + w.h / 2 - 32)
    }

    var body: some View {
        let implode = ramp(t, Cue.implode, Cue.implode + 26, E.inExpo)
        let spotlight = ramp(t, Cue.waiting, Cue.waiting + 10)

        ZStack {
            FC.canvas
            iris
            pile(implode: implode, spotlight: spotlight)
                .tabletop(10 * (1 - implode), yaw: -2)

            Headline(text: "One agent is easy.", t: t, at: Cue.easy, until: Cue.rain + 14, size: 88)
                .position(x: 960, y: 860)
            SlamType(text: "Six is chaos.", t: t, at: Cue.chaos, until: Cue.waiting, size: 330)
                .shadow(color: .black.opacity(0.7), radius: 40)
                .position(x: 960, y: 560)
            Headline(text: "Which one needs you?", t: t, at: Cue.waiting + 6, until: Cue.implode + 8, size: 76)
                .shadow(color: .black, radius: 30)
                .position(x: 960, y: 150)

            relayDot(implode: implode, spotlight: spotlight)
        }
        .frame(width: Film.width, height: Film.height)
    }

    /// The film opens on a full orange field that closes down onto the dot.
    @ViewBuilder
    private var iris: some View {
        let close = ramp(t, 0, 26, E.inOutExpo)
        if t < Cue.firstWindow + 6 {
            let r = lerp(1400, 9, close)
            let blink = t > 26 && Int((t - 26) / 8) % 2 == 1 ? 0.25 : 1
            Circle().fill(FC.originalAccent)
                .frame(width: 2 * r, height: 2 * r)
                .opacity(t > 26 ? blink * (1 - ramp(t, Cue.firstWindow, Cue.firstWindow + 6)) : 1)
                .position(x: 960, y: 470)
        }
    }

    private func pile(implode: Double, spotlight: Double) -> some View {
        ZStack {
            ForEach(Self.windows.indices, id: \.self) { i in
                window(i, implode: implode, spotlight: spotlight)
            }
        }
        .frame(width: Film.width, height: Film.height)
    }

    @ViewBuilder
    private func window(_ i: Int, implode: Double, spotlight: Double) -> some View {
        let at = Cue.scatterPops[i]
        if t >= at {
            let w = Self.windows[i]
            let isWaiting = i == Self.waitingIndex
            // The first window unfolds from the cursor; the rest fall in from above and land on the beat.
            let land = ramp(t, at, at + (i == 0 ? 20 : 13), i == 0 ? E.outExpo : E.outQuint)
            let fromY: CGFloat = i == 0 ? w.y : w.y - 900
            let target = Self.waitingDot
            let pos = CGPoint(x: lerp(w.x, target.x, implode), y: lerp(lerp(fromY, w.y, land), target.y, implode))
            let session = Fleet.sessions[i % 6]
            TermWindow(session: session, chars: session.chars(t, from: at - 30), waiting: isWaiting && t >= Cue.waiting, glow: isWaiting ? spotlight : 0)
                .frame(width: w.w, height: w.h)
                .scaleEffect((i == 0 ? lerp(0.02, 1, land) : lerp(1.15, 1, land)) * (1 - 0.97 * implode))
                .rotationEffect(.degrees(lerp(i == 0 ? 0 : w.rot * 4, w.rot, land) * (1 - implode)))
                .opacity(min(1, (t - at) / 4) * (isWaiting ? 1 : 1 - 0.72 * spotlight))
                .position(pos)
                .zIndex(isWaiting && t >= Cue.waiting ? 100 : Double(i))
        }
    }

    /// Born as the waiting session's status dot, handed to act 2 as the wordmark's period.
    @ViewBuilder
    private func relayDot(implode: Double, spotlight: Double) -> some View {
        if t >= Cue.waiting {
            let fly = ramp(t, Cue.implode + 12, Cue.silence + 4, E.inOutCubic)
            let r = lerp(7, Lockup.radius(size: MarkAct.size), fly)
            let breathe = 1 + 0.3 * sin((t - Cue.waiting) / 4.8) * (1 - fly)
            Circle().fill(FC.originalAccent)
                .frame(width: 2 * r * breathe, height: 2 * r * breathe)
                .shadow(color: FC.originalAccent.opacity(0.9 * spotlight), radius: 16)
                .position(lerp(Self.waitingDot, MarkAct.startDot, fly))
        }
    }
}

/// A plain terminal window: the fleet as it looks without Flotilla.
struct TermWindow: View {
    let session: Session
    let chars: Int
    var waiting = false
    var glow: Double = 0

    var command: String {
        switch session.agent {
        case .codexCLI: "codex"
        case .openCode: "opencode"
        default: "claude"
        }
    }

    var body: some View {
        VStack(spacing: 0) {
            ZStack {
                HStack(spacing: 7) {
                    ForEach(0..<3, id: \.self) { _ in Circle().fill(Color.white.opacity(0.2)).frame(width: 11, height: 11) }
                    Spacer()
                }
                Text("\(command) — ~/\(session.project) — zsh").font(.system(size: 11, weight: .medium)).foregroundStyle(FC.textTertiary)
            }
            .padding(.horizontal, 11).frame(height: 28).background(FC.surfaceElevated)
            VStack(alignment: .leading, spacing: 8) {
                TerminalText(script: session.script, chars: chars, rows: 13, size: 11.5, cursor: !waiting)
                if waiting {
                    HStack(spacing: 10) {
                        Color.clear.frame(width: 12, height: 12) // the relay dot is drawn above, in frame space
                        Text("Waiting for input").font(.system(size: 13, weight: .semibold, design: .monospaced)).foregroundStyle(FC.statusWaitingForInput)
                    }
                }
            }
            .padding(12)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            .background(FC.terminalCanvas)
        }
        .clipShape(RoundedRectangle(cornerRadius: 11, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 11, style: .continuous)
            .strokeBorder(glow > 0 ? FC.statusWaitingForInput.opacity(glow) : Color.white.opacity(0.14), lineWidth: 1 + 1.5 * glow))
        .shadow(color: .black.opacity(0.6), radius: 26, y: 14)
    }
}
