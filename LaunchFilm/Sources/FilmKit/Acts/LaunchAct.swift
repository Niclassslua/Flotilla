import DesignSystem
import SessionKit
import SwiftUI

/// 0:12 — ⌘N. The New Session launcher lifts off the app toward the lens while the window behind
/// it racks out of focus. The goal types itself — each letter lands orange and settles to white —
/// the worktree preview fills in, ↩, and an orange shutter closes on the frame.
struct LaunchAct: View {
    let t: Double

    static let goal = "Add token-bucket rate limiting to the public API"
    static let branch = "flotilla/token-bucket-rate-limiting"

    var body: some View {
        let lift = ramp(t, Cue.launcherLift, Cue.launcherLift + 54, E.outQuint)
        let rack = ramp(t, Cue.launcherLift, Cue.launcherLift + 40, E.inOutCubic)
        let cam = Camera.mix(Camera(), Camera(zoom: 1.12, center: CGPoint(x: 1010, y: 560)), rack)
        let pressed = ramp(t, Cue.launchKey, Cue.launchKey + 3) * (1 - ramp(t, Cue.launchKey + 8, Cue.launchKey + 14))

        ZStack {
            AppStage(t: t, detail: .empty) { EmptyWorkspace() }
                .camera(cam)
                .blur(radius: 14 * rack)
                .overlay(Color.black.opacity(0.35 * rack))
            if t >= Cue.launcherLift {
                Launcher(t: t, pressed: pressed)
                    .rotation3DEffect(.degrees(22 * (1 - lift)), axis: (x: 1, y: 0, z: 0), anchor: .bottom, perspective: 0.5)
                    .scaleEffect(lerp(1.2, 1.9, lift))
                    .offset(y: 90 * (1 - lift))
                    .opacity(min(1, (t - Cue.launcherLift) / 8))
                    .shadow(color: .black.opacity(0.6), radius: 60, y: 30)
                    .position(x: 960, y: 520)
            }
            let keyIn = ramp(t, Cue.launchKey - 16, Cue.launchKey - 4, E.outBack)
            Keycap(label: "↩", pressed: pressed, size: 110)
                .scaleEffect(0.6 + 0.4 * keyIn)
                .opacity(keyIn * (1 - ramp(t, Cue.shutter, Cue.shutter + 6)))
                .position(x: 1700, y: 880)
            Shutter(close: ramp(t, Cue.shutter, Act.launch.range.upperBound, E.inExpo))
        }
        .frame(width: Film.width, height: Film.height)
    }
}

/// Orange bars closing from the top and bottom onto a line through the middle of the frame.
struct Shutter: View {
    let close: Double
    var body: some View {
        if close > 0 {
            let h = Film.height / 2 * close
            ZStack {
                Rectangle().fill(FC.originalAccent).frame(height: h).frame(maxHeight: .infinity, alignment: .top)
                Rectangle().fill(FC.originalAccent).frame(height: h).frame(maxHeight: .infinity, alignment: .bottom)
            }
            .frame(width: Film.width, height: Film.height)
        }
    }
}

/// The empty Grid: what the detail column shows before any session is running.
struct EmptyWorkspace: View {
    var body: some View {
        VStack(spacing: 10) {
            SailMark(size: 34, color: FC.textTertiary)
            Text("Your agents, in formation").font(.system(size: 17, weight: .semibold)).foregroundStyle(FC.textSecondary)
            HStack(spacing: 6) {
                Text("⌘N").font(.system(size: 11, weight: .medium, design: .rounded)).padding(.horizontal, 5).padding(.vertical, 2)
                    .background(Color.white.opacity(0.08), in: RoundedRectangle(cornerRadius: 4))
                Text("New Session").font(.system(size: 12))
            }
            .foregroundStyle(FC.textTertiary)
        }
        .position(x: AppLayout.content.midX, y: AppLayout.content.midY)
    }
}

/// The New Session window's Tiles design: the goal over Workspace, Agent and Launch.
struct Launcher: View {
    let t: Double
    var pressed: Double = 0

