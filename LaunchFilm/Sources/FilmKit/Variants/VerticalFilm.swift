import AppKit
import DesignSystem
import SessionKit
import SwiftUI

/// Variant "vertical": a 34-second 9:16 cut for phones (Reels, Shorts, TikTok), at 120 BPM.
/// The same story as the main film, recomposed for a tall frame: the words sit high, the product
/// sits in the middle, and nothing that matters goes near the top or bottom edges, where the
/// apps lay their own UI over the video.
///
/// The product shots are the main film's panels and phone, played on this film's clock: one of
/// their beats becomes one of ours (`Vert.main`), so everything they do still lands on the beat.
struct VerticalFilm: View {
    let t: Double

    static let size = CGSize(width: 1080, height: 1920)
    static let total = Int(Vert.v(18)) // 17 bars = 34s
    static let mid: CGFloat = 540

    enum Scene: Int, CaseIterable {
        case hook, mark, fleet, answer, handoff, phone, end

        var bars: (Int, Int) {
            switch self {
            case .hook: (1, 4)
            case .mark: (4, 6)
            case .fleet: (6, 8)
            case .answer: (8, 10)
            case .handoff: (10, 12)
            case .phone: (12, 15)
            case .end: (15, 18)
            }
        }

        var range: Range<Double> { Vert.v(bars.0)..<Vert.v(bars.1) }

        /// Where this scene starts in the main film's time, for scenes that replay it.
        var mainStart: Double? {
            switch self {
            case .answer: Cue.feature[0]
            case .handoff: f(2, 0.75)
            case .phone: Cue.phoneIn
            default: nil
            }
        }

        /// Frames over which the previous scene dissolves into this one; nil cuts on the downbeat.
        var dissolve: Double? {
            switch self {
            case .answer: 8 // the push into the auth tile
            case .handoff: 10
            case .phone: 10
            case .end: 16
            default: nil
            }
        }

        static func at(_ t: Double) -> Scene { allCases.last { $0.range.lowerBound <= t } ?? .hook }
    }

    var body: some View {
        let scene = Scene.at(t)
        let fadeOut = ramp(t, Double(Self.total) - 30, Double(Self.total), E.inCubic)
        ZStack {
            FC.canvas
            content(scene)
            if let d = scene.dissolve, let prev = Scene(rawValue: scene.rawValue - 1), t < scene.range.lowerBound + d {
                content(prev).opacity(1 - ramp(t, scene.range.lowerBound, scene.range.lowerBound + d, E.inOutCubic))
            }
            // A white flash on the drop.
            Color.white.opacity(0.2 * (1 - ramp(t, Vert.v(4), Vert.v(4) + 10)) * (t >= Vert.v(4) ? 1 : 0))
            Color.black.opacity(fadeOut)
        }
        .frame(width: Self.size.width, height: Self.size.height)
        .clipped()
    }

    @ViewBuilder
    private func content(_ scene: Scene) -> some View {
        let mt = scene.mainStart.map { Vert.main(t, from: scene.range.lowerBound, to: $0) } ?? t
        switch scene {
        case .hook: hook
        case .mark: mark
        case .fleet: fleet
        case .answer: feature(scene, mt: mt, eyebrow: "ATTENTION", lines: ["See who", "needs you."],
                              note: "Answer it with one key.") { NeedsYouPanel(t: mt) }
        case .handoff: feature(scene, mt: mt, eyebrow: "HANDOFF", lines: ["Hand off", "mid-conversation."],
                               note: "Claude Code to Codex. No summary, 0 tokens.") { HandoffPanel(t: mt) }
        case .phone: phone(mt: mt)
        case .end: end
        }
    }

    // MARK: - Type

    /// A stack of `Headline`s, centered, each line a beat behind the last.
    private func lines(_ lines: [String], at: Double, until: Double = .infinity, size: CGFloat = 96,
                       weight: Font.Weight = .bold, color: Color = FC.textPrimary) -> some View {
        VStack(spacing: size * 0.06) {
            ForEach(lines.indices, id: \.self) { k in
                Headline(text: lines[k], t: t, at: at + Double(k) * 6, until: until, size: Self.fit(lines[k], size, weight: weight),
                         weight: weight, color: color)
            }
        }
    }

