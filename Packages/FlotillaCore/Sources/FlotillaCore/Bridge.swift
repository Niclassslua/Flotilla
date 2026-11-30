import SessionKit

/// Delivers the core's events, which arrive on its worker thread, as an
/// `AsyncStream` that a `@MainActor` consumer iterates in order.
///
/// ```swift
/// let events = CoreEventStream()
/// let core = Core(sink: events)
/// Task { @MainActor in for await event in events.stream { … } }
/// ```
public final class CoreEventStream: EventSink {
    public let stream: AsyncStream<Event>
    private let continuation: AsyncStream<Event>.Continuation

    public init() {
        // ponytail: unbounded so no event is ever dropped (ordering contract); bound with
        // backpressure in the core once high-volume producers (PTY output) go through it.
        (stream, continuation) = AsyncStream.makeStream(bufferingPolicy: .unbounded)
    }

    public func onEvent(event: Event) {
        continuation.yield(event)
    }
}

extension SessionStatusMachine {
    /// A status machine whose legality rule runs in the Rust core.
    public static let core = SessionStatusMachine { from, to in
        FlotillaCore.canTransition(from: from.map(FlotillaCore.SessionStatus.init), to: FlotillaCore.SessionStatus(to))
    }
}

// Bridge mapping into the Swift model package, so app code keeps SessionKit types.
extension SessionKit.SessionStatus {
    public init(_ status: FlotillaCore.SessionStatus) {
        switch status {
        case .working: self = .working
        case .waitingForInput: self = .waitingForInput
        case .readyForReview: self = .readyForReview
        case .crashed: self = .crashed
        }
    }
}

extension FlotillaCore.SessionStatus {
    public init(_ status: SessionKit.SessionStatus) {
        switch status {
        case .working: self = .working
        case .waitingForInput: self = .waitingForInput
        case .readyForReview: self = .readyForReview
        case .crashed: self = .crashed
        }
    }
}

extension SessionKit.SessionWaitingReason {
    public init(_ reason: FlotillaCore.SessionWaitingReason) {
        switch reason {
        case .permission: self = .permission
        case .question: self = .question
        case .planApproval: self = .planApproval
        }
    }
}

extension FlotillaCore.SessionWaitingReason {
    public init(_ reason: SessionKit.SessionWaitingReason) {
        switch reason {
        case .permission: self = .permission
        case .question: self = .question
        case .planApproval: self = .planApproval
        }
    }
}

extension SessionKit.AgentKind {
    public init(_ agent: FlotillaCore.AgentKind) {
        switch agent {
        case .claudeCode: self = .claudeCode
        case .codexCli: self = .codexCLI
        case .openCode: self = .openCode
        case .antigravity: self = .antigravity
        case .cursorAgent: self = .cursorAgent
        }
    }
}

extension FlotillaCore.AgentKind {
    public init(_ agent: SessionKit.AgentKind) {
        switch agent {
        case .claudeCode: self = .claudeCode
        case .codexCLI: self = .codexCli
        case .openCode: self = .openCode
        case .antigravity: self = .antigravity
        case .cursorAgent: self = .cursorAgent
        }
    }
}

extension SessionKit.AgentEffort {
    public init(_ effort: FlotillaCore.AgentEffort) {
        switch effort {
        case .minimal: self = .minimal
        case .low: self = .low
        case .medium: self = .medium
        case .high: self = .high
        case .xhigh: self = .xhigh
        case .max: self = .max
        case .ultra: self = .ultra
        }
    }
}

extension FlotillaCore.AgentEffort {
    public init(_ effort: SessionKit.AgentEffort) {
        switch effort {
        case .minimal: self = .minimal
        case .low: self = .low
        case .medium: self = .medium
        case .high: self = .high
        case .xhigh: self = .xhigh
        case .max: self = .max
        case .ultra: self = .ultra
        }
    }
}

extension SessionKit.SessionMode {
    public init(_ mode: FlotillaCore.SessionMode) {
        switch mode {
        case .act: self = .act
        case .plan: self = .plan
        }
    }
}

extension FlotillaCore.SessionMode {
    public init(_ mode: SessionKit.SessionMode) {
        switch mode {
        case .act: self = .act
        case .plan: self = .plan
        }
    }
}

extension SessionKit.CheckoutMode {
    public init(_ mode: FlotillaCore.CheckoutMode) {
        switch mode {
        case .mainCheckout: self = .mainCheckout
        case .newWorktree: self = .newWorktree
        }
    }
}

extension FlotillaCore.CheckoutMode {
    public init(_ mode: SessionKit.CheckoutMode) {
        switch mode {
        case .mainCheckout: self = .mainCheckout
        case .newWorktree: self = .newWorktree
        }
    }
}
