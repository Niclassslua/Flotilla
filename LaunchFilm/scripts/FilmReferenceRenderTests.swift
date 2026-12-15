// Throwaway: renders real app views to PNGs as references for the launch film (LaunchFilm/README.md).
@testable import Flotilla
import AppKit
import DesignSystem
import GitKit
import ProcessKit
import SessionKit
import SettingsKit
import SwiftUI
import XCTest

struct FilmGitService: GitServiceProtocol {
    func currentBranch(at repoPath: URL) async throws -> String { "main" }
    func status(at repoPath: URL) async throws -> GitStatus { GitStatus(entries: []) }
    func diff(at repoPath: URL, staged: Bool) async throws -> [FileDiff] { [] }
    func diffStat(at repoPath: URL) async throws -> GitDiffStat {
        GitDiffStat(additions: 128, deletions: 34)
    }
    func fileChurn(at repoPath: URL, since: Date) async throws -> [String: Int] {
        ["AppStore.swift": 23, "ActivityChartWidgets.swift": 17, "webhooks.ts": 11]
    }
    func listWorktrees(at repoPath: URL) async throws -> [GitWorktree] { [] }
    func createWorktree(basePath: URL, branch: String, destination: URL) async throws -> GitWorktree {
        GitWorktree(branch: branch, path: destination, isMainWorktree: false)
    }
    func removeWorktree(at path: URL, in repoPath: URL, branch: String, deleteBranch: Bool) async throws {}
    func stage(paths: [String], at repoPath: URL) async throws {}
    func unstage(paths: [String], at repoPath: URL) async throws {}
    func discard(paths: [String], at repoPath: URL) async throws {}
    func commit(message: String, at repoPath: URL) async throws {}
    func push(branch: String, at repoPath: URL) async throws {}
    func fetch(at repoPath: URL) async throws {}

    func log(at repoPath: URL, ref: String?, skip: Int, maxCount: Int) async throws -> [GitCommit] {
        guard skip < Self.history.count else { return [] }
        return Array(Self.history[skip..<min(skip + maxCount, Self.history.count)])
    }

    func commitDetail(sha: String, at repoPath: URL) async throws -> GitCommitDetail {
        guard let commit = Self.history.first(where: { $0.sha == sha }) else {
            throw GitServiceError.commitNotFound(sha)
        }
        return GitCommitDetail(commit: commit, files: [])
    }

    func unpushedSHAs(at repoPath: URL, ref: String?) async throws -> Set<String> {
        let n = ["api-server": 2, "web": 1, "cli": 0, "ios-app": 3, "infra": 0][repoPath.lastPathComponent] ?? 0
        return Set(Self.history.prefix(n).map(\.sha))
    }

    func remoteURL(at repoPath: URL) async throws -> String? {
        "git@github.com:Niclassslua/Flotilla.git"
    }

    /// Attributes the two newest preview commits to a session's branch, so
    /// previews exercise the agent-attribution row rather than only the
    /// plain-author fallback.
    func currentHooksPath(at repoPath: URL) async throws -> String { ".git/hooks" }

    func commitsOnBranch(_ branch: String, notOn base: String, at repoPath: URL) async throws -> Set<String> {
        Set(Self.history.prefix(2).map(\.sha))
    }

    func logGraph(at repoPath: URL, skip: Int, maxCount: Int) async throws -> [GitCommit] {
        Array(Self.history.dropFirst(skip).prefix(maxCount))
    }

    func branches(at repoPath: URL) async throws -> [GitBranch] {
        [
            GitBranch(name: "main", isCurrent: true, isRemote: false, tipSHA: Self.history.first?.sha ?? "main"),
            GitBranch(name: "origin/main", isCurrent: false, isRemote: true, tipSHA: Self.history.first?.sha ?? "main")
        ]
    }

    func defaultBranch(at repoPath: URL) async throws -> String { "main" }

