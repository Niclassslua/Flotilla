import SessionKit

// MARK: - FFI AgentKind Conversions

extension FlotillaCore.AgentKind {
    public var swift: SessionKit.AgentKind {
        switch self {
        case .claudeCode: return .claudeCode
        case .codexCli: return .codexCLI
        case .openCode: return .openCode
        case .antigravity: return .antigravity
        case .cursorAgent: return .cursorAgent
        case .pi: return .pi
        }
    }
}

extension SessionKit.AgentKind {
    public var ffi: FlotillaCore.AgentKind {
        switch self {
        case .claudeCode: return .claudeCode
        case .codexCLI: return .codexCli
        case .openCode: return .openCode
        case .antigravity: return .antigravity
        case .cursorAgent: return .cursorAgent
        case .pi: return .pi
        }
    }
}

// MARK: - FFI SessionStatus Conversions

extension FlotillaCore.SessionStatus {
    public var swift: SessionKit.SessionStatus {
        switch self {
        case .working: return .working
        case .waitingForInput: return .waitingForInput
        case .readyForReview: return .readyForReview
        case .crashed: return .crashed
        }
    }
}

extension SessionKit.SessionStatus {
    public var ffi: FlotillaCore.SessionStatus {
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
    public var swift: SessionKit.SessionWaitingReason {
        switch self {
        case .permission: return .permission
        case .question: return .question
        case .planApproval: return .planApproval
        case .ci: return .ci
        }
    }
}

extension SessionKit.SessionWaitingReason {
    public var ffi: FlotillaCore.SessionWaitingReason {
        switch self {
        case .permission: return .permission
        case .question: return .question
        case .planApproval: return .planApproval
        case .ci: return .ci
        }
    }
}

// MARK: - FFI CheckoutMode Conversions

extension FlotillaCore.CheckoutMode {
    public var swift: SessionKit.CheckoutMode {
        switch self {
        case .mainCheckout: return .mainCheckout
        case .newWorktree: return .newWorktree
        }
    }

    init(_ swift: SessionKit.CheckoutMode) {
        self = swift.ffi
    }
}

extension SessionKit.CheckoutMode {
    public var ffi: FlotillaCore.CheckoutMode {
        switch self {
        case .mainCheckout: return .mainCheckout
        case .newWorktree: return .newWorktree
        }
    }

    init(_ ffi: FlotillaCore.CheckoutMode) {
        self = ffi.swift
    }
}

