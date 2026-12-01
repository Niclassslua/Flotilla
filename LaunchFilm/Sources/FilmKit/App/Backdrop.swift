import DesignSystem
import SwiftUI

/// The desktop behind the window: a plain, gentle vertical gradient from graphite to the canvas.
/// Liquid Glass surfaces sit over it, so the window reads as dark glass.
struct Backdrop: View {
    let t: Double
    /// Seen through glass: a touch lighter.
    var glass = false
    var intensity: Double = 1
    var size = CGSize(width: Film.width, height: Film.height)

    var body: some View {
        let top = (glass ? 0.095 : 0.08) * intensity
        LinearGradient(
            colors: [Color(white: top), FC.canvas],
            startPoint: .top, endPoint: .bottom
        )
        .frame(width: size.width, height: size.height)
    }
}

/// A Liquid Glass surface emulation: the backdrop seen softly through the pane, tinted with the
/// app's real `FlotillaGlassTint` opacity over `canvas`, with a specular rim on the top edge.
struct GlassFill<S: InsettableShape>: View {
    let shape: S
    var tint: CGFloat = FlotillaGlassTint.elevated
    var rim: Double = 1

    var body: some View {
        shape.fill(FC.canvas.opacity(tint))
            .overlay {
                shape.strokeBorder(
                    LinearGradient(colors: [Color.white.opacity(0.22 * rim), Color.white.opacity(0.04 * rim), Color.white.opacity(0.1 * rim)],
                                   startPoint: .top, endPoint: .bottom),
                    lineWidth: 1
                )
            }
    }
}

extension View {
    /// A glass panel background (tint only — the soft backdrop is laid once under the whole window).
    func glassPanel(cornerRadius: CGFloat, tint: CGFloat = FlotillaGlassTint.elevated, rim: Double = 1) -> some View {
        background(GlassFill(shape: RoundedRectangle(cornerRadius: cornerRadius, style: .continuous), tint: tint, rim: rim))
    }
}
