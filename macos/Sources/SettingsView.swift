// The Settings page, last in the Gestures window's sidebar: what used to be in macos.yaml, and
// whether the path is drawn.

import ServiceManagement
import SwiftUI

/// The buttons that can draw, as Linux names and numbers them.
let drawButtons: [(String, Int)] = [("Right", 3), ("Middle", 2), ("Back", 8), ("Forward", 9)]

/// The Settings page, as the Linux one lays it out, with what only the Mac has: the Accessibility
/// permission, and the shortcut that switches tiling.
struct SettingsView: View {
    @EnvironmentObject private var model: GestosModel
    @State private var confirming: Confirmation?
    /// What macOS does itself with the fingers that draw, which runs as well.
    @State private var trackpadConflicts: [TrackpadConflict] = []
    /// What macOS does itself with four fingers, which move windows while three draw gestures.
    @State private var movingConflicts: [TrackpadConflict] = []
    @State private var failure: String?
    /// The apps gestures are disabled in while they're in front.
    @State private var pausedApps: [String] = []
    /// Whether the report was just copied, which the button says for a moment.
    @State private var copied = false

    var body: some View {
        ScrollView {
            // Laid out as the Linux Settings page: a column of groups, each a heading over a
            // box of rows, with their controls at the end.
            Clamped(width: 600, margin: 12) {
                VStack(alignment: .leading, spacing: 24) {
                    if model.permissionKeptForAnotherBuild {
                        WarningBox {
                            Text("Gestos Needs Accessibility Access Again")
                                .font(.headline)
                            Text("macOS still lists Gestos in Accessibility, but for an earlier build, so turning it off and on there doesn't help. Reset the permission, then turn Gestos on in the list.")
                                .foregroundStyle(.secondary)
                            Button("Reset Permission and Open Settings…") {
                                gestos_reset_accessibility()
                                model.refresh()
                            }
                            Text("Or remove Gestos from the list with the − button, and add it again with +.")
                                .font(.caption)
                                .foregroundStyle(.secondary)
                        }
                    } else if !model.trusted {
                        WarningBox {
                            Text("Gestos Needs Accessibility Access")
                                .font(.headline)
                            Text("Gestures and window tiling need permission to control your computer.")
                                .foregroundStyle(.secondary)
                            Button("Open Privacy & Security Settings…") { gestos_open_accessibility_settings() }
                        }
                    }
                    gestures
                    actionWheels
                    tiling
                    yourGestures
                    troubleshooting
                    Button("About Gestos", action: showAbout)
                        .buttonStyle(.borderless)
                        .frame(maxWidth: .infinity)
                    if let problem = model.problem {
                        Label(problem, systemImage: "exclamationmark.circle")
                            .foregroundStyle(.red)
                    }
                }
                .padding(.vertical, 24)
            }
        }
        .onAppear {
            readPausedApps()
            model.refresh()
            model.followLogin()
            readTrackpad()
        }
        .onReceive(NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification)) { _ in
            // Back from System Settings, where the trackpad's gestures may have been changed.
            model.followLogin()
            readTrackpad()
        }
        .onChange(of: model.settings.trackpadFingers) { _, _ in readTrackpad() }
        .onChange(of: model.settings.fourFingers) { _, _ in readTrackpad() }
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

