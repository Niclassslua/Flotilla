import Foundation
import SessionKit
import PersistenceKit
import GitKit
import ProcessKit
import FlotillaCore

/// Assembles the app's protocol-typed services. `UI_TESTING=1` swaps in an
/// in-memory repository seeded with fixture data so UI tests never touch
/// the real database. `gitService` is always the real `GitService` —
/// unlike the session repository/process layer, git operations are safe to
/// run for real in tests since they only ever touch paths the app itself
/// controls, and the diff panel needs to reflect real file changes.
@MainActor
final class AppEnvironment {
    /// Fixed path `CreateSessionView.chooseFolder()` substitutes for the
    /// NSOpenPanel under `UI_TESTING=1`. Reset to a fresh one-commit repo
    /// on every launch by this same (unsandboxed) app process — the
    /// XCUITest runner process is sandboxed read-only outside its own
    /// container by an Xcode-applied default that isn't overridable via
    /// project settings, so test code itself cannot write fixture files;
    /// only the app process can.
    static let uiTestFixtureProjectPath = URL(fileURLWithPath: "/tmp/flotilla-uitest-project")
    static let uiTestWorktreeBasePath = URL(fileURLWithPath: "/tmp/flotilla-uitest-worktrees")
    static let uiTestFixtureWorktreePath = URL(fileURLWithPath: "/tmp/flotilla-fixture-project-worktrees/fix-login-bug")

    let sessionRepository: SessionRepository
    let gitService: GitServiceProtocol
    /// `nil` when the GitHub CLI isn't installed — PR creation is hidden
    /// rather than shown disabled, since `Settings` already surfaces `gh`'s
    /// found/missing status.
    let ghService: GhServiceProtocol?
    let worktreeBaseDirectory: URL
    let isUITesting: Bool
    /// `FLOTILLA_DEMO_DATA=1`: run on a throwaway in-memory database seeded
    /// with a fleet covering every status, waiting reason, and agent. Used to
    /// review board/card designs without touching the real session store.
    let isBoardDemo: Bool
    let startupWarning: String?
    /// Non-nil when `Core` is the authoritative session/lifecycle owner
    /// (all non-demo launches, including `UI_TESTING=1`).
    let rustCoreConfig: CoreConfig?

