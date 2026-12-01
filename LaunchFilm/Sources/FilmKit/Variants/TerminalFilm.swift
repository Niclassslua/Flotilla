import DesignSystem
import SessionKit
import SwiftUI

/// Variant "terminal": kinetic monospace type. The film is one shell session — agents launched
/// command by command until the screen is a wall of logs, `clear`, then `$ flotilla`: the mono text
/// becomes the wordmark, the logs fly into the app's six tiles (they are terminals, after all), and
/// every feature is a comment typed over the real UI.
struct TerminalFilm: View {
    let t: Double

    static let total = Int(b(16)) // 30s

    enum C {
        static let cursor = b(1)
        static let claude = b(1, 1)
        static let claudeEnter = b(1, 3)
        static let more: [Double] = [b(2), b(2, 1), b(2, 2), b(2, 2, 2), b(2, 3), b(2, 3, 2), b(3)]
        static let chaos = b(2, 2)
        static let waiting = b(3, 1)
        static let clear = b(3, 2)
        static let clearEnter = b(3, 3, 2)
        static let flotilla = b(4)
        static let flotillaEnter = b(4, 2)
        static let comment = b(4, 3)
        static let assemble = b(5, 2)
        static let tilesIn = b(6)
        static let caption0 = b(6, 2)
        static let features: [Double] = [b(8), b(9, 2), b(11), b(12, 2)]
        static let outro = b(14)
        static let tagline = b(14, 1)
        static let lockup = b(15)
        static let finalPing = b(15, 2)
    }

    static let cues: [String: [Double]] = [
        "cursor": [C.cursor], "claude": [C.claude], "claudeEnter": [C.claudeEnter], "more": C.more,
        "chaos": [C.chaos], "waiting": [C.waiting], "clear": [C.clear], "clearEnter": [C.clearEnter],
        "flotilla": [C.flotilla], "flotillaEnter": [C.flotillaEnter], "comment": [C.comment],
        "assemble": [C.assemble], "tilesIn": [C.tilesIn], "features": C.features,
        "outro": [C.outro], "tagline": [C.tagline], "lockup": [C.lockup], "finalPing": [C.finalPing],
    ]
    static let acts: [String: [Double]] = [
        "chaos": [0, b(4)], "brand": [b(4), b(5, 2)], "app": [b(5, 2), b(8)], "features": [b(8), b(14)], "end": [b(14), Double(total)],
    ]

    var body: some View {
        ZStack {
            Color.black
            if t < C.flotilla { shell }
            if t >= C.flotilla && t < C.tilesIn + 30 { brand }
            if t >= C.assemble && t < C.outro + 20 { app }
            if t >= C.outro { outro }
        }
        .frame(width: Film.width, height: Film.height)
    }

    // MARK: - 1 · The shell

    private var shell: some View {
        let lift = ramp(t, C.claudeEnter, C.claudeEnter + 16, E.inOutCubic)
        let squash = ramp(t, C.clearEnter, C.clearEnter + 14, E.inExpo)
        return ZStack(alignment: .topLeading) {
            // The log wall: one column per launched agent, streaming.
            ForEach(0..<7, id: \.self) { k in
                let at = k == 0 ? C.claudeEnter : C.more[k - 1]
                if t >= at {
                    let s = Fleet.sessions[k % 6]
                    let waiting = k == 4 && t >= C.waiting
                    VStack(alignment: .leading, spacing: 6) {
                        Text("$ \(["claude", "codex", "opencode", "claude", "claude", "codex", "claude"][k]) — \(s.project)")
                            .font(.system(size: 13, weight: .bold, design: .monospaced))
                            .foregroundStyle(waiting ? FC.statusWaitingForInput : FC.textSecondary)
                        TerminalText(script: s.script, chars: s.chars(t * 1.4, from: at * 1.4 - 30), rows: 44, size: 12, cursor: !waiting)
                        if waiting {
                            Text("● waiting for input").font(.system(size: 13, weight: .bold, design: .monospaced)).foregroundStyle(FC.statusWaitingForInput)
                                .opacity(Int(t / 8) % 2 == 0 ? 1 : 0.3)
                        }
                    }
                    .frame(width: 262, height: 900, alignment: .topLeading)
                    .opacity(min(1, (t - at) / 5) * (t >= C.waiting && !waiting ? 0.35 : 1))
                    .offset(x: 30 + CGFloat(k) * 272, y: 140)
                }
            }
            // Big typed commands.
            TypedLine(text: "$ claude", t: t, at: C.claude, cps: 0.25, size: 140)
                .scaleEffect(lerp(1, 0.18, lift), anchor: .topLeading)
                .offset(x: lerp(160, 30, lift), y: lerp(440, 60, lift))
            SlamType(text: "seven tabs.", t: t, at: C.chaos, until: C.waiting, size: 260, color: .white)
                .font(.system(size: 260, weight: .heavy, design: .monospaced))
                .shadow(color: .black, radius: 40)
                .position(x: 960, y: 540)
            MonoCaption(text: "# which one needs you?", t: t, at: C.waiting + 4, until: C.clear + 30, size: 64, color: FC.statusWaitingForInput)
                .position(x: 960, y: 1000)
            if t >= C.clear {
                TypedLine(text: "$ clear", t: t, at: C.clear, cps: 0.3, size: 40)
                    .offset(x: 60, y: 1000)
            }
        }
        .frame(width: Film.width, height: Film.height, alignment: .topLeading)
        .scaleEffect(x: 1, y: max(0.002, 1 - squash), anchor: .center)
        .brightness(0.6 * squash)
        .opacity(t >= C.clearEnter + 14 ? 0 : 1)
    }

