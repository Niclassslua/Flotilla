import DesignSystem
import SessionKit
import SwiftUI

/// Variant "hardcut": a 31-second spot built like a product commercial. Black frames, Apple-style
/// type (SF Pro Display, bold, sentence case), the app shot as a product (hero turns, macro close-ups, callout labels), and a
/// hard 130 BPM track whose silences are part of the cut: the music stops dead between the opening
/// cards and once more before the final drop. Every hit in the score is one of the frames below.
struct HardcutFilm: View {
    let t: Double

    static let total = Int(HC.p(18).rounded(.up)) // 17 bars ≈ 31.4s

    enum Scene: Int, CaseIterable {
        case open, hero, glide, permission, worktrees, handoff, phone, finale

        var bars: (Int, Int) {
            switch self {
            case .open: (1, 3)
            case .hero: (3, 5)
            case .glide: (5, 7)
            case .permission: (7, 9)
            case .worktrees: (9, 11)
            case .handoff: (11, 13)
            case .phone: (13, 16)
            case .finale: (16, 18)
            }
        }

        var range: Range<Double> { HC.p(bars.0)..<HC.p(bars.1) }
        static func at(_ t: Double) -> Scene { allCases.last { $0.range.lowerBound <= t } ?? .open }
    }

    // MARK: Hits

    /// The cold open: card, product flash, card, each a single hit with silence after it.
    static let openHits: [Double] = [HC.p(1, 0), HC.p(1, 2), HC.p(2, 0)]
    /// The music stops dead here, and the frame goes black, until the next downbeat.
    static let stops: [Range<Double>] = [
        HC.p(1, 1)..<HC.p(1, 2), HC.p(1, 3)..<HC.p(2, 0), HC.p(2, 3, 2)..<HC.p(3), HC.p(15, 3, 2)..<HC.p(16),
    ]
    static let permissionAlert = HC.p(7, 0)
    static let keycapIn = HC.p(7, 3)
    static let keyPress = HC.p(8, 0)
    static let flip = HC.p(11, 3)
    static let zeroTokens = HC.p(12, 0)
    static let phoneAlert = HC.p(13, 2)
    static let tap = HC.p(14, 2)
    static let finalHit = HC.p(17, 0)

    var body: some View {
        let scene = Scene.at(t)
        let stopped = Self.stops.contains { $0.contains(t) }
        ZStack {
            Color.black
            if !stopped {
                content(scene)
                if scene != .open && scene != .finale { watermark }
            }
        }
        .frame(width: Film.width, height: Film.height)
        .clipped()
    }

    @ViewBuilder
    private func content(_ scene: Scene) -> some View {
        switch scene {
        case .open: open
        case .hero: hero
        case .glide: glide
        case .permission: permission
        case .worktrees: worktrees
        case .handoff: handoff
        case .phone: phone
        case .finale: finale
        }
    }

    // MARK: - Pieces

    /// The film's voice, in Apple's: SF Pro Display, bold, sentence case, tracked tight. Lands on
    /// its hit from 106%.
    private func card(_ text: String, at: Double, size: CGFloat = 156, color: Color = .white) -> some View {
        let p = ramp(t, at, at + 7, E.outExpo)
        return Text(text)
            .font(.system(size: size, weight: .bold))
            .tracking(-size * 0.035)
            .foregroundStyle(color)
            .fixedSize()
            .scaleEffect(1.06 - 0.06 * p + 0.02 * ramp(t, at, at + 60, E.linear))
            .opacity(t >= at ? 1 : 0)
    }

    /// A line of copy, Apple product-page style. The section's title (`size` 46) is bold white;
    /// the lines under it are semibold secondary gray. Each rises in on its hit.
    private func callout(_ text: String, at: Double, size: CGFloat = 34) -> some View {
        let p = ramp(t, at, at + 10, E.outQuint)
        let title = size >= 46
        return Text(text)
            .font(.system(size: title ? 64 : 34, weight: title ? .bold : .semibold))
            .tracking(title ? -64 * 0.03 : -34 * 0.012)
            .foregroundStyle(title ? Color.white : Color(white: 0.62))
            .fixedSize()
            .opacity(p)
            .offset(y: 12 * (1 - p))
            .padding(.bottom, title ? 6 : 0)
    }

