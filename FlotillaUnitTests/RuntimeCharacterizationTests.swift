import Darwin
import Foundation
import GitKit
import ProcessKit
import XCTest
@testable import Flotilla

/// R0 characterization and bug-reproduction tests (`docs/rust-core-runtime.md`).
///
/// Pins current Swift tmux argv, script generation, and probe parsing as golden
/// fixtures in `RuntimeFixtures/tmux-matrix.json`, and reproduces B1, B3, and B6
/// before R1–R3 fix them in Rust.
final class RuntimeCharacterizationTests: XCTestCase {
    private static let fixturesDir: URL = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent()
        .appendingPathComponent("RuntimeFixtures", isDirectory: true)

    private struct TmuxMatrix: Codable, Equatable {
        struct WrapCase: Codable, Equatable {
            let name: String
            let hasTmux: Bool
            let hasConfigFile: Bool
            let arguments: [String]
            let environment: [String: String]
            let workingDirectory: String
            let sessionID: String
            let expectedExecutable: String
            let expectedArguments: [String]
            let expectedEnvironment: [String: String]
            let launchScriptContent: String?
        }

        struct ProbeArgv: Codable, Equatable {
            let name: String
            let arguments: [String]
            let stdinUTF8: String?
        }

        struct PaneExitCase: Codable, Equatable {
            let line: String
            let kind: String?
            let value: String?
            let summary: String?
            let succeeded: Bool?
        }

        let socketName: String
        let deadPaneBanner: String
        let configurationFileContents: String
        let globalOptions: [[String]]
        let submitSettleDelayMs: Int
        let stabilizationMarkers: [String]
        let wrapCases: [WrapCase]
        let probeArgvs: [ProbeArgv]
        let paneExitCases: [PaneExitCase]
        let serverWedgeVerdicts: [String: Bool]
    }

