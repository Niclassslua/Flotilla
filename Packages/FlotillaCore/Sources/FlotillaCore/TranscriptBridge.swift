import Foundation
import SessionKit
import TranscriptKit

// Rust-backed transcript codecs behind TranscriptKit's protocols, so the Mac
// app swaps them into `TranscriptCodecRegistry` without touching callers.
// TranscriptKit's Swift codecs stay for iOS and the parity tests.

// MARK: - Entries

extension TranscriptKit.CanonicalEntry {
    public init(_ entry: FlotillaCore.CanonicalEntry) {
        switch entry {
        case let .userMessage(text, timestamp):
            self = .userMessage(text: text, timestamp: timestamp)
        case let .assistantMessage(text, timestamp):
            self = .assistantMessage(text: text, timestamp: timestamp)
        case let .toolUse(id, tool, input, timestamp):
            self = .toolUse(id: id, tool: tool, input: input, timestamp: timestamp)
        case let .toolResult(toolUseID, output, isError, timestamp):
            self = .toolResult(toolUseID: toolUseID, output: output, isError: isError, timestamp: timestamp)
        case let .image(mimeType, base64, filename, timestamp):
            self = .image(mimeType: mimeType, base64: base64, filename: filename, timestamp: timestamp)
        case let .handoffMarker(from, to, reason, timestamp):
            self = .handoffMarker(from: SessionKit.AgentKind(from), to: SessionKit.AgentKind(to), reason: reason, timestamp: timestamp)
        case let .systemNote(text, timestamp):
            self = .systemNote(text: text, timestamp: timestamp)
        }
    }
}

extension FlotillaCore.CanonicalEntry {
    public init(_ entry: TranscriptKit.CanonicalEntry) {
        switch entry {
        case let .userMessage(text, timestamp):
            self = .userMessage(text: text, timestamp: timestamp)
        case let .assistantMessage(text, timestamp):
            self = .assistantMessage(text: text, timestamp: timestamp)
        case let .toolUse(id, tool, input, timestamp):
            self = .toolUse(id: id, tool: tool, input: input, timestamp: timestamp)
        case let .toolResult(toolUseID, output, isError, timestamp):
            self = .toolResult(toolUseId: toolUseID, output: output, isError: isError, timestamp: timestamp)
        case let .image(mimeType, base64, filename, timestamp):
            self = .image(mimeType: mimeType, base64: base64, filename: filename, timestamp: timestamp)
        case let .handoffMarker(from, to, reason, timestamp):
            self = .handoffMarker(from: FlotillaCore.AgentKind(from), to: FlotillaCore.AgentKind(to), reason: reason, timestamp: timestamp)
        case let .systemNote(text, timestamp):
            self = .systemNote(text: text, timestamp: timestamp)
        }
    }
}

private func toCore(_ entries: [TranscriptKit.CanonicalEntry]) -> [FlotillaCore.CanonicalEntry] {
    entries.map(FlotillaCore.CanonicalEntry.init)
}

private func fromCore(_ entries: [FlotillaCore.CanonicalEntry]) -> [TranscriptKit.CanonicalEntry] {
    entries.map(TranscriptKit.CanonicalEntry.init)
}

/// Rust's errors as the ones callers already tell apart.
private func bridged<T>(_ body: () throws -> T) throws -> T {
    do {
        return try body()
    } catch let error as FlotillaCore.TranscriptError {
        switch error {
        case let .Malformed(path, detail), let .Io(path, detail):
            throw TranscriptCodecError.malformed(url: URL(fileURLWithPath: path), detail: detail)
        case let .InvalidSessionId(id):
            throw TranscriptCodecError.invalidSessionID(id)
        }
    }
}

private func handle(_ handle: FlotillaCore.ResumeHandle) -> TranscriptKit.ResumeHandle {
    TranscriptKit.ResumeHandle(
        nativeSessionID: handle.nativeSessionId,
        transcriptURL: handle.transcriptPath.map { URL(fileURLWithPath: $0) }
    )
}

private func discovered(_ found: DiscoveredSession?) -> (sessionID: String, url: URL)? {
    found.map { ($0.sessionId, URL(fileURLWithPath: $0.path)) }
}

@usableFromInline let userHome = FileManager.default.homeDirectoryForCurrentUser

