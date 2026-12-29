import XCTest
import Network
import SessionKit
import CompanionKit
@testable import FlotillaCompanion
import TranscriptUI

/// A Mac stand-in: a real `CompanionServer` on loopback that answers requests
/// and can push fleet snapshots.
private final class FakeMac: @unchecked Sendable {
    let lock = NSLock()
    let identity = CompanionIdentity()
    let macID = "mac-test"
    var secret: Data? = Handshake.randomSecret()
    var devices: [String: Data] = [:]
    var revoked: Set<String> = []
    var peers: [ServerSideSession] = []
    var received: [CompanionRequest] = []
    var fleet: FleetSnapshot
    private(set) var server: CompanionServer!
    private(set) var port: UInt16 = 0

    init(sessions: [CompanionSession]) {
        fleet = FleetSnapshot(macID: macID, macName: "Test Mac", sessions: sessions, projects: [], catalog: .fallback)
    }

    func start() async throws {
        let ready = AsyncStream<UInt16>.makeStream()
        server = CompanionServer(
            advertisesBonjour: false,
            context: { [self] in
                Handshake.ServerContext(
                    macID: macID,
                    macName: "Test Mac",
                    identity: identity,
                    deviceKey: { id in
                        try self.lock.withLock {
                            if self.revoked.contains(id) { throw RejectReason.revoked }
                            return self.devices[id]
                        }
                    },
                    verifyPairing: { transcript, proof in
                        try self.lock.withLock {
                            guard let secret = self.secret, Handshake.isValidPairingProof(proof, transcript: transcript, secret: secret) else {
                                throw RejectReason.pairingInvalid
                            }
                            self.secret = nil
                        }
                    }
                )
            },
            onPeer: { [self] peer in
                let snapshot = lock.withLock {
                    devices[peer.hello.deviceID] = peer.hello.deviceKey
                    revoked.remove(peer.hello.deviceID)
                    peers.append(peer.session)
                    return fleet
                }
                try? peer.session.send(.fleet(snapshot))
                Task {
                    for try await message in peer.session.messages {
                        if case .revoke = message {
                            self.lock.withLock {
                                self.devices[peer.hello.deviceID] = nil
                                self.revoked.insert(peer.hello.deviceID)
                            }
                            peer.session.close()
                            continue
                        }
                        if case .subscribe(let sessionID) = message {
                            let transcript = SessionTranscript(events: [TranscriptEvent(id: "0", content: .assistantMessage(text: "Arrived", timestamp: Date(timeIntervalSince1970: 1_700_000_000)))])
                            try? peer.session.send(.transcriptSnapshot(sessionID: sessionID, revision: 1, transcript))
                            continue
                        }
                        guard case .request(let id, let request) = message else { continue }
                        self.lock.withLock { self.received.append(request) }
                        let response: CompanionResponse = switch request {
                        case .answer: .answer(.accepted)
                        case .sendPrompt(_, let text) where text == "fail": .failure(message: "Nope")
                        default: .ok
                        }
                        try? peer.session.send(.response(id: id, response))
                    }
                }
            },
            onStateChange: { state in
                if case .listening(let port) = state { ready.continuation.yield(port) }
            }
        )
        server.start(preferredPort: nil)
        for await port in ready.stream {
            self.port = port
            break
        }
    }

    func push(_ snapshot: FleetSnapshot) {
        let targets = lock.withLock {
            fleet = snapshot
            return peers
        }
        targets.forEach { try? $0.send(.fleet(snapshot)) }
    }

    var payload: PairingPayload {
        PairingPayload(
            macID: macID,
            macName: "Test Mac",
            macKey: identity.publicKey,
            secret: lock.withLock { secret } ?? Data(count: 32),
            expiresAt: .now.addingTimeInterval(300),
            candidates: [
                HostCandidate(kind: .tailscale, host: "127.0.0.1", port: 9),
                HostCandidate(kind: .lan, host: "127.0.0.1", port: port),
            ]
        )
    }
}

@MainActor
final class RemoteCompanionTests: XCTestCase {
    func testCacheWriterPersistsNewestUpdateBeforeBackgroundSuspension() async {
        let store = PairedMacStore.temporary()
        let writer = CompanionCacheWriter(store: store, macID: "test-mac")
        let first = PairedMacStore.Cache(fleet: FleetSnapshot(macID: "test-mac", macName: "Before", sessions: [], projects: [], catalog: .fallback), transcripts: [:])
        let latest = PairedMacStore.Cache(fleet: FleetSnapshot(macID: "test-mac", macName: "After", sessions: [], projects: [], catalog: .fallback), transcripts: [:])
        await writer.schedule(first, revision: 1)
        await writer.flush(latest, revision: 2)
        await writer.schedule(first, revision: 1) // A delayed task must not restore stale content.
        XCTAssertEqual(store.loadCache("test-mac")?.fleet?.macName, "After")
        await writer.discard()
        await writer.schedule(latest, revision: 3)
        XCTAssertNil(store.loadCache("test-mac"), "removing a Mac must not let a delayed write restore its cache")
    }