    /// `size`, or smaller if the line would run wider than the frame's safe width.
    static func fit(_ text: String, _ size: CGFloat, weight: Font.Weight = .bold) -> CGFloat {
        let ns: NSFont.Weight = weight == .heavy ? .heavy : weight == .medium ? .medium : weight == .semibold ? .semibold : .bold
        let w = headlineWidth(text, size: size, weight: ns)
        return w > 940 ? size * 940 / w : size
    }

    // MARK: - 1 · Hook

    /// Window centers, sizes and resting tilt. Index 3 is the one waiting for input.
    static let windows: [(x: CGFloat, y: CGFloat, w: CGFloat, h: CGFloat, rot: Double)] = [
        (540, 1000, 820, 520, 0), (330, 700, 600, 400, -4), (760, 820, 600, 400, 3),
        (500, 1240, 640, 410, 2), (300, 1420, 560, 380, 5), (780, 1360, 580, 390, -4),
    ]
    static let windowPops: [Double] = [Vert.v(1, 0, 2), Vert.v(2), Vert.v(2, 1), Vert.v(2, 1, 2), Vert.v(2, 2), Vert.v(2, 2, 2)]
    static let waitingIndex = 3
    static let waiting = Vert.v(3)
    static let implode = Vert.v(3, 3)
    static let silence = Vert.v(3, 3, 3)

    static var waitingDot: CGPoint {
        let w = windows[waitingIndex]
        return CGPoint(x: w.x - w.w / 2 + 18, y: w.y + w.h / 2 - 30)
    }

    private var hook: some View {
        let implode = ramp(t, Self.implode, Self.implode + 22, E.inExpo)
        let spotlight = ramp(t, Self.waiting, Self.waiting + 10)
        return ZStack {
            FC.canvas
            cursor
            ZStack {
                ForEach(Self.windows.indices, id: \.self) { i in
                    window(i, implode: implode, spotlight: spotlight)
                }
            }
            .frame(width: Self.size.width, height: Self.size.height)

            lines(["One agent", "is easy."], at: Vert.v(1, 1), until: Vert.v(2) + 10)
                .position(x: Self.mid, y: 470)
            VStack(spacing: -40) {
                SlamType(text: "Six is", t: t, at: Vert.v(2, 2), until: Self.waiting, size: 230)
                SlamType(text: "chaos.", t: t, at: Vert.v(2, 2, 2), until: Self.waiting, size: 230)
            }
            .shadow(color: .black.opacity(0.7), radius: 40)
            .position(x: Self.mid, y: 960)
            lines(["Which one", "needs you?"], at: Self.waiting + 6, until: Self.implode + 8)
                .shadow(color: .black, radius: 30)
                .position(x: Self.mid, y: 470)

            relayDot(implode: implode, spotlight: spotlight)
        }
        .frame(width: Self.size.width, height: Self.size.height)
    }

    /// A blinking cursor where the first window will open.
    @ViewBuilder
    private var cursor: some View {
        if t < Self.windowPops[0] + 4 {
            let blink = Int(t / 10) % 2 == 1 ? 0.2 : 1
            RoundedRectangle(cornerRadius: 2).fill(FC.originalAccent)
                .frame(width: 18, height: 34)
                .opacity(blink * ramp(t, 0, 8))
                .position(x: Self.windows[0].x, y: Self.windows[0].y)
        }
    }

    @ViewBuilder
    private func window(_ i: Int, implode: Double, spotlight: Double) -> some View {
        let at = Self.windowPops[i]
        if t >= at {
            let w = Self.windows[i]
            let isWaiting = i == Self.waitingIndex
            // The first window unfolds from the cursor; the rest fall in from above, on the beat.
            let land = ramp(t, at, at + (i == 0 ? 18 : 12), i == 0 ? E.outExpo : E.outQuint)
            let fromY: CGFloat = i == 0 ? w.y : w.y - 1200
            let pos = CGPoint(x: lerp(w.x, Self.waitingDot.x, implode), y: lerp(lerp(fromY, w.y, land), Self.waitingDot.y, implode))
            let session = Fleet.sessions[i % 6]
            TermWindow(session: session, chars: session.chars(t, from: at - 30), waiting: isWaiting && t >= Self.waiting,
                       glow: isWaiting ? spotlight : 0)
                .frame(width: w.w, height: w.h)
                .scaleEffect((i == 0 ? lerp(0.02, 1, land) : lerp(1.15, 1, land)) * (1 - 0.97 * implode))
                .rotationEffect(.degrees(lerp(i == 0 ? 0 : w.rot * 4, w.rot, land) * (1 - implode)))
                .opacity(min(1, (t - at) / 4) * (isWaiting ? 1 : 1 - 0.75 * spotlight))
                .position(pos)
                .zIndex(isWaiting && t >= Self.waiting ? 100 : Double(i))
        }
    }

