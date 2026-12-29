import SwiftUI
import DesignSystem
import TranscriptKit
import SessionKit

/// Pieces shared by the sharing sheets and the viewer, in the shape of
/// `DeleteSessionSheet`: an icon tile header, uppercase section labels,
/// grouped cards, and a divider above the buttons.

/// Icon tile, title, and an optional subject and explanation.
struct SharingSheetHeader: View {
    let symbol: String
    var tint: Color = FlotillaColors.accent
    let title: String
    var subject: String?
    var detail: String?

    var body: some View {
        HStack(alignment: .top, spacing: FlotillaSpacing.large) {
            SharingIconTile(symbol: symbol, tint: tint)
            VStack(alignment: .leading, spacing: FlotillaSpacing.xSmall) {
                Text(title)
                    .font(FlotillaTypography.title)
                    .foregroundStyle(FlotillaColors.textPrimary)
                if let subject {
                    Text(subject)
                        .font(.system(size: 14, weight: .medium))
                        .foregroundStyle(FlotillaColors.textPrimary)
                        .lineLimit(2)
                }
                if let detail {
                    Text(detail)
                        .font(FlotillaTypography.callout)
                        .foregroundStyle(FlotillaColors.textSecondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
            Spacer(minLength: 0)
        }
    }
}

struct SharingIconTile: View {
    let symbol: String
    var tint: Color = FlotillaColors.accent
    var size: CGFloat = 44

    var body: some View {
        Image(systemName: symbol)
            .font(.system(size: size * 0.43, weight: .medium))
            .foregroundStyle(tint)
            .frame(width: size, height: size)
            .background(tint.opacity(0.14), in: RoundedRectangle(cornerRadius: FlotillaRadius.card, style: .continuous))
            .accessibilityHidden(true)
    }
}

/// `WHAT'S INCLUDED` style label above a card.
struct SharingSectionLabel: View {
    let title: String

    init(_ title: String) { self.title = title }

    var body: some View {
        Text(title.uppercased())
            .font(FlotillaTypography.caption3.weight(.semibold))
            .kerning(FlotillaTypography.Tracking.loose2)
            .foregroundStyle(FlotillaColors.textTertiary)
    }
}

/// A rounded group of rows separated by hairlines.
struct SharingCard<Content: View>: View {
    @ViewBuilder let content: Content

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            content
        }
        .background(FlotillaColors.surfaceElevated.opacity(0.55), in: RoundedRectangle(cornerRadius: FlotillaRadius.card, style: .continuous))
        .overlay {
            RoundedRectangle(cornerRadius: FlotillaRadius.card, style: .continuous)
                .strokeBorder(FlotillaColors.separator, lineWidth: FlotillaBorderWidth.hairline)
        }
    }
}

/// One line in a `SharingCard`: icon, label, value, and trailing accessory.
struct SharingFactRow<Icon: View, Value: View, Accessory: View>: View {
    let label: String
    @ViewBuilder let icon: Icon
    @ViewBuilder let value: Value
    @ViewBuilder let accessory: Accessory

    init(
        _ label: String,
        @ViewBuilder icon: () -> Icon,
        @ViewBuilder value: () -> Value,
        @ViewBuilder accessory: () -> Accessory = { EmptyView() }
    ) {
        self.label = label
        self.icon = icon()
        self.value = value()
        self.accessory = accessory()
    }

    var body: some View {
        HStack(spacing: FlotillaSpacing.medium) {
            icon
                .frame(width: 18, height: 18)
                .foregroundStyle(FlotillaColors.textSecondary)
            Text(label)
                .font(FlotillaTypography.callout)
                .foregroundStyle(FlotillaColors.textSecondary)
                .frame(width: 92, alignment: .leading)
            value
                .font(FlotillaTypography.callout.weight(.medium))
                .foregroundStyle(FlotillaColors.textPrimary)
                .lineLimit(1)
            Spacer(minLength: FlotillaSpacing.small)
            accessory
        }
        .padding(.horizontal, FlotillaSpacing.medium)
        .frame(minHeight: 40)
    }
}

/// Small tinted capsule: `+1 uncommitted`, `yours`, `1 masked`.
struct SharingChip: View {
    let text: String
    var symbol: String?
    var tint: Color = FlotillaColors.textSecondary

