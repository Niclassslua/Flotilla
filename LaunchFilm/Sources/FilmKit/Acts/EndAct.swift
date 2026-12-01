import AppKit
import DesignSystem
import SwiftUI

/// 1:29 — Pull back: our window is one of a whole wall of Flotillas, tilted like a tabletop, and a
/// wave runs through them on the beat. The wall folds away to its one orange dot, which hops in
/// as the period of "Your agents, in formation" and then carries on into the lockup.
struct EndAct: View {
    let t: Double

    static let cols = 9, rows = 7
    static let cell = CGSize(width: 400, height: 232)
    static let tagSize: CGFloat = 92
    static let tagline = "Your agents, in formation"
    static let tagCenter = CGPoint(x: 940, y: 500)

    /// Where the tagline's period sits: just past the end of its last word, on the baseline.
    static var tagDot: CGPoint {
        let w = headlineWidth(tagline, size: tagSize)
        let font = NSFont.systemFont(ofSize: tagSize, weight: .bold)
        let baseline = tagCenter.y - (font.ascender - font.descender) / 2 + font.ascender
        let r = Lockup.radius(size: tagSize * 1.1)
        return CGPoint(x: tagCenter.x + w / 2 + 0.05 * tagSize + r, y: baseline - r - 1)
    }

    var body: some View {
        let pull = ramp(t, Cue.pullBack, Cue.pullBack + 90, E.inOutCubic)
        let fold = ramp(t, Cue.gather - 30, Cue.gather + 4, E.inCubic)
        let lockDot = Lockup.full(centeredOn: 960, 470, size: MarkAct.size)
        let hop = ramp(t, Cue.tagline + 18, Cue.tagline + 42, E.inOutCubic)
        let toLock = ramp(t, Cue.lockup, Cue.lockup + 30, E.inOutQuint)
        let reveal = ramp(t, Cue.lockup + 8, Cue.lockup + 44, E.outExpo)
        let bump = 1 + 0.2 * sin(.pi * ramp(t, Cue.finalPing, Cue.finalPing + 14, E.linear))
        let fadeOut = ramp(t, Double(Film.total) - 30, Double(Film.total), E.inCubic)

        let center = CGPoint(x: 960, y: 540)
        let arc = -140 * sin(.pi * hop)
        let tagDot = Self.tagDot
        let hopped = CGPoint(x: lerp(center.x, tagDot.x, hop), y: lerp(center.y, tagDot.y, hop) + arc)
        let dot = lerp(hopped, lockDot, toLock)
        let dotSize = lerp(Self.tagSize * 1.1, MarkAct.size, toLock)

        ZStack {
            Backdrop(t: t, intensity: 0.7 * (1 - fold) + 0.35)
            if fold < 1 {
                wall(fold: fold)
                    .scaleEffect(exp(lerp(log(4.0), log(0.92), pull)))
                    .tabletop(48 * pull, yaw: -22 * pull, perspective: 0.5)
            }
            Headline(text: Self.tagline, t: t, at: Cue.tagline, until: Cue.lockup + 10, size: Self.tagSize, weight: .bold, stagger: 3)
                .position(Self.tagCenter)
            Ping(t: t, at: Cue.drop3, center: center, reach: 800)
            Ping(t: t, at: Cue.finalPing, center: lockDot, reach: 520)
            if t >= Cue.gather - 6 {
                BrandLockup(dot: dot, size: dotSize, reveal: reveal,
                            hull: ramp(t, Cue.lockup + 22, Cue.lockup + 38, E.inOutCubic),
                            sail: ramp(t, Cue.lockup + 30, Cue.lockup + 50, E.outBack),
                            dotScale: bump)
            }
            Text(REPO_URL)
                .font(.system(size: 22, weight: .medium, design: .monospaced))
                .foregroundStyle(FC.textTertiary)
                .opacity(ramp(t, Cue.url, Cue.url + 20))
                .position(x: 960, y: 700)
        }
        .frame(width: Film.width, height: Film.height)
        .opacity(1 - fadeOut)
    }

    /// The wall of windows, centered on ours. Folding shrinks each to nothing, outermost first.
    private func wall(fold: Double) -> some View {
        ZStack {
            ForEach(0..<(Self.cols * Self.rows), id: \.self) { k in
                let c = k % Self.cols - Self.cols / 2, r = k / Self.cols - Self.rows / 2
                let d = sqrt(Double(c * c + r * r))
                let wave = max(0, sin(.pi * clamp01((t - Cue.wave - d * 5) / 22)))
                let shrink = clamp01(fold * 1.6 - (1 - d / 6) * 0.6)
                MiniWindow(variant: (k * 7) % 4, seed: Double(k), isOurs: c == 0 && r == 0, t: t)
                    .frame(width: Self.cell.width - 24, height: Self.cell.height - 24)
                    .scaleEffect((1 + 0.08 * wave) * (1 - shrink))
                    .brightness(0.12 * wave)
                    .offset(x: CGFloat(c) * Self.cell.width, y: CGFloat(r) * Self.cell.height - 26 * wave)
            }
        }
        .frame(width: Film.width, height: Film.height)
    }
}