    /// Born as the waiting session's status dot, handed to the mark as the wordmark's period.
    @ViewBuilder
    private func relayDot(implode: Double, spotlight: Double) -> some View {
        if t >= Self.waiting {
            let fly = ramp(t, Self.implode + 10, Self.silence + 4, E.inOutCubic)
            let r = lerp(7, Lockup.radius(size: Self.markSize), fly)
            let breathe = 1 + 0.3 * sin((t - Self.waiting) / 4.8) * (1 - fly)
            Circle().fill(FC.originalAccent)
                .frame(width: 2 * r * breathe, height: 2 * r * breathe)
                .shadow(color: FC.originalAccent.opacity(0.9 * spotlight), radius: 16)
                .position(lerp(Self.waitingDot, Self.startDot, fly))
        }
    }

    // MARK: - 2 · Mark

    static let markSize: CGFloat = 128
    static let markY: CGFloat = 880
    static let finalDot = Lockup.full(centeredOn: mid, markY, size: markSize)
    static let startDot = CGPoint(x: mid, y: finalDot.y)
    /// The lockup leaves for its slot in the window's global bar as the window arrives around it.
    static let toApp = Vert.v(5, 1)

    /// Bar 4: the dot's shockwave, the lockup, the descriptor. Bar 5: the lockup drops into its
    /// slot in the app's global bar as the Liquid Glass window arrives around it, exactly where the
    /// Grid opens.
    private var mark: some View {
        let s = Scene.mark.range.lowerBound, end = Scene.mark.range.upperBound
        let reveal = ramp(t, s + 4, s + 40, E.outExpo)
        let hull = ramp(t, s + 10, s + 24, E.inOutCubic)
        let sail = ramp(t, s + 14, s + 34, E.outBack)
        let bloom = ramp(t, s, s + 44, E.outCubic)
        let fly = ramp(t, Self.toApp, end, E.inOutQuint)
        let appIn = ramp(t, Self.toApp + 10, end, E.outCubic)
        let dolly = 1 + 0.04 * ramp(t, s, Self.toApp, E.linear)

        var shot = Self.wide
        shot.zoom *= lerp(1.06, 1, appIn)
        let lock = CGPoint(x: lerp(Self.startDot.x, Self.finalDot.x, reveal), y: Self.finalDot.y)
        let dollied = CGPoint(x: Self.mid + (lock.x - Self.mid) * dolly, y: 960 + (lock.y - 960) * dolly)
        let dot = lerp(dollied, shot.apply(AppLayout.wordmarkDot), fly)
        let size = exp(lerp(log(Self.markSize * dolly), log(AppLayout.wordmarkSize * shot.zoom), fly))
        return ZStack(alignment: .topLeading) {
            FC.canvas
            Backdrop(t: t, intensity: 0.9, size: Self.size)
                .mask(Circle().frame(width: 4400 * bloom, height: 4400 * bloom).position(Self.startDot))
            appWindow(shot, detail: .empty, showMark: false)
                .opacity(appIn)
            Ping(t: t, at: s, center: Self.startDot, reach: 700, canvas: Self.size)
            BrandLockup(dot: dot, size: size, reveal: reveal, hull: hull, sail: sail)
            lines(["The command center", "for your coding agents."], at: Vert.v(4, 1), until: Self.toApp + 6, size: 46,
                  weight: .medium, color: FC.textSecondary)
                .scaleEffect(dolly)
                .position(x: Self.mid, y: 1050)
        }
        .frame(width: Self.size.width, height: Self.size.height, alignment: .topLeading)
    }

    // MARK: - The Mac window

    /// Where the Mac window sits: window point `focus` (in the app's real points) lands on frame
    /// point `at`, at `zoom`.
    struct Shot {
        var zoom: CGFloat
        var focus: CGPoint
        var at: CGPoint

        func apply(_ p: CGPoint) -> CGPoint {
            CGPoint(x: at.x + (p.x - focus.x) * zoom, y: at.y + (p.y - focus.y) * zoom)
        }