    @MainActor
    func testTmuxMatrixFixtures() async throws {
        let matrixURL = Self.fixturesDir.appendingPathComponent("tmux-matrix.json")
        let shouldRecord = ProcessInfo.processInfo.environment["FLOTILLA_RECORD_RUNTIME_FIXTURES"] == "1"

        let sessionID = UUID(uuidString: "11111111-2222-3333-4444-555555555555")!
        let sessionName = TmuxSessionWrapping.sessionName(for: sessionID)
        let supportDir = FileManager.default.temporaryDirectory
            .appendingPathComponent("flotilla-r0-support-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: supportDir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: supportDir) }

        let fixedSupportPlaceholder = "/SUPPORT"
        let activeSocketName = TmuxSessionWrapping.socketName
        let normalizeArg: (String) -> String = { raw in
            raw
                .replacingOccurrences(of: supportDir.path, with: fixedSupportPlaceholder)
                .replacingOccurrences(of: activeSocketName, with: "<SOCKET>")
        }

        let agentURL = URL(fileURLWithPath: "/usr/local/bin/claude")
        let tmuxURL = URL(fileURLWithPath: "/opt/homebrew/bin/tmux")
        let configURL = URL(fileURLWithPath: "/SUPPORT/tmux.conf")
        let cwdURL = URL(fileURLWithPath: "/tmp/project")

        let contaminatedEnv: [String: String] = [
            "PATH": "/usr/bin:/bin",
            "TERM": "dumb",
            "TMUX": "/tmp/tmux-501/default,123,0",
            "TMUX_PANE": "%0",
            "DYLD_INSERT_LIBRARIES": "/Applications/Xcode.app/libViewDebuggerSupport.dylib",
            "SWIFTUI_VIEW_DEBUG": "1",
            "__CFBundleIdentifier": "com.niclassslua.flotilla",
        ]

        let cleanEnv: [String: String] = [
            "PATH": "/usr/bin:/bin",
            "CUSTOM_VAR": "abc",
            "TMUX": "old",
            "TMUX_PANE": "%1",
            "__CFBundleIdentifier": "com.niclassslua.flotilla",
        ]

        let longTrickyArgs = [
            "plain",
            "it's a 'quoted' value",
            "`echo injected`",
            "$(echo injected)",
            "a; rm -rf /tmp/should-not-run; b",
            "pipe | to | somewhere & background",
            "multi\nline\nvalue",
            String(repeating: "B", count: 9000),
        ]

        let wrapInputs: [(String, Bool, Bool, [String], [String: String])] = [
            ("tmux-unavailable-sanitized", false, false, ["--print", "hello"], contaminatedEnv),
            ("tmux-inline-clean-no-config", true, false, ["--effort", "medium"], cleanEnv),
            ("tmux-inline-config-contaminated", true, true, ["--model", "sonnet"], contaminatedEnv),
            ("tmux-launch-script-tricky-long", true, true, longTrickyArgs, contaminatedEnv),
        ]

        var wrapCases: [TmuxMatrix.WrapCase] = []
        for (name, hasTmux, hasConfig, args, env) in wrapInputs {
            let scriptFile = supportDir.appendingPathComponent("launch-\(sessionID.uuidString).sh")
            try? FileManager.default.removeItem(at: scriptFile)

            let launched = TmuxSessionWrapping.wrap(
                agentExecutable: agentURL,
                arguments: args,
                environment: env,
                workingDirectory: cwdURL,
                sessionID: sessionID,
                tmuxExecutable: hasTmux ? tmuxURL : nil,
                configurationFile: hasConfig ? configURL : nil,
                supportDirectory: supportDir
            )

            let scriptContent = try? String(contentsOf: scriptFile, encoding: .utf8)
            wrapCases.append(.init(
                name: name,
                hasTmux: hasTmux,
                hasConfigFile: hasConfig,
                arguments: args,
                environment: env,
                workingDirectory: cwdURL.path,
                sessionID: sessionID.uuidString,
                expectedExecutable: launched.executable.path,
                expectedArguments: launched.arguments.map(normalizeArg),
                expectedEnvironment: launched.environment,
                launchScriptContent: scriptContent
            ))
        }

        // Capture actual argv from the real ProcessTmux* types using a recording fake tmux script.
        let fakeTmuxDir = supportDir.appendingPathComponent("fake-tmux", isDirectory: true)
        try FileManager.default.createDirectory(at: fakeTmuxDir, withIntermediateDirectories: true)
        let logFile = fakeTmuxDir.appendingPathComponent("invocations.log")
        let fakeTmux = fakeTmuxDir.appendingPathComponent("tmux")
        let fakeTmuxScript = """
        #!/bin/sh
        LOG="\(logFile.path)"
        {
          printf 'ARGV:'
          for a in "$@"; do
            printf '%s\\037' "$a"
          done
          printf '\\n'
        } >> "$LOG"
        for a in "$@"; do
          case "$a" in
            list-clients)
              if echo "$@" | grep -q "client_width"; then
                echo "120x40"
              else
                echo "/dev/ttys001"
              fi
              exit 0
              ;;
            display-message)
              if echo "$@" | grep -q "#{pid}"; then
                echo "42424"
              else
                echo "1 0 "
              fi
              exit 0
              ;;
            list-sessions)
              echo "\(sessionName)"
              exit 0
              ;;
            capture-pane)
              echo "❯ "
              exit 0
              ;;
            load-buffer)
              STDIN_B64=$(base64 | tr -d '\\n')
              printf 'STDIN_B64:%s\\n' "$STDIN_B64" >> "$LOG"
              exit 0
              ;;
          esac
        done
        exit 0
        """
        try Data(fakeTmuxScript.utf8).write(to: fakeTmux)
        try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: fakeTmux.path)

        // Ensure socket file exists so probes gated on socket file presence actually execute.
        let tmpDir = fakeTmuxDir.appendingPathComponent("tmux-sock-dir", isDirectory: true)
        let socketDir = tmpDir.appendingPathComponent("tmux-\(getuid())", isDirectory: true)
        try FileManager.default.createDirectory(at: socketDir, withIntermediateDirectories: true)
        let socketFile = socketDir.appendingPathComponent(TmuxSessionWrapping.socketName)
        FileManager.default.createFile(atPath: socketFile.path, contents: Data())
        let previousTmpDir = getenv("TMUX_TMPDIR").map { String(cString: $0) }
        setenv("TMUX_TMPDIR", tmpDir.path, 1)
        defer {
            if let previousTmpDir {
                setenv("TMUX_TMPDIR", previousTmpDir, 1)
            } else {
                unsetenv("TMUX_TMPDIR")
            }
        }

        let clientProbe = ProcessTmuxClientProbe()
        let size = clientProbe.clientSize(sessionNamed: sessionName, tmuxExecutable: fakeTmux)
        XCTAssertEqual(size, PTYSize(cols: 120, rows: 40))
        clientProbe.refreshClient(sessionNamed: sessionName, tmuxExecutable: fakeTmux)
        let dead = ProcessTmuxPaneProbe().deadPaneExit(sessionNamed: sessionName, tmuxExecutable: fakeTmux)
        XCTAssertEqual(dead, .status(0))
        let terminator = ProcessTmuxSessionTerminator()
        let listed = terminator.listSessions(tmuxExecutable: fakeTmux)
        XCTAssertEqual(listed, [sessionName])
        XCTAssertTrue(terminator.killSession(named: sessionName, tmuxExecutable: fakeTmux))
        XCTAssertTrue(ProcessTmuxServerProbe().serverIsUsable(tmuxExecutable: fakeTmux))
        XCTAssertEqual(TmuxServerSupervisor.serverPID(tmuxExecutable: fakeTmux), 42424)
        let captured = ProcessTmuxPaneCapture().capturePane(sessionNamed: sessionName, tmuxExecutable: fakeTmux)
        XCTAssertEqual(captured, "❯ \n")

        let deliverer = ProcessTmuxGoalDeliverer()
        try deliverer.deliverGoal("single line goal", toSessionNamed: sessionName, tmuxExecutable: fakeTmux)
        try deliverer.deliverGoal("line one\nline two", toSessionNamed: sessionName, tmuxExecutable: fakeTmux)

        let rawLog = try String(contentsOf: logFile, encoding: .utf8)
        let loggedLines = rawLog.split(separator: "\n", omittingEmptySubsequences: true).map(String.init)
        var probeArgvs: [TmuxMatrix.ProbeArgv] = []
        var pendingArgv: [String]?
        var idx = 0
        for line in loggedLines {
            if line.hasPrefix("ARGV:") {
                if let prev = pendingArgv {
                    probeArgvs.append(.init(name: "call-\(idx)", arguments: prev, stdinUTF8: nil))
                    idx += 1
                }
                let payload = String(line.dropFirst("ARGV:".count))
                var args = payload.split(separator: "\u{1f}", omittingEmptySubsequences: false).map(String.init)
                if args.last == "" { args.removeLast() }
                // Normalize UUID buffer names and per-process test socket names.
                args = args.map { arg in
                    if arg.hasPrefix("flotilla-paste-") {
                        return "flotilla-paste-<UUID>"
                    }
                    return normalizeArg(arg)
                }
                pendingArgv = args
            } else if line.hasPrefix("STDIN_B64:"), let prev = pendingArgv {
                let b64 = String(line.dropFirst("STDIN_B64:".count))
                let decoded = Data(base64Encoded: b64).map { String(decoding: $0, as: UTF8.self) }
                probeArgvs.append(.init(
                    name: "call-\(idx)",
                    arguments: prev,
                    stdinUTF8: decoded
                ))
                idx += 1
                pendingArgv = nil
            }
        }
        if let prev = pendingArgv {
            probeArgvs.append(.init(name: "call-\(idx)", arguments: prev, stdinUTF8: nil))
        }

        let paneExitInputs = ["0  ", "1 0 ", "1 42 ", "1 137 kill", "1 9 9", "1  ", "garbage"]
        let paneExitCases: [TmuxMatrix.PaneExitCase] = paneExitInputs.map { line in
            switch TmuxPaneExit(paneStateLine: line) {
            case nil:
                return .init(line: line, kind: nil, value: nil, summary: nil, succeeded: nil)
            case .status(let code):
                return .init(line: line, kind: "status", value: "\(code)", summary: TmuxPaneExit.status(code).summary, succeeded: true && code == 0)
            case .signal(let sig):
                return .init(line: line, kind: "signal", value: sig, summary: TmuxPaneExit.signal(sig).summary, succeeded: false)
            }
        }

        let matrix = TmuxMatrix(
            socketName: "<SOCKET>",
            deadPaneBanner: TmuxSessionWrapping.deadPaneBanner,
            configurationFileContents: TmuxSessionWrapping.configurationFileContents(),
            globalOptions: TmuxSessionWrapping.globalOptions,
            submitSettleDelayMs: Int((ProcessTmuxGoalDeliverer.submitSettleDelay * 1000).rounded()),
            stabilizationMarkers: [
                "❯",
                "> ",
                "cwd:",
                "? for help",
                "What would you like",
                "→ Add a follow-up",
                "→ Plan, search",
                "→ Tell the agent what to do instead",
                "→ Describe how to revise the plan",
            ],
            wrapCases: wrapCases,
            probeArgvs: probeArgvs,
            paneExitCases: paneExitCases,
            serverWedgeVerdicts: [
                "server exited unexpectedly": false,
                "lost server": false,
                "protocol version mismatch": false,
                "no server running": true,
                "": true,
            ]
        )

        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        if shouldRecord {
            try FileManager.default.createDirectory(at: Self.fixturesDir, withIntermediateDirectories: true)
            let data = try encoder.encode(matrix)
            try data.write(to: matrixURL, options: .atomic)
        } else {
            let expectedData = try Data(contentsOf: matrixURL)
            let expected = try JSONDecoder().decode(TmuxMatrix.self, from: expectedData)
            XCTAssertEqual(matrix, expected)
        }
    }

