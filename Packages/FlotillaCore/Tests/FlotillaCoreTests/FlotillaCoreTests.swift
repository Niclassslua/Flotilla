import FlotillaCore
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
                    FlotillaCore.canTransition(from: from.map(FlotillaCore.SessionStatus.init), to: .init(to)),
                    machine.canTransition(from: from, to: to),
                    "\(from?.rawValue ?? "none") → \(to.rawValue)"
                )
            }
        }
    }

    /// Mapping must round-trip every case, or a status silently changes crossing the bridge.
    func testStatusMappingRoundTrips() {
        for status in SessionKit.SessionStatus.allCases {
            XCTAssertEqual(SessionKit.SessionStatus(FlotillaCore.SessionStatus(status)), status)
        }
    }

    /// Events produced on the core's worker thread reach a main-actor consumer
    /// complete and in command order.
    @MainActor
    func testEventsReachMainActorInOrder() async {
        let events = CoreEventStream()
        let core = Core(sink: events)
        let count = 2_000
        let targets: [FlotillaCore.SessionStatus] = [.working, .readyForReview]
        for index in 0..<count {
            XCTAssertTrue(core.send(command: .transition(sessionId: "s", to: targets[index % 2])))
        }
        core.shutdown()
        XCTAssertFalse(core.send(command: .transition(sessionId: "s", to: .working)), "core accepts commands after shutdown")

        var received: [Event] = []
        for await event in events.stream {
            MainActor.assertIsolated()
            received.append(event)
            if received.count == count { break }
        }
        let expected: [Event] = (0..<count).map { index in
            .statusChanged(sessionId: "s", from: index == 0 ? nil : targets[(index + 1) % 2], to: targets[index % 2])
        }
        XCTAssertEqual(received, expected)
    }
}
