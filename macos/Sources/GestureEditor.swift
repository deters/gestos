// Adding or changing a gesture: its name, its drawing, what it does, and when it works.

import SwiftUI
import UniformTypeIdentifiers

private struct Edited: Encodable {
    var id: String?
    var name: String
    var points: [[Double]]
    var action: String
    var held: HeldKeys
    var apps: [String]
}

private struct Drawn: Encodable {
    var points: [[Double]]
    var except: String?
    var held: HeldKeys
}

/// What the action picker can choose: one of the actions offered, a shortcut, a command, or the
/// action a gesture already has when it's none of those.
private enum Choice: Hashable {
    case preset(String)
    case keys
    case command
    case kept(String)
}

struct GestureEditor: View {
    let target: EditorTarget
    let done: () -> Void

    @ObservedObject private var model = GesturesModel.shared
    @State private var name = ""
    @State private var nameTyped = false
    @State private var points: [[Double]] = []
    @State private var choice: Choice?
    @State private var keys = ""
    @State private var command = ""
    @State private var held = HeldKeys()
    @State private var someApps = false
    @State private var apps: [String] = []
    @State private var similar: String?
    @State private var problem: String?
    @State private var loaded = false

    private var existing: GestureItem? {
        if case .existing(let gesture) = target { return gesture }
        return nil
    }

    var body: some View {
        VStack(spacing: 0) {
            Form {
                Section {
                    TextField("Name", text: Binding(get: { name }, set: { name = $0; nameTyped = true }), prompt: Text("Like “Next Space”"))
                }

                Section {
                    DrawingPad(points: $points) { checkSimilar() }
                    if let similar {
                        Label("This is close to “\(similar)”, so drawing it could run either one. Try a different shape, or other keys to hold.", systemImage: "exclamationmark.triangle")
                            .foregroundStyle(.orange)
                            .font(.callout)
                    }
                } header: {
                    Text("Drawing")
                } footer: {
                    Text("Draw it here with the mouse, as you'll draw it with the right button. Its direction counts: a line to the left isn't a line to the right.")
                        .foregroundStyle(.secondary)
                }

                Section("Action") {
                    Picker("Does", selection: $choice) {
                        Text("Choose an Action").tag(Choice?.none)
                        ForEach(model.categories, id: \.self) { category in
                            let inside = model.presets.filter { $0.category == category }
                            if !inside.isEmpty {
                                Section(category) {
                                    ForEach(inside, id: \.action) { preset in
                                        Label(preset.name, systemImage: preset.symbol).tag(Choice?.some(.preset(preset.action)))
                                    }
                                }
                            }
                        }
                        Section("Other") {
                            Label("Press a Keyboard Shortcut", systemImage: "keyboard").tag(Choice?.some(.keys))
                            Label("Run a Command", systemImage: "terminal").tag(Choice?.some(.command))
                            if let existing, case .kept = keptChoice(for: existing) {
                                Label(existing.actionName, systemImage: existing.symbol).tag(Choice?.some(keptChoice(for: existing)))
                            }
                        }
                    }
                    .onChange(of: choice) { _, new in nameFromAction(new) }

                    if choice == .keys {
                        LabeledContent("Shortcut") {
                            KeyRecorder(text: $keys)
                        }
                    }
                    if choice == .command {
                        TextField("Command", text: $command, prompt: Text("Like open -a Notes"), axis: .vertical)
                            .font(.body.monospaced())
                            .lineLimit(1...4)
                    }
                    if let existing, !existing.worksHere, choice == keptChoice(for: existing) {
                        Label("This action doesn't work on macOS. Choose another one for it to work here.", systemImage: "exclamationmark.triangle")
                            .foregroundStyle(.orange)
                            .font(.callout)
                    }
                }

                Section("When") {
                    LabeledContent("Keys to Hold") {
                        HStack(spacing: 10) {
                            Toggle("⌃ Control", isOn: $held.control)
                            Toggle("⌥ Option", isOn: $held.option)
                            Toggle("⇧ Shift", isOn: $held.shift)
                            Toggle("⌘ Command", isOn: $held.command)
                        }
                        .toggleStyle(.checkbox)
                    }
                    .onChange(of: held) { _, _ in checkSimilar() }
                    Picker("Works In", selection: $someApps) {
                        Text("All Apps").tag(false)
                        Text("Only Some Apps").tag(true)
                    }
                    .pickerStyle(.segmented)
                    if someApps {
                        ForEach(apps, id: \.self) { app in
                            HStack {
                                AppIcon(bundleID: app)
                                Text(appName(app))
                                Spacer()
                                Button {
                                    apps.removeAll { $0 == app }
                                } label: {
                                    Image(systemName: "minus.circle")
                                }
                                .buttonStyle(.borderless)
                                .help("Remove \(appName(app))")
                            }
                        }
                        Button("Add App…") { addApp() }
                    }
                }

                if let problem {
                    Section {
                        Label(problem, systemImage: "exclamationmark.circle")
                            .foregroundStyle(.red)
                    }
                }
            }
            .formStyle(.grouped)

            Divider()
            HStack {
                Spacer()
                Button("Cancel", role: .cancel) { done() }
                    .keyboardShortcut(.cancelAction)
                Button(existing == nil ? "Add" : "Save") { save() }
                    .keyboardShortcut(.defaultAction)
                    .disabled(!canSave)
            }
            .padding()
        }
        .frame(width: 560, height: 680)
        .onAppear(perform: load)
    }