    init() {
        let isUnitTestHost = NSClassFromString("XCTestCase") != nil
        isUITesting = ProcessInfo.processInfo.environment["UI_TESTING"] == "1"
        isBoardDemo = FleetFixtureLoader.isDemo
        let useCoreInUITesting = isUITesting && !isBoardDemo

        let locator = PATHExecutableLocator()
        gitService = GitService(gitExecutable: locator.locate("git"))
        ghService = locator.locate("gh").map { GhService(ghExecutable: $0) }

        let uiCorePaths: (supportDir: URL, dbPath: URL)?
        let coreConfig: CoreConfig?
        if useCoreInUITesting {
            do {
                let prepared = try Self.prepareIsolatedUITestCoreEnvironment(
                    worktreeBaseDirectory: Self.uiTestWorktreeBasePath,
                    locator: locator
                )
                uiCorePaths = (prepared.supportDir, prepared.dbPath)
                coreConfig = prepared.config
            } catch {
                preconditionFailure("UI test Core setup failed: \(error.localizedDescription)")
            }
        } else {
            uiCorePaths = nil
            coreConfig = nil
        }

        // Same support root as hooks/tmux/companion (`TmuxSessionWrapping`),
        // so Ephemeral never shares prod sqlite or Worktrees.
        let supportDirectory = uiCorePaths?.supportDir ?? TmuxSessionWrapping.defaultSupportDirectory()
        worktreeBaseDirectory = isUITesting
            ? Self.uiTestWorktreeBasePath
            : supportDirectory.appendingPathComponent("Worktrees", isDirectory: true)

        if !isUITesting && !isBoardDemo && !isUnitTestHost {
            GitService.sweepWorktreeTrash(in: worktreeBaseDirectory)
            let dbPath = supportDirectory.appendingPathComponent("flotilla.sqlite")
            let tmuxConfig = TmuxSessionWrapping.defaultConfiguration(supportDirectory: supportDirectory).ffi
            #if FLOTILLA_EPHEMERAL
            let hostName = "Flotilla Ephemeral"
            #else
            let hostName = Host.current().localizedName ?? "Flotilla"
            #endif
            rustCoreConfig = CoreConfig(
                dbPath: dbPath.path,
                settingsPath: nil,
                supportDir: supportDirectory.path,
                defaultWorktreeDir: worktreeBaseDirectory.path,
                tmux: tmuxConfig,
                tmuxExecutable: locator.locate("tmux")?.path,
                gitExecutable: locator.locate("git")?.path,
                hookGlobalPaths: HookGlobalConfigPaths(
                    antigravityGlobalHooksFile: nil,
                    cursorGlobalHooksFile: nil,
                    opencodeGlobalPluginsDir: nil
                ),
                hostName: hostName,
                hostBundleIdentifier: Bundle.main.bundleIdentifier,
                baseEnvironment: [:]
            )
        } else {
            rustCoreConfig = coreConfig
        }

        if isBoardDemo || isUnitTestHost {
            // In-memory on purpose: the demo fleet and unit-test host must
            // never reach the user's `flotilla.sqlite`.
            let repository = Self.makeInMemoryRepositoryOrCrash()
            if let fixture = FleetFixtureLoader.fixtureName {
                FleetFixtureLoader.seed(into: repository, name: fixture)
            } else if isBoardDemo {
                BoardDemoFixtures.seed(into: repository)
            }
            sessionRepository = repository
            startupWarning = nil
        } else if isUITesting {
            let repository: GRDBSessionRepository
            if let uiDbPath = uiCorePaths?.dbPath {
                do {
                    repository = try GRDBSessionRepository(path: uiDbPath)
                } catch {
                    preconditionFailure("UI test Core database setup failed: \(error.localizedDescription)")
                }
            } else {
                repository = (try? GRDBSessionRepository()) ?? Self.makeInMemoryRepositoryOrCrash()
            }
            Self.seedFixtures(into: repository)
            sessionRepository = repository
            startupWarning = nil
            do {
                Self.resetUITestWorktreeDirectories()
                try Self.resetGitFixtureRepo()
                if Self.isSimulatingReviewSession {
                    try Self.resetReviewFixtureRepo()
                    Self.seedReviewFixture(into: repository)
                }
            } catch {
                preconditionFailure("UI test fixture setup failed: \(error.localizedDescription)")
            }
        } else {
            let dbPath = supportDirectory.appendingPathComponent("flotilla.sqlite")
            do {
                let repository = try GRDBSessionRepository(path: dbPath)
                sessionRepository = repository
                startupWarning = repository.recoveredFromCorruption
                    ? "The session database was damaged. Flotilla preserved a backup and started with a repaired local database."
                    : nil
            } catch {
                // Fail closed: keep a scratch DB so load paths stay empty and
                // the UI can show the warning, but refuse every mutation so
                // this launch cannot pretend sessions/projects were saved.
                let detail = error.localizedDescription
                sessionRepository = MutationBlockedSessionRepository(
                    wrapping: Self.makeInMemoryRepositoryOrCrash(),
                    detail: detail
                )
                startupWarning = "Persistent session storage is unavailable (\(detail)). Creating or changing sessions is blocked until storage works again."
            }
        }
    }

