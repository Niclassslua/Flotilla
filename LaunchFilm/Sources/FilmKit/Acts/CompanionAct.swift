import AppKit
import DesignSystem
import SessionKit
import SwiftUI

/// Screens captured from the iPhone companion's demo mode in the iOS Simulator (see README).
enum CompanionScreen: String, CaseIterable {
    case fleet, permission, working, question, plan
    case questionAnswered = "question-answered", planApproved = "plan-approved"

    @MainActor static var cache: [CompanionScreen: NSImage] = [:]

    @MainActor var image: Image {
        if let hit = Self.cache[self] { return Image(nsImage: hit) }
        let url = Bundle.module.url(forResource: rawValue, withExtension: "png", subdirectory: "Resources/companion")!
        let img = NSImage(contentsOf: url)!
        Self.cache[self] = img
        return Image(nsImage: img)
    }
}

/// 1:12 — The iPhone beside the Mac. The phone arrives out of the pairing receipt's glyph and
/// takes its place next to a session on the Mac. Three times something needs you — a command,
/// a question, a plan — and each time the answer is a tap on the phone: the orange dot carries it
/// across, and the Mac carries on the moment it lands.
struct CompanionAct: View {
    let t: Double

    static let screen = CGSize(width: 402, height: 874)
    static let phoneScale: CGFloat = 0.93
    static let phoneCenter = CGPoint(x: 1470, y: 560)
    static let panel = CGRect(x: 100, y: 262, width: 1000, height: 600)

    /// A point on the phone's screen, on the stage.
    static func onStage(_ p: CGPoint) -> CGPoint {
        CGPoint(x: phoneCenter.x + (p.x - screen.width / 2) * phoneScale, y: phoneCenter.y + (p.y - screen.height / 2) * phoneScale)
    }

    /// Each answer: when it's tapped on the phone, where, and where it lands on the Mac.
    static let answers: [(tap: Double, land: Double, from: CGPoint, to: CGPoint)] = [
        (Cue.tap, Cue.resumed, Phone.allow, MacSessionPanel.selected(0)),
        (Cue.qSubmit, Cue.qAnswered, Phone.submit, MacSessionPanel.selected(1)),
        (Cue.pApprove, Cue.pApproved, Phone.approve, MacSessionPanel.selected(2)),
    ]

    var body: some View {
        let arrive = ramp(t, Cue.phoneIn, Cue.phoneIn + 56, E.inOutCubic)
        let panelIn = ramp(t, Cue.phoneIn + 20, Cue.phoneIn + 64, E.outQuint)
        let float = sin((t - Cue.phoneIn) / 50) * 5 * arrive

        ZStack(alignment: .topLeading) {
            Backdrop(t: t)

            MacSessionPanel(t: t)
                .frame(width: Self.panel.width, height: Self.panel.height)
                .rotation3DEffect(.degrees(10 * (1 - panelIn)), axis: (x: 0, y: 1, z: 0), perspective: 0.4)
                .opacity(panelIn)
                .offset(x: Self.panel.minX - 160 * (1 - panelIn), y: Self.panel.minY)

            Phone(t: t)
                .scaleEffect(lerp(1.7, Self.phoneScale, arrive))
                .position(x: lerp(960, Self.phoneCenter.x, arrive), y: lerp(560, Self.phoneCenter.y, arrive) + float)

            ForEach(Self.answers.indices, id: \.self) { k in flight(k) }

            captions
        }
        .frame(width: Film.width, height: Film.height, alignment: .topLeading)
    }

    private var captions: some View {
        ZStack(alignment: .topLeading) {
            caption("Your fleet, in your pocket.", at: Cue.phoneIn + 16, until: Cue.openCard)
            caption("Allow it from anywhere.", at: Cue.openCard + 2, until: Cue.qPush)
            caption("Answer its questions.", at: Cue.qPush + 2, until: Cue.pPush)
            caption("Approve the plan.", at: Cue.pPush + 2, until: Cue.encrypted)
            caption("End-to-end encrypted.", at: Cue.encrypted + 2, until: Act.companion.range.upperBound + 24)
            Headline(text: "Paired over your LAN or Tailscale.", t: t, at: Cue.encrypted + 14, until: Act.companion.range.upperBound + 24,
                     size: 28, weight: .medium, color: FC.textSecondary, stagger: 2)
                .offset(x: Self.panel.minX + 2, y: 190)
        }
    }