    func changesCompared(to base: String, at repoPath: URL) async throws -> [GitCommitFileChange] {
        []
    }
    func uncommittedChanges(at repoPath: URL) async throws -> [GitCommitFileChange] { [] }

    func checkout(branch: String, at repoPath: URL) async throws {}
    func createAndCheckoutBranch(named branch: String, at repoPath: URL) async throws {}
    func deleteBranch(_ branch: String, force: Bool, at repoPath: URL) async throws {}
    func isBranchMerged(_ branch: String, into base: String, at repoPath: URL) async throws -> Bool { true }


    /// A year of history: mostly agents (by trailer), some by you, busier on weekdays and afternoons.
    static let history: [GitCommit] = {
        var out: [GitCommit] = []
        var seed: UInt64 = 42
        func rnd() -> Double { seed = seed &* 6364136223846793005 &+ 1442695040888963407; return Double(seed >> 33) / Double(1 << 31) }
        let cal = Calendar.current
        let today = cal.startOfDay(for: .now)
        for day in 0..<364 {
            let date = cal.date(byAdding: .day, value: -day, to: today)!
            let weekday = cal.component(.weekday, from: date)
            let busy = (weekday == 1 || weekday == 7) ? 0.35 : 1.0
            let ramp = 0.4 + 0.6 * Double(364 - day) / 364
            let n = Int((rnd() * 7 * busy * ramp).rounded(.down))
            for k in 0..<n {
                let hour = [9, 10, 11, 13, 14, 15, 16, 17, 21][Int(rnd() * 9)]
                let when = date.addingTimeInterval(Double(hour) * 3600 + rnd() * 3000)
                let r = rnd()
                let agent: String? = r < 0.45 ? "claudeCode" : r < 0.72 ? "codexCLI" : r < 0.84 ? "openCode" : nil
                let adds = Int(20 + rnd() * 180), dels = Int(rnd() * 90)
                out.append(GitCommit(
                    sha: "\(day)-\(k)", shortSHA: "\(day)\(k)", parents: ["p"],
                    authorName: "Sam Rivera", authorEmail: "sam@example.com", authorDate: when,
                    committerName: "Sam Rivera", committerEmail: "sam@example.com", committerDate: when,
                    refs: [], subject: "change \(day).\(k)", body: "",
                    trailers: agent.map { ["flotilla-agent": $0] } ?? [:],
                    stat: GitDiffStat(additions: adds, deletions: dels), changedFileCount: 3))
            }
        }
        return out.sorted { $0.authorDate > $1.authorDate }
    }()
}

struct FilmGraphGitService: GitServiceProtocol {
    func currentBranch(at repoPath: URL) async throws -> String { "main" }
    func status(at repoPath: URL) async throws -> GitStatus { GitStatus(entries: []) }
    func diff(at repoPath: URL, staged: Bool) async throws -> [FileDiff] { [] }
    func diffStat(at repoPath: URL) async throws -> GitDiffStat {
        GitDiffStat(additions: 128, deletions: 34)
    }
    func fileChurn(at repoPath: URL, since: Date) async throws -> [String: Int] {
        ["AppStore.swift": 23, "ActivityChartWidgets.swift": 17, "webhooks.ts": 11]
    }
    func listWorktrees(at repoPath: URL) async throws -> [GitWorktree] { [] }
    func createWorktree(basePath: URL, branch: String, destination: URL) async throws -> GitWorktree {
        GitWorktree(branch: branch, path: destination, isMainWorktree: false)
    }
    func removeWorktree(at path: URL, in repoPath: URL, branch: String, deleteBranch: Bool) async throws {}
    func stage(paths: [String], at repoPath: URL) async throws {}
    func unstage(paths: [String], at repoPath: URL) async throws {}
    func discard(paths: [String], at repoPath: URL) async throws {}
    func commit(message: String, at repoPath: URL) async throws {}
    func push(branch: String, at repoPath: URL) async throws {}
    func fetch(at repoPath: URL) async throws {}

