import AppKit
import DesignSystem
import SwiftUI

/// Variant "onetake": one continuous camera move, no cuts. It opens on a single orange status dot
/// filling the frame and pulls back — to its tile asking for permission, to its window, to the
/// iPhone lying beside it where a tap answers the request, to the wall of Flotilla screens around
/// them — until the whole wall turns out to be laid out in the shape of the sail, which shrinks
/// into the lockup.
struct OneTakeFilm: View {
    let t: Double

    static let total = Int(b(19)) // 36s

    enum C {
        static let open = b(1)
        static let caption0 = b(1, 1)
        static let toTile = b(2, 2)
        static let permission = b(2, 3)
        static let caption1 = b(3, 1)
        static let toWindow = b(4)
        static let caption2 = b(4, 3)
        static let toPhone = b(6)
        static let alert = b(6, 3)
        static let openCard = b(7, 1)
        static let tap = b(7, 3)
        static let approved = b(7, 3, 1)
        static let caption3 = b(7, 1)
        static let toWall = b(9)
        static let caption4 = b(9, 3)
        static let toSail = b(11)
        static let sailRevealed = b(13)
        static let toLockup = b(14)
        static let lockup = b(15)
        static let finalPing = b(16, 2)
    }

    static let cues: [String: [Double]] = [
        "open": [C.open], "toTile": [C.toTile], "permission": [C.permission], "toWindow": [C.toWindow],
        "toPhone": [C.toPhone], "alert": [C.alert], "openCard": [C.openCard], "tap": [C.tap], "approved": [C.approved],
        "toWall": [C.toWall], "toSail": [C.toSail], "sailRevealed": [C.sailRevealed], "toLockup": [C.toLockup],
        "lockup": [C.lockup], "finalPing": [C.finalPing],
    ]
    static let acts: [String: [Double]] = [
        "macro": [0, b(4)], "window": [b(4), b(6)], "phone": [b(6), b(9)], "wall": [b(9), b(13)], "sail": [b(13), b(15)], "end": [b(15), Double(total)],
    ]

    /// The one request the whole film follows — the same on the Mac and on the phone.
    static let ask = (command: "rm -rf build", reason: "Clear the stale build folder and rebuild")

    // MARK: - The world, in window points. Every cell holds a screen; ours is the hero.

    static let pitch = CGSize(width: 1600, height: 900)
    static let lockupSize: CGFloat = 170
    static let lockupDot = Lockup.full(centeredOn: 960, 480, size: lockupSize)
    static let sailSize = 0.94 * lockupSize
    static let sailCenter = CGPoint(x: Lockup.lettersLeft(dot: lockupDot, size: lockupSize) - 0.875 * lockupSize,
                                    y: Lockup.centerY(dot: lockupDot, size: lockupSize))

    struct Cell: Hashable { let c: Int, r: Int }

    struct Mosaic {
        let cols: Int, rows: Int
        let cells: [Cell]
        let hero: Cell
        let glyph: CGSize
    }