    private static func prepareIsolatedUITestCoreEnvironment(
        worktreeBaseDirectory: URL,
        locator: ExecutableLocating
    ) throws -> (config: CoreConfig, supportDir: URL, dbPath: URL) {
        let fileManager = FileManager.default
        let pid = ProcessInfo.processInfo.processIdentifier
        let env = ProcessInfo.processInfo.environment

        let coreRoot = fileManager.temporaryDirectory
            .appendingPathComponent("flotilla-uitest-core-\(pid)-\(UUID().uuidString.prefix(8))", isDirectory: true)
        let supportDir = env["FLOTILLA_SUPPORT_DIR"].map { URL(fileURLWithPath: $0, isDirectory: true) }
            ?? coreRoot.appendingPathComponent("support", isDirectory: true)
        let hookGlobalsDir = coreRoot.appendingPathComponent("hook-globals", isDirectory: true)
        let fakeHome = coreRoot.appendingPathComponent("home", isDirectory: true)
        let mockBinDir = fakeHome.appendingPathComponent(".local/bin", isDirectory: true)
        let dbPath = supportDir.appendingPathComponent("flotilla.sqlite")

        for dir in [coreRoot, supportDir, hookGlobalsDir, fakeHome, mockBinDir] {
            try fileManager.createDirectory(at: dir, withIntermediateDirectories: true)
        }

        let mockScript = """
        #!/bin/sh
        for arg in "$@"; do
          case "$arg" in
            --version|-v|-V) echo "1.0.0-mock"; exit 0 ;;
          esac
        done
        stty -ixon 2>/dev/null || true
        echo "Mock agent ready"
        exec /bin/cat
        """
        for tool in ["claude", "codex", "opencode", "agy", "cursor-agent"] {
            let toolURL = mockBinDir.appendingPathComponent(tool)
            try mockScript.write(to: toolURL, atomically: true, encoding: .utf8)
            try fileManager.setAttributes([.posixPermissions: 0o755], ofItemAtPath: toolURL.path)
        }

        let socketName = env["FLOTILLA_TMUX_SOCKET"] ?? "flotilla-uitest-\(pid)"
        setenv("FLOTILLA_SUPPORT_DIR", supportDir.path, 1)
        setenv("FLOTILLA_TMUX_SOCKET", socketName, 1)
        setenv("FLOTILLA_TMUX_TEST_MODE", "1", 1)
        setenv("HOME", fakeHome.path, 1)

        var baseEnvironment = env
        let existingPath = env["PATH"] ?? "/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin"
        baseEnvironment["PATH"] = "\(mockBinDir.path):\(existingPath)"
        baseEnvironment["HOME"] = fakeHome.path
        baseEnvironment["FLOTILLA_SUPPORT_DIR"] = supportDir.path
        baseEnvironment["FLOTILLA_TMUX_SOCKET"] = socketName
        baseEnvironment["FLOTILLA_TMUX_TEST_MODE"] = "1"

        let tmuxConfig = TmuxSessionWrapping.defaultConfiguration(
            supportDirectory: supportDir,
            socketName: socketName,
            fallbackIfUnavailable: true
        ).ffi

        let config = CoreConfig(
            dbPath: dbPath.path,
            settingsPath: nil,
            supportDir: supportDir.path,
            defaultWorktreeDir: worktreeBaseDirectory.path,
            tmux: tmuxConfig,
            tmuxExecutable: locator.locate("tmux")?.path,
            gitExecutable: locator.locate("git")?.path,
            hookGlobalPaths: HookGlobalConfigPaths(
                antigravityGlobalHooksFile: hookGlobalsDir.appendingPathComponent("antigravity-hooks.json").path,
                cursorGlobalHooksFile: hookGlobalsDir.appendingPathComponent("cursor-hooks.json").path,
                opencodeGlobalPluginsDir: hookGlobalsDir.appendingPathComponent("opencode-plugins").path
            ),
            hostName: "Flotilla UITest",
            hostBundleIdentifier: Bundle.main.bundleIdentifier,
            baseEnvironment: baseEnvironment
        )
        return (config, supportDir, dbPath)
    }

    private static func resetUITestWorktreeDirectories() {
        let fileManager = FileManager.default
        for path in [uiTestWorktreeBasePath, URL(fileURLWithPath: "/tmp/flotilla-custom-worktrees")] {
            try? fileManager.removeItem(at: path)
            try? fileManager.createDirectory(at: path, withIntermediateDirectories: true)
        }
    }

    /// `UI_TESTING_SIMULATE_REVIEW_SESSION=1`: seed a Ready-for-Review session
    /// over a repository that already has changes to look at.
    ///
    /// Its own checkout rather than an addition to the shared fixture repo:
    /// the diff panel and file-browser tests assert against that repo's
    /// contents, and a review needs uncommitted edits, a committed change, and
    /// an untracked file, all of which would move those assertions.
    static let uiTestReviewProjectPath = URL(fileURLWithPath: "/tmp/flotilla-uitest-review")

    private static var isSimulatingReviewSession: Bool {
        ProcessInfo.processInfo.environment["UI_TESTING_SIMULATE_REVIEW_SESSION"] == "1"
    }

    /// The review fixture's session title, shared with the UI tests so a
    /// rename is a compile error there rather than a silent miss.
    static let uiTestReviewSessionTitle = "Retry the uploader"

