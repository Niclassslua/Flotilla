import AppKit
import CoreText
import DesignSystem
import SwiftUI

/// "flotilla." as outlines from SF Pro Rounded Heavy, laid out exactly like `FlotillaWordmark`
/// (tracking −1 at 18pt), at a reference size of 100pt with the baseline origin at (0, 0), y down.
struct WordmarkGeometry: Sendable {
    let letters: Path
    let dotCenter: CGPoint
    let dotRadius: CGFloat

    static let shared = make()

    private static func make() -> WordmarkGeometry {
        let base = NSFont.systemFont(ofSize: 100, weight: .heavy)
        let font = NSFont(descriptor: base.fontDescriptor.withDesign(.rounded) ?? base.fontDescriptor, size: 100) ?? base
        let text = NSAttributedString(string: "flotilla.", attributes: [.font: font, .kern: -100.0 / 18.0])
        let line = CTLineCreateWithAttributedString(text)
        let path = CGMutablePath()
        var dot = CGRect.zero
        for run in CTLineGetGlyphRuns(line) as! [CTRun] {
            let n = CTRunGetGlyphCount(run)
            var glyphs = [CGGlyph](repeating: 0, count: n)
            var positions = [CGPoint](repeating: .zero, count: n)
            var indices = [CFIndex](repeating: 0, count: n)
            CTRunGetGlyphs(run, CFRange(), &glyphs)
            CTRunGetPositions(run, CFRange(), &positions)
            CTRunGetStringIndices(run, CFRange(), &indices)
            let attrs = CTRunGetAttributes(run) as NSDictionary
            let runFont = attrs[kCTFontAttributeName] as! CTFont
            for i in 0..<n {
                if indices[i] == 8 {
                    var g = glyphs[i]
                    var rect = CGRect.zero
                    CTFontGetBoundingRectsForGlyphs(runFont, .horizontal, &g, &rect, 1)
                    dot = rect.offsetBy(dx: positions[i].x, dy: positions[i].y)
                } else if let glyph = CTFontCreatePathForGlyph(runFont, glyphs[i], nil) {
                    path.addPath(glyph, transform: CGAffineTransform(translationX: positions[i].x, y: positions[i].y))
                }
            }
        }
        return WordmarkGeometry(
            letters: Path(path).applying(CGAffineTransform(scaleX: 1, y: -1)),
            dotCenter: CGPoint(x: dot.midX, y: -dot.midY),
            dotRadius: min(dot.width, dot.height) / 2
        )
    }
}

public enum Lockup {
    /// Period center when the lockup, letters revealed by `reveal`, is optically centered on (x, y).
    public static func dot(centeredOn x: CGFloat, _ y: CGFloat, size: CGFloat, reveal: CGFloat = 1) -> CGPoint {
        let g = WordmarkGeometry.shared, k = size / 100
        let d = g.dotCenter.x * k, r = g.dotRadius * k
        return CGPoint(x: x + reveal * (d - r) / 2, y: y + 0.3 * size + g.dotCenter.y * k)
    }

    /// Period center when the lockup's left edge is at `left` and it is optically centered on `y`.
    public static func dot(left: CGFloat, _ y: CGFloat, size: CGFloat) -> CGPoint {
        let g = WordmarkGeometry.shared, k = size / 100
        return CGPoint(x: left + g.dotCenter.x * k, y: y + 0.3 * size + g.dotCenter.y * k)
    }

    public static func radius(size: CGFloat) -> CGFloat {
        WordmarkGeometry.shared.dotRadius * size / 100
    }
}

/// The wordmark anchored on its period. Letters slide out from behind the dot as `reveal` goes 0 → 1.
/// Fills its container; `dot` is in the container's coordinates.
public struct Wordmark: View {
    var dot: CGPoint
    var size: CGFloat
    var reveal: CGFloat = 1
    var dotScale: CGFloat = 1
    var letterOpacity: Double = 1
    var dotColor: Color = FlotillaColors.originalAccent

