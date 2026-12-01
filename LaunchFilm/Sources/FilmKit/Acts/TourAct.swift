import DesignSystem
import SwiftUI

/// 0:58 — The whole window, one screen at a time. The review panel pulls back into the app, which
/// is on Home. ⌘K, "graph", ↩: the project's commit graph, every commit carrying the agent that
/// made it. ⌘, opens Settings on iPhone Companion; "Pair iPhone…" drops the pairing sheet, the
/// code draws itself in, the sheet turns into "iPhone paired", and the camera follows its iPhone
/// glyph into the real one.
struct TourAct: View {
    let t: Double

    static let statuses: [Status] = [.ready, .working, .ready, .working, .permission, .working]
    /// The settings window's frame on the stage.
    static let settingsScale: CGFloat = 1.22
    static let settingsCenter = CGPoint(x: 960, y: 530)

    /// A point in the settings window, on the stage.
    static func onStage(_ p: CGPoint) -> CGPoint {
        let s = CompanionSettingsWindow.size
        let origin = CGPoint(x: settingsCenter.x - s.width * settingsScale / 2, y: settingsCenter.y - s.height * settingsScale / 2)
        return CGPoint(x: origin.x + p.x * settingsScale, y: origin.y + p.y * settingsScale)
    }

    /// The camera's path: keyframes eased one to the next.
    static var keys: [(Double, Camera)] {
        let detail = AppLayout.toStage(TourLayout.detail)
        let palette = AppLayout.toStage(CGPoint(x: AppLayout.size.width / 2, y: 330))
        let graph = AppLayout.toStage(CGPoint(x: TourLayout.detail.minX + 300, y: TourLayout.detail.minY + 300))
        return [
            (Cue.tourHome, Camera(zoom: 1.3, center: CGPoint(x: detail.midX, y: detail.midY))),
            (Cue.tourHome + 60, Camera(zoom: 0.88, center: CGPoint(x: 960, y: 610))),
            (Cue.paletteKey, Camera(zoom: 0.94, center: CGPoint(x: 990, y: 600))),
            (Cue.paletteOpen + 30, Camera(zoom: 1.28, center: palette)),
            (Cue.paletteEnter, Camera(zoom: 1.3, center: CGPoint(x: palette.x, y: palette.y + 10))),
            (Cue.tourGraph + 30, Camera(zoom: 0.95, center: CGPoint(x: 990, y: 600))),
            (Cue.graphCommits[8], Camera(zoom: 1.32, center: graph)),
            (Cue.settingsKey - 10, Camera(zoom: 1.2, center: CGPoint(x: graph.x + 260, y: graph.y))),
            (Cue.tourSettings + 40, Camera(zoom: 1.0, center: CGPoint(x: 960, y: 560))),
            (Cue.pairClick, Camera(zoom: 1.05, center: CGPoint(x: 940, y: 540))),
            (Cue.qrDraw + 24, Camera(zoom: 1.32, center: onStage(CompanionSettingsWindow.qrCenter))),
            (Cue.paired + 12, Camera(zoom: 1.4, center: onStage(CGPoint(x: CompanionSettingsWindow.qrCenter.x, y: 190)))),
            (Cue.qrPush, Camera(zoom: 1.5, center: onStage(CGPoint(x: CompanionSettingsWindow.receiptPhone.x + 60, y: CompanionSettingsWindow.receiptPhone.y)))),
            (Act.tour.range.upperBound + 4, Camera(zoom: 11, center: onStage(CompanionSettingsWindow.receiptPhone))),
        ]
    }

    static func camera(_ t: Double) -> Camera {
        let k = keys
        guard t > k[0].0 else { return k[0].1 }
        for j in 1..<k.count where t < k[j].0 {
            let ease: Ease = j == k.count - 1 ? E.inExpo : E.inOutCubic
            return Camera.mix(k[j - 1].1, k[j].1, ramp(t, k[j - 1].0, k[j].0, ease))
        }
        return k[k.count - 1].1
    }

    var body: some View {
        let toGraph = ramp(t, Cue.tourGraph - 2, Cue.tourGraph + 12, E.inCubic)
        let settingsIn = ramp(t, Cue.tourSettings, Cue.tourSettings + 24, E.outQuint)
        let intoPhone = ramp(t, Cue.qrPush, Act.tour.range.upperBound, E.inCubic)

        ZStack(alignment: .topLeading) {
            FC.canvas
            ZStack(alignment: .topLeading) {
                AppStage(t: t, detail: .empty, statuses: Self.statuses, groupBar: false, homeSelected: t < Cue.tourGraph) {
                    ZStack(alignment: .topLeading) {
                        if toGraph < 1 {
                            HomeScreen(t: t)
                                .offset(x: -40 * toGraph)
                                .opacity(1 - toGraph)
                                .offset(x: TourLayout.detail.minX, y: TourLayout.detail.minY)
                        }
                        if t >= Cue.tourGraph - 2 {
                            GraphScreen(t: t)
                                .offset(x: TourLayout.detail.minX, y: TourLayout.detail.minY)
                        }
                        PaletteOverlay(t: t)
                    }
                }
                if settingsIn > 0 {
                    Color.black.opacity(0.4 * settingsIn)
                    CompanionSettingsWindow(t: t)
                        .scaleEffect(Self.settingsScale * (0.95 + 0.05 * settingsIn))
                        .frame(width: CompanionSettingsWindow.size.width, height: CompanionSettingsWindow.size.height)
                        .shadow(color: .black.opacity(0.6), radius: 50, y: 26)
                        .opacity(settingsIn)
                        .position(x: Self.settingsCenter.x, y: Self.settingsCenter.y + 60 * (1 - settingsIn))
                }
            }
            .frame(width: Film.width, height: Film.height, alignment: .topLeading)
            .camera(Self.camera(t))

            LinearGradient(colors: [.clear, .black.opacity(0.7)], startPoint: .init(x: 0.5, y: 0.72), endPoint: .bottom)
                .opacity(1 - intoPhone)
            caption("Every project, every loose end.", at: Cue.tourHome + 14, until: Cue.paletteKey)
            caption("Anything, one keystroke away.", at: Cue.paletteOpen + 4, until: Cue.tourGraph - 2)
            caption("Every commit, and the agent behind it.", at: Cue.tourGraph + 10, until: Cue.settingsKey)
            caption("Pair your iPhone in one scan.", at: Cue.tourSettings + 12, until: Cue.qrPush)

            keys(["⌘", "K"], at: Cue.paletteKey)
            keys(["⌘", ","], at: Cue.settingsKey)
        }
        .frame(width: Film.width, height: Film.height, alignment: .topLeading)
    }

    private func caption(_ text: String, at: Double, until: Double) -> some View {
        Headline(text: text, t: t, at: at, until: until, size: 56)
            .position(x: 960, y: 1004)
            .opacity(t < at - 1 || t > until + 1 ? 0 : 1)
    }

    /// Keycaps in the corner, pressed on the cue.
    @ViewBuilder
    private func keys(_ labels: [String], at: Double) -> some View {
        let show = ramp(t, at - 16, at - 4, E.outBack) * (1 - ramp(t, at + 26, at + 40))
        if show > 0.001 {
            let pressed = ramp(t, at, at + 3) * (1 - ramp(t, at + 8, at + 14))
            HStack(spacing: 10) {
                ForEach(labels, id: \.self) { Keycap(label: $0, pressed: pressed, size: 70) }
            }
            .scaleEffect(0.7 + 0.3 * show)
            .opacity(min(1, show))
            .position(x: 1700, y: 900)
        }
    }
}
