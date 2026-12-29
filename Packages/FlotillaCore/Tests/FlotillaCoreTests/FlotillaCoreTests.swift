@testable import FlotillaCore
import SessionKit
import XCTest

final class FlotillaCoreTests: XCTestCase {
    /// The Rust status machine must agree with SessionKit's on every pair, or the
    /// Mac and Linux apps would accept different status changes for the same session.
    func testRustStatusMachineMatchesSessionKit() {
        let machine = SessionStatusMachine()
        let froms: [SessionKit.SessionStatus?] = [nil] + SessionKit.SessionStatus.allCases
        for from in froms {
            for to in SessionKit.SessionStatus.allCases {
                XCTAssertEqual(
                    FlotillaCore.canTransition(from: from?.ffi, to: to.ffi),
                    machine.canTransition(from: from, to: to),
                    "\(from?.rawValue ?? "none") → \(to.rawValue)"
                )
            }
        }
    }

    /// Mapping must round-trip every case, or a value silently changes crossing the bridge.
    /// The Rust → Swift direction is exhaustive by construction (a `switch` over Rust cases).
    func testEnumMappingsRoundTrip() {
        for v in SessionKit.SessionStatus.allCases { XCTAssertEqual(SessionKit.SessionStatus(FlotillaCore.SessionStatus(v)), v) }
        for v in SessionKit.SessionWaitingReason.allCases { XCTAssertEqual(SessionKit.SessionWaitingReason(FlotillaCore.SessionWaitingReason(v)), v) }
        for v in SessionKit.AgentKind.allCases { XCTAssertEqual(SessionKit.AgentKind(FlotillaCore.AgentKind(v)), v) }
        for v in SessionKit.AgentEffort.allCases { XCTAssertEqual(SessionKit.AgentEffort(FlotillaCore.AgentEffort(v)), v) }
        for v in SessionKit.SessionMode.allCases { XCTAssertEqual(SessionKit.SessionMode(FlotillaCore.SessionMode(v)), v) }
        for v in SessionKit.CheckoutMode.allCases { XCTAssertEqual(SessionKit.CheckoutMode(FlotillaCore.CheckoutMode(v)), v) }
    }

    /// Both apps must name a session's branch identically, or a session created on
    /// one would not be recognised (or displayed) the same on the other.
    func testBranchNamingMatchesSessionKit() {
        let uuid = UUID(uuidString: "ABCDEF12-3456-7890-ABCD-EF1234567890")!
        let titles = [
            "Fix the Login Bug!", "", "   ", "¿¿", "Ünïcödé Straße 漢字", "İstanbul",
            "refactor the session process manager into pieces",
            "abcdefghijklmnopqrstuvwxyz0123456789", "a-b--c---d", "--leading and trailing--",
            "word word word word word word-word", "x".padding(toLength: 31, withPad: "y", startingAt: 0),
        ]
        for title in titles {
            XCTAssertEqual(FlotillaCore.generateBranchName(title: title, uuid: uuid.uuidString),
                           BranchNaming.generate(from: title, uuid: uuid), "title: \(title)")
        }
        let branches = [
            "flotilla/fix-login-abcdef12", "flotilla/fix-login-ABCDEF12", "flotilla/fix-login-xyz12345",
            "flotilla/fix-login-abc", "flotilla/-abcdef12", "flotilla/abcdef12", "main", "feature/x-abcdef12",
            "flotilla/漢字-abcdef12", "flotilla/x-１２３４５６７８", "flotilla/",
        ]
        for branch in branches {
            XCTAssertEqual(FlotillaCore.branchDisplayName(branch: branch), BranchNaming.displayName(for: branch), "branch: \(branch)")
        }
    }

    func testPlanCommandMatchesSessionKit() {
        for goal in ["/plan", " /plan\n", "/plan add tests", "  /plan  spaced ", "/planning", "add /plan", ""] {
            XCTAssertEqual(FlotillaCore.suggestsPlanCommand(goal: goal), SessionMode.suggestsPlanCommand(in: goal), goal)
            XCTAssertEqual(FlotillaCore.planCommandGoal(goal: goal), SessionMode.planCommandGoal(in: goal), goal)
        }
    }

    /// Events produced on the core's worker thread reach a main-actor consumer
    /// complete and in command order.
    @MainActor
    func testEventsReachMainActorInOrder() async {
        final class TestEventStream: EventSink {
            let stream: AsyncStream<CoreEvent>
            private let continuation: AsyncStream<CoreEvent>.Continuation

            init() {
                (stream, continuation) = AsyncStream.makeStream(bufferingPolicy: .unbounded)
            }

            func onEvent(event: CoreEvent) {
                continuation.yield(event)
            }
        }

        let events = TestEventStream()
        let core = Core(sink: events)
        let count = 2_000
        let targets: [FlotillaCore.SessionStatus] = [.working, .readyForReview]
        for index in 0..<count {
            XCTAssertTrue(core.send(command: .transition(sessionId: "s", to: targets[index % 2])))
        }
        core.shutdown()
        XCTAssertFalse(core.send(command: .transition(sessionId: "s", to: .working)), "core accepts commands after shutdown")

        var received: [Event] = []
        for await envelope in events.stream {
            MainActor.assertIsolated()
            received.append(envelope.event)
            if received.count == count { break }
        }
        let expected: [Event] = (0..<count).map { index in
            .statusChanged(
                sessionId: "s",
                from: index == 0 ? nil : targets[(index + 1) % 2],
                to: targets[index % 2],
                waitingReason: nil,
                finished: targets[index % 2] == .readyForReview
            )
        }
        XCTAssertEqual(received, expected)
    }
}

/// Deterministic PRNG so a parity failure reproduces exactly.
struct SplitMix64 {
    private var state: UInt64
    init(seed: UInt64) { state = seed }
    mutating func next() -> UInt64 {
        state &+= 0x9E37_79B9_7F4A_7C15
        var z = state
        z = (z ^ (z >> 30)) &* 0xBF58_476D_1CE4_E5B9
        z = (z ^ (z >> 27)) &* 0x94D0_49BB_1331_11EB
        return z ^ (z >> 31)
    }
}
