import XCTest
import CompanionKit
@testable import Flotilla

/// OpenCode stores an attached image as a `file` part. Reading it wrong makes
/// the image silently vanish from the companion's chat.
final class OpenCodeCompanionAdapterTests: XCTestCase {
    /// A 1x1 PNG, the smallest fixture ImageIO will still decode.
    private static let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR4nGP4z8AAAAMBAQAY3Y2wAAAAAElFTkSuQmCC"

    private func image(_ url: String) -> TranscriptEvent? {
        OpenCodeCompanionAdapter.imageEvent(id: "prt_1", url: url, timestamp: .init(timeIntervalSince1970: 1))
    }

    private func assertShrunkImage(_ event: TranscriptEvent?, line: UInt = #line) {
        guard case let .image(mimeType, base64, _, _) = event?.content else {
            return XCTFail("expected an image event", line: line)
        }
        XCTAssertEqual(event?.id, "prt_1", line: line)
        XCTAssertEqual(mimeType, "image/jpeg", line: line)
        XCTAssertFalse(base64.isEmpty, line: line)
    }

    func testPastedAndReferencedImagesBecomeImageEvents() throws {
        assertShrunkImage(image("data:image/png;base64,\(Self.png)"))

        let file = FileManager.default.temporaryDirectory.appendingPathComponent("\(UUID().uuidString).png")
        try XCTUnwrap(Data(base64Encoded: Self.png)).write(to: file)
        defer { try? FileManager.default.removeItem(at: file) }
        assertShrunkImage(image(file.absoluteString))
    }

    func testUnreadableAndRemoteImagesAreSkipped() {
        XCTAssertNil(image("data:image/png;base64,not-base64!!!"))
        XCTAssertNil(image("https://example.com/screenshot.png"))
    }
}
