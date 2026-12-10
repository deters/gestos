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
    case appleScript(String)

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
        case "AppleScript": self = .appleScript(try container.decode(String.self, forKey: key))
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
        case .appleScript(let script): try container.encode(script, forKey: Key("AppleScript"))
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
        case .appleScript: return "AppleScript"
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
        case .appleScript: return "applescript"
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

    /// The AppleScript step being written, -1 for a new one, which is only added once it has one.
    @State private var editingScript: Int?
    /// The step whose app is being picked, -1 for a new one, which is only added once one is.
    @State private var pickingApp: Int?

    var body: some View {
        let steps = Steps.read(text)
        // "Steps", and a button for each kind of step, as on Linux: a "+" and a word, so it's
        // clear they add a step, and which. Those that open a window say so with "…" in their
        // help. An app comes first, so that the steps after it go to it. The buttons and the steps
        // are in one stack, which the sheets hang on: on the list of steps, they'd hang on each
        // step, and with none there'd be none to open.
        VStack(spacing: 0) {
            VStack(alignment: .leading, spacing: 6) {
                Text("Steps")
                WrappingRow(spacing: 10) {
                addButton("App", help: "Open an App…") { pickingApp = -1 }
                // A new shortcut is recorded first, and added once it's set.
                addButton("Shortcut", help: "Press a Shortcut…") { recording = -1 }
                addButton("Type", help: "Type a Text") { change(steps) { $0.append(.type(text: "", variables: false)) } }
                addButton("Command", help: "Run a Command") { editingCommand = -1 }
                addButton("Copy", help: "Copy the Selection") { change(steps) { $0.append(.copy("Files")) } }
                addButton("Pause", help: "Add a Pause") { change(steps) { $0.append(.wait(200)) } }
                addButton("Result", help: "Show the Result of the Command") { change(steps) { $0.append(.show(5)) } }
                // Only on macOS, where AppleScript is, so last.
                addButton("AppleScript", help: "Run an AppleScript") { editingScript = -1 }
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, 12)
            .padding(.vertical, 8)
            .frame(minHeight: 44)
            ForEach(Array(steps.enumerated()), id: \.offset) { index, step in
                RowDivider()
                HStack(spacing: 10) {
                    Image(systemName: step.symbol).frame(width: 18).foregroundStyle(.secondary)
                    Text(step.kind).foregroundStyle(.secondary).frame(width: 70, alignment: .leading)
                    value(of: step, at: index, in: steps)
                    Spacer(minLength: 4)
                    Button { move(steps, index, by: -1) } label: { Image(systemName: "chevron.up") }
                        .buttonStyle(.borderless).disabled(index == 0).help("Move up")
                    Button { move(steps, index, by: 1) } label: { Image(systemName: "chevron.down") }
                        .buttonStyle(.borderless).disabled(index + 1 == steps.count).help("Move down")
                    Button { change(steps) { $0.remove(at: index) } } label: { Image(systemName: "trash") }
                        .buttonStyle(.borderless).help("Remove")
                }
                .padding(.horizontal, 12)
                .padding(.vertical, 8)
                .frame(minHeight: 44)
            }
        }
        .sheet(isPresented: Binding(get: { editingScript != nil }, set: { if !$0 { editingScript = nil } })) {
            let steps = Steps.read(text)
            let index = editingScript ?? -1
            let current: String = {
                if steps.indices.contains(index), case .appleScript(let script) = steps[index] { return script }
                return ""
            }()
            AppleScriptSheet(script: current) { script in
                change(Steps.read(text)) { steps in
                    if steps.indices.contains(index) { steps[index] = .appleScript(script) } else { steps.append(.appleScript(script)) }
                }
                editingScript = nil
            } cancel: {
                editingScript = nil
            }
        }
        .sheet(isPresented: Binding(get: { pickingApp != nil }, set: { if !$0 { pickingApp = nil } })) {
            AppPickerSheet { app in
                if let index = pickingApp {
                    change(Steps.read(text)) { steps in
                        if steps.indices.contains(index) { steps[index] = .open(app) } else { steps.append(.open(app)) }
                    }
                }
                pickingApp = nil
            } cancel: {
                pickingApp = nil
            }
        }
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
            // Clearing a step's keys removes it, as a step without keys does nothing, as on Linux.
            ShortcutSheet(title: "this step", keys: recordedKeys) { keys in
                if let index = recording {
                    change(Steps.read(text)) { steps in
                        switch (steps.indices.contains(index), keys.isEmpty) {
                        case (true, true): steps.remove(at: index)
                        case (true, false): steps[index] = .press(keys)
                        case (false, false): steps.append(.press(keys))
                        case (false, true): break
                        }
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
            HStack(spacing: 6) {
                Keycaps(keys: keys)
                Button { recording = index } label: { Image(systemName: "record.circle") }
                    .buttonStyle(.borderless)
                    .help("Record keys")
            }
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
        // Written in a window of its own, as a command is, and shown here on one line.
        case .appleScript(let script):
            HStack(spacing: 6) {
                Text(script.components(separatedBy: .newlines).first ?? "")
                    .font(.body.monospaced())
                    .lineLimit(1)
                    .truncationMode(.tail)
                Button("Edit Script…") { editingScript = index }
                    .buttonStyle(.borderless)
            }
        case .show(let seconds):
            Stepper("\(seconds) s", value: Binding(get: { Int(seconds) }, set: { new in change(steps) { $0[index] = .show(UInt32(max(1, min(60, new)))) } }), in: 1...60)
        }
    }

    /// The keys of the step being recorded again, for the recorder to start from.
    private var recordedKeys: String {
        let steps = Steps.read(text)
        if let index = recording, steps.indices.contains(index), case .press(let keys) = steps[index] { return keys }
        return ""
    }

    private func addButton(_ word: String, help: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Label(word, systemImage: "plus")
        }
        .buttonStyle(.borderless)
        .help(help)
        .accessibilityLabel(help)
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

/// A folder chosen for a gesture to open, by its path.
func chooseFolder() -> String? {
    let panel = NSOpenPanel()
    panel.canChooseDirectories = true
    panel.canChooseFiles = false
    panel.allowsMultipleSelection = false
    panel.message = "Choose the folder the gesture opens."
    panel.prompt = "Choose"
    guard panel.runModal() == .OK, let url = panel.url else { return nil }
    return url.path
}

/// Views in a row, going on to the next line when there's no more room, as the buttons that add a
/// step do in the narrow column.
struct WrappingRow: Layout {
    var spacing: CGFloat = 8

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let rows = arrange(subviews, width: proposal.width ?? .infinity)
        var width: CGFloat = 0
        var height: CGFloat = 0
        for (i, row) in rows.enumerated() {
            var rowWidth: CGFloat = 0
            var rowHeight: CGFloat = 0
            for size in row {
                rowWidth += size.width
                rowHeight = max(rowHeight, size.height)
            }
            rowWidth += spacing * CGFloat(max(row.count - 1, 0))
            width = max(width, rowWidth)
            height += rowHeight + (i > 0 ? spacing / 2 : 0)
        }
        return CGSize(width: width, height: height)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        var y = bounds.minY
        var index = 0
        for row in arrange(subviews, width: bounds.width) {
            var x = bounds.minX
            let height = row.map(\.height).max() ?? 0
            for size in row {
                subviews[index].place(at: CGPoint(x: x, y: y), proposal: ProposedViewSize(size))
                x += size.width + spacing
                index += 1
            }
            y += height + spacing / 2
        }
    }

    private func arrange(_ subviews: Subviews, width: CGFloat) -> [[CGSize]] {
        var rows: [[CGSize]] = [[]]
        var used: CGFloat = 0
        for subview in subviews {
            let size = subview.sizeThatFits(.unspecified)
            if !rows[rows.count - 1].isEmpty && used + spacing + size.width > width {
                rows.append([])
                used = 0
            }
            used += (rows[rows.count - 1].isEmpty ? 0 : spacing) + size.width
            rows[rows.count - 1].append(size)
        }
        return rows
    }
}

/// "Edit AppleScript": the script an AppleScript step runs. Its result goes to the steps after it,
/// as what a command prints does.
struct AppleScriptSheet: View {
    @State var script: String
    let set: (String) -> Void
    let cancel: () -> Void
    @StateObject private var inserter = VariableInserter()
    @StateObject private var scriptEditor = ScriptEditorFile()

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Edit AppleScript").font(.headline).frame(maxWidth: .infinity)
            ScriptTextView(text: $script, monospaced: true, inserter: inserter)
                .frame(minHeight: 140)
                .overlay(alignment: .topLeading) {
                    if script.isEmpty {
                        Text("e.g. tell application \"Music\" to play").foregroundStyle(.tertiary).font(.body.monospaced())
                            .padding(.horizontal, 9).padding(.vertical, 7).allowsHitTesting(false)
                    }
                }
                .accessibilityLabel("AppleScript")
            HStack {
                // Script Editor colors the script, checks it and runs it. What's saved there comes
                // back here.
                Button("Open in Script Editor") { scriptEditor.open(script) }
                    .help("Edit the script in Script Editor. Saving it there changes it here.")
                Spacer()
                Button("Cancel", role: .cancel, action: cancel)
                    .keyboardShortcut(.cancelAction)
                Button("Set") { set(script) }
                    .keyboardShortcut(.defaultAction)
                    .disabled(script.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            }
        }
        .padding(20)
        .frame(width: 520)
        .onReceive(scriptEditor.$saved) { saved in
            if let saved { script = saved }
        }
        .onDisappear { scriptEditor.close() }
    }
}

/// An AppleScript step's script in a file of its own, open in Script Editor, read back each time
/// it's saved there. The file is in a folder of its own, which is what's watched: Script Editor
/// saves by putting a new file in place of the old one. Both go once the script is set.
final class ScriptEditorFile: ObservableObject {
    /// The script as Script Editor saved it last.
    @Published private(set) var saved: String?
    private var folder: URL?
    private var watcher: DispatchSourceFileSystemObject?

    private var file: URL? {
        folder?.appendingPathComponent("Gestos AppleScript.applescript")
    }

    func open(_ script: String) {
        close()
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("Gestos-\(UUID().uuidString)", isDirectory: true)
        guard (try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)) != nil else { return }
        self.folder = folder
        guard let file, (try? script.write(to: file, atomically: true, encoding: .utf8)) != nil else { return }
        watch(folder)
        let editor = NSWorkspace.shared.urlForApplication(withBundleIdentifier: "com.apple.ScriptEditor2")
            ?? URL(fileURLWithPath: "/System/Applications/Utilities/Script Editor.app")
        NSWorkspace.shared.open([file], withApplicationAt: editor, configuration: NSWorkspace.OpenConfiguration())
    }

    private func watch(_ folder: URL) {
        let descriptor = Darwin.open(folder.path, O_EVTONLY)
        guard descriptor >= 0 else { return }
        let watcher = DispatchSource.makeFileSystemObjectSource(fileDescriptor: descriptor, eventMask: [.write, .rename], queue: .main)
        watcher.setEventHandler { [weak self] in self?.read() }
        watcher.setCancelHandler { Darwin.close(descriptor) }
        watcher.resume()
        self.watcher = watcher
    }

    /// Reads what Script Editor saved, in whichever encoding it wrote, UTF-16 as it is, without the
    /// mark that says so at the start, and with returns, as the old Mac broke lines, made the
    /// usual line breaks.
    private func read() {
        guard let file else { return }
        var encoding = String.Encoding.utf8
        guard let text = try? String(contentsOf: file, usedEncoding: &encoding) else { return }
        let marked = text.hasPrefix("\u{FEFF}") ? String(text.dropFirst()) : text
        let script = marked.replacingOccurrences(of: "\r\n", with: "\n").replacingOccurrences(of: "\r", with: "\n")
        if script != saved {
            saved = script
        }
    }

    func close() {
        watcher?.cancel()
        watcher = nil
        if let folder {
            try? FileManager.default.removeItem(at: folder)
        }
        folder = nil
    }

    deinit {
        close()
    }
}

