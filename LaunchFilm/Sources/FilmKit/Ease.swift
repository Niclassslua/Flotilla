import Foundation

public typealias Ease = @Sendable (Double) -> Double

public enum E {
    public static let linear: Ease = { $0 }
    public static let outCubic: Ease = { 1 - pow(1 - $0, 3) }
    public static let inCubic: Ease = { $0 * $0 * $0 }
    public static let inOutCubic: Ease = { t in t < 0.5 ? 4 * t * t * t : 1 - pow(-2 * t + 2, 3) / 2 }
    public static let outQuint: Ease = { 1 - pow(1 - $0, 5) }
    public static let outExpo: Ease = { $0 >= 1 ? 1 : 1 - pow(2, -10 * $0) }
    public static let inExpo: Ease = { $0 <= 0 ? 0 : pow(2, 10 * $0 - 10) }
    public static let inOutExpo: Ease = { t in
        t <= 0 ? 0 : t >= 1 ? 1 : t < 0.5 ? pow(2, 20 * t - 10) / 2 : (2 - pow(2, -20 * t + 10)) / 2
    }
    public static let inOutQuint: Ease = { t in t < 0.5 ? 16 * pow(t, 5) : 1 - pow(-2 * t + 2, 5) / 2 }
    public static let outBack: Ease = { t in
        let c1 = 1.70158, c3 = c1 + 1
        return 1 + c3 * pow(t - 1, 3) + c1 * pow(t - 1, 2)
    }
}

public func clamp01(_ x: Double) -> Double { min(1, max(0, x)) }
public func lerp(_ a: Double, _ b: Double, _ t: Double) -> Double { a + (b - a) * t }
public func lerp(_ a: CGPoint, _ b: CGPoint, _ t: Double) -> CGPoint { CGPoint(x: lerp(a.x, b.x, t), y: lerp(a.y, b.y, t)) }

/// 0 → 1 as `t` moves from `a` to `b`, eased and clamped.
public func ramp(_ t: Double, _ a: Double, _ b: Double, _ ease: Ease = E.outCubic) -> Double {
    ease(clamp01((t - a) / (b - a)))
}

/// Rises over `inDur` from `a`, holds, falls over `outDur` ending at `b`.
public func hold(_ t: Double, _ a: Double, _ b: Double, in inDur: Double = 12, out outDur: Double = 12) -> Double {
    min(ramp(t, a, a + inDur), 1 - ramp(t, b - outDur, b, E.inCubic))
}

/// Spring-ish pop: 0 before `at`, overshoots slightly, settles at 1.
public func pop(_ t: Double, _ at: Double, dur: Double = 18) -> Double {
    guard t >= at else { return 0 }
    return E.outBack(clamp01((t - at) / dur))
}

/// Deterministic pseudo-random in [0, 1).
public func rand(_ seed: Double) -> Double {
    let x = sin(seed * 12.9898 + 78.233) * 43758.5453
    return x - floor(x)
}