// MARK: - Images and pairing

/// ImageIO downsampling for the Rust codecs (the same one the Swift codecs use).
public final class ImageIODownsampler: FlotillaCore.ImageDownsampler {
    public init() {}

    public func downsampleFile(path: String) -> DownsampledImage? {
        TranscriptKit.ImageDownsampler.downsample(at: URL(fileURLWithPath: path))
            .map { DownsampledImage(mimeType: $0.mimeType, base64: $0.base64) }
    }

    public func downsampleData(data: Data) -> DownsampledImage? {
        TranscriptKit.ImageDownsampler.downsample(data: data)
            .map { DownsampledImage(mimeType: $0.mimeType, base64: $0.base64) }
    }
}

extension ToolCallPairing {
    /// `pair(_:)`, decided by the Rust core.
    public static func core(_ entries: [TranscriptKit.CanonicalEntry]) -> Outcome {
        let outcome = pairToolCalls(entries: toCore(entries))
        return Outcome(
            entries: fromCore(outcome.entries),
            synthesizedResults: Int(outcome.synthesizedResults),
            droppedOrphanResults: Int(outcome.droppedOrphanResults)
        )
    }
}

// MARK: - Codecs

public struct RustClaudeTranscriptCodec: TranscriptLineReading, TranscriptWriting {
    public let agent: SessionKit.AgentKind = .claudeCode
    private let core: ClaudeCodec

    public init(
        homeDirectory: URL = userHome,
        cliVersion: String = "2.1.119",
        permissionMode: String = "default",
        gitBranch: String? = nil,
        images: FlotillaCore.ImageDownsampler = ImageIODownsampler()
    ) {
        core = ClaudeCodec(home: homeDirectory.path, cliVersion: cliVersion, permissionMode: permissionMode, gitBranch: gitBranch, images: images)
    }

    public func transcriptURL(sessionID: String, workingDirectory: URL) throws -> URL? {
        core.transcriptPath(sessionId: sessionID, workingDirectory: workingDirectory.path).map { URL(fileURLWithPath: $0) }
    }

    public func embeddedSessionID(at url: URL) throws -> String? {
        try bridged { try core.embeddedSessionId(path: url.path) }
    }

    public func readNative(at url: URL) throws -> [TranscriptKit.CanonicalEntry] {
        fromCore(try bridged { try core.readNative(path: url.path) })
    }

    public func readRecords(_ lines: [Substring]) -> [TranscriptKit.CanonicalEntry] {
        fromCore(core.readRecords(lines: lines.map(String.init)))
    }

    public func sanitize(_ entries: [TranscriptKit.CanonicalEntry]) -> [TranscriptKit.CanonicalEntry] {
        fromCore(core.sanitize(entries: toCore(entries)))
    }

    public func writeNative(_ entries: [TranscriptKit.CanonicalEntry], workingDirectory: URL, sessionID: String) async throws -> TranscriptKit.ResumeHandle {
        handle(try bridged { try core.writeNative(entries: toCore(entries), workingDirectory: workingDirectory.path, sessionId: sessionID) })
    }

    public func removeNativeState(sessionID: String, workingDirectory: URL) throws {
        core.removeNativeState(sessionId: sessionID, workingDirectory: workingDirectory.path)
    }
}

public struct RustCodexTranscriptCodec: TranscriptLineReading, TranscriptWriting {
    public let agent: SessionKit.AgentKind = .codexCLI
    private let core: CodexCodec

    public init(
        homeDirectory: URL = userHome,
        cliVersion: String = "0.125.0",
        modelProvider: String = "openai",
        model: String = "gpt-5-codex",
        fixedNow: Date? = nil,
        images: FlotillaCore.ImageDownsampler = ImageIODownsampler()
    ) {
        core = CodexCodec(home: homeDirectory.path, cliVersion: cliVersion, modelProvider: modelProvider, model: model, fixedNow: fixedNow, images: images)
    }

    public func transcriptURL(sessionID: String, workingDirectory: URL) throws -> URL? {
        core.transcriptPath(sessionId: sessionID, workingDirectory: workingDirectory.path).map { URL(fileURLWithPath: $0) }
    }

    public func embeddedSessionID(at url: URL) throws -> String? {
        try bridged { try core.embeddedSessionId(path: url.path) }
    }

