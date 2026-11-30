// Kept out of the files that use SessionKit's types: FlotillaCore defines
// twins of them (SessionStatus, AgentKind, …), so importing both makes those
// names ambiguous. Route Rust-backed pieces through this file instead.
import FlotillaCore
import SessionKit

extension SessionStatusMachine {
    /// Legality decided by the Rust core (docs/rust-core.md, M1).
    static let rustCore = SessionStatusMachine.core
}

import TranscriptKit

extension ToolCallPairing {
    /// `pair(_:)`, decided by the Rust core.
    static func rust(_ entries: [TranscriptKit.CanonicalEntry]) -> Outcome {
        core(entries)
    }
}

typealias RustAgentDescriptor = FlotillaCore.CoreAgentDescriptor
typealias RustLaunchPlan = FlotillaCore.CoreLaunchPlan
typealias RustResumeIntent = FlotillaCore.CoreResumeIntent
typealias RustCoreAgents = FlotillaCore.CoreAgents

/// The transcript codecs the Mac app ships, implemented in the Rust core.
/// TranscriptKit's Swift codecs remain for iOS.
enum RustTranscriptCodecs {
    static func claude() -> any TranscriptLineReading & TranscriptWriting { RustClaudeTranscriptCodec() }
    static func codex() -> any TranscriptLineReading & TranscriptWriting { RustCodexTranscriptCodec() }
    static func antigravity() -> any TranscriptReading & TranscriptWriting { RustAntigravityTranscriptCodec() }

    static func cursor(seedStore: CursorTranscriptCodec.StoreSeeding? = nil) -> any TranscriptLineReading & TranscriptWriting {
        RustCursorTranscriptCodec(seedStore: seedStore)
    }

    static func openCode(
        exportSession: @escaping OpenCodeTranscriptCodec.SessionExporting,
        deleteSession: @escaping OpenCodeTranscriptCodec.SessionDeleting,
        importSession: @escaping OpenCodeTranscriptCodec.SessionImporting
    ) -> any TranscriptReading & TranscriptWriting {
        RustOpenCodeTranscriptCodec(exportSession: exportSession, deleteSession: deleteSession, importSession: importSession)
    }
}
