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