    private var canSave: Bool {
        guard !name.trimmingCharacters(in: .whitespaces).isEmpty, points.count >= 2, let choice else { return false }
        switch choice {
        case .keys: return !keys.isEmpty
        case .command: return !command.trimmingCharacters(in: .whitespaces).isEmpty
        default: return true
        }
    }

    private func keptChoice(for gesture: GestureItem) -> Choice {
        if model.presets.contains(where: { $0.action == gesture.action }) { return .preset(gesture.action) }
        if gesture.action.hasPrefix("keypress ") { return .keys }
        if gesture.action.hasPrefix("exec ") { return .command }
        return .kept(gesture.action)
    }

    private func load() {
        guard !loaded else { return }
        loaded = true
        guard let existing else { return }
        name = existing.name
        nameTyped = true
        points = existing.points
        held = existing.held
        apps = existing.apps
        someApps = !existing.apps.isEmpty
        choice = keptChoice(for: existing)
        if existing.action.hasPrefix("keypress ") { keys = String(existing.action.dropFirst("keypress ".count)) }
        if existing.action.hasPrefix("exec ") { command = String(existing.action.dropFirst("exec ".count)) }
    }

    /// A new gesture is named after its action, until a name is typed.
    private func nameFromAction(_ choice: Choice?) {
        guard !nameTyped, case .preset(let action) = choice,
              let preset = model.presets.first(where: { $0.action == action }) else { return }
        name = preset.name
    }

    private func checkSimilar() {
        guard points.count >= 2 else {
            similar = nil
            return
        }
        let drawn = encoded(Drawn(points: points, except: existing?.id, held: held))
        similar = drawn.withCString { taken(gestos_similar_gesture($0)) }
    }

    private func save() {
        let action: String
        switch choice {
        case .preset(let preset): action = preset
        case .keys: action = "keypress \(keys)"
        case .command: action = "exec \(command.trimmingCharacters(in: .whitespacesAndNewlines))"
        case .kept(let kept): action = kept
        case nil: return
        }
        let edited = Edited(id: existing?.id, name: name, points: points, action: action, held: held, apps: someApps ? apps : [])
        let result = encoded(edited).withCString { answer(gestos_save_gesture($0), as: String.self) }
        switch result {
        case .success:
            model.refresh()
            done()
        case .failure(let problem):
            self.problem = problem
        }
    }

    private func addApp() {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [.application]
        panel.directoryURL = URL(fileURLWithPath: "/Applications")
        panel.allowsMultipleSelection = true
        panel.prompt = "Add"
        panel.message = "Choose the apps the gesture works in."
        guard panel.runModal() == .OK else { return }
        for url in panel.urls {
            if let id = Bundle(url: url)?.bundleIdentifier, !apps.contains(id) {
                apps.append(id)
            }
        }
    }
}