    public func readNative(at url: URL) throws -> [TranscriptKit.CanonicalEntry] {
        fromCore(try bridged { try core.readNative(path: url.path) })
    }

    public func readRecords(_ lines: [Substring]) -> [TranscriptKit.CanonicalEntry] {
        fromCore(core.readRecords(lines: lines.map(String.init)))
    }

    public func discoverSession(workingDirectory: URL, since: Date) throws -> (sessionID: String, url: URL)? {
        discovered(core.discoverSession(workingDirectory: workingDirectory.path, since: since))
    }

    public func sanitize(_ entries: [TranscriptKit.CanonicalEntry]) -> [TranscriptKit.CanonicalEntry] {
        fromCore(core.sanitize(entries: toCore(entries)))
    }

    public func writeNative(_ entries: [TranscriptKit.CanonicalEntry], workingDirectory: URL, sessionID: String) async throws -> TranscriptKit.ResumeHandle {
        handle(try bridged { try core.writeNative(entries: toCore(entries), workingDirectory: workingDirectory.path, sessionId: sessionID) })
    }

    public func removeNativeState(sessionID: String, workingDirectory: URL) throws {
        core.removeNativeState(sessionId: sessionID, workingDirectory: workingDirectory.path)
    }
}

public struct RustCursorTranscriptCodec: TranscriptLineReading, TranscriptWriting {
    public let agent: SessionKit.AgentKind = .cursorAgent
    private let core: CursorCodec
    private let seedStore: CursorTranscriptCodec.StoreSeeding?

    public init(
        homeDirectory: URL = userHome,
        fixedNow: Date? = nil,
        images: FlotillaCore.ImageDownsampler = ImageIODownsampler(),
        seedStore: CursorTranscriptCodec.StoreSeeding? = nil
    ) {
        core = CursorCodec(home: homeDirectory.path, fixedNow: fixedNow, images: images)
        self.seedStore = seedStore
    }

    public func transcriptURL(sessionID: String, workingDirectory: URL) throws -> URL? {
        core.transcriptPath(sessionId: sessionID, workingDirectory: workingDirectory.path).map { URL(fileURLWithPath: $0) }
    }

    public func embeddedSessionID(at url: URL) throws -> String? {
        core.embeddedSessionId(path: url.path)
    }

    public func readNative(at url: URL) throws -> [TranscriptKit.CanonicalEntry] {
        fromCore(try bridged { try core.readNative(path: url.path) })
    }

    public func readRecords(_ lines: [Substring]) -> [TranscriptKit.CanonicalEntry] {
        fromCore(core.readRecords(lines: lines.map(String.init)))
    }

    public func discoverSession(workingDirectory: URL, since: Date) throws -> (sessionID: String, url: URL)? {
        discovered(core.discoverSession(workingDirectory: workingDirectory.path, since: since))
    }

    public func sanitize(_ entries: [TranscriptKit.CanonicalEntry]) -> [TranscriptKit.CanonicalEntry] {
        fromCore(core.sanitize(entries: toCore(entries)))
    }

    public func writeNative(_ entries: [TranscriptKit.CanonicalEntry], workingDirectory: URL, sessionID: String) async throws -> TranscriptKit.ResumeHandle {
        let written = handle(try bridged { try core.writeNative(entries: toCore(entries), workingDirectory: workingDirectory.path, sessionId: sessionID) })
        try await seedStore?(sessionID, workingDirectory, entries)
        return written
    }

    public func removeNativeState(sessionID: String, workingDirectory: URL) throws {
        core.removeNativeState(sessionId: sessionID, workingDirectory: workingDirectory.path)
    }
}

public struct RustAntigravityTranscriptCodec: TranscriptReading, TranscriptWriting {
    public let agent: SessionKit.AgentKind = .antigravity
    private let core: AntigravityCodec

    public init(
        brainDirectory: URL = userHome.appendingPathComponent(".gemini/antigravity-cli/brain", isDirectory: true),
        fixedNow: Date? = nil
    ) {
        core = AntigravityCodec(brain: brainDirectory.path, fixedNow: fixedNow)
    }

    public func transcriptURL(sessionID: String, workingDirectory: URL) throws -> URL? {
        core.transcriptPath(sessionId: sessionID, workingDirectory: workingDirectory.path).map { URL(fileURLWithPath: $0) }
    }

