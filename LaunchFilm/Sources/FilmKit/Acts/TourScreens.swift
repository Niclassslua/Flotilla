import AppKit
import CoreImage
import CoreImage.CIFilterBuiltins
import DesignSystem
import SessionKit
import SwiftUI

// The detail column's screens for the tour, in window points. Home, the commit graph, Settings ▸
// iPhone Companion and the pairing sheet are pictures of the real app, rendered from its own views
// by scripts/FilmReferenceRenderTests.swift; the film animates them. The palette is recreated.

enum TourLayout {
    /// The detail column when there's no group bar.
    static let detail = CGRect(x: AppLayout.sidebar + 8, y: AppLayout.bar, width: AppLayout.size.width - AppLayout.sidebar - 16, height: AppLayout.size.height - AppLayout.bar - 8)
}

/// Renders of the real app (see README), @2x.
enum AppShot: String {
    case home, graph, settingsSidebar = "settings-sidebar", settingsCompanion = "settings-companion"
    case pairingSheet = "pairing-sheet", pairingReceipt = "pairing-receipt"

    @MainActor static var cache: [AppShot: NSImage] = [:]

    @MainActor var nsImage: NSImage {
        if let hit = Self.cache[self] { return hit }
        let url = Bundle.module.url(forResource: rawValue, withExtension: "png", subdirectory: "Resources/app")!
        let img = NSImage(contentsOf: url)!
        Self.cache[self] = img
        return img
    }

    /// Size in points.
    @MainActor var size: CGSize {
        let rep = nsImage.representations.first!
        return CGSize(width: CGFloat(rep.pixelsWide) / 2, height: CGFloat(rep.pixelsHigh) / 2)
    }

    @MainActor func image(_ size: CGSize? = nil) -> some View {
        let s = size ?? self.size
        return Image(nsImage: nsImage).resizable().interpolation(.high).frame(width: s.width, height: s.height)
    }
}

/// A value that pops in on its cue: rises a little, sharpens, settles.
private struct PopIn: ViewModifier {
    let t: Double
    let at: Double
    func body(content: Content) -> some View {
        let p = ramp(t, at, at + 22, E.outQuint)
        content
            .opacity(p)
            .offset(y: 18 * (1 - p))
            .scaleEffect(0.97 + 0.03 * p)
            .blur(radius: 6 * (1 - p))
    }
}

extension View {
    fileprivate func popIn(_ t: Double, at: Double) -> some View { modifier(PopIn(t: t, at: at)) }
}

private func projectMark(_ project: String, size: CGFloat) -> some View {
    let tint = projectTint[project, default: .gray]
    return RoundedRectangle(cornerRadius: size * 0.27, style: .continuous).fill(tint.opacity(0.24))
        .frame(width: size, height: size)
        .overlay(Text(project.prefix(1).uppercased()).font(.system(size: size * 0.46, weight: .bold, design: .rounded)).foregroundStyle(tint))
}

// MARK: - Home

/// Home, as the app draws it: the greeting, the project cards (they pop in), then it scrolls down
/// to "Your activity" and the default widgets land one by one as they come into view.
struct HomeScreen: View {
    let t: Double

    /// Pieces of the render that animate, in its points.
    static let cards: [CGRect] = [
        CGRect(x: 38, y: 183, width: 362, height: 145), CGRect(x: 413, y: 183, width: 362, height: 145),
        CGRect(x: 788, y: 183, width: 362, height: 145), CGRect(x: 38, y: 341, width: 362, height: 146),
        CGRect(x: 413, y: 341, width: 362, height: 146),
    ]
    static let widgets: [CGRect] = [
        CGRect(x: 38, y: 569, width: 1112, height: 176), CGRect(x: 38, y: 757, width: 362, height: 174),
        CGRect(x: 413, y: 757, width: 362, height: 174), CGRect(x: 788, y: 757, width: 362, height: 174),
        CGRect(x: 38, y: 944, width: 1112, height: 175),
    ]

