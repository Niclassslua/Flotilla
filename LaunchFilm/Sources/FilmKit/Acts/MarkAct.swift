import DesignSystem
import SwiftUI

/// 0:07 — The dot's shockwave blooms the desktop's light into the frame. "flotilla" slides out
/// from behind the dot and the sail rises beside it. Then the whole lockup drops into its slot
/// in the app's global bar as the glass window arrives around it.
struct MarkAct: View {
    let t: Double

    static let size: CGFloat = 190
    static let center = CGPoint(x: 960, y: 480)
    static let finalDot = Lockup.full(centeredOn: center.x, center.y, size: size)
    /// Where act 1 leaves the dot: the lockup's optical center.
    static let startDot = CGPoint(x: center.x, y: finalDot.y)

    var body: some View {
        let reveal = ramp(t, Cue.reveal - 20, Cue.reveal + 30, E.outExpo)
        let hull = ramp(t, Cue.hull + 10, Cue.hull + 26, E.inOutCubic)
        let sail = ramp(t, Cue.sail + 12, Cue.sail + 32, E.outBack)
        let dolly = 1 + 0.05 * ramp(t, Cue.drop1, Cue.toApp, E.linear)
        let fly = ramp(t, Cue.toApp, Act.mark.range.upperBound, E.inOutQuint)
        let appIn = ramp(t, Cue.toApp + 10, Act.mark.range.upperBound, E.outCubic)
        let bloom = ramp(t, Cue.drop1, Cue.drop1 + 50, E.outCubic)

        let lock = CGPoint(x: lerp(Self.startDot.x, Self.finalDot.x, reveal), y: Self.finalDot.y)
        let dollied = CGPoint(x: 960 + (lock.x - 960) * dolly, y: 540 + (lock.y - 540) * dolly)
        let windowZoom = lerp(1.06, 1, appIn)
        let target = zoomed(AppLayout.toStage(AppLayout.wordmarkDot), windowZoom)
        let dot = lerp(dollied, target, fly)
        let size = exp(lerp(log(Self.size * dolly), log(AppLayout.wordmarkSize * AppLayout.scale * windowZoom), fly))

        ZStack {
            FC.canvas
            // The shockwave: the desktop's light blooms out of the dot.
            Backdrop(t: t, intensity: 0.9)
                .mask(Circle().frame(width: 2 * 2300 * bloom, height: 2 * 2300 * bloom).position(Self.startDot))
            AppStage(t: t, detail: .empty, showMark: false)
                .scaleEffect(windowZoom)
                .opacity(appIn)
            Ping(t: t, at: Cue.drop1, center: Self.startDot, reach: 900)
            BrandLockup(dot: dot, size: size, reveal: reveal, hull: hull, sail: sail)
            Headline(text: "The command center for your coding agents.", t: t, at: Cue.descriptor, until: Cue.toApp + 6,
                     size: 38, weight: .medium, color: FC.textSecondary)
                .scaleEffect(dolly)
                .position(x: 960, y: 690)
        }
        .frame(width: Film.width, height: Film.height)
    }

    private func zoomed(_ p: CGPoint, _ z: CGFloat) -> CGPoint {
        CGPoint(x: 960 + (p.x - 960) * z, y: 540 + (p.y - 540) * z)
    }
}