    public func embeddedSessionID(at url: URL) throws -> String? {
        core.embeddedSessionId(path: url.path)
    }

    public func readNative(at url: URL) throws -> [TranscriptKit.CanonicalEntry] {
        fromCore(try bridged { try core.readNative(path: url.path) })
    }

    public func discoverSession(workingDirectory: URL, since: Date) throws -> (sessionID: String, url: URL)? {
        discovered(core.discoverSession(workingDirectory: workingDirectory.path, since: since))
    }

    public func sanitize(_ entries: [TranscriptKit.CanonicalEntry]) -> [TranscriptKit.CanonicalEntry] {
        fromCore(core.sanitize(entries: toCore(entries)))
    }

    public func writeNative(_ entries: [TranscriptKit.CanonicalEntry], workingDirectory: URL, sessionID: String) async throws -> TranscriptKit.ResumeHandle {
        handle(try bridged { try core.writeNative(entries: toCore(entries), workingDirectory: workingDirectory.path, sessionId: sessionID) })
    }

    public func removeNativeState(sessionID: String, workingDirectory: URL) throws {
        core.removeNativeState(sessionId: sessionID, workingDirectory: workingDirectory.path)
    }
}

/// OpenCode's files in Rust; its CLI (export, import, delete) stays with the
/// injected runners, as in `OpenCodeTranscriptCodec`.
public struct RustOpenCodeTranscriptCodec: TranscriptReading, TranscriptWriting {
    public let agent: SessionKit.AgentKind = .openCode
    private let core: OpenCodeCodec
    private let exportSession: OpenCodeTranscriptCodec.SessionExporting?
    private let deleteSession: OpenCodeTranscriptCodec.SessionDeleting?
    private let importSession: OpenCodeTranscriptCodec.SessionImporting

    public init(
        stagingDirectory: URL = FileManager.default.temporaryDirectory
            .appendingPathComponent("flotilla-opencode-import", isDirectory: true),
        providerID: String = "opencode",
        modelID: String = "big-pickle",
        agentMode: String = "build",
        openCodeVersion: String = "1.18.34",
        fixedNow: Date? = nil,
        exportSession: OpenCodeTranscriptCodec.SessionExporting? = nil,
        deleteSession: OpenCodeTranscriptCodec.SessionDeleting? = nil,
        importSession: @escaping OpenCodeTranscriptCodec.SessionImporting
    ) {
        core = OpenCodeCodec(
            staging: stagingDirectory.path,
            providerId: providerID,
            modelId: modelID,
            agentMode: agentMode,
            version: openCodeVersion,
            fixedNow: fixedNow
        )
        self.exportSession = exportSession
        self.deleteSession = deleteSession
        self.importSession = importSession
    }

    public func transcriptURL(sessionID: String, workingDirectory: URL) throws -> URL? {
        guard let exportSession else { return nil }
        let destination = URL(fileURLWithPath: try bridged { try core.exportPath(sessionId: sessionID) })
        return try exportSession(sessionID, workingDirectory, destination)
    }

    public func embeddedSessionID(at url: URL) throws -> String? {
        try bridged { try core.embeddedSessionId(path: url.path) }
    }

    public func readNative(at url: URL) throws -> [TranscriptKit.CanonicalEntry] {
        fromCore(try bridged { try core.readNative(path: url.path) })
    }

    public func sanitize(_ entries: [TranscriptKit.CanonicalEntry]) -> [TranscriptKit.CanonicalEntry] {
        fromCore(core.sanitize(entries: toCore(entries)))
    }

    public func writeNative(_ entries: [TranscriptKit.CanonicalEntry], workingDirectory: URL, sessionID: String) async throws -> TranscriptKit.ResumeHandle {
        let written = handle(try bridged {
            try core.writeImportPayload(entries: toCore(entries), workingDirectory: workingDirectory.path, sessionId: sessionID)
        })
        if let file = written.transcriptURL {
            try await importSession(file)
        }
        return written
    }

    public func removeNativeState(sessionID: String, workingDirectory: URL) throws {
        try deleteSession?(sessionID, workingDirectory)
        core.removeStaged(sessionId: sessionID)
    }
}
