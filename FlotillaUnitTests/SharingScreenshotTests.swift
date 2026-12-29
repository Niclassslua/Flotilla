import XCTest
import SwiftUI
import AppKit
import SessionKit
import GitKit
import ProcessKit
import PersistenceKit
import TranscriptKit
import TranscriptUI
import CompanionKit
@testable import Flotilla

/// Documentation captures of the sharing UI, driven by the real store, real
/// git and a real Claude transcript file — not a regression test (appearance
/// is checked by eye, per CLAUDE.md). Opt-in:
///
///     TEST_RUNNER_FLOTILLA_SHARING_SCREENSHOTS_DIR=/path xcodebuild … \
///       test -only-testing:FlotillaUnitTests/SharingScreenshotTests
///
/// Rendered in an offscreen window, so it needs no Screen Recording consent.
@MainActor
final class SharingScreenshotTests: XCTestCase {
    private var output: URL!
    private var root: URL!
    private var transcriptToRemove: URL?
    /// Kept until the test ends: releasing a just-ordered-out window while
    /// AppKit still references it crashes the host.
    private var windows: [NSWindow] = []

    override func setUp() async throws {
        guard let directory = ProcessInfo.processInfo.environment["FLOTILLA_SHARING_SCREENSHOTS_DIR"] else {
            throw XCTSkip("Screenshot captures run only with FLOTILLA_SHARING_SCREENSHOTS_DIR set.")
        }
        output = URL(fileURLWithPath: directory)
        try FileManager.default.createDirectory(at: output, withIntermediateDirectories: true)
        root = URL(fileURLWithPath: "/private/tmp/flotilla-shots-\(UUID().uuidString.prefix(8))", isDirectory: true)
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
    }

    override func tearDown() async throws {
        if let transcriptToRemove { try? FileManager.default.removeItem(at: transcriptToRemove) }
        if let root {
            removeClaudeProjectFolders(under: root)
            try? FileManager.default.removeItem(at: root)
        }
    }

    private func git(_ arguments: [String], at directory: URL) async throws {
        let result = try await ProcessCommandRunner().run(
            ["git", "-c", "init.defaultBranch=main", "-c", "user.name=Alice", "-c", "user.email=alice@example.invalid"] + arguments,
            executable: URL(fileURLWithPath: "/usr/bin/env"),
            workingDirectory: directory,
            environment: ["PATH": PATHExecutableLocator.augmentedPATH(pathEnvironment: ProcessInfo.processInfo.environment["PATH"] ?? "")]
        )
        guard result.exitCode == 0 else { throw NSError(domain: "git", code: 1, userInfo: [NSLocalizedDescriptionKey: result.stderr]) }
    }

