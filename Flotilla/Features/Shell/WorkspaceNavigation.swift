import Foundation
import SessionKit

// Shared navigation types are now in WorkspaceNavigator.swift
// This file only contains the command enum for the command palette

/// Where a command lands. Exists so the palette can be checked for two entries
/// that go to the same place — it shipped with two such pairs, which is how a
/// user ends up choosing between labels that do the same thing.
///
/// See `docs/ui-model.md` § 1 for the destination canon.
enum WorkspaceDestination: Hashable {
    /// The landing surface: attention, activity, projects.
    case home
    /// The session collection, in one of its presentations.
    case sessions(WorkspacePresentation)
    /// The currently selected session, full screen.
    case focusedSession
    /// A project tool opened from the rail / palette / shortcuts.
    case projectTool(ProjectTool)
}

enum WorkspaceCommand: String, CaseIterable, Identifiable {
    case newSession
    case newSessionFromIssue
    case showHome
    case showSessions
    case showGrid
    case showBoard
    case showTerminal
    case showFiles
    case showInstructions
    case showChanges
    case showIssues
    case showSkills
    case restoreSessions
    case showSettings
    case showShortcuts
    case shareSession
    case importSharedSession
    case openSharedSession

    var id: Self { self }

    /// `nil` for commands that perform an action rather than navigating.
    /// Every non-nil value must be unique across `allCases` — asserted by
    /// `WorkspaceCommandTests.testNoTwoCommandsShareADestination`.
    var destination: WorkspaceDestination? {
        switch self {
        case .newSession, .newSessionFromIssue, .restoreSessions, .showSettings, .showShortcuts,
             .shareSession, .importSharedSession, .openSharedSession: nil
        case .showHome: .home
        case .showSessions: .sessions(.focus)
        case .showGrid: .sessions(.grid)
        case .showBoard: .sessions(.board)
        case .showTerminal: .focusedSession
        case .showFiles: .projectTool(.files)
        case .showInstructions: .projectTool(.rules)
        case .showChanges: .projectTool(.git)
        case .showIssues: .projectTool(.issues)
        case .showSkills: .projectTool(.skills)
        }
    }

    var title: String {
        switch self {
        case .newSession: "New session"
        case .newSessionFromIssue: "New session from issue"
        case .showHome: "Go to Home"
        case .showSessions: "Go to Sessions"
        case .showGrid: "Show session grid"
        case .showBoard: "Show Kanban board"
        case .showTerminal: "Open Terminal"
        case .showFiles: "Open Files"
        case .showInstructions: "Open Rules"
        case .showChanges: "Open Git"
        case .showIssues: "Open Issues"
        case .showSkills: "Open Skills"
        case .restoreSessions: "Restore stopped sessions"
        case .showSettings: "Open Settings"
        case .showShortcuts: "Keyboard shortcuts"
        case .shareSession: "Share session…"
        case .importSharedSession: "Import shared session…"
        case .openSharedSession: "Open shared session…"
        }
    }

    var subtitle: String {
        switch self {
        case .newSession: "Launch an agent in a checkout or worktree"
        case .newSessionFromIssue: "Start from one of the project's open GitHub issues"
        case .showHome: "Attention, activity and projects"
        case .showSessions: "Every running agent"
        case .showGrid: "Tile every live terminal"
        case .showBoard: "Visualize sessions on a Kanban board"
        case .showTerminal: "Focus the selected session's terminal"
        case .showFiles: "Browse the project's root checkout"
        case .showInstructions: "Project instructions and rules"
        case .showChanges: "Project-wide history, graph, and branches"
        case .showIssues: "The project's GitHub issues"
        case .showSkills: "Agent skills available to this project"
        case .restoreSessions: "Restart finished or crashed sessions"
        case .showSettings: "Configure agents, sessions, and worktrees"
        case .showShortcuts: "Reference for navigation and session commands"
        case .shareSession: "Publish the selected session to its repository for a teammate"
        case .importSharedSession: "Read or take over a session a teammate shared"
        case .openSharedSession: "Read a shared session from any repository"
        }
    }

    var systemImage: String {
        switch self {
        case .newSession: "plus"
        case .newSessionFromIssue: "number"
        case .showHome: "house"
        case .showSessions: "square.stack.3d.up"
        case .showGrid: "square.grid.2x2"
        case .showBoard: "square.grid.2x2.fill"
        case .showTerminal: "terminal"
        case .showFiles: "folder"
        case .showInstructions: "doc.text"
        case .showChanges: "arrow.triangle.branch"
        case .showIssues: "circle.circle"
        case .showSkills: "sparkles"
        case .restoreSessions: "arrow.clockwise"
        case .showSettings: "gearshape"
        case .showShortcuts: "keyboard"
        case .shareSession: "square.and.arrow.up"
        case .importSharedSession: "square.and.arrow.down"
        case .openSharedSession: "text.bubble"
        }
    }
}