    private func caption(_ text: String, at: Double, until: Double) -> some View {
        Headline(text: text, t: t, at: at, until: until, size: 62)
            .offset(x: Self.panel.minX, y: 104)
            .opacity(t < at - 1 || t > until + 1 ? 0 : 1)
    }

    /// The orange dot: lifts off the tapped button, arcs over to the Mac, and lands with a ping.
    @ViewBuilder
    private func flight(_ k: Int) -> some View {
        let a = Self.answers[k]
        let p = ramp(t, a.tap + 3, a.land, E.inOutCubic)
        let from = Self.onStage(a.from)
        let to = CGPoint(x: Self.panel.minX + a.to.x, y: Self.panel.minY + a.to.y)
        if t >= a.tap + 3 && t < a.land + 80 {
            ZStack {
                if p < 1 {
                    // A short comet tail behind the dot.
                    ForEach(1..<7, id: \.self) { j in
                        let q = max(0, p - Double(j) * 0.025)
                        Circle().fill(FC.originalAccent.opacity(0.28 * (1 - Double(j) / 7)))
                            .frame(width: 22 - CGFloat(j) * 2, height: 22 - CGFloat(j) * 2)
                            .position(Self.arc(from, to, q))
                    }
                    Circle().fill(FC.originalAccent)
                        .frame(width: 22, height: 22)
                        .shadow(color: FC.originalAccent.opacity(0.8), radius: 10)
                        .scaleEffect(0.6 + 0.4 * sin(.pi * min(1, p * 1.3 + 0.2)))
                        .position(Self.arc(from, to, p))
                }
                Ping(t: t, at: a.land, center: to, reach: 150)
            }
            .frame(width: Film.width, height: Film.height)
        }
    }

    static func arc(_ a: CGPoint, _ b: CGPoint, _ p: Double) -> CGPoint {
        let mid = CGPoint(x: (a.x + b.x) / 2, y: min(a.y, b.y) - 220)
        let u = 1 - p
        return CGPoint(x: u * u * a.x + 2 * u * p * mid.x + p * p * b.x, y: u * u * a.y + 2 * u * p * mid.y + p * p * b.y)
    }
}

// MARK: - The phone

/// The companion, navigating like the real app: the fleet, then one session after another pushed
/// in from the right, each answered with a tap and settling into the app's real answered state.
struct Phone: View {
    let t: Double

    static let allow = CGPoint(x: 236, y: 776)
    static let keychain = CGPoint(x: 42, y: 577)
    static let submit = CGPoint(x: 197, y: 775)
    static let approve = CGPoint(x: 197, y: 687)

    var body: some View {
        let size = CompanionAct.screen
        let nav = ramp(t, Cue.openCard, Cue.openCard + 22, E.inOutCubic)
            + ramp(t, Cue.qPush, Cue.qPush + 22, E.inOutCubic)
            + ramp(t, Cue.pPush, Cue.pPush + 22, E.inOutCubic)
        PhoneFrame {
            ZStack(alignment: .topLeading) {
                Color.black
                ForEach(0..<4, id: \.self) { k in
                    let d = Double(k) - nav
                    if d > -1 && d < 1 {
                        page(k)
                            .frame(width: size.width, height: size.height)
                            .overlay(Color.black.opacity(d < 0 ? 0.35 * -d : 0))
                            .offset(x: d >= 0 ? size.width * d : size.width * 0.3 * d)
                            .shadow(color: .black.opacity(d > 0 ? 0.25 : 0), radius: 8)
                    }
                }
                banner
                tapMark(Cue.tap, Self.allow)
                tapMark(Cue.qPick, Self.keychain)
                tapMark(Cue.qSubmit, Self.submit)
                tapMark(Cue.pApprove, Self.approve)
            }
            .frame(width: size.width, height: size.height)
        }
    }

