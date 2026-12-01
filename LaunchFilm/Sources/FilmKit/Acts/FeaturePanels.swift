import DesignSystem
import SessionKit
import SwiftUI

// Each panel fills FeaturesAct.viewport (1230 × 1080 frame points).

// MARK: - 01 Needs you

/// The auth session's tile, close up: it stops for permission, one keypress answers it.
struct NeedsYouPanel: View {
    let t: Double

    static let cap = TerminalText.cost(of: Fleet.sessions[4].script.prefix(Fleet.authPauseLine))

    var body: some View {
        let s = Fleet.sessions[4]
        // The same clock as the Grid tile this panel is cut from, so nothing jumps across the cut.
        var state = TileState(chars: s.chars(t, from: FleetAct.wake(4)))
        state.diff = (23, 5)
        if t < Cue.approved {
            state.chars = min(state.chars, Self.cap)
            if t >= Cue.permission {
                state.status = .permission
                state.permission = ramp(t, Cue.permission, Cue.permission + 12)
                state.pressed = ramp(t, Cue.keyPress, Cue.keyPress + 3) * (1 - ramp(t, Cue.approved + 3, Cue.approved + 8))
            }
        } else {
            state.chars = s.chars(t, from: Cue.approved, after: Fleet.authPauseLine)
            state.permission = 1 - ramp(t, Cue.approved, Cue.approved + 10)
            state.selected = ramp(t, Cue.approved, Cue.approved + 10)
        }
        let key = ramp(t, Cue.keyPress - 18, Cue.keyPress - 6, E.outBack) * (1 - ramp(t, Cue.approved + 8, Cue.approved + 18))

        return ZStack(alignment: .topLeading) {
            SessionTile(session: s, state: state, rows: 20)
                .frame(width: 500, height: 440)
                .scaleEffect(2.2, anchor: .topLeading)
                .offset(x: 30, y: 60)
            Keycap(label: "1", pressed: state.pressed, size: 104)
                .scaleEffect(0.6 + 0.4 * key)
                .opacity(key)
                .position(x: 1080, y: 930)
        }
        .frame(width: 1230, height: 1080, alignment: .topLeading)
    }
}

// MARK: - 02 Worktrees

struct WorktreePanel: View {
    let t: Double

    struct Lane {
        let session: Session
        let y: CGFloat, fork: CGFloat, merge: CGFloat
        let color: Color
        let forkAt: Double, mergeAt: Double
    }

    static let trunkY: CGFloat = 540
    static let bend: CGFloat = 96
    // Outer lanes fork earlier and merge later than inner ones, so no two lines ever cross.
    static let lanes: [Lane] = [
        Lane(session: Fleet.sessions[0], y: 230, fork: 120, merge: 1110, color: Color(red: 0.85, green: 0.47, blue: 0.34), forkAt: Cue.forks[0], mergeAt: Cue.merges[3]),
        Lane(session: Fleet.sessions[1], y: 380, fork: 250, merge: 990, color: Color(red: 0.49, green: 0.49, blue: 1), forkAt: Cue.forks[2], mergeAt: Cue.merges[0]),
        Lane(session: Fleet.sessions[2], y: 700, fork: 250, merge: 1050, color: Color(white: 0.82), forkAt: Cue.forks[3], mergeAt: Cue.merges[1]),
        Lane(session: Fleet.sessions[4], y: 850, fork: 120, merge: 1170, color: Color(red: 0.85, green: 0.47, blue: 0.34), forkAt: Cue.forks[1], mergeAt: Cue.merges[2]),
    ]