    private var gestures: some View {
        VStack(alignment: .leading, spacing: 0) {
            Heading("Gestures")
            Boxed {
                // The welcome's steps again, as the Help menu opens them.
                SettingsRow(title: "Welcome to Gestos", subtitle: "Choose the button, give the permission, and make and try a gesture") {
                    Button("Open…") {
                        WelcomeModel.shared.startOver()
                        AppWindow.welcome.show()
                    }
                }
                RowDivider()
                SettingsRow(title: "Tour of the Window", subtitle: "What's in the sidebar, one place at a time") {
                    Button("Show Tour") { TourModel.shared.start() }
                }
                RowDivider()
                // Gestos starts at login while gestures are on; macOS may ask to allow it first.
                if model.loginNeedsApproval {
                    SettingsRow(title: "Start When I Log In", subtitle: "Allow Gestos in Login Items in System Settings") {
                        Button("Open Login Items Settings…") { SMAppService.openSystemSettingsLoginItems() }
                    }
                    RowDivider()
                }
                if let problem = model.loginProblem {
                    Label(problem, systemImage: "exclamationmark.circle")
                        .foregroundStyle(.red)
                        .padding(12)
                    RowDivider()
                }
                // "Off" turns mouse gestures off, at login too, as on Linux.
                SettingsRow(title: "Mouse Gestures") {
                    Picker("Mouse Gestures", selection: mouseGestures) {
                        Text("Off").tag(0)
                        ForEach(drawButtons, id: \.1) { name, number in
                            Text(name).tag(number)
                        }
                    }
                    .pickerStyle(.segmented)
                    .labelsHidden()
                    .fixedSize()
                }
                RowDivider()
                SettingsRow(title: "Touchpad Gestures") {
                    Picker("Touchpad Gestures", selection: setting(\.trackpadFingers)) {
                        Text("Off").tag(0)
                        Text("Three Fingers").tag(3)
                        Text("Four Fingers").tag(4)
                    }
                    .pickerStyle(.segmented)
                    .labelsHidden()
                    .fixedSize()
                }
                RowDivider()
                SettingsRow(title: "Four Fingers") {
                    Picker("Four Fingers", selection: setting(\.fourFingers)) {
                        Text("Off").tag("off")
                        Text("Move Windows").tag("move")
                        Text("Resize Windows").tag("resize")
                    }
                    .pickerStyle(.segmented)
                    .labelsHidden()
                    .fixedSize()
                }
                // Four fingers are free for windows only while three draw gestures.
                .disabled(model.settings.trackpadFingers != 3)
                if model.settings.trackpadFingers != 0 && !(trackpadConflicts.isEmpty && movingConflicts.isEmpty) {
                    TrackpadNote(fingers: model.settings.trackpadFingers, conflicts: trackpadConflicts, moving: movingConflicts)
                        .padding(.horizontal, 12)
                        .padding(.bottom, 12)
                }
                RowDivider()
                // It's the right button that's held, so it only works while the right one draws.
                SettingsRow(title: "Mission Control With Both Buttons", subtitle: "Hold right, then click left") {
                    RowSwitch(label: "Mission Control With Both Buttons", isOn: setting(\.overviewClick))
                }
                .disabled(!model.running || model.settings.drawButton != 3)
                RowDivider()
                SettingsRow(title: "Show Gesture Path") {
                    RowSwitch(label: "Show Gesture Path", isOn: setting(\.showPath))
                }
                RowDivider()
                // The app a gesture's action applies to: the one in front, or the one whose window
                // is under the pointer where the gesture starts, which comes to the front first.
                SettingsRow(title: "Target App") {
                    Picker("Target App", selection: setting(\.actOnWindowUnderPointer)) {
                        Text("Active App").tag(false)
                        Text("App Under Pointer").tag(true)
                    }
                    .pickerStyle(.segmented)
                    .labelsHidden()
                    .fixedSize()
                }
                RowDivider()
                // In these apps, the mouse button and the trackpad work as without Gestos.
                AppListRows(title: "Disable Gestures In", apps: pausedApps, add: addPausedApp) { app in
                    setPaused(app, false)
                }
            }
        }
    }

    private var actionWheels: some View {
        VStack(alignment: .leading, spacing: 0) {
            Heading("Action Wheels")
            Boxed {
                SettingsRow(title: "Selection Mode",
                            subtitle: model.settings.wheelsSwipe
                                ? "Move past the edge of the wheel to run an action"
                                : "Move toward an action and click to run it") {
                    Picker("Selection Mode", selection: setting(\.wheelsSwipe)) {
                        Text("Click").tag(false)
                        Text("Swipe").tag(true)
                    }
                    .pickerStyle(.segmented)
                    .labelsHidden()
                    .fixedSize()
                }
                RowDivider()
                SettingsRow(title: "Swipe Timeout", subtitle: "The wheel closes if you do not choose an action") {
                    Picker("Swipe Timeout", selection: setting(\.wheelsSwipeTimeout)) {
                        Text("Fast").tag("fast")
                        Text("Normal").tag("normal")
                        Text("Slow").tag("slow")
                    }
                    .pickerStyle(.segmented)
                    .labelsHidden()
                    .fixedSize()
                }
                // With Click, the wheel waits for the click.
                .disabled(!model.settings.wheelsSwipe)
            }
        }
    }

