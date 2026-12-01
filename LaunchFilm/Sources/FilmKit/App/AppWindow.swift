import DesignSystem
import SessionKit
import SwiftUI

/// The window is laid out at the app's real point sizes, then scaled up so it reads at 1080p.
enum AppLayout {
    static let size = CGSize(width: 1440, height: 800)
    static let scale: CGFloat = 1.28
    static let origin = CGPoint(x: (Film.width - size.width * scale) / 2, y: (Film.height - size.height * scale) / 2)
    static let sidebar: CGFloat = 236
    static let bar: CGFloat = 44
    static let groupBar: CGFloat = 34
    static let wordmarkSize: CGFloat = 16
    static let sailCenter = CGPoint(x: sidebar + 22, y: bar / 2)
    static let wordmarkDot = Lockup.dot(left: sidebar + 36, bar / 2, size: wordmarkSize)
    static let content = CGRect(x: sidebar + 8, y: bar + groupBar, width: size.width - sidebar - 16, height: size.height - bar - groupBar - 8)

    static func tile(_ i: Int) -> CGRect {
        let w = (content.width - 16) / 3, h = (content.height - 8) / 2
        return CGRect(x: content.minX + CGFloat(i % 3) * (w + 8), y: content.minY + CGFloat(i / 3) * (h + 8), width: w, height: h)
    }

    /// Window point → stage (frame) point, before any camera.
    static func toStage(_ p: CGPoint) -> CGPoint {
        CGPoint(x: origin.x + p.x * scale, y: origin.y + p.y * scale)
    }

    static func toStage(_ r: CGRect) -> CGRect {
        CGRect(origin: toStage(r.origin), size: CGSize(width: r.width * scale, height: r.height * scale))
    }
}

struct TileState {
    var status: Status = .working
    var chars = 0
    var selected: Double = 0
    var permission: Double = 0
    var pressed: Double = 0
    var appear: Double = 1
    var dim: Double = 0
    var diff: (Int, Int)? = nil
    /// 1 while a tile is still falling toward the table, 0 once it has landed.
    var lift: Double = 0
    /// What the permission prompt asks, and why.
    var ask = (command: "npm run migrate -- --env=prod", reason: "Run the session-token migration")
}

let projectTint: [String: Color] = [
    "api-server": Color(red: 0.25, green: 0.55, blue: 0.95),
    "web": Color(red: 0.62, green: 0.42, blue: 0.95),
    "cli": Color(red: 0.25, green: 0.72, blue: 0.45),
    "ios-app": Color(red: 0.95, green: 0.38, blue: 0.62),
    "infra": Color(red: 0.2, green: 0.7, blue: 0.75),
]

/// What the detail column shows.
enum Detail {
    case grid([TileState])
    case empty
}

/// The Flotilla window with Liquid Glass on (the app's default): a clear window over the desktop,
/// glass columns tinted with `FlotillaGlassTint`, borderless navigator rows.
struct AppWindow<Overlay: View>: View {
    let t: Double
    var detail: Detail
    var statuses: [Status] = Array(repeating: .working, count: 6)
    var showMark = true
    /// The Grid's group bar; other screens (Home, a project) don't have one.
    var groupBar = true
    /// Whether the navigator's Home row is selected.
    var homeSelected = false
    @ViewBuilder var overlay: Overlay

