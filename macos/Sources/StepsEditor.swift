// An advanced action's steps, as the Linux app's keyboard_steps.rs lists them: each with what it
// does, moved up or down, or removed, and buttons to add more. The steps are kept as their text,
// which Rust reads and writes.

import SwiftUI
import UniformTypeIdentifiers

/// A step, as Rust's `KeyStep` is written in JSON.
enum Step: Codable, Equatable {
    case press(String)
    case type(text: String, variables: Bool)
    case wait(UInt32)
    case open(String)
    case run(text: String, variables: Bool)
    case copy(String)
    case show(UInt32)

    private struct Key: CodingKey {
        var stringValue: String
        var intValue: Int? { nil }
        init(_ string: String) { stringValue = string }
        init?(stringValue: String) { self.stringValue = stringValue }
        init?(intValue: Int) { nil }
    }

    private struct Text: Codable {
        var text: String
        var variables: Bool
    }

    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: Key.self)
        guard let key = container.allKeys.first else {
            throw DecodingError.dataCorrupted(.init(codingPath: [], debugDescription: "No step"))
        }
        switch key.stringValue {
        case "Press": self = .press(try container.decode(String.self, forKey: key))
        case "Type":
            let text = try container.decode(Text.self, forKey: key)
            self = .type(text: text.text, variables: text.variables)
        case "Wait": self = .wait(try container.decode(UInt32.self, forKey: key))
        case "Open": self = .open(try container.decode(String.self, forKey: key))
        case "Run":
            let text = try container.decode(Text.self, forKey: key)
            self = .run(text: text.text, variables: text.variables)
        case "Copy": self = .copy(try container.decode(String.self, forKey: key))
        default: self = .show(try container.decode(UInt32.self, forKey: key))
        }
    }

    func encode(to encoder: Encoder) throws {
        var container = encoder.container(keyedBy: Key.self)
        switch self {
        case .press(let keys): try container.encode(keys, forKey: Key("Press"))
        case .type(let text, let variables): try container.encode(Text(text: text, variables: variables), forKey: Key("Type"))
        case .wait(let millis): try container.encode(millis, forKey: Key("Wait"))
        case .open(let app): try container.encode(app, forKey: Key("Open"))
        case .run(let text, let variables): try container.encode(Text(text: text, variables: variables), forKey: Key("Run"))
        case .copy(let kind): try container.encode(kind, forKey: Key("Copy"))
        case .show(let seconds): try container.encode(seconds, forKey: Key("Show"))
        }
    }

    /// The step's name, as the Linux app labels it.
    var kind: String {
        switch self {
        case .open: return "Open App"
        case .press: return "Shortcut"
        case .type: return "Type"
        case .wait: return "Pause"
        case .run: return "Command"
        case .copy: return "Copy"
        case .show: return "Result"
        }
    }

    var symbol: String {
        switch self {
        case .open: return "app"
        case .press: return "keyboard"
        case .type: return "character.cursor.ibeam"
        case .wait: return "hourglass"
        case .run: return "terminal"
        case .copy: return "doc.on.doc"
        case .show: return "text.bubble"
        }
    }
}

/// Steps read from their text, and written back to it.
enum Steps {
    static func read(_ text: String) -> [Step] {
        let result = text.withCString { answer(gestos_steps($0), as: [Step].self) }
        return (try? result.get()) ?? []
    }

    static func write(_ steps: [Step]) -> String {
        let encoder = JSONEncoder()
        guard let json = try? encoder.encode(steps), let text = String(data: json, encoding: .utf8) else { return "" }
        return (try? text.withCString { answer(gestos_steps_text($0), as: String.self) }.get()) ?? ""
    }
}

struct StepsEditor: View {
    @Binding var text: String
    @State private var recording: Int?
    /// The command step whose command is being written, -1 for a new one, which is only added once
    /// it has a command, as on Linux.
    @State private var editingCommand: Int?