    func testReceivedTimestampsSurviveTheCacheRoundTrip() async {
        let store = PairedMacStore.temporary()
        let writer = CompanionCacheWriter(store: store, macID: "test-mac")
        let sessionID = UUID()
        let fleetAt = Date(timeIntervalSince1970: 1_700_000_000)
        let transcriptAt = Date(timeIntervalSince1970: 1_700_000_500)
        let cache = PairedMacStore.Cache(
            fleet: FleetSnapshot(macID: "test-mac", macName: "Studio", sessions: [], projects: [], catalog: .fallback),
            transcripts: [sessionID: SessionTranscript()],
            fleetReceivedAt: fleetAt,
            transcriptsReceivedAt: [sessionID: transcriptAt]
        )
        await writer.flush(cache, revision: 1)

        let loaded = store.loadCache("test-mac")
        XCTAssertEqual(loaded?.fleetReceivedAt, fleetAt)
        XCTAssertEqual(loaded?.transcriptsReceivedAt[sessionID], transcriptAt)
    }

    func testPurgedSnapshotCannotBeRestoredByPendingOrLateCacheWrite() async {
        let persistence = PairedMacStore.temporary()
        let writer = CompanionCacheWriter(store: persistence, macID: "mac")
        let sessionID = UUID()
        let fleet = FleetSnapshot(macID: "mac", macName: "Still Paired", sessions: [], projects: [], catalog: .fallback)
        let stale = PairedMacStore.Cache(fleet: fleet, transcripts: [sessionID: SessionTranscript()])
        let cleared = PairedMacStore.Cache(fleet: fleet, transcripts: [:])
        await writer.schedule(stale, revision: 1)
        await writer.flush(cleared, revision: 2)
        await writer.schedule(stale, revision: 1)
        try? await Task.sleep(for: .milliseconds(450))
        XCTAssertEqual(persistence.loadCache("mac")?.transcripts.count, 0)
        XCTAssertEqual(persistence.loadCache("mac")?.fleet?.macName, "Still Paired")
    }

    func testClearingOneMacThenAllPreservesFleetPairingAndDrafts() async throws {
        let persistence = PairedMacStore.temporary()
        let firstID = UUID()
        let secondID = UUID()
        let now = Date()
        let records = ["first", "second"].map { id in
            PairedMacRecord(macID: id, name: id, macKey: Data(), candidates: [], pairedAt: now, lastSeen: now)
        }
        persistence.saveMacs(records)
        for (record, sessionID) in zip(records, [firstID, secondID]) {
            let session = CompanionSession(id: sessionID, title: record.name, agent: .claudeCode, model: "opus", status: .working, hasWorktree: false, isProcessLive: true, updatedAt: now)
            persistence.saveCache(.init(
                fleet: FleetSnapshot(macID: record.macID, macName: record.name, sessions: [session], projects: [], catalog: .fallback),
                transcripts: [sessionID: SessionTranscript(events: [.init(id: "1", content: .assistantMessage(text: record.name, timestamp: now))])],
                fleetReceivedAt: now,
                transcriptsReceivedAt: [sessionID: now]
            ), for: record.macID)
        }
        let data = RemoteCompanionDataSource(store: persistence, identityStore: InMemoryDeviceIdentityStore(), deviceName: "Test iPhone")
        let domain = "CacheControlsTests.\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: domain))
        defer { defaults.removePersistentDomain(forName: domain) }
        let companion = CompanionStore(data: data, defaults: defaults)
        companion.savePromptDraft("unsent", for: firstID)
        companion.savePlanRevisionDraft("revise", for: secondID)

        companion.clearCachedTranscripts(on: "first")
        await waitUntil { persistence.loadCache("first")?.transcripts.isEmpty == true }
        XCTAssertTrue(companion.transcript(for: firstID).events.isEmpty)
        XCTAssertEqual(companion.transcript(for: secondID).events.count, 1)
        XCTAssertEqual(persistence.loadCache("first")?.fleet?.macName, "first")
        XCTAssertNil(companion.transcriptReceivedAt(firstID))

        companion.clearAllCachedTranscripts()
        await waitUntil { persistence.loadCache("second")?.transcripts.isEmpty == true }
        XCTAssertEqual(persistence.loadMacs().count, 2)
        XCTAssertEqual(companion.sessions(on: "second").map(\.id), [secondID])
        XCTAssertTrue(companion.transcript(for: secondID).events.isEmpty)
        XCTAssertEqual(companion.promptDraft(for: firstID), "unsent")
        XCTAssertEqual(companion.planRevisionDraft(for: secondID), "revise")
    }

    func testForegroundExpiresOnlyTranscriptsSevenDaysPastLastReceipt() async {
        let persistence = PairedMacStore.temporary()
        let now = Date()
        let oldID = UUID()
        let freshID = UUID()
        let legacyID = UUID()
        let record = PairedMacRecord(macID: "offline", name: "Offline", macKey: Data(), candidates: [], pairedAt: now, lastSeen: now)
        persistence.saveMacs([record])
        let fleet = FleetSnapshot(macID: "offline", macName: "Offline", sessions: [], projects: [], catalog: .fallback)
        persistence.saveCache(.init(
            fleet: fleet,
            transcripts: [oldID: SessionTranscript(), freshID: SessionTranscript(), legacyID: SessionTranscript()],
            fleetReceivedAt: now.addingTimeInterval(-30 * 24 * 60 * 60),
            transcriptsReceivedAt: [oldID: now.addingTimeInterval(-8 * 24 * 60 * 60), freshID: now.addingTimeInterval(-2 * 24 * 60 * 60)]
        ), for: record.macID)
        let data = RemoteCompanionDataSource(store: persistence, identityStore: InMemoryDeviceIdentityStore(), deviceName: "Test iPhone")

        data.setActive(true)
        await waitUntil { persistence.loadCache("offline")?.transcripts[oldID] == nil }
        XCTAssertNil(data.connections[0].transcripts[oldID])
        XCTAssertNil(data.connections[0].transcripts[legacyID])
        XCTAssertNotNil(data.connections[0].transcripts[freshID])
        XCTAssertNotNil(persistence.loadCache("offline")?.transcripts[freshID])
        XCTAssertEqual(persistence.loadCache("offline")?.fleet?.macName, "Offline")
        XCTAssertEqual(persistence.loadCache("offline")?.fleetReceivedAt?.timeIntervalSince1970 ?? 0,
                       now.addingTimeInterval(-30 * 24 * 60 * 60).timeIntervalSince1970, accuracy: 0.001)
    }