    var body: some View {
        let trunk = ramp(t, Cue.feature[1] + 6, Cue.feature[1] + 40, E.outCubic)
        ZStack(alignment: .topLeading) {
            RoundedRectangle(cornerRadius: 22, style: .continuous).fill(FC.canvas.opacity(0.55))
                .overlay(RoundedRectangle(cornerRadius: 22, style: .continuous).strokeBorder(Color.white.opacity(0.12)))
                .frame(width: 1300, height: 960).offset(x: 0, y: 60)
            Canvas { ctx, _ in
                var p = Path()
                p.move(to: CGPoint(x: 40, y: Self.trunkY))
                p.addLine(to: CGPoint(x: lerp(40, 1300, trunk), y: Self.trunkY))
                ctx.stroke(p, with: .color(Color.white.opacity(0.45)), style: StrokeStyle(lineWidth: 4, lineCap: .round))
                for lane in Self.lanes {
                    ctx.stroke(path(lane), with: .color(lane.color), style: StrokeStyle(lineWidth: 4, lineCap: .round, lineJoin: .round))
                }
            }
            Text("main").font(.system(size: 20, weight: .semibold, design: .monospaced)).foregroundStyle(FC.textSecondary)
                .position(x: 70, y: Self.trunkY + 32)
            ForEach(Self.lanes.indices, id: \.self) { i in decor(Self.lanes[i]) }
            ForEach(Cue.commits.indices, id: \.self) { k in commit(k) }
            ForEach(Self.lanes.indices, id: \.self) { i in
                let lane = Self.lanes[i]
                dot(color: FC.originalAccent, fill: .white, r: 11, p: pop(t, lane.mergeAt + 12, dur: 14))
                    .position(x: lane.merge, y: Self.trunkY)
            }
        }
        .frame(width: 1230, height: 1080, alignment: .topLeading)
    }

    private func run(_ lane: Lane, _ at: Double) -> Double { ramp(at, lane.forkAt + 16, lane.mergeAt, E.linear) }

    private func path(_ lane: Lane) -> Path {
        var p = Path()
        let forkT = ramp(t, lane.forkAt, lane.forkAt + 20, E.inOutCubic)
        guard forkT > 0 else { return p }
        let start = CGPoint(x: lane.fork, y: Self.trunkY)
        let runStart = CGPoint(x: lane.fork + Self.bend, y: lane.y)
        let runEnd = CGPoint(x: lane.merge - Self.bend, y: lane.y)
        let fork = Path { q in
            q.move(to: start)
            q.addCurve(to: runStart, control1: CGPoint(x: lane.fork + Self.bend * 0.6, y: Self.trunkY), control2: CGPoint(x: lane.fork + Self.bend * 0.4, y: lane.y))
        }
        p.addPath(fork.trimmedPath(from: 0, to: forkT))
        let r = run(lane, t)
        if r > 0 {
            p.move(to: runStart)
            p.addLine(to: CGPoint(x: lerp(runStart.x, runEnd.x, r), y: lane.y))
        }
        let mergeT = ramp(t, lane.mergeAt, lane.mergeAt + 14, E.inOutCubic)
        if mergeT > 0 {
            let merge = Path { q in
                q.move(to: runEnd)
                q.addCurve(to: CGPoint(x: lane.merge, y: Self.trunkY), control1: CGPoint(x: runEnd.x + Self.bend * 0.6, y: lane.y), control2: CGPoint(x: lane.merge - Self.bend * 0.4, y: Self.trunkY))
            }
            p.addPath(merge.trimmedPath(from: 0, to: mergeT))
        }
        return p
    }

    private func decor(_ lane: Lane) -> some View {
        let labelIn = ramp(t, lane.forkAt + 8, lane.forkAt + 26)
        let merged = ramp(t, lane.mergeAt + 8, lane.mergeAt + 20)
        let above = lane.y < Self.trunkY
        return HStack(spacing: 12) {
            AgentMark(agent: lane.session.agent, size: 28)
            VStack(alignment: .leading, spacing: 3) {
                Text(lane.session.branch).font(.system(size: 20, weight: .semibold, design: .monospaced)).foregroundStyle(FC.textPrimary)
                Text("~/…/Worktrees/\(lane.session.project)/\(lane.session.worktree)").font(.system(size: 14, design: .monospaced)).foregroundStyle(FC.textTertiary)
            }
            if merged > 0 {
                Text("merged").font(.system(size: 14, weight: .semibold)).foregroundStyle(FC.statusWorking)
                    .padding(.horizontal, 9).padding(.vertical, 3)
                    .background(FC.statusWorking.opacity(0.16), in: Capsule())
                    .opacity(merged)
            }
        }
        .fixedSize()
        .opacity(labelIn * (1 - 0.3 * merged))
        .offset(x: lane.fork + Self.bend + 14 + 12 * (1 - labelIn), y: lane.y + (above ? -60 : 16))
    }

    @ViewBuilder
    private func commit(_ k: Int) -> some View {
        let lane = Self.lanes[[0, 3, 1, 2, 0, 1, 3, 2][k]]
        let at = Cue.commits[k]
        if t >= at && t < lane.mergeAt + 14 {
            dot(color: lane.color, fill: FC.canvas, r: 8, p: pop(t, at, dur: 12))
                .position(x: lerp(lane.fork + Self.bend, lane.merge - Self.bend, run(lane, at)), y: lane.y)
        }
    }

