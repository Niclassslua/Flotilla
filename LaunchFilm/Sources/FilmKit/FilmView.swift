import DesignSystem
import SwiftUI

/// The whole film as a pure function of time (in frames; fractional for motion-blur samples).
public struct FilmView: View {
    public let t: Double
    public var variant: Variant

    public init(t: Double, variant: Variant = .formation) {
        self.t = t
        self.variant = variant
    }

    public var body: some View {
        ZStack {
            FC.canvas
            switch variant {
            case .formation: formation
            case .terminal: TerminalFilm(t: t)
            case .onetake: OneTakeFilm(t: t)
            case .split: SplitFilm(t: t)
            case .armada: ArmadaFilm(t: t)
            case .pulse: PulseFilm(t: t)
            case .hardcut: HardcutFilm(t: t)
            case .vertical: VerticalFilm(t: t)
            }
        }
        .frame(width: variant.size.width, height: variant.size.height)
        .clipped()
        .environment(\.colorScheme, .dark)
    }

    /// The main cut. Where an act is listed in `Act.dissolve`, the one before it keeps playing on
    /// top for those first frames and dissolves away, so no cut ever passes through an empty frame.
    @ViewBuilder
    private var formation: some View {
        let act = Act.at(t)
        ZStack {
            scene(act)
            if let prev = act.previous, let d = act.dissolve, t < act.range.lowerBound + d {
                let p = ramp(t, act.range.lowerBound, act.range.lowerBound + d, E.inOutCubic)
                scene(prev).opacity(1 - p)
            }
        }
    }

    @ViewBuilder
    private func scene(_ act: Act) -> some View {
        switch act {
            case .scatter: ScatterAct(t: t)
            case .mark: MarkAct(t: t)
            case .launch: LaunchAct(t: t)
            case .fleet: FleetAct(t: t)
            case .features: FeaturesAct(t: t)
            case .tour: TourAct(t: t)
            case .companion: CompanionAct(t: t)
            case .end: EndAct(t: t)
        }
    }
}

#Preview("Scrub", traits: .fixedLayout(width: 960, height: 600)) {
    @Previewable @State var t = 420.0
    VStack(spacing: 0) {
        FilmView(t: t).scaleEffect(0.5).frame(width: 960, height: 540)
        HStack {
            Slider(value: $t, in: 0...Double(Film.total - 1), step: 1)
            Text("\(Int(t))  \(Act.at(t).rawValue)").monospacedDigit().frame(width: 140)
        }
        .padding(.horizontal)
    }
}