    func testSessionCreatedBeforeFleetUpdateStillSubscribesWhenItAppears() async throws {
        let mac = FakeMac(sessions: [])
        try await mac.start()
        let data = RemoteCompanionDataSource(store: .temporary(), identityStore: InMemoryDeviceIdentityStore(), deviceName: "Test iPhone")
        data.setActive(true)
        let macID = try await data.pair(with: mac.payload) { _, _ in }
        let newSession = session()
        let revisionBeforeFleetUpdate = data.observationRevision
        data.focus(on: newSession.id)
        mac.push(FleetSnapshot(macID: macID, macName: "Test Mac", sessions: [newSession], projects: [], catalog: .fallback))
        await waitUntil { data.transcript(for: newSession.id).events.count == 1 }
        XCTAssertEqual(data.transcript(for: newSession.id).latestCompleteLine, "Arrived")
        XCTAssertGreaterThan(data.observationRevision, revisionBeforeFleetUpdate)
    }

    private func session(status: SessionStatus = .working) -> CompanionSession {
        CompanionSession(id: UUID(), title: "Fix tests", agent: .claudeCode, model: "opus", status: status, hasWorktree: false, isProcessLive: true, updatedAt: .now)
    }

    private func waitUntil(_ timeout: TimeInterval = 5, _ condition: () -> Bool) async {
        let deadline = Date().addingTimeInterval(timeout)
        while !condition() && Date() < deadline {
            try? await Task.sleep(for: .milliseconds(50))
        }
    }

    func testPairingDeliversTheFleetAndRequestsRoundTrip() async throws {
        let sample = session()
        let mac = FakeMac(sessions: [sample])
        try await mac.start()
        let data = RemoteCompanionDataSource(store: .temporary(), identityStore: InMemoryDeviceIdentityStore(), deviceName: "Test iPhone")
        data.setActive(true)

        var seen: [ConnectTarget: AttemptStatus] = [:]
        let macID = try await data.pair(with: mac.payload) { target, status in seen[target] = status }

        XCTAssertEqual(macID, mac.macID)
        await waitUntil { !data.sessions(on: macID).isEmpty }
        XCTAssertEqual(data.sessions(on: macID).map(\.id), [sample.id])
        XCTAssertTrue(data.macs.first?.isReachable ?? false)
        if case .connected(let path, _) = data.macs.first?.connection {
            XCTAssertEqual(path, .lan, "the dead Tailscale address must lose to the working LAN one")
        } else {
            XCTFail("expected a connection")
        }

        try await data.sendPrompt("Carry on", to: sample.id)
        XCTAssertEqual(mac.lock.withLock { mac.received }.last, .sendPrompt(sessionID: sample.id, text: "Carry on"))
        do {
            try await data.sendPrompt("fail", to: sample.id)
            XCTFail("a failure response must throw")
        } catch let error as CompanionActionError {
            XCTAssertEqual(error.message, "Nope")
        }
        XCTAssertEqual(data.transcript(for: sample.id).queuedPrompts.count, 1, "a prompt to a working session shows as queued")
    }

    func testACardAnsweredOnTheMacIsShownAsSuch() async throws {
        var waiting = session(status: .waitingForInput)
        waiting.waitingReason = .permission
        let mac = FakeMac(sessions: [waiting])
        let card = PendingInteraction(kind: .permission(PermissionRequest(tool: "Bash", summary: "ls")))
        mac.fleet.pending = [waiting.id: [card]]
        try await mac.start()
        let data = RemoteCompanionDataSource(store: .temporary(), identityStore: InMemoryDeviceIdentityStore(), deviceName: "Test iPhone")
        data.setActive(true)
        _ = try await data.pair(with: mac.payload) { _, _ in }
        await waitUntil { !data.pendingInteractions(for: waiting.id).isEmpty }

        var answered = mac.fleet
        answered.pending = [:]
        answered.sessions[0].status = .working
        mac.push(answered)
        await waitUntil { data.pendingInteractions(for: waiting.id).first?.resolution != nil }

        XCTAssertEqual(data.pendingInteractions(for: waiting.id).first?.resolution, .answeredOnMac(outcome: "Answered"))
    }