    private func addNeverMinimized() {
        guard let app = chooseApp(), !model.settings.neverMinimized.contains(app) else { return }
        setNeverMinimized(app, true)
    }

    /// Lists an app among those tiling never minimizes for lack of room, or takes it off.
    private func setNeverMinimized(_ app: String, _ kept: Bool) {
        var changed = model.settings
        changed.neverMinimized.removeAll { $0 == app }
        if kept {
            changed.neverMinimized.append(app)
        }
        model.save(changed)
    }

    private func readPausedApps() {
        pausedApps = (try? answer(gestos_paused_apps(), as: [String].self).get()) ?? []
    }

    private func addPausedApp() {
        guard let app = chooseApp(), !pausedApps.contains(app) else { return }
        setPaused(app, true)
    }

    private func setPaused(_ app: String, _ paused: Bool) {
        if let problem = app.withCString({ taken(gestos_set_paused($0, paused)) }) {
            failure = problem
        }
        readPausedApps()
        // Actions inside Apps says which are paused.
        GesturesWindowModel.shared.changed()
    }

    private var tiling: some View {
        VStack(alignment: .leading, spacing: 0) {
            Heading("Window Tiling")
            Boxed {
                SettingsRow(title: "Automatic Tiling", subtitle: "Tile every Space, also new ones") {
                    Picker("Automatic Tiling", selection: setting(\.tileAutomatically)) {
                        Text("Off").tag(false)
                        Text("Tile Automatically").tag(true)
                    }
                    .pickerStyle(.segmented)
                    .labelsHidden()
                    .fixedSize()
                }
                RowDivider()
                SettingsRow(title: "Window Gap") {
                    Stepper("\(model.settings.windowGap)", value: gap, in: 0...100)
                }
                RowDivider()
                SettingsRow(title: "Tiling Shortcut") {
                    ShortcutRecorder()
                }
                RowDivider()
                AppListRows(title: "Never Minimize", apps: model.settings.neverMinimized, add: addNeverMinimized) { app in
                    setNeverMinimized(app, false)
                }
            }
        }
    }

    private var yourGestures: some View {
        VStack(alignment: .leading, spacing: 0) {
            Heading("Your Gestures")
            Boxed {
                SettingsRow(title: "Export Gestures") {
                    Button("Export…", action: export)
                }
                RowDivider()
                SettingsRow(title: "Import Gestures") {
                    Button("Import…", action: chooseImport)
                }
                RowDivider()
                SettingsRow(title: "Remove All Gestures") {
                    Button("Remove All…") { confirming = .removeAll }
                }
            }
        }
    }

    private var troubleshooting: some View {
        VStack(alignment: .leading, spacing: 0) {
            Heading("Troubleshooting")
            Boxed {
                SettingsRow(title: "Debugging Information", subtitle: "Details about your setup for a bug report") {
                    // Says so on the button for a moment, as copying shows nothing else.
                    Button(copied ? "Copied" : "Copy", action: copyReport)
                }
                RowDivider()
                SettingsRow(title: "Report a Problem", subtitle: "Open a new issue on GitHub, and paste the debugging information in it") {
                    Button("Open GitHub", action: openNewIssue)
                }
            }
        }
    }