    var body: some View {
        let shot = AppShot.home
        let full = shot.size
        let scroll = (full.height - TourLayout.detail.height) * ramp(t, Cue.homeScroll.0, Cue.homeScroll.1, E.inOutCubic)
        let pieces = Self.cards.enumerated().map { ($1, Cue.homePops[$0]) } + Self.widgets.enumerated().map { ($1, Cue.homeWidgets[$0]) }

        ZStack(alignment: .topLeading) {
            // The page's own empty background (a strip of its right margin, stretched), so a piece
            // that hasn't landed yet leaves the backdrop showing rather than a hole.
            shot.image()
                .offset(x: -1160)
                .frame(width: 20, height: full.height, alignment: .topLeading)
                .clipped()
                .scaleEffect(x: full.width / 20, y: 1, anchor: .leading)
                .frame(width: full.width, height: full.height, alignment: .topLeading)
            // Everything that doesn't animate: the backdrop, greeting, section titles.
            shot.image()
                .mask {
                    Canvas { ctx, size in
                        ctx.fill(Path(CGRect(origin: .zero, size: size)), with: .color(.black))
                        ctx.blendMode = .destinationOut
                        for (r, _) in pieces { ctx.fill(Path(roundedRect: r, cornerRadius: 12), with: .color(.black)) }
                    }
                }
            ForEach(pieces.indices, id: \.self) { k in
                let (r, at) = pieces[k]
                let p = ramp(t, at, at + 22, E.outQuint)
                shot.image()
                    .offset(x: -r.minX, y: -r.minY)
                    .frame(width: r.width, height: r.height, alignment: .topLeading)
                    .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
                    .scaleEffect(0.96 + 0.04 * p)
                    .opacity(p)
                    .blur(radius: 6 * (1 - p))
                    .offset(x: r.minX, y: r.minY + 16 * (1 - p))
            }
        }
        .frame(width: full.width, height: full.height, alignment: .topLeading)
        .offset(y: -scroll)
        .frame(width: TourLayout.detail.width, height: TourLayout.detail.height, alignment: .topLeading)
        .clipped()
    }
}

// MARK: - Command palette

/// ⌘K: "Search commands and sessions", filtered as you type, the match highlighted.
struct PaletteOverlay: View {
    let t: Double

    static let query = "graph"
    struct Row { let title: String; let subtitle: String; let icon: String; let section: String; let matches: Bool }
    static let rows: [Row] = [
        Row(title: "Home", subtitle: "Projects and activity", icon: "house", section: "Navigation", matches: false),
        Row(title: "Board", subtitle: "Sessions by status", icon: "rectangle.split.3x1", section: "Navigation", matches: false),
        Row(title: "Commit Graph", subtitle: "api-server · Git ▸ Commits", icon: "point.3.connected.trianglepath.dotted", section: "Navigation", matches: true),
        Row(title: "New Session", subtitle: "⌘N", icon: "plus", section: "Navigation", matches: false),
        Row(title: "api-server", subtitle: "~/Developer/api-server", icon: "folder", section: "Projects", matches: true),
        Row(title: "Auth migration", subtitle: "Claude Code · migrate sessions from JWT to opaque tokens", icon: "terminal", section: "Active sessions", matches: false),
        Row(title: "Rate limiter", subtitle: "Claude Code · add token-bucket rate limiting", icon: "terminal", section: "Active sessions", matches: false),
    ]

    var body: some View {
        let open = ramp(t, Cue.paletteOpen, Cue.paletteOpen + 12, E.outBack)
        let close = ramp(t, Cue.tourGraph - 6, Cue.tourGraph + 4, E.inCubic)
        let typed = Int(Double(Self.query.count) * ramp(t, Cue.paletteTypeFrom, Cue.paletteTypeTo, E.linear))
        let filter = ramp(t, Cue.paletteTypeFrom + 6, Cue.paletteTypeTo, E.inOutCubic)
        let enter = ramp(t, Cue.paletteEnter, Cue.paletteEnter + 3) * (1 - ramp(t, Cue.paletteEnter + 4, Cue.paletteEnter + 9))
        if open > 0.001 && close < 1 {
            ZStack(alignment: .top) {
                Color.black.opacity(0.35 * min(1, open) * (1 - close))
                palette(typed: typed, filter: filter, enter: enter)
                    .scaleEffect((0.94 + 0.06 * open) * (1 - 0.03 * close), anchor: .top)
                    .opacity(min(1, open) * (1 - close))
                    .padding(.top, 110)
            }
            .frame(width: AppLayout.size.width, height: AppLayout.size.height)
        }
    }