    /// The lockup in the corner, like a broadcast bug.
    private var watermark: some View {
        BrandLockup(dot: Lockup.full(centeredOn: 1790, 58, size: 26), size: 26)
            .opacity(0.85)
            .frame(width: Film.width, height: Film.height, alignment: .topLeading)
    }

    /// A soft light falling on the product from above.
    private func spotlight(_ center: CGPoint = CGPoint(x: 960, y: 420), _ strength: Double = 1) -> some View {
        RadialGradient(colors: [Color(white: 0.16 * strength), .black], center: UnitPoint(x: center.x / Film.width, y: center.y / Film.height),
                       startRadius: 0, endRadius: 900)
    }

    /// A glint travelling across glass: a soft diagonal band, screen-blended.
    private func sweep(_ p: Double, width: CGFloat = 1440, height: CGFloat = 800) -> some View {
        LinearGradient(colors: [.clear, .white.opacity(0.18), .clear], startPoint: .leading, endPoint: .trailing)
            .frame(width: 260, height: height * 2)
            .rotationEffect(.degrees(18))
            .offset(x: lerp(-width * 0.7, width * 0.7, p))
            .blendMode(.screen)
            .allowsHitTesting(false)
    }

    static let statuses: [Status] = [.working, .working, .ready, .working, .permission, .working]

    private func tiles(wakeFrom: Double) -> [TileState] {
        Fleet.sessions.indices.map { i in
            var s = TileState(chars: Fleet.sessions[i].chars(t, from: wakeFrom - 900 + Double([0, 120, 260, 60, 200, 330][i])))
            s.status = Self.statuses[i]
            s.diff = [(42, 8), (64, 17), (12, 3), (23, 5), nil, (9, 2)][i]
            return s
        }
    }

    // MARK: - 1 · Cold open

    private var open: some View {
        let h = Self.openHits
        return ZStack {
            if t < h[1] {
                card("Six agents.", at: h[0])
            } else if t < h[2] {
                // The product, for one beat: the Grid, lit from above, at an angle.
                AppWindow(t: t, detail: .grid(tiles(wakeFrom: h[1])), statuses: Self.statuses)
                    .scaleEffect(1.02)
                    .rotation3DEffect(.degrees(-24), axis: (x: 0.2, y: 1, z: 0), perspective: 0.5)
                    .scaleEffect(1 + 0.04 * ramp(t, h[1], h[2], E.linear))
                    .shadow(color: .white.opacity(0.06), radius: 40)
            } else {
                VStack(spacing: 26) {
                    card("One window.", at: h[2])
                    Text("The command center for your coding agents.")
                        .font(.system(size: 36, weight: .semibold))
                        .tracking(-0.4)
                        .foregroundStyle(Color(white: 0.62))
                        .opacity(ramp(t, HC.p(2, 1), HC.p(2, 1) + 14))
                }
            }
        }
        .frame(width: Film.width, height: Film.height)
    }

    // MARK: - 2 · Hero: the window as a product

    static let agents: [(AgentKind, String)] = [
        (.claudeCode, "Claude Code"), (.codexCLI, "Codex CLI"), (.openCode, "OpenCode"), (.cursorAgent, "Cursor Agent"), (.antigravity, "Antigravity"),
    ]

    private var hero: some View {
        let s = Scene.hero.range.lowerBound, e = Scene.hero.range.upperBound
        let p = ramp(t, s, e, E.linear)
        let arrive = ramp(t, s, s + 26, E.outExpo)
        let pops = HC.kicks(in: Scene.hero)
        return ZStack(alignment: .topLeading) {
            spotlight(CGPoint(x: 1180, y: 380), 1.6)
            AppWindow(t: t, detail: .grid(tiles(wakeFrom: s)), statuses: Self.statuses)
                .overlay { sweep(ramp(t, s + 10, s + 120, E.inOutCubic)).clipShape(RoundedRectangle(cornerRadius: 16, style: .continuous)) }
                .scaleEffect(0.84 + 0.05 * p)
                .rotation3DEffect(.degrees(lerp(-26, -12, p) - 20 * (1 - arrive)), axis: (x: 0.12, y: 1, z: 0), perspective: 0.55)
                .shadow(color: .black, radius: 60, y: 30)
                .position(x: 1330 + 120 * (1 - arrive), y: 600)
            VStack(alignment: .leading, spacing: 22) {
                ForEach(Self.agents.indices, id: \.self) { k in
                    let at = pops[min(k, pops.count - 1)]
                    HStack(spacing: 14) {
                        AgentMark(agent: Self.agents[k].0, size: 40)
                        Text(Self.agents[k].1)
                            .font(.system(size: 36, weight: .semibold))
                            .tracking(-0.4)
                            .foregroundStyle(.white)
                    }
                    .opacity(ramp(t, at, at + 6))
                    .offset(x: 16 * (1 - ramp(t, at, at + 8, E.outQuint)))
                }
            }
            .offset(x: 90, y: 330)
            callout("Every agent. One app.", at: s + 6, size: 46)
                .offset(x: 90, y: 230)
        }
        .frame(width: Film.width, height: Film.height, alignment: .topLeading)
    }

