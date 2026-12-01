import DesignSystem
import SessionKit
import SwiftUI

/// Variant "armada": the name, taken literally. A sonar chart; the radar sweep finds the fleet — each
/// agent a boat under its own sail. One raises its beacon and the ping answers it. Their wakes
/// become worktrees that sail home to `main`, cargo passes from one boat to another in a handoff,
/// and finally the whole fleet sails into formation and becomes the mark.
struct ArmadaFilm: View {
    let t: Double

    static let total = Int(b(16)) // 30s

    enum C {
        static let sweepFrom = b(1)
        static let caption0 = b(1, 2)
        static let beacon = b(3)
        static let ping = b(3, 2)
        static let card = b(3, 3)
        static let keyPress = b(4, 2)
        static let approved = b(4, 2, 1)
        static let courses = b(5, 2)
        static let docks: [Double] = [b(6, 2), b(6, 3), b(7), b(7, 1)]
        static let handoff = b(8)
        static let cargo: [Double] = (0..<5).map { b(8, 2) + Double($0) * 12 }
        static let formation = b(10)
        static let converge = b(12)
        static let lockup = b(12, 2)
        static let finalPing = b(14)
    }

    static let cues: [String: [Double]] = [
        "sweep": [C.sweepFrom], "beacon": [C.beacon], "ping": [C.ping], "card": [C.card], "keyPress": [C.keyPress],
        "approved": [C.approved], "courses": [C.courses], "docks": C.docks, "handoff": [C.handoff], "cargo": C.cargo,
        "formation": [C.formation], "converge": [C.converge], "lockup": [C.lockup], "finalPing": [C.finalPing],
        "reveals": boats.map { C.sweepFrom + bearing($0.pos) / 360 * sweepPeriod }.sorted(),
    ]
    static let acts: [String: [Double]] = [
        "contacts": [0, b(5, 2)], "courses": [b(5, 2), b(8)], "handoff": [b(8), b(10)], "formation": [b(10), b(12, 2)], "end": [b(12, 2), Double(total)],
    ]

    static let center = CGPoint(x: 960, y: 520)
    static let sweepPeriod: Double = 240

    struct Boat {
        let session: Session
        let pos: CGPoint
        let heading: Double // degrees, 0 = right
    }

    static let boats: [Boat] = [
        Boat(session: Fleet.sessions[0], pos: CGPoint(x: 560, y: 300), heading: 20),
        Boat(session: Fleet.sessions[1], pos: CGPoint(x: 1380, y: 260), heading: 160),
        Boat(session: Fleet.sessions[2], pos: CGPoint(x: 1500, y: 640), heading: 200),
        Boat(session: Fleet.sessions[3], pos: CGPoint(x: 420, y: 700), heading: -30),
        Boat(session: Fleet.sessions[4], pos: CGPoint(x: 1000, y: 420), heading: 80),
        Boat(session: Fleet.sessions[5], pos: CGPoint(x: 820, y: 820), heading: -120),
    ]

    static func bearing(_ p: CGPoint) -> Double {
        var a = atan2(Double(p.y - center.y), Double(p.x - center.x)) * 180 / .pi
        if a < 0 { a += 360 }
        return a
    }

    var body: some View {
        let beaconZoom = ramp(t, C.ping, C.ping + 40, E.inOutCubic) * (1 - ramp(t, C.courses - 30, C.courses, E.inOutCubic))
        let auth = Self.boats[4].pos
        let cam = Camera.mix(Camera(), Camera(zoom: 1.7, center: CGPoint(x: auth.x + 180, y: auth.y + 60)), beaconZoom)
        let fadeScene = ramp(t, C.formation - 20, C.formation, E.inCubic)

        ZStack(alignment: .topLeading) {
            FC.canvas
            chart.camera(cam)
            if t < C.formation {
                ZStack(alignment: .topLeading) {
                    if t < C.courses { contacts }
                    if t >= C.courses && t < C.handoff + 10 { courses }
                    if t >= C.handoff { handoff }
                }
                .camera(cam)
                .opacity(1 - fadeScene)
            }
            if t >= C.card && t < C.courses { card }
            if t >= C.formation - 20 { formation }

            captions
        }
        .frame(width: Film.width, height: Film.height, alignment: .topLeading)
        .opacity(1 - ramp(t, Double(Self.total) - 24, Double(Self.total), E.inCubic))
    }

    // MARK: - The chart and its sweep