    var body: some View {
        ZStack(alignment: .topLeading) {
            // The desktop seen through the window's glass.
            Backdrop(t: t, glass: true)
                .offset(x: -AppLayout.origin.x, y: -AppLayout.origin.y)
                .scaleEffect(1 / AppLayout.scale, anchor: .topLeading)
                .frame(width: AppLayout.size.width, height: AppLayout.size.height, alignment: .topLeading)
            FC.canvas.opacity(FlotillaGlassTint.detail)
            Rectangle().fill(FC.canvas.opacity(FlotillaGlassTint.sidebar - FlotillaGlassTint.detail))
                .frame(width: AppLayout.sidebar, height: AppLayout.size.height)
                .overlay(alignment: .trailing) { Rectangle().fill(Color.white.opacity(0.08)).frame(width: 0.5) }

            Navigator(statuses: statuses, gridMembers: { if case .grid = detail { true } else { false } }(), homeSelected: homeSelected)
            GlobalBar(showMark: showMark)
            if groupBar { GroupBar() }

            switch detail {
            case .grid(let tiles):
                ForEach(Fleet.sessions.indices, id: \.self) { i in
                    let r = AppLayout.tile(i)
                    SessionTile(session: Fleet.sessions[i], state: tiles[i])
                        .frame(width: r.width, height: r.height)
                        .scaleEffect((0.96 + 0.04 * tiles[i].appear) * (1 + 0.45 * tiles[i].lift))
                        .opacity(tiles[i].appear * (1 - 0.65 * tiles[i].dim) * (1 - 0.5 * tiles[i].lift))
                        .shadow(color: .black.opacity(0.5 * tiles[i].lift), radius: 30 * tiles[i].lift, y: 40 * tiles[i].lift)
                        .offset(x: r.minX, y: r.minY - 220 * tiles[i].lift)
                }
            case .empty:
                EmptyView()
            }
            overlay
        }
        .frame(width: AppLayout.size.width, height: AppLayout.size.height, alignment: .topLeading)
        .clipShape(RoundedRectangle(cornerRadius: 16, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 16, style: .continuous).strokeBorder(
            LinearGradient(colors: [.white.opacity(0.28), .white.opacity(0.08), .white.opacity(0.14)], startPoint: .top, endPoint: .bottom),
            lineWidth: 0.75))
    }
}

extension AppWindow where Overlay == EmptyView {
    init(t: Double, detail: Detail, statuses: [Status] = Array(repeating: .working, count: 6), showMark: Bool = true) {
        self.init(t: t, detail: detail, statuses: statuses, showMark: showMark) { EmptyView() }
    }
}

/// The desktop plus the window scaled into the frame. Cameras apply on top of this.
struct AppStage<Overlay: View>: View {
    let t: Double
    var detail: Detail
    var statuses: [Status] = Array(repeating: .working, count: 6)
    var showMark = true
    var windowOpacity: Double = 1
    var groupBar = true
    var homeSelected = false
    @ViewBuilder var overlay: Overlay

    var body: some View {
        ZStack(alignment: .topLeading) {
            Backdrop(t: t)
            AppWindow(t: t, detail: detail, statuses: statuses, showMark: showMark, groupBar: groupBar, homeSelected: homeSelected) { overlay }
                .scaleEffect(AppLayout.scale, anchor: .topLeading)
                .frame(width: AppLayout.size.width * AppLayout.scale, height: AppLayout.size.height * AppLayout.scale, alignment: .topLeading)
                .shadow(color: .black.opacity(0.55), radius: 50, y: 24)
                .offset(x: AppLayout.origin.x, y: AppLayout.origin.y)
                .opacity(windowOpacity)
        }
        .frame(width: Film.width, height: Film.height, alignment: .topLeading)
    }
}

extension AppStage where Overlay == EmptyView {
    init(t: Double, detail: Detail, statuses: [Status] = Array(repeating: .working, count: 6), showMark: Bool = true, windowOpacity: Double = 1) {
        self.init(t: t, detail: detail, statuses: statuses, showMark: showMark, windowOpacity: windowOpacity) { EmptyView() }
    }
}

// MARK: - Navigator