    private func dot(color: Color, fill: Color, r: CGFloat, p: Double) -> some View {
        Circle().fill(fill).overlay(Circle().strokeBorder(color, lineWidth: 3.5))
            .frame(width: 2 * r, height: 2 * r)
            .scaleEffect(p).opacity(min(1, p * 2))
    }
}

// MARK: - 03 Handoff

/// Two sessions side by side. Claude Code's agent chip opens "Hand off to", Codex CLI's session
/// opens beside it, and the conversation flies across line by line — then Codex carries on.
struct HandoffPanel: View {
    let t: Double

    static let from = CGRect(x: 0, y: 170, width: 570, height: 740)
    static let to = CGRect(x: 600, y: 170, width: 570, height: 740)
    static let lineTop: CGFloat = 72
    static let lineStep: CGFloat = 60

    static let claude: [Line] = [
        .user("> the session store races under load — make it an actor"),
        .tool("⏺ Read(Sources/SessionStore.swift)"),
        .tool("⏺ Two tasks read-modify-write `sessions` in update(_:)."),
        .tool("⏺ Update(Sources/SessionStore.swift)"),
        .dim("  ⎿  Converted to an actor (+42 −31)"),
        .user("> now persist it between launches"),
    ]
    static let codex: [Line] = [
        .user("› the session store races under load — make it an actor"),
        .tool("• Explored  └ Read Sources/SessionStore.swift"),
        .tool("• Two tasks read-modify-write `sessions` in update(_:)."),
        .tool("• Edited Sources/SessionStore.swift"),
        .dim("  └ Converted to an actor (+42 −31)"),
        .user("› now persist it between launches"),
    ]
    static let resume: [Line] = [
        .tool("• Explored  └ Read Sources/Persistence/Store.swift"),
        .tool("• Edited Sources/SessionStore.swift (+28 -2)"),
    ]

    var body: some View {
        let handedOff = t >= Cue.handoff
        let toIn = ramp(t, Cue.handoff, Cue.handoff + 14, E.outQuint)
        let menu = ramp(t, Cue.chipOpen, Cue.chipOpen + 8, E.outBack) * (1 - ramp(t, Cue.handoff, Cue.handoff + 6, E.inCubic))

        ZStack(alignment: .topLeading) {
            TUIPanel(agent: .claudeCode, status: handedOff ? .idle : .waiting,
                     note: handedOff ? "Handed off to Codex CLI" : "12:04", chipPressed: chipPress) {
                ForEach(Self.claude.indices, id: \.self) { i in
                    lineText(Self.claude[i])
                        .opacity(t >= Cue.flights[i] ? 0.3 : 1)
                        .offset(y: CGFloat(i) * Self.lineStep)
                }
            }
            .frame(width: Self.from.width, height: Self.from.height)
            .opacity(1 - 0.35 * toIn)
            .offset(x: Self.from.minX, y: Self.from.minY)

            if toIn > 0 {
                TUIPanel(agent: .codexCLI, status: t >= Cue.resume ? .working : .idle, note: "resumed from Claude Code") {
                    ForEach(Self.codex.indices, id: \.self) { i in
                        lineText(Self.codex[i])
                            .opacity(t >= Cue.flights[i] + 18 ? 1 : 0)
                            .offset(y: CGFloat(i) * Self.lineStep)
                    }
                    let typed = TerminalText.visible(Self.resume, max(0, Int((t - Cue.resume) * 2.4)))
                    ForEach(typed.indices, id: \.self) { i in
                        lineText(typed[i]).offset(y: CGFloat(Self.codex.count + i) * Self.lineStep)
                    }
                }
                .frame(width: Self.to.width, height: Self.to.height)
                .opacity(toIn)
                .offset(x: Self.to.minX + 60 * (1 - toIn), y: Self.to.minY)
            }

            ForEach(Cue.flights.indices, id: \.self) { i in flight(i) }

            transcodedChip

            if menu > 0.001 {
                handoffMenu
                    .scaleEffect(1.25 * (0.92 + 0.08 * menu), anchor: .topLeading)
                    .opacity(min(1, menu))
                    .offset(x: Self.from.minX + 36, y: Self.from.minY + 46)
            }
        }
        .frame(width: 1230, height: 1080, alignment: .topLeading)
    }

