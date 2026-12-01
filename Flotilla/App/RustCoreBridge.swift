// Kept out of the files that use SessionKit's types: FlotillaCore defines
// twins of them (SessionStatus, AgentKind, …), so importing both makes those
// names ambiguous. Route Rust-backed pieces through this file instead.
import FlotillaCore
import SessionKit
import SettingsKit

extension SessionStatusMachine {
    /// Legality decided by the Rust core (docs/rust-core.md, M1).
    static let rustCore = SessionStatusMachine { from, to in
        // Convert SessionKit types to FlotillaCore types for the Rust call
        let ffiFfrom: FlotillaCore.SessionStatus? = from.map { s in
            switch s {
            case .working: return .working
            case .waitingForInput: return .waitingForInput
            case .readyForReview: return .readyForReview
            case .crashed: return .crashed
            }
        }
        let ffiTo: FlotillaCore.SessionStatus = {
            switch to {
            case .working: return .working
            case .waitingForInput: return .waitingForInput
            case .readyForReview: return .readyForReview
            case .crashed: return .crashed
            }
        }()
        return FlotillaCore.canTransition(from: ffiFfrom, to: ffiTo)
    }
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
typealias RustAgentEffortOption = FlotillaCore.CoreAgentEffortOption
typealias RustAgentModelProfile = FlotillaCore.CoreAgentModelProfile
typealias RustModelFamily = FlotillaCore.CoreModelFamily
typealias RustCoreEffortCatalog = FlotillaCore.CoreEffortCatalog
typealias RustCoreModelCatalog = FlotillaCore.CoreModelCatalog
typealias RustOpenCodeSubscription = FlotillaCore.CoreOpenCodeSubscription
typealias RustAgentCommandResult = FlotillaCore.CoreAgentCommandResult
typealias RustAgentCommandRunner = FlotillaCore.CoreAgentCommandRunner
typealias RustCoreTmux = FlotillaCore.CoreTmux
typealias RustCoreTmuxConfig = FlotillaCore.CoreTmuxConfig
typealias RustCoreTmuxServerLifetime = FlotillaCore.CoreTmuxServerLifetime
typealias RustCoreTmuxWrapPlan = FlotillaCore.CoreTmuxWrapPlan
typealias RustCoreTmuxSize = FlotillaCore.CoreTmuxSize
typealias RustCoreTmuxPaneExit = FlotillaCore.CoreTmuxPaneExit
typealias RustCoreTmuxEnsureStatus = FlotillaCore.CoreTmuxEnsureStatus
typealias RustCoreTmuxEnsureResult = FlotillaCore.CoreTmuxEnsureResult
typealias RustCoreTmuxSupervisor = FlotillaCore.CoreTmuxSupervisor
typealias RustCoreHooks = FlotillaCore.CoreHooks
typealias RustHookTailer = FlotillaCore.CoreHookTailerBridge
typealias RustHookTailStart = FlotillaCore.CoreHookTailStart
typealias RustHookPermissionRequest = FlotillaCore.CoreHookPermissionRequest
typealias RustHookSessionIdentity = FlotillaCore.CoreHookSessionIdentity
typealias RustHookGlobalConfigPaths = FlotillaCore.CoreHookGlobalConfigPaths
typealias RustCursorDialog = FlotillaCore.CoreCursorDialog
typealias RustCoreSessionStatusCoordinator = FlotillaCore.CoreSessionStatusCoordinator
typealias RustHookSessionStatusObservation = FlotillaCore.HookSessionStatusObservation
typealias RustCoreSessionObservationSource = FlotillaCore.CoreSessionObservationSource
typealias RustCoreSessionObservationOutcome = FlotillaCore.CoreSessionObservationOutcome
typealias RustCoreRestoreFailureKind = FlotillaCore.CoreRestoreFailureKind
typealias RustCoreSessionLifecycle = FlotillaCore.CoreSessionLifecycle

extension FlotillaCore.CoreOpenCodeSubscription {
    init(_ subscription: SettingsKit.OpenCodeSubscription) {
        switch subscription {
        case .none: self = .none
        case .zen: self = .zen
        case .go: self = .go
        }
    }
}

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