    // MARK: - 2 · `$ flotilla` becomes the wordmark

    private var brand: some View {
        let morph = ramp(t, C.flotillaEnter, C.flotillaEnter + 24, E.inOutCubic)
        let size: CGFloat = 170
        let dot = Lockup.full(centeredOn: 960, 500, size: size)
        let fly = ramp(t, C.assemble, C.assemble + 40, E.inOutQuint)
        let barDot = AppLayout.toStage(AppLayout.wordmarkDot)
        let flyDot = lerp(dot, barDot, fly)
        let flySize = exp(lerp(log(size), log(AppLayout.wordmarkSize * AppLayout.scale), fly))
        return ZStack(alignment: .topLeading) {
            TypedLine(text: "$ flotilla", t: t, at: C.flotilla, cps: 0.22, size: 150, cursorRound: morph)
                .opacity(1 - morph)
                .offset(x: 360, y: 420)
            if morph > 0 {
                BrandLockup(dot: flyDot, size: flySize, reveal: morph, hull: ramp(t, C.flotillaEnter + 14, C.flotillaEnter + 30), sail: ramp(t, C.flotillaEnter + 20, C.flotillaEnter + 40, E.outBack))
                    .opacity(t >= C.tilesIn ? 0 : 1)
            }
            Ping(t: t, at: C.flotillaEnter, center: dot, reach: 700)
            MonoCaption(text: "# the command center for your coding agents", t: t, at: C.comment, until: C.assemble + 10, size: 34, color: FC.textTertiary)
                .position(x: 960, y: 700)
        }
        .frame(width: Film.width, height: Film.height, alignment: .topLeading)
    }

    // MARK: - 3 · The app assembles; 4 · features as typed comments

    private var app: some View {
        let appIn = ramp(t, C.assemble + 10, C.tilesIn, E.outCubic)
        let tiles: [TileState] = Fleet.sessions.indices.map { i in
            let at = C.tilesIn + Double(i) * 6
            var s = TileState(chars: Fleet.sessions[i].chars(t, from: C.claudeEnter), appear: ramp(t, at, at + 12))
            s.lift = 1 - ramp(t, at - 10, at, E.inCubic)
            if i == 4 && t >= C.features[0] { s.status = .permission }
            return s
        }
        let f = C.features.lastIndex { $0 <= t } ?? -1
        let dimApp = f >= 0 ? ramp(t, C.features[0], C.features[0] + 16) : 0
        return ZStack(alignment: .topLeading) {
            AppStage(t: t, detail: .grid(tiles), statuses: tiles.map(\.status), showMark: t >= C.tilesIn)
                .opacity(appIn)
                .scaleEffect(lerp(1.08, 1, appIn) * lerp(1, 0.9, dimApp))
                .blur(radius: 10 * dimApp)
                .brightness(-0.25 * dimApp)
            MonoCaption(text: "> your terminals, in formation", t: t, at: C.caption0, until: C.features[0], size: 50)
                .position(x: 960, y: 1030)
            if f >= 0 { feature(f) }
        }
        .frame(width: Film.width, height: Film.height, alignment: .topLeading)
    }

    @ViewBuilder
    private func feature(_ i: Int) -> some View {
        let start = C.features[i]
        let end = i + 1 < C.features.count ? C.features[i + 1] : C.outro
        let inT = ramp(t, start, start + 18, E.outQuint), outT = ramp(t, end - 12, end, E.inCubic)
        let captions = ["# see who needs you", "# every agent, its own branch", "# hand off mid-conversation", "# approve from your phone"]
        ZStack(alignment: .topLeading) {
            Group {
                switch i {
                case 0: NeedsYouPanel(t: t - start + Cue.feature[0] + 10)
                case 1: WorktreePanel(t: t - start + Cue.feature[1])
                case 2: HandoffPanel(t: t - start + Cue.feature[2])
                default: Phone(t: t - start + Cue.phoneIn + 20).scaleEffect(0.95).position(x: 615, y: 520)
                }
            }
            .frame(width: 1230, height: 1080)
            .scaleEffect(0.86)
            .offset(x: 345, y: -30 + 40 * (1 - inT))
            .opacity(inT * (1 - outT))
            MonoCaption(text: captions[i], t: t, at: start + 4, until: end - 4, size: 46)
                .position(x: 960, y: 1030)
        }
    }