        static func mix(_ a: Shot, _ b: Shot, _ t: Double) -> Shot {
            Shot(zoom: exp(lerp(log(a.zoom), log(b.zoom), t)), focus: lerp(a.focus, b.focus, t), at: lerp(a.at, b.at, t))
        }
    }

    /// The whole window, sidebar to edge, across the frame.
    static let wide = Shot(zoom: 0.72, focus: CGPoint(x: AppLayout.size.width / 2, y: AppLayout.size.height / 2), at: CGPoint(x: mid, y: 1080))
    /// In on the Grid, the sidebar just off the left edge.
    static let gridShot = Shot(zoom: 0.9, focus: CGPoint(x: AppLayout.content.midX, y: AppLayout.content.midY), at: CGPoint(x: mid, y: 1080))
    /// Into the auth session's tile, until it sits exactly where the first feature panel draws it.
    static var pushShot: Shot {
        let tile = AppLayout.tile(4), frame = panelFrame
        return Shot(zoom: 1100 * panelScale / tile.width, focus: CGPoint(x: tile.midX, y: tile.midY),
                    at: CGPoint(x: frame.midX - 35 * panelScale, y: frame.midY + 4 * panelScale))
    }

    private func appWindow(_ shot: Shot, detail: Detail, statuses: [Status] = Array(repeating: .working, count: 6),
                           showMark: Bool = true) -> some View {
        AppWindow(t: t, detail: detail, statuses: statuses, showMark: showMark)
            .scaleEffect(shot.zoom, anchor: .topLeading)
            .frame(width: AppLayout.size.width * shot.zoom, height: AppLayout.size.height * shot.zoom, alignment: .topLeading)
            .shadow(color: .black.opacity(0.55), radius: 40, y: 20)
            .offset(x: shot.at.x - shot.focus.x * shot.zoom, y: shot.at.y - shot.focus.y * shot.zoom)
    }

    // MARK: - 3 · Fleet

    static let landings: [Double] = (0..<6).map { Vert.v(6, 0, 2) + Double($0) * 15 }
    static let fleetAsk = Vert.v(7, 1)

    /// The Grid in the real window: six sessions drop in, the camera moves in on them, then
    /// pushes into the one asking for permission.
    private var fleet: some View {
        let s = Scene.fleet.range.lowerBound, end = Scene.fleet.range.upperBound
        let toGrid = ramp(t, Vert.v(7), Vert.v(7, 2, 2), E.inOutCubic)
        let push = ramp(t, end - 26, end, E.inCubic)
        let shot = Shot.mix(Shot.mix(Self.wide, Self.gridShot, toGrid), Self.pushShot, push)
        let tiles = (0..<6).map { tileState($0, push: push) }
        return ZStack(alignment: .topLeading) {
            Backdrop(t: t, intensity: 0.9, size: Self.size)
            appWindow(shot, detail: .grid(tiles), statuses: tiles.map(\.status))
            lines(["Six agents.", "One window."], at: s + 30, until: end - 28)
                .position(x: Self.mid, y: 520)
        }
        .frame(width: Self.size.width, height: Self.size.height, alignment: .topLeading)
    }

    private func tileState(_ i: Int, push: Double) -> TileState {
        let at = Self.landings[i]
        var s = TileState(chars: Fleet.sessions[i].chars(t, from: at + [10, 34, 22, 52, 16, 42][i]), appear: t >= at - 12 ? 1 : 0)
        s.lift = 1 - ramp(t, at - 12, at, E.inCubic)
        s.diff = [(42, 8), (64, 17), (12, 3), (23, 5), nil, (9, 2)][i]
        s.dim = i == 4 ? 0 : push
        if i == 4 && t >= Self.fleetAsk { s.status = .permission }
        return s
    }

    // MARK: - 4 · Features

    /// Where a feature panel sits: the main film's 1230 × 1080 panel, scaled to the frame's width.
    static let panelScale: CGFloat = 0.86
    static var panelFrame: CGRect {
        let w = FeaturesAct.viewport.width * panelScale, h = FeaturesAct.viewport.height * panelScale
        return CGRect(x: mid - w / 2 + 20, y: 700, width: w, height: h)
    }

