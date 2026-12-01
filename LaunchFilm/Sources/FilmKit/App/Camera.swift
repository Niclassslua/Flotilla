import SwiftUI

/// Puts stage point `center` at the middle of the frame, magnified by `zoom`.
struct Camera {
    var zoom: CGFloat = 1
    var center = CGPoint(x: Film.width / 2, y: Film.height / 2)


    func apply(_ p: CGPoint) -> CGPoint {
        CGPoint(x: Film.width / 2 + (p.x - center.x) * zoom, y: Film.height / 2 + (p.y - center.y) * zoom)
    }

    static func mix(_ a: Camera, _ b: Camera, _ t: Double) -> Camera {
        Camera(
            zoom: exp(lerp(log(a.zoom), log(b.zoom), t)),
            center: CGPoint(x: lerp(a.center.x, b.center.x, t), y: lerp(a.center.y, b.center.y, t))
        )
    }
}

extension View {
    func camera(_ c: Camera) -> some View {
        offset(x: Film.width / 2 - c.center.x, y: Film.height / 2 - c.center.y)
            .scaleEffect(c.zoom)
            .frame(width: Film.width, height: Film.height)
    }

    /// Tilts the whole frame back like a tabletop (`tilt` in degrees about x), with a little yaw.
    func tabletop(_ tilt: Double, yaw: Double = 0, perspective: CGFloat = 0.55) -> some View {
        rotation3DEffect(.degrees(tilt), axis: (x: 1, y: 0, z: 0), perspective: perspective)
            .rotation3DEffect(.degrees(yaw), axis: (x: 0, y: 0, z: 1), perspective: 0)
    }
}

/// Expanding rings from a point: the sonar ping.
struct Ping: View {
    let t: Double
    let at: Double
    let center: CGPoint
    var reach: CGFloat = 520
    var color: Color = FC.originalAccent
    var canvas = CGSize(width: Film.width, height: Film.height)

    var body: some View {
        ZStack {
            ForEach(0..<3, id: \.self) { k in
                let start = at + Double(k) * 9
                let p = ramp(t, start, start + 70, E.outCubic)
                if t >= start && p < 1 {
                    Circle()
                        .strokeBorder(color.opacity((1 - p) * (0.7 - Double(k) * 0.2)), lineWidth: 2.5 * (1 - p) + 0.5)
                        .frame(width: 2 * reach * p, height: 2 * reach * p)
                        .position(center)
                }
            }
        }
        .frame(width: canvas.width, height: canvas.height)
        .allowsHitTesting(false)
    }
}