    // MARK: - 5 · Outro

    private var outro: some View {
        let clear = ramp(t, C.outro, C.outro + 20, E.inCubic)
        let size: CGFloat = 170
        let lockDot = Lockup.full(centeredOn: 960, 470, size: size)
        let tagSize: CGFloat = 64
        let tagText = "your agents, in formation"
        let tagW = monoWidth(tagText, size: tagSize)
        let typedFrac = ramp(t, C.tagline, C.tagline + 60, E.linear)
        let tagDot = CGPoint(x: 960 - tagW / 2 + tagW * typedFrac + tagSize * 0.35, y: 690)
        let toLock = ramp(t, C.lockup, C.lockup + 30, E.inOutQuint)
        return ZStack(alignment: .topLeading) {
            Color.black.opacity(clear)
            Text(String(tagText.prefix(Int(Double(tagText.count) * typedFrac))))
                .font(.system(size: tagSize, weight: .semibold, design: .monospaced))
                .foregroundStyle(FC.textPrimary)
                .fixedSize()
                .frame(width: tagW, alignment: .leading)
                .position(x: 960, y: 690)
                .opacity(1 - ramp(t, C.lockup, C.lockup + 16))
            // The block cursor that becomes the period.
            let r = Lockup.radius(size: size)
            let w = lerp(tagSize * 0.6, 2 * r, toLock), h = lerp(tagSize * 1.1, 2 * r, toLock)
            RoundedRectangle(cornerRadius: lerp(2, r, toLock), style: .continuous)
                .fill(FC.originalAccent)
                .frame(width: w, height: h)
                .opacity(t < C.lockup && Int(t / 15) % 2 == 1 && typedFrac >= 1 ? 0.3 : 1)
                .position(lerp(tagDot, lockDot, toLock))
                .opacity(t >= C.tagline ? 1 : 0)
            if toLock >= 1 {
                BrandLockup(dot: lockDot, size: size, reveal: ramp(t, C.lockup + 30, C.lockup + 60, E.outExpo),
                            hull: ramp(t, C.lockup + 40, C.lockup + 56), sail: ramp(t, C.lockup + 46, C.lockup + 66, E.outBack),
                            dotScale: 1 + 0.2 * sin(.pi * ramp(t, C.finalPing, C.finalPing + 14, E.linear)))
            }
            Ping(t: t, at: C.finalPing, center: lockDot, reach: 500)
            Text(REPO_URL).font(.system(size: 22, weight: .medium, design: .monospaced)).foregroundStyle(FC.textTertiary)
                .opacity(ramp(t, C.finalPing, C.finalPing + 20))
                .position(x: 960, y: 700)
        }
        .frame(width: Film.width, height: Film.height, alignment: .topLeading)
        .opacity(1 - ramp(t, Double(Self.total) - 24, Double(Self.total), E.inCubic))
    }
}

/// A command typed a character at a time, with the orange block cursor.
struct TypedLine: View {
    let text: String
    let t: Double
    let at: Double
    var cps: Double = 0.3 // characters per frame
    var size: CGFloat = 60
    var cursorRound: Double = 0

    var body: some View {
        let n = max(0, min(text.count, Int((t - at) * cps)))
        let done = n == text.count
        HStack(spacing: 0) {
            Text(String(text.prefix(n)))
                .foregroundStyle(FC.textPrimary)
            RoundedRectangle(cornerRadius: lerp(2, size * 0.3, cursorRound), style: .continuous)
                .fill(FC.originalAccent)
                .frame(width: size * 0.58, height: size * (1.05 - 0.45 * cursorRound))
                .opacity(done && Int(t / 15) % 2 == 1 ? 0.25 : 1)
                .padding(.leading, size * 0.05)
        }
        .font(.system(size: size, weight: .semibold, design: .monospaced))
        .fixedSize()
        .opacity(t >= at ? 1 : 0)
    }
}

/// A comment or prompt typed out at the bottom of the frame, then wiped.
struct MonoCaption: View {
    let text: String
    let t: Double
    let at: Double
    var until: Double = .infinity
    var size: CGFloat = 48
    var color: Color = FC.textPrimary

    var body: some View {
        let n = max(0, min(text.count, Int((t - at) * 0.9)))
        let out = until.isFinite ? ramp(t, until - 10, until, E.inCubic) : 0
        HStack(spacing: 0) {
            Text(String(text.prefix(n))).foregroundStyle(color)
            Rectangle().fill(FC.originalAccent).frame(width: size * 0.55, height: size * 1.0)
                .opacity(Int(t / 12) % 2 == 0 ? 1 : 0.2)
        }
        .font(.system(size: size, weight: .semibold, design: .monospaced))
        .fixedSize()
        .opacity(t >= at ? 1 - out : 0)
        .blur(radius: 10 * out)
    }
}

func monoWidth(_ text: String, size: CGFloat) -> CGFloat {
    NSAttributedString(string: text, attributes: [.font: NSFont.monospacedSystemFont(ofSize: size, weight: .semibold)]).size().width
}
