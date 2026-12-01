import Foundation

// Single source of truth for timing. 60 fps, 100 BPM → 1 beat = 36 frames, 1 bar = 144 frames.
// Time is a Double in frames so the renderer can sample between frames for motion blur.
// The picture reads these cues; the soundtrack reads the JSON that `film cues` writes from them.

public enum Film {
    public static let fps = 60
    public static let bpm = 100
    public static let beat: Double = 60 * Double(fps) / Double(bpm)
    public static let width: CGFloat = 1920
    public static let height: CGFloat = 1080
    public static let total = Int(b(41)) // 96.0s
}

public func b(_ bar: Int, _ beat: Double = 0, _ sub: Double = 0) -> Double {
    (Double((bar - 1) * 4) + beat) * Film.beat + sub * Film.beat / 4
}

public enum Act: String, CaseIterable, Sendable {
    case scatter, mark, launch, fleet, features, tour, companion, end

    public var range: Range<Double> {
        switch self {
        case .scatter: b(1)..<b(4) // one agent is easy, six is chaos
        case .mark: b(4)..<b(6) // the dot becomes the mark, the mark becomes the app
        case .launch: b(6)..<b(8) // the New Session launcher
        case .fleet: b(8)..<b(10) // tabletop: the grid lands
        case .features: b(10)..<b(25) // one feature per three bars, split screen
        case .tour: b(25)..<b(31) // the whole window: Home, ⌘K, the commit graph, pairing an iPhone
        case .companion: b(31)..<b(38) // the iPhone beside the Mac: allow, answer, approve
        case .end: b(38)..<Double(Film.total) // formation and lockup
        }
    }

    public var previous: Act? {
        let all = Act.allCases
        let i = all.firstIndex(of: self)!
        return i > 0 ? all[i - 1] : nil
    }

    /// Frames over which the previous act dissolves into this one (nil: a hard, motivated cut).
    public var dissolve: Double? {
        switch self {
        case .features: 8 // the match cut from the Grid's tile
        case .tour: 24 // the review panel pulls back into the window
        case .companion: 20 // out of the receipt's iPhone glyph
        case .end: 30 // the phone and the Mac give way to the wall
        default: nil
        }
    }

    public static func at(_ t: Double) -> Act {
        allCases.first { $0.range.contains(t) } ?? .end
    }
}

/// A moment inside feature `i`: `beat` beats (and `sub` sixteenths) after it starts.
public func f(_ i: Int, _ beat: Double, _ sub: Double = 0) -> Double {
    Cue.feature[i] + beat * Film.beat + sub * Film.beat / 4
}

public enum Cue {
    // 1 · Scatter
    public static let irisIn = b(1)
    public static let firstWindow = b(1, 1)
    public static let easy = b(1, 1, 2)
    public static let rain = b(2)
    public static let chaos = b(2, 2)
    public static let waiting = b(3, 1)
    public static let implode = b(3, 3)
    public static let silence = b(3, 3, 3)
    public static let scatterPops: [Double] = [
        b(1, 1), b(2), b(2, 1), b(2, 1, 2), b(2, 2), b(2, 2, 2), b(2, 3), b(2, 3, 2), b(3),
        b(3, 0, 1), b(3, 0, 2), b(3, 0, 3), b(3, 1), b(3, 1, 1), b(3, 1, 2), b(3, 1, 3),
    ]

    // 2 · Mark
    public static let drop1 = b(4)
    public static let hull = b(4, 0, 1)
    public static let sail = b(4, 0, 2)
    public static let reveal = b(4, 1)
    public static let descriptor = b(4, 2)
    public static let toApp = b(5, 2)

    // 3 · Launch
    public static let appSettle = b(6)
    public static let launcherLift = b(6, 1)
    public static let typeFrom = b(6, 2)
    public static let typeTo = b(7, 1, 2)
    public static let agentPick = b(7, 1, 3)
    public static let launchKey = b(7, 3)
    public static let shutter = b(7, 3, 1)

    // 4 · Fleet: the tiles land half a beat apart, then the agents start working at their own pace
    public static let drop2 = b(8)
    public static let landings: [Double] = (0..<6).map { b(8, 1) + Double($0) * 18 }
    public static let straighten = b(9, 1)
    public static let fleetCaption = b(9, 1, 2)

    // 5 · Features, three bars each: time to read the explanation under each headline
    public static let feature: [Double] = (0..<5).map { b(10 + 3 * $0) }
    public static let featureLength: Double = 12 * Film.beat
    public static let permission = f(0, 2)
    public static let keyPress = f(0, 5)
    public static let approved = f(0, 5, 1)
    public static let forks: [Double] = [f(1, 1), f(1, 1, 2), f(1, 2), f(1, 2, 2)]
    public static let commits: [Double] = (0..<8).map { f(1, 3, 2) + Double($0) * 18 }
    public static let merges: [Double] = [f(1, 8), f(1, 8, 1), f(1, 8, 2), f(1, 8, 3)]
    public static let chipOpen = f(2, 1)
    public static let chipPick = f(2, 2, 2)
    public static let handoff = f(2, 3, 2)
    public static let flights: [Double] = (0..<6).map { f(2, 4) + Double($0) * 14 }
    public static let transcoded = f(2, 6, 2)
    public static let resume = f(2, 7, 2)
    public static let boardMoves: [Double] = [f(3, 2), f(3, 5), f(3, 8)]
    public static let diffLines: [Double] = (0..<8).map { f(4, 1) + Double($0) * 18 }
    public static let merge = f(4, 8)