    /// `sailboat.fill` rasterized onto the screen grid, so the wall draws the logo.
    static let mosaic: Mosaic = {
        let config = NSImage.SymbolConfiguration(pointSize: sailSize, weight: .regular)
        let image = NSImage(systemSymbolName: "sailboat.fill", accessibilityDescription: nil)!.withSymbolConfiguration(config)!
        let glyph = image.size
        let cols = 26
        let rows = Int((Double(cols) * pitch.width * glyph.height / glyph.width / pitch.height).rounded())
        let ctx = CGContext(data: nil, width: cols, height: rows, bitsPerComponent: 8, bytesPerRow: cols * 4,
                            space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
        NSGraphicsContext.current = NSGraphicsContext(cgContext: ctx, flipped: false)
        image.draw(in: CGRect(x: 0, y: 0, width: cols, height: rows))
        NSGraphicsContext.current = nil
        let data = ctx.data!.assumingMemoryBound(to: UInt8.self)
        var cells: [Cell] = []
        for r in 0..<rows {
            for c in 0..<cols where data[(r * cols + c) * 4 + 3] > 110 { // bitmap rows run top-down
                cells.append(Cell(c: c, r: r))
            }
        }
        let target = (Double(cols) * 0.45, Double(rows) * 0.42)
        let hero = cells.filter { cells.contains(Cell(c: $0.c + 1, r: $0.r)) }.min { a, b in
            hypot(Double(a.c) - target.0, Double(a.r) - target.1) < hypot(Double(b.c) - target.0, Double(b.r) - target.1)
        }!
        return Mosaic(cols: cols, rows: rows, cells: cells, hero: hero, glyph: glyph)
    }()

    /// The phone lies in the cell right of our window.
    static var phoneCell: Cell { Cell(c: mosaic.hero.c + 1, r: mosaic.hero.r) }

    /// What each cell shows. Near ours: real screens of the app, and phones. Further out: thumbnails.
    enum Screen { case hero, phone, board, diff, handoff, worktrees, launcher, grid, thumbnail }

    static func screen(_ cell: Cell) -> Screen {
        if cell == mosaic.hero { return .hero }
        if cell == phoneCell { return .phone }
        let dc = cell.c - mosaic.hero.c, dr = cell.r - mosaic.hero.r
        guard abs(dc) <= 3 && abs(dr) <= 3 else { return .thumbnail }
        let kinds: [Screen] = [.board, .diff, .grid, .handoff, .phone, .worktrees, .launcher, .board, .grid, .diff, .handoff, .worktrees]
        return kinds[abs(dc * 5 + dr * 3 + 7) % kinds.count]
    }

    static func cellOrigin(_ cell: Cell) -> CGPoint {
        CGPoint(x: CGFloat(cell.c) * pitch.width, y: CGFloat(cell.r) * pitch.height)
    }

    static var heroOrigin: CGPoint { cellOrigin(mosaic.hero) }
    static var heroTile: CGRect { AppLayout.tile(4).offsetBy(dx: heroOrigin.x, dy: heroOrigin.y) }
    static var heroDot: CGPoint { CGPoint(x: heroTile.minX + 11.5, y: heroTile.minY + 14) }
    static var mosaicCenter: CGPoint {
        CGPoint(x: CGFloat(mosaic.cols) * pitch.width / 2 - 80, y: CGFloat(mosaic.rows) * pitch.height / 2 - 50)
    }

    struct Shot { var center: CGPoint; var zoom: CGFloat }

    static var shots: [(at: Double, shot: Shot)] {
        let window = CGRect(origin: heroOrigin, size: AppLayout.size)
        // The waiting tile and the phone, framed together so the tap and the tile answering both read.
        let phoneCenter = CGPoint(x: heroOrigin.x + pitch.width + AppLayout.size.width / 2, y: heroOrigin.y + AppLayout.size.height / 2)
        let pair = CGRect(x: heroTile.midX - 380, y: min(heroTile.minY, phoneCenter.y - 420) - 60,
                          width: phoneCenter.x + 380 - (heroTile.midX - 380), height: 960)
        let neighbourhood = CGRect(x: heroOrigin.x - 1.3 * pitch.width, y: heroOrigin.y - 1.2 * pitch.height, width: 4.2 * pitch.width, height: 3.4 * pitch.height)
        let full = CGFloat(mosaic.cols) * pitch.width
        let fit = Film.height * 0.9 / (CGFloat(mosaic.rows) * pitch.height)
        let final = mosaic.glyph.width / full
        let tile = CGPoint(x: heroTile.midX, y: heroTile.midY)
        let win = CGPoint(x: window.midX, y: window.midY)
        let two = CGPoint(x: pair.midX, y: pair.midY)
        let hood = CGPoint(x: neighbourhood.midX, y: neighbourhood.midY)
        return [
            (C.open, Shot(center: heroDot, zoom: 110)),
            (C.toTile, Shot(center: heroDot, zoom: 90)),
            (C.toTile + 90, Shot(center: tile, zoom: 1.9)),
            (C.toWindow, Shot(center: tile, zoom: 1.75)),
            (C.toWindow + 110, Shot(center: win, zoom: 1.2)),
            (C.toPhone, Shot(center: win, zoom: 1.14)),
            (C.toPhone + 80, Shot(center: two, zoom: min(Film.width / pair.width, Film.height / pair.height))),
            (C.toWall, Shot(center: two, zoom: min(Film.width / pair.width, Film.height / pair.height) * 0.96)),
            (C.toWall + 150, Shot(center: hood, zoom: Film.width / neighbourhood.width)),
            (C.toSail, Shot(center: hood, zoom: Film.width / neighbourhood.width * 0.92)),
            (C.sailRevealed, Shot(center: mosaicCenter, zoom: fit)),
            (C.toLockup, Shot(center: mosaicCenter, zoom: fit * 0.97)),
            // The mosaic lands exactly where the lockup draws its sail.
            (C.lockup, Shot(center: CGPoint(x: mosaicCenter.x - (sailCenter.x - Film.width / 2) / final,
                                            y: mosaicCenter.y - (sailCenter.y - Film.height / 2) / final), zoom: final)),
        ]
    }

    /// The camera between shots: zoom log-interpolated, center weighted by 1/zoom so pull-backs feel natural.
    static func camera(_ t: Double) -> Shot {
        let s = shots
        guard t > s[0].at else { return s[0].shot }
        guard let k = s.indices.dropLast().last(where: { s[$0].at <= t }), k + 1 < s.count else { return s.last!.shot }
        let a = s[k], b = s[k + 1]
        let p = E.inOutCubic(clamp01((t - a.at) / (b.at - a.at)))
        let za = a.shot.zoom, zb = b.shot.zoom
        let z = exp(lerp(log(za), log(zb), p))
        let w = abs(1 / zb - 1 / za) < 1e-9 ? p : (1 / z - 1 / za) / (1 / zb - 1 / za)
        return Shot(center: lerp(a.shot.center, b.shot.center, w), zoom: z)
    }

    // MARK: - Drawing

    var body: some View {
        let cam = Self.camera(t)
        let toScreen: (CGPoint) -> CGPoint = { p in
            CGPoint(x: Film.width / 2 + (p.x - cam.center.x) * cam.zoom, y: Film.height / 2 + (p.y - cam.center.y) * cam.zoom)
        }
        let orange = ramp(t, C.toSail + 60, C.sailRevealed, E.inOutCubic)
        let glyphIn = ramp(t, C.lockup - 20, C.lockup, E.inOutCubic)
        let finalShift = ramp(t, C.lockup, C.lockup + 30, E.inOutQuint)

        ZStack(alignment: .topLeading) {
            FC.canvas
            ForEach(Self.mosaic.cells, id: \.self) { cell in
                let o = toScreen(Self.cellOrigin(cell))
                let w = AppLayout.size.width * cam.zoom, h = AppLayout.size.height * cam.zoom
                if o.x < Film.width && o.y < Film.height && o.x + w > 0 && o.y + h > 0 && glyphIn < 1 {
                    cellView(cell, width: w, zoom: cam.zoom)
                        .overlay(RoundedRectangle(cornerRadius: max(1, 16 * cam.zoom)).fill(FC.originalAccent.opacity(orange)))
                        .frame(width: w, height: h)
                        .offset(x: o.x, y: o.y)
                        .opacity(1 - glyphIn)
                }
            }
            if t < C.toTile + 40 {
                Ping(t: t, at: C.open + 20, center: CGPoint(x: Film.width / 2, y: Film.height / 2), reach: 900)
            }

            // The mosaic becomes the glyph, and the wordmark joins it.
            if glyphIn > 0 {
                BrandLockup(dot: Self.lockupDot, size: Self.lockupSize, reveal: finalShift,
                            hull: 1, sail: 1, dotScale: finalShift * (1 + 0.2 * sin(.pi * ramp(t, C.finalPing, C.finalPing + 14, E.linear))))
                    .opacity(glyphIn)
                Ping(t: t, at: C.finalPing, center: Self.lockupDot, reach: 500)
                Text(REPO_URL).font(.system(size: 22, weight: .medium, design: .monospaced)).foregroundStyle(FC.textTertiary)
                    .opacity(ramp(t, C.finalPing, C.finalPing + 20))
                    .position(x: 960, y: 690)
            }

            captions
        }
        .frame(width: Film.width, height: Film.height, alignment: .topLeading)
        .opacity(1 - ramp(t, Double(Self.total) - 24, Double(Self.total), E.inCubic))
    }

    /// One cell of the wall at its on-screen width: the full screen when it's big enough to read,
    /// a thumbnail when it's small, a plain tile when it's a speck.
    @ViewBuilder
    private func cellView(_ cell: Cell, width w: CGFloat, zoom: CGFloat) -> some View {
        let kind = Self.screen(cell)
        if w < 70 && kind != .hero {
            RoundedRectangle(cornerRadius: max(1, w * 0.04)).fill(Color.white.opacity(0.1))
        } else if kind == .thumbnail || (w < 150 && kind != .hero && kind != .phone) {
            MiniWindow(variant: (cell.c * 7 + cell.r * 3) % 4, seed: Double(cell.c * 31 + cell.r), isOurs: false, t: t)
                .frame(width: 376, height: 208)
                .scaleEffect(w / 376, anchor: .topLeading)
                .frame(width: w, height: w * 208 / 376, alignment: .topLeading)
        } else {
            screenView(kind, cell: cell)
                .frame(width: AppLayout.size.width, height: AppLayout.size.height)
                .scaleEffect(zoom, anchor: .topLeading)
                .frame(width: AppLayout.size.width * zoom, height: AppLayout.size.height * zoom, alignment: .topLeading)
        }
    }

    /// A screen at window points (1440 × 800).
    @ViewBuilder
    private func screenView(_ kind: Screen, cell: Cell) -> some View {
        let seed = Double(cell.c * 13 + cell.r * 7)
        switch kind {
        case .hero:
            AppWindow(t: t, detail: .grid(heroTiles), statuses: heroTiles.map(\.status))
        case .phone:
            let pt = cell == Self.phoneCell ? t - C.openCard + Cue.openCard : Cue.resumed + 60 + rand(seed) * 400
            Phone(t: pt)
                .scaleEffect(0.86)
                .frame(width: AppLayout.size.width, height: AppLayout.size.height)
        case .grid:
            AppWindow(t: t, detail: .grid(Fleet.sessions.indices.map { i in
                TileState(status: [.working, .ready, .working, .waiting, .working, .ready][(i + Int(seed)) % 6],
                          chars: Fleet.sessions[i].chars(t + 400 + seed * 20, from: 0))
            }))
        case .launcher:
            AppWindow(t: t, detail: .empty) {
                ZStack {
                    Color.black.opacity(0.35)
                    Launcher(t: Cue.typeTo + 20).scaleEffect(1.1)
                }
                .frame(width: AppLayout.size.width, height: AppLayout.size.height)
            }
        default:
            AppWindow(t: t, detail: .empty, statuses: Fleet.sessions.indices.map { [.working, .ready, .waiting, .working, .working, .ready][($0 + Int(seed)) % 6] }) {
                panel(kind, seed: seed)
                    .frame(width: 1230, height: 1080)
                    .scaleEffect(0.66)
                    .frame(width: AppLayout.content.width, height: AppLayout.content.height)
                    .offset(x: AppLayout.content.minX, y: AppLayout.content.minY)
            }
        }
    }

    /// The feature panels, held at a moment where they read well, drifting slowly.
    @ViewBuilder
    private func panel(_ kind: Screen, seed: Double) -> some View {
        let drift = max(0, t - C.toWall) * 0.5
        switch kind {
        case .board: BoardPanel(t: min(Cue.feature[3] + 200, Cue.boardMoves[0] - 20 + drift + rand(seed) * 60))
        case .diff: DiffPanel(t: min(Cue.feature[4] + 230, Cue.diffLines[3] + drift + rand(seed) * 40))
        case .handoff: HandoffPanel(t: min(Cue.feature[2] + 230, Cue.flights[2] + drift + rand(seed) * 40))
        default: WorktreePanel(t: min(Cue.feature[1] + 230, Cue.commits[2] + drift + rand(seed) * 40))
        }
    }

    /// Our window's tiles: tile 4 asks for permission until the phone answers it.
    private var heroTiles: [TileState] {
        let orange = ramp(t, C.toSail + 60, C.sailRevealed, E.inOutCubic)
        return Fleet.sessions.indices.map { i in
            var s = TileState(chars: Fleet.sessions[i].chars(t + 300, from: 0))
            if i == 4 {
                s.ask = Self.ask
                s.chars = min(s.chars, NeedsYouPanel.cap)
                if t < C.approved {
                    s.status = .permission
                    s.permission = ramp(t, C.permission, C.permission + 14)
                } else {
                    s.chars = NeedsYouPanel.cap + Int((t - C.approved) * 2.8)
                    s.permission = 1 - ramp(t, C.approved, C.approved + 10)
                    s.selected = ramp(t, C.approved, C.approved + 10) * (1 - orange)
                }
            }
            return s
        }
    }

    private var captions: some View {
        ZStack {
            caption("Something needs you.", at: C.caption0, until: C.toTile + 30)
            caption("An agent wants to run rm -rf build.", at: C.caption1, until: C.toWindow)
            caption("It's one of six.", at: C.caption2, until: C.toPhone + 10)
            caption("Answer it from anywhere.", at: C.caption3, until: C.toWall + 20)
            caption("Every project. Every screen.", at: C.caption4, until: C.toSail + 30)
            caption("Your agents, in formation.", at: C.toSail + 90, until: C.lockup - 10)
        }
    }

    private func caption(_ text: String, at: Double, until: Double) -> some View {
        Headline(text: text, t: t, at: at, until: until, size: 62)
            .shadow(color: .black.opacity(0.8), radius: 24)
            .position(x: 960, y: 980)
            .opacity(t >= at - 1 && t < until ? 1 : 0)
    }
}