private struct Navigator: View {
    let statuses: [Status]
    let gridMembers: Bool
    var homeSelected = false

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 8) {
                ForEach([Color(red: 1, green: 0.37, blue: 0.34), Color(red: 1, green: 0.74, blue: 0.18), Color(red: 0.16, green: 0.78, blue: 0.25)], id: \.self) {
                    Circle().fill($0).frame(width: 12, height: 12)
                }
                Spacer()
                Image(systemName: "sidebar.left").font(.system(size: 12)).foregroundStyle(FC.textSecondary)
                    .frame(width: 30, height: 26).chromeCapsule()
            }
            .frame(height: AppLayout.bar)
            HStack(spacing: 6) {
                Image(systemName: "magnifyingglass").font(.system(size: 10))
                Text("Search sessions…").font(.system(size: 11))
                Spacer()
            }
            .foregroundStyle(FC.textTertiary)
            .padding(.horizontal, 9).frame(height: 26)
            .background(Color.white.opacity(0.06), in: RoundedRectangle(cornerRadius: 7))
            HStack(spacing: 7) {
                Image(systemName: "house").font(.system(size: 11))
                Text("Home").font(.system(size: 12, weight: .semibold))
            }
            .foregroundStyle(FC.textPrimary)
            .padding(.vertical, 5).padding(.horizontal, 6)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(FC.originalAccent.opacity(homeSelected ? 0.2 : 0), in: RoundedRectangle(cornerRadius: 7, style: .continuous))
            .padding(.top, 7).padding(.leading, -2)
            ForEach(Fleet.projects, id: \.self) { project in
                ProjectHeader(project: project)
                ForEach(Fleet.sessions.indices.filter { Fleet.sessions[$0].project == project }, id: \.self) { i in
                    SessionRow(session: Fleet.sessions[i], status: statuses[i], gridMember: gridMembers)
                }
            }
            Spacer()
            HStack(spacing: 6) {
                Image(systemName: "plus").font(.system(size: 11, weight: .semibold))
                Text("New Session").font(.system(size: 12, weight: .semibold))
            }
            .foregroundStyle(FC.textPrimary)
            .padding(.horizontal, 12).frame(height: 30)
            .chromeCapsule()
            .padding(.bottom, 12)
        }
        .padding(.horizontal, 12)
        .frame(width: AppLayout.sidebar, height: AppLayout.size.height, alignment: .topLeading)
    }
}

private struct ProjectHeader: View {
    let project: String
    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 8) {
                Image(systemName: "chevron.down").font(.system(size: 8, weight: .semibold)).foregroundStyle(FC.textTertiary)
                RoundedRectangle(cornerRadius: 6).fill(projectTint[project, default: .gray].opacity(0.24))
                    .frame(width: 22, height: 22)
                    .overlay(Text(project.prefix(1).uppercased()).font(.system(size: 11, weight: .bold)).foregroundStyle(projectTint[project, default: .gray]))
                VStack(alignment: .leading, spacing: 1) {
                    Text(project).font(.system(size: 12.5, weight: .semibold)).foregroundStyle(FC.textPrimary)
                    Text("~/Developer/\(project)").font(.system(size: 9, design: .monospaced)).foregroundStyle(FC.textTertiary)
                }
            }
            Rectangle().fill(projectTint[project, default: .gray].opacity(0.35)).frame(height: 0.5).padding(.top, 6)
        }
        .padding(.top, 9).padding(.bottom, 4)
    }
}

private struct SessionRow: View {
    let session: Session
    let status: Status
    let gridMember: Bool

    var body: some View {
        HStack(spacing: 9) {
            AgentMark(agent: session.agent, size: 18)
                .overlay(alignment: .bottomTrailing) {
                    StatusDot(status: status, size: 6.5).overlay(Circle().strokeBorder(Color.black.opacity(0.5), lineWidth: 1.2)).offset(x: 2.5, y: 2.5)
                }
            VStack(alignment: .leading, spacing: 1) {
                Text(session.title).font(.system(size: 11.5, weight: .semibold)).foregroundStyle(FC.textPrimary)
                Text(status.title).font(.system(size: 10, weight: .semibold)).foregroundStyle(status.color)
            }
            Spacer()
            Text("now").font(.system(size: 9.5)).foregroundStyle(FC.textTertiary)
        }
        .padding(.horizontal, 10).frame(height: 36)
        .overlay {
            if gridMember {
                RoundedRectangle(cornerRadius: 7, style: .continuous).strokeBorder(FC.originalAccent.opacity(0.8), lineWidth: 1.5)
            }
        }
        .overlay(alignment: .topTrailing) {
            if gridMember {
                Circle().fill(FC.originalAccent).frame(width: 11, height: 11)
                    .overlay(Image(systemName: "checkmark").font(.system(size: 6, weight: .heavy)).foregroundStyle(.white))
                    .offset(x: 4, y: -4)
            }
        }
        .padding(.vertical, 2)
    }
}

