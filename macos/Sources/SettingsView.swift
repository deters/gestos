// The Settings window: what used to be in macos.yaml, and whether the path is drawn.

import ServiceManagement
import SwiftUI

/// The buttons that can draw, as Linux names and numbers them.
let drawButtons: [(String, Int)] = [("Right", 3), ("Middle", 2), ("Back", 8), ("Forward", 9)]

/// The Settings window, as the Linux Preferences lay it out, with what only the Mac has: the
/// Accessibility permission, and the shortcut that switches tiling.
struct SettingsView: View {
    @EnvironmentObject private var model: GestosModel
    @StateObject private var loginItem = LoginItem()
    @State private var confirming: Confirmation?
    /// What macOS does itself with the fingers that draw, which runs as well.
    @State private var trackpadConflicts: [TrackpadConflict] = []
    @State private var failure: String?

    var body: some View {
        Form {
            if !model.trusted {
                Section {
                    HStack(alignment: .top, spacing: 12) {
                        Image(systemName: "exclamationmark.triangle.fill")
                            .font(.title2)
                            .foregroundStyle(.yellow)
                        VStack(alignment: .leading, spacing: 4) {
                            Text("Gestos Needs Accessibility Access")
                                .font(.headline)
                            Text("Gestures and window tiling need permission to control your computer.")
                                .foregroundStyle(.secondary)
                            Button("Open Privacy & Security Settings…") { gestos_open_accessibility_settings() }
                                .padding(.top, 4)
                        }
                    }
                }
            }

            Section("Gestures") {
                Toggle(isOn: Binding(get: { loginItem.enabled }, set: { loginItem.set($0) })) {
                    Text("Start When I Log In")
                    Text(loginItem.needsApproval ? "Allow Gestos in Login Items in System Settings" : "Start gestures automatically")
                }
                if loginItem.needsApproval {
                    Button("Open Login Items Settings…") { SMAppService.openSystemSettingsLoginItems() }
                }
                if let problem = loginItem.problem {
                    Label(problem, systemImage: "exclamationmark.circle").foregroundStyle(.red)
                }
                LabeledContent {
                    Picker("Draw With", selection: setting(\.drawButton)) {
                        ForEach(drawButtons, id: \.1) { name, number in
                            Text(name).tag(number)
                        }
                    }
                    .pickerStyle(.segmented)
                    .labelsHidden()
                    .fixedSize()
                } label: {
                    Text("Draw With")
                    Text("The mouse button that draws gestures")
                }
                LabeledContent {
                    Picker("Draw With Fingers", selection: setting(\.trackpadFingers)) {
                        Text("Off").tag(0)
                        Text("Three").tag(3)
                        Text("Four").tag(4)
                    }
                    .pickerStyle(.segmented)
                    .labelsHidden()
                    .fixedSize()
                } label: {
                    Text("Draw With Fingers")
                    Text("Draw gestures on the trackpad, as with the mouse button")
                }
                if model.settings.trackpadFingers != 0 && !trackpadConflicts.isEmpty {
                    TrackpadNote(fingers: model.settings.trackpadFingers, conflicts: trackpadConflicts)
                }
                // It's the right button that's held, so it only works while the right one draws.
                Toggle(isOn: setting(\.overviewClick)) {
                    Text("Show Overview With Both Buttons")
                    Text("Hold right, then click left")
                }
                .disabled(model.settings.drawButton != 3)
                Toggle(isOn: setting(\.showPath)) {
                    Text("Show Gesture Path")
                    Text("Draw each gesture on screen as you draw it")
                }
                Toggle(isOn: setting(\.hideGestures)) {
                    Text("Hide Gesture List in the Main Page")
                    Text("Show only the categories")
                }
            }

            Section("Window Tiling") {
                Toggle(isOn: setting(\.tileAutomatically)) {
                    Text("Tile Automatically")
                    Text("Tile every Space, also new ones")
                }
                LabeledContent {
                    Stepper("\(model.settings.windowGap)", value: gap, in: 0...100)
                } label: {
                    Text("Window Gap")
                    Text("Space around tiled windows")
                }
                LabeledContent {
                    ShortcutRecorder()
                } label: {
                    Text("Keyboard Shortcut")
                    Text("Switches tiling on and off")
                }
            }

            Section("Your Gestures") {
                LabeledContent {
                    Button("Export…", action: export)
                } label: {
                    Text("Export Configuration")
                    Text("Save your gestures to a YAML file")
                }
                LabeledContent {
                    Button("Import…", action: chooseImport)
                } label: {
                    Text("Import Configuration")
                    Text("Load gestures from a YAML file")
                }
                LabeledContent {
                    Button("Remove All…") { confirming = .removeAll }
                } label: {
                    Text("Remove All Gestures")
                    Text("Delete every gesture and start over")
                }
            }

            Section("Troubleshooting") {
                LabeledContent {
                    Button("Create Report", action: createReport)
                } label: {
                    Text("Debugging Information")
                    Text("Details about your setup for a bug report")
                }
            }

            Section {
                Button("About Gestos", action: showAbout)
                    .buttonStyle(.borderless)
                    .frame(maxWidth: .infinity)
            }

            if let problem = model.problem {
                Section {
                    Label(problem, systemImage: "exclamationmark.circle")
                        .foregroundStyle(.red)
                }
            }
        }
        .formStyle(.grouped)
        .frame(width: 560)
        .fixedSize(horizontal: false, vertical: true)
        .onAppear {
            model.refresh()
            loginItem.refresh()
            readTrackpad()
        }
        .onReceive(NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification)) { _ in
            // Back from System Settings, where the trackpad's gestures may have been changed.
            loginItem.refresh()
            readTrackpad()
        }
        .onChange(of: model.settings.trackpadFingers) { _, _ in readTrackpad() }
        .alert(confirming?.title ?? "", isPresented: Binding(get: { confirming != nil }, set: { if !$0 { confirming = nil } }), presenting: confirming) { confirmation in
            Button("Cancel", role: .cancel) { confirming = nil }
            switch confirmation {
            case .importFile(let path, _):
                Button("Import") { importFile(path) }
            case .removeAll:
                Button("Remove All", role: .destructive, action: removeAll)
            }
        } message: { confirmation in
            Text(confirmation.message)
        }
        .alert("Something Went Wrong", isPresented: Binding(get: { failure != nil }, set: { if !$0 { failure = nil } })) {
            Button("OK") { failure = nil }
        } message: {
            Text(failure ?? "")
        }
    }

    private func readTrackpad() {
        let fingers = UInt8(clamping: model.settings.trackpadFingers)
        trackpadConflicts = (try? answer(gestos_trackpad_conflicts(fingers), as: [TrackpadConflict].self).get()) ?? []
    }

    private func setting<T>(_ field: WritableKeyPath<GestosSettings, T>) -> Binding<T> {
        Binding(
            get: { model.settings[keyPath: field] },
            set: { value in
                var changed = model.settings
                changed[keyPath: field] = value
                model.save(changed)
                GesturesWindowModel.shared.changed()
            }
        )
    }

    private var gap: Binding<Int> {
        Binding(
            get: { Int(model.settings.windowGap) },
            set: { value in
                var changed = model.settings
                changed.windowGap = UInt32(max(0, min(100, value)))
                model.save(changed)
            }
        )
    }

    private func export() {
        let panel = NSSavePanel()
        panel.title = "Export Configuration"
        panel.allowedContentTypes = [.yaml]
        panel.nameFieldStringValue = taken(gestos_export_name()) ?? "Gestos.yaml"
        panel.directoryURL = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask).first
        guard panel.runModal() == .OK, let url = panel.url else { return }
        if case .failure(let problem) = url.path.withCString({ answer(gestos_export_gestures($0), as: Bool.self) }) {
            failure = problem
        }
    }

    private func chooseImport() {
        let panel = NSOpenPanel()
        panel.title = "Import Configuration"
        panel.allowedContentTypes = [.yaml]
        panel.directoryURL = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask).first
        guard panel.runModal() == .OK, let url = panel.url else { return }
        // A file from someone else can run anything as this user, so what it runs is shown first.
        switch url.path.withCString({ answer(gestos_import_preview($0), as: [String].self) }) {
        case .success(let commands):
            confirming = .importFile(url.path, commands)
        case .failure(let problem):
            failure = problem
        }
    }

    private func importFile(_ path: String) {
        confirming = nil
        if case .failure(let problem) = path.withCString({ answer(gestos_import_gestures($0), as: Bool.self) }) {
            failure = problem
        }
        model.refresh()
        GesturesWindowModel.shared.changed()
    }

    private func removeAll() {
        confirming = nil
        if case .failure(let problem) = answer(gestos_remove_all_gestures(), as: Bool.self) {
            failure = problem
        }
        GesturesWindowModel.shared.changed()
    }

    /// Saves the report and opens it in the app for text files, as Linux does.
    private func createReport() {
        switch answer(gestos_save_report(), as: String.self) {
        case .success(let path):
            NSWorkspace.shared.open(URL(fileURLWithPath: path))
        case .failure(let problem):
            failure = problem
        }
    }

    private func showAbout() {
        NSApp.activate(ignoringOtherApps: true)
        NSApp.orderFrontStandardAboutPanel(options: [
            .applicationName: "Gestos",
            .credits: NSAttributedString(string: "Mouse gestures for macOS\nby Lucas Augusto Deters"),
        ])
    }
}