/// A Flotilla window at thumbnail scale, drawn cheaply: glass, navigator, and one of four presentations.
struct MiniWindow: View {
    let variant: Int
    let seed: Double
    let isOurs: Bool
    let t: Double

    static let colors: [Color] = [FC.statusWorking, FC.statusWorking, FC.statusReady, FC.statusWaitingForInput, FC.statusWorking]

    var body: some View {
        ZStack(alignment: .topLeading) {
            RoundedRectangle(cornerRadius: 12, style: .continuous).fill(FC.canvas.opacity(0.55))
            Rectangle().fill(FC.canvas.opacity(0.3)).frame(width: 70)
            VStack(alignment: .leading, spacing: 7) {
                HStack(spacing: 3) { ForEach(0..<3, id: \.self) { _ in Circle().fill(Color.white.opacity(0.25)).frame(width: 5, height: 5) } }
                ForEach(0..<5, id: \.self) { i in
                    HStack(spacing: 4) {
                        Circle().fill(color(i)).frame(width: 5, height: 5)
                        Capsule().fill(Color.white.opacity(0.18)).frame(width: 30 + 14 * rand(seed + Double(i)), height: 4)
                    }
                }
            }
            .padding(8)
            HStack(spacing: 3) {
                Image(systemName: "sailboat.fill").font(.system(size: 7)).foregroundStyle(FC.originalAccent)
                Capsule().fill(Color.white.opacity(0.5)).frame(width: 22, height: 4)
                Circle().fill(FC.originalAccent).frame(width: 3.5, height: 3.5)
            }
            .offset(x: 80, y: 8)
            content.offset(x: 78, y: 24)
        }
        .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 12, style: .continuous).strokeBorder(isOurs ? FC.originalAccent.opacity(0.8) : Color.white.opacity(0.16), lineWidth: isOurs ? 1.5 : 0.75))
    }

    private func color(_ i: Int) -> Color { Self.colors[Int(rand(seed * 3 + Double(i)) * 5) % 5] }

    @ViewBuilder
    private var content: some View {
        let w: CGFloat = 268, h: CGFloat = 176
        switch variant {
        case 1: // Board
            HStack(alignment: .top, spacing: 6) {
                ForEach(0..<3, id: \.self) { c in
                    VStack(spacing: 5) {
                        ForEach(0..<(3 - c), id: \.self) { i in
                            RoundedRectangle(cornerRadius: 4).fill(color(c * 3 + i).opacity(0.18))
                                .overlay(RoundedRectangle(cornerRadius: 4).strokeBorder(color(c * 3 + i).opacity(0.5), lineWidth: 0.5))
                                .frame(height: 38)
                        }
                    }
                }
            }
            .frame(width: w, height: h, alignment: .top)
        case 2: // Focus
            VStack(alignment: .leading, spacing: 5) {
                ForEach(0..<9, id: \.self) { i in
                    Capsule().fill(i % 4 == 0 ? FC.statusWorking.opacity(0.5) : Color.white.opacity(0.16)).frame(width: 60 + 180 * rand(seed + Double(i) * 1.7), height: 4)
                }
            }
            .padding(10)
            .frame(width: w, height: h, alignment: .topLeading)
            .background(RoundedRectangle(cornerRadius: 6).fill(FC.canvas.opacity(0.4)))
        default: // Grid
            VStack(spacing: 5) {
                ForEach(0..<2, id: \.self) { r in
                    HStack(spacing: 5) {
                        ForEach(0..<3, id: \.self) { c in
                            let col = color(r * 3 + c)
                            VStack(alignment: .leading, spacing: 4) {
                                Circle().fill(col).frame(width: 4, height: 4)
                                ForEach(0..<4, id: \.self) { i in
                                    Capsule().fill(Color.white.opacity(0.14)).frame(width: 20 + 40 * rand(seed + Double(r * 9 + c * 3 + i)), height: 3)
                                }
                            }
                            .padding(5)
                            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
                            .background(RoundedRectangle(cornerRadius: 4).fill(FC.canvas.opacity(0.45)))
                            .overlay(RoundedRectangle(cornerRadius: 4).strokeBorder(col == FC.statusWaitingForInput ? col.opacity(0.8) : Color.white.opacity(0.1), lineWidth: 0.5))
                        }
                    }
                }
            }
            .frame(width: w, height: h)
        }
    }
}

/// Width `Headline` gives `text` at `size` (bold, its tracking and word spacing).
func headlineWidth(_ text: String, size: CGFloat, weight: NSFont.Weight = .bold) -> CGFloat {
    let font = NSFont.systemFont(ofSize: size, weight: weight)
    let words = text.split(separator: " ").map(String.init)
    let widths = words.map {
        NSAttributedString(string: $0, attributes: [.font: font, .kern: -size * 0.028]).size().width
    }
    return widths.reduce(0, +) + size * 0.24 * CGFloat(words.count - 1)
}

let REPO_URL = "github.com/Niclassslua/Flotilla"
