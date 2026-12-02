// Gestos for macOS: the menu bar icon and the Settings window. What Gestos does, drawing gestures
// and tiling windows, is in the Rust library this starts, through the functions in gestos.h.

import SwiftUI

@main
struct GestosApp: App {
    @NSApplicationDelegateAdaptor(AppDelegate.self) private var delegate
    @StateObject private var model = GestosModel.shared

    var body: some Scene {
        MenuBarExtra("Gestos", systemImage: "rectangle.split.3x1") {
            MenuContent()
                .environmentObject(model)
        }
        Settings {
            SettingsView()
                .environmentObject(model)
        }
    }
}

final class AppDelegate: NSObject, NSApplicationDelegate {
    func applicationDidFinishLaunching(_ notification: Notification) {
        // Rust says when what's shown changed, like tiling switched on with the shortcut.
        gestos_start {
            DispatchQueue.main.async { GestosModel.shared.refresh() }
        }
        GestosModel.shared.refresh()
    }

    func applicationWillTerminate(_ notification: Notification) {
        gestos_stop()
    }
}

/// A string Rust handed over, which is freed once read.
func taken(_ text: UnsafeMutablePointer<CChar>?) -> String? {
    guard let text else { return nil }
    defer { gestos_free(text) }
    return String(cString: text)
}

/// The settings, as Rust has them.
struct GestosSettings: Codable, Equatable {
    var windowGap: UInt32
    var tileShortcut: String
    var shortcutLabel: String
    var showPath: Bool
}

/// What the menu and the Settings window show, read from Rust again whenever it changes.
final class GestosModel: ObservableObject {
    static let shared = GestosModel()

    @Published private(set) var trusted = false
    @Published private(set) var tiling = false
    @Published private(set) var settings = GestosSettings(windowGap: 8, tileShortcut: "Control+Alt+T", shortcutLabel: "⌃⌥T", showPath: true)
    /// What went wrong when settings were last saved, if anything did.
    @Published var problem: String?

    func refresh() {
        trusted = gestos_is_trusted()
        tiling = gestos_is_tiling()
        let decoder = JSONDecoder()
        decoder.keyDecodingStrategy = .convertFromSnakeCase
        if let json = taken(gestos_settings())?.data(using: .utf8),
           let read = try? decoder.decode(GestosSettings.self, from: json) {
            settings = read
        }
    }

    func save(_ changed: GestosSettings) {
        let encoder = JSONEncoder()
        encoder.keyEncodingStrategy = .convertToSnakeCase
        guard let json = try? encoder.encode(changed), let text = String(data: json, encoding: .utf8) else { return }
        problem = text.withCString { taken(gestos_save_settings($0)) }
        refresh()
    }

    func toggleTiling() {
        gestos_toggle_tiling()
        refresh()
    }

    /// The tiling shortcut as menus show it, when SwiftUI can show that key.
    var tileShortcut: KeyboardShortcut? {
        var modifiers: EventModifiers = []
        var key: KeyEquivalent?
        for part in settings.tileShortcut.split(separator: "+").map({ $0.trimmingCharacters(in: .whitespaces).lowercased() }) {
            switch part {
            case "control", "ctrl": modifiers.insert(.control)
            case "alt", "option": modifiers.insert(.option)
            case "shift": modifiers.insert(.shift)
            case "super", "command", "cmd": modifiers.insert(.command)
            case "left": key = .leftArrow
            case "right": key = .rightArrow
            case "up": key = .upArrow
            case "down": key = .downArrow
            case "space": key = .space
            case "return", "enter": key = .return
            case "tab": key = .tab
            default:
                if part.count == 1, let c = part.first { key = KeyEquivalent(c) }
            }
        }
        guard let key else { return nil }
        return KeyboardShortcut(key, modifiers: modifiers)
    }
}

struct MenuContent: View {
    @EnvironmentObject private var model: GestosModel

    var body: some View {
        if !model.trusted {
            Button("Allow Gestos to Control Windows…") { gestos_open_accessibility_settings() }
            Divider()
        }
        tileToggle
            .disabled(!model.trusted)
        Divider()
        Button("Edit Gestures File…") { gestos_open_gestures_file() }
        settingsButton
        Divider()
        Button("Open Log") { gestos_open_log() }
        Button("Quit Gestos") { NSApp.terminate(nil) }
            .keyboardShortcut("q")
    }

    @ViewBuilder private var tileToggle: some View {
        let toggle = Toggle("Tile Windows", isOn: Binding(get: { model.tiling }, set: { _ in model.toggleTiling() }))
        if let shortcut = model.tileShortcut {
            toggle.keyboardShortcut(shortcut)
        } else {
            toggle
        }
    }

    private var settingsButton: some View {
        SettingsLink { Text("Settings…") }
            .keyboardShortcut(",")
    }
}
