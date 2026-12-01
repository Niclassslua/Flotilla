import DesignSystem
import SessionKit
import SwiftUI

/// Variant "split": without and with, side by side and in sync. The same four moments play out on
/// both halves — an agent waiting, two agents on one checkout, switching agents, being away — as
/// chaos on the left and calm on the right, until the right side takes over the frame.
struct SplitFilm: View {
    let t: Double

    static let total = Int(b(16)) // 30s

    enum C {
        static let open = b(1)
        static let labels = b(1, 1)
        static let events: [Double] = [b(3), b(5), b(7), b(9)]
        static let keyPress = b(3, 2)
        static let approved = b(3, 2, 1)
        static let conflict = b(5, 1)
        static let takeover = b(11)
        static let takeoverCaption = b(11, 2)
        static let lockup = b(13)
        static let finalPing = b(14, 2)
    }

    static let cues: [String: [Double]] = [
        "open": [C.open], "labels": [C.labels], "events": C.events, "keyPress": [C.keyPress], "approved": [C.approved],
        "conflict": [C.conflict], "takeover": [C.takeover], "lockup": [C.lockup], "finalPing": [C.finalPing],
    ]
    static let acts: [String: [Double]] = [
        "intro": [0, b(3)], "events": [b(3), b(11)], "takeover": [b(11), b(13)], "end": [b(13), Double(total)],
    ]

    static let half = CGSize(width: 960, height: 1080)

    static let without = ["Waiting. Unnoticed.", "Two agents, one checkout.", "Context, copied by hand.", "Stalled while you're away."]
    static let with = ["Answered with one key.", "Every agent, its own worktree.", "Handed off, intact.", "Approved from your phone."]

    var body: some View {
        let take = ramp(t, C.takeover, C.takeover + 50, E.inOutQuint)
        let divider = lerp(960, 0, take)
        let e = C.events.lastIndex { $0 <= t }

        ZStack(alignment: .topLeading) {
            FC.canvas
            // Left: without.
            left(e)
                .frame(width: Self.half.width, height: Self.half.height)
                .saturation(0.15)
                .frame(width: divider, height: Film.height, alignment: .trailing)
                .clipped()
            // Right: with Flotilla.
            right(e, take: take)
                .frame(width: Film.width - divider, height: Film.height)
                .clipped()
                .offset(x: divider)
            // The divider and its labels.
            if take < 1 {
                Rectangle().fill(FC.originalAccent).frame(width: 2, height: Film.height).offset(x: divider - 1)
                    .opacity(ramp(t, C.open, C.open + 20))
                label("without", color: FC.textTertiary).position(x: divider - 480, y: 70)
                label("with flotilla", color: FC.textPrimary, dot: true).position(x: divider + 480 * (1 - take) + 960 * take, y: 70)
            }
            if let e, t < C.takeover {
                caption(Self.without[e], at: C.events[e] + 10, until: C.events[e] + 234, color: FC.textTertiary).position(x: 480, y: 990)
                caption(Self.with[e], at: C.events[e] + 16, until: C.events[e] + 234, color: FC.textPrimary).position(x: 1440, y: 990)
            }
            Headline(text: "One window for every agent.", t: t, at: C.takeoverCaption, until: C.lockup, size: 64)
                .shadow(color: .black.opacity(0.8), radius: 24)
                .position(x: 960, y: 1000)
            if t >= C.lockup - 10 { lockup }
        }
        .frame(width: Film.width, height: Film.height, alignment: .topLeading)
        .opacity(1 - ramp(t, Double(Self.total) - 24, Double(Self.total), E.inCubic))
    }

    private func label(_ text: String, color: Color, dot: Bool = false) -> some View {
        HStack(spacing: 0) {
            Text(text)
            if dot { Text(".").foregroundStyle(FC.originalAccent) }
        }
        .font(.system(size: 30, weight: .heavy, design: .rounded))
        .foregroundStyle(color)
        .opacity(ramp(t, C.labels, C.labels + 14))
    }

    private func caption(_ text: String, at: Double, until: Double, color: Color) -> some View {
        Headline(text: text, t: t, at: at, until: until, size: 38, weight: .semibold, color: color, stagger: 2)
            .opacity(t >= at - 1 && t < until ? 1 : 0)
    }

    // MARK: - Without

