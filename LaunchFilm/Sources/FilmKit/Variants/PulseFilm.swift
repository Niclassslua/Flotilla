import DesignSystem
import SessionKit
import SwiftUI

/// Variant "pulse": a 32-second spot cut to a driving 128 BPM track. Every cut lands on a
/// downbeat, and the orange dot keeps time: it pulses on the kick from the first frame, swallows
/// a pile of terminals, drops into the lockup, and rides along as the period of each headline.
///
/// The product shots are the main film's own acts and panels, played on this film's clock: one of
/// their beats becomes one of ours (`Pulse.main`), so everything they do still lands on the beat.
struct PulseFilm: View {
    let t: Double

    static let total = Int(Pulse.p(18).rounded(.up)) // 17 bars ≈ 31.9s

    /// The scenes, as (first bar, one past the last), 1-based on this film's clock.
    enum Scene: Int, CaseIterable {
        case intro, drop, fleet, answer, branch, handoff, phone, end

        var bars: (Int, Int) {
            switch self {
            case .intro: (1, 3)
            case .drop: (3, 4)
            case .fleet: (4, 6)
            case .answer: (6, 8)
            case .branch: (8, 10)
            case .handoff: (10, 12)
            case .phone: (12, 15)
            case .end: (15, 18)
            }
        }

        var range: Range<Double> { Pulse.p(bars.0)..<Pulse.p(bars.1) }

        /// Where this scene starts in the main film's time, for scenes that replay it.
        var mainStart: Double? {
            switch self {
            case .fleet: Cue.drop2
            case .answer: Cue.feature[0]
            case .branch: f(1, 0.75)
            case .handoff: f(2, 0.75)
            case .phone: Cue.phoneIn
            case .end: Cue.pullBack
            default: nil
            }
        }

        /// Frames over which the previous scene dissolves into this one; nil cuts on the downbeat.
        var dissolve: Double? {
            switch self {
            case .answer: 6 // the match cut from the Grid's tile
            case .phone: 10
            case .end: 18
            default: nil
            }
        }

        static func at(_ t: Double) -> Scene { allCases.last { $0.range.lowerBound <= t } ?? .intro }
    }

    /// Intro windows: where each lands, and on which eighth of bar 2.
    static let windows: [(x: CGFloat, y: CGFloat, rot: Double)] = [
        (420, 300, -4), (1500, 330, 3), (640, 790, 2), (1290, 800, -3),
        (260, 640, 5), (1680, 690, -5), (960, 210, 1), (980, 900, -2),
    ]
    static let windowPops: [Double] = (0..<8).map { Pulse.p(2, Double($0) / 2) }
    static let implode = Pulse.p(2, 3)

    static let features: [(eyebrow: String, title: String, body: String)] = [
        ("ATTENTION", "Answer it", "When an agent needs permission, its tile lights up. One key, and it carries on."),
        ("WORKTREES", "Branch it", "Every agent works in its own git worktree. No collisions, clean merges."),
        ("HANDOFF", "Hand it off", "Move a session from Claude Code to Codex mid-conversation. The transcript is rewritten, not summarized: 0 tokens."),
    ]

    var body: some View {
        let scene = Scene.at(t)
        ZStack {
            FC.canvas
            content(scene)
            if let d = scene.dissolve, let prev = Scene(rawValue: scene.rawValue - 1), t < scene.range.lowerBound + d {
                content(prev).opacity(1 - ramp(t, scene.range.lowerBound, scene.range.lowerBound + d, E.inOutCubic))
            }
            // A white flash on the two drops.
            Color.white.opacity(0.22 * (1 - ramp(t, Pulse.p(3), Pulse.p(3) + 10)) * (t >= Pulse.p(3) ? 1 : 0))
            Color.white.opacity(0.18 * (1 - ramp(t, Pulse.p(16), Pulse.p(16) + 10)) * (t >= Pulse.p(16) ? 1 : 0))
        }
        .frame(width: Film.width, height: Film.height)
        .clipped()
    }

    @ViewBuilder
    private func content(_ scene: Scene) -> some View {
        let mt = scene.mainStart.map { Pulse.main(t, from: scene.range.lowerBound, to: $0) } ?? t
        switch scene {
        case .intro: intro
        case .drop: drop
        case .fleet: FleetAct(t: mt)
        case .answer: feature(0, mt: mt, scene: scene)
        case .branch: feature(1, mt: mt, scene: scene)
        case .handoff: feature(2, mt: mt, scene: scene)
        case .phone: CompanionAct(t: mt)
        case .end: EndAct(t: mt)
        }
    }

    // MARK: - Intro