    private static func resetReviewFixtureRepo() throws {
        let path = uiTestReviewProjectPath
        let fileManager = FileManager.default
        if fileManager.fileExists(atPath: path.path) {
            try fileManager.removeItem(at: path)
        }
        try fileManager.createDirectory(at: path, withIntermediateDirectories: true)

        func write(_ contents: String, to relativePath: String) throws {
            let fileURL = path.appendingPathComponent(relativePath)
            try fileManager.createDirectory(
                at: fileURL.deletingLastPathComponent(),
                withIntermediateDirectories: true
            )
            try contents.write(to: fileURL, atomically: true, encoding: .utf8)
        }

        try runGit(["init", "-b", "main"], at: path)

        // The committed baseline every working-tree change below is measured
        // against.
        try write(ReviewFixture.committedUploader, to: "Uploader.swift")
        try write(ReviewFixture.committedHTTPClient, to: "Sources/Networking/HTTPClient.swift")
        try write(ReviewFixture.committedUploadTask, to: "Sources/Models/UploadTask.swift")
        try write(ReviewFixture.committedUploadChunk, to: "Sources/Models/UploadChunk.swift")
        try write(ReviewFixture.committedTests, to: "Tests/UploaderTests.swift")
        try write("# Uploader\n\nUploads session artefacts.\n", to: "README.md")
        try write("{\n  \"maxChunkBytes\": 1048576,\n  \"maxRetries\": 3,\n  \"backoffSeconds\": 2\n}\n", to: "config/limits.json")
        try runGit(["add", "."], at: path)
        try runGit(
            ["-c", "user.name=Flotilla UITests", "-c", "user.email=uitests@example.com", "commit", "-m", "init"],
            at: path
        )

        // Working-tree changes, left uncommitted so both review scopes show
        // them: the branch scope diffs the working tree against the merge
        // base, the uncommitted scope against HEAD. Deliberately a spread of
        // change kinds — a multi-hunk rewrite carrying an over-long line (so
        // Side by Side wrapping has something to wrap), a two-hunk modify, a
        // delete, a rename, a new untracked file, and smaller doc/config
        // edits.
        try write(ReviewFixture.workingUploader, to: "Uploader.swift")
        try write(ReviewFixture.workingHTTPClient, to: "Sources/Networking/HTTPClient.swift")
        try fileManager.removeItem(at: path.appendingPathComponent("Sources/Models/UploadTask.swift"))
        try fileManager.removeItem(at: path.appendingPathComponent("Sources/Models/UploadChunk.swift"))
        try write(ReviewFixture.workingChunk, to: "Sources/Models/Chunk.swift")
        try write(ReviewFixture.workingTests, to: "Tests/UploaderTests.swift")
        try write(ReviewFixture.workingRetryPolicy, to: "Sources/Networking/RetryPolicy.swift")
        try write("# Uploader\n\nUploads session artefacts, retrying automatically on flaky networks.\n", to: "README.md")
        try write("{\n  \"maxChunkBytes\": 2097152,\n  \"maxRetries\": 6,\n  \"backoffSeconds\": 1\n}\n", to: "config/limits.json")
        try write("Untracked notes\n\n- check the backoff jitter distribution\n- confirm the checksum header is lower-cased\n", to: "NOTES.md")
    }

    private static func seedReviewFixture(into repository: SessionRepository) {
        let project = Project(name: "Uploader", rootPath: uiTestReviewProjectPath)
        try? repository.save(project)
        try? repository.save(Session(
            title: uiTestReviewSessionTitle,
            goal: "Retry failed uploads on flaky networks",
            agent: .claudeCode,
            projectID: project.id,
            workingDirectory: project.rootPath,
            status: .readyForReview
        ))
    }