    private func readTrackpad() {
        let fingers = UInt8(clamping: model.settings.trackpadFingers)
        trackpadConflicts = (try? answer(gestos_trackpad_conflicts(fingers), as: [TrackpadConflict].self).get()) ?? []
        movingConflicts = fingers == 3 && model.settings.fourFingers != "off"
            ? (try? answer(gestos_trackpad_conflicts(4), as: [TrackpadConflict].self).get()) ?? []
            : []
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

    /// The button that draws, or 0, "Off", while mouse gestures are off.
    private var mouseGestures: Binding<Int> {
        Binding(
            get: { model.running ? model.settings.drawButton : 0 },
            set: { button in
                if button == 0 {
                    model.setRunning(false)
                    return
                }
                if button != model.settings.drawButton {
                    setting(\.drawButton).wrappedValue = button
                }
                if !model.running {
                    model.setRunning(true)
                }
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
        panel.title = "Export Gestures"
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
        panel.title = "Import Gestures"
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

    /// Copies the report, to paste in a new issue, as Linux does.
    private func copyReport() {
        switch answer(gestos_report(), as: String.self) {
        case .success(let report):
            NSPasteboard.general.clearContents()
            NSPasteboard.general.setString(report, forType: .string)
            copied = true
            DispatchQueue.main.asyncAfter(deadline: .now() + 2) { copied = false }
        case .failure(let problem):
            failure = problem
        }
    }

    /// Opens a new issue for Gestos, with Linux's template, which says where the report goes, as
    /// it's too long for the link.
    private func openNewIssue() {
        let template = "**What happened**\n\n\n**What you expected**\n\n\n**Debugging information**\n\n<details>\n\n```\nPaste the debugging information here: \"Copy\" in Gestos's Settings copies it.\n```\n\n</details>\n"
        var link = URLComponents(string: "https://github.com/deters/gestos/issues/new")
        link?.queryItems = [URLQueryItem(name: "body", value: template)]
        if let url = link?.url {
            NSWorkspace.shared.open(url)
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

/// What Settings asks before doing it, as the Linux Settings ask.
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
                + " Import only files from people you trust: gestures can also open apps and press keys in them."
            guard !commands.isEmpty else { return message }
            message += "\n\nIts gestures run these commands and AppleScripts:\n"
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
    /// macOS's own with four fingers, which move windows while three draw gestures.
    var moving: [TrackpadConflict] = []

    private func list(_ conflicts: [TrackpadConflict]) -> String {
        conflicts.map(\.what).formatted(.list(type: .and))
    }

    /// With four fingers drawing, three are free to move macOS's gestures to. With three, four
    /// move windows, so neither is.
    private var text: String {
        if fingers == 4 {
            return "macOS also uses four fingers for \(list(conflicts)). Set them to three fingers, or turn them off."
        }
        switch (conflicts.isEmpty, moving.isEmpty) {
        case (false, true): return "macOS also uses three fingers for \(list(conflicts)). Turn them off."
        case (true, false): return "macOS also uses four fingers for \(list(moving)). Turn them off."
        default: return "macOS also uses three fingers for \(list(conflicts)), and four for \(list(moving)). Turn them off."
        }
    }

    private var all: [TrackpadConflict] { conflicts + moving }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Label {
                Text(text)
            } icon: {
                Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(.yellow)
            }
            HStack {
                if all.contains(where: { $0.settings == "trackpad" }) {
                    Button("Open Trackpad Settings…") {
                        open("x-apple.systempreferences:com.apple.Trackpad-Settings.extension")
                    }
                }
                if all.contains(where: { $0.settings == "accessibility" }) {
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

/// A row of a Settings box with a list of apps under it, as the Linux Settings have them: the
/// button that adds one at the row's end, and each app with a button that removes it.
private struct AppListRows: View {
    let title: String
    let apps: [String]
    let add: () -> Void
    let remove: (String) -> Void

    var body: some View {
        SettingsRow(title: title) {
            Button("Add App…", action: add)
        }
        ForEach(apps, id: \.self) { app in
            RowDivider()
            HStack(spacing: 12) {
                AppIcon(bundleID: app, size: 32)
                Text(appName(app))
                    .frame(maxWidth: .infinity, alignment: .leading)
                Button {
                    remove(app)
                } label: {
                    Image(systemName: "minus.circle")
                }
                .buttonStyle(.borderless)
                .help("Remove")
                .accessibilityLabel("Remove")
            }
            // Set in a little from the row they're under.
            .padding(.leading, 36)
            .padding(.trailing, 12)
            .padding(.vertical, 8)
            .frame(minHeight: 50)
        }
    }
}