    private func palette(typed: Int, filter: Double, enter: Double) -> some View {
        let text = String(Self.query.prefix(typed))
        return VStack(spacing: 0) {
            HStack(spacing: 10) {
                Image(systemName: "magnifyingglass").font(.system(size: 15)).foregroundStyle(FC.textSecondary)
                ZStack(alignment: .leading) {
                    Text("Search commands and sessions").foregroundStyle(FC.textTertiary).opacity(typed == 0 ? 1 : 0)
                    (Text(text).foregroundStyle(FC.textPrimary) + Text("│").foregroundStyle(FC.originalAccent))
                }
                .font(.system(size: 17))
                Spacer()
                Text("esc").font(.system(size: 10.5, design: .monospaced)).foregroundStyle(FC.textTertiary)
                    .padding(.horizontal, 7).padding(.vertical, 3)
                    .background(Color.white.opacity(0.08), in: RoundedRectangle(cornerRadius: 5))
            }
            .padding(.horizontal, 18).padding(.vertical, 15)
            Rectangle().fill(Color.white.opacity(0.1)).frame(height: 0.5)
            VStack(alignment: .leading, spacing: 2) {
                ForEach(Self.rows.indices, id: \.self) { i in
                    let row = Self.rows[i]
                    let keep = row.matches ? 1 : 1 - filter
                    // A section's title stays while any of its rows do.
                    let first = i == 0 || Self.rows[i - 1].section != row.section
                    let sectionKeeps = Self.rows.contains { $0.section == row.section && $0.matches } ? 1 : 1 - filter
                    let selected = i == Self.rows.firstIndex(where: \.matches) && filter > 0.5
                    if first {
                        Text(row.section).font(.system(size: 10.5, weight: .semibold)).foregroundStyle(FC.textTertiary)
                            .padding(.horizontal, 10).padding(.top, 8).padding(.bottom, 2)
                            .frame(height: 26 * sectionKeeps, alignment: .bottom)
                            .opacity(sectionKeeps)
                            .clipped()
                    }
                    HStack(spacing: 10) {
                        Image(systemName: row.icon).font(.system(size: 13)).foregroundStyle(selected ? FC.originalAccent : FC.textSecondary).frame(width: 24)
                        VStack(alignment: .leading, spacing: 1) {
                            highlighted(row.title, match: row.matches ? text : "")
                                .font(.system(size: 13, weight: .medium))
                            Text(row.subtitle).font(.system(size: 11)).foregroundStyle(FC.textTertiary).lineLimit(1)
                        }
                        Spacer()
                        if selected {
                            Text("↩").font(.system(size: 12, weight: .semibold)).foregroundStyle(FC.textSecondary)
                        }
                    }
                    .padding(.horizontal, 10).frame(height: 42)
                    .background(FC.originalAccent.opacity(selected ? 0.2 + 0.25 * enter : 0), in: RoundedRectangle(cornerRadius: 8, style: .continuous))
                    .frame(height: 42 * keep, alignment: .top)
                    .opacity(keep)
                    .clipped()
                }
            }
            .padding(8)
        }
        .frame(width: 640)
        .background(RoundedRectangle(cornerRadius: 16, style: .continuous).fill(FC.surfaceElevated.opacity(0.97)))
        .overlay(RoundedRectangle(cornerRadius: 16, style: .continuous).strokeBorder(
            LinearGradient(colors: [.white.opacity(0.25), .white.opacity(0.06)], startPoint: .top, endPoint: .bottom), lineWidth: 0.75))
        .shadow(color: .black.opacity(0.55), radius: 40, y: 20)
    }

