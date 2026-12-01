import XCTest
import ProcessKit
import TerminalKit

@MainActor
final class TerminalCorpusParityTests: XCTestCase {
    func testTerminalCorpusMatchesExpectedGridText() throws {
        let testFile = URL(fileURLWithPath: #filePath)
        let repoRoot = testFile
            .deletingLastPathComponent() // TerminalKitTests
            .deletingLastPathComponent() // Tests
            .deletingLastPathComponent() // TerminalKit
            .deletingLastPathComponent() // Packages
            .deletingLastPathComponent() // Flotilla
        let corpusURL = repoRoot
            .appendingPathComponent("core/flotilla-rune-mvp/test-data/terminal-corpus.txt")
        let contents = try String(contentsOf: corpusURL, encoding: .utf8)

        var checked = 0
        for rawLine in contents.split(separator: "\n", omittingEmptySubsequences: true) {
            let line = rawLine.trimmingCharacters(in: .whitespacesAndNewlines)
            if line.isEmpty || line.hasPrefix("#") { continue }
            let parts = line.split(separator: "|", maxSplits: 3, omittingEmptySubsequences: false)
            XCTAssertEqual(parts.count, 4, "Malformed corpus line: \(line)")
            let name = String(parts[0])
            let cols = Int(parts[1])!
            let rows = Int(parts[2])!
            let bytes = try decodeHex(String(parts[3]))

            let process = MockPTYProcess()
            let controller = TerminalController(
                sessionID: UUID(),
                process: process,
                accessibilityIdentifier: "Corpus-\(name)"
            )
            let view = controller.terminalView(for: .session)
            view.getTerminal().resize(cols: cols, rows: rows)
            controller.sizeChanged(source: view, newCols: cols, newRows: rows)
            XCTAssertEqual(view.getTerminal().cols, cols)
            XCTAssertEqual(view.getTerminal().rows, rows)
            view.feed(byteArray: Array(bytes)[...])
            let screenLines = (0..<rows).map { row -> String in
                guard let line = view.getTerminal().getLine(row: row) else { return "" }
                var text = ""
                for col in 0..<cols {
                    let ch = line[col].getCharacter()
                    if ch != "\0" {
                        text.append(ch)
                    }
                }
                return text.trimmingCharacters(in: CharacterSet(charactersIn: " "))
            }

            switch name {
            case "basic_ansi_sgr":
                XCTAssertEqual(screenLines.first, "hello red bold-ul")
            case "unicode_wide_combining":
                // Known SwiftTerm 1.18.0 vs alacritty_terminal difference:
                // alacritty_terminal preserves "ASCII 日本語 🚀 cafe\u{0301}", whereas SwiftTerm
                // leaves blank cells for non-BMP emoji (🚀) and drops the trailing combining-mark cell (e\u{0301}).
                XCTAssertEqual(screenLines.first, "ASCII 日本語   caf")
            case "cursor_and_scroll":
                XCTAssertEqual(screenLines[0], "L1")
                XCTAssertEqual(screenLines[1], "NEW2")
                XCTAssertEqual(screenLines[2], "L3")
            case "alt_screen":
                XCTAssertEqual(screenLines.first, "MAIN")
            case "provider_trust_prompt":
                XCTAssertTrue(screenLines.contains { $0.contains("Do you trust this folder?") })
                XCTAssertTrue(screenLines.contains { $0.contains("2. No, exit") })
            case "osc8_hyperlink":
                XCTAssertEqual(screenLines.first, "click-here")
            default:
                XCTFail("Unexpected corpus entry: \(name)")
            }
            checked += 1
        }
        XCTAssertEqual(checked, 6)
    }

    private func decodeHex(_ hex: String) throws -> Data {
        var data = Data()
        data.reserveCapacity(hex.count / 2)
        var index = hex.startIndex
        while index < hex.endIndex {
            let next = hex.index(index, offsetBy: 2)
            let byte = UInt8(hex[index..<next], radix: 16)!
            data.append(byte)
            index = next
        }
        return data
    }
}