    var body: some View {
        let steps = Steps.read(text)
        ForEach(Array(steps.enumerated()), id: \.offset) { index, step in
            if index > 0 {
                RowDivider()
            }
            HStack(spacing: 10) {
                Image(systemName: step.symbol).frame(width: 18).foregroundStyle(.secondary)
                Text(step.kind).frame(width: 70, alignment: .leading)
                value(of: step, at: index, in: steps)
                Spacer(minLength: 4)
                Button { move(steps, index, by: -1) } label: { Image(systemName: "chevron.up") }
                    .buttonStyle(.borderless).disabled(index == 0).help("Move up")
                Button { move(steps, index, by: 1) } label: { Image(systemName: "chevron.down") }
                    .buttonStyle(.borderless).disabled(index + 1 == steps.count).help("Move down")
                Button { change(steps) { $0.remove(at: index) } } label: { Image(systemName: "minus.circle") }
                    .buttonStyle(.borderless).help("Remove")
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 8)
            .frame(minHeight: 44)
        }
        if !steps.isEmpty {
            RowDivider()
        }
        HStack {
            Text(steps.isEmpty ? "No steps yet." : "")
                .foregroundStyle(.secondary)
            Spacer()
            Menu("Add a Step") {
                Button("Open an App…") { if let app = chooseApp() { change(steps) { $0.append(.open(app)) } } }
                // A new shortcut is recorded first, and added once it's set.
                Button("Press a Shortcut…") { recording = -1 }
                Button("Type a Text") { change(steps) { $0.append(.type(text: "", variables: false)) } }
                Button("Run a Command") { editingCommand = -1 }
                Button("Copy the Selection") { change(steps) { $0.append(.copy("Files")) } }
                Button("Add a Pause") { change(steps) { $0.append(.wait(200)) } }
                Button("Show the Result of the Command") { change(steps) { $0.append(.show(5)) } }
            }
            .fixedSize()
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
        .frame(minHeight: 44)
        .sheet(isPresented: Binding(get: { editingCommand != nil }, set: { if !$0 { editingCommand = nil } })) {
            let steps = Steps.read(text)
            let index = editingCommand ?? -1
            let current: (String, Bool) = {
                if steps.indices.contains(index), case .run(let command, let variables) = steps[index] { return (command, variables) }
                return ("", false)
            }()
            CommandSheet(command: current.0, variables: current.1) { command, variables in
                change(Steps.read(text)) { steps in
                    if steps.indices.contains(index) {
                        steps[index] = .run(text: command, variables: variables)
                    } else {
                        steps.append(.run(text: command, variables: variables))
                    }
                }
                editingCommand = nil
            } cancel: {
                editingCommand = nil
            }
        }
        .sheet(isPresented: Binding(get: { recording != nil }, set: { if !$0 { recording = nil } })) {
            ShortcutSheet(title: "", keys: "") { keys in
                if let index = recording {
                    change(Steps.read(text)) { steps in
                        if steps.indices.contains(index) { steps[index] = .press(keys) } else { steps.append(.press(keys)) }
                    }
                }
                recording = nil
            } cancel: {
                recording = nil
            }
        }
    }

    @ViewBuilder
    private func value(of step: Step, at index: Int, in steps: [Step]) -> some View {
        switch step {
        case .press(let keys):
            Button(keys.isEmpty ? "Record Shortcut" : shortcutLabel(keys)) { recording = index }
        // Several lines, for text like a signature, each line break typed as Return, with what
        // fills in variables under it, as on Linux.
        case .type(let typed, let variables):
            TypeStepEditor(
                text: Binding(get: { typed }, set: { new in change(Steps.read(text)) { $0[index] = .type(text: new, variables: variables) } }),
                variables: Binding(get: { variables }, set: { new in change(Steps.read(text)) { $0[index] = .type(text: typed, variables: new) } }))
        case .wait(let millis):
            Stepper("\(millis) ms", value: Binding(get: { Int(millis) }, set: { new in change(steps) { $0[index] = .wait(UInt32(max(0, min(60000, new)))) } }), in: 0...60000, step: 50)
        case .open(let app):
            HStack(spacing: 6) {
                AppIcon(bundleID: app, size: 16)
                Text(appName(app)).lineLimit(1)
                Button("Change…") { if let chosen = chooseApp() { change(steps) { $0[index] = .open(chosen) } } }
                    .buttonStyle(.borderless)
            }
        // Written in the command window, as on Linux, and shown here on one line.
        case .run(let command, _):
            HStack(spacing: 6) {
                Text(command.components(separatedBy: .newlines).first ?? "")
                    .font(.body.monospaced())
                    .lineLimit(1)
                    .truncationMode(.tail)
                Button("Edit Command…") { editingCommand = index }
                    .buttonStyle(.borderless)
            }
        // The selected files or text, for the command after it.
        case .copy(let kind):
            Picker("Copy", selection: Binding(get: { kind }, set: { new in change(steps) { $0[index] = .copy(new) } })) {
                Text("Selected Files").tag("Files")
                Text("Selected Text").tag("Text")
            }
            .pickerStyle(.segmented)
            .labelsHidden()
            .fixedSize()
        case .show(let seconds):
            Stepper("\(seconds) s", value: Binding(get: { Int(seconds) }, set: { new in change(steps) { $0[index] = .show(UInt32(max(1, min(60, new)))) } }), in: 1...60)
        }
    }

    private func change(_ steps: [Step], _ edit: (inout [Step]) -> Void) {
        var steps = steps
        edit(&steps)
        text = Steps.write(steps)
    }

    private func move(_ steps: [Step], _ index: Int, by offset: Int) {
        change(steps) { $0.swapAt(index, index + offset) }
    }
}

/// An app chosen from the Applications folder, by its bundle ID.
func chooseApp() -> String? {
    let panel = NSOpenPanel()
    panel.allowedContentTypes = [.application]
    panel.directoryURL = URL(fileURLWithPath: "/Applications")
    panel.prompt = "Choose"
    guard panel.runModal() == .OK, let url = panel.url else { return nil }
    return Bundle(url: url)?.bundleIdentifier
}

/// A "Type a Text" step: a box for several lines, and the variables it can use.
struct TypeStepEditor: View {
    @Binding var text: String
    @Binding var variables: Bool
    @StateObject private var inserter = VariableInserter()

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            ScriptTextView(text: $text, inserter: inserter)
                .frame(height: 72)
            VariablesControls(variables: $variables, target: .typing, inserter: inserter)
        }
    }
}