    /// The typed characters, found in order, in the accent.
    private func highlighted(_ title: String, match: String) -> Text {
        var out = Text("")
        var rest = Substring(match.lowercased())
        for ch in title {
            if let first = rest.first, Character(ch.lowercased()) == first {
                out = out + Text(String(ch)).foregroundStyle(FC.originalAccent)
                rest = rest.dropFirst()
            } else {
                out = out + Text(String(ch)).foregroundStyle(FC.textPrimary)
            }
        }
        return out
    }
}

// MARK: - Project graph

/// The project's Git ▸ Commits tab: the real ProjectGraphView (lanes, merges, refs, the agent behind
/// each commit, the selected commit's detail), revealed top to bottom under the project header.
struct GraphScreen: View {
    let t: Double

    static let header: CGFloat = 96

    var body: some View {
        let slide = ramp(t, Cue.tourGraph, Cue.tourGraph + 18, E.outQuint)
        let shot = AppShot.graph
        let reveal = ramp(t, Cue.graphCommits[0], Cue.graphCommits[Cue.graphCommits.count - 1] + 10, E.inOutCubic)
        let detail = ramp(t, Cue.graphCommits[5], Cue.graphCommits[5] + 20)
        ZStack(alignment: .topLeading) {
            header
            ZStack(alignment: .topLeading) {
                // The graph pane wipes in row by row; the commit detail fades in beside it.
                shot.image()
                    .mask {
                        VStack(spacing: 0) {
                            Rectangle().frame(height: 82 + (shot.size.height - 82) * reveal)
                            LinearGradient(colors: [.black, .clear], startPoint: .top, endPoint: .bottom).frame(height: 60)
                            Spacer(minLength: 0)
                        }
                        .frame(width: shot.size.width / 2, height: shot.size.height, alignment: .topLeading)
                        .frame(width: shot.size.width, height: shot.size.height, alignment: .topLeading)
                    }
                shot.image()
                    .mask(Rectangle().frame(width: shot.size.width / 2).frame(maxWidth: .infinity, alignment: .trailing))
                    .opacity(detail)
            }
            .offset(y: Self.header)
        }
        .frame(width: TourLayout.detail.width, height: TourLayout.detail.height, alignment: .topLeading)
        .clipped()
        .offset(x: 30 * (1 - slide))
        .opacity(slide)
    }

    private var header: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 10) {
                projectMark("api-server", size: 28)
                Text("api-server").font(.system(size: 20, weight: .semibold, design: .rounded)).foregroundStyle(FC.textPrimary)
                Text("~/Developer/api-server").font(.system(size: 11, design: .monospaced)).foregroundStyle(FC.textTertiary)
                Spacer()
            }
            HStack(spacing: 4) {
                ForEach([("Overview", "square.grid.2x2"), ("Git", "arrow.triangle.branch"), ("Files", "folder"), ("Skills", "sparkles"), ("Rules", "doc.badge.gearshape")], id: \.0) { tab in
                    let on = tab.0 == "Git"
                    Label(tab.0, systemImage: tab.1).font(.system(size: 12, weight: on ? .semibold : .regular))
                        .foregroundStyle(on ? FC.textPrimary : FC.textSecondary)
                        .padding(.horizontal, 11).frame(height: 26)
                        .background(on ? Color.white.opacity(0.12) : .clear, in: Capsule())
                }
                Spacer()
                HStack(spacing: 2) {
                    ForEach([("Changes", false), ("Commits", true)], id: \.0) { sub in
                        Text(sub.0).font(.system(size: 11.5, weight: sub.1 ? .semibold : .regular))
                            .foregroundStyle(sub.1 ? FC.textPrimary : FC.textSecondary)
                            .padding(.horizontal, 10).frame(height: 22)
                            .background(sub.1 ? Color.white.opacity(0.14) : .clear, in: RoundedRectangle(cornerRadius: 6))
                    }
                }
                .padding(2).background(Color.white.opacity(0.05), in: RoundedRectangle(cornerRadius: 8))
            }
        }
        .padding(.horizontal, 22).padding(.top, 16)
        .frame(width: TourLayout.detail.width, alignment: .leading)
    }
}