    /// What just happened, said plainly: the conversation was rewritten, not summarized.
    @ViewBuilder
    private var transcodedChip: some View {
        let p = ramp(t, Cue.transcoded, Cue.transcoded + 16, E.outBack)
        if p > 0 {
            HStack(spacing: 10) {
                Image(systemName: "arrow.left.arrow.right").font(.system(size: 15, weight: .semibold)).foregroundStyle(FC.originalAccent)
                Text("Transcript rewritten for Codex CLI").font(.system(size: 17, weight: .semibold)).foregroundStyle(FC.textPrimary)
                Text("·").foregroundStyle(FC.textTertiary)
                Text("no model, 0 tokens").font(.system(size: 17, weight: .semibold, design: .monospaced)).foregroundStyle(FC.statusWorking)
            }
            .padding(.horizontal, 18).frame(height: 44)
            .background(Capsule().fill(FC.surfaceElevated.opacity(0.95)))
            .overlay(Capsule().strokeBorder(FC.originalAccent.opacity(0.5), lineWidth: 1))
            .shadow(color: .black.opacity(0.5), radius: 20, y: 10)
            .scaleEffect(0.9 + 0.1 * p)
            .opacity(min(1, p))
            .position(x: Self.to.minX - 15, y: Self.from.maxY + 60)
        }
    }

    private var chipPress: Double {
        ramp(t, Cue.chipOpen - 4, Cue.chipOpen, E.linear) * (1 - ramp(t, Cue.chipOpen, Cue.chipOpen + 6))
    }

    private func lineText(_ line: Line) -> some View {
        Text(line.text)
            .font(.system(size: 15, weight: line.tone == .user ? .semibold : .regular, design: .monospaced))
            .foregroundStyle(line.tone.color)
            .lineLimit(2)
            .frame(width: 520, alignment: .leading)
    }

    /// One line's copy arcing from Claude's transcript to its slot in Codex's.
    @ViewBuilder
    private func flight(_ i: Int) -> some View {
        let p = ramp(t, Cue.flights[i], Cue.flights[i] + 18, E.inOutCubic)
        if p > 0 && p < 1 {
            let y = Self.from.minY + Self.lineTop + CGFloat(i) * Self.lineStep
            let x = lerp(Self.from.minX + 24, Self.to.minX + 24, p)
            lineText(p < 0.5 ? Self.claude[i] : Self.codex[i])
                .padding(.horizontal, 8).padding(.vertical, 4)
                .background(FC.surfaceElevated.opacity(0.92 * sin(.pi * p)), in: RoundedRectangle(cornerRadius: 6))
                .scaleEffect(1 + 0.06 * sin(.pi * p))
                .offset(x: x - 8, y: y - 4 - 80 * sin(.pi * p))
        }
    }

    private var handoffMenu: some View {
        let hover = t >= Cue.chipOpen + 10
        let clicked = ramp(t, Cue.chipPick, Cue.chipPick + 3) * (1 - ramp(t, Cue.chipPick + 5, Cue.chipPick + 9))
        return VStack(alignment: .leading, spacing: 2) {
            section("Running")
            row(.claudeCode, "Claude Code", disabled: true, highlighted: false)
            Rectangle().fill(Color.white.opacity(0.08)).frame(height: 0.5).padding(.vertical, 4)
            section("Hand off to")
            row(.codexCLI, "Codex CLI", disabled: false, highlighted: hover, flash: clicked)
            row(.openCode, "OpenCode", disabled: false, highlighted: false)
            row(.antigravity, "Antigravity", disabled: false, highlighted: false)
            row(.cursorAgent, "Cursor Agent", disabled: false, highlighted: false)
        }
        .padding(6)
        .frame(width: 230)
        .background(RoundedRectangle(cornerRadius: 10, style: .continuous).fill(FC.surfaceElevated))
        .overlay(RoundedRectangle(cornerRadius: 10, style: .continuous).strokeBorder(Color.white.opacity(0.14), lineWidth: 0.5))
        .shadow(color: .black.opacity(0.55), radius: 24, y: 12)
    }

    private func section(_ title: String) -> some View {
        Text(title).font(.system(size: 11, weight: .semibold)).foregroundStyle(FC.textTertiary).padding(.horizontal, 8).padding(.top, 4)
    }