    // MARK: - 3 · Macro glide across the Grid

    private var glide: some View {
        let s = Scene.glide.range.lowerBound, e = Scene.glide.range.upperBound
        let p = ramp(t, s, e, E.inOutCubic)
        let zoom: CGFloat = 2.5
        // Along the top row of tiles, then down onto the waiting one.
        let a = AppLayout.tile(0), b = AppLayout.tile(2), c = AppLayout.tile(4)
        let path = p < 0.6
            ? lerp(CGPoint(x: a.midX - 40, y: a.minY + 110), CGPoint(x: b.midX, y: b.minY + 110), p / 0.6)
            : lerp(CGPoint(x: b.midX, y: b.minY + 110), CGPoint(x: c.midX, y: c.minY + 70), (p - 0.6) / 0.4)
        return ZStack(alignment: .topLeading) {
            AppWindow(t: t, detail: .grid(tiles(wakeFrom: s)), statuses: Self.statuses)
                .scaleEffect(zoom, anchor: .topLeading)
                .frame(width: AppLayout.size.width * zoom, height: AppLayout.size.height * zoom, alignment: .topLeading)
                .offset(x: 960 - path.x * zoom, y: 540 - path.y * zoom)
                .rotation3DEffect(.degrees(8), axis: (x: 1, y: -0.4, z: 0), perspective: 0.4)
            LinearGradient(colors: [.black.opacity(0.85), .clear, .clear, .black.opacity(0.85)], startPoint: .leading, endPoint: .trailing)
            LinearGradient(colors: [.clear, .black.opacity(0.75)], startPoint: UnitPoint(x: 0.5, y: 0.6), endPoint: .bottom)
            VStack(alignment: .leading, spacing: 20) {
                callout("Live output.", at: s + 4, size: 46)
                callout("Every session’s status, at a glance.", at: HC.p(5, 2))
                callout("The one that needs you lights up.", at: HC.p(6, 1, 2))
            }
            .offset(x: 110, y: 820)
        }
        .frame(width: Film.width, height: Film.height, alignment: .topLeading)
    }

    // MARK: - 4 · Permission, one key

    private var permission: some View {
        let s = Scene.permission.range.lowerBound
        let session = Fleet.sessions[4]
        var state = TileState(chars: min(session.chars(t, from: s - 400), NeedsYouPanel.cap))
        let alert = ramp(t, Self.permissionAlert, Self.permissionAlert + 8)
        let approved = t >= Self.keyPress + 3
        if t >= Self.permissionAlert && !approved {
            state.status = .permission
            state.permission = alert
            state.pressed = ramp(t, Self.keyPress, Self.keyPress + 3)
        }
        if approved {
            state.chars = session.chars(t, from: Self.keyPress, after: Fleet.authPauseLine)
            state.permission = 1 - ramp(t, Self.keyPress + 3, Self.keyPress + 12)
        }
        state.diff = (23, 5)
        // Macro on the tile's status dot, then pulling back to show the prompt.
        let pull = ramp(t, s, Self.keycapIn, E.inOutCubic)
        let zoom = lerp(5.2, 1.75, pull)
        let focus = lerp(CGPoint(x: 14, y: 14), CGPoint(x: 250 - 260 / 1.75, y: 220 - 190 / 1.75), pull)
        let key = ramp(t, Self.keycapIn, Self.keycapIn + 8, E.outBack)
        let press = ramp(t, Self.keyPress, Self.keyPress + 3) * (1 - ramp(t, Self.keyPress + 5, Self.keyPress + 10))
        return ZStack(alignment: .topLeading) {
            spotlight(CGPoint(x: 900, y: 460), 0.8)
            SessionTile(session: session, state: state, rows: 18)
                .frame(width: 500, height: 440)
                .scaleEffect(zoom, anchor: .topLeading)
                .offset(x: 960 - focus.x * zoom, y: 540 - focus.y * zoom)
            // The orange flash of "needs you".
            FC.originalAccent.opacity(0.18 * (1 - ramp(t, Self.permissionAlert, Self.permissionAlert + 18)) * (t >= Self.permissionAlert ? 1 : 0))
            Keycap(label: "1", pressed: press, size: 150)
                .scaleEffect(0.5 + 0.5 * key)
                .opacity(min(1, key) * (1 - ramp(t, Self.keyPress + 18, Self.keyPress + 30)))
                .position(x: 1620, y: 820)
            VStack(alignment: .leading, spacing: 20) {
                callout("Permission.", at: Self.permissionAlert, size: 46)
                callout(approved ? "Answered. It carries on." : "One key to answer.", at: approved ? Self.keyPress + 3 : Self.keycapIn)
            }
            .offset(x: 110, y: 120)
        }
        .frame(width: Film.width, height: Film.height, alignment: .topLeading)
    }

