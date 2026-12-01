import SessionKit

// MARK: - FFI AgentKind Conversions

extension FlotillaCore.AgentKind {
    var swift: SessionKit.AgentKind {
        switch self {
        case .claudeCode: return .claudeCode
        case .codexCli: return .codexCLI
        case .openCode: return .openCode
        case .antigravity: return .antigravity
        case .cursorAgent: return .cursorAgent
        }
    }
}

extension SessionKit.AgentKind {
    var ffi: FlotillaCore.AgentKind {
        switch self {
        case .claudeCode: return .claudeCode
        case .codexCLI: return .codexCli
        case .openCode: return .openCode
        case .antigravity: return .antigravity
        case .cursorAgent: return .cursorAgent
        }
    }
}

// MARK: - FFI SessionStatus Conversions

extension FlotillaCore.SessionStatus {
    var swift: SessionKit.SessionStatus {
        switch self {
        case .working: return .working
        case .waitingForInput: return .waitingForInput
        case .readyForReview: return .readyForReview
        case .crashed: return .crashed
        }
    }
}

extension SessionKit.SessionStatus {
    var ffi: FlotillaCore.SessionStatus {
        switch self {
        case .working: return .working
        case .waitingForInput: return .waitingForInput
        case .readyForReview: return .readyForReview
        case .crashed: return .crashed
        }
    }
}

// MARK: - FFI SessionWaitingReason Conversions

extension FlotillaCore.SessionWaitingReason {
    var swift: SessionKit.SessionWaitingReason {
        switch self {
        case .permission: return .permission
        case .question: return .question
        case .planApproval: return .planApproval
        case .ci: return .ci
        }
    }
}

extension SessionKit.SessionWaitingReason {
    var ffi: FlotillaCore.SessionWaitingReason {
        switch self {
        case .permission: return .permission
        case .question: return .question
        case .planApproval: return .planApproval
        case .ci: return .ci
        }
    }
}