    private var chart: some View {
        let angle = (t - C.sweepFrom) / Self.sweepPeriod * 360
        let show = ramp(t, 0, 30) * (1 - 0.6 * ramp(t, C.formation - 20, C.formation))
        return ZStack(alignment: .topLeading) {
            Canvas { ctx, size in
                for x in stride(from: 0, through: size.width, by: 120) {
                    ctx.stroke(Path { $0.move(to: CGPoint(x: x, y: 0)); $0.addLine(to: CGPoint(x: x, y: size.height)) }, with: .color(.white.opacity(0.035)), lineWidth: 1)
                }
                for y in stride(from: 0, through: size.height, by: 120) {
                    ctx.stroke(Path { $0.move(to: CGPoint(x: 0, y: y)); $0.addLine(to: CGPoint(x: size.width, y: y)) }, with: .color(.white.opacity(0.035)), lineWidth: 1)
                }
                for r in stride(from: CGFloat(160), through: 1100, by: 160) {
                    ctx.stroke(Path(ellipseIn: CGRect(x: Self.center.x - r, y: Self.center.y - r, width: 2 * r, height: 2 * r)), with: .color(.white.opacity(0.06)), lineWidth: 1)
                }
                for k in 0..<72 {
                    let a = Double(k) * 5 * .pi / 180
                    let r0: CGFloat = k % 6 == 0 ? 470 : 482
                    ctx.stroke(Path { p in
                        p.move(to: CGPoint(x: Self.center.x + r0 * cos(a), y: Self.center.y + r0 * sin(a)))
                        p.addLine(to: CGPoint(x: Self.center.x + 490 * cos(a), y: Self.center.y + 490 * sin(a)))
                    }, with: .color(.white.opacity(0.12)), lineWidth: 1)
                }
            }
            // The sweep: a bright line trailing a fading wedge.
            AngularGradient(stops: [
                .init(color: FC.originalAccent.opacity(0), location: 0),
                .init(color: FC.originalAccent.opacity(0), location: 1 - 60.0 / 360),
                .init(color: FC.originalAccent.opacity(0.16), location: 1),
            ], center: .center, startAngle: .degrees(angle - 360), endAngle: .degrees(angle))
                .mask(Circle().frame(width: 1000, height: 1000))
                .frame(width: 1000, height: 1000)
                .position(Self.center)
            Path { p in
                p.move(to: Self.center)
                p.addLine(to: CGPoint(x: Self.center.x + 500 * cos(angle * .pi / 180), y: Self.center.y + 500 * sin(angle * .pi / 180)))
            }
            .stroke(FC.originalAccent.opacity(0.7), lineWidth: 2)
                .opacity(t < C.courses ? 1 : 1 - ramp(t, C.courses, C.courses + 30))
        }
        .frame(width: Film.width, height: Film.height, alignment: .topLeading)
        .opacity(show)
    }

    /// A boat is revealed when the sweep first passes its bearing.
    private func revealed(_ b: Boat) -> Double {
        let passAt = C.sweepFrom + Self.bearing(b.pos) / 360 * Self.sweepPeriod
        return ramp(t, passAt, passAt + 10)
    }

    private func drift(_ b: Boat, _ k: Int) -> CGPoint {
        let d = (t - C.sweepFrom) * 0.35
        let h = b.heading * .pi / 180
        return CGPoint(x: b.pos.x + d * cos(h), y: b.pos.y + d * sin(h))
    }

    // MARK: - 1 · Contacts, and a beacon

    private var contacts: some View {
        ZStack(alignment: .topLeading) {
            ForEach(Self.boats.indices, id: \.self) { i in
                let b = Self.boats[i]
                let p = drift(b, i)
                let isAuth = i == 4
                let status: Status = isAuth && t >= C.beacon ? (t >= C.approved ? .working : .permission) : .working
                BoatView(session: b.session, status: status, heading: b.heading, beacon: isAuth && t >= C.beacon && t < C.approved ? t : nil)
                    .position(p)
                    .opacity(revealed(b))
                wake(from: p, heading: b.heading).opacity(revealed(b))
            }
            Ping(t: t, at: C.ping, center: drift(Self.boats[4], 4), reach: 700)
        }
        .frame(width: Film.width, height: Film.height, alignment: .topLeading)
    }

