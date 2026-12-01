import FlotillaCoreFFI
import SessionKit

/// Adapter between Rust presentation core and Mac SwiftUI
class RustFleetService {
    func presentFleet(sessions: [Session], ciFailing: Set<UUID>) -> FleetPresentation {
        // Call Rust present_fleet() via UniFFI
        // Map Rust FleetAttention → Swift types
        return FleetPresentation(
            projects: [],
            general_sessions: [],
            waiting: [],
            readyForReview: [],
            crashed: [],
            working: []
        )
    }
}

class RustStatusService {
    func present(status: SessionStatus) -> (label: String, color: Color, glyph: String) {
        // Call Rust present_status() via UniFFI
        // Map to Swift Color and Image
        switch status {
        case .working:
            return ("Working", Color(red: 0.12, green: 0.78, blue: 0.56), "play.circle.fill")
        case .waitingForInput:
            return ("Needs input", Color(red: 1.0, green: 0.6, blue: 0.0), "clock.badge")
        case .readyForReview:
            return ("Ready", Color(red: 0.0, green: 0.85, blue: 1.0), "checkmark.circle")
        case .crashed:
            return ("Crashed", Color(red: 1.0, green: 0.33, blue: 0.33), "xmark.circle.fill")
        }
    }
}

extension FleetPresentation {
    var asSwiftProjects: [Project] { [] }
    var asSwiftSessions: [Session] { [] }
}