    private func row(_ agent: AgentKind, _ title: String, disabled: Bool, highlighted: Bool, flash: Double = 0) -> some View {
        HStack(spacing: 8) {
            AgentMark(agent: agent, size: 14)
            Text(title).font(.system(size: 13)).foregroundStyle(highlighted ? .white : FC.textPrimary)
            Spacer()
        }
        .opacity(disabled ? 0.45 : 1)
        .padding(.horizontal, 8).frame(height: 26)
        .background(highlighted ? FC.originalAccent.opacity(0.9 - 0.4 * flash) : .clear, in: RoundedRectangle(cornerRadius: 6))
    }
}

/// A session in the focus presentation: the session bar (with its agent chip) over the transcript.
private struct TUIPanel<Content: View>: View {
    let agent: AgentKind
    let status: Status
    let note: String
    var chipPressed: Double = 0
    @ViewBuilder let content: Content

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 9) {
                StatusDot(status: status, size: 8)
                HStack(spacing: 6) {
                    AgentMark(agent: agent, size: 15)
                    Text(agent == .codexCLI ? "Codex CLI" : "Claude Code").font(.system(size: 14, weight: .medium)).foregroundStyle(FC.textPrimary)
                    Image(systemName: "chevron.down").font(.system(size: 9, weight: .bold)).foregroundStyle(FC.textSecondary)
                }
                .padding(.leading, 7).padding(.trailing, 6).padding(.vertical, 4)
                .background(Capsule().fill(Color.white.opacity(0.08 + 0.12 * chipPressed)))
                .overlay(Capsule().strokeBorder((agent == .codexCLI ? Color(red: 0.49, green: 0.49, blue: 1) : Color(red: 0.85, green: 0.47, blue: 0.34)).opacity(0.55), lineWidth: 1))
                HStack(spacing: 4) {
                    Text("api-server").foregroundStyle(FC.textTertiary)
                    Text("/").foregroundStyle(FC.textTertiary.opacity(0.6))
                    Text("Session store").foregroundStyle(FC.textPrimary)
                }
                .font(.system(size: 14, weight: .medium))
                Spacer()
                Text(note).font(.system(size: 12)).foregroundStyle(FC.textTertiary)
            }
            .padding(.horizontal, 14).frame(height: 48)
            Rectangle().fill(Color.white.opacity(0.08)).frame(height: 0.5)
            ZStack(alignment: .topLeading) { content }
                .padding(.horizontal, 24).padding(.top, HandoffPanel.lineTop - 48)
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        }
        .glassPanel(cornerRadius: 14, tint: FlotillaGlassTint.terminal + 0.2)
        .clipShape(RoundedRectangle(cornerRadius: 14, style: .continuous))
        .shadow(color: .black.opacity(0.5), radius: 30, y: 16)
    }
}

// MARK: - 04 Board

/// The Board presentation: status columns of glass cards, each lit from its corner by its status.
/// Cards glide between columns as sessions change state.
struct BoardPanel: View {
    let t: Double

    struct Card {
        let session: Session
        let columns: [Int] // column after 0, 1, 2, 3 moves
        let churn: (Int, Int)
        let output: String
    }

    static let columnTitles = ["Working", "Waiting", "Ready for Review"]
    static let columnStatus: [Status] = [.working, .waiting, .ready]
    static let cards: [Card] = [
        Card(session: Fleet.sessions[0], columns: [0, 2, 2, 2], churn: (42, 8), output: "Rate limiting is in. 14 tests pass."),
        Card(session: Fleet.sessions[4], columns: [1, 1, 0, 0], churn: (23, 5), output: "Running the session-token migration"),
        Card(session: Fleet.sessions[1], columns: [0, 0, 0, 1], churn: (64, 17), output: "Which palette should settings use?"),
        Card(session: Fleet.sessions[2], columns: [2, 2, 2, 2], churn: (12, 3), output: "cargo clippy: 0 warnings"),
        Card(session: Fleet.sessions[5], columns: [0, 0, 0, 0], churn: (9, 2), output: "Caching ~/.cargo between runs"),
    ]

    static let colX: [CGFloat] = [40, 440, 840]
    static let cardH: CGFloat = 206

