import XCTest
import SessionKit
import SettingsKit
@testable import Flotilla

final class AgentProviderTests: XCTestCase {
    private func launchPlan(
        for agent: AgentKind,
        goal: String?,
        model: String? = nil,
        effort: AgentEffort? = nil,
        mode: SessionMode = .act,
        resumeIntent: RustResumeIntent = .none,
        settings: AppSettings = AppSettings(),
        baseEnvironment: [String: String] = [:]
    ) -> RustLaunchPlan {
        let key = RustCoreAgents.descriptor(for: agent).settingsKey
        return RustCoreAgents.launchPlan(
            agent: agent,
            goal: goal,
            model: model,
            effort: effort,
            mode: mode,
            resumeIntent: resumeIntent,
            extraArguments: settings.agentOverrides.arguments[key] ?? [],
            configuredPath: settings.agentOverrides.paths[key] ?? "",
            baseEnvironment: baseEnvironment
        )
    }

    func testLaunchPlanUsesConfiguredPathArgumentsAndInteractiveGoal() {
        var settings = AppSettings()
        settings.agentOverrides.paths["codexCLI"] = "/opt/homebrew/bin/codex"
        settings.agentOverrides.arguments["codexCLI"] = ["--model", "gpt-5"]

        let plan = launchPlan(
            for: .codexCLI,
            goal: "  Repair the build  ",
            settings: settings,
            baseEnvironment: ["PATH": "/bin"]
        )

        XCTAssertEqual(plan.configuredPath, "/opt/homebrew/bin/codex")
        XCTAssertEqual(plan.arguments, ["--model", "gpt-5", "Repair the build"])
        XCTAssertNil(plan.initialInput)
        XCTAssertEqual(plan.environment["TERM"], "xterm-256color")
        XCTAssertEqual(plan.environment["COLORTERM"], "truecolor")
        XCTAssertTrue(plan.environment["PATH"]?.contains("/opt/homebrew/bin") == true)
        XCTAssertTrue(plan.environment["PATH"]?.contains("/.local/bin") == true)
    }

    /// GUI-launched apps (Finder, or Xcode's debugger) inherit `TERM=dumb`
    /// from launchd rather than a shell. Left untouched, that value reaches
    /// the agent CLI's color-support detection and renders the terminal in
    /// black and white.
    func testLaunchPlanReplacesUnusableDumbTerm() {
        let plan = launchPlan(
            for: .claudeCode,
            goal: nil,
            settings: AppSettings(),
            baseEnvironment: ["TERM": "dumb"]
        )

        XCTAssertEqual(plan.environment["TERM"], "xterm-256color")
    }

    func testLaunchPlanAppendsPerSessionModelAfterConfiguredArguments() {
        var settings = AppSettings()
        settings.agentOverrides.arguments["claudeCode"] = ["--permission-mode", "acceptEdits"]

        let plan = launchPlan(
            for: .claudeCode,
            goal: nil,
            model: "  sonnet  ",
            settings: settings,
            baseEnvironment: [:]
        )

        XCTAssertEqual(plan.arguments, ["--permission-mode", "acceptEdits", "--model", "sonnet"])
    }

    func testLaunchPlanOmitsModelFlagWhenModelIsNilOrBlank() {
        let planWithNilModel = launchPlan(
            for: .claudeCode,
            goal: nil,
            model: nil,
            settings: AppSettings(),
            baseEnvironment: [:]
        )
        let planWithBlankModel = launchPlan(
            for: .claudeCode,
            goal: nil,
            model: "   ",
            settings: AppSettings(),
            baseEnvironment: [:]
        )

        XCTAssertEqual(planWithNilModel.arguments, [])
        XCTAssertEqual(planWithBlankModel.arguments, [])
    }