    func log(at repoPath: URL, ref: String?, skip: Int, maxCount: Int) async throws -> [GitCommit] {
        guard skip < Self.graph.count else { return [] }
        return Array(Self.graph[skip..<min(skip + maxCount, Self.graph.count)])
    }

    func commitDetail(sha: String, at repoPath: URL) async throws -> GitCommitDetail {
        guard let commit = Self.graph.first(where: { $0.sha == sha }) else {
            throw GitServiceError.commitNotFound(sha)
        }
        return GitCommitDetail(commit: commit, files: Self.files)
    }

    func unpushedSHAs(at repoPath: URL, ref: String?) async throws -> Set<String> {
        [Self.graph[0].sha]
    }

    func remoteURL(at repoPath: URL) async throws -> String? {
        "git@github.com:Niclassslua/Flotilla.git"
    }

    /// Attributes the two newest preview commits to a session's branch, so
    /// previews exercise the agent-attribution row rather than only the
    /// plain-author fallback.
    func currentHooksPath(at repoPath: URL) async throws -> String { ".git/hooks" }

    func commitsOnBranch(_ branch: String, notOn base: String, at repoPath: URL) async throws -> Set<String> {
        Set(Self.graph.prefix(2).map(\.sha))
    }

    func logGraph(at repoPath: URL, skip: Int, maxCount: Int) async throws -> [GitCommit] {
        Array(Self.graph.dropFirst(skip).prefix(maxCount))
    }

    func branches(at repoPath: URL) async throws -> [GitBranch] {
        [
            GitBranch(name: "main", isCurrent: true, isRemote: false, tipSHA: Self.graph[0].sha),
            GitBranch(name: "origin/main", isCurrent: false, isRemote: true, tipSHA: Self.graph[3].sha),
            GitBranch(name: "flotilla/auth-migration", isCurrent: false, isRemote: false, tipSHA: Self.graph[1].sha)
        ]
    }

    func defaultBranch(at repoPath: URL) async throws -> String { "main" }

    func changesCompared(to base: String, at repoPath: URL) async throws -> [GitCommitFileChange] {
        Self.files
    }
    func uncommittedChanges(at repoPath: URL) async throws -> [GitCommitFileChange] { [] }

    func checkout(branch: String, at repoPath: URL) async throws {}
    func createAndCheckoutBranch(named branch: String, at repoPath: URL) async throws {}
    func deleteBranch(_ branch: String, force: Bool, at repoPath: URL) async throws {}
    func isBranchMerged(_ branch: String, into base: String, at repoPath: URL) async throws -> Bool { true }