    func testCodexQuestionSelectionsAndFreeTextReachTheMacThroughThePhoneStore() async throws {
        var waiting = session(status: .waitingForInput)
        waiting.agent = .codexCLI
        let card = PendingInteraction(kind: .question([
            .init(id: "0", header: "Language", prompt: "Which language?", options: [.init(label: "Python"), .init(label: "Ruby")], allowsMultiple: false, allowsFreeText: true),
            .init(id: "1", header: "Name", prompt: "Project name?", options: [], allowsMultiple: false, allowsFreeText: true)
        ]))
        let mac = FakeMac(sessions: [waiting])
        mac.fleet.pending = [waiting.id: [card]]
        try await mac.start()
        defer { mac.server.stop(); mac.lock.withLock { mac.peers }.forEach { $0.close() } }
        let data = RemoteCompanionDataSource(store: .temporary(), identityStore: InMemoryDeviceIdentityStore(), deviceName: "Test iPhone")
        data.setActive(true)
        defer { data.setActive(false) }
        let domain = "CodexQuestionTests.\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: domain))
        defer { defaults.removePersistentDomain(forName: domain) }
        let store = CompanionStore(data: data, defaults: defaults)
        _ = try await store.pair(with: mac.payload) { _, _ in }
        await waitUntil { !store.pendingInteractions(for: waiting.id).isEmpty }
        XCTAssertEqual(store.pendingInteractions(for: waiting.id).map(\.kind), [card.kind])
        let answer = InteractionAnswer.questionAnswers([.init(stepID: "0", selected: ["Ruby"]), .init(stepID: "1", selected: [], other: "PhoneProject")])
        let outcome = await store.answer(card.id, in: waiting.id, with: answer)
        XCTAssertEqual(outcome, .accepted)
        XCTAssertEqual(mac.lock.withLock { mac.received }.last, .answer(sessionID: waiting.id, interactionID: card.id, answer: answer))
        var updated = mac.fleet
        updated.pending = [:]
        updated.sessions[0].status = .working
        mac.push(updated)
        await waitUntil { store.pendingInteractions(for: waiting.id).isEmpty }
        XCTAssertTrue(store.pendingInteractions(for: waiting.id).isEmpty)
        XCTAssertNil(store.actionError)
    }

    func testRevokedPhoneNeedsRepairing() async throws {
        let mac = FakeMac(sessions: [])
        try await mac.start()
        let store = PairedMacStore.temporary()
        let identity = InMemoryDeviceIdentityStore()
        let data = RemoteCompanionDataSource(store: store, identityStore: identity, deviceName: "Test iPhone")
        data.setActive(true)
        let macID = try await data.pair(with: mac.payload) { _, _ in }

        let deviceID = try identity.loadOrCreate().deviceID
        mac.lock.withLock {
            mac.devices[deviceID] = nil
            mac.revoked.insert(deviceID)
        }
        mac.lock.withLock { mac.peers }.forEach { $0.close() }

        await waitUntil(10) { data.macs.first?.connection == .needsRepairing(.revoked) }
        XCTAssertEqual(data.macs.first { $0.id == macID }?.connection, .needsRepairing(.revoked))
    }

    func testRemoveMacRevokesTrustOnTheMac() async throws {
        let mac = FakeMac(sessions: [])
        try await mac.start()
        let store = PairedMacStore.temporary()
        let identity = InMemoryDeviceIdentityStore()
        let data = RemoteCompanionDataSource(store: store, identityStore: identity, deviceName: "Test iPhone")
        data.setActive(true)
        let macID = try await data.pair(with: mac.payload) { _, _ in }
        await waitUntil { data.macs.first?.isReachable == true }

        let deviceID = try identity.loadOrCreate().deviceID
        XCTAssertNotNil(mac.lock.withLock { mac.devices[deviceID] })

        data.removeMac(macID)
        await waitUntil(5) {
            mac.lock.withLock { mac.revoked.contains(deviceID) && mac.devices[deviceID] == nil }
        }
        XCTAssertTrue(mac.lock.withLock { mac.revoked.contains(deviceID) })
        XCTAssertNil(mac.lock.withLock { mac.devices[deviceID] })
        XCTAssertNil(data.macs.first { $0.id == macID })
        XCTAssertTrue(store.loadMacs().isEmpty)
    }

    func testReconnectCancelsPendingBackoffAndRetriesImmediately() async throws {
        let mac = FakeMac(sessions: [])
        try await mac.start()
        let data = RemoteCompanionDataSource(store: .temporary(), identityStore: InMemoryDeviceIdentityStore(), deviceName: "Test iPhone")
        data.setActive(true)
        let macID = try await data.pair(with: mac.payload) { _, _ in }
        await waitUntil { data.macs.first?.isReachable == true }

        // Dropping the peer without revoking anything schedules the normal
        // ~1s backoff retry (sessionClosed's first retryDelays entry).
        mac.lock.withLock { mac.peers }.forEach { $0.close() }
        await waitUntil { data.macs.first?.isReachable == false }

        data.reconnect(macID)
        // A manual reconnect must land well inside the natural backoff
        // window, proving it didn't just wait the delay out.
        await waitUntil(0.5) { data.macs.first?.isReachable == true }
        XCTAssertEqual(data.macs.first { $0.id == macID }?.isReachable, true)
        // No diagnosis was recorded, so there was no banner to confirm away.
        XCTAssertEqual(data.macs.first { $0.id == macID }?.showsConnectionBanner, false)
    }

    func testBannerStaysUpOnlyToConfirmARealReconnect() {
        func host(_ connection: MacConnectionState, confirming: Bool) -> MacHost {
            MacHost(id: "m", name: "M", connection: connection, lastSeen: .now, isConfirmingReconnect: confirming)
        }
        XCTAssertTrue(host(.connected(path: .lan, address: "a"), confirming: true).showsConnectionBanner)
        XCTAssertFalse(host(.connected(path: .lan, address: "a"), confirming: false).showsConnectionBanner)
        // A confirmation left over from before the link dropped again means nothing.
        XCTAssertFalse(host(.connecting, confirming: true).showsConnectionBanner)
    }