    var body: some View {
        HStack(spacing: 3) {
            if let symbol {
                Image(systemName: symbol).font(.system(size: 9, weight: .semibold))
            }
            Text(text)
        }
        .font(FlotillaTypography.caption2.weight(.medium))
        .foregroundStyle(tint)
        .padding(.horizontal, 6)
        .padding(.vertical, 2)
        .background(tint.opacity(0.13), in: Capsule())
        .fixedSize()
    }
}

/// Branch with the uncommitted marker, as the home card shows it.
struct SharingCodeState: View {
    let branch: String
    var commit: String?
    /// `nil` when only "has changes" is known (a received manifest).
    var uncommittedFiles: Int?
    var hasUncommittedChanges: Bool
    /// Off where the row already shows a branch icon.
    var showsBranchIcon = true

    var body: some View {
        HStack(spacing: FlotillaSpacing.small) {
            Group {
                if showsBranchIcon {
                    GitBranchLabel(branch, size: 11)
                } else {
                    Text(BranchNaming.displayName(for: branch))
                }
            }
            .lineLimit(1)
            .truncationMode(.middle)
            .layoutPriority(1)
            if let commit {
                Text(commit.prefix(7))
                    .font(.system(size: 11, design: .monospaced))
                    .foregroundStyle(FlotillaColors.textTertiary)
                    .fixedSize()
            }
            if hasUncommittedChanges {
                SharingChip(text: uncommittedText, symbol: "pencil", tint: FlotillaColors.warning)
            }
        }
    }

    private var uncommittedText: String {
        guard let uncommittedFiles else { return "uncommitted changes" }
        return "+\(uncommittedFiles) uncommitted"
    }
}

/// A masked snippet with the `[REDACTED:rule]` placeholders picked out.
struct RedactedSnippet: View {
    let text: String

    var body: some View {
        Text(Self.attributed(text))
            .font(.system(size: 11.5, design: .monospaced))
            .foregroundStyle(FlotillaColors.textSecondary)
            .fixedSize(horizontal: false, vertical: true)
            .textSelection(.enabled)
    }

    static func attributed(_ text: String) -> AttributedString {
        var result = AttributedString()
        var rest = Substring(text)
        while let open = rest.range(of: "[REDACTED:"), let close = rest[open.upperBound...].firstIndex(of: "]") {
            result += AttributedString(String(rest[..<open.lowerBound]))
            var mask = AttributedString(" \(rest[open.upperBound..<close]) ")
            mask.foregroundColor = FlotillaColors.success
            mask.backgroundColor = FlotillaColors.successSurface
            mask.font = .system(size: 11, weight: .semibold, design: .monospaced)
            result += mask
            rest = rest[rest.index(after: close)...]
        }
        result += AttributedString(String(rest))
        return result
    }
}

/// Avatar circle with the login's first letter — no network fetch.
struct SharingAvatar: View {
    let login: String
    var size: CGFloat = 18

    var body: some View {
        Text(login.prefix(1).uppercased())
            .font(.system(size: size * 0.5, weight: .semibold))
            .foregroundStyle(FlotillaColors.accent)
            .frame(width: size, height: size)
            .background(FlotillaColors.accent.opacity(0.16), in: Circle())
            .accessibilityHidden(true)
    }
}

extension View {
    /// Primary action styling used across the sharing sheets.
    /// Sheets don't inherit the window's tint, so the accent is set here.
    func sharingPrimaryButton(tint: Color = FlotillaColors.accent) -> some View {
        buttonStyle(.borderedProminent).controlSize(.large).tint(tint)
    }

    func sharingSecondaryButton() -> some View {
        buttonStyle(.bordered).controlSize(.large)
    }
}