    /// api-server's recent history: two agent branches merged, one still in flight, a tag.
    static let graph: [GitCommit] = {
        func c(_ sha: String, _ subject: String, _ parents: [String], hours: Double, agent: String? = nil,
               refs: [GitCommitRef] = [], stat: (Int, Int) = (0, 0), files: Int = 0) -> GitCommit {
            let when = Date().addingTimeInterval(-hours * 3600)
            return GitCommit(
                sha: sha + String(repeating: "0", count: 40 - sha.count), shortSHA: String(sha.prefix(7)), parents: parents.map { $0 + String(repeating: "0", count: 40 - $0.count) },
                authorName: "Sam Rivera", authorEmail: "sam@example.com", authorDate: when,
                committerName: "Sam Rivera", committerEmail: "sam@example.com", committerDate: when,
                refs: refs, subject: subject, body: "", trailers: agent.map { ["flotilla-agent": $0] } ?? [:],
                stat: GitDiffStat(additions: stat.0, deletions: stat.1), changedFileCount: files)
        }
        return [
            c("a3f9c21", "Merge flotilla/rate-limiter", ["c7f2e19", "7c1e0b9"], hours: 0.1,
              refs: [GitCommitRef(name: "HEAD", kind: .head), GitCommitRef(name: "main", kind: .localBranch)]),
            c("e4d3c2b", "feat(auth): migrate sessions to opaque tokens", ["5b20c7e"], hours: 0.3, agent: "claudeCode",
              refs: [GitCommitRef(name: "flotilla/auth-migration", kind: .localBranch)], stat: (118, 64), files: 7),
            c("7c1e0b9", "feat(limiter): token-bucket limiter for the public API", ["91ab7f0"], hours: 0.5, agent: "claudeCode", stat: (42, 8), files: 3),
            c("c7f2e19", "Merge flotilla/dark-mode", ["f01b3c8", "38aa6d4"], hours: 1.2,
              refs: [GitCommitRef(name: "origin/main", kind: .remoteBranch)]),
            c("38aa6d4", "feat(web): dark mode across the dashboard", ["2d9e7a1"], hours: 1.6, agent: "codexCLI", stat: (64, 17), files: 9),
            c("91ab7f0", "test(limiter): refill and burst cases", ["f01b3c8"], hours: 2.1, agent: "claudeCode", stat: (61, 0), files: 1),
            c("5b20c7e", "refactor(auth): session store as an actor", ["0d5e1aa"], hours: 2.6, agent: "codexCLI", stat: (42, 31), files: 2),
            c("2d9e7a1", "refactor(theme): surface and canvas tokens", ["f01b3c8"], hours: 3.0, agent: "codexCLI", stat: (24, 6), files: 2),
            c("f01b3c8", "docs: the hooks pipeline", ["0d5e1aa"], hours: 4.5, stat: (88, 4), files: 1),
            c("0d5e1aa", "ci: cache the toolchain between runs", ["b9e4d51"], hours: 7, agent: "openCode", stat: (9, 2), files: 1),
            c("b9e4d51", "Release 2.3.0", ["6a1c0f2"], hours: 26, refs: [GitCommitRef(name: "v2.3.0", kind: .tag)], stat: (4, 4), files: 2),
            c("6a1c0f2", "fix(api): retry idempotent requests once", ["3e8b7d0"], hours: 30, agent: "claudeCode", stat: (31, 5), files: 2),
            c("3e8b7d0", "feat(api): pagination cursors", ["1f4a9c3"], hours: 50, agent: "codexCLI", stat: (140, 22), files: 6),
        ]
    }()

    static let files: [GitCommitFileChange] = [
        GitCommitFileChange(path: "src/limiter.ts", kind: .added, hunks: [FileDiffHunk(header: "@@ -0,0 +1,42 @@", lines: ["+export class TokenBucket {"])]),
        GitCommitFileChange(path: "src/routes/index.ts", kind: .modified, hunks: [FileDiffHunk(header: "@@ -12,6 +12,9 @@", lines: ["+app.use(limit)"])]),
        GitCommitFileChange(path: "test/limiter.test.ts", kind: .modified, hunks: [FileDiffHunk(header: "@@ -1,3 +1,8 @@", lines: ["+it(\"refills\")"])]),
    ]
}

@MainActor
final class FilmReferenceRenderTests: XCTestCase {
    static let projects: [Project] = ["api-server", "web", "cli", "ios-app", "infra"].enumerated().map { i, name in
        Project(id: UUID(uuidString: "F11A0000-0000-4000-A000-00000000000\(i)")!, name: name,
                rootPath: URL(fileURLWithPath: NSHomeDirectory()).appendingPathComponent("Developer/\(name)"))
    }