// MARK: - Settings ▸ iPhone Companion

/// The Settings window on iPhone Companion (the real sidebar and grouped form). A click on
/// "Pair iPhone…" drops the pairing sheet, its code draws itself in, and when the phone scans
/// it the sheet turns into the "iPhone paired" receipt.
struct CompanionSettingsWindow: View {
    let t: Double

    static let size = CGSize(width: 800, height: 612)
    static let top: CGFloat = 52
    static let sidebar: CGFloat = 220
    /// The "Pair iPhone…" button, in window points.
    static let pairButton = CGPoint(x: sidebar + 81, y: top + 209)
    static let sheetOrigin = CGPoint(x: (size.width - 420) / 2, y: 0)
    /// The receipt's iPhone glyph, in window points: where the camera goes next.
    static let receiptPhone = CGPoint(x: sheetOrigin.x + 54, y: sheetOrigin.y + 270)
    static let qrCenter = CGPoint(x: sheetOrigin.x + 210, y: sheetOrigin.y + 234.7)

    var body: some View {
        let sheet = ramp(t, Cue.sheetIn, Cue.sheetIn + 16, E.outCubic)
        let paired = ramp(t, Cue.paired, Cue.paired + 14, E.inOutCubic)
        ZStack(alignment: .topLeading) {
            Color(white: 0.118)
            // Sidebar column: traffic lights, search, the list.
            Color(white: 0.13).frame(width: Self.sidebar, height: Self.size.height)
            HStack(spacing: 8) {
                ForEach([Color(red: 1, green: 0.37, blue: 0.34), Color(red: 1, green: 0.74, blue: 0.18), Color(red: 0.16, green: 0.78, blue: 0.25)], id: \.self) {
                    Circle().fill($0).frame(width: 12, height: 12)
                }
            }
            .offset(x: 20, y: 20)
            HStack(spacing: 6) {
                Image(systemName: "magnifyingglass").font(.system(size: 11))
                Text("Search Settings").font(.system(size: 12))
                Spacer()
            }
            .foregroundStyle(Color.white.opacity(0.45))
            .padding(.horizontal, 9).frame(width: Self.sidebar - 24, height: 26)
            .background(Color.white.opacity(0.07), in: RoundedRectangle(cornerRadius: 8, style: .continuous))
            .offset(x: 12, y: 44)
            AppShot.settingsSidebar.image(CGSize(width: 220, height: 560)).offset(y: 80)
            Rectangle().fill(Color.white.opacity(0.08)).frame(width: 0.5, height: Self.size.height).offset(x: Self.sidebar)
            // Detail column: the title in the toolbar, then the form.
            Text("iPhone Companion").font(.system(size: 15, weight: .semibold)).foregroundStyle(.white)
                .offset(x: Self.sidebar + 20, y: 17)
            AppShot.settingsCompanion.image(CGSize(width: 580, height: 560)).offset(x: Self.sidebar, y: Self.top)
            // The button's press.
            let press = ramp(t, Cue.pairClick, Cue.pairClick + 3) * (1 - ramp(t, Cue.pairClick + 5, Cue.pairClick + 10))
            RoundedRectangle(cornerRadius: 6).fill(Color.white.opacity(0.18 * press))
                .frame(width: 63, height: 22)
                .offset(x: Self.pairButton.x - 31, y: Self.pairButton.y - 11)
            pointer
            if sheet > 0 {
                Color.black.opacity(0.28 * sheet)
                pairingSheet(paired: paired)
                    .offset(x: Self.sheetOrigin.x, y: Self.sheetOrigin.y - 520 * (1 - sheet))
            }
        }
        .frame(width: Self.size.width, height: Self.size.height, alignment: .topLeading)
        .clipShape(RoundedRectangle(cornerRadius: 18, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 18, style: .continuous).strokeBorder(
            LinearGradient(colors: [.white.opacity(0.3), .white.opacity(0.08)], startPoint: .top, endPoint: .bottom), lineWidth: 0.75))
    }