    @ViewBuilder
    private func left(_ e: Int?) -> some View {
        ZStack(alignment: .topLeading) {
            FC.canvas
            // A pile of terminals, always there.
            ForEach(0..<8, id: \.self) { i in
                let x: [CGFloat] = [60, 420, 180, 520, 40, 330, 600, 230]
                let y: [CGFloat] = [150, 190, 400, 440, 620, 660, 300, 820]
                let s = Fleet.sessions[i % 6]
                let waiting = i == 5 && e == 0
                TermWindow(session: s, chars: s.chars(t + 200, from: 0), waiting: waiting)
                    .frame(width: 440, height: 280)
                    .rotationEffect(.degrees([-3, 2, 4, -2, 3, -4, 1, -1][i]))
                    .offset(x: x[i], y: y[i])
                    .opacity(e == nil || e == 0 ? 1 : 0.45)
            }
            if e == 0 {
                // Nobody notices; the wait just grows.
                let minutes = Int((t - C.events[0]) / 240 * 42)
                Text(String(format: "waiting %d:%02d", minutes, Int(t * 7) % 60))
                    .font(.system(size: 46, weight: .bold, design: .monospaced))
                    .foregroundStyle(FC.statusCrashed)
                    .padding(.horizontal, 16).padding(.vertical, 8)
                    .background(Color.black.opacity(0.8), in: RoundedRectangle(cornerRadius: 10))
                    .position(x: 480, y: 560)
            }
            if e == 1 { conflict }
            if e == 2 { lostContext }
            if e == 3 { away }
        }
        .frame(width: Self.half.width, height: Self.half.height, alignment: .topLeading)
    }

    private var conflict: some View {
        let lines: [Line] = [
            .user("$ git merge flotilla/auth-migration"),
            .dim("Auto-merging src/auth/session.ts"),
            .del("CONFLICT (content): Merge conflict in src/auth/session.ts"),
            .dim("Auto-merging src/limiter.ts"),
            .del("CONFLICT (content): Merge conflict in src/limiter.ts"),
            .del("Automatic merge failed; fix conflicts and then commit."),
            .blank,
            .del("<<<<<<< HEAD"),
            .dim("  if (count > limit) throw new Error()"),
            .dim("======="),
            .dim("  if (!bucket.take()) return tooMany(res)"),
            .del(">>>>>>> flotilla/auth-migration"),
        ]
        return TerminalText(script: lines, chars: Int((t - C.conflict) * 3), rows: 20, size: 17)
            .padding(24)
            .frame(width: 860, height: 520, alignment: .topLeading)
            .background(Color.black.opacity(0.92), in: RoundedRectangle(cornerRadius: 12))
            .overlay(RoundedRectangle(cornerRadius: 12).strokeBorder(FC.statusCrashed.opacity(0.6)))
            .offset(x: 50, y: 250)
    }

    private var lostContext: some View {
        let start = C.events[2]
        let steps = ["copy the transcript…", "paste it into codex…", "\"summarize what you did\"…", "…where were we?"]
        return VStack(alignment: .leading, spacing: 26) {
            ForEach(steps.indices, id: \.self) { i in
                let p = ramp(t, start + 20 + Double(i) * 40, start + 34 + Double(i) * 40)
                let lost = ramp(t, start + 60 + Double(i) * 40, start + 100 + Double(i) * 40)
                Text(steps[i])
                    .font(.system(size: 34, weight: .semibold, design: .monospaced))
                    .foregroundStyle(FC.textSecondary)
                    .strikethrough(lost > 0.5 && i < 3, color: FC.statusCrashed)
                    .opacity(p * (1 - 0.6 * lost))
                    .blur(radius: 4 * lost * (i < 3 ? 1 : 0))
            }
        }
        .padding(34)
        .frame(width: 860, alignment: .leading)
        .background(Color.black.opacity(0.9), in: RoundedRectangle(cornerRadius: 12))
        .offset(x: 50, y: 330)
    }

    private var away: some View {
        let start = C.events[3]
        let hours = Int(ramp(t, start, start + 200, E.linear) * 3 * 60)
        return VStack(spacing: 18) {
            Text(String(format: "%d:%02d", 12 + hours / 60, hours % 60))
                .font(.system(size: 120, weight: .thin, design: .rounded))
                .foregroundStyle(FC.textPrimary)
                .monospacedDigit()
            Text("3 agents stalled, waiting for you")
                .font(.system(size: 30, weight: .semibold))
                .foregroundStyle(FC.statusCrashed)
                .opacity(ramp(t, start + 80, start + 100))
        }
        .frame(width: 860, height: 420)
        .background(Color.black.opacity(0.92), in: RoundedRectangle(cornerRadius: 16))
        .offset(x: 50, y: 300)
    }

    // MARK: - With

