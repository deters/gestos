// Giving a command or text to type the variables, such as what's copied, and a menu of them, which
// puts the one picked where the cursor is, as the Linux app's variables_menu.rs.

import SwiftUI

/// What the variables go into: a command, which a shell reads, or text to type, which takes them
/// as they're written.
enum VariablesFor {
    case command, typing
}

/// The variables offered, as Rust has them from the Linux app: what each holds, and how it's
/// written.
func offeredVariables(_ target: VariablesFor) -> [(String, String)] {
    let pairs = (try? answer(gestos_offered_variables(target == .typing), as: [[String]].self).get()) ?? []
    return pairs.compactMap { $0.count == 2 ? ($0[0], $0[1]) : nil }
}

/// How a variable is written where it goes, so it stays quoted: as it is, unless it goes inside
/// quotes already open before it, where its own quotes would end them instead.
func quotedFor(_ written: String, before: String) -> String {
    let bare = written.trimmingCharacters(in: CharacterSet(charactersIn: "\""))
    var (double, single, escaped) = (false, false, false)
    for c in before {
        if escaped { escaped = false; continue }
        switch c {
        case "\\" where !single: escaped = true
        case "\"" where !single: double.toggle()
        case "'" where !double: single.toggle()
        default: break
        }
    }
    if double { return bare }
    // Single quotes keep it from being read at all, so they're closed around it.
    if single { return "'\(written)'" }
    return written
}

/// Puts a variable where the cursor of a text view is: for a command, quoted and apart from the
/// words around it; for text to type, as it's written.
final class VariableInserter: ObservableObject {
    weak var textView: NSTextView?

    func insert(_ written: String, into target: VariablesFor) {
        guard let view = textView else { return }
        let text = view.string as NSString
        let cursor = view.selectedRange().location
        var inserted = written
        if target == .command {
            // Quotes are open or closed by the line the cursor is on, as a script's lines are each
            // read so.
            let lineStart = text.lineRange(for: NSRange(location: cursor, length: 0)).location
            let beforeCursor = text.substring(with: NSRange(location: lineStart, length: cursor - lineStart))
            let placed = quotedFor(written, before: beforeCursor)
            // Inside quotes, it's part of their text, which may need no spaces.
            let quoted = placed != written
            inserted = placed
            if !quoted, let before = beforeCursor.last, !before.isWhitespace {
                inserted = " " + inserted
            }
            if !quoted, cursor < text.length, let after = text.substring(with: NSRange(location: cursor, length: 1)).first, !after.isWhitespace {
                inserted += " "
            }
        }
        view.window?.makeFirstResponder(view)
        view.insertText(inserted, replacementRange: view.selectedRange())
    }
}

/// A box for several lines of text, which tells a `VariableInserter` where its cursor is.
struct ScriptTextView: NSViewRepresentable {
    @Binding var text: String
    var monospaced = false
    let inserter: VariableInserter

    func makeNSView(context: Context) -> NSScrollView {
        let scroll = NSTextView.scrollableTextView()
        scroll.borderType = .bezelBorder
        if let view = scroll.documentView as? NSTextView {
            view.delegate = context.coordinator
            view.isRichText = false
            view.allowsUndo = true
            view.isAutomaticQuoteSubstitutionEnabled = false
            view.isAutomaticDashSubstitutionEnabled = false
            view.isAutomaticTextReplacementEnabled = false
            view.font = monospaced ? .monospacedSystemFont(ofSize: NSFont.systemFontSize, weight: .regular) : .systemFont(ofSize: NSFont.systemFontSize)
            view.textContainerInset = NSSize(width: 4, height: 5)
            view.string = text
            inserter.textView = view
        }
        return scroll
    }

    func updateNSView(_ scroll: NSScrollView, context: Context) {
        guard let view = scroll.documentView as? NSTextView else { return }
        if view.string != text { view.string = text }
        inserter.textView = view
    }

    func makeCoordinator() -> Coordinator { Coordinator(text: $text) }

    final class Coordinator: NSObject, NSTextViewDelegate {
        let text: Binding<String>
        init(text: Binding<String>) { self.text = text }
        func textDidChange(_ notification: Notification) {
            if let view = notification.object as? NSTextView { text.wrappedValue = view.string }
        }
    }
}

/// What goes by a command, or text to type: a check box that gives it the variables, which it
/// doesn't get otherwise, and a menu of them, which checks it when one is picked.
struct VariablesControls: View {
    @Binding var variables: Bool
    let target: VariablesFor
    let inserter: VariableInserter

    var body: some View {
        HStack(spacing: 8) {
            Toggle("Use Variables", isOn: $variables)
            Menu {
                ForEach(offeredVariables(target), id: \.1) { name, written in
                    Button("\(name)   \(written)") {
                        variables = true
                        inserter.insert(written, into: target)
                    }
                }
            } label: {
                Image(systemName: "curlybraces")
            }
            .menuStyle(.borderlessButton)
            .fixedSize()
            .help("Insert a Variable")
            .accessibilityLabel("Insert a Variable")
        }
    }
}