    var body: some View {
        let done = Cue.boardMoves.filter { t >= $0 }.count
        let p = done == 0 ? 0 : ramp(t, Cue.boardMoves[done - 1], Cue.boardMoves[done - 1] + 30, E.inOutCubic)
        let before = layout(max(0, done - 1)), after = layout(done)

        ZStack(alignment: .topLeading) {
            ForEach(0..<3, id: \.self) { c in
                let count = Self.cards.filter { $0.columns[done] == c }.count
                HStack(spacing: 8) {
                    StatusDot(status: Self.columnStatus[c], size: 8)
                    Text(Self.columnTitles[c]).font(.system(size: 19, weight: .semibold)).foregroundStyle(FC.textPrimary)
                    Text("\(count)").font(.system(size: 17)).foregroundStyle(FC.textTertiary)
                }
                .offset(x: Self.colX[c] + 6, y: 110)
            }
            ForEach(Self.cards.indices, id: \.self) { i in
                let a = before[i], b = after[i]
                let moving = a != b
                let pos = lerp(a, b, p)
                let lift = moving ? sin(.pi * p) : 0
                let column = Self.cards[i].columns[done == 0 ? 0 : (p > 0.5 ? done : done - 1)]
                card(Self.cards[i], status: Self.columnStatus[column])
                    .scaleEffect(1 + 0.06 * lift)
                    .shadow(color: .black.opacity(0.5 * lift), radius: 30 * lift, y: 20 * lift)
                    .offset(x: pos.x, y: pos.y - 30 * lift)
                    .zIndex(moving ? 10 : 0)
            }
        }
        .frame(width: 1230, height: 1080, alignment: .topLeading)
    }

    private func layout(_ state: Int) -> [CGPoint] {
        var slot = [0, 0, 0]
        return Self.cards.map { card in
            let c = card.columns[state]
            defer { slot[c] += 1 }
            return CGPoint(x: Self.colX[c], y: 160 + CGFloat(slot[c]) * (Self.cardH + 18))
        }
    }

    private func card(_ c: Card, status: Status) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 6) {
                AgentMark(agent: c.session.agent, size: 14)
                Text(c.session.agent == .codexCLI ? "Codex CLI" : c.session.agent == .openCode ? "OpenCode" : "Claude Code")
                    .font(.system(size: 13, weight: .medium)).foregroundStyle(FC.textSecondary)
                Spacer()
                Text("now").font(.system(size: 13, design: .monospaced)).foregroundStyle(FC.textTertiary)
            }
            Text(c.session.title).font(.system(size: 19, weight: .semibold)).foregroundStyle(FC.textPrimary)
            HStack(spacing: 5) {
                Image(systemName: status == .ready ? "checkmark.circle" : status.needsYou ? "questionmark.bubble" : "gearshape.2")
                    .font(.system(size: 12, weight: .semibold))
                Text(status.title).font(.system(size: 13, weight: .semibold))
                Spacer()
                (Text("+\(c.churn.0)").foregroundStyle(FC.diffAdded) + Text(" −\(c.churn.1)").foregroundStyle(FC.diffRemoved))
                    .font(.system(size: 13, weight: .semibold, design: .monospaced))
            }
            .foregroundStyle(status.color)
            HStack(spacing: 5) {
                Image(systemName: "arrow.triangle.branch").font(.system(size: 11))
                Text(c.session.branch).font(.system(size: 12, design: .monospaced)).lineLimit(1)
            }
            .foregroundStyle(FC.textSecondary)
            Rectangle().fill(Color.white.opacity(0.08)).frame(height: 0.5)
            Text(c.output).font(.system(size: 12.5, design: .monospaced)).foregroundStyle(FC.textTertiary).lineLimit(1)
        }
        .padding(17)
        .frame(width: 370, height: Self.cardH, alignment: .topLeading)
        .background(RadialGradient(colors: [status.color.opacity(status.needsYou ? 0.32 : 0.2), .clear], center: .topLeading, startRadius: 0, endRadius: 260))
        .glassPanel(cornerRadius: 14, tint: FlotillaGlassTint.elevated + 0.2, rim: 0.5)
        .clipShape(RoundedRectangle(cornerRadius: 14, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 14, style: .continuous)
            .strokeBorder(LinearGradient(colors: [status.color.opacity(0.55), FC.separator.opacity(0.5)], startPoint: .topLeading, endPoint: .bottomTrailing), lineWidth: 1))
    }
}

// MARK: - 05 Review

