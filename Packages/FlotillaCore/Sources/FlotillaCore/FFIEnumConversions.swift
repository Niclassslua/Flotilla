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

// MARK: - FFI SessionWaitingReason Conversions

extension FlotillaCore.SessionWaitingReason {
    var swift: SessionKit.SessionWaitingReason {
        switch self {
        case .permission: return .permission
        case .question: return .question
        case .planApproval: return .planApproval
        }
    }
}

extension SessionKit.SessionWaitingReason {
    var ffi: FlotillaCore.SessionWaitingReason {
        switch self {
        case .permission: return .permission
        case .question: return .question
        case .planApproval: return .planApproval
        case .ci: return .permission  // Map .ci to .permission as fallback
        }
    }
}

