// An advanced action's steps, read as a recipe: numbered, each a short sentence whose value is
// clicked to change it, dragged to another place, or removed, and "Add Step…" at the end. The Linux
// app's keyboard_steps.rs has a button for each kind instead. The steps are kept as their text, which
// Rust reads and writes.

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
    case paste
    case show(UInt32)
    case appleScript(String)
    /// One of Gestos's own actions, as its text.
    case action(String)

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
        // The one without a value is only its name.
        if (try? decoder.singleValueContainer().decode(String.self)) == "Paste" {
            self = .paste
            return
        }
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
        case "Action": self = .action(try container.decode(String.self, forKey: key))
        default: self = .show(try container.decode(UInt32.self, forKey: key))
        }
    }

    func encode(to encoder: Encoder) throws {
        if case .paste = self {
            var single = encoder.singleValueContainer()
            try single.encode("Paste")
            return
        }
        var container = encoder.container(keyedBy: Key.self)
        switch self {
        case .press(let keys): try container.encode(keys, forKey: Key("Press"))
        case .type(let text, let variables): try container.encode(Text(text: text, variables: variables), forKey: Key("Type"))
        case .wait(let millis): try container.encode(millis, forKey: Key("Wait"))
        case .open(let app): try container.encode(app, forKey: Key("Open"))
        case .run(let text, let variables): try container.encode(Text(text: text, variables: variables), forKey: Key("Run"))
        case .copy(let kind): try container.encode(kind, forKey: Key("Copy"))
        case .paste: break
        case .show(let seconds): try container.encode(seconds, forKey: Key("Show"))
        case .appleScript(let script): try container.encode(script, forKey: Key("AppleScript"))
        case .action(let action): try container.encode(action, forKey: Key("Action"))
        }
    }

    /// What it does, before its value.
    var verb: String {
        switch self {
        case .open: return "Open"
        case .press: return "Press"
        case .type: return "Type"
        case .wait: return "Wait"
        case .run: return "Run"
        case .copy: return "Copy"
        case .paste: return "Paste"
        case .show: return "Show the result for"
        case .appleScript: return "Run AppleScript"
        case .action: return "Do"
        }
    }

    /// Whether it gives a result, for "Show the Command's Result" to show.
    var hasResult: Bool {
        switch self {
        case .run, .appleScript: return true
        default: return false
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
    /// Whether it starts by saying what the steps are, which a heading over it may say instead.
    var intro = true
    @State private var recording: Int?
    /// The command step whose command is being written, -1 for a new one, which is only added once
    /// it has a command, as on Linux.
    @State private var editingCommand: Int?

    /// The AppleScript step being written, -1 for a new one, which is only added once it has one.
    @State private var editingScript: Int?
    /// The step whose app is being picked, -1 for a new one, which is only added once one is.
    @State private var pickingApp: Int?
    /// The step whose Gestos action is being chosen, -1 for a new one.
    @State private var choosingAction: Int?
    /// Gestos's actions a step can do, by category.
    @State private var actions: [WheelActionGroup] = []
    /// The step under the pointer, which shows how to move and remove it.
    @State private var hovered: Int?
    /// The step being dragged, where it is now.
    @State private var dragged: Int?
    /// Where each step is, for the one dragged to change places with.
    @State private var frames: [Int: CGRect] = [:]

    var body: some View {
        let steps = Steps.read(text)
        // The sheets hang on this stack: on the list of steps, they'd hang on each step, and with
        // none there'd be none to open.
        VStack(alignment: .leading, spacing: 8) {
            if intro {
                Text("When you draw the gesture, Gestos does this in order:")
                    .foregroundStyle(.secondary)
            }
            Boxed {
                ForEach(Array(steps.enumerated()), id: \.offset) { index, step in
                    row(step, at: index, in: steps)
                    RowDivider()
                }
                addMenu(steps)
            }
            .coordinateSpace(name: Self.list)
            .onPreferenceChange(StepFrames.self) { frames = $0 }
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
        .onAppear {
            if case .success(let found) = answer(gestos_step_actions(), as: [WheelActionGroup].self) { actions = found }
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

    private static let list = "steps"

    private func row(_ step: Step, at index: Int, in steps: [Step]) -> some View {
        let active = dragged.map { $0 == index } ?? (hovered == index)
        return HStack(spacing: 10) {
            Text("\(index + 1)")
                .monospacedDigit()
                .foregroundStyle(.secondary)
                .frame(minWidth: 16, alignment: .trailing)
            Text(step.verb).fixedSize()
            value(of: step, at: index, in: steps)
            Spacer(minLength: 4)
            Group {
                Button { remove(index) } label: { Image(systemName: "trash") }
                    .buttonStyle(.borderless)
                    .help("Remove")
                Image(systemName: "line.3.horizontal")
                    .foregroundStyle(.secondary)
                    .frame(width: 20, height: 24)
                    .contentShape(Rectangle())
                    .gesture(DragGesture(minimumDistance: 2, coordinateSpace: .named(Self.list))
                        .onChanged { drag(from: index, to: $0.location.y) }
                        .onEnded { _ in dragged = nil })
                    .help("Drag to reorder")
            }
            .opacity(active ? 1 : 0)
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
        .frame(minHeight: 44)
        .background(dragged == index ? Color.accentColor.opacity(0.12) : .clear)
        .background(GeometryReader { geometry in
            Color.clear.preference(key: StepFrames.self, value: [index: geometry.frame(in: .named(Self.list))])
        })
        .contentShape(Rectangle())
        .onHover { inside in
            if inside { hovered = index } else if hovered == index { hovered = nil }
        }
        // The same without the pointer over it: from the keyboard, VoiceOver or a right click.
        .contextMenu { moves(index, of: steps.count) }
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Step \(index + 1)")
        .accessibilityActions { moves(index, of: steps.count) }
    }

    @ViewBuilder private func moves(_ index: Int, of count: Int) -> some View {
        if index > 0 { Button("Move Up") { move(index, to: index - 1) } }
        if index + 1 < count { Button("Move Down") { move(index, to: index + 1) } }
        Button("Remove") { remove(index) }
    }

    /// The step dragged changes places with the next one once it's past its middle, so that steps
    /// of different heights don't go back and forth.
    private func drag(from index: Int, to y: CGFloat) {
        let current = dragged ?? index
        dragged = current
        if let next = frames[current + 1], y > next.midY {
            move(current, to: current + 1)
            dragged = current + 1
        } else if let previous = frames[current - 1], y < previous.midY {
            move(current, to: current - 1)
            dragged = current - 1
        }
    }

    /// Every kind of step, in one menu where the next step goes. Those with "…" open a window, or
    /// for a Gestos action a popover, and are added once they're set.
    private func addMenu(_ steps: [Step]) -> some View {
        Menu {
            Section("Common") {
                addItem("Open an App…", "macwindow") { pickingApp = -1 }
                addItem("Press a Shortcut…", "keyboard") { recording = -1 }
                addItem("Type Text", "character.cursor.ibeam") { add(.type(text: "", variables: false)) }
                addItem("Copy What Is Selected", "doc.on.doc") { add(.copy("Files")) }
                addItem("Paste What Was Copied", "doc.on.clipboard") { add(.paste) }
                addItem("Do a Gestos Action…", "hand.draw") { choosingAction = -1 }
                addItem("Wait", "hourglass") { add(.wait(200)) }
            }
            Section("Scripts") {
                addItem("Run a Shell Command…", "terminal") { editingCommand = -1 }
                addItem("Run an AppleScript…", "applescript") { editingScript = -1 }
                // Without one of those before it, there's no result to show.
                if steps.contains(where: \.hasResult) {
                    addItem("Show the Command’s Result", "text.bubble") { add(.show(5)) }
                }
            }
        } label: {
            Label("Add Step…", systemImage: "plus")
                .foregroundStyle(Color.accentColor)
                .frame(maxWidth: .infinity, minHeight: 28, alignment: .leading)
                .contentShape(Rectangle())
        }
        .menuStyle(.button)
        .buttonStyle(.plain)
        .menuIndicator(.hidden)
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
        // A new step's action is chosen beside "Add Step…", as a wheel's slot is.
        .popover(isPresented: choosing(-1), arrowEdge: .bottom) { actionChooser }
    }

    /// Whether the popover that chooses the Gestos action of a step, or of a new one at -1, is open.
    private func choosing(_ index: Int) -> Binding<Bool> {
        Binding(get: { choosingAction == index }, set: { open in
            if open {
                choosingAction = index
            } else if choosingAction == index {
                choosingAction = nil
            }
        })
    }

    /// Chooses the Gestos action of the step whose popover is open, or adds a step that does it.
    private var actionChooser: some View {
        StepActionChooser(groups: actions) { action in
            if let index = choosingAction {
                change(Steps.read(text)) { steps in
                    if steps.indices.contains(index) { steps[index] = .action(action.action) } else { steps.append(.action(action.action)) }
                }
            }
            choosingAction = nil
        }
    }

    private func addItem(_ name: String, _ symbol: String, action: @escaping () -> Void) -> some View {
        Button(action: action) { Label(name, systemImage: symbol) }
            .labelStyle(.titleAndIcon)
    }

    @ViewBuilder
    private func value(of step: Step, at index: Int, in steps: [Step]) -> some View {
        switch step {
        case .press(let keys):
            Button { recording = index } label: { Keycaps(keys: keys).contentShape(Rectangle()) }
                .buttonStyle(.plain)
                .help("Set Shortcut")
                .accessibilityLabel(shortcutLabel(keys))
        // Several lines, for text like a signature, each line break typed as Return, with what
        // fills in variables under it, as on Linux.
        case .type(let typed, let variables):
            TypeStepEditor(
                text: Binding(get: { typed }, set: { new in change(Steps.read(text)) { $0[index] = .type(text: new, variables: variables) } }),
                variables: Binding(get: { variables }, set: { new in change(Steps.read(text)) { $0[index] = .type(text: typed, variables: new) } }))
        case .wait(let millis):
            Stepper("\((Double(millis) / 1000).formatted(.number.precision(.fractionLength(0...3)))) s", value: Binding(get: { Int(millis) }, set: { new in change(steps) { $0[index] = .wait(UInt32(max(0, min(60000, new)))) } }), in: 0...60000, step: 50)
        case .open(let app):
            Button { pickingApp = index } label: {
                HStack(spacing: 6) {
                    AppIcon(bundleID: app, size: 16)
                    Text(appName(app)).lineLimit(1)
                }
            }
            .buttonStyle(StepValueStyle())
            .help("Choose Another App")
        // Written in the command window, as on Linux, and shown here on one line.
        case .run(let command, _):
            Button { editingCommand = index } label: {
                Text(summary(command))
                    .font(.body.monospaced())
                    .lineLimit(1)
                    .truncationMode(.tail)
            }
            .buttonStyle(StepValueStyle())
            .help("Edit Command")
        // The selected files or text, for the command after it.
        case .copy(let kind):
            Picker("Copy", selection: Binding(get: { kind }, set: { new in change(steps) { $0[index] = .copy(new) } })) {
                Text("Selected Files").tag("Files")
                Text("Selected Text").tag("Text")
            }
            .pickerStyle(.segmented)
            .labelsHidden()
            .fixedSize()
        case .paste:
            Text("what was copied").foregroundStyle(.secondary)
        // Written in a window of its own, as a command is, and shown here on one line.
        case .appleScript(let script):
            Button { editingScript = index } label: {
                Text(summary(script))
                    .font(.body.monospaced())
                    .lineLimit(1)
                    .truncationMode(.tail)
            }
            .buttonStyle(StepValueStyle())
            .help("Edit Script")
        case .action(let action):
            let shown = actions.lazy.flatMap(\.actions).first { $0.action == action }
            Button { choosingAction = index } label: {
                Label(shown?.name ?? action, systemImage: shown?.symbol ?? "hand.draw").lineLimit(1)
            }
            .buttonStyle(StepValueStyle())
            .help("Choose Another Action")
            .popover(isPresented: choosing(index), arrowEdge: .bottom) { actionChooser }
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

    private func change(_ steps: [Step], _ edit: (inout [Step]) -> Void) {
        var steps = steps
        edit(&steps)
        text = Steps.write(steps)
    }

    /// A command as it's shown on one line: itself, or for a longer script, which its first line
    /// says little about, how many lines it has.
    private func summary(_ script: String) -> String {
        let lines = script.components(separatedBy: .newlines).filter { !$0.trimmingCharacters(in: .whitespaces).isEmpty }
        return lines.count > 1 ? "a script of \(lines.count) lines" : lines.first ?? ""
    }

    private func add(_ step: Step) {
        change(Steps.read(text)) { $0.append(step) }
    }

    private func remove(_ index: Int) {
        change(Steps.read(text)) { if $0.indices.contains(index) { $0.remove(at: index) } }
    }

    private func move(_ index: Int, to other: Int) {
        change(Steps.read(text)) {
            if $0.indices.contains(index), $0.indices.contains(other) { $0.swapAt(index, other) }
        }
    }
}

/// Chooses the Gestos action a step does, in a popover, as a wheel's slot chooses its action.
private struct StepActionChooser: View {
    let groups: [WheelActionGroup]
    let pick: (WheelAction) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("Do a Gestos Action").font(.headline)
            ActionChooser(groups: groups, pick: pick) { EmptyView() }
        }
        .padding(14)
        .frame(width: 340, height: 440)
    }
}

private struct StepFrames: PreferenceKey {
    static var defaultValue: [Int: CGRect] = [:]
    static func reduce(value: inout [Int: CGRect], nextValue: () -> [Int: CGRect]) {
        value.merge(nextValue()) { $1 }
    }
}

/// A step's value, in a thin frame, as it's clicked to change it.
private struct StepValueStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .padding(.horizontal, 7)
            .padding(.vertical, 3)
            .background(Color.secondary.opacity(configuration.isPressed ? 0.2 : 0.06), in: RoundedRectangle(cornerRadius: 5))
            .overlay(RoundedRectangle(cornerRadius: 5).strokeBorder(Color(nsColor: .separatorColor)))
            .contentShape(Rectangle())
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
    /// Large, as a custom shortcut's details show its keys.
    var large = false

    var body: some View {
        let parts = keys.split(separator: "+").map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
        HStack(spacing: large ? 8 : 4) {
            if parts.isEmpty {
                Text("None").foregroundStyle(.tertiary)
            }
            ForEach(Array(parts.enumerated()), id: \.offset) { _, part in
                Text(shortcutLabel(part))
                    .font(large ? .title2 : .callout)
                    .padding(.horizontal, large ? 12 : 6)
                    .padding(.vertical, large ? 6 : 2)
                    .background(Color(nsColor: .quaternaryLabelColor).opacity(0.4), in: RoundedRectangle(cornerRadius: large ? 8 : 5))
                    .overlay(RoundedRectangle(cornerRadius: large ? 8 : 5).strokeBorder(Color(nsColor: .separatorColor), lineWidth: 0.5))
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
            Text("Add App").font(.headline)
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
            HStack {
                Spacer()
                Button("Cancel", role: .cancel, action: cancel)
                    .keyboardShortcut(.cancelAction)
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