    private func feature(_ scene: Scene, mt: Double, eyebrow: String, lines copy: [String], note: String,
                         @ViewBuilder panel: () -> some View) -> some View {
        let s = scene.range.lowerBound, end = scene.range.upperBound
        // The first panel is pushed into from the Grid's tile, so it's already in place.
        let enter = scene == .answer ? 1 : ramp(t, s, s + 16, E.outQuint)
        let frame = Self.panelFrame
        return ZStack {
            Backdrop(t: t, intensity: 0.8, size: Self.size)
            panel()
                .frame(width: FeaturesAct.viewport.width, height: FeaturesAct.viewport.height)
                .scaleEffect(Self.panelScale * (0.95 + 0.05 * enter))
                .opacity(enter)
                .position(x: frame.midX + 120 * (1 - enter), y: frame.midY)

            VStack(spacing: 0) {
                Text(eyebrow)
                    .font(.system(size: 24, weight: .semibold)).tracking(2.5)
                    .foregroundStyle(FC.originalAccent)
                    .opacity(ramp(t, s + 2, s + 12))
                    .padding(.bottom, 22)
                lines(copy, at: s + 4, until: end - 2)
                Text(note)
                    .font(.system(size: 34, weight: .medium))
                    .foregroundStyle(FC.textSecondary)
                    .fixedSize()
                    .opacity(ramp(t, s + 26, s + 44))
                    .offset(y: 10 * (1 - ramp(t, s + 26, s + 44, E.outQuint)))
                    .padding(.top, 24)
            }
            .position(x: Self.mid, y: 450)
        }
        .frame(width: Self.size.width, height: Self.size.height)
    }

    // MARK: - 5 · Phone

    /// The Mac's session window on top, the phone over its lower corner: the answer tapped on the
    /// phone flies up into the Mac's prompt, and the Mac carries on.
    static let macOrigin = CGPoint(x: 40, y: 430)
    static let phoneScale: CGFloat = 0.9
    static let phoneCenter = CGPoint(x: 790, y: 1255)

    static func onPhone(_ p: CGPoint) -> CGPoint {
        let screen = CompanionAct.screen
        return CGPoint(x: phoneCenter.x + (p.x - screen.width / 2) * phoneScale, y: phoneCenter.y + (p.y - screen.height / 2) * phoneScale)
    }

    /// Main-film moments in this scene, on our clock.
    static func ours(_ main: Double, in scene: Scene) -> Double {
        scene.range.lowerBound + (main - scene.mainStart!) * Vert.beat / Film.beat
    }

    private func phone(mt: Double) -> some View {
        let s = Scene.phone.range.lowerBound
        let macIn = ramp(t, s, s + 30, E.outQuint)
        let arrive = ramp(t, s + 8, s + 44, E.outQuint)
        let float = sin((t - s) / 50) * 5
        let tap = Self.ours(Cue.tap, in: .phone), landed = Self.ours(Cue.resumed, in: .phone)
        let openCard = Self.ours(Cue.openCard, in: .phone)
        let mac = CompanionAct.panel.size
        let to = CGPoint(x: Self.macOrigin.x + MacSessionPanel.selected(0).x, y: Self.macOrigin.y + MacSessionPanel.selected(0).y)
        return ZStack(alignment: .topLeading) {
            Backdrop(t: t, intensity: 0.9, size: Self.size)
            MacSessionPanel(t: mt)
                .frame(width: mac.width, height: mac.height)
                .scaleEffect(0.94 + 0.06 * macIn)
                .opacity(macIn)
                .position(x: Self.macOrigin.x + mac.width / 2, y: Self.macOrigin.y + mac.height / 2 + 40 * (1 - macIn))
            Phone(t: mt)
                .scaleEffect(Self.phoneScale)
                .position(x: Self.phoneCenter.x, y: Self.phoneCenter.y + 600 * (1 - arrive) + float)
                .opacity(min(1, arrive * 2))

            lines(["Your fleet,", "in your pocket."], at: s + 8, until: openCard, size: 84)
                .position(x: Self.mid, y: 300)
            lines(["Allow it", "from anywhere."], at: openCard + 2, until: Scene.phone.range.upperBound + 16, size: 84)
                .position(x: Self.mid, y: 300)
            flight(from: Self.onPhone(Phone.allow), to: to, tap: tap, land: landed)
        }
        .frame(width: Self.size.width, height: Self.size.height, alignment: .topLeading)
    }