    static var sessions: [Session] {
        let rows: [(String, Int, AgentKind, SessionStatus, String, Int)] = [
            ("Rate limiter", 0, .claudeCode, .readyForReview, "flotilla/rate-limiter", 2),
            ("Auth migration", 0, .claudeCode, .waitingForInput, "flotilla/auth-migration", 1),
            ("Dark mode", 1, .codexCLI, .working, "flotilla/dark-mode", 3),
            ("Repeated flags", 2, .openCode, .readyForReview, "flotilla/repeat-flags", 9),
            ("Widget refresh", 3, .claudeCode, .working, "flotilla/widget-refresh", 4),
            ("CI cache", 4, .codexCLI, .working, "flotilla/ci-cache", 6),
        ]
        return rows.map { title, p, agent, status, branch, minutes in
            let root = projects[p].rootPath
            return Session(
                id: UUID(), title: title, goal: title, agent: agent, model: nil, effort: nil,
                projectID: projects[p].id, workingDirectory: root,
                worktree: WorktreeInfo(branchName: branch, worktreePath: root.appendingPathComponent(".worktrees/\(branch)"), baseCheckoutPath: root),
                status: status, kanbanColumnID: nil, workflowStage: nil, terminalScrollback: Data(),
                createdAt: Date().addingTimeInterval(-Double(minutes) * 60 - 3_600),
                lastActiveAt: Date().addingTimeInterval(-Double(minutes) * 60)
            )
        }
    }

    private func snapshot<V: View>(_ view: V, size: CGSize, name: String, background: NSColor = NSColor(white: 0.07, alpha: 1)) async throws {
        let dir = ProcessInfo.processInfo.environment["FILM_RENDER_DIR"]!
        let host = NSHostingView(rootView: view.frame(width: size.width, height: size.height, alignment: .top).background(Color(nsColor: background)).environment(\.colorScheme, .dark).tint(FlotillaColors.accent))
        host.frame = CGRect(origin: .zero, size: size)
        let window = NSWindow(contentRect: host.frame, styleMask: [.borderless], backing: .buffered, defer: false)
        window.appearance = NSAppearance(named: .darkAqua)
        window.backgroundColor = background
        window.contentView = host
        window.orderFrontRegardless()
        try await Task.sleep(for: .seconds(2.5))
        host.layoutSubtreeIfNeeded()
        let rep = host.bitmapImageRepForCachingDisplay(in: host.bounds)!
        host.cacheDisplay(in: host.bounds, to: rep)
        try rep.representation(using: .png, properties: [:])!.write(to: URL(fileURLWithPath: dir).appendingPathComponent("\(name).png"))
        window.orderOut(nil)
    }

    func testRenderHome() async throws {
        guard ProcessInfo.processInfo.environment["FILM_RENDER_DIR"] != nil else { throw XCTSkip("reference render only") }
        let store = AppStore(
            repository: PreviewSessionRepository(projects: Self.projects, sessions: Self.sessions),
            gitService: FilmGitService(),
            processManager: SessionProcessManager(processFactory: MockPTYProcessFactory()),
            worktreeBaseDirectoryProvider: { URL(fileURLWithPath: NSTemporaryDirectory()) }
        )
        let defaults = UserDefaults(suiteName: "film-reference-\(UUID())")!
        let settings = SettingsViewModel(store: UserDefaultsSettingsStore(defaults: defaults, defaultWorktreeBaseDirectory: NSTemporaryDirectory()))
        let insights = HomeInsights()
        await insights.refresh(store: store, needs: [.repoState, .commitActivity])
        let view = HomeDashboardView(store: store, openProject: { _ in }, openSession: { _ in }, settingsViewModel: settings, insights: insights)
        try await snapshot(view, size: CGSize(width: 1188, height: 1500), name: "home")
    }