    private func wake(from p: CGPoint, heading: Double) -> some View {
        let h = heading * .pi / 180
        return ZStack {
            ForEach(1..<9, id: \.self) { k in
                Circle().fill(Color.white.opacity(0.18 * (1 - Double(k) / 9)))
                    .frame(width: 4, height: 4)
                    .position(x: p.x - CGFloat(k) * 12 * cos(h), y: p.y - CGFloat(k) * 12 * sin(h) + 16)
            }
        }
        .frame(width: Film.width, height: Film.height)
    }

    /// The beacon, answered: a glass callout with the permission prompt, approved with one key.
    private var card: some View {
        let inT = ramp(t, C.card, C.card + 16, E.outBack) * (1 - ramp(t, C.courses - 34, C.courses - 20, E.inCubic))
        let pressed = ramp(t, C.keyPress, C.keyPress + 4) * (1 - ramp(t, C.approved + 3, C.approved + 8))
        let key = ramp(t, C.keyPress - 18, C.keyPress - 6, E.outBack) * (1 - ramp(t, C.approved + 8, C.approved + 18))
        return ZStack(alignment: .topLeading) {
            VStack(alignment: .leading, spacing: 10) {
                HStack(spacing: 8) {
                    AgentMark(agent: .claudeCode, size: 18)
                    Text("api-server / Auth migration").font(.system(size: 16, weight: .semibold)).foregroundStyle(FC.textPrimary)
                    Spacer()
                    Text(t >= C.approved ? "Working" : "Needs Permission").font(.system(size: 13, weight: .semibold))
                        .foregroundStyle(t >= C.approved ? FC.statusWorking : FC.statusWaitingForInput)
                }
                PermissionPrompt(command: "npm run migrate -- --env=prod", reason: "Run the session-token migration", pressed: pressed)
                    .scaleEffect(1.3, anchor: .topLeading)
                    .frame(width: 560, height: 190, alignment: .topLeading)
            }
            .padding(18)
            .frame(width: 620)
            .glassPanel(cornerRadius: 16, tint: FlotillaGlassTint.inspector + 0.25)
            .shadow(color: .black.opacity(0.5), radius: 30, y: 14)
            .scaleEffect(0.85 + 0.15 * inT, anchor: .topLeading)
            .opacity(min(1, inT))
            .offset(x: 1000, y: 300)
            Keycap(label: "1", pressed: pressed, size: 96).scaleEffect(0.6 + 0.4 * key).opacity(key).position(x: 1720, y: 800)
        }
        .frame(width: Film.width, height: Film.height, alignment: .topLeading)
    }

    // MARK: - 2 · Courses home to main

    private var courses: some View {
        let harborY: CGFloat = 960
        let routes: [(boat: Int, end: CGFloat, color: Color)] = [
            (0, 760, Color(red: 0.85, green: 0.47, blue: 0.34)), (1, 1120, Color(red: 0.49, green: 0.49, blue: 1)),
            (2, 1280, Color(white: 0.82)), (4, 940, Color(red: 0.85, green: 0.47, blue: 0.34)),
        ]
        return ZStack(alignment: .topLeading) {
            // The coastline: main.
            Rectangle().fill(Color.white.opacity(0.4)).frame(width: 1680, height: 3).offset(x: 120, y: harborY)
            Text("main").font(.system(size: 22, weight: .semibold, design: .monospaced)).foregroundStyle(FC.textSecondary)
                .position(x: 170, y: harborY + 28)
            ForEach(routes.indices, id: \.self) { k in
                let r = routes[k]
                let b = Self.boats[r.boat]
                let start = drift(b, r.boat)
                let dock = C.docks[k]
                let p = ramp(t, C.courses + Double(k) * 8, dock, E.inOutCubic)
                let end = CGPoint(x: r.end, y: harborY)
                let c1 = CGPoint(x: start.x, y: start.y + 260), c2 = CGPoint(x: end.x, y: end.y - 300)
                let path = Path { q in q.move(to: start); q.addCurve(to: end, control1: c1, control2: c2) }
                path.trimmedPath(from: 0, to: p).stroke(r.color, style: StrokeStyle(lineWidth: 4, lineCap: .round, dash: [2, 10]))
                BoatView(session: b.session, status: t >= dock ? .ready : .working, heading: 90, beacon: nil)
                    .position(bezier(start, c1, c2, end, p))
                if t >= dock {
                    Circle().fill(.white).overlay(Circle().strokeBorder(FC.originalAccent, lineWidth: 3.5))
                        .frame(width: 22, height: 22).scaleEffect(pop(t, dock, dur: 14)).position(end)
                }
            }
            // The two boats that stay at sea for the handoff.
            ForEach([3, 5], id: \.self) { i in
                BoatView(session: Self.boats[i].session, status: .working, heading: Self.boats[i].heading, beacon: nil)
                    .position(drift(Self.boats[i], i))
            }
        }
        .frame(width: Film.width, height: Film.height, alignment: .topLeading)
        .opacity(1 - ramp(t, C.handoff - 10, C.handoff + 10))
    }