    /// The pointer glides to "Pair iPhone…" and clicks.
    @ViewBuilder
    private var pointer: some View {
        let show = ramp(t, Cue.tourSettings + 16, Cue.tourSettings + 26) * (1 - ramp(t, Cue.sheetIn, Cue.sheetIn + 8))
        if show > 0 {
            let move = ramp(t, Cue.tourSettings + 24, Cue.pairClick - 4, E.inOutCubic)
            let p = lerp(CGPoint(x: 640, y: 470), Self.pairButton, move)
            let press = ramp(t, Cue.pairClick, Cue.pairClick + 3) * (1 - ramp(t, Cue.pairClick + 5, Cue.pairClick + 10))
            Image(systemName: "cursorarrow")
                .font(.system(size: 22, weight: .regular))
                .foregroundStyle(.white)
                .shadow(color: .black.opacity(0.5), radius: 2, y: 1)
                .scaleEffect(1 - 0.12 * press, anchor: .topLeading)
                .opacity(show)
                .offset(x: p.x - 4, y: p.y - 3)
        }
    }

    /// The sheet: the render with the film's own QR code drawn into its white box, then the
    /// receipt crossfading in as the sheet settles to its height.
    private func pairingSheet(paired: Double) -> some View {
        let height = lerp(500, 400, paired)
        return ZStack(alignment: .topLeading) {
            Color(white: 0.16)
            ZStack(alignment: .topLeading) {
                AppShot.pairingSheet.image(CGSize(width: 420, height: 500))
                QRCodeView(t: t).frame(width: 260, height: 260).offset(x: 80, y: 104.7)
            }
            .opacity(1 - paired)
            AppShot.pairingReceipt.image(CGSize(width: 420, height: 500))
                .scaleEffect(0.96 + 0.04 * paired)
                .opacity(paired)
        }
        .frame(width: 420, height: height, alignment: .top)
        .clipShape(UnevenRoundedRectangle(bottomLeadingRadius: 14, bottomTrailingRadius: 14, style: .continuous))
        .shadow(color: .black.opacity(0.5), radius: 30, y: 16)
    }
}

/// A real QR code for a pairing link, its modules sweeping in from the center.
struct QRCodeView: View {
    let t: Double

    @MainActor static let modules: [[Bool]] = {
        let filter = CIFilter.qrCodeGenerator()
        filter.message = Data("flotilla://pair?host=studio.local&port=47621&code=7Q4M-XK2P-9D".utf8)
        filter.correctionLevel = "M"
        let image = filter.outputImage!
        let extent = image.extent.integral
        let w = Int(extent.width), h = Int(extent.height)
        let cg = CIContext().createCGImage(image, from: extent)!
        var buf = [UInt8](repeating: 0, count: w * h)
        let ctx = CGContext(data: &buf, width: w, height: h, bitsPerComponent: 8, bytesPerRow: w,
                            space: CGColorSpaceCreateDeviceGray(), bitmapInfo: CGImageAlphaInfo.none.rawValue)!
        ctx.draw(cg, in: CGRect(x: 0, y: 0, width: w, height: h))
        return (0..<h).map { y in (0..<w).map { x in buf[y * w + x] < 128 } }
    }()

    var body: some View {
        let m = Self.modules
        let n = m.count
        let draw = ramp(t, Cue.qrDraw, Cue.qrDraw + 40, E.outCubic)
        Canvas { ctx, size in
            let cell = size.width / CGFloat(n)
            for y in 0..<n {
                for x in 0..<n where m[y][x] {
                    let dx = Double(x - n / 2), dy = Double(y - n / 2)
                    let d = sqrt(dx * dx + dy * dy) / (Double(n) * 0.72)
                    let p = clamp01((draw - d * 0.7) / 0.3)
                    guard p > 0 else { continue }
                    let s = cell * p
                    let r = CGRect(x: CGFloat(x) * cell + (cell - s) / 2, y: CGFloat(y) * cell + (cell - s) / 2, width: s, height: s)
                    ctx.fill(Path(r.insetBy(dx: -0.3, dy: -0.3)), with: .color(Color(white: 0.06)))
                }
            }
        }
    }
}