    // MARK: - Bug reproductions (R0)

    /// B1 fix: `ProcessCommandRunner` delegates to Rust `run_command`, which
    /// runs the child in its own process group and kills the group on timeout.
    func testB1Fix_TimeoutKillsGrandchildProcessGroup() async throws {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("flotilla-b1-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        let pidFile = dir.appendingPathComponent("child.pid")
        defer {
            if let raw = try? String(contentsOf: pidFile, encoding: .utf8),
               let pid = pid_t(raw.trimmingCharacters(in: .whitespacesAndNewlines)),
               pid > 0 {
                kill(pid, SIGKILL)
            }
            try? FileManager.default.removeItem(at: dir)
        }

        do {
            _ = try await ProcessCommandRunner(timeout: 0.35).run(
                ["-c", "sleep 10 & echo $! > '\(pidFile.path)'; sleep 10"],
                executable: URL(fileURLWithPath: "/bin/sh"),
                workingDirectory: dir
            )
            XCTFail("expected timeout")
        } catch is CommandTimeoutError {
            // Expected timeout
        }

        let raw = try String(contentsOf: pidFile, encoding: .utf8)
        let orphanPID = try XCTUnwrap(pid_t(raw.trimmingCharacters(in: .whitespacesAndNewlines)))
        try await Task.sleep(for: .milliseconds(50))
        XCTAssertNotEqual(kill(orphanPID, 0), 0, "B1 fix: grandchild must be terminated with its process group")
    }

    /// B3 & B8 fix: `GitService.createWorktree` checks branch existence before
    /// `worktree add` and pins git's locale, so a German locale neither
    /// force-deletes a pre-existing branch nor reports exit code -1.
    func testB3AndB8Fix_GermanLocaleDoesNotDeletePreexistingBranchAndKeepsExitCode() async throws {
        let homebrewGit = URL(fileURLWithPath: "/opt/homebrew/bin/git")
        guard FileManager.default.isExecutableFile(atPath: homebrewGit.path) else {
            throw XCTSkip("Requires localized git at /opt/homebrew/bin/git")
        }

        let root = FileManager.default.temporaryDirectory
            .appendingPathComponent("flotilla-b3-\(UUID().uuidString)", isDirectory: true)
        let repo = root.appendingPathComponent("repo")
        let wt = root.appendingPathComponent("wt")
        try FileManager.default.createDirectory(at: repo, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: root) }

        let env = [
            "GIT_TERMINAL_PROMPT": "0",
            "GIT_CONFIG_COUNT": "1",
            "GIT_CONFIG_KEY_0": "core.hooksPath",
            "GIT_CONFIG_VALUE_0": "/dev/null",
            "LC_ALL": "de_DE.UTF-8",
            "LANGUAGE": "de_DE:de",
        ]
        let runner = ProcessCommandRunner(environmentOverrides: env)
        let service = GitService(runner: runner, gitExecutable: homebrewGit)

        _ = try await runner.run(["init", "-b", "main"], executable: homebrewGit, workingDirectory: repo)
        try "hi\n".write(to: repo.appendingPathComponent("README.md"), atomically: true, encoding: .utf8)
        _ = try await runner.run(["add", "README.md"], executable: homebrewGit, workingDirectory: repo)
        _ = try await runner.run(
            ["-c", "user.name=Test", "-c", "user.email=t@e.com", "commit", "-m", "init"],
            executable: homebrewGit,
            workingDirectory: repo
        )
        _ = try await runner.run(["branch", "existing"], executable: homebrewGit, workingDirectory: repo)

        do {
            _ = try await service.createWorktree(basePath: repo, branch: "existing", destination: wt)
            XCTFail("expected branchAlreadyExists")
        } catch GitServiceError.branchAlreadyExists(let branch) {
            XCTAssertEqual(branch, "existing")
        }

        let check = try await runner.run(["branch", "--list", "existing"], executable: homebrewGit, workingDirectory: repo)
        XCTAssertEqual(check.stdout.trimmingCharacters(in: .whitespacesAndNewlines), "existing")
    }

    /// B6 fix: `ProcessTmuxPaneProbe` delegates to Rust `tmux_dead_pane_exit`,
    /// which enforces a 2s bounded timeout and kills the timed-out process group.
    func testB6Fix_TmuxProbesTimeOutAgainstSlowOrWedgedProcess() throws {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("flotilla-b6-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }

        let slowTmux = dir.appendingPathComponent("tmux")
        try Data("#!/bin/sh\nsleep 10\nexit 0\n".utf8).write(to: slowTmux)
        try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: slowTmux.path)

        let start = Date()
        let result = ProcessTmuxPaneProbe().deadPaneExit(sessionNamed: "flotilla-test", tmuxExecutable: slowTmux)
        let elapsed = Date().timeIntervalSince(start)
        XCTAssertNil(result)
        XCTAssertLessThan(elapsed, 4.0, "B6 fix: deadPaneExit must time out in ~2s instead of waiting 10s")
    }
}