    @ViewBuilder
    private func page(_ k: Int) -> some View {
        switch k {
        case 0: CompanionScreen.fleet.image.resizable()
        case 1: answered(.permission, then: .working, cardTop: 0.665, at: Cue.resumed)
        case 2: answered(.question, then: .questionAnswered, cardTop: 0.52, at: Cue.qAnswered)
            .overlay(alignment: .topLeading) { questionPick }
        default: answered(.plan, then: .planApproved, cardTop: 0.565, at: Cue.pApproved)
        }
    }

    /// A captured screen whose card drops away once it's answered, giving way to the app's own
    /// answered state.
    private func answered(_ screen: CompanionScreen, then after: CompanionScreen, cardTop: CGFloat, at: Double) -> some View {
        let size = CompanionAct.screen
        let drop = ramp(t, at - 4, at + 16, E.inCubic)
        let reveal = ramp(t, at, at + 16, E.inOutCubic)
        return ZStack(alignment: .topLeading) {
            screen.image.resizable().frame(width: size.width, height: size.height)
            if t >= at - 4 {
                after.image.resizable().frame(width: size.width, height: size.height).opacity(reveal)
                if drop < 1 {
                    screen.image.resizable().frame(width: size.width, height: size.height)
                        .mask(Rectangle().frame(height: size.height * (1 - cardTop)).frame(maxHeight: .infinity, alignment: .bottom))
                        .offset(y: size.height * 0.4 * drop)
                        .opacity(1 - drop)
                }
            }
        }
        .frame(width: size.width, height: size.height, alignment: .topLeading)
    }

    /// Keychain gets picked, and Submit lights up.
    @ViewBuilder
    private var questionPick: some View {
        let on = ramp(t, Cue.qPick + 2, Cue.qPick + 8)
        if on > 0 && t < Cue.qAnswered - 4 {
            ZStack(alignment: .topLeading) {
                Circle().fill(FC.originalAccent).frame(width: 20, height: 20)
                    .overlay(Circle().fill(.white).frame(width: 7, height: 7))
                    .scaleEffect(0.6 + 0.4 * on)
                    .position(Self.keychain)
                Capsule().fill(FC.originalAccent)
                    .frame(width: 346, height: 72)
                    .overlay(Text("Submit").font(.system(size: 17, weight: .semibold)).foregroundStyle(.white))
                    .position(Self.submit)
            }
            .opacity(on)
            .frame(width: CompanionAct.screen.width, height: CompanionAct.screen.height, alignment: .topLeading)
        }
    }

    /// The attention notification, dropping in over the fleet.
    @ViewBuilder
    private var banner: some View {
        let inT = ramp(t, Cue.phoneAlert, Cue.phoneAlert + 16, E.outBack)
        let outT = ramp(t, Cue.openCard - 6, Cue.openCard + 8, E.inCubic)
        if inT > 0 && outT < 1 {
            HStack(alignment: .top, spacing: 10) {
                RoundedRectangle(cornerRadius: 9, style: .continuous).fill(Color(white: 0.08))
                    .frame(width: 38, height: 38)
                    .overlay(SailMark(size: 20))
                VStack(alignment: .leading, spacing: 2) {
                    HStack {
                        Text("Clean build artifacts").font(.system(size: 14, weight: .semibold))
                        Spacer()
                        Text("now").font(.system(size: 12)).foregroundStyle(FC.textTertiary)
                    }
                    Text("Needs permission: rm -rf build").font(.system(size: 13.5)).foregroundStyle(FC.textSecondary)
                }
                .foregroundStyle(FC.textPrimary)
            }
            .padding(12)
            .background(RoundedRectangle(cornerRadius: 24, style: .continuous).fill(Color(white: 0.16).opacity(0.94)))
            .overlay(RoundedRectangle(cornerRadius: 24, style: .continuous).strokeBorder(Color.white.opacity(0.14), lineWidth: 0.5))
            .padding(.horizontal, 10)
            .frame(width: CompanionAct.screen.width)
            .offset(y: lerp(-120, 58, inT) - 140 * outT)
        }
    }

