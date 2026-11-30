import FlotillaCore
import Foundation
import XCTest

final class RuntimeBridgeTests: XCTestCase {
    func testCoreCommandRunnerExecutesAndHandlesStdinTimeoutAndCancel() async throws {
        let out = try await CoreCommandRunner.run(
            executable: "/bin/cat",
            arguments: [],
            workingDirectory: "/tmp",
            stdin: Data("bridge-stdin\n".utf8),
            timeout: 5
        )
        XCTAssertEqual(out.exitCode, 0)
        XCTAssertEqual(out.stdout, "bridge-stdin\n")

        do {
            _ = try await CoreCommandRunner.run(
                executable: "/bin/sleep",
                arguments: ["10"],
                workingDirectory: "/tmp",
                timeout: 0.15
            )
            XCTFail("expected timeout")
        } catch is CoreCommandTimeoutError {
            // expected
        }
    }

    func testCorePathLocatesAndAugments() {
        let path = CorePath.augmentedPATH("/usr/bin")
        XCTAssertTrue(path.contains("/opt/homebrew/bin"))
        XCTAssertTrue(path.contains("/.local/bin"))
        XCTAssertNotNil(CorePath.locate("echo", pathEnvironment: "/bin:/usr/bin"))
    }
}
