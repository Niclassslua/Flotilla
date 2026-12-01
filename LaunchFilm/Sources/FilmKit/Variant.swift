import SwiftUI

/// The film and its alternate cuts. Each variant is its own film with its own length, cues and score.
public enum Variant: String, CaseIterable, Sendable {
    case formation, terminal, onetake, split, armada, pulse, hardcut, vertical

    public var total: Int {
        switch self {
        case .formation: Film.total
        case .terminal: TerminalFilm.total
        case .onetake: OneTakeFilm.total
        case .split: SplitFilm.total
        case .armada: ArmadaFilm.total
        case .pulse: PulseFilm.total
        case .hardcut: HardcutFilm.total
        case .vertical: VerticalFilm.total
        }
    }

    /// The frame, in points: 16:9 for every cut but the 9:16 one made for phones.
    public var size: CGSize {
        self == .vertical ? VerticalFilm.size : CGSize(width: Film.width, height: Film.height)
    }

    /// The tempo its cues and score are written in.
    public var bpm: Int {
        switch self {
        case .pulse: Pulse.bpm
        case .hardcut: HC.bpm
        case .vertical: Vert.bpm
        default: Film.bpm
        }
    }

    /// Sync points for the soundtrack, by name, in frames.
    public var cues: [String: [Double]] {
        switch self {
        case .formation: Cue.all
        case .terminal: TerminalFilm.cues
        case .onetake: OneTakeFilm.cues
        case .split: SplitFilm.cues
        case .armada: ArmadaFilm.cues
        case .pulse: PulseFilm.cues
        case .hardcut: HardcutFilm.cues
        case .vertical: VerticalFilm.cues
        }
    }

    /// Sections, as frame ranges, for the soundtrack's arrangement.
    public var acts: [String: [Double]] {
        switch self {
        case .formation: Dictionary(uniqueKeysWithValues: Act.allCases.map { ($0.rawValue, [$0.range.lowerBound, $0.range.upperBound]) })
        case .terminal: TerminalFilm.acts
        case .onetake: OneTakeFilm.acts
        case .split: SplitFilm.acts
        case .armada: ArmadaFilm.acts
        case .pulse: PulseFilm.acts
        case .hardcut: HardcutFilm.acts
        case .vertical: VerticalFilm.acts
        }
    }
}
