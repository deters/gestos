// The Settings window: what used to be in macos.yaml, and whether the path is drawn.

import ServiceManagement
import SwiftUI

struct SettingsView: View {
    @EnvironmentObject private var model: GestosModel
    @StateObject private var loginItem = LoginItem()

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

            Section {
                Toggle(isOn: setting(\.showPath)) {
                    Text("Show Gesture Path")
                    Text("Draws the path on the screen as you draw a gesture.")
                }
                LabeledContent("Gestures") {
                    Button("Edit Gestures File…") { gestos_open_gestures_file() }
                }
            } header: {
                Text("Gestures")
            } footer: {
                Text("Hold the right mouse button and draw. A quick right click still opens menus.")
                    .foregroundStyle(.secondary)
            }

            Section("Window Tiling") {
                LabeledContent("Space Between Windows") {
                    Stepper("\(model.settings.windowGap) pt", value: gap, in: 0...100, step: 2)
                }
                LabeledContent("Keyboard Shortcut") {
                    ShortcutRecorder()
                }
            }

            Section("General") {
                Toggle("Open at Login", isOn: Binding(get: { loginItem.enabled }, set: { loginItem.set($0) }))
                if loginItem.needsApproval {
                    LabeledContent("Gestos needs your approval to open at login.") {
                        Button("Open Login Items Settings…") { SMAppService.openSystemSettingsLoginItems() }
                    }
                    .foregroundStyle(.secondary)
                }
                if let problem = loginItem.problem {
                    Label(problem, systemImage: "exclamationmark.circle")
                        .foregroundStyle(.red)
                }
            }

            if let problem = model.problem {
                Section {
                    Label(problem, systemImage: "exclamationmark.circle")
                        .foregroundStyle(.red)
                }
            }
        }
        .formStyle(.grouped)
        .frame(width: 480)
        .fixedSize(horizontal: false, vertical: true)
        .onAppear {
            model.refresh()
            loginItem.refresh()
            // Gestos has no Dock icon, so its window would open behind the app in front.
            NSApp.activate(ignoringOtherApps: true)
        }
        .onReceive(NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification)) { _ in
            loginItem.refresh()
        }
    }

    private func setting(_ field: WritableKeyPath<GestosSettings, Bool>) -> Binding<Bool> {
        Binding(
            get: { model.settings[keyPath: field] },
            set: { value in
                var changed = model.settings
                changed[keyPath: field] = value
                model.save(changed)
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
