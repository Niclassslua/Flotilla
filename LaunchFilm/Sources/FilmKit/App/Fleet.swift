import DesignSystem
import SessionKit
import SwiftUI

enum Status {
    case working, waiting, permission, ready, idle

    var color: Color {
        switch self {
        case .working: FlotillaColors.statusWorking
        case .waiting, .permission: FlotillaColors.statusWaitingForInput
        case .ready: FlotillaColors.statusReady
        case .idle: FlotillaColors.statusIdle
        }
    }

    var title: String {
        switch self {
        case .working: "Working"
        case .waiting: "Waiting for Input"
        case .permission: "Needs Permission"
        case .ready: "Ready for Review"
        case .idle: "Unstarted"
        }
    }

    var needsYou: Bool { self == .waiting || self == .permission }
}

struct Line {
    enum Tone { case user, tool, dim, ok, add, del, warn }
    let text: String
    let tone: Tone

    static func user(_ t: String) -> Line { Line(text: t, tone: .user) }
    static func tool(_ t: String) -> Line { Line(text: t, tone: .tool) }
    static func dim(_ t: String) -> Line { Line(text: t, tone: .dim) }
    static func ok(_ t: String) -> Line { Line(text: t, tone: .ok) }
    static func add(_ t: String) -> Line { Line(text: t, tone: .add) }
    static func del(_ t: String) -> Line { Line(text: t, tone: .del) }
    static func warn(_ t: String) -> Line { Line(text: t, tone: .warn) }
    static let blank = Line(text: "", tone: .dim)
}

struct Session {
    let title: String
    let project: String
    let branch: String
    let agent: AgentKind
    let script: [Line]
    let speed: Double // characters per frame

    var worktree: String { branch.replacingOccurrences(of: "flotilla/", with: "") }

    /// How much of the script has arrived `t` frames in. Output lands in whole lines and in
    /// bursts, the way an agent's really does: a tool call, a pause while it runs, its result. Each
    /// session keeps its own rhythm, so a fleet never types in unison. Lines before `first` are
    /// already there at `start`.
    func chars(_ t: Double, from start: Double, after first: Int = 0) -> Int {
        let elapsed = t - start
        let pace = 2.4 / speed
        let seed = Double(title.unicodeScalars.reduce(0) { $0 + Int($1.value) })
        var clock = 0.0, shown = 0
        for (i, line) in script.enumerated() {
            if i >= first {
                let r = rand(seed + Double(i) * 1.7)
                switch line.tone {
                case .user: clock += i == 0 ? 0 : 24
                case .tool: clock += (16 + 34 * r) * pace // thinking before the next call
                case .dim, .ok, .warn: clock += (8 + 18 * r) * pace // the call's result
                case .add, .del: clock += 4 * pace // a diff arrives line by line
                }
                if clock > elapsed { break }
            }
            shown += TerminalText.cost(of: line)
        }
        return elapsed < 0 && first == 0 ? 0 : shown
    }
}

enum Scripts {
    static func claude(_ task: String, file: String, test: String) -> [Line] {
        [
            .user("> \(task)"), .blank,
            .dim("✻ Thinking…"),
            .tool("⏺ Read(\(file))"), .dim("  ⎿  Read 214 lines"),
            .tool("⏺ Search(pattern: \"limit\", path: \"src\")"), .dim("  ⎿  Found 6 files"),
            .tool("⏺ Update(\(file))"), .dim("  ⎿  Updated with 18 additions and 4 removals"),
            .add("     42 +  const bucket = buckets.get(key) ?? fresh()"),
            .add("     43 +  bucket.refill(now)"),
            .del("     44 -  if (count > limit) throw new Error()"),
            .add("     45 +  if (!bucket.take()) return tooMany(res)"),
            .tool("⏺ Bash(\(test))"), .ok("  ⎿  PASS  14 tests, 0 failures"),
            .tool("⏺ Update(src/routes/index.ts)"), .dim("  ⎿  Updated with 3 additions"),
            .tool("⏺ Bash(npm run lint)"), .ok("  ⎿  No problems found"),
            .dim("✻ Wrapping up…"),
        ]
    }

