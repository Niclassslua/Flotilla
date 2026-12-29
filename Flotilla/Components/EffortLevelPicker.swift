import SwiftUI
import SessionKit
import DesignSystem

/// A compact, self-labeled control for choosing reasoning effort.
///
/// The chip shows the current level as a rank meter plus its name; clicking it
/// opens a popover where each level states what it costs and what it buys, so
/// "what does X-High actually do?" is answered in the UI instead of a tooltip.
///
/// The levels offered are never assumed: they come from `AgentEffortCatalog`
/// for the *current agent and model*, since Claude Code and Codex accept
/// different sets (and different names for them), Codex narrows its set per
/// model, and OpenCode has no effort knob at all — in which case this renders
/// nothing. A level that the new agent/model doesn't accept is clamped to the
/// nearest one that it does.
struct EffortLevelPicker: View {
    let agent: AgentKind
    /// The resolved model slug; empty means "the agent's own default model",
    /// for which the agent-wide level set is offered.
    var model: String = ""
    /// `nil` is the agent's own default (`AgentKind.offersDefaultEffort`).
    @Binding var effort: AgentEffort?
    var accessibilityIdentifier: String? = nil
    /// Additional caller-side condition (e.g. "does this model have more
    /// than one effort variant") layered on top of `agent.supportsEffortSelection`.
    ///
    /// This is read, not used to unmount the view: callers must keep this
    /// view permanently mounted rather than wrapping it in `if isVisible`.
    /// Structurally removing a view while its `.popover` is open or mid
    /// transition races AppKit's window-ordering machinery and can crash
    /// (a ViewBridge `NSRemoteView` assertion has been observed here in the
    /// wild). Collapsing to zero size instead keeps the popover's anchor
    /// NSView alive so it can close itself cleanly first.
    var isVisible: Bool = true

    @State private var options: [RustAgentEffortOption]
    @State private var isPresented = false
    @State private var isHovering = false
    @State private var hovered: String?

    init(
        agent: AgentKind,
        model: String = "",
        effort: Binding<AgentEffort?>,
        accessibilityIdentifier: String? = nil,
        isVisible: Bool = true
    ) {
        self.agent = agent
        self.model = model
        _effort = effort
        self.accessibilityIdentifier = accessibilityIdentifier
        self.isVisible = isVisible
        // Seeded synchronously from the offline catalog so the first frame
        // already shows a plausible set; the CLI query below refines it.
        _options = State(initialValue: RustCoreEffortCatalog.options(
            for: agent,
            model: model,
            profiles: RustCoreModelCatalog.staticFallbackProfiles(for: agent)
        ))
    }

    private var selected: RustAgentEffortOption? {
        options.first { $0.level == effort }
    }

    private var selectedLabel: String {
        selected?.label ?? effort.map { RustCoreEffortCatalog.label(for: $0, agent: agent) } ?? "Default"
    }

    /// Gated on the agent's descriptor (not on `options`) so the control's
    /// presence never depends on the CLI query having finished — and so the
    /// task below always has a live view to attach to.
    private var isSupported: Bool {
        RustCoreAgents.descriptor(for: agent).supportsEffort && isVisible
    }

    var body: some View {
        // Always mounted — visibility is expressed with size/opacity, not by
        // adding/removing the view. See `isVisible`'s doc comment: unmounting
        // this view while its `.popover` is open races AppKit and can crash.
        chip
            .help("Reasoning effort: \(selectedLabel). \(selected?.summary ?? "")")
            .accessibilityElement(children: .contain)
            // The current level is folded into the label (rather than
            // relying solely on `.accessibilityValue`) because this
            // custom control's AX value isn't reliably surfaced to
            // assistive clients on macOS.
            .accessibilityLabel("Reasoning effort: \(selectedLabel)")
            .accessibilityValue(selectedLabel)
            .accessibilityHint("Choose how much reasoning the coding agent should use.")
            .accessibilityAdjustableAction(adjust)
            .accessibilityIdentifier(accessibilityIdentifier ?? "EffortLevelPicker")
            .opacity(isSupported ? 1 : 0)
            .allowsHitTesting(isSupported)
            .frame(width: isSupported ? nil : 0, height: isSupported ? nil : 0)
            .clipped()
            .accessibilityHidden(!isSupported)
            // Close the popover ourselves before we collapse to zero size,
            // rather than letting it get torn down mid-transition.
            .onChange(of: isSupported) { _, supported in
                if !supported { isPresented = false }
            }
            // Re-seed from the static table (the agent or model may have
            // changed since init), then refine with the live per-model
            // set. `.task(id:)` re-runs — cancelling any in-flight fetch —
            // whenever either half of the key changes.
            .task(id: CatalogKey(agent: agent, model: model)) {
                apply(RustCoreEffortCatalog.options(
                    for: agent,
                    model: model,
                    profiles: RustCoreModelCatalog.staticFallbackProfiles(for: agent)
                ))
                let profiles = await ModelCatalogCache.shared.profiles(for: agent)
                guard !Task.isCancelled else { return }
                apply(RustCoreEffortCatalog.options(for: agent, model: model, profiles: profiles))
            }
    }