    private func bezier(_ a: CGPoint, _ b: CGPoint, _ c: CGPoint, _ d: CGPoint, _ t: Double) -> CGPoint {
        let u = 1 - t
        let x = u * u * u * a.x + 3 * u * u * t * b.x + 3 * u * t * t * c.x + t * t * t * d.x
        let y = u * u * u * a.y + 3 * u * u * t * b.y + 3 * u * t * t * c.y + t * t * t * d.y
        return CGPoint(x: x, y: y)
    }

    // MARK: - 3 · Cargo from one boat to another

    private var handoff: some View {
        let inT = ramp(t, C.handoff, C.handoff + 24, E.outQuint)
        let a = CGPoint(x: 620, y: 540), bpt = CGPoint(x: 1300, y: 540)
        let lines = ["the session store races under load", "Read Sources/SessionStore.swift", "read-modify-write in update(_:)", "Converted to an actor (+42 −31)", "now persist it between launches"]
        return ZStack(alignment: .topLeading) {
            Path { p in p.move(to: a); p.addQuadCurve(to: bpt, control: CGPoint(x: 960, y: 470)) }
                .trimmedPath(from: 0, to: inT)
                .stroke(Color.white.opacity(0.35), style: StrokeStyle(lineWidth: 2, dash: [6, 6]))
            BoatView(session: Fleet.sessions[3], status: t >= C.cargo.last! + 20 ? .idle : .working, heading: 0, beacon: nil, big: true, agent: .claudeCode)
                .position(a).opacity(inT)
            BoatView(session: Fleet.sessions[3], status: t >= C.cargo[0] + 20 ? .working : .idle, heading: 180, beacon: nil, big: true, agent: .codexCLI)
                .position(bpt).opacity(inT)
            ForEach(C.cargo.indices, id: \.self) { k in
                let p = ramp(t, C.cargo[k], C.cargo[k] + 24, E.inOutCubic)
                if p > 0 {
                    let u = p, x = lerp(a.x, bpt.x, u), y = (1 - u) * (1 - u) * a.y + 2 * (1 - u) * u * 470 + u * u * bpt.y
                    Text(lines[k])
                        .font(.system(size: 13, weight: .medium, design: .monospaced))
                        .foregroundStyle(FC.textPrimary)
                        .padding(.horizontal, 8).padding(.vertical, 4)
                        .background(FC.surfaceElevated, in: RoundedRectangle(cornerRadius: 5))
                        .overlay(RoundedRectangle(cornerRadius: 5).strokeBorder(Color.white.opacity(0.15)))
                        .fixedSize()
                        .scaleEffect(p < 1 ? 1 : 0.6)
                        .opacity(p < 1 ? 1 : 0.8)
                        .position(p < 1 ? CGPoint(x: x, y: y - 40) : CGPoint(x: bpt.x + 190, y: 440 + CGFloat(k) * 26))
                }
            }
        }
        .frame(width: Film.width, height: Film.height, alignment: .topLeading)
    }

    // MARK: - 4 · Formation, and the mark