// MARK: - Bars

private struct GlobalBar: View {
    let showMark: Bool
    var body: some View {
        ZStack(alignment: .topLeading) {
            if showMark {
                SailMark(size: 15).position(AppLayout.sailCenter)
                Wordmark(dot: AppLayout.wordmarkDot, size: AppLayout.wordmarkSize)
            }
            HStack(spacing: 16) {
                Image(systemName: "chevron.left")
                Image(systemName: "chevron.right").opacity(0.4)
            }
            .font(.system(size: 12, weight: .semibold)).foregroundStyle(FC.textSecondary)
            .frame(width: 66, height: 28).chromeCapsule()
            .position(x: AppLayout.wordmarkDot.x + 52, y: AppLayout.bar / 2)
            HStack(spacing: 4) {
                Image(systemName: "square.grid.2x2").foregroundStyle(FC.originalAccent)
                    .frame(width: 30, height: 24).background(FC.originalAccent.opacity(0.18), in: Capsule())
                Image(systemName: "rectangle.split.3x1").frame(width: 30, height: 24)
                Image(systemName: "command").frame(width: 30, height: 24)
                Image(systemName: "gearshape").frame(width: 30, height: 24)
            }
            .font(.system(size: 12.5)).foregroundStyle(FC.textSecondary)
            .padding(3).chromeCapsule()
            .position(x: AppLayout.size.width - 88, y: AppLayout.bar / 2)
        }
        .frame(width: AppLayout.size.width, height: AppLayout.bar, alignment: .topLeading)
    }
}

private struct GroupBar: View {
    var body: some View {
        HStack(spacing: 6) {
            chip("All", count: 6, selected: true, project: nil)
            ForEach(Fleet.projects, id: \.self) { p in
                chip(p, count: Fleet.sessions.filter { $0.project == p }.count, selected: false, project: p)
            }
            Spacer()
            HStack(spacing: 4) {
                Image(systemName: "square.grid.3x2")
                Text("3×2")
            }
            .font(.system(size: 10.5, weight: .semibold)).foregroundStyle(FC.textSecondary)
            Image(systemName: "eye").font(.system(size: 11)).foregroundStyle(FC.textSecondary).padding(.leading, 10)
        }
        .padding(.leading, AppLayout.sidebar + 12).padding(.trailing, 18)
        .frame(width: AppLayout.size.width, height: AppLayout.groupBar)
        .offset(y: AppLayout.bar - 2)
    }

    private func chip(_ name: String, count: Int, selected: Bool, project: String?) -> some View {
        HStack(spacing: 5) {
            if let project {
                RoundedRectangle(cornerRadius: 3).fill(projectTint[project, default: .gray].opacity(0.3)).frame(width: 12, height: 12)
                    .overlay(Text(project.prefix(1).uppercased()).font(.system(size: 7, weight: .bold)).foregroundStyle(projectTint[project, default: .gray]))
            }
            Text(name).font(.system(size: 11, weight: selected ? .semibold : .regular)).foregroundStyle(FC.textPrimary)
            Text("\(count)").font(.system(size: 10)).foregroundStyle(FC.textTertiary)
        }
        .padding(.horizontal, 9).frame(height: 24)
        .background(selected ? FC.originalAccent.opacity(0.16) : Color.white.opacity(0.04), in: Capsule())
        .overlay(Capsule().strokeBorder(selected ? FC.originalAccent.opacity(0.8) : Color.white.opacity(0.06), lineWidth: 1))
    }
}

