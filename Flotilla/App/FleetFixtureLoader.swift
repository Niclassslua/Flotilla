import Foundation
import os
import SessionKit

/// Named gallery fleets use the same bundled JSON as Rune and an in-memory repository.
enum FleetFixtureLoader {
    static let demoValue = ProcessInfo.processInfo.environment["FLOTILLA_DEMO_DATA"]
    static let fixtureName = demoValue.flatMap { $0 == "1" || $0.isEmpty ? nil : $0 }
        ?? ProcessInfo.processInfo.environment["FLOTILLA_FIXTURE"]
    static let fixtureAppearance = ProcessInfo.processInfo.environment["FLOTILLA_FIXTURE_APPEARANCE"]
    static let isDemo = demoValue == "1" || fixtureName != nil

    static func seed(into repository: any SessionRepository, name: String) {
        do {
            guard !name.isEmpty, name.allSatisfy({ $0.isASCII && ($0.isLetter || $0.isNumber || $0 == "-") }),
                  let url = Bundle.main.url(forResource: name, withExtension: "json", subdirectory: "fleet")
            else {
                throw CocoaError(.fileNoSuchFile)
            }
            let decoder = JSONDecoder()
            decoder.keyDecodingStrategy = .convertFromSnakeCase
            decoder.dateDecodingStrategy = .iso8601
            let fixture = try decoder.decode(Fleet.self, from: Data(contentsOf: url))
            for project in fixture.projects {
                try repository.save(Project(id: project.id, name: project.name, rootPath: path(project.id)))
            }
            for record in fixture.sessions {
                guard let (status, reason) = status(record.status) else {
                    throw CocoaError(.fileReadCorruptFile)
                }
                let directory = path(record.id)
                let worktree = record.branchName.map {
                    WorktreeInfo(
                        branchName: $0,
                        worktreePath: directory,
                        baseCheckoutPath: record.projectId.map(path) ?? directory
                    )
                }
                try repository.save(Session(
                    id: record.id,
                    title: record.title,
                    goal: record.goal,
                    agent: record.agent ?? .codexCLI,
                    projectID: record.projectId,
                    workingDirectory: directory,
                    worktree: worktree,
                    status: status,
                    waitingReason: reason,
                    statusChangedAt: record.statusChangedAt,
                    createdAt: record.statusChangedAt,
                    lastActiveAt: record.lastActiveAt
                ))
            }
        } catch {
            Logger(subsystem: "com.niclassslua.flotilla", category: "fixtures")
                .error("Unable to load fleet fixture \(name): \(error)")
        }
    }

    private static func path(_ id: UUID) -> URL {
        URL(fileURLWithPath: "/flotilla-fixtures").appendingPathComponent(id.uuidString)
    }

    private static func status(_ value: String) -> (SessionStatus, SessionWaitingReason?)? {
        switch value {
        case "working": (.working, nil)
        case "review": (.readyForReview, nil)
        case "crashed": (.crashed, nil)
        case "waiting_permission": (.waitingForInput, .permission)
        case "waiting_question": (.waitingForInput, .question)
        case "waiting_plan_approval": (.waitingForInput, .planApproval)
        case "waiting_ci": (.waitingForInput, .ci)
        default: nil
        }
    }

    private struct Fleet: Decodable {
        let projects: [ProjectRecord]
        let sessions: [SessionRecord]
    }

    private struct ProjectRecord: Decodable {
        let id: UUID
        let name: String
    }

    private struct SessionRecord: Decodable {
        let id: UUID
        let projectId: UUID?
        let title: String
        let goal: String
        let status: String
        let agent: AgentKind?
        let statusChangedAt: Date
        let lastActiveAt: Date
        let branchName: String?
    }
}