    /// A fingertip: it presses and ripples.
    @ViewBuilder
    private func tapMark(_ at: Double, _ point: CGPoint) -> some View {
        let show = ramp(t, at - 18, at - 4) * (1 - ramp(t, at + 8, at + 18))
        if show > 0 {
            let press = ramp(t, at, at + 3) * (1 - ramp(t, at + 5, at + 10))
            let ripple = ramp(t, at, at + 18)
            ZStack {
                Circle().fill(Color.white.opacity(0.4 * show)).frame(width: 52, height: 52).scaleEffect(1 - 0.18 * press)
                if t >= at {
                    Circle().strokeBorder(Color.white.opacity(0.7 * (1 - ripple)), lineWidth: 2)
                        .frame(width: 52 + 80 * ripple, height: 52 + 80 * ripple)
                }
            }
            .position(point)
        }
    }
}

/// An iPhone 17 Pro: titanium rim, black bezel, Dynamic Island, the screen inside.
struct PhoneFrame<Screen: View>: View {
    @ViewBuilder var screen: Screen

    var body: some View {
        let size = CompanionAct.screen
        ZStack(alignment: .top) {
            Color.black
            screen.frame(width: size.width, height: size.height)
            Capsule().fill(Color.black).frame(width: 124, height: 36).padding(.top, 11)
        }
        .frame(width: size.width, height: size.height)
        .clipShape(RoundedRectangle(cornerRadius: 58, style: .continuous))
        .padding(11)
        .background(RoundedRectangle(cornerRadius: 69, style: .continuous).fill(Color(white: 0.04)))
        .overlay(RoundedRectangle(cornerRadius: 69, style: .continuous).strokeBorder(
            LinearGradient(colors: [Color(white: 0.55), Color(white: 0.22), Color(white: 0.4)], startPoint: .topLeading, endPoint: .bottomTrailing), lineWidth: 3))
        .shadow(color: .black.opacity(0.28), radius: 30, y: 14)
    }
}

// MARK: - The Mac

/// The same sessions on the Mac, in the focus presentation: session bar over the agent's terminal.
/// Each one stops for the thing the phone answers, and resumes the moment the dot lands.
struct MacSessionPanel: View {
    let t: Double

    static let lineH: CGFloat = 35
    static let bodyTop: CGFloat = 76
    static let boxTop: CGFloat = bodyTop + 3 * lineH + 16
    static let boxPad: CGFloat = 18

    struct Beat {
        let agent: AgentKind
        let title: String
        let branch: String
        let intro: [Line]
        let box: [Line]
        let selectedRow: Int
        let boxColor: Color
        let answer: [Line]
        let ask: Double, land: Double
        let waiting: Status
    }