    var body: some View {
        let typed = Int(ramp(t, Cue.typeFrom, Cue.typeTo, E.linear) * Double(LaunchAct.goal.count))
        VStack(alignment: .leading, spacing: 0) {
            goalField(typed: typed)
                .padding(.horizontal, 24).padding(.top, 24).padding(.bottom, 16)
            HStack(alignment: .top, spacing: 12) {
                workspaceTile
                agentTile
                launchTile
            }
            .frame(height: 148)
            .padding(.horizontal, 16)
            HStack(spacing: 12) {
                Text("⌥↩ new line  ·  ⌘↩ launch from any control").font(.system(size: 11)).foregroundStyle(FC.textTertiary)
                Spacer(minLength: 8)
                HStack(spacing: 6) {
                    Text("Launch & Stay")
                    keycap("⇧⌘↩", onAccent: false)
                }
                .font(.system(size: 12, weight: .medium)).foregroundStyle(FC.textPrimary)
                .padding(.horizontal, 10).frame(height: 28)
                .background(FC.surfaceElevated, in: RoundedRectangle(cornerRadius: 7, style: .continuous))
                .overlay(RoundedRectangle(cornerRadius: 7, style: .continuous).strokeBorder(FC.separator, lineWidth: 0.5))
                HStack(spacing: 6) {
                    Text("Launch")
                    keycap("↩", onAccent: true)
                }
                .font(.system(size: 12, weight: .semibold)).foregroundStyle(.white)
                .padding(.horizontal, 12).frame(height: 28)
                .background(FC.originalAccent.opacity(typed > 0 ? 1 : 0.4), in: RoundedRectangle(cornerRadius: 7, style: .continuous))
                .overlay(RoundedRectangle(cornerRadius: 7, style: .continuous).fill(Color.white.opacity(0.25 * pressed)))
                .scaleEffect(1 - 0.05 * pressed)
            }
            .padding(.horizontal, 24).padding(.vertical, 16)
        }
        .frame(width: 740)
        .background(RoundedRectangle(cornerRadius: 16, style: .continuous).fill(FC.surface.opacity(0.82)))
        .glassPanel(cornerRadius: 16, tint: 0, rim: 1.2)
    }

    private func goalField(typed: Int) -> some View {
        let chars = Array(LaunchAct.goal)
        let perChar = (Cue.typeTo - Cue.typeFrom) / Double(chars.count)
        var text = Text("")
        for i in 0..<typed {
            let settle = ramp(t, Cue.typeFrom + Double(i + 1) * perChar, Cue.typeFrom + Double(i + 1) * perChar + 10, E.outCubic)
            text = text + Text(String(chars[i])).foregroundStyle(lerpColor(settle))
        }
        return ZStack(alignment: .topLeading) {
            if typed == 0 {
                Text("Describe the outcome…   @ project   / agent").foregroundStyle(FC.textTertiary)
            }
            (text + Text("|").foregroundStyle(FC.originalAccent.opacity(Int(t / 12) % 2 == 0 ? 1 : 0.2)))
        }
        .font(.system(size: 20))
        .frame(maxWidth: .infinity, minHeight: 56, alignment: .topLeading)
    }

    private func lerpColor(_ settle: Double) -> Color {
        Color(red: lerp(0.96, 1, settle), green: lerp(0.36, 1, settle), blue: lerp(0.16, 1, settle))
    }