    static func codex(_ task: String, test: String) -> [Line] {
        [
            .user("› \(task)"), .blank,
            .tool("• Explored"), .dim("  └ Read package.json, tailwind.config.ts"), .dim("    List src/components"),
            .tool("• Edited src/theme/tokens.ts (+24 -6)"),
            .add("    12 +  surface: \"var(--surface)\","),
            .add("    13 +  canvas: \"var(--canvas)\","),
            .del("    14 -  background: \"#ffffff\","),
            .tool("• Ran \(test)"), .ok("  └ ✓ 48 passed (3.1s)"),
            .tool("• Edited src/components/Nav.tsx (+9 -9)"),
            .tool("• Updated Plan"), .dim("  └ ✔ tokens  ✔ nav  □ settings"),
            .tool("• Edited src/pages/settings.tsx (+31 -2)"),
            .tool("• Ran \(test)"), .ok("  └ ✓ 51 passed (3.3s)"),
            .dim("─ Worked for 2m 14s ─"),
        ]
    }

    static let opencode: [Line] = [
        .user("▌ parse --flag with repeated values"), .blank,
        .tool("⚙ read  src/args.rs"),
        .tool("⚙ grep  \"fn parse_flag\""),
        .tool("⚙ edit  src/args.rs"),
        .add("  + let values = matches.get_many::<String>(name)"),
        .add("  +     .map(|v| v.cloned().collect())"),
        .del("  - let value = matches.get_one::<String>(name)"),
        .tool("⚙ bash  cargo test args"), .ok("  test result: ok. 23 passed; 0 failed"),
        .tool("⚙ edit  README.md"),
        .tool("⚙ bash  cargo clippy"), .ok("  0 warnings"),
        .dim("Build · 41s"),
    ]
}

extension Scripts {
    static let auth: [Line] = Array(claude("migrate sessions from JWT to opaque tokens", file: "src/auth/session.ts", test: "npm test").prefix(Fleet.authPauseLine)) + [
        .tool("⏺ Bash(npm run migrate -- --env=prod)"),
        .ok("  ⎿  Migrated 1,204 sessions in 3.2s"),
        .tool("⏺ Update(src/auth/middleware.ts)"),
        .dim("  ⎿  Updated with 11 additions and 23 removals"),
        .tool("⏺ Bash(npm test -- auth)"),
        .ok("  ⎿  PASS  31 tests, 0 failures"),
    ]
}

enum Fleet {
    static let sessions: [Session] = [
        Session(title: "Rate limiter", project: "api-server", branch: "flotilla/rate-limiter", agent: .claudeCode,
                script: Scripts.claude("add token-bucket rate limiting to the public API", file: "src/limiter.ts", test: "npm test -- limiter"), speed: 2.6),
        Session(title: "Dark mode", project: "web", branch: "flotilla/dark-mode", agent: .codexCLI,
                script: Scripts.codex("ship dark mode across the dashboard", test: "pnpm test"), speed: 2.2),
        Session(title: "Repeated flags", project: "cli", branch: "flotilla/repeat-flags", agent: .openCode,
                script: Scripts.opencode, speed: 1.9),
        Session(title: "Widget refresh", project: "ios-app", branch: "flotilla/widget-refresh", agent: .claudeCode,
                script: Scripts.claude("refresh the widget when a session finishes", file: "Widget/Provider.swift", test: "swift test"), speed: 2.4),
        Session(title: "Auth migration", project: "api-server", branch: "flotilla/auth-migration", agent: .claudeCode,
                script: Scripts.auth, speed: 2.8),
        Session(title: "CI cache", project: "infra", branch: "flotilla/ci-cache", agent: .codexCLI,
                script: Scripts.codex("cache the toolchain between CI runs", test: "act -j build"), speed: 2.0),
    ]

    /// The auth session stops for permission after this many lines.
    static let authPauseLine = 9

    static let projects = ["api-server", "web", "cli", "ios-app", "infra"]
}