    // 6 · Tour: one window, four screens
    public static let tourHome = b(25)
    public static let homePops: [Double] = (0..<5).map { b(25, 0, 2) + Double($0) * 9 }
    public static let homeScroll = (b(25, 3), b(26, 2))
    public static let homeWidgets: [Double] = [b(25, 3, 2), b(26, 0), b(26, 0, 2), b(26, 1), b(26, 2)]
    public static let paletteKey = b(27)
    public static let paletteOpen = b(27, 0, 1)
    public static let paletteTypeFrom = b(27, 1)
    public static let paletteTypeTo = b(27, 2)
    public static let paletteEnter = b(27, 3)
    public static let tourGraph = b(28)
    public static let graphCommits: [Double] = (0..<12).map { b(28, 0, 2) + Double($0) * 9 }
    public static let settingsKey = b(29, 2)
    public static let tourSettings = b(29, 2, 1)
    public static let pairClick = b(30)
    public static let sheetIn = b(30, 0, 1)
    public static let qrDraw = b(30, 1)
    public static let paired = b(30, 2, 2)
    public static let qrPush = b(30, 3, 2) // into the receipt's iPhone

    // 7 · Companion: the phone beside the Mac, every tap landing on the Mac as the orange dot
    public static let phoneIn = b(31)
    public static let phoneAlert = b(31, 3)
    public static let openCard = b(32, 1)
    public static let tap = b(33)
    public static let resumed = b(33, 1)
    public static let qPush = b(34)
    public static let qPick = b(34, 2)
    public static let qSubmit = b(35)
    public static let qAnswered = b(35, 1)
    public static let pPush = b(36)
    public static let pApprove = b(36, 3)
    public static let pApproved = b(37)
    public static let encrypted = b(37, 2)

    // 8 · Formation
    public static let pullBack = b(38)
    public static let wave = b(38, 2)
    public static let gather = b(39)
    public static let drop3 = b(39, 0)
    public static let tagline = b(39, 1)
    public static let lockup = b(39, 3)
    public static let url = b(40)
    public static let finalPing = b(40, 1)

    // Every sync point the soundtrack needs, by name (in frames).
    public static var all: [String: [Double]] {
        [
            "irisIn": [irisIn], "firstWindow": [firstWindow], "easy": [easy], "rain": [rain], "chaos": [chaos],
            "waiting": [waiting], "implode": [implode], "silence": [silence], "scatterPops": scatterPops,
            "drop1": [drop1], "hull": [hull], "sail": [sail], "reveal": [reveal], "descriptor": [descriptor],
            "toApp": [toApp],
            "appSettle": [appSettle], "launcherLift": [launcherLift], "typeFrom": [typeFrom], "typeTo": [typeTo],
            "agentPick": [agentPick], "launchKey": [launchKey], "shutter": [shutter],
            "drop2": [drop2], "landings": landings, "straighten": [straighten],
            "feature": feature, "permission": [permission], "keyPress": [keyPress], "approved": [approved],
            "forks": forks, "commits": commits, "merges": merges,
            "chipOpen": [chipOpen], "chipPick": [chipPick], "handoff": [handoff], "flights": flights,
            "transcoded": [transcoded], "resume": [resume],
            "boardMoves": boardMoves, "diffLines": diffLines, "merge": [merge],
            "tourHome": [tourHome], "homePops": homePops, "homeWidgets": homeWidgets, "homeScroll": [homeScroll.0, homeScroll.1],
            "paletteKey": [paletteKey], "paletteOpen": [paletteOpen],
            "paletteTypeFrom": [paletteTypeFrom], "paletteTypeTo": [paletteTypeTo], "paletteEnter": [paletteEnter],
            "tourGraph": [tourGraph], "graphCommits": graphCommits, "settingsKey": [settingsKey],
            "tourSettings": [tourSettings], "pairClick": [pairClick], "sheetIn": [sheetIn], "qrDraw": [qrDraw],
            "paired": [paired], "qrPush": [qrPush],
            "phoneIn": [phoneIn], "phoneAlert": [phoneAlert], "openCard": [openCard], "tap": [tap],
            "resumed": [resumed], "encrypted": [encrypted],
            "qPush": [qPush], "qPick": [qPick], "qSubmit": [qSubmit], "qAnswered": [qAnswered],
            "pPush": [pPush], "pApprove": [pApprove], "pApproved": [pApproved],
            "pullBack": [pullBack], "wave": [wave], "gather": [gather], "drop3": [drop3], "tagline": [tagline],
            "lockup": [lockup], "url": [url], "finalPing": [finalPing],
        ]
    }
}