    /// The orange dot: lifts off the tapped button, sweeps up to the Mac, and lands with a ping.
    @ViewBuilder
    private func flight(from: CGPoint, to: CGPoint, tap: Double, land: Double) -> some View {
        let p = ramp(t, tap + 2, land, E.inOutCubic)
        if t >= tap + 2 && t < land + 80 {
            ZStack {
                if p < 1 {
                    ForEach(1..<7, id: \.self) { j in
                        let q = max(0, p - Double(j) * 0.025)
                        Circle().fill(FC.originalAccent.opacity(0.28 * (1 - Double(j) / 7)))
                            .frame(width: 26 - CGFloat(j) * 2, height: 26 - CGFloat(j) * 2)
                            .position(Self.arc(from, to, q))
                    }
                    Circle().fill(FC.originalAccent)
                        .frame(width: 26, height: 26)
                        .shadow(color: FC.originalAccent.opacity(0.8), radius: 10)
                        .position(Self.arc(from, to, p))
                }
                Ping(t: t, at: land, center: to, reach: 220, canvas: Self.size)
            }
            .frame(width: Self.size.width, height: Self.size.height)
        }
    }

    /// Straight up off the phone, then over to the Mac.
    static func arc(_ a: CGPoint, _ b: CGPoint, _ p: Double) -> CGPoint {
        let mid = CGPoint(x: a.x, y: b.y - 60)
        let u = 1 - p
        return CGPoint(x: u * u * a.x + 2 * u * p * mid.x + p * p * b.x, y: u * u * a.y + 2 * u * p * mid.y + p * p * b.y)
    }

    // MARK: - 6 · Formation

    static let wave = Vert.v(15, 0, 2)
    static let gather = Vert.v(15, 2, 2)
    static let tagline = Vert.v(15, 3)
    static let lockup = Vert.v(16, 3)
    static let url = Vert.v(17)
    static let finalPing = Vert.v(17, 0, 2)
    static let tagSize: CGFloat = 112
    static let tagLines = ["Your agents,", "in formation"]
    static let tagY: CGFloat = 860

    /// The tagline's period: just past the end of its second line, on the baseline.
    static var tagDot: CGPoint {
        let w = headlineWidth(tagLines[1], size: tagSize)
        let font = NSFont.systemFont(ofSize: tagSize, weight: .bold)
        let lineH = font.ascender - font.descender
        let center = tagY + (lineH + tagSize * 0.06) / 2
        let baseline = center - lineH / 2 + font.ascender
        let r = Lockup.radius(size: tagSize * 1.1)
        return CGPoint(x: mid + w / 2 + 0.05 * tagSize + r, y: baseline - r - 1)
    }

    private var end: some View {
        let s = Scene.end.range.lowerBound
        let pull = ramp(t, s, s + 70, E.inOutCubic)
        let fold = ramp(t, Self.gather - 26, Self.gather + 4, E.inCubic)
        let lockDot = Lockup.full(centeredOn: Self.mid, Self.markY, size: Self.markSize)
        let hop = ramp(t, Self.tagline + 18, Self.tagline + 40, E.inOutCubic)
        let toLock = ramp(t, Self.lockup, Self.lockup + 30, E.inOutQuint)
        let reveal = ramp(t, Self.lockup + 8, Self.lockup + 44, E.outExpo)
        let bump = 1 + 0.2 * sin(.pi * ramp(t, Self.finalPing, Self.finalPing + 14, E.linear))
        let center = CGPoint(x: Self.mid, y: 960)
        let hopped = CGPoint(x: lerp(center.x, Self.tagDot.x, hop), y: lerp(center.y, Self.tagDot.y, hop) - 160 * sin(.pi * hop))
        let dot = lerp(hopped, lockDot, toLock)

        return ZStack {
            Backdrop(t: t, intensity: 0.7 * (1 - fold) + 0.35, size: Self.size)
            if fold < 1 {
                wall(fold: fold)
                    .scaleEffect(exp(lerp(log(3.0), log(0.95), pull)))
                    .tabletop(44 * pull, yaw: -18 * pull, perspective: 0.5)
            }
            lines(Self.tagLines, at: Self.tagline, until: Self.lockup + 10, size: Self.tagSize)
                .position(x: Self.mid, y: Self.tagY)
            Ping(t: t, at: Self.gather, center: center, reach: 700, canvas: Self.size)
            Ping(t: t, at: Self.finalPing, center: lockDot, reach: 460, canvas: Self.size)
            if t >= Self.gather - 6 {
                BrandLockup(dot: dot, size: lerp(Self.tagSize * 1.1, Self.markSize, toLock), reveal: reveal,
                            hull: ramp(t, Self.lockup + 22, Self.lockup + 38, E.inOutCubic),
                            sail: ramp(t, Self.lockup + 30, Self.lockup + 50, E.outBack),
                            dotScale: bump)
            }
            Text(REPO_URL)
                .font(.system(size: 32, weight: .medium, design: .monospaced))
                .foregroundStyle(FC.textTertiary)
                .opacity(ramp(t, Self.url, Self.url + 20))
                .position(x: Self.mid, y: 1060)
        }
        .frame(width: Self.size.width, height: Self.size.height)
    }