    static let beats: [Beat] = [
        Beat(agent: .claudeCode, title: "Clean build artifacts", branch: "flotilla/clean-build",
             intro: [.user("> The build folder is stale. Clear it and rebuild."), .blank, .tool("⏺ I'll remove build/ and run a clean build.")],
             box: [.warn("Bash command"), .user("  rm -rf build"), .dim("  Remove the stale build folder"), .tool("Do you want to proceed?"),
                   .ok("❯ 1. Yes"), .dim("  2. Yes, and don't ask again for rm in this project"), .dim("  3. No, and tell Claude what to do differently")],
             selectedRow: 4, boxColor: FC.statusWaitingForInput,
             answer: [.tool("⏺ Bash(rm -rf build)"), .dim("  ⎿  Removed build/ (412 MB)"), .tool("⏺ Bash(swift build)"), .dim("  ⎿  Compiling 214 files…"), .ok("  ⎿  Build complete (38.2s)")],
             ask: Cue.openCard - 10, land: Cue.resumed, waiting: .permission),
        Beat(agent: .openCode, title: "Add token refresh", branch: "flotilla/token-refresh",
             intro: [.user("▌ Add token refresh to the API client."), .blank, .tool("I need a decision before I start.")],
             box: [.warn("? Where should refresh tokens live?"), .ok("❯ Keychain      Survives reinstall on the same device"),
                   .dim("  In memory     Log in again after every launch"), .dim("  Other")],
             selectedRow: 1, boxColor: FC.statusWaitingForInput,
             answer: [.ok("✓ Keychain"), .tool("⚙ edit  src/auth/TokenStore.swift"), .add("  + let item = KeychainItem(service: \"api\", account: user.id)"),
                      .tool("⚙ bash  swift test --filter Token"), .ok("  12 passed; 0 failed")],
             ask: Cue.qPush, land: Cue.qAnswered, waiting: .waiting),
        Beat(agent: .claudeCode, title: "Move settings to SQLite", branch: "flotilla/settings-sqlite",
             intro: [.user("> Plan how to move settings out of UserDefaults."), .tool("⏺ Search(pattern: \"UserDefaults.standard\")"), .dim("  ⎿  Found 23 references")],
             box: [.tool("Ready to code? Here is Claude's plan:"), .user("  1. A SettingsStore on SQLite (GRDB)"), .user("  2. Migrate every key on first launch"),
                   .user("  3. Swap the 23 call sites, then drop the blob"), .tool("Would you like to proceed?"),
                   .ok("❯ 1. Yes, and auto-accept edits"), .dim("  2. Yes, and manually approve edits"), .dim("  3. No, keep planning")],
             selectedRow: 5, boxColor: FC.statusReady,
             answer: [.tool("⏺ User approved Claude's plan"), .tool("⏺ Write(Sources/Settings/SettingsStore.swift)"), .dim("  ⎿  Wrote 128 lines"),
                      .tool("⏺ Update(Sources/App/Settings.swift)"), .dim("  ⎿  Updated with 23 additions and 41 removals")],
             ask: Cue.pPush, land: Cue.pApproved, waiting: .ready),
    ]

    /// Where beat `k`'s highlighted option sits, in panel points.
    static func selected(_ k: Int) -> CGPoint {
        CGPoint(x: 150, y: boxTop + boxPad + CGFloat(beats[k].selectedRow) * lineH + lineH / 2)
    }

    var body: some View {
        let nav = ramp(t, Cue.qPush, Cue.qPush + 22, E.inOutCubic) + ramp(t, Cue.pPush, Cue.pPush + 22, E.inOutCubic)
        ZStack(alignment: .topLeading) {
            ForEach(0..<3, id: \.self) { k in
                let d = Double(k) - nav
                if d > -1 && d < 1 {
                    session(k)
                        .opacity(1 - abs(d))
                        .offset(x: 80 * d)
                }
            }
        }
        .frame(width: CompanionAct.panel.width, height: CompanionAct.panel.height, alignment: .topLeading)
        .glassPanel(cornerRadius: 16, tint: FlotillaGlassTint.terminal + 0.25)
        .clipShape(RoundedRectangle(cornerRadius: 16, style: .continuous))
        .shadow(color: .black.opacity(0.5), radius: 40, y: 20)
    }