    func testLaunchPlanEncodesEffortPerAgent() {
        let cases: [(AgentKind, String?, AgentEffort, [String])] = [
            (.claudeCode, "sonnet", .high, ["--model", "sonnet", "--effort", "high"]),
            (.codexCLI, nil, .xhigh, ["--config", "model_reasoning_effort=\"xhigh\""]),
            (.antigravity, "gemini-2.5-pro", .high, ["--model", "gemini-2.5-pro"]),
            (.openCode, nil, .high, []),
        ]
        for entry in cases {
            let plan = launchPlan(
                for: entry.0,
                goal: nil,
                model: entry.1,
                effort: entry.2,
                settings: AppSettings(),
                baseEnvironment: [:]
            )
            XCTAssertEqual(plan.arguments, entry.3, "\(entry.0)")
        }
    }

    func testLaunchPlanDoesNotInventCredentialEnvironmentVariables() {
        let inherited = ["PATH": "/bin", "EXISTING": "preserved"]
        let plan = launchPlan(
            for: .claudeCode,
            goal: nil,
            settings: AppSettings(),
            baseEnvironment: inherited
        )

        XCTAssertEqual(plan.environment["EXISTING"], "preserved")
        XCTAssertNil(plan.environment["ANTHROPIC_API_KEY"])
        XCTAssertNil(plan.environment["OPENAI_API_KEY"])
        XCTAssertNil(plan.initialInput)
    }

    func testLaunchPlanResumeIntentPerAgent() {
        XCTAssertEqual(
            launchPlan(for: .claudeCode, goal: nil, resumeIntent: .freshWithAssignedIdentity("test-uuid-123")).arguments,
            ["--session-id", "test-uuid-123"]
        )
        XCTAssertEqual(
            launchPlan(for: .claudeCode, goal: nil, resumeIntent: .resume("test-uuid-123")).arguments,
            ["--resume", "test-uuid-123"]
        )

        var codexSettings = AppSettings()
        codexSettings.agentOverrides.arguments["codexCLI"] = ["--verbose"]
        XCTAssertEqual(
            launchPlan(for: .codexCLI, goal: nil, resumeIntent: .none, settings: codexSettings).arguments,
            ["--verbose"]
        )
        XCTAssertEqual(
            launchPlan(for: .codexCLI, goal: nil, resumeIntent: .resume("01932f14-0000-7000-8000-000000000000"), settings: codexSettings).arguments,
            ["resume", "01932f14-0000-7000-8000-000000000000", "--verbose"]
        )

        XCTAssertEqual(
            launchPlan(for: .openCode, goal: nil, resumeIntent: .resume("ses_abc123")).arguments,
            ["--session", "ses_abc123"]
        )
        XCTAssertEqual(
            launchPlan(for: .antigravity, goal: nil, resumeIntent: .resume("conv-xyz789")).arguments,
            ["--conversation", "conv-xyz789"]
        )
    }

    func testLaunchPlanAppendsGoalPromptPerAgent() {
        let cases: [(AgentKind, String, String?, AgentEffort?, [String])] = [
            (.claudeCode, "Investigate crash in renderer", "sonnet", .high, [
                "--model", "sonnet", "--effort", "high", "--session-id", "uuid-1234", "Investigate crash in renderer",
            ]),
            (.codexCLI, "Write unit tests for parser", "gpt-5.5", .xhigh, [
                "--model", "gpt-5.5", "--config", "model_reasoning_effort=\"xhigh\"", "Write unit tests for parser",
            ]),
            (.openCode, "Refactor database migrations", "opencode/deepseek-v4-flash-free", nil, [
                "--model", "opencode/deepseek-v4-flash-free", "--prompt", "Refactor database migrations",
            ]),
            (.antigravity, "Fix layout bug in sidebar", "gemini-3.7-flash-high", .medium, [
                "--model", "gemini-3.7-flash-high", "--prompt-interactive", "Fix layout bug in sidebar",
            ]),
        ]
        for entry in cases {
            let resume: RustResumeIntent = entry.0 == .claudeCode ? .freshWithAssignedIdentity("uuid-1234") : .none
            let plan = launchPlan(
                for: entry.0,
                goal: entry.1,
                model: entry.2,
                effort: entry.3,
                resumeIntent: resume
            )
            XCTAssertEqual(plan.arguments, entry.4, "\(entry.0)")
            XCTAssertNil(plan.initialInput, "\(entry.0)")
        }
    }