/// What Settings asks before doing it, as the Linux Preferences ask.
enum Confirmation {
    case importFile(String, [String])
    case removeAll

    var title: String {
        switch self {
        case .importFile: return "Confirm Import"
        case .removeAll: return "Remove All Gestures?"
        }
    }

    var message: String {
        switch self {
        case .importFile(_, let commands):
            var message = "Are you sure you want to import this configuration? This will overwrite your existing gestures."
            guard !commands.isEmpty else { return message }
            message += "\n\nIts gestures run these commands:\n"
            for command in commands.prefix(10) {
                message += "\n" + (command.count > 200 ? String(command.prefix(200)) + "…" : command)
            }
            if commands.count > 10 { message += "\nand \(commands.count - 10) more" }
            return message
        case .removeAll:
            return "Every gesture will be deleted. This can't be undone."
        }
    }
}

/// Opening Gestos at login, through macOS's Login Items.
final class LoginItem: ObservableObject {
    @Published private(set) var enabled = false
    @Published private(set) var needsApproval = false
    @Published private(set) var problem: String?

    init() { refresh() }

    func refresh() {
        let status = SMAppService.mainApp.status
        enabled = status == .enabled || status == .requiresApproval
        needsApproval = status == .requiresApproval
    }

    func set(_ on: Bool) {
        do {
            if on {
                try SMAppService.mainApp.register()
            } else {
                try SMAppService.mainApp.unregister()
            }
            problem = nil
        } catch {
            problem = "Couldn't change it: \(error.localizedDescription)"
        }
        refresh()
    }
}