    // MARK: - 5 · Worktrees, on a grid floor

    private var worktrees: some View {
        let s = Scene.worktrees.range.lowerBound, e = Scene.worktrees.range.upperBound
        let mt = HC.main(t, from: s, to: f(1, 0.5))
        let p = ramp(t, s, e, E.linear)
        return ZStack(alignment: .topLeading) {
            // A floor grid under the branches, like a lab bench.
            Canvas { ctx, size in
                for x in stride(from: CGFloat(0), through: 2000, by: 80) {
                    ctx.stroke(Path { $0.move(to: CGPoint(x: x, y: 0)); $0.addLine(to: CGPoint(x: x, y: 1300)) }, with: .color(FC.originalAccent.opacity(0.13)), lineWidth: 1)
                }
                for y in stride(from: CGFloat(0), through: 1300, by: 80) {
                    ctx.stroke(Path { $0.move(to: CGPoint(x: 0, y: y)); $0.addLine(to: CGPoint(x: 2000, y: y)) }, with: .color(FC.originalAccent.opacity(0.13)), lineWidth: 1)
                }
            }
            .frame(width: 2000, height: 1300)
            .overlay(alignment: .topLeading) {
                WorktreePanel(t: mt).offset(x: 360, y: 110)
            }
            .rotation3DEffect(.degrees(48), axis: (x: 1, y: 0, z: 0), anchor: .center, perspective: 0.55)
            .rotation3DEffect(.degrees(-14 + 10 * p), axis: (x: 0, y: 0, z: 1))
            .scaleEffect(1.05 + 0.12 * p)
            .offset(x: -40, y: -60)
            LinearGradient(colors: [.black, .clear], startPoint: .top, endPoint: UnitPoint(x: 0.5, y: 0.45))
            VStack(alignment: .leading, spacing: 20) {
                callout("Worktrees.", at: s + 2, size: 46)
                callout("Every agent, its own branch.", at: HC.p(9, 1, 2))
                callout("Merged without collisions.", at: HC.p(10, 2))
            }
            .offset(x: 110, y: 120)
        }
        .frame(width: Film.width, height: Film.height, alignment: .topLeading)
    }

    // MARK: - 6 · Handoff: the chip flips

    static let transcript = HandoffPanel.claude.map(\.text)

