import FlotillaCore
import Foundation
import SessionKit

/// Watches one session's screen via the Rust screen classifier and reports
/// what it says the session is doing. Polls rather than reacting to output,
/// because the screen is a level: re-reading it is always safe and always
/// current.
public final class SessionScreenMonitor: @unchecked Sendable {
    private let sessionID: UUID
    private let reader: SessionScreenReading
    private let agent: SessionKit.AgentKind?
    private let pollInterval: Duration
    private let maximumPollInterval: Duration
    private let continuation: AsyncStream<SessionStatusObservation>.Continuation
    public let observationStream: AsyncStream<SessionStatusObservation>
    private let taskLock = NSLock()
    private var task: Task<Void, Never>?

    public init(
        sessionID: UUID,
        reader: SessionScreenReading,
        agent: SessionKit.AgentKind? = nil,
        pollInterval: Duration = .milliseconds(900),
        maximumPollInterval: Duration = .milliseconds(3600)
    ) {
        self.sessionID = sessionID
        self.reader = reader
        self.agent = agent
        self.pollInterval = pollInterval
        self.maximumPollInterval = maximumPollInterval
        var continuation: AsyncStream<SessionStatusObservation>.Continuation!
        self.observationStream = AsyncStream { continuation = $0 }
        self.continuation = continuation
    }

    public func start() {
        taskLock.lock()
        defer { taskLock.unlock() }
        guard task == nil else { return }
        let sessionID = self.sessionID
        let reader = self.reader
        let agent = self.agent
        let pollInterval = self.pollInterval
        let maximumPollInterval = self.maximumPollInterval
        let continuation = self.continuation

        task = Task {
            var previousScreen: String?
            var previousObservation: SessionStatusObservation?
            var interval = pollInterval

            while !Task.isCancelled {
                if let screen = await reader.readScreen(for: sessionID) {
                    if screen != previousScreen {
                        previousScreen = screen
                        interval = pollInterval
                        if let coreObs = CoreHooks.observeScreen(screen, agent: agent) {
                            let observation = SessionStatusObservation(
                                coreObs.status,
                                waitingReason: coreObs.waitingReason,
                                cause: coreObs.cause,
                                suggestsAgentExit: coreObs.suggestsAgentExit,
                                endsTurn: coreObs.endsTurn
                            )
                            if observation != previousObservation {
                                previousObservation = observation
                                continuation.yield(observation)
                            }
                        }
                    } else {
                        interval = min(interval * 2, maximumPollInterval)
                    }
                }
                try? await Task.sleep(for: interval)
            }
        }
    }

    public func stop() {
        taskLock.lock()
        let taskToCancel = task
        task = nil
        taskLock.unlock()
        taskToCancel?.cancel()
    }

    deinit {
        task?.cancel()
        continuation.finish()
    }
}