    func testRenderGraph() async throws {
        guard let dir = ProcessInfo.processInfo.environment["FILM_RENDER_DIR"] else { throw XCTSkip("reference render only") }
        let viewModel = ProjectGraphViewModel(repoPath: Self.projects[0].rootPath, gitService: FilmGraphGitService())
        viewModel.highlightUnseenCommits = false
        // The graph's rows sit in nested hosting views whose translucent fills `cacheDisplay`
        // flattens, so this one renders the layer tree instead.
        let size = CGSize(width: 1188, height: 640)
        let host = NSHostingView(rootView: ProjectGraphView(viewModel: viewModel, sessions: [], highlightUnseenCommits: false)
            .frame(width: size.width, height: size.height).environment(\.colorScheme, .dark).tint(FlotillaColors.accent))
        host.frame = CGRect(origin: .zero, size: size)
        host.wantsLayer = true
        let window = NSWindow(contentRect: host.frame, styleMask: [.borderless], backing: .buffered, defer: false)
        window.appearance = NSAppearance(named: .darkAqua)
        window.contentView = host
        window.orderFrontRegardless()
        try await Task.sleep(for: .seconds(2))
        viewModel.selectedSHA = FilmGraphGitService.graph[2].sha
        try await Task.sleep(for: .seconds(2))
        let scale = window.backingScaleFactor
        let w = Int(size.width * scale), h = Int(size.height * scale)
        let ctx = CGContext(data: nil, width: w, height: h, bitsPerComponent: 8, bytesPerRow: 0, space: CGColorSpace(name: CGColorSpace.sRGB)!,
                            bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
        ctx.setFillColor(CGColor(gray: 0.07, alpha: 1))
        ctx.fill(CGRect(x: 0, y: 0, width: w, height: h))
        ctx.translateBy(x: 0, y: CGFloat(h))
        ctx.scaleBy(x: scale, y: -scale)
        host.layer!.render(in: ctx)
        let rep = NSBitmapImageRep(cgImage: ctx.makeImage()!)
        try rep.representation(using: .png, properties: [:])!.write(to: URL(fileURLWithPath: dir).appendingPathComponent("graph.png"))
        window.orderOut(nil)
    }

    func testRenderSettings() async throws {
        guard ProcessInfo.processInfo.environment["FILM_RENDER_DIR"] != nil else { throw XCTSkip("reference render only") }
        // The sidebar, as SettingsView lays it out.
        let tabs: [(String, String, Color)] = [
            ("General", "gearshape.fill", .gray), ("Appearance", "paintpalette.fill", .blue), ("Permissions", "hand.raised.fill", .teal),
            ("Sessions", "rectangle.3.group.fill", .indigo), ("Terminal", "terminal.fill", .cyan), ("Git & Worktrees", "arrow.triangle.branch", .orange),
            ("Notifications", "bell.fill", .red), ("iPhone Companion", "iphone", .green), ("Coding Agents", "cpu.fill", .purple),
        ]
        let sidebar = List {
            ForEach(tabs, id: \.0) { tab in
                Label {
                    Text(tab.0).foregroundStyle(tab.0 == "iPhone Companion" ? .white : .primary)
                } icon: {
                    Image(systemName: tab.1).font(.system(size: 12, weight: .semibold)).foregroundStyle(.white)
                        .frame(width: 24, height: 24).background(tab.2, in: .rect(cornerRadius: 6))
                }
                .padding(.vertical, 2)
                .listRowBackground(tab.0 == "iPhone Companion"
                    ? RoundedRectangle(cornerRadius: 8, style: .continuous).fill(FlotillaColors.accent).padding(.horizontal, 10)
                    : nil)
            }
        }
        .listStyle(.sidebar)
        try await snapshot(sidebar, size: CGSize(width: 220, height: 560), name: "settings-sidebar", background: NSColor(white: 0.13, alpha: 1))

        // The iPhone Companion pane, row for row, with stand-in addresses.
        let pane = Form {
            Section {
                Toggle("Allow iPhone companion", isOn: .constant(true))
                LabeledContent("Status") {
                    Label("Listening on port 47621 · 0 connected", systemImage: "dot.radiowaves.left.and.right")
                        .foregroundStyle(FlotillaColors.statusWorking)
                }
            } footer: {
                Text("While Flotilla runs, paired iPhones can watch and control your sessions over your local network or Tailscale. Everything is end-to-end encrypted.")
            }
            Section {
                Button("Pair iPhone…") {}
            } header: {
                Text("Pairing")
            } footer: {
                Text("Open Flotilla on your iPhone and scan the code. Each code works once and expires after five minutes.")
            }
            Section("Reachable at") {
                LabeledContent("Local network") { Text("192.168.1.24") }
                LabeledContent("Tailscale") {
                    VStack(alignment: .trailing, spacing: 2) {
                        Text("100.101.12.4")
                        Text("studio.tail0f1c.ts.net").font(.caption).foregroundStyle(.secondary)
                    }
                }
            }
            Section("Paired iPhones") {
                Text("No iPhones paired yet.").foregroundStyle(.secondary)
            }
        }
        .formStyle(.grouped)
        try await snapshot(pane, size: CGSize(width: 580, height: 560), name: "settings-companion")

        // The pairing sheet, then its receipt.
        let sheet = VStack(spacing: 16) {
            Text("Pair an iPhone").font(.title2.weight(.semibold))
            Text("In Flotilla on your iPhone, tap **Pair a Mac** and scan this code.")
                .multilineTextAlignment(.center).foregroundStyle(.secondary)
            Color.white.frame(width: 260, height: 260) // the QR is drawn by the film itself
                .padding(12)
                .background(.white, in: RoundedRectangle(cornerRadius: 12))
            Text("Expires in 4:59").font(.callout.monospacedDigit()).foregroundStyle(.secondary)
            VStack(alignment: .leading, spacing: 4) {
                Label("Local network: included", systemImage: "checkmark.circle.fill")
                Label("Tailscale: included", systemImage: "checkmark.circle.fill")
            }
            .font(.callout).foregroundStyle(.secondary)
            HStack {
                Button("Copy Pairing Link") {}
                Button("Done") {}.keyboardShortcut(.defaultAction)
            }
        }
        .padding(24)
        .frame(width: 420)
        try await snapshot(sheet, size: CGSize(width: 420, height: 560), name: "pairing-sheet", background: NSColor(white: 0.16, alpha: 1))

        let receipt = VStack(spacing: 0) {
            ZStack {
                Circle().stroke(FlotillaColors.statusWorking.opacity(0.18), lineWidth: 1).frame(width: 116, height: 116)
                Circle().fill(FlotillaColors.statusWorking.opacity(0.12)).frame(width: 88, height: 88)
                Image(systemName: "checkmark").font(.system(size: 37, weight: .medium)).foregroundStyle(FlotillaColors.statusWorking)
            }
            Text("iPhone paired").font(.system(size: 25, weight: .semibold)).padding(.top, 20)
            Text("iPhone 17 Pro is ready to use with this Mac.").foregroundStyle(.secondary).multilineTextAlignment(.center).padding(.top, 7)
            HStack(spacing: 14) {
                Image(systemName: "iphone.gen3").font(.system(size: 23)).foregroundStyle(FlotillaColors.accent).frame(width: 30)
                VStack(alignment: .leading, spacing: 3) {
                    Text("iPhone 17 Pro").font(.callout.weight(.semibold)).lineLimit(1)
                    Label("End-to-end encrypted", systemImage: "lock.fill").font(.caption).foregroundStyle(.secondary)
                }
                Spacer(minLength: 8)
                Image(systemName: "checkmark.circle.fill").foregroundStyle(FlotillaColors.statusWorking)
            }
            .padding(16)
            .background(FlotillaColors.surface, in: RoundedRectangle(cornerRadius: FlotillaRadius.panel))
            .overlay { RoundedRectangle(cornerRadius: FlotillaRadius.panel).stroke(FlotillaColors.separator, lineWidth: 1) }
            .padding(.top, 27)
            Button("Done") {}.buttonStyle(.borderedProminent).tint(FlotillaColors.accent).controlSize(.large).padding(.top, 24)
        }
        .frame(maxWidth: .infinity)
        .padding(24)
        .frame(width: 420)
        try await snapshot(receipt, size: CGSize(width: 420, height: 560), name: "pairing-receipt", background: NSColor(white: 0.16, alpha: 1))
    }
}