/// Keys as keycaps, like ⌘ L, or a dimmed "None" before any are recorded, as on Linux.
struct Keycaps: View {
    let keys: String

    var body: some View {
        let parts = keys.split(separator: "+").map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
        HStack(spacing: 4) {
            if parts.isEmpty {
                Text("None").foregroundStyle(.tertiary)
            }
            ForEach(Array(parts.enumerated()), id: \.offset) { _, part in
                Text(shortcutLabel(part))
                    .font(.callout)
                    .padding(.horizontal, 6)
                    .padding(.vertical, 2)
                    .background(Color(nsColor: .quaternaryLabelColor).opacity(0.4), in: RoundedRectangle(cornerRadius: 5))
                    .overlay(RoundedRectangle(cornerRadius: 5).strokeBorder(Color(nsColor: .separatorColor), lineWidth: 0.5))
            }
        }
    }
}

/// "Add App": the installed apps, with a search, as on Linux. Picking one closes it.
struct AppPickerSheet: View {
    let picked: (String) -> Void
    let cancel: () -> Void
    @State private var search = ""
    @State private var apps: [(String, String)] = []

    var body: some View {
        let shown = search.isEmpty ? apps : apps.filter { $0.1.localizedCaseInsensitiveContains(search) }
        VStack(spacing: 12) {
            HStack {
                Button("Cancel", action: cancel).keyboardShortcut(.cancelAction)
                Spacer()
                Text("Add App").font(.headline)
                Spacer()
                Button("Cancel") {}.hidden()
            }
            TextField("Search", text: $search)
                .textFieldStyle(.roundedBorder)
            ScrollView {
                Boxed {
                    ForEach(Array(shown.enumerated()), id: \.element.0) { index, app in
                        if index > 0 {
                            RowDivider()
                        }
                        Button { picked(app.0) } label: {
                            HStack(spacing: 12) {
                                AppIcon(bundleID: app.0, size: 32)
                                Text(app.1)
                                Spacer()
                            }
                            .padding(.horizontal, 12)
                            .padding(.vertical, 6)
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                    }
                }
            }
        }
        .padding(12)
        .frame(width: 360, height: 480)
        .onAppear { apps = InstalledApps.find() }
    }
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
