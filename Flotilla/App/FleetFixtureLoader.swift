import Foundation
import os
import SessionKit
import PersistenceKit

/// Loads fleet fixture JSON files from FLOTILLA_FIXTURE env var.
/// Used for screenshot capture and testing across Mac and GPUI.
struct FleetFixtureLoader {
    static let isFixtureMode = ProcessInfo.processInfo.environment["FLOTILLA_FIXTURE"] != nil

    static var fixtureName: String {
        ProcessInfo.processInfo.environment["FLOTILLA_FIXTURE"] ?? "empty"
    }

    static func loadFixture() async -> [Session] {
        let fixtureName = Self.fixtureName

        // Locate fixture file in the repo
        let fileManager = FileManager.default
        guard let repoRoot = findRepositoryRoot() else {
            os.Logger(subsystem: "com.niclassslua.flotilla", category: "fixtures")
                .error("Could not find repository root")
            return []
        }

        let fixturePath = repoRoot
            .appendingPathComponent("fixtures")
            .appendingPathComponent("fleet")
            .appendingPathComponent("\(fixtureName).json")

        guard fileManager.fileExists(atPath: fixturePath.path) else {
            os.Logger(subsystem: "com.niclassslua.flotilla", category: "fixtures")
                .error("Fixture file not found: \(fixturePath.path)")
            return []
        }

        do {
            let data = try Data(contentsOf: fixturePath)
            let decoder = JSONDecoder()
            decoder.dateDecodingStrategy = .iso8601

            let fixture = try decoder.decode(FleetFixture.self, from: data)

            // Convert fixture sessions to Session objects
            let sessions: [Session] = fixture.sessions.map { fixtureSession in
                Session(
                    id: UUID(uuidString: fixtureSession.id) ?? UUID(),
                    title: fixtureSession.title,
                    goal: fixtureSession.goal,
                    agent: .claudeCode,
                    projectID: UUID(uuidString: fixtureSession.project_id),
                    workingDirectory: FileManager.default.homeDirectoryForCurrentUser,
                    status: SessionStatus(rawValue: fixtureSession.status),
                    statusChangedAt: parseISO8601(fixtureSession.status_changed_at),
                    lastActiveAt: parseISO8601(fixtureSession.last_active_at) ?? Date()
                )
            }

            os.Logger(subsystem: "com.niclassslua.flotilla", category: "fixtures")
                .info("Loaded fixture '\(fixtureName)' with \(sessions.count) sessions")

            return sessions
        } catch {
            os.Logger(subsystem: "com.niclassslua.flotilla", category: "fixtures")
                .error("Failed to load fixture: \(error)")
            return []
        }
    }

    private static func findRepositoryRoot() -> URL? {
        // Start from the app bundle and walk up to find .git directory
        var currentURL = Bundle.main.bundleURL

        for _ in 0..<10 {
            let gitPath = currentURL.appendingPathComponent(".git")
            if FileManager.default.fileExists(atPath: gitPath.path) {
                return currentURL
            }
            currentURL = currentURL.deletingLastPathComponent()
        }

        // Fallback: check common development paths
        let possiblePaths = [
            FileManager.default.homeDirectoryForCurrentUser
                .appendingPathComponent("Documents/Projects/SwiftUi/Flotilla"),
            URL(fileURLWithPath: "/Users/niclasfrey/Documents/Projects/SwiftUi/Flotilla")
        ]

        for path in possiblePaths {
            if FileManager.default.fileExists(atPath: path.appendingPathComponent(".git").path) {
                return path
            }
        }

        return nil
    }

    private static func parseISO8601(_ dateString: String) -> Date? {
        let formatter = ISO8601DateFormatter()
        return formatter.date(from: dateString)
    }
}

// MARK: - Fixture Structures

struct FleetFixture: Codable {
    let sessions: [FixtureSession]
}

struct FixtureSession: Codable {
    let id: String
    let project_id: String
    let title: String
    let goal: String
    let status: String
    let status_changed_at: String
    let last_active_at: String
    let branch_name: String
}