    private func session(_ k: Int) -> some View {
        let beat = Self.beats[k]
        let landed = t >= beat.land
        let status: Status = landed ? .working : (t >= beat.ask ? beat.waiting : .working)
        let collapse = ramp(t, beat.land + 8, beat.land + 24, E.inOutCubic)
        let flash = landed ? 1 - ramp(t, beat.land, beat.land + 24) : 0
        let boxH = Self.boxPad * 2 + CGFloat(beat.box.count) * Self.lineH
        // The answer streams in line by line, like the terminal it is.
        let lines = beat.answer.indices.filter { t >= beat.land + 22 + Double($0) * 14 }.map { beat.answer[$0] }
        return ZStack(alignment: .topLeading) {
            header(beat, status: status)
            ForEach(beat.intro.indices, id: \.self) { i in
                line(beat.intro[i]).offset(x: 28, y: Self.bodyTop + CGFloat(i) * Self.lineH)
            }
            // The prompt, which collapses into the answer once it lands.
            if collapse < 1 {
                ZStack(alignment: .topLeading) {
                    RoundedRectangle(cornerRadius: 10, style: .continuous)
                        .strokeBorder(beat.boxColor.opacity(0.75), lineWidth: 1.5)
                    RoundedRectangle(cornerRadius: 6, style: .continuous)
                        .fill(FC.originalAccent.opacity(0.18 + 0.5 * flash))
                        .frame(width: 920, height: Self.lineH)
                        .offset(x: 10, y: Self.boxPad + CGFloat(beat.selectedRow) * Self.lineH)
                        .opacity(landed ? 1 : 0.6)
                    ForEach(beat.box.indices, id: \.self) { i in
                        line(beat.box[i]).offset(x: 20, y: Self.boxPad + CGFloat(i) * Self.lineH + 4)
                    }
                }
                .frame(width: 944, height: boxH)
                .opacity((t >= beat.ask ? ramp(t, beat.ask, beat.ask + 12) : 0) * (1 - collapse))
                .offset(x: 28, y: Self.boxTop + 16 * (1 - ramp(t, beat.ask, beat.ask + 12)) - 20 * collapse)
            }
            ForEach(lines.indices, id: \.self) { i in
                line(lines[i]).offset(x: 28, y: Self.boxTop + CGFloat(i) * Self.lineH)
            }
        }
        .frame(width: CompanionAct.panel.width, height: CompanionAct.panel.height, alignment: .topLeading)
    }

    private func header(_ beat: Beat, status: Status) -> some View {
        HStack(spacing: 10) {
            HStack(spacing: 8) {
                ForEach([Color(red: 1, green: 0.37, blue: 0.34), Color(red: 1, green: 0.74, blue: 0.18), Color(red: 0.16, green: 0.78, blue: 0.25)], id: \.self) {
                    Circle().fill($0).frame(width: 12, height: 12)
                }
            }
            .padding(.trailing, 8)
            StatusDot(status: status, size: 9)
            HStack(spacing: 6) {
                AgentMark(agent: beat.agent, size: 16)
                Text(beat.agent == .openCode ? "OpenCode" : beat.agent == .codexCLI ? "Codex CLI" : "Claude Code")
                    .font(.system(size: 14, weight: .medium)).foregroundStyle(FC.textPrimary)
                Image(systemName: "chevron.down").font(.system(size: 9, weight: .bold)).foregroundStyle(FC.textSecondary)
            }
            .padding(.leading, 7).padding(.trailing, 6).padding(.vertical, 4)
            .background(Capsule().fill(Color.white.opacity(0.08)))
            Text(beat.title).font(.system(size: 15, weight: .semibold)).foregroundStyle(FC.textPrimary)
            Text(status.title).font(.system(size: 12.5, weight: .semibold)).foregroundStyle(status.color)
            Spacer()
            Image(systemName: "arrow.triangle.branch").font(.system(size: 11)).foregroundStyle(FC.textSecondary)
            Text(beat.branch).font(.system(size: 12, design: .monospaced)).foregroundStyle(FC.textSecondary)
        }
        .padding(.horizontal, 18)
        .frame(width: CompanionAct.panel.width, height: 52)
        .overlay(alignment: .bottom) { Rectangle().fill(Color.white.opacity(0.08)).frame(height: 0.5) }
    }

    private func line(_ l: Line) -> some View {
        Text(l.text.isEmpty ? " " : l.text)
            .font(.system(size: 20, weight: l.tone == .user ? .semibold : .regular, design: .monospaced))
            .foregroundStyle(l.tone.color)
            .lineLimit(1)
            .fixedSize()
    }
}