    private var intro: some View {
        let implode = ramp(t, Self.implode, Pulse.p(3) - 4, E.inCubic)
        let dot = MarkAct.startDot
        return ZStack {
            Backdrop(t: t, intensity: 0.5)
            ForEach(Self.windows.indices, id: \.self) { i in
                let at = Self.windowPops[i]
                if t >= at {
                    let w = Self.windows[i]
                    let land = ramp(t, at, at + 10, E.outQuint)
                    let session = Fleet.sessions[i % 6]
                    TermWindow(session: session, chars: session.chars(t, from: at - 40))
                        .frame(width: 440, height: 270)
                        .scaleEffect(lerp(1.2, 1, land) * (1 - 0.97 * implode))
                        .rotationEffect(.degrees(w.rot * (1 - implode)))
                        .opacity(min(1, (t - at) / 3))
                        .position(lerp(CGPoint(x: w.x, y: w.y), dot, implode))
                }
            }
            Headline(text: "You run coding agents.", t: t, at: Pulse.p(1, 0, 2), until: Pulse.p(2) + 2, size: 76)
                .position(x: 960, y: 700)
            Headline(text: "Lots of them.", t: t, at: Pulse.p(2), until: Self.implode + 4, size: 76)
                .position(x: 960, y: 700)
            Circle().fill(FC.originalAccent)
                .frame(width: 18, height: 18)
                .scaleEffect(Pulse.kick(t) * (1 + 0.6 * implode))
                .shadow(color: FC.originalAccent.opacity(0.7), radius: 14)
                .position(dot)
        }
        .frame(width: Film.width, height: Film.height)
    }

    // MARK: - Drop

    private var drop: some View {
        let s = Pulse.p(3)
        let reveal = ramp(t, s, s + 26, E.outExpo)
        let hull = ramp(t, s + 6, s + 18, E.inOutCubic)
        let sail = ramp(t, s + 10, s + 26, E.outBack)
        let bloom = ramp(t, s, s + 40, E.outCubic)
        let out = ramp(t, Pulse.p(4) - 10, Pulse.p(4), E.inCubic)
        let lock = CGPoint(x: lerp(MarkAct.startDot.x, MarkAct.finalDot.x, reveal), y: MarkAct.finalDot.y)
        return ZStack {
            FC.canvas
            Backdrop(t: t, intensity: 0.9)
                .mask(Circle().frame(width: 4600 * bloom, height: 4600 * bloom).position(MarkAct.startDot))
            Ping(t: t, at: s, center: MarkAct.startDot, reach: 900)
            BrandLockup(dot: lock, size: MarkAct.size, reveal: reveal, hull: hull, sail: sail, dotScale: Pulse.kick(t, from: s + 30))
            Headline(text: "The command center for your coding agents.", t: t, at: Pulse.p(3, 1, 2), until: Pulse.p(4), size: 38,
                     weight: .medium, color: FC.textSecondary)
                .position(x: 960, y: 690)
        }
        .scaleEffect(1 + 0.04 * ramp(t, s, Pulse.p(4), E.linear))
        .opacity(1 - out)
        .frame(width: Film.width, height: Film.height)
    }

    // MARK: - Features

    private func feature(_ i: Int, mt: Double, scene: Scene) -> some View {
        let s = scene.range.lowerBound
        let copy = Self.features[i]
        // The first panel is cut from the Grid's tile, so it's already in place.
        let enter = i == 0 ? 1 : ramp(t, s, s + 14, E.outQuint)
        let slam = ramp(t, s, s + 9, E.outExpo)
        // No fade out: each feature cuts (or dissolves) straight into the next scene on the downbeat.
        let out = 0.0
        return ZStack(alignment: .topLeading) {
            Backdrop(t: t, intensity: 0.8)
            LinearGradient(colors: [FC.canvas.opacity(0.9), FC.canvas.opacity(0.2)], startPoint: .leading, endPoint: .trailing)
            panel(i, mt: mt)
                .frame(width: FeaturesAct.viewport.width, height: FeaturesAct.viewport.height)
                .scaleEffect(0.96 + 0.04 * enter)
                .opacity(enter * (1 - out))
                .offset(x: FeaturesAct.viewport.minX + 80 * (1 - enter) - 40 * out)

            VStack(alignment: .leading, spacing: 0) {
                Text(copy.eyebrow)
                    .font(.system(size: 17, weight: .semibold)).tracking(1.5)
                    .foregroundStyle(FC.originalAccent)
                    .opacity(ramp(t, s + 2, s + 12))
                    .padding(.bottom, 18)
                // The headline slams in on the downbeat; its period is the dot, pulsing on the kick.
                HStack(alignment: .lastTextBaseline, spacing: 4) {
                    Text(copy.title)
                        .font(.system(size: 92, weight: .heavy))
                        .tracking(-92 * 0.04)
                        .foregroundStyle(FC.textPrimary)
                    Circle().fill(FC.originalAccent)
                        .frame(width: 20, height: 20)
                        .scaleEffect(Pulse.kick(t, from: s + 8))
                        .alignmentGuide(.lastTextBaseline) { d in d[.bottom] }
                }
                .fixedSize()
                .scaleEffect(1.18 - 0.18 * slam, anchor: .leading)
                .blur(radius: 14 * (1 - slam))
                .opacity(min(1, slam * 1.5))
                Text(copy.body)
                    .font(.system(size: 28, weight: .medium))
                    .lineSpacing(6)
                    .foregroundStyle(FC.textSecondary)
                    .fixedSize(horizontal: false, vertical: true)
                    .frame(width: 520, alignment: .leading)
                    .opacity(ramp(t, s + 14, s + 34))
                    .offset(y: 10 * (1 - ramp(t, s + 14, s + 34, E.outQuint)))
                    .padding(.top, 26)
            }
            .opacity(1 - out)
            .offset(x: 110, y: 360)
        }
        .frame(width: Film.width, height: Film.height, alignment: .topLeading)
    }