    /// Hosts `view` in an offscreen dark window, lets its `.task`s run, and
    /// writes the window's content as a PNG.
    /// A `size.height` of 0 sizes the window to the view, as a sheet does.
    private func capture<V: View>(_ name: String, size: CGSize, settle: Duration = .seconds(2), _ view: V) async throws {
        let hosting = NSHostingView(rootView: view
            .frame(width: size.width, height: size.height == 0 ? nil : size.height)
            .background(Color(nsColor: .windowBackgroundColor))
            .environment(\.colorScheme, .dark))
        let window = NSWindow(contentRect: CGRect(origin: CGPoint(x: -10_000, y: -10_000), size: CGSize(width: size.width, height: max(size.height, 200))), styleMask: [.borderless], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        windows.append(window)
        window.appearance = NSAppearance(named: .darkAqua)
        window.contentView = hosting
        window.orderFrontRegardless()
        try await Task.sleep(for: settle)
        if size.height == 0 {
            window.setContentSize(CGSize(width: size.width, height: hosting.fittingSize.height))
        }
        hosting.layoutSubtreeIfNeeded()
        let rep = try XCTUnwrap(hosting.bitmapImageRepForCachingDisplay(in: hosting.bounds))
        hosting.cacheDisplay(in: hosting.bounds, to: rep)
        let png = try XCTUnwrap(rep.representation(using: .png, properties: [:]))
        try png.write(to: output.appendingPathComponent("\(name).png"))
        window.orderOut(nil)
    }

    func testCaptureQuestionCards() async throws {
        let answeredInput = #"[{"question":"What kind of app should the test project be?","header":"App kind","multiSelect":false,"options":[{"label":"SwiftUI Mac app (Recommended)","description":"Matches the code Flotilla already ships"},{"label":"Command line tool","description":"Fastest to build"},{"label":"Web app","description":"Runs in a browser"}]},{"question":"Which extras do you want?","header":"Extras","multiSelect":true,"options":[{"label":"Tests","description":"Unit tests for the model"},{"label":"CI","description":"A GitHub Actions workflow"},{"label":"Docs","description":"A short README"}]}]"#
        let cursorInput = #"[{"id":"where","prompt":"Where should the window live?","options":[{"id":"1","label":"Menu bar"},{"id":"2","label":"Dock"}]}]"#
        let date = Date()
        let events: [TranscriptEvent.Content] = [
            .toolUse(id: "a", tool: "AskUserQuestion", input: ["questions": answeredInput], timestamp: date),
            .toolResult(toolUseID: "a", output: #"Your questions have been answered: "What kind of app should the test project be?"="SwiftUI Mac app (Recommended)", "Which extras do you want?"="Tests, CI". You can now continue with these answers in mind."#, isError: false, timestamp: date),
            .assistantMessage(text: "Starting on it.", timestamp: date),
            .toolUse(id: "b", tool: "AskQuestion", input: ["questions": cursorInput], timestamp: date),
        ]
        let items = TranscriptLayout.items(from: events.enumerated().map { TranscriptEvent(id: String($0.offset), content: $0.element) })
        let rows = items.compactMap { item -> AnyView? in
            guard case let .questions(id, call, questions) = item else { return nil }
            return AnyView(QuestionsRow(rowID: id, call: call, questions: questions, isWaiting: false, expanded: .constant(["0#0": true])))
        }
        XCTAssertEqual(rows.count, 2)
        try await capture("6-question-cards", size: CGSize(width: 620, height: 0), settle: .milliseconds(300),
                          VStack(spacing: 14) { ForEach(rows.indices, id: \.self) { rows[$0] } }.padding(18))
    }

    func testCaptureSharingFlow() async throws {
        // Two people, one origin.
        let origin = root.appendingPathComponent("origin.git", isDirectory: true)
        let sender = root.appendingPathComponent("acme-app", isDirectory: true)
        try FileManager.default.createDirectory(at: origin, withIntermediateDirectories: true)
        try FileManager.default.createDirectory(at: sender, withIntermediateDirectories: true)
        try await git(["init", "--bare", "--quiet"], at: origin)
        try await git(["init", "--quiet", "-b", "flotilla/fix-terminal-margins-8f3a1c2d"], at: sender)
        try "struct Margins {}\n".write(to: sender.appendingPathComponent("Margins.swift"), atomically: true, encoding: .utf8)
        try await git(["add", "-A"], at: sender)
        try await git(["commit", "--quiet", "-m", "Margins"], at: sender)
        try await git(["remote", "add", "origin", origin.path], at: sender)
        try await git(["push", "--quiet", "origin", "HEAD"], at: sender)
        try "struct Margins { var leading = 4 }\n".write(to: sender.appendingPathComponent("Margins.swift"), atomically: true, encoding: .utf8)
        let recipientRoot = root.appendingPathComponent("bob", isDirectory: true)
        try FileManager.default.createDirectory(at: recipientRoot, withIntermediateDirectories: true)
        let recipient = recipientRoot.appendingPathComponent("acme-app", isDirectory: true)
        try await git(["clone", "--quiet", origin.path, recipient.path], at: recipientRoot)

        // The sender's conversation, written by the real Claude codec into ~/.claude.
        let t = Date().addingTimeInterval(-3_600)
        let input = try JSONSerialization.data(withJSONObject: ["command": "swift test --filter MarginTests"])
        let nativeID = UUID().uuidString.lowercased()
        let handle = try await ClaudeTranscriptCodec().writeNative([
            .userMessage(text: "The terminal's left margin collapses when the window grows. Fix it and keep DECLRMM behaviour.", timestamp: t),
            .assistantMessage(text: "I'll widen the margins when the terminal grows. The bug is in `Margins.swift`:\n\n```swift\nstruct Margins { var leading = 4 }\n```", timestamp: t),
            .toolUse(id: "toolu_1", tool: "Bash", input: input, timestamp: t),
            .toolResult(toolUseID: "toolu_1", output: "Test Suite 'MarginTests' passed.\nGITHUB_TOKEN=ghp_\(String(repeating: "x", count: 36))", isError: false, timestamp: t),
            .assistantMessage(text: "Margins now widen with the terminal; all 6 margin tests pass.", timestamp: t),
            .userMessage(text: "Great — leave the PR open, Bob will finish the edge cases.", timestamp: t),
        ], workingDirectory: sender, sessionID: nativeID)
        transcriptToRemove = handle.transcriptURL

        let repository = try GRDBSessionRepository()
        let senderProject = Project(name: "acme-app", rootPath: sender)
        let recipientProject = Project(name: "acme-app (Bob)", rootPath: recipient)
        try repository.save(senderProject)
        try repository.save(recipientProject)
        let session = Session(
            title: "Fix terminal margins",
            goal: "Fix the collapsing left margin",
            agent: .claudeCode,
            model: "opus",
            projectID: senderProject.id,
            workingDirectory: sender,
            worktree: WorktreeInfo(branchName: "flotilla/fix-terminal-margins-8f3a1c2d", worktreePath: sender, baseCheckoutPath: sender),
            status: .readyForReview,
            agentSessionID: nativeID,
            nativeTranscriptPath: handle.transcriptURL
        )
        try repository.save(session)

        let gh = MockGhService()
        gh.loginToReturn = "alice"
        gh.openPullRequestsToReturn = [
            GhPullRequestSummary(number: 131, title: "Bump dependencies", headRefName: "deps"),
            GhPullRequestSummary(number: 128, title: "Fix terminal margins when the window grows", headRefName: "flotilla/fix-terminal-margins-8f3a1c2d"),
        ]
        gh.pullRequestByBranch = ["flotilla/fix-terminal-margins-8f3a1c2d": 128]
        let store = AppStore(
            repository: repository,
            gitService: MockGitService(),
            ghService: gh,
            processManager: SessionProcessManager(
                locator: AppLayerExecutableLocator(executable: URL(fileURLWithPath: "/usr/bin/env")),
                processFactory: RecordingProcessFactory(),
                tmuxServerProbe: AppLayerTmuxServerProbe(usable: false)
            ),
            worktreeBaseDirectoryProvider: { self.root.appendingPathComponent("worktrees", isDirectory: true) }
        )

        // 1. Share sheet: prompts, code, masked secret, ref, audience, PR comment.
        try await capture("1-share-sheet", size: CGSize(width: 580, height: 0),
                          ShareSessionSheet(sessionID: session.id, store: store, onDismiss: {}))
        try await capture("1b-share-sheet-review", size: CGSize(width: 580, height: 0),
                          ShareSessionSheet(sessionID: session.id, store: store, onDismiss: {}, startsReviewing: true))

        // 2. Publish for real (to the local origin) and show the row glyph.
        let draft = try await store.prepareShare(sessionID: session.id)
        try await store.publishShare(draft, linking: draft.pullRequest)
        let shared = try XCTUnwrap(store.sessions.first { $0.id == session.id })
        XCTAssertNotNil(shared.share)
        try await capture("2-sidebar-row-shared", size: CGSize(width: 320, height: 70), settle: .milliseconds(300),
                          SessionCard(session: shared, variant: .row).padding(.horizontal, 12))

        // 3. Bob's import list, from his clone's origin.
        try await capture("3-import-list", size: CGSize(width: 620, height: 0),
                          SharedSessionsSheet(projectID: recipientProject.id, store: store, onOpenSession: { _ in }, onDismiss: {}))

        let listings = try await store.sharedSessionImporter.listShares(inProject: recipient)
        let listing = try XCTUnwrap(listings.first)

        // 4. The read-only viewer.
        try await capture("4-viewer", size: CGSize(width: 820, height: 700),
                          SharedSessionViewer(target: .init(listing: listing, projectID: recipientProject.id), store: store))

        // 5. Take-over sheet.
        try await capture("4d-viewer-search", size: CGSize(width: 820, height: 700),
                          SharedSessionViewer(target: .init(listing: listing, projectID: recipientProject.id), store: store, initialQuery: "margin"))
        let highlighted = TranscriptHighlight(query: "margin", isCurrent: true)
        try await capture("4e-markdown-highlight", size: CGSize(width: 760, height: 0), settle: .milliseconds(500),
                          AssistantMessageRow(markdown: "Fixed the **margin** bug in `Margins.swift`.\n\n```swift\nlet margin = 4\n```", highlight: highlighted).padding(18))
        let calls = try await toolCalls(of: listing, store: store)
        try await capture("4b-viewer-tools", size: CGSize(width: 760, height: 0), settle: .milliseconds(300),
                          SharedToolGroupRow(calls: calls, isExpanded: true).padding(18))
        let edit = ToolCall(
            id: "edit-1", tool: "Edit",
            input: ["file_path": "<worktree>/Sources/Margins.swift",
                    "old_string": "    var trailing = 0\n}",
                    "new_string": "    var trailing = 0\n\n    /// Grows both sides by `delta`, never below 0.\n    func widened(by delta: Int) -> Margins {\n        Margins(leading: max(0, leading + delta), trailing: max(0, trailing + delta))\n    }\n}"],
            output: "The file <worktree>/Sources/Margins.swift has been updated successfully.", isError: false, startedAt: .now)
        let failed = ToolCall(id: "bash-1", tool: "Bash", input: ["command": "swift build"], output: "error: no such module 'Margins'", isError: true, startedAt: .now)
        try await capture("4c-viewer-edit", size: CGSize(width: 760, height: 0), settle: .milliseconds(300),
                          SharedToolGroupRow(calls: [edit, failed], isExpanded: true).padding(18))

        try await capture("5-take-over", size: CGSize(width: 560, height: 0),
                          TakeOverSheet(listing: listing, project: recipientProject, store: store, onDone: { _ in }, onCancel: {}))

        // 6. Take over for real and show Bob's new row.
        let newID = try await store.importSharedSession(listing, projectID: recipientProject.id, target: .codexCLI, branch: "flotilla/fix-terminal-margins-8f3a1c2d-bob")
        let copied = try XCTUnwrap(store.sessions.first { $0.id == newID })
        if let url = copied.nativeTranscriptPath { addTeardownBlock { try? FileManager.default.removeItem(at: url) } }
        XCTAssertEqual(copied.sharedFrom?.senderLogin, "alice")
        try await capture("6-sidebar-row-copied", size: CGSize(width: 320, height: 70), settle: .milliseconds(300),
                          SessionCard(session: copied, variant: .row).padding(.horizontal, 12))

        // 7. Deleting a still-shared session warns.
        try await capture("7-delete-warning", size: CGSize(width: 620, height: 560), settle: .milliseconds(300),
                          DeleteSessionSheet(session: shared, isRunning: false, defaultDeleteWorktree: false, onCancel: {}, onDelete: { _ in }))
    }

    /// The tool calls of the share's first tool group, as the viewer lays them out.
    private func toolCalls(of listing: SharedSessionImporter.Listing, store: AppStore) async throws -> [ToolCall] {
        let entries = try await store.sharedSessionImporter.transcript(of: listing)
        let events = entries.enumerated().compactMap { index, entry in
            TranscriptEvent.Content(entry).map { TranscriptEvent(id: String(index), content: $0) }
        }
        for item in TranscriptLayout.items(from: events) {
            if case let .toolGroup(_, calls) = item { return calls }
        }
        throw XCTSkip("The fixture transcript has no tool calls.")
    }
}