/// A button that shows the shortcut, and takes the next one typed once clicked.
struct ShortcutRecorder: View {
    @EnvironmentObject private var model: GestosModel
    @State private var recording = false
    @State private var monitor: Any?

    var body: some View {
        Button {
            recording ? stop() : start()
        } label: {
            Text(recording ? "Type Shortcut…" : (model.settings.shortcutLabel.isEmpty ? "None" : model.settings.shortcutLabel))
                .frame(minWidth: 100)
        }
        .help(recording ? "Press Escape to keep the shortcut you have." : "Click, then type the shortcut that switches tiling on and off.")
        .onDisappear { stop() }
    }

    private func start() {
        recording = true
        // So typing the shortcut in use doesn't switch tiling.
        gestos_pause_shortcut(true)
        monitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { event in
            if event.keyCode != 53 {
                let flags = UInt64(event.modifierFlags.intersection(.deviceIndependentFlagsMask).rawValue)
                if let text = taken(gestos_shortcut_text(event.keyCode, flags)) {
                    var changed = model.settings
                    changed.tileShortcut = text
                    model.save(changed)
                } else {
                    model.problem = "Gestos doesn't know that key. Try a letter, a number or a function key."
                }
            }
            stop()
            return nil
        }
    }

    private func stop() {
        if let monitor {
            NSEvent.removeMonitor(monitor)
        }
        monitor = nil
        if recording {
            recording = false
            gestos_pause_shortcut(false)
        }
    }
}

struct TrackpadConflict: Decodable, Hashable {
    var what: String
    var settings: String
}

/// Says what macOS does itself with the fingers that draw, which runs as well as a gesture drawn
/// with them, and where to move it to the other number of fingers, or turn it off.
struct TrackpadNote: View {
    let fingers: Int
    let conflicts: [TrackpadConflict]

    private var other: String { fingers == 3 ? "four" : "three" }
    private var count: String { fingers == 3 ? "three" : "four" }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Label {
                Text("macOS also uses \(count) fingers for \(conflicts.map(\.what).formatted(.list(type: .and))). "
                     + "They'd run as well as a gesture drawn with \(count) fingers. "
                     + "Set them to \(other) fingers, or turn them off.")
            } icon: {
                Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(.yellow)
            }
            HStack {
                if conflicts.contains(where: { $0.settings == "trackpad" }) {
                    Button("Open Trackpad Settings…") {
                        open("x-apple.systempreferences:com.apple.Trackpad-Settings.extension")
                    }
                }
                if conflicts.contains(where: { $0.settings == "accessibility" }) {
                    Button("Open Accessibility Settings…") {
                        open("x-apple.systempreferences:com.apple.preference.universalaccess?Mouse")
                    }
                }
            }
        }
        .font(.callout)
    }

    private func open(_ address: String) {
        if let url = URL(string: address) { NSWorkspace.shared.open(url) }
    }
}