    func testManualRetryDuringOutageKeepsBannerUp() async throws {
        let mac = FakeMac(sessions: [])
        try await mac.start()
        let data = RemoteCompanionDataSource(store: .temporary(), identityStore: InMemoryDeviceIdentityStore(), deviceName: "Test iPhone")
        data.setActive(true)
        let macID = try await data.pair(with: mac.payload) { _, _ in }
        await waitUntil { data.macs.first?.isReachable == true }

        mac.server.stop()
        mac.lock.withLock { mac.peers }.forEach { $0.close() }
        await waitUntil(10) { data.macs.first?.connection == .unreachable }

        data.reconnect(macID)
        let host = try XCTUnwrap(data.macs.first)
        XCTAssertEqual(host.connection, .reconnecting)
        XCTAssertTrue(host.showsConnectionBanner)
    }

    func testForegroundResumeMarksConnectingImmediately() async throws {
        let mac = FakeMac(sessions: [])
        try await mac.start()
        let data = RemoteCompanionDataSource(store: .temporary(), identityStore: InMemoryDeviceIdentityStore(), deviceName: "Test iPhone")
        data.setActive(true)
        _ = try await data.pair(with: mac.payload) { _, _ in }
        await waitUntil { data.macs.first?.isReachable == true }

        // Background drops the link (same path as RootView after disconnectGrace).
        data.setActive(false)
        let host = try XCTUnwrap(data.macs.first)
        XCTAssertEqual(host.connection, .unreachable)
        XCTAssertTrue(host.showsConnectionBanner)

        // Foreground must not leave `.unreachable` for even one frame — the
        // banner keys off that state and would flash until the connect Task runs.
        data.setActive(true)
        let resumed = try XCTUnwrap(data.macs.first)
        switch resumed.connection {
        case .connecting, .connected:
            XCTAssertFalse(resumed.showsConnectionBanner)
        default:
            XCTFail("expected connecting/connected after resume, got \(resumed.connection)")
        }
    }

    func testExpiredCodeIsDiagnosedWithoutConnecting() async {
        let data = RemoteCompanionDataSource(store: .temporary(), identityStore: InMemoryDeviceIdentityStore(), deviceName: "Test iPhone")
        var payload = FakeMac(sessions: []).payload
        payload.expiresAt = .now.addingTimeInterval(-1)
        do {
            _ = try await data.pair(with: payload) { _, _ in }
            XCTFail("expired code must fail")
        } catch let failure as PairingFailure {
            XCTAssertEqual(failure.diagnosis.headline, .expired)
        } catch {
            XCTFail("unexpected \(error)")
        }
    }
}

final class ConnectionDiagnosisTests: XCTestCase {
    private let lan = ConnectTarget(path: .lan, label: "192.168.1.20", endpoint: .hostPort(host: "192.168.1.20", port: 48620))
    private let tailnet = ConnectTarget(path: .tailscale, label: "100.101.5.3", endpoint: .hostPort(host: "100.101.5.3", port: 48620))

    func testUnreachableOnBothPathsExplainsEach() {
        let diagnosis = ConnectionDiagnosis.diagnose(
            error: ConnectError.unreachable([:]),
            attempts: [lan: .failed(.timedOut), tailnet: .failed(.unreachable("POSIXErrorCode: No route to host"))],
            offeredPaths: [.lan, .tailscale],
            phoneHasTailnet: false,
            localNetworkDenied: false
        )
        XCTAssertEqual(diagnosis.headline, .unreachable)
        let tailscale = diagnosis.paths.first { $0.path == .tailscale }!
        XCTAssertEqual(tailscale.outcome, .failed(["100.101.5.3": "no route to host"]))
        XCTAssertTrue(diagnosis.advice(for: tailscale).first!.contains("isn't connected on this iPhone"))
        let lanReport = diagnosis.paths.first { $0.path == .lan }!
        XCTAssertTrue(diagnosis.advice(for: lanReport).contains { $0.contains("same Wi-Fi") })
    }

    func testOutageLinesSayWhatFailedOnEachPath() {
        func lines(_ attempts: [ConnectTarget: AttemptStatus], tailnet hasTailnet: Bool, wifi: Bool = true) -> (lan: String?, tailscale: String?) {
            let diagnosis = ConnectionDiagnosis.diagnose(
                error: ConnectError.unreachable([:]), attempts: attempts, offeredPaths: [.lan, .tailscale],
                phoneHasTailnet: hasTailnet, localNetworkDenied: false, phoneOnWiFi: wifi
            )
            return (diagnosis.outageLine(for: diagnosis.paths.first { $0.path == .lan }!),
                    diagnosis.outageLine(for: diagnosis.paths.first { $0.path == .tailscale }!))
        }

        let refused = lines([lan: .failed(.unreachable("Connection refused")), tailnet: .failed(.unreachable("Connection refused"))], tailnet: true)
        XCTAssertTrue(refused.lan!.contains("Flotilla isn't accepting"))
        XCTAssertTrue(refused.tailscale!.contains("Flotilla isn't accepting"))

        let timedOut = lines([lan: .failed(.timedOut), tailnet: .failed(.timedOut)], tailnet: false)
        XCTAssertTrue(timedOut.lan!.contains("No answer on this Wi-Fi"))
        XCTAssertTrue(timedOut.tailscale!.contains("Tailscale app"))

        XCTAssertEqual(lines([lan: .failed(.timedOut)], tailnet: true, wifi: false).lan, "This iPhone isn't on Wi-Fi.")
    }