    private var handoff: some View {
        let s = Scene.handoff.range.lowerBound
        let flip = ramp(t, Self.flip, Self.flip + 12, E.inOutCubic)
        let codex = flip > 0.5
        let agent: AgentKind = codex ? .codexCLI : .claudeCode
        let tint = codex ? Color(red: 0.49, green: 0.49, blue: 1) : Color(red: 0.85, green: 0.47, blue: 0.34)
        let drift = ramp(t, s, Scene.handoff.range.upperBound, E.linear)
        return ZStack(alignment: .topLeading) {
            spotlight(CGPoint(x: 1100, y: 500), 0.9)
            // The conversation, streaming past behind the chip; it carries straight on after the flip.
            VStack(alignment: .leading, spacing: 18) {
                ForEach(Self.transcript.indices, id: \.self) { i in
                    Text((codex ? "› " : "> ") + Self.transcript[i].trimmingCharacters(in: CharacterSet(charactersIn: ">›⏺• ")))
                        .font(.system(size: 26, design: .monospaced))
                        .foregroundStyle(Color(white: i == 0 || i == 5 ? 0.85 : 0.45))
                        .lineLimit(1)
                        .fixedSize()
                        .opacity(ramp(t, s + Double(i) * 12, s + Double(i) * 12 + 10))
                }
            }
            .offset(x: 760 - 120 * drift, y: 600)
            // The agent chip, macro: it flips over on the hit.
            HStack(spacing: 18) {
                Circle().fill(FC.statusWorking).frame(width: 22, height: 22)
                AgentMark(agent: agent, size: 64)
                Text(codex ? "Codex CLI" : "Claude Code").font(.system(size: 64, weight: .semibold)).foregroundStyle(.white)
                Image(systemName: "chevron.down").font(.system(size: 30, weight: .bold)).foregroundStyle(Color(white: 0.6))
            }
            .padding(.horizontal, 40).frame(height: 128)
            .background(Capsule().fill(Color(white: 0.11)))
            .overlay(Capsule().strokeBorder(tint.opacity(0.75), lineWidth: 3))
            .shadow(color: tint.opacity(0.35), radius: 40)
            .rotation3DEffect(.degrees(180 * flip + (codex ? 180 : 0)), axis: (x: 1, y: 0, z: 0), perspective: 0.4)
            .scaleEffect(1.2 + 0.05 * drift)
            .position(x: 1180, y: 440)
            VStack(alignment: .leading, spacing: 20) {
                callout("Handoff.", at: s + 2, size: 46)
                callout("Claude Code to Codex, mid-conversation.", at: HC.p(11, 1, 2))
                callout("Transcript rewritten. 0 tokens.", at: Self.zeroTokens)
            }
            .offset(x: 110, y: 120)
        }
        .frame(width: Film.width, height: Film.height, alignment: .topLeading)
    }

    // MARK: - 7 · The phone, turning in the dark (breakdown and build)

    private var phone: some View {
        let s = Scene.phone.range.lowerBound, e = Scene.phone.range.upperBound
        let p = ramp(t, s, e, E.linear)
        // The companion's own sequence: the alert lands on its beat, the tap on its own.
        let mt = t < Self.tap
            ? Cue.phoneAlert + (t - Self.phoneAlert) * (Cue.tap - Cue.phoneAlert) / (Self.tap - Self.phoneAlert)
            : Cue.tap + (t - Self.tap) * Film.beat / HC.beat
        let rise = ramp(t, s, s + 40, E.outQuint)
        return ZStack(alignment: .topLeading) {
            spotlight(CGPoint(x: 1240, y: 300), 1.1)
            Phone(t: mt)
                .overlay { sweep(ramp(t, s + 20, s + 160, E.inOutCubic), width: 424, height: 896).clipShape(RoundedRectangle(cornerRadius: 69, style: .continuous)) }
                .scaleEffect(0.95)
                .rotation3DEffect(.degrees(lerp(34, -16, p)), axis: (x: 0.1, y: 1, z: 0), perspective: 0.45)
                .shadow(color: .black, radius: 50, y: 30)
                .position(x: 1240, y: 560 + 260 * (1 - rise))
            VStack(alignment: .leading, spacing: 20) {
                callout("iPhone Companion.", at: s + 4, size: 46)
                callout("When an agent needs you, your phone knows.", at: Self.phoneAlert)
                callout("Allow it from anywhere.", at: Self.tap + 4)
                callout("End-to-end encrypted.", at: HC.p(15, 0))
            }
            .offset(x: 110, y: 400)
        }
        .frame(width: Film.width, height: Film.height, alignment: .topLeading)
    }

    // MARK: - 8 · Finale