/// Where a gesture is drawn with the mouse, to record it.
struct DrawingPad: View {
    @Binding var points: [[Double]]
    let drawn: () -> Void
    @State private var drawing = false

    var body: some View {
        ZStack {
            RoundedRectangle(cornerRadius: 8)
                .fill(Color(nsColor: .textBackgroundColor))
            RoundedRectangle(cornerRadius: 8)
                .strokeBorder(Color(nsColor: .separatorColor))
            if points.isEmpty {
                Label("Draw the Gesture Here", systemImage: "hand.draw")
                    .foregroundStyle(.secondary)
            } else if drawing {
                Canvas { context, _ in
                    guard let first = points.first else { return }
                    var path = Path()
                    path.move(to: CGPoint(x: first[0], y: first[1]))
                    for point in points.dropFirst() { path.addLine(to: CGPoint(x: point[0], y: point[1])) }
                    context.stroke(path, with: .color(.accentColor), style: StrokeStyle(lineWidth: 3, lineCap: .round, lineJoin: .round))
                }
            } else {
                GestureShape(points: points, lineWidth: 3)
                    .padding(24)
            }
        }
        .frame(height: 220)
        .contentShape(Rectangle())
        .gesture(
            DragGesture(minimumDistance: 0)
                .onChanged { value in
                    if !drawing {
                        drawing = true
                        points = []
                    }
                    let point = [Double(value.location.x), Double(value.location.y)]
                    if let last = points.last, hypot(point[0] - last[0], point[1] - last[1]) < 2 { return }
                    points.append(point)
                }
                .onEnded { _ in
                    drawing = false
                    // A click isn't a drawing.
                    if points.count < 5 { points = [] }
                    drawn()
                }
        )
        .accessibilityLabel("Drawing area")
        .accessibilityHint("Draw the gesture here with the mouse.")
    }
}

/// A button that shows a shortcut, and takes the next one typed once clicked.
struct KeyRecorder: View {
    @Binding var text: String
    @State private var recording = false
    @State private var monitor: Any?
    @State private var unknown = false

    var body: some View {
        HStack {
            if unknown {
                Text("Gestos doesn't know that key.")
                    .foregroundStyle(.secondary)
                    .font(.callout)
            }
            Button {
                recording ? stop() : start()
            } label: {
                Text(recording ? "Type Shortcut…" : (label ?? "Record Shortcut"))
                    .frame(minWidth: 110)
            }
            .help(recording ? "Press Escape to keep the shortcut you have." : "Click, then type the shortcut.")
        }
        .onDisappear { stop() }
    }

    private var label: String? {
        text.isEmpty ? nil : text.withCString { taken(gestos_shortcut_label($0)) } ?? text
    }

    private func start() {
        recording = true
        unknown = false
        // So typing the tiling shortcut here doesn't switch tiling.
        gestos_pause_shortcut(true)
        monitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { event in
            if event.keyCode != 53 {
                let flags = UInt64(event.modifierFlags.intersection(.deviceIndependentFlagsMask).rawValue)
                if let typed = taken(gestos_shortcut_text(event.keyCode, flags)) {
                    text = typed
                } else {
                    unknown = true
                }
            }
            stop()
            return nil
        }
    }

    private func stop() {
        if let monitor { NSEvent.removeMonitor(monitor) }
        monitor = nil
        if recording {
            recording = false
            gestos_pause_shortcut(false)
        }
    }
}

struct AppIcon: View {
    let bundleID: String

    var body: some View {
        if let url = NSWorkspace.shared.urlForApplication(withBundleIdentifier: bundleID) {
            Image(nsImage: NSWorkspace.shared.icon(forFile: url.path))
                .resizable()
                .frame(width: 20, height: 20)
        } else {
            Image(systemName: "app.dashed")
                .frame(width: 20, height: 20)
        }
    }
}
