import DesignSystem
import SwiftUI

/// 0:17 — The shutter opens on a tabletop: the Grid seen from high and at an angle. Six sessions
/// drop onto it on the beat, their terminals waking as they land. The camera straightens onto
/// the window, and one of them is already asking for something.
struct FleetAct: View {
    let t: Double

    /// The resting shot: the window a little small, leaving room for a caption under it.
    static let rest = Camera(zoom: 0.84, center: CGPoint(x: 960, y: 628))

    /// When session `i` starts working: a moment after its tile lands, never in step with its
    /// neighbours.
    static func wake(_ i: Int) -> Double { Cue.landings[i] + [10, 34, 22, 52, 16, 42][i] }

    static func tiles(_ t: Double) -> [TileState] {
        Fleet.sessions.indices.map { i in
            let at = Cue.landings[i]
            // Each agent picks up a moment after its tile lands, never in step with its neighbours.
            var s = TileState(chars: Fleet.sessions[i].chars(t, from: wake(i)), appear: t >= at - 12 ? 1 : 0)
            s.lift = 1 - ramp(t, at - 12, at, E.inCubic)
            s.diff = [(42, 8), (64, 17), (12, 3), (23, 5), nil, (9, 2)][i]
            if i == 4 && t >= b(9, 3) { s.status = .permission }
            return s
        }
    }

    var body: some View {
        let open = 1 - ramp(t, Act.fleet.range.lowerBound, Act.fleet.range.lowerBound + 12, E.outCubic)
        let straighten = ramp(t, Cue.straighten, Cue.straighten + 50, E.inOutCubic)
        let tilt = 52 * (1 - straighten)
        let push = ramp(t, Act.fleet.range.upperBound - 30, Act.fleet.range.upperBound, E.inCubic)
        let cam = Camera.mix(Camera.mix(Camera(zoom: 1.08, center: CGPoint(x: 1080, y: 500)), Self.rest, straighten), Self.matchCut, push)
        let tiles = Self.tiles(t)
        let statuses = tiles.map(\.status)

        ZStack {
            FC.canvas
            AppStage(t: t, detail: .grid(tiles.enumerated().map { i, s in var s = s; s.dim = i == 4 ? 0 : push; return s }), statuses: statuses) {
                landingFlashes
            }
            .camera(cam)
            .tabletop(tilt, yaw: -16 * (1 - straighten), perspective: 0.5)

            LinearGradient(colors: [.clear, .black.opacity(0.7)], startPoint: .init(x: 0.5, y: 0.7), endPoint: .bottom)
                .opacity(straighten * (1 - push))
            Headline(text: "Six agents. One window.", t: t, at: Cue.fleetCaption, until: Act.fleet.range.upperBound - 2, size: 64)
                .position(x: 960, y: 1000)
            Shutter(close: open)
        }
        .frame(width: Film.width, height: Film.height)
    }

    /// The last frames push into the auth session's tile until it sits exactly where the first
    /// feature panel draws it, so the cut to "See who needs you" is invisible.
    static var matchCut: Camera {
        let tile = AppLayout.toStage(AppLayout.tile(4))
        let zoom: CGFloat = 1100 / tile.width
        let target = CGPoint(x: FeaturesAct.viewport.minX + 30 + 550, y: 60 + tile.height * zoom / 2)
        return Camera(zoom: zoom, center: CGPoint(x: tile.midX - (target.x - 960) / zoom, y: tile.midY - (target.y - 540) / zoom))
    }

    /// Each tile lands with a flash of its border, drawn in window points.
    private var landingFlashes: some View {
        ZStack(alignment: .topLeading) {
            ForEach(Fleet.sessions.indices, id: \.self) { i in
                let r = AppLayout.tile(i)
                let flash = 1 - ramp(t, Cue.landings[i], Cue.landings[i] + 18, E.outCubic)
                if t >= Cue.landings[i] && flash > 0 {
                    RoundedRectangle(cornerRadius: 8, style: .continuous)
                        .strokeBorder(FC.originalAccent.opacity(flash), lineWidth: 2)
                        .frame(width: r.width, height: r.height)
                        .offset(x: r.minX, y: r.minY)
                }
            }
        }
    }
}