    @ViewBuilder
    private func right(_ e: Int?, take: Double) -> some View {
        let tiles: [TileState] = Fleet.sessions.indices.map { i in
            var s = TileState(chars: Fleet.sessions[i].chars(t + 200, from: 0))
            if i == 4 && e == 0 {
                if t < C.approved {
                    s.status = .permission
                    s.chars = min(s.chars, NeedsYouPanel.cap)
                    s.permission = ramp(t, C.events[0] + 10, C.events[0] + 24)
                    s.pressed = ramp(t, C.keyPress, C.keyPress + 4) * (1 - ramp(t, C.approved + 3, C.approved + 8))
                } else {
                    s.permission = 1 - ramp(t, C.approved, C.approved + 10)
                    s.selected = 1
                }
            }
            return s
        }
        let focus = e == 0 && take == 0 ? ramp(t, C.events[0], C.events[0] + 30, E.inOutCubic) * (1 - ramp(t, C.events[1] - 20, C.events[1], E.inOutCubic)) : 0
        let panel = e != nil && e! > 0 && take == 0
        ZStack(alignment: .topLeading) {
            // The app, filling the half now, the frame after the takeover.
            let scale = lerp(0.5, 1, take)
            let tileCenter = AppLayout.toStage(CGPoint(x: AppLayout.tile(4).midX, y: AppLayout.tile(4).midY))
            AppStage(t: t, detail: .grid(tiles), statuses: tiles.map(\.status))
                .scaleEffect(scale * (1 + 1.1 * focus), anchor: UnitPoint(x: lerp(0.5, tileCenter.x / Film.width, focus), y: lerp(0.5, tileCenter.y / Film.height, focus)))
                .frame(width: Film.width, height: Film.height)
                .offset(x: -480 * (1 - take))
                .blur(radius: panel ? 10 : 0)
                .opacity(panel ? 0.4 : 1)
            if e == 0 && take == 0 {
                let key = ramp(t, C.keyPress - 18, C.keyPress - 6, E.outBack) * (1 - ramp(t, C.approved + 8, C.approved + 18))
                Keycap(label: "1", pressed: tiles[4].pressed, size: 80).scaleEffect(0.6 + 0.4 * key).opacity(key).position(x: 820, y: 820)
            }
            if panel, let e {
                let inT = ramp(t, C.events[e], C.events[e] + 18, E.outQuint), outT = ramp(t, C.events[e] + 226, C.events[e] + 240, E.inCubic)
                Group {
                    switch e {
                    case 1: WorktreePanel(t: t - C.events[1] + Cue.feature[1])
                    case 2: HandoffPanel(t: t - C.events[2] + Cue.feature[2] - 10)
                    default: Phone(t: t - C.events[3] + Cue.phoneIn + 20).position(x: 615, y: 540)
                    }
                }
                .frame(width: 1230, height: 1080)
                .scaleEffect(e == 3 ? 0.8 : 0.72)
                .frame(width: Self.half.width, height: Self.half.height)
                .offset(y: -20 + 30 * (1 - inT))
                .opacity(inT * (1 - outT))
            }
        }
        .frame(width: max(1, Film.width - lerp(960, 0, take)), height: Film.height, alignment: .topLeading)
    }

    // MARK: - Lockup

    private var lockup: some View {
        let inT = ramp(t, C.lockup, C.lockup + 20, E.inOutCubic)
        let dot = Lockup.full(centeredOn: 960, 480, size: 170)
        return ZStack(alignment: .topLeading) {
            FC.canvas.opacity(inT)
            BrandLockup(dot: dot, size: 170, reveal: ramp(t, C.lockup + 10, C.lockup + 50, E.outExpo),
                        hull: ramp(t, C.lockup + 20, C.lockup + 36), sail: ramp(t, C.lockup + 26, C.lockup + 46, E.outBack),
                        dotScale: 1 + 0.2 * sin(.pi * ramp(t, C.finalPing, C.finalPing + 14, E.linear)))
                .opacity(inT)
            Ping(t: t, at: C.lockup + 10, center: dot, reach: 700)
            Ping(t: t, at: C.finalPing, center: dot, reach: 500)
            Headline(text: "Your agents, in formation.", t: t, at: C.lockup + 50, size: 44, weight: .semibold, color: FC.textSecondary)
                .position(x: 960, y: 690)
            Text(REPO_URL).font(.system(size: 22, weight: .medium, design: .monospaced)).foregroundStyle(FC.textTertiary)
                .opacity(ramp(t, C.finalPing, C.finalPing + 20))
                .position(x: 960, y: 780)
        }
        .frame(width: Film.width, height: Film.height, alignment: .topLeading)
    }
}