    private var finale: some View {
        let s = Scene.finale.range.lowerBound
        let center = CGPoint(x: 960, y: 470)
        let dot = Lockup.full(centeredOn: center.x, center.y, size: 200)
        let reveal = ramp(t, s, s + 22, E.outExpo)
        let hull = ramp(t, s + 6, s + 18, E.inOutCubic)
        let sail = ramp(t, s + 10, s + 26, E.outBack)
        let bump = 1 + 0.25 * sin(.pi * ramp(t, Self.finalHit, Self.finalHit + 12, E.linear))
        let fade = ramp(t, Double(Self.total) - 24, Double(Self.total), E.inCubic)
        return ZStack {
            spotlight(center, 0.7)
            Ping(t: t, at: s, center: dot, reach: 900)
            Ping(t: t, at: Self.finalHit, center: dot, reach: 500)
            BrandLockup(dot: CGPoint(x: lerp(center.x, dot.x, reveal), y: dot.y), size: 200, reveal: reveal, hull: hull, sail: sail, dotScale: bump)
            Text("Your agents, in formation.")
                .font(.system(size: 40, weight: .semibold))
                .tracking(-0.6)
                .foregroundStyle(.white)
                .opacity(ramp(t, HC.p(16, 2), HC.p(16, 2) + 10))
                .position(x: 960, y: 690)
            Text(REPO_URL)
                .font(.system(size: 22, weight: .medium, design: .monospaced))
                .foregroundStyle(Color(white: 0.55))
                .opacity(ramp(t, Self.finalHit, Self.finalHit + 14))
                .position(x: 960, y: 760)
        }
        .frame(width: Film.width, height: Film.height)
        .opacity(1 - fade)
    }

    // MARK: - Sync points

    static var cues: [String: [Double]] {
        [
            "openHits": openHits, "stops": stops.flatMap { [$0.lowerBound, $0.upperBound] },
            "kicks": HC.kickTimes, "drop": [HC.p(3)], "finale": [HC.p(16)],
            "scenes": Scene.allCases.map(\.range.lowerBound),
            "permissionAlert": [permissionAlert], "keycapIn": [keycapIn], "keyPress": [keyPress],
            "forks": Cue.forks.map { HC.ours($0, mainStart: f(1, 0.5), at: Scene.worktrees.range.lowerBound) },
            "merges": Cue.merges.map { HC.ours($0, mainStart: f(1, 0.5), at: Scene.worktrees.range.lowerBound) },
            "flip": [flip], "zeroTokens": [zeroTokens], "phoneAlert": [phoneAlert], "tap": [tap], "finalHit": [finalHit],
        ]
    }

    static var acts: [String: [Double]] {
        [
            "open": [0, HC.p(3)], "groove": [HC.p(3), HC.p(13)], "breakdown": [HC.p(13), HC.p(15)],
            "build": [HC.p(15), HC.p(16)], "finale": [HC.p(16), Double(total)],
        ]
    }
}

/// This film's clock: 130 BPM at 60 fps, with the kick pattern both the picture and the score use.
enum HC {
    static let bpm = 130
    static let beat: Double = 60 * Double(Film.fps) / Double(bpm)

    static func p(_ bar: Int, _ beat: Double = 0, _ sub: Double = 0) -> Double {
        (Double((bar - 1) * 4) + beat) * Self.beat + sub * Self.beat / 4
    }

    static func main(_ t: Double, from: Double, to: Double) -> Double { to + (t - from) * Film.beat / beat }
    static func ours(_ main: Double, mainStart: Double, at: Double) -> Double { at + (main - mainStart) * beat / Film.beat }

    /// The kick, in sixteenths of a two-bar phrase: dotted quarters, with a double on the way back
    /// round. The second phrase of each pair swaps the last hit for a pickup.
    static let phraseA = [0, 6, 12, 18, 22, 24]
    static let phraseB = [0, 6, 12, 14, 20, 26]

    /// Every kick from the drop to the breakdown, and through the final bar before the last hit.
    static var kickTimes: [Double] {
        var out: [Double] = []
        for (start, end) in [(3, 13), (16, 17)] {
            var bar = start
            var n = 0
            while bar < end {
                for k in (n % 2 == 0 ? phraseA : phraseB) {
                    let t = p(bar) + Double(k) * beat / 4
                    if t < p(end) { out.append(t) }
                }
                bar += 2
                n += 1
            }
        }
        return out
    }

    /// The kicks that fall inside a scene, after its first frame.
    static func kicks(in scene: HardcutFilm.Scene) -> [Double] {
        kickTimes.filter { $0 > scene.range.lowerBound && $0 < scene.range.upperBound }
    }
}