    private func apply(_ newOptions: [RustAgentEffortOption]) {
        options = newOptions
        guard let effort else { return }
        let clamped = RustCoreEffortCatalog.clamp(effort, to: newOptions)
        if clamped != effort, clamped != nil || agent.offersDefaultEffort {
            self.effort = clamped
        }
    }

    /// Every choice in menu order, with the agent's own default first.
    private var choices: [AgentEffort?] {
        (agent.offersDefaultEffort ? [nil] : []) + options.map(\.level)
    }

    private var tint: Color { effort?.tint ?? FlotillaColors.textSecondary }

    private func adjust(_ direction: AccessibilityAdjustmentDirection) {
        guard let index = choices.firstIndex(of: effort) else { return }
        let next = direction == .increment ? index + 1 : index - 1
        guard choices.indices.contains(next) else { return }
        effort = choices[next]
    }

    private var chip: some View {
        Button {
            isPresented.toggle()
        } label: {
            HStack(spacing: 6) {
                meter(for: effort, height: 12, width: 2.5)

                Text(selectedLabel)
                    .font(.system(size: 11, weight: .semibold))
                    .foregroundStyle(tint)
                    .lineLimit(1)

                Image(systemName: "chevron.up.chevron.down")
                    .font(.system(size: 8, weight: .semibold))
                    .foregroundStyle(FlotillaColors.textTertiary)
            }
            .padding(.horizontal, 9)
            .padding(.vertical, 5)
            .background(tint.opacity(isHovering ? 0.14 : 0.08), in: Capsule())
            .overlay {
                Capsule().strokeBorder(tint.opacity(isHovering ? 0.7 : 0.35))
            }
        }
        .buttonStyle(.plain)
        .onHover { isHovering = $0 }
        .animation(.easeOut(duration: 0.12), value: isHovering)
        .animation(.snappy(duration: 0.18), value: effort)
        .popover(isPresented: $isPresented, arrowEdge: .bottom) {
            popoverContent
        }
    }

    private var popoverContent: some View {
        VStack(alignment: .leading, spacing: 2) {
            HStack(spacing: 6) {
                Text("Reasoning Effort")
                    .font(.system(size: 10, weight: .semibold))
                    .foregroundStyle(FlotillaColors.textTertiary)
                    .textCase(.uppercase)
                Spacer(minLength: 0)
                Text(modelScopeLabel)
                    .font(.system(size: 10))
                    .foregroundStyle(FlotillaColors.textTertiary)
                    .lineLimit(1)
                    .truncationMode(.middle)
            }
            .padding(.horizontal, 10)
            .padding(.top, 10)
            .padding(.bottom, 4)

            if agent.offersDefaultEffort {
                card(level: nil, label: "Default", summary: "Use the level from \(agent.displayName)'s own settings.")
            }
            ForEach(options) { option in
                card(
                    level: option.level,
                    label: option.label,
                    summary: option.summary,
                    isModelDefault: option.isModelDefault
                )
            }

            if let effort, let hint = RustCoreEffortCatalog.invocationHint(for: effort, agent: agent) {
                Divider()
                    .padding(.horizontal, 10)
                    .padding(.top, 6)
                Text(hint)
                    .font(.system(size: 10, design: .monospaced))
                    .foregroundStyle(FlotillaColors.textTertiary)
                    .lineLimit(1)
                    .truncationMode(.middle)
                    .padding(.horizontal, 10)
                    .padding(.top, 6)
            }
        }
        .padding(.bottom, 8)
        .frame(width: 300)
    }

