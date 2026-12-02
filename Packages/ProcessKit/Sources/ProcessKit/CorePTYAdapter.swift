import FlotillaCore
import Foundation

/// `PTYProcessProtocol` adapter backed by Rust's `CoreTerminalStream`.
///
/// Routes binary PTY output directly to `OutputBroadcaster` without touching
/// the JSON `Core` event bus, and forwards `writeInput`, `resize`, `detach`,
/// `lastInputAt`, `lastResizeAt`, and `terminationHandler`.
public final class CorePTYAdapter: PTYProcessProtocol, @unchecked Sendable {
    private final class SinkAdapter: TerminalStreamSink {
        private let onData: @Sendable (Data) -> Void
        private let onExitCode: @Sendable (Int32) -> Void

        init(
            onData: @escaping @Sendable (Data) -> Void,
            onExitCode: @escaping @Sendable (Int32) -> Void
        ) {
            self.onData = onData
            self.onExitCode = onExitCode
        }

        func onOutput(data: Data) {
            onData(data)
        }

        func onExit(exitCode: Int32) {
            onExitCode(exitCode)
        }
    }

    public let id: UUID
    public var outputStream: AsyncStream<Data> { broadcaster.subscribe() }

    private let broadcaster = OutputBroadcaster()
    private let lock = NSLock()
    private var stream: CoreTerminalStream?
    private var _terminationHandler: ((Int32) -> Void)?

    public var terminationHandler: ((Int32) -> Void)? {
        get {
            lock.lock()
            defer { lock.unlock() }
            return _terminationHandler
        }
        set {
            lock.lock()
            defer { lock.unlock() }
            _terminationHandler = newValue
        }
    }

    public var isRunning: Bool {
        lock.lock()
        let current = stream
        lock.unlock()
        return current?.isRunning() ?? false
    }

    public var lastResizeAt: Date? {
        lock.lock()
        let current = stream
        lock.unlock()
        return current?.lastResizeAtUnixMs().map {
            Date(timeIntervalSince1970: Double($0) / 1000.0)
        }
    }

    public var lastInputAt: Date? {
        lock.lock()
        let current = stream
        lock.unlock()
        return current?.lastInputAtUnixMs().map {
            Date(timeIntervalSince1970: Double($0) / 1000.0)
        }
    }

    public init(id: UUID = UUID()) {
        self.id = id
    }

    public func start(
        executable: URL,
        arguments: [String],
        environment: [String: String],
        workingDirectory: URL,
        initialSize: PTYSize
    ) throws {
        lock.lock()
        if stream?.isRunning() == true {
            lock.unlock()
            throw PTYProcessError.alreadyRunning
        }
        lock.unlock()

        let sink = SinkAdapter(
            onData: { [weak self] data in
                self?.broadcaster.broadcast(data)
            },
            onExitCode: { [weak self] code in
                guard let self else { return }
                self.broadcaster.finish()
                self.lock.lock()
                let handler = self._terminationHandler
                self.lock.unlock()
                handler?(code)
            }
        )

        do {
            let attached = try CoreTerminalStream.attach(
                executable: executable.path,
                arguments: arguments,
                environment: environment,
                workingDirectory: workingDirectory.path,
                cols: UInt16(clamping: max(1, initialSize.cols)),
                rows: UInt16(clamping: max(1, initialSize.rows)),
                sink: sink
            )
            lock.lock()
            stream = attached
            lock.unlock()
        } catch {
            throw PTYProcessError.failedToOpenPTY
        }
    }

    public func send(input: Data) {
        lock.lock()
        let current = stream
        lock.unlock()
        _ = current?.writeInput(data: input)
    }

    public func resize(_ size: PTYSize) {
        lock.lock()
        let current = stream
        lock.unlock()
        _ = current?.resize(
            cols: UInt16(clamping: max(1, size.cols)),
            rows: UInt16(clamping: max(1, size.rows))
        )
    }

    public func terminate() {
        lock.lock()
        let current = stream
        stream = nil
        lock.unlock()
        current?.detach()
        broadcaster.finish()
    }
}