/// The session's changes, hunk by hunk, then "Ready for Review" becomes "Merged".
struct DiffPanel: View {
    let t: Double

    static let lines: [(n: String, text: String, kind: Int)] = [ // kind: 0 context, 1 added, -1 removed
        ("38", "export function limit(req: Request, res: Response) {", 0),
        ("39", "  const key = clientKey(req)", 0),
        ("40", "  if (count > limit) throw new Error()", -1),
        ("40", "  const bucket = buckets.get(key) ?? fresh()", 1),
        ("41", "  bucket.refill(now())", 1),
        ("42", "  if (!bucket.take()) return tooMany(res)", 1),
        ("43", "  res.setHeader(\"X-RateLimit-Remaining\", bucket.tokens)", 1),
        ("44", "  return next()", 0),
    ]

    var body: some View {
        let merged = ramp(t, Cue.merge, Cue.merge + 10, E.outBack)
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 10) {
                Image(systemName: "text.page.badge.magnifyingglass").font(.system(size: 16))
                Text("Review · Rate limiter").font(.system(size: 18, weight: .semibold))
                Spacer()
                statusPill(merged: merged)
            }
            .foregroundStyle(FC.textPrimary)
            .padding(.horizontal, 22).frame(height: 58)
            Rectangle().fill(Color.white.opacity(0.08)).frame(height: 0.5)
            HStack(spacing: 10) {
                Image(systemName: "doc.text").font(.system(size: 14)).foregroundStyle(FC.textSecondary)
                Text("src/limiter.ts").font(.system(size: 16, weight: .medium, design: .monospaced)).foregroundStyle(FC.textPrimary)
                (Text("+42").foregroundStyle(FC.diffAdded) + Text(" −8").foregroundStyle(FC.diffRemoved)).font(.system(size: 15, weight: .semibold, design: .monospaced))
            }
            .padding(.horizontal, 22).padding(.top, 18).padding(.bottom, 10)
            Text("@@ -38,9 +38,17 @@").font(.system(size: 14, design: .monospaced)).foregroundStyle(FC.statusReady.opacity(0.8))
                .padding(.horizontal, 22).padding(.bottom, 8)
            ForEach(Self.lines.indices, id: \.self) { i in line(i) }
            Spacer()
        }
        .frame(width: 1100, height: 780)
        .glassPanel(cornerRadius: 18, tint: FlotillaGlassTint.inspector)
        .clipShape(RoundedRectangle(cornerRadius: 18, style: .continuous))
        .offset(x: 40, y: 150)
        .frame(width: 1230, height: 1080, alignment: .topLeading)
    }

    private func line(_ i: Int) -> some View {
        let l = Self.lines[i]
        let p = ramp(t, Cue.diffLines[i], Cue.diffLines[i] + 12, E.outQuint)
        let flash = 1 - ramp(t, Cue.diffLines[i], Cue.diffLines[i] + 30)
        let color: Color = l.kind > 0 ? FC.diffAdded : l.kind < 0 ? FC.diffRemoved : .clear
        return HStack(spacing: 14) {
            Text(l.n).foregroundStyle(FC.textTertiary).frame(width: 36, alignment: .trailing)
            Text(l.kind > 0 ? "+" : l.kind < 0 ? "−" : " ").foregroundStyle(color == .clear ? FC.textTertiary : color)
            Text(l.text).foregroundStyle(l.kind == 0 ? FC.textSecondary : FC.textPrimary)
            Spacer()
        }
        .font(.system(size: 17, design: .monospaced))
        .padding(.horizontal, 22).frame(height: 38)
        .background(color.opacity(0.14 + 0.2 * flash))
        .opacity(p)
        .offset(x: 30 * (1 - p))
    }

    private func statusPill(merged: Double) -> some View {
        let isMerged = t >= Cue.merge
        return HStack(spacing: 6) {
            Image(systemName: isMerged ? "checkmark.circle.fill" : "checkmark.circle")
            Text(isMerged ? "Merged into main" : "Ready for Review")
        }
        .font(.system(size: 14, weight: .semibold))
        .foregroundStyle(isMerged ? FC.statusWorking : FC.statusReady)
        .padding(.horizontal, 12).frame(height: 30)
        .background((isMerged ? FC.statusWorking : FC.statusReady).opacity(0.16), in: Capsule())
        .scaleEffect(isMerged ? 0.9 + 0.1 * merged : 1)
    }
}