    /// Names what the offered set is scoped to, since it differs per model.
    private var modelScopeLabel: String {
        let trimmed = model.trimmingCharacters(in: .whitespacesAndNewlines)
        return trimmed.isEmpty ? "\(agent.displayName) default model" : trimmed
    }

    private func card(
        level: AgentEffort?,
        label: String,
        summary: String,
        isModelDefault: Bool = false
    ) -> some View {
        let isSelected = level == effort
        let tint = level?.tint ?? FlotillaColors.textSecondary
        return Button {
            withAnimation(.snappy(duration: 0.18)) { effort = level }
            isPresented = false
        } label: {
            HStack(alignment: .top, spacing: 10) {
                meter(for: level, height: 16, width: 3)
                    .padding(.top, 1)

                VStack(alignment: .leading, spacing: 1) {
                    HStack(spacing: 6) {
                        Text(label)
                            .font(.system(size: 12, weight: .semibold))
                            .foregroundStyle(FlotillaColors.textPrimary)
                        if isModelDefault {
                            Text("Model default")
                                .font(.system(size: 9, weight: .medium))
                                .foregroundStyle(tint)
                                .padding(.horizontal, 5)
                                .padding(.vertical, 1)
                                .background(tint.opacity(0.14), in: Capsule())
                        }
                    }
                    Text(summary)
                        .font(.system(size: 11))
                        .foregroundStyle(FlotillaColors.textSecondary)
                        .fixedSize(horizontal: false, vertical: true)
                }

                Spacer(minLength: 0)

                Image(systemName: "checkmark")
                    .font(.system(size: 10, weight: .bold))
                    .foregroundStyle(tint)
                    .opacity(isSelected ? 1 : 0)
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 7)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background {
                RoundedRectangle(cornerRadius: FlotillaRadius.control, style: .continuous)
                    .fill(hovered == label ? tint.opacity(0.12) : .clear)
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .padding(.horizontal, 6)
        .onHover { inside in
            if inside { hovered = label } else if hovered == label { hovered = nil }
        }
        .accessibilityLabel("\(label). \(summary)")
        .accessibilityAddTraits(isSelected ? [.isButton, .isSelected] : .isButton)
    }

    /// Rank meter over the levels *this* model offers, so a six-level Codex
    /// model and a five-level Claude model both read as "how far up the range
    /// am I" rather than against some absolute scale.
    private func meter(for level: AgentEffort?, height: CGFloat, width: CGFloat) -> some View {
        let index = level.map { level in options.firstIndex { $0.level == level } ?? 0 } ?? -1
        return HStack(alignment: .bottom, spacing: 1.5) {
            ForEach(Array(options.enumerated()), id: \.element.id) { position, option in
                Capsule()
                    .fill(position <= index ? (level?.tint ?? .clear) : FlotillaColors.separatorStrong.opacity(0.5))
                    .frame(
                        width: width,
                        height: height * (0.4 + 0.6 * CGFloat(position + 1) / CGFloat(Swift.max(options.count, 1)))
                    )
            }
        }
        .frame(height: height, alignment: .bottom)
    }

    /// Identity for `.task(id:)` — refetch when either half changes.
    private struct CatalogKey: Equatable {
        let agent: AgentKind
        let model: String
    }
}



#Preview("Effort level picker") {
    VStack(alignment: .leading, spacing: 12) {
        StatefulEffortPreview(agent: .claudeCode, model: "opus")
        StatefulEffortPreview(agent: .codexCLI, model: "gpt-5.6-sol")
        StatefulEffortPreview(agent: .codexCLI, model: "gpt-5.4")
        StatefulEffortPreview(agent: .openCode, model: "")
    }
    .padding(24)
}

private struct StatefulEffortPreview: View {
    let agent: AgentKind
    let model: String
    @State private var effort: AgentEffort? = .medium

    var body: some View {
        HStack(spacing: 10) {
            Text("\(agent.displayName) · \(model.isEmpty ? "—" : model)")
                .font(.caption)
                .frame(width: 180, alignment: .leading)
            EffortLevelPicker(agent: agent, model: model, effort: $effort)
        }
    }
}