extension View {
    /// `flotillaChromeCapsule` in glass mode: a light glass capsule with a specular rim.
    func chromeCapsule() -> some View {
        background(Capsule().fill(Color.white.opacity(0.07)))
            .overlay(Capsule().strokeBorder(LinearGradient(colors: [.white.opacity(0.25), .white.opacity(0.05)], startPoint: .top, endPoint: .bottom), lineWidth: 0.75))
    }
}

// MARK: - Tile

/// One mission-control tile: the 28pt tile bar over the terminal, on terminal-tint glass.
/// The border is reserved for "needs you"; selection is an inset accent ring.
struct SessionTile: View {
    let session: Session
    let state: TileState
    var rows = 17
    var fontSize: CGFloat = 10.5

    var body: some View {
        let needsYou = state.status.needsYou
        VStack(spacing: 0) {
            TileBar(session: session, status: state.status, diff: state.diff)
            TerminalText(script: session.script, chars: state.chars, rows: state.permission > 0 ? 7 : rows, size: fontSize)
                .padding(.horizontal, 10).padding(.top, 6)
                .overlay(alignment: .bottom) {
                    if state.permission > 0 {
                        PermissionPrompt(command: state.ask.command, reason: state.ask.reason, pressed: state.pressed)
                            .padding(8)
                            .opacity(state.permission)
                            .offset(y: 16 * (1 - state.permission))
                    }
                }
        }
        .glassPanel(cornerRadius: 8, tint: FlotillaGlassTint.terminal, rim: 0.6)
        .clipShape(RoundedRectangle(cornerRadius: 8, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 8, style: .continuous)
            .strokeBorder(needsYou ? FC.statusWaitingForInput.opacity(0.8) : FC.separator.opacity(0.75), lineWidth: needsYou ? 1.5 : 1))
        .overlay {
            if state.selected > 0 {
                RoundedRectangle(cornerRadius: 5, style: .continuous).strokeBorder(FC.originalAccent.opacity(state.selected), lineWidth: 1.5).padding(3)
            }
        }
    }
}

/// The session bar in its `.tile` variant: status, `project / name`, churn, branch, worktree, actions.
struct TileBar: View {
    let session: Session
    let status: Status
    var diff: (Int, Int)? = nil

    var body: some View {
        HStack(spacing: 6) {
            StatusDot(status: status, size: 7)
            HStack(spacing: 4) {
                Text(session.project).foregroundStyle(FC.textTertiary)
                Text("/").foregroundStyle(FC.textTertiary.opacity(0.6))
                Text(session.title).foregroundStyle(FC.textPrimary)
            }
            .font(.system(size: 11.5, weight: .medium))
            if let diff {
                (Text("+\(diff.0)").foregroundStyle(FC.diffAdded) + Text(" −\(diff.1)").foregroundStyle(FC.diffRemoved))
                    .font(.system(size: 10, weight: .semibold, design: .monospaced))
            }
            Group {
                Image(systemName: "arrow.triangle.branch").font(.system(size: 9))
                Text(session.worktree).font(.system(size: 10, design: .monospaced))
                Image(systemName: "folder").font(.system(size: 9)).padding(.leading, 3)
                Text(session.worktree).font(.system(size: 10, design: .monospaced))
            }
            .foregroundStyle(FC.textSecondary)
            Spacer(minLength: 4)
            HStack(spacing: 8) {
                Image(systemName: "arrow.up.left.and.arrow.down.right").font(.system(size: 9))
                Image(systemName: "minus.circle").font(.system(size: 10))
            }
            .foregroundStyle(FC.textSecondary)
        }
        .lineLimit(1)
        .padding(.leading, 8).padding(.trailing, 6)
        .frame(height: 28)
    }
}