    func testShortReasonPicksTheMostUsefulCause() {
        func reason(_ attempts: [ConnectTarget: AttemptStatus], tailnet hasTailnet: Bool, denied: Bool = false, wifi: Bool = true) -> String {
            ConnectionDiagnosis.diagnose(
                error: ConnectError.unreachable([:]), attempts: attempts, offeredPaths: [.lan, .tailscale],
                phoneHasTailnet: hasTailnet, localNetworkDenied: denied, phoneOnWiFi: wifi
            ).shortReason
        }
        let bothTimedOut: [ConnectTarget: AttemptStatus] = [lan: .failed(.timedOut), tailnet: .failed(.timedOut)]

        XCTAssertEqual(reason(bothTimedOut, tailnet: true), "Mac isn't answering")
        XCTAssertEqual(reason(bothTimedOut, tailnet: false), "Turn on Tailscale to connect")
        XCTAssertEqual(reason(bothTimedOut, tailnet: false, wifi: false), "Connect to Wi-Fi or Tailscale")
        XCTAssertEqual(reason(bothTimedOut, tailnet: true, denied: true), "Allow Local Network access")
        XCTAssertEqual(reason([lan: .failed(.unreachable("Connection refused")), tailnet: .failed(.timedOut)], tailnet: true), "Flotilla isn't listening")
    }

    func testMissingTailscaleAddressIsReportedAsNotOffered() {
        let diagnosis = ConnectionDiagnosis.diagnose(
            error: ConnectError.unreachable([:]),
            attempts: [lan: .failed(.localNetworkDenied)],
            offeredPaths: [.lan],
            phoneHasTailnet: true,
            localNetworkDenied: false
        )
        XCTAssertEqual(diagnosis.headline, .localNetworkDenied)
        XCTAssertTrue(diagnosis.localNetworkDenied)
        let tailscale = diagnosis.paths.first { $0.path == .tailscale }!
        XCTAssertEqual(tailscale.outcome, .notOffered)
        XCTAssertTrue(diagnosis.advice(for: tailscale).first!.contains("isn't connected on the Mac"))
    }

    func testRejectsMapToSpecificHeadlines() {
        func headline(_ error: Error) -> ConnectionDiagnosis.Headline {
            ConnectionDiagnosis.diagnose(error: error, attempts: [:], offeredPaths: [], phoneHasTailnet: false, localNetworkDenied: false).headline
        }
        XCTAssertEqual(headline(ConnectError.handshake(.rejected(.pairingInvalid))), .alreadyUsed)
        XCTAssertEqual(headline(ConnectError.handshake(.rejected(.pairingExpired))), .expired)
        XCTAssertEqual(headline(ConnectError.handshake(.macIdentityMismatch)), .identityMismatch)
        XCTAssertEqual(headline(ConnectError.handshake(.rejected(.versionUnsupported))), .versionMismatch)
        XCTAssertEqual(headline(PairingPayload.LinkError.malformed), .other("The pairing link is incomplete. Copy it again from the Mac."))
    }
}

final class TranscriptLayoutTests: XCTestCase {
    func testImageReadThenSentAppearsOnce() {
        let now = Date()
        let events: [TranscriptEvent.Content] = [
            .image(mimeType: "image/jpeg", base64: "same", filename: nil, timestamp: now),
            .image(mimeType: "image/jpeg", base64: "same", filename: "design.png", timestamp: now),
        ]
        let items = TranscriptLayout.items(from: events.enumerated().map { TranscriptEvent(id: String($0.offset), content: $0.element) })
        XCTAssertEqual(items.count, 1)
    }

    func testCodexToolIdentifiersGetPreciseHumanFacingNames() {
        let now = Date()
        let events: [TranscriptEvent.Content] = [
            .toolUse(id: "command", tool: "exec", input: ["cmd": "[\"swift\", \"test\"]"], timestamp: now),
            .toolUse(id: "edit", tool: "apply_patch", input: [:], timestamp: now),
            .toolUse(id: "unknown", tool: "custom_tool", input: [:], timestamp: now),
        ]

        let items = TranscriptLayout.items(from: events.enumerated().map { TranscriptEvent(id: String($0.offset), content: $0.element) })
        guard case .toolGroup(_, let calls) = items[0] else { return XCTFail("expected a tool group") }

        XCTAssertEqual(calls[0].summary, "Run command · swift test")
        XCTAssertEqual(calls[1].summary, "Edit files")
        XCTAssertEqual(calls[2].summary, "custom_tool")
    }

    func testConsecutiveToolsGroupAndTheUnansweredOneIsInFlight() {
        let now = Date()
        let events: [TranscriptEvent.Content] = [
            .userMessage(text: "Go", timestamp: now),
            .toolUse(id: "a", tool: "Read", input: ["file_path": "a.swift"], timestamp: now),
            .toolResult(toolUseID: "a", output: "ok", isError: false, timestamp: now),
            .toolUse(id: "b", tool: "Bash", input: ["command": "make test"], timestamp: now),
        ]
        let transcript = events.enumerated().map { TranscriptEvent(id: String($0.offset), content: $0.element) }
        let items = TranscriptLayout.items(from: transcript)
        XCTAssertEqual(items.count, 2)
        guard case .toolGroup(_, let calls) = items[1] else { return XCTFail("expected a tool group") }
        XCTAssertEqual(calls.map(\.id), ["a", "b"])
        XCTAssertEqual(TranscriptLayout.inFlightCall(in: transcript)?.summary, "Bash · make test")
    }
}