    private func tile<Content: View>(_ title: String, @ViewBuilder content: () -> Content) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(title.uppercased()).font(.system(size: 10, weight: .semibold)).tracking(0.8).foregroundStyle(FC.textTertiary)
            content()
        }
        .padding(14)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .background(FC.surfaceElevated.opacity(0.45), in: RoundedRectangle(cornerRadius: 12, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 12, style: .continuous).strokeBorder(FC.separator, lineWidth: 0.5))
    }

    private var workspaceTile: some View {
        tile("Workspace") {
            HStack(spacing: 6) {
                Image(systemName: "folder.fill").font(.system(size: 10, weight: .medium)).foregroundStyle(FC.originalAccent)
                Text("api-server").font(.system(size: 11, weight: .semibold)).foregroundStyle(FC.textPrimary)
                Image(systemName: "chevron.up.chevron.down").font(.system(size: 8, weight: .semibold)).foregroundStyle(FC.textTertiary)
            }
            .padding(.horizontal, 9).padding(.vertical, 5)
            .background(FC.surfaceElevated.opacity(0.7), in: Capsule())
            .overlay(Capsule().strokeBorder(FC.separator, lineWidth: 0.5))
            Spacer(minLength: 0)
            HStack(spacing: 0) {
                Text("Checkout").foregroundStyle(FC.textSecondary).frame(maxWidth: .infinity)
                HStack(spacing: 4) {
                    Image(systemName: "arrow.triangle.branch").font(.system(size: 9))
                    Text("Worktree")
                }
                .foregroundStyle(FC.textPrimary).frame(maxWidth: .infinity, maxHeight: .infinity)
                .background(Color.white.opacity(0.1), in: RoundedRectangle(cornerRadius: 6))
            }
            .font(.system(size: 11, weight: .medium))
            .frame(height: 26).padding(2)
            .background(Color.black.opacity(0.25), in: RoundedRectangle(cornerRadius: 8))
        }
    }

    private var agentTile: some View {
        tile("Agent") {
            HStack(spacing: 8) {
                AgentMark(agent: .claudeCode, size: 20)
                Text("Claude Code").font(.system(size: 14, weight: .semibold)).foregroundStyle(FC.textPrimary)
            }
            HStack(spacing: 2) {
                ForEach([AgentKind.claudeCode, .codexCLI, .openCode, .antigravity, .cursorAgent], id: \.self) { agent in
                    AgentMark(agent: agent, size: 13)
                        .frame(maxWidth: .infinity).frame(height: 22)
                        .background(agent == .claudeCode ? Color.white.opacity(0.12) : .clear, in: RoundedRectangle(cornerRadius: 6))
                }
            }
            .padding(2)
            .background(Color.black.opacity(0.25), in: RoundedRectangle(cornerRadius: 8))
            HStack(spacing: 6) {
                chip("Opus")
                chip("High")
            }
        }
    }

    private var launchTile: some View {
        let branchTyped = Int(ramp(t, Cue.agentPick - 8, Cue.agentPick + 10, E.linear) * Double(LaunchAct.branch.count))
        return tile("Launch") {
            VStack(alignment: .leading, spacing: 4) {
                HStack(spacing: 6) {
                    Image(systemName: "arrow.triangle.branch").font(.system(size: 12)).foregroundStyle(FC.statusReady)
                    Text("New worktree").font(.system(size: 14, weight: .semibold)).foregroundStyle(FC.textPrimary)
                }
                Text(branchTyped > 0 ? String(LaunchAct.branch.prefix(branchTyped)) : "flotilla/…")
                    .font(.system(size: 11, design: .monospaced)).foregroundStyle(FC.textSecondary).lineLimit(1)
                Text("$ claude").font(.system(size: 11, design: .monospaced)).foregroundStyle(FC.textTertiary)
            }
            Spacer(minLength: 0)
            HStack(spacing: 6) {
                Capsule().fill(Color.white.opacity(0.14)).frame(width: 26, height: 15)
                    .overlay(Circle().fill(.white).frame(width: 11, height: 11).padding(2), alignment: .leading)
                Text("Plan").font(.system(size: 11, weight: .medium)).foregroundStyle(FC.textSecondary)
            }
        }
    }

    private func chip(_ label: String) -> some View {
        HStack(spacing: 4) {
            Text(label).font(.system(size: 11, weight: .semibold)).foregroundStyle(FC.textPrimary)
            Image(systemName: "chevron.up.chevron.down").font(.system(size: 7, weight: .semibold)).foregroundStyle(FC.textTertiary)
        }
        .padding(.horizontal, 8).padding(.vertical, 4)
        .background(FC.surfaceElevated.opacity(0.7), in: Capsule())
        .overlay(Capsule().strokeBorder(FC.separator, lineWidth: 0.5))
    }

    private func keycap(_ text: String, onAccent: Bool) -> some View {
        Text(text)
            .font(.system(size: 10, weight: .medium, design: .rounded))
            .foregroundStyle(onAccent ? Color.white.opacity(0.85) : FC.textTertiary)
            .padding(.horizontal, 5).frame(minWidth: 18, minHeight: 16)
            .background((onAccent ? Color.white.opacity(0.18) : Color.white.opacity(0.06)), in: RoundedRectangle(cornerRadius: 4))
    }
}