    /// A wall of Flotilla windows, taller than wide, centered on ours; folding shrinks each to
    /// nothing, outermost first.
    private func wall(fold: Double) -> some View {
        let cols = 5, rows = 11
        let cell = CGSize(width: 400, height: 232)
        return ZStack {
            ForEach(0..<(cols * rows), id: \.self) { k in
                let c = k % cols - cols / 2, r = k / cols - rows / 2
                let d = sqrt(Double(c * c + r * r))
                let wave = max(0, sin(.pi * clamp01((t - Self.wave - d * 5) / 22)))
                let shrink = clamp01(fold * 1.6 - (1 - d / 7) * 0.6)
                MiniWindow(variant: (k * 7) % 4, seed: Double(k), isOurs: c == 0 && r == 0, t: t)
                    .frame(width: cell.width - 24, height: cell.height - 24)
                    .scaleEffect((1 + 0.08 * wave) * (1 - shrink))
                    .brightness(0.12 * wave)
                    .offset(x: CGFloat(c) * cell.width, y: CGFloat(r) * cell.height - 26 * wave)
            }
        }
        .frame(width: Self.size.width, height: Self.size.height)
    }

    // MARK: - Sync points

    static var cues: [String: [Double]] {
        [
            "windowPops": windowPops, "waiting": [waiting], "implode": [implode], "silence": [silence],
            "drop1": [Vert.v(4)], "descriptor": [Vert.v(4, 1)], "toApp": [toApp],
            "fleet": [Vert.v(6)], "landings": landings, "fleetAsk": [fleetAsk],
            "scenes": Scene.allCases.map(\.range.lowerBound),
            "permission": [ours(Cue.permission, in: .answer)], "keyPress": [ours(Cue.keyPress, in: .answer)],
            "approved": [ours(Cue.approved, in: .answer)],
            "chipOpen": [ours(Cue.chipOpen, in: .handoff)], "chipPick": [ours(Cue.chipPick, in: .handoff)],
            "handoff": [ours(Cue.handoff, in: .handoff)], "flights": Cue.flights.map { ours($0, in: .handoff) },
            "transcoded": [ours(Cue.transcoded, in: .handoff)],
            "phoneAlert": [ours(Cue.phoneAlert, in: .phone)], "openCard": [ours(Cue.openCard, in: .phone)],
            "tap": [ours(Cue.tap, in: .phone)], "resumed": [ours(Cue.resumed, in: .phone)],
            "wave": [wave], "gather": [gather], "tagline": [tagline], "lockup": [lockup], "url": [url], "finalPing": [finalPing],
        ]
    }

    static var acts: [String: [Double]] {
        [
            "hook": [0, Vert.v(4)], "drop": [Vert.v(4), Vert.v(6)], "groove": [Vert.v(6), Vert.v(12)],
            "breakdown": [Vert.v(12), Vert.v(14)], "build": [Vert.v(14), Vert.v(15)], "finale": [Vert.v(15), Double(total)],
        ]
    }
}

/// This film's clock: 120 BPM at 60 fps, so a beat is 30 frames and a bar is two seconds.
enum Vert {
    static let bpm = 120
    static let beat: Double = 60 * Double(Film.fps) / Double(bpm)

    static func v(_ bar: Int, _ beat: Double = 0, _ sub: Double = 0) -> Double {
        (Double((bar - 1) * 4) + beat) * Self.beat + sub * Self.beat / 4
    }

    /// The main film's time for this film's `t`, with this film's `from` showing the main film's
    /// `to`, one beat for one beat.
    static func main(_ t: Double, from: Double, to: Double) -> Double {
        to + (t - from) * Film.beat / beat
    }
}