final class TranscriptQuestionsTests: XCTestCase {
    private let date = Date()

    private func questionItem(_ tool: String, questions: String, output: String?, isError: Bool = false) throws -> (ToolCall, [TranscriptQuestion]) {
        var events: [TranscriptEvent.Content] = [.toolUse(id: "q", tool: tool, input: ["questions": questions], timestamp: date)]
        if let output { events.append(.toolResult(toolUseID: "q", output: output, isError: isError, timestamp: date)) }
        let items = TranscriptLayout.items(from: events.enumerated().map { TranscriptEvent(id: String($0.offset), content: $0.element) })
        guard case .questions(_, let call, let parsed)? = items.first else { throw NSError(domain: "expected a questions item, got \(items)", code: 0) }
        return (call, parsed)
    }

    private let claudeInput = #"[{"question":"Kind?","header":"App kind","multiSelect":false,"options":[{"label":"Mac (Recommended)","description":"Native"},{"label":"Web","description":"Browser"}]},{"question":"Which, exactly?","header":"Extras","multiSelect":true,"options":[{"label":"Tests","description":""},{"label":"Docs","description":""},{"label":"CI","description":""}]}]"#

    func testClaudeAnswersWithRecommendedLabelAndMultiSelect() throws {
        let output = #"Your questions have been answered: "Kind?"="Mac (Recommended)", "Which, exactly?"="Tests, CI". You can now continue with these answers in mind."#
        let (_, questions) = try questionItem("AskUserQuestion", questions: claudeInput, output: output)
        XCTAssertEqual(questions[0].answers, ["Mac"])
        XCTAssertEqual(questions[0].options[0].isRecommended, true)
        XCTAssertEqual(questions[0].otherOptions.map(\.label), ["Web"])
        XCTAssertEqual(questions[1].answers, ["Tests", "CI"])
    }