    func testLaunchPlanPlanModeFlagPerAgent() {
        let goal = "Refactor database migrations"

        XCTAssertEqual(
            launchPlan(for: .openCode, goal: goal, model: "opencode/deepseek-v4-flash-free", mode: .plan).arguments,
            ["--model", "opencode/deepseek-v4-flash-free", "--agent", "plan", "--prompt", goal]
        )
        XCTAssertEqual(
            launchPlan(for: .claudeCode, goal: goal, model: "sonnet", mode: .plan).arguments,
            ["--model", "sonnet", "--permission-mode", "plan", goal]
        )
        XCTAssertEqual(
            launchPlan(for: .antigravity, goal: goal, model: "gemini-3.7-flash-high", mode: .plan).arguments,
            ["--model", "gemini-3.7-flash-high", "--mode", "plan", "--prompt-interactive", goal]
        )
    }

    func testClaudeLaunchPlanKeepsPlanModeOnFirstLaunchWithAssignedIdentity() {
        let id = UUID().uuidString
        let plan = launchPlan(
            for: .claudeCode,
            goal: "Refactor database migrations",
            model: "sonnet",
            mode: .plan,
            resumeIntent: .freshWithAssignedIdentity(id)
        )

        XCTAssertEqual(plan.arguments, [
            "--model", "sonnet",
            "--permission-mode", "plan",
            "--session-id", id,
            "Refactor database migrations"
        ])
    }

    /// `--permission-mode` is a startup flag, so passing it alongside `--resume`
    /// would override the mode the conversation actually ended in and drop the
    /// session back into planning on every relaunch.
    func testClaudeLaunchPlanDropsPlanModeWhenResuming() {
        let id = UUID().uuidString
        let plan = launchPlan(
            for: .claudeCode,
            goal: "Refactor database migrations",
            model: "sonnet",
            mode: .plan,
            resumeIntent: .resume(id)
        )

        XCTAssertEqual(plan.arguments, ["--model", "sonnet", "--resume", id])
        XCTAssertNil(plan.initialInput)
    }

    func testCodexLaunchPlanWithPlanModeDeliversViaInitialInput() {
        let plan = launchPlan(
            for: .codexCLI,
            goal: "Refactor database migrations",
            model: "gpt-5.5",
            mode: .plan
        )

        XCTAssertEqual(plan.arguments, ["--model", "gpt-5.5"])
        XCTAssertEqual(plan.initialInput, "/plan Refactor database migrations\n".data(using: .utf8))
    }

    func testLaunchPlanOmitsPromptFlagWhenGoalIsNilOrBlank() {
        let planWithNil = launchPlan(for: .claudeCode, goal: nil, model: "sonnet")
        let planWithBlank = launchPlan(for: .claudeCode, goal: "   \n\t  ", model: "sonnet")

        XCTAssertEqual(planWithNil.arguments, ["--model", "sonnet"])
        XCTAssertEqual(planWithBlank.arguments, ["--model", "sonnet"])
        XCTAssertNil(planWithNil.initialInput)
        XCTAssertNil(planWithBlank.initialInput)
    }

    func testLaunchPlanOmitsPromptFlagOnResumeEvenWithGoal() {
        let resumePlan = launchPlan(for: .claudeCode, goal: "Some previous goal", resumeIntent: .resume("sess-abc"))

        XCTAssertEqual(resumePlan.arguments, ["--resume", "sess-abc"])
        XCTAssertNil(resumePlan.initialInput)
    }

    func testLaunchPlanPreservesMultilinePrompt() {
        let multilineGoal = "Line 1: implement feature\nLine 2: ensure tests pass\nLine 3: add documentation"
        let plan = launchPlan(for: .claudeCode, goal: multilineGoal)

        XCTAssertEqual(plan.arguments, [multilineGoal])
        XCTAssertNil(plan.initialInput)
    }
}