    private var formation: some View {
        let inT = ramp(t, C.formation - 20, C.formation + 40, E.outCubic)
        let converge = ramp(t, C.converge, C.lockup, E.inOutQuint)
        let size: CGFloat = 170
        let lockDot = Lockup.full(centeredOn: 960, 480, size: size)
        let sailPos = CGPoint(x: Lockup.lettersLeft(dot: lockDot, size: size) - 0.875 * size, y: Lockup.centerY(dot: lockDot, size: size))
        let flagship = CGPoint(x: lerp(1020, 1360, ramp(t, C.formation, C.converge, E.linear)), y: 540)
        let slots: [CGPoint] = [CGPoint.zero] + (1...8).flatMap { k in
            [CGPoint(x: -CGFloat(k) * 96, y: -CGFloat(k) * 52), CGPoint(x: -CGFloat(k) * 96, y: CGFloat(k) * 52)]
        }
        let colors: [Status] = [.working, .ready, .working, .permission, .ready, .working]
        return ZStack(alignment: .topLeading) {
            ForEach(slots.indices, id: \.self) { k in
                let home = CGPoint(x: flagship.x + slots[k].x, y: flagship.y + slots[k].y)
                let from = CGPoint(x: home.x - 600 + CGFloat(rand(Double(k)) * 300), y: home.y + CGFloat(rand(Double(k) + 3) * 400 - 200))
                let arrive = ramp(t, C.formation - 20 + Double(k) * 3, C.formation + 40 + Double(k) * 3, E.outCubic)
                let p = lerp(lerp(from, home, arrive), k == 0 ? sailPos : flagship, k == 0 ? converge : converge)
                Image(systemName: "sailboat.fill")
                    .font(.system(size: k == 0 ? lerp(46, 0.94 * size, converge) : 36))
                    .foregroundStyle(k == 0 ? FC.originalAccent : colors[k % colors.count].color)
                    .position(p)
                    .opacity(k == 0 ? (converge >= 1 ? 0 : 1) : arrive * (1 - converge))
            }
            if converge >= 1 {
                BrandLockup(dot: lockDot, size: size, reveal: ramp(t, C.lockup, C.lockup + 36, E.outExpo), hull: 1, sail: 1,
                            dotScale: ramp(t, C.lockup, C.lockup + 10) * (1 + 0.2 * sin(.pi * ramp(t, C.finalPing, C.finalPing + 14, E.linear))))
                Ping(t: t, at: C.lockup, center: lockDot, reach: 800)
                Ping(t: t, at: C.finalPing, center: lockDot, reach: 500)
                Text(REPO_URL).font(.system(size: 22, weight: .medium, design: .monospaced)).foregroundStyle(FC.textTertiary)
                    .opacity(ramp(t, C.finalPing, C.finalPing + 20))
                    .position(x: 960, y: 690)
            }
        }
        .frame(width: Film.width, height: Film.height, alignment: .topLeading)
        .opacity(inT)
    }

    // MARK: - Words

    private var captions: some View {
        ZStack {
            caption("Six agents at sea.", at: C.caption0, until: C.beacon)
            caption("One sends a signal.", at: C.beacon + 10, until: C.card + 20)
            caption("Every agent, its own course.", at: C.courses + 20, until: C.handoff)
            caption("Hand off mid-voyage.", at: C.handoff + 20, until: C.formation - 10)
            caption("Your agents, in formation.", at: C.formation + 30, until: C.converge + 20)
        }
    }

    private func caption(_ text: String, at: Double, until: Double) -> some View {
        Headline(text: text, t: t, at: at, until: until, size: 60)
            .shadow(color: .black.opacity(0.8), radius: 24)
            .position(x: 960, y: 990)
            .opacity(t >= at - 1 && t < until ? 1 : 0)
    }
}

/// One agent at sea: its sail, a status light, and its name.
struct BoatView: View {
    let session: Session
    let status: Status
    let heading: Double
    let beacon: Double?
    var big = false
    var agent: AgentKind? = nil

    var body: some View {
        let flip = cos(heading * .pi / 180) < 0
        VStack(spacing: 6) {
            ZStack {
                if let beacon {
                    Circle().stroke(FC.statusWaitingForInput.opacity(0.9 * (1 - (beacon.truncatingRemainder(dividingBy: 30)) / 30)), lineWidth: 2)
                        .frame(width: 20 + 60 * (beacon.truncatingRemainder(dividingBy: 30)) / 30)
                }
                Image(systemName: "sailboat.fill")
                    .font(.system(size: big ? 78 : 42))
                    .foregroundStyle(status.needsYou ? FC.statusWaitingForInput : Color.white.opacity(0.9))
                    .scaleEffect(x: flip ? -1 : 1, y: 1)
                StatusDot(status: status, size: big ? 13 : 10).offset(x: big ? 38 : 24, y: big ? -34 : -20)
            }
            HStack(spacing: 5) {
                AgentMark(agent: agent ?? session.agent, size: big ? 20 : 16)
                Text(big ? (agent == .codexCLI ? "Codex CLI" : "Claude Code") : "\(session.project) · \(session.worktree)")
                    .font(.system(size: big ? 20 : 15, weight: .medium, design: .monospaced))
                    .foregroundStyle(FC.textSecondary)
            }
            .fixedSize()
        }
    }
}