    func testClaudeFreeTextNotesAndPreviewStayIntact() throws {
        let output = #"The user answered: "Kind?"="An "odd", typed answer" user notes: because, "Which, exactly?"="Docs" selected preview:\#nsome preview. Read the answers carefully."#
        let (_, questions) = try questionItem("AskUserQuestion", questions: claudeInput, output: output)
        XCTAssertEqual(questions[0].answers, [#"An "odd", typed answer"#])
        XCTAssertEqual(questions[0].note, "because")
        XCTAssertEqual(questions[1].answers, ["Docs"])
    }

    func testRejectedAndDeclinedCallsKeepTheQuestions() throws {
        let rejected = try questionItem("AskUserQuestion", questions: claudeInput, output: "The user doesn't want to proceed", isError: true)
        XCTAssertTrue(rejected.1.allSatisfy(\.answers.isEmpty))
        let declined = try questionItem("AskUserQuestion", questions: claudeInput, output: "The user did not answer the questions.")
        XCTAssertTrue(declined.1.allSatisfy(\.answers.isEmpty))
    }

    func testCodexOpenCodeCursorAndAntigravityShapes() throws {
        let codex = try questionItem("request_user_input", questions: #"[{"id":"kind","header":"Kind","question":"Which?","options":[{"label":"A","description":"a"},{"label":"B","description":"b"}]}]"#, output: #"{"answers":{"kind":{"answers":["B"]}}}"#)
        XCTAssertEqual(codex.1[0].answers, ["B"])

        let opencode = try questionItem("question", questions: #"[{"question":"Toppings?","header":"Pizza","multiple":true,"options":[{"label":"Cheese","description":""},{"label":"Basil","description":""}]}]"#, output: #"User has answered your questions: "Toppings?"="Cheese, Basil". You can now continue with the user's answers in mind."#)
        XCTAssertEqual(opencode.1[0].answers, ["Cheese", "Basil"])

        let cursor = try questionItem("AskQuestion", questions: #"[{"id":"x","prompt":"Where?","options":[{"id":"1","label":"Here"}]}]"#, output: nil)
        XCTAssertEqual(cursor.1[0].prompt, "Where?")
        XCTAssertEqual(cursor.1[0].options.map(\.label), ["Here"])

        let antigravity = try questionItem("ask_question", questions: #"[{"is_multi_select":false,"question":"Direction?","options":["(Recommended) All","One"]}]"#, output: nil)
        XCTAssertEqual(antigravity.1[0].options.map(\.label), ["All", "One"])
        XCTAssertEqual(antigravity.1[0].options[0].isRecommended, true)
    }

    func testUnreadableInputStaysAToolCallAndQuestionSplitsTheGroup() {
        let events: [TranscriptEvent.Content] = [
            .toolUse(id: "a", tool: "Read", input: ["file_path": "a"], timestamp: date),
            .toolUse(id: "b", tool: "question", input: ["questions": "not json"], timestamp: date),
            .toolUse(id: "q", tool: "AskUserQuestion", input: ["questions": claudeInput], timestamp: date),
            .toolUse(id: "c", tool: "Read", input: ["file_path": "c"], timestamp: date),
        ]
        let transcript = events.enumerated().map { TranscriptEvent(id: String($0.offset), content: $0.element) }
        let items = TranscriptLayout.items(from: transcript)
        XCTAssertEqual(items.count, 3)
        guard case .toolGroup(_, let calls) = items[0], case .questions = items[1], case .toolGroup = items[2] else { return XCTFail("\(items)") }
        XCTAssertEqual(calls.map(\.id), ["a", "b"])
        XCTAssertEqual(TranscriptLayout.inFlightCall(in: Array(transcript.prefix(3)))?.summary, "Ask question")
    }

    func testSearchRevealsOnlyTheCollapsedOptionItMatched() throws {
        let events: [TranscriptEvent.Content] = [
            .toolUse(id: "q", tool: "AskUserQuestion", input: ["questions": claudeInput], timestamp: date),
            .toolResult(toolUseID: "q", output: #"Your questions have been answered: "Kind?"="Mac (Recommended)", "Which, exactly?"="Tests". You can now continue."#, isError: false, timestamp: date),
        ]
        let items = TranscriptLayout.items(from: events.enumerated().map { TranscriptEvent(id: String($0.offset), content: $0.element) })

        let hidden = TranscriptSearch.matches(in: items, query: "Browser")
        XCTAssertEqual(hidden.map(\.groupID), ["0#0"])
        XCTAssertEqual(hidden.first?.itemID, "0")

        let chosen = TranscriptSearch.matches(in: items, query: "Mac")
        XCTAssertEqual(chosen.count, 1, "the chosen option counts once")
        XCTAssertNil(chosen.first?.groupID)
    }
}

final class TranscriptSearchTests: XCTestCase {
    private func items(_ events: [TranscriptEvent.Content]) -> [TranscriptItem] {
        TranscriptLayout.items(from: events.enumerated().map { TranscriptEvent(id: String($0.offset), content: $0.element) })
    }

    func testFindsMatchesAcrossMessageNoteFailureAndToolContent() {
        let now = Date()
        let items = items([
            .userMessage(text: "Please clear the build cache", timestamp: now),
            .assistantMessage(text: "Sure, removing it now.", timestamp: now),
            .systemNote(text: "Retrying after a transient network error", timestamp: now),
            .toolUse(id: "a", tool: "Bash", input: ["command": "rm -rf build"], timestamp: now),
            .toolResult(toolUseID: "a", output: "build removed", isError: false, timestamp: now),
            .turnFailed(message: "The build step failed"),
        ])

        XCTAssertEqual(TranscriptSearch.matches(in: items, query: "build").count, 4)
        XCTAssertTrue(TranscriptSearch.matches(in: items, query: "BUILD").count > 0, "search is case-insensitive")
        XCTAssertEqual(TranscriptSearch.matches(in: items, query: "").count, 0)
        XCTAssertEqual(TranscriptSearch.matches(in: items, query: "no such text").count, 0)
    }

    func testToolMatchPointsAtItsGroupSoTheGroupCanBeExpanded() {
        let now = Date()
        let items = items([
            .userMessage(text: "Go", timestamp: now),
            .toolUse(id: "a", tool: "Read", input: ["file_path": "a.swift"], timestamp: now),
            .toolResult(toolUseID: "a", output: "ok", isError: false, timestamp: now),
        ])
        guard case .toolGroup(let groupID, _) = items[1] else { return XCTFail("expected a tool group") }

        let matches = TranscriptSearch.matches(in: items, query: "a.swift")
        XCTAssertEqual(matches.count, 1)
        XCTAssertEqual(matches.first?.itemID, groupID)
        XCTAssertEqual(matches.first?.groupID, groupID)
    }

    func testExcerptTrimsSurroundingContextWithEllipses() {
        let now = Date()
        let longText = String(repeating: "x", count: 100) + "needle" + String(repeating: "y", count: 100)
        let items = items([.userMessage(text: longText, timestamp: now)])

        let excerpt = TranscriptSearch.matches(in: items, query: "needle").first?.excerpt
        XCTAssertNotNil(excerpt)
        XCTAssertTrue(excerpt!.hasPrefix("…"))
        XCTAssertTrue(excerpt!.hasSuffix("…"))
        XCTAssertTrue(excerpt!.contains("needle"))
        XCTAssertLessThan(excerpt!.count, longText.count)
    }
}

final class FileSearchTests: XCTestCase {
    func testMatchQueries() {
        let lines = ["import Foundation", "struct Foo {}", "// TODO: fix Foo"]
        XCTAssertEqual(FileSearch.matches(in: lines, query: "foo").map(\.lineIndex), [1, 2])
        XCTAssertEqual(FileSearch.matches(in: ["a", "b"], query: "").count, 0)
        XCTAssertEqual(FileSearch.matches(in: ["a", "b"], query: "   ").count, 0)
        XCTAssertEqual(FileSearch.matches(in: ["one", "two"], query: "three").count, 0)
    }
}

final class CurrentTurnSummaryFormattingTests: XCTestCase {
    func testActiveToolShowsSubjectAndElapsed() {
        let start = Date().addingTimeInterval(-125)
        let call = ToolCall(id: "a", tool: "Bash", input: ["command": "make test"], output: nil, isError: false, startedAt: start)
        let detail = CurrentTurnSummaryFormatting.detail(inFlight: call, diffStat: nil, now: start.addingTimeInterval(125))
        XCTAssertEqual(detail, "Running make test · 2m")
    }

    func testChangeCountsOmitUnknownFileCount() {
        let detail = CurrentTurnSummaryFormatting.detail(inFlight: nil, diffStat: DiffStat(files: 0, additions: 12, deletions: 4))
        XCTAssertEqual(detail, "+12 −4")
        XCTAssertFalse(detail!.contains("file"))
    }
}
