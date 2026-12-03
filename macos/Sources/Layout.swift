// The Linux app's layout, drawn with macOS's controls and colours: a column in the middle of the
// window, lists in rounded boxes under their headings, and rows with a title, a subtitle under it
// and controls at their end.

import SwiftUI

/// The column the Linux app keeps its content in, as its `adw::Clamp`: at most so wide, in the
/// middle, with room on each side. 500 wide with 24 around it, as the Gestures window and the
/// editor have it, or 600 with 12, as the Preferences have it.
struct Clamped<Content: View>: View {
    var width: CGFloat = 500
    var margin: CGFloat = 24
    @ViewBuilder let content: Content

    var body: some View {
        content
            .frame(maxWidth: width)
            .padding(.horizontal, margin)
            .frame(maxWidth: .infinity)
    }
}

/// A list's heading, over its box, as the Linux app's section headers.
struct Heading: View {
    let text: String

    init(_ text: String) {
        self.text = text
    }

    var body: some View {
        Text(text)
            .font(.headline)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.top, 8)
            .padding(.bottom, 4)
    }
}

/// Rows in a rounded box, as the Linux app's boxed lists, drawn as macOS draws its grouped lists.
/// The rows put `RowDivider` between them.
struct Boxed<Content: View>: View {
    @ViewBuilder let content: Content

    var body: some View {
        VStack(spacing: 0) {
            content
        }
        .background(Color(nsColor: .controlBackgroundColor), in: RoundedRectangle(cornerRadius: 10))
        .overlay(RoundedRectangle(cornerRadius: 10).strokeBorder(Color(nsColor: .separatorColor), lineWidth: 0.5))
    }
}

/// The line between two rows of a box.
struct RowDivider: View {
    var body: some View {
        Divider().padding(.horizontal, 12)
    }
}

/// A list of items in a box, under its heading, with a line between each.
struct BoxedList<Item, Row: View>: View {
    let heading: String?
    /// A heading of an app's own, like a menu's title: smaller and dimmer than Gestos's, as on
    /// Linux.
    var minor = false
    let items: [Item]
    @ViewBuilder let row: (Item) -> Row

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            if let heading {
                if minor {
                    Text(heading)
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(.secondary)
                        .padding(.bottom, 6)
                } else {
                    Heading(heading)
                }
            }
            Boxed {
                ForEach(Array(items.enumerated()), id: \.offset) { index, item in
                    if index > 0 {
                        RowDivider()
                    }
                    row(item)
                }
            }
        }
    }
}

/// A row with a title, a subtitle under it, and its controls at its end, as the Linux app's
/// `adw::ActionRow`.
struct SettingsRow<Controls: View>: View {
    let title: String
    var subtitle: String? = nil
    @ViewBuilder let controls: Controls

    var body: some View {
        HStack(spacing: 12) {
            VStack(alignment: .leading, spacing: 2) {
                Text(title)
                if let subtitle {
                    Text(subtitle)
                        .font(.callout)
                        .foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            controls
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
        .frame(minHeight: 50)
    }
}

/// A switch at the end of a row, as macOS's own settings show them.
struct RowSwitch: View {
    let label: String
    @Binding var isOn: Bool

    var body: some View {
        Toggle(label, isOn: $isOn)
            .toggleStyle(.switch)
            .controlSize(.mini)
            .labelsHidden()
    }
}

/// A warning in a tinted box, as the Linux app's warning boxes.
struct WarningBox<Content: View>: View {
    @ViewBuilder let content: Content

    var body: some View {
        HStack(alignment: .top, spacing: 8) {
            Image(systemName: "exclamationmark.triangle.fill")
                .foregroundStyle(.yellow)
            VStack(alignment: .leading, spacing: 8) {
                content
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .padding(8)
        .background(Color.yellow.opacity(0.12), in: RoundedRectangle(cornerRadius: 6))
        .overlay(RoundedRectangle(cornerRadius: 6).strokeBorder(Color.yellow.opacity(0.3)))
    }
}