    @ViewBuilder
    private func panel(_ i: Int, mt: Double) -> some View {
        switch i {
        case 0: NeedsYouPanel(t: mt)
        case 1: WorktreePanel(t: mt)
        default: HandoffPanel(t: mt)
        }
    }

    // MARK: - Sync points

    /// A main-film moment, on this film's clock, within `scene`.
    static func ours(_ main: Double, in scene: Scene) -> Double {
        scene.range.lowerBound + (main - scene.mainStart!) * Pulse.beat / Film.beat
    }

    static var cues: [String: [Double]] {
        [
            "windowPops": windowPops, "implode": [implode], "drop": [Pulse.p(3)], "descriptor": [Pulse.p(3, 1, 2)],
            "fleet": [Pulse.p(4)], "landings": Cue.landings.map { ours($0, in: .fleet) },
            "scenes": Scene.allCases.map(\.range.lowerBound),
            "keyPress": [ours(Cue.keyPress, in: .answer)], "approved": [ours(Cue.approved, in: .answer)],
            "permission": [ours(Cue.permission, in: .answer)],
            "forks": Cue.forks.map { ours($0, in: .branch) }, "merges": Cue.merges.map { ours($0, in: .branch) },
            "chipOpen": [ours(Cue.chipOpen, in: .handoff)], "chipPick": [ours(Cue.chipPick, in: .handoff)],
            "handoff": [ours(Cue.handoff, in: .handoff)], "flights": Cue.flights.map { ours($0, in: .handoff) },
            "transcoded": [ours(Cue.transcoded, in: .handoff)],
            "phoneAlert": [ours(Cue.phoneAlert, in: .phone)], "openCard": [ours(Cue.openCard, in: .phone)],
            "tap": [ours(Cue.tap, in: .phone)], "resumed": [ours(Cue.resumed, in: .phone)],
            "pullBack": [Pulse.p(15)], "drop3": [ours(Cue.drop3, in: .end)], "tagline": [ours(Cue.tagline, in: .end)],
            "lockup": [ours(Cue.lockup, in: .end)], "finalPing": [ours(Cue.finalPing, in: .end)],
        ]
    }

    static var acts: [String: [Double]] {
        [
            "intro": [0, Pulse.p(3)], "drop": [Pulse.p(3), Pulse.p(4)], "groove": [Pulse.p(4), Pulse.p(12)],
            "breakdown": [Pulse.p(12), Pulse.p(15)], "build": [Pulse.p(15), Pulse.p(16)], "finale": [Pulse.p(16), Double(total)],
        ]
    }
}

/// This film's clock: 128 BPM at 60 fps.
enum Pulse {
    static let bpm = 128
    static let beat: Double = 60 * Double(Film.fps) / Double(bpm)

    static func p(_ bar: Int, _ beat: Double = 0, _ sub: Double = 0) -> Double {
        (Double((bar - 1) * 4) + beat) * Self.beat + sub * Self.beat / 4
    }

    /// The main film's time for this film's `t`, with this film's `from` showing the main film's
    /// `to`, one beat for one beat.
    static func main(_ t: Double, from: Double, to: Double) -> Double {
        to + (t - from) * Film.beat / beat
    }

    /// 1 between beats, kicked up on each one and decaying: the dot keeping time.
    static func kick(_ t: Double, from: Double = 0) -> CGFloat {
        guard t >= from else { return 1 }
        let phase = t.truncatingRemainder(dividingBy: beat)
        return 1 + 0.45 * CGFloat(exp(-phase / 5))
    }
}