    public var body: some View {
        Canvas { ctx, _ in
            let g = WordmarkGeometry.shared, k = size / 100
            if reveal > 0.001, letterOpacity > 0.001 {
                let shift = (1 - reveal) * g.dotCenter.x * k
                let origin = CGPoint(x: dot.x - g.dotCenter.x * k + shift, y: dot.y - g.dotCenter.y * k)
                var c = ctx
                c.clip(to: Path(CGRect(x: -5000, y: -5000, width: dot.x + 5000, height: 10000)))
                c.opacity = letterOpacity
                c.fill(
                    g.letters.applying(CGAffineTransform(scaleX: k, y: k).concatenating(.init(translationX: origin.x, y: origin.y))),
                    with: .color(FlotillaColors.textPrimary)
                )
            }
            let r = g.dotRadius * k * dotScale
            ctx.fill(Path(ellipseIn: CGRect(x: dot.x - r, y: dot.y - r, width: 2 * r, height: 2 * r)), with: .color(dotColor))
        }
        .allowsHitTesting(false)
    }
}

/// The global bar's mark: `sailboat.fill` in the accent. `hull` wipes the hull in left to right,
/// `sail` raises the sails bottom-up, so the mark can assemble from the dot.
struct SailMark: View {
    var size: CGFloat
    var hull: Double = 1
    var sail: Double = 1
    var color: Color = FlotillaColors.originalAccent

    var body: some View {
        let glyph = Image(systemName: "sailboat.fill").font(.system(size: size, weight: .regular)).foregroundStyle(color)
        ZStack {
            glyph.mask(alignment: .bottomLeading) {
                GeometryReader { g in
                    Rectangle().frame(width: g.size.width * hull, height: g.size.height * 0.26)
                        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottomLeading)
                }
            }
            glyph.mask(alignment: .bottom) {
                GeometryReader { g in
                    Rectangle().frame(width: g.size.width, height: g.size.height * 0.74 * sail)
                        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottom)
                        .offset(y: -g.size.height * 0.26)
                }
            }
        }
        .fixedSize()
    }
}

extension Lockup {
    /// Letters' left edge for a wordmark whose period sits at `dot`.
    static func lettersLeft(dot: CGPoint, size: CGFloat) -> CGFloat {
        dot.x - WordmarkGeometry.shared.dotCenter.x * size / 100
    }

    /// Optical center line of a lockup whose period sits at `dot`.
    static func centerY(dot: CGPoint, size: CGFloat) -> CGFloat {
        dot.y - 0.3 * size - WordmarkGeometry.shared.dotCenter.y * size / 100
    }

    /// Period position for the full lockup (sail + "flotilla.") optically centered on (x, y).
    static func full(centeredOn x: CGFloat, _ y: CGFloat, size: CGFloat) -> CGPoint {
        let g = WordmarkGeometry.shared, k = size / 100
        let d = g.dotCenter.x * k, r = g.dotRadius * k
        let left = x - (d + r - 1.375 * size) / 2
        return CGPoint(x: left + d, y: y + 0.3 * size + g.dotCenter.y * k)
    }
}

/// The global bar's lockup at any size, anchored on its period: sail, then "flotilla.".
/// Matches the bar's spacing (sail centered 0.875 × size left of the letters, glyph at 0.94 × size).
struct BrandLockup: View {
    var dot: CGPoint
    var size: CGFloat
    var reveal: CGFloat = 1
    var hull: Double = 1
    var sail: Double = 1
    var dotScale: CGFloat = 1

    var body: some View {
        let left = Lockup.lettersLeft(dot: dot, size: size)
        ZStack(alignment: .topLeading) {
            Wordmark(dot: dot, size: size, reveal: reveal, dotScale: dotScale)
            if hull > 0.001 || sail > 0.001 {
                SailMark(size: 0.94 * size, hull: hull, sail: sail)
                    .position(x: left - 0.875 * size, y: Lockup.centerY(dot: dot, size: size))
            }
        }
    }
}