    private static func resetGitFixtureRepo() throws {
        let path = uiTestFixtureProjectPath
        let fileManager = FileManager.default
        if fileManager.fileExists(atPath: path.path) {
            try fileManager.removeItem(at: path)
        }
        try fileManager.createDirectory(at: path, withIntermediateDirectories: true)

        try runGit(["init", "-b", "main"], at: path)
        try "# Fixture\n".write(to: path.appendingPathComponent("README.md"), atomically: true, encoding: .utf8)
        try "# Fixture Rules\n\nBe concise.\n".write(to: path.appendingPathComponent("CLAUDE.md"), atomically: true, encoding: .utf8)
        try runGit(["add", "README.md", "CLAUDE.md"], at: path)
        try runGit(["-c", "user.name=Flotilla UITests", "-c", "user.email=uitests@example.com", "commit", "-m", "init"], at: path)

        // A real registered worktree, not a bare directory: deleting a session
        // refuses to remove a folder git doesn't know as a worktree.
        try? fileManager.removeItem(at: uiTestFixtureWorktreePath)
        try runGit(["worktree", "add", "-b", "flotilla/fix-login-bug", uiTestFixtureWorktreePath.path], at: path)
    }

    private static func runGit(_ arguments: [String], at path: URL) throws {
        let process = ChildProcessEnvironment.makeProcess()
        process.executableURL = URL(fileURLWithPath: "/usr/bin/env")
        process.arguments = ["git"] + arguments
        process.currentDirectoryURL = path
        process.standardOutput = FileHandle.nullDevice
        let errorPipe = Pipe()
        process.standardError = errorPipe
        try process.run()
        process.waitUntilExit()
        guard process.terminationStatus == 0 else {
            let data = errorPipe.fileHandleForReading.readDataToEndOfFile()
            let stderr = String(decoding: data, as: UTF8.self)
                .trimmingCharacters(in: .whitespacesAndNewlines)
            throw UITestFixtureError.gitFailed(arguments: arguments, status: process.terminationStatus, stderr: stderr)
        }
    }

    private enum UITestFixtureError: LocalizedError {
        case gitFailed(arguments: [String], status: Int32, stderr: String)

        var errorDescription: String? {
            switch self {
            case let .gitFailed(arguments, status, stderr):
                let detail = stderr.isEmpty ? "no error output" : stderr
                return "git \(arguments.joined(separator: " ")) exited with code \(status): \(detail)"
            }
        }
    }

    private static func makeInMemoryRepositoryOrCrash() -> GRDBSessionRepository {
        try! GRDBSessionRepository()
    }

    private static func seedFixtures(into repository: SessionRepository) {
        // Every project-scoped fixture must reference the real disposable Git
        // checkout prepared by `resetGitFixtureRepo()`. Pointing seeded
        // sessions at a placeholder directory made branch, diff, file, and
        // rule UI exercise different filesystems and hid integration bugs.
        let project = Project(name: "Flotilla", rootPath: uiTestFixtureProjectPath)
        try? repository.save(project)

        try? repository.save(Session(
            title: "Fix login bug",
            goal: "Users can't log in on Safari",
            agent: .claudeCode,
            projectID: project.id,
            workingDirectory: project.rootPath,
            worktree: WorktreeInfo(
                branchName: "flotilla/fix-login-bug",
                worktreePath: uiTestFixtureWorktreePath,
                baseCheckoutPath: project.rootPath
            ),
            status: .working
        ))
        try? repository.save(Session(
            title: "Refactor sidebar",
            goal: "Simplify the sidebar view hierarchy",
            agent: .codexCLI,
            projectID: project.id,
            workingDirectory: project.rootPath
        ))
        try? repository.save(Session(
            title: "Autonomous workflow loop",
            goal: "Implement multi-agent task delegation and verification",
            agent: .antigravity,
            projectID: project.id,
            workingDirectory: project.rootPath,
            status: .working
        ))
        try? repository.save(Session(
            title: "Build pipeline error",
            goal: "Investigate CI runner crash on macOS 15",
            agent: .claudeCode,
            projectID: project.id,
            workingDirectory: project.rootPath,
            status: .crashed
        ))
        try? repository.save(Session(
            title: "General chat",
            goal: "Ask about SwiftUI animation timing",
            agent: .openCode,
            projectID: nil,
            workingDirectory: FileManager.default.temporaryDirectory,
            status: .waitingForInput
        ))
        try? repository.save(Session(
            title: "Code review assistant",
            goal: "Analyze git diff for performance bottlenecks",
            agent: .antigravity,
            projectID: nil,
            workingDirectory: FileManager.default.temporaryDirectory,
            status: .readyForReview
        ))
    }
}
