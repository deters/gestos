// Gestos for macOS: the menu bar icon and the Settings window. What Gestos does, drawing gestures
// and tiling windows, is in the Rust library this starts, through the functions in gestos.h.

import ServiceManagement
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
        // The menu bar Gestos has while one of its windows is open. Quit stops gestures too, as
        // they run in Gestos.
        .commands {
            CommandGroup(replacing: .appSettings) {
                Button("Settings…") {
                    AppWindow.gestures.show()
                    GesturesWindowModel.shared.showSettings()
                }
                .keyboardShortcut(",", modifiers: .command)
            }
            // Gestos has one Gestures window, which the menu bar icon opens.
            CommandGroup(replacing: .newItem) {}
            CommandGroup(replacing: .help) {
                Button("Welcome to Gestos") { WelcomeModel.shared.open() }
                Button("Keyboard Shortcuts") { AppWindow.shortcuts.show() }
                    .keyboardShortcut("/", modifiers: [.command, .shift])
            }
        }
    }
}

/// A window kept by the app rather than by SwiftUI, so that opening Gestos from Finder,
/// Spotlight or Launchpad can show it: a menu bar icon alone is easy to miss, or hidden when the
/// menu bar is full.
final class AppWindow {
    static let gestures = AppWindow(title: "Gestures", resizable: true) {
        AnyView(GesturesView())
    }
    static let shortcuts = AppWindow(title: "Keyboard Shortcuts", resizable: false) {
        AnyView(ShortcutsView())
    }
    /// The first window someone new sees, alone: the Gestures window shows once it's finished,
    /// skipped or closed. However it's closed, it doesn't open by itself again.
    static let welcome: AppWindow = AppWindow(title: "Welcome to Gestos", resizable: false, closed: {
        WelcomeModel.seen()
        AppWindow.gestures.show()
    }) {
        AnyView(WelcomeView { showGestures in
            // First, so Gestos doesn't stop being an app with a Dock icon in between.
            if showGestures { AppWindow.gestures.show() }
            AppWindow.welcome.close()
        })
    }

    private let title: String
    private let resizable: Bool
    private let closed: () -> Void
    private let content: () -> AnyView
    private var window: NSWindow?

    init(title: String, resizable: Bool, closed: @escaping () -> Void = {}, content: @escaping () -> AnyView) {
        self.title = title
        self.resizable = resizable
        self.closed = closed
        self.content = content
    }

    func show() {
        if window == nil {
            let hosting = NSHostingController(rootView: content())
            // The window takes SwiftUI's toolbar and title: the back button and the search field.
            hosting.sceneBridgingOptions = [.toolbars, .title]
            if !resizable {
                hosting.sizingOptions = [.preferredContentSize]
            }
            let window = NSWindow(contentViewController: hosting)
            window.title = title
            // Its title follows the page shown, so it's known by this instead.
            window.identifier = NSUserInterfaceItemIdentifier("gestos.\(title)")
            window.styleMask = [.titled, .closable, .miniaturizable]
            if resizable {
                window.styleMask.insert(.resizable)
            }
            window.isReleasedWhenClosed = false
            // Shown on the Space in use, even over an app in full screen, not on the Space it was
            // last on.
            window.collectionBehavior = [.moveToActiveSpace, .fullScreenAuxiliary]
            if resizable {
                // As the Linux app opens its window: wide enough for the sidebar beside a page.
                window.setContentSize(NSSize(width: 880, height: 700))
                window.toolbarStyle = .unified
            }
            window.center()
            window.setFrameAutosaveName("Gestos \(title) window")
            self.window = window
        }
        // While one of its windows is open, Gestos is an app like others, with a Dock icon, its
        // own menu bar and a place in ⌘Tab. Otherwise it's only its menu bar icon.
        let wasMenuBarIcon = NSApp.activationPolicy() != .regular
        if wasMenuBarIcon {
            NSApp.setActivationPolicy(.regular)
        }
        if closing == nil, let window {
            closing = NotificationCenter.default.addObserver(
                forName: NSWindow.willCloseNotification, object: window, queue: .main
            ) { [closed] _ in
                closed()
                // Once it's closed, which is after this.
                DispatchQueue.main.async { AppWindow.backToMenuBarIcon() }
            }
        }
        NSApp.activate(ignoringOtherApps: true)
        window?.makeKeyAndOrderFront(nil)
        if wasMenuBarIcon {
            takeMenuBar()
        }
    }

    /// macOS often doesn't give the menu bar to an app that stops being only a menu bar icon while
    /// it runs: the menu bar keeps the menus of the app before, and when it hides by itself, it
    /// doesn't show when the pointer reaches the top of the screen. Making the Dock the app in
    /// front for a moment, and then Gestos again, makes Gestos take the menu bar.
    private func takeMenuBar() {
        guard let dock = NSRunningApplication.runningApplications(withBundleIdentifier: "com.apple.dock").first,
              dock.activate() else { return }
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.1) { [weak self] in
            NSApp.activate(ignoringOtherApps: true)
            // Unless it was closed or hidden meanwhile, as the welcome hides the Gestures window.
            if let window = self?.window, window.isVisible {
                window.makeKeyAndOrderFront(nil)
            }
        }
    }

    func close() {
        window?.close()
    }

    /// Takes it off the screen without closing it, as while the welcome shows.
    func hide() {
        window?.orderOut(nil)
    }

    var isOpen: Bool {
        window.map { $0.isVisible || $0.isMiniaturized } ?? false
    }

    private var closing: NSObjectProtocol?

    /// Goes back to being only the menu bar icon once none of Gestos's windows is open, nor in the
    /// Dock.
    private static func backToMenuBarIcon() {
        if ![gestures, shortcuts, welcome].contains(where: \.isOpen) {
            NSApp.setActivationPolicy(.accessory)
        }
    }
}

final class AppDelegate: NSObject, NSApplicationDelegate {
    func applicationDidFinishLaunching(_ notification: Notification) {
        // A Gestos that restarted as its app was replaced waits for the one before to quit, as
        // they'd both take the mouse and tile otherwise.
        if let replaced = Self.replacedProcess {
            waitUntilQuit(replaced, since: Date())
            return
        }
        start()
    }

    /// The process this one restarts, after its app was replaced, as the arguments tell it.
    private static var replacedProcess: pid_t? {
        let arguments = CommandLine.arguments
        guard let at = arguments.firstIndex(of: "--replacing"), at + 1 < arguments.count else { return nil }
        return pid_t(arguments[at + 1])
    }

    private func waitUntilQuit(_ pid: pid_t, since: Date) {
        let running = NSRunningApplication(processIdentifier: pid)
        if running == nil || running?.isTerminated == true {
            start()
            return
        }
        if Date().timeIntervalSince(since) > 10 {
            print("gestos: The Gestos this one replaces didn't quit, so it keeps running.")
            exit(0)
        }
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.1) { self.waitUntilQuit(pid, since: since) }
    }

    /// When an app was built, in seconds since 1970, as compile-app.sh writes it, or nil for one
    /// that doesn't say, like a build from before it did, or one whose files are gone.
    private static func built(_ url: URL?) -> Int? {
        guard let url, let info = Bundle(url: url)?.infoDictionary else { return nil }
        return (info["GestosBuilt"] as? NSNumber)?.intValue
    }

    private func start() {
        // One Gestos at a time, as two would both take the mouse and both tile. The newer build
        // is the one that runs: an older one running is asked to quit, and this one starts once
        // it has. Otherwise, this one shows the one running, and quits before starting anything,
        // so the running one keeps its tiles.
        if let id = Bundle.main.bundleIdentifier,
           let running = NSRunningApplication.runningApplications(withBundleIdentifier: id)
               .first(where: { $0 != NSRunningApplication.current }) {
            let mine = Self.built(Bundle.main.bundleURL) ?? 0
            if mine > Self.built(running.bundleURL) ?? -1 {
                print("gestos: The Gestos running, process \(running.processIdentifier), is an older build; it's asked to quit.")
                running.terminate()
                waitUntilQuit(running.processIdentifier, since: Date())
                return
            }
            print("gestos: Gestos is already running, as process \(running.processIdentifier); showing it instead.")
            guard let url = running.bundleURL else { exit(0) }
            NSWorkspace.shared.openApplication(at: url, configuration: NSWorkspace.OpenConfiguration()) { _, _ in
                exit(0)
            }
            return
        }
        // Opened by the user, it shows its window; opened at login, or restarting after an
        // update, it stays in the menu bar.
        let shows = !launchedAtLogin && Self.replacedProcess == nil
        let welcomes = shows && WelcomeModel.isNeeded
        // Rust says when what's shown changed, like tiling switched on with the shortcut, or an
        // app's shortcuts read from its menus.
        gestos_start({
            DispatchQueue.main.async {
                GestosModel.shared.refresh()
                GesturesWindowModel.shared.changed()
            }
        }, { json in
            // A drawing for the "Draw Gesture" window.
            guard let json else { return }
            let text = String(cString: json)
            DispatchQueue.main.async { DrawingInbox.receive(text) }
        }, !welcomes)
        // What a gesture did, at the bottom of the screen, and the gestures a drawing is close to,
        // at the pointer, to choose one.
        gestos_set_panels({ json in
            guard let json else { return }
            let text = String(cString: json)
            DispatchQueue.main.async { NoticePanel.show(text) }
        }, { json in
            guard let json else { return }
            let text = String(cString: json)
            DispatchQueue.main.async { ChooserPanel.show(text) }
        })
        // An action wheel at the pointer, to pick the action a gesture runs.
        gestos_set_wheel_panel({ json in
            guard let json else { return }
            let text = String(cString: json)
            DispatchQueue.main.async { WheelPanel.show(text) }
        })
        GestosModel.shared.refresh()
        // Gestos starts at login while mouse or touchpad gestures are on, as Settings has them.
        GestosModel.shared.followLogin()
        if shows {
            (welcomes ? AppWindow.welcome : AppWindow.gestures).show()
        }
        AppUpdates.restartWhenReplaced()
    }

    /// Opening Gestos while it runs, as from Finder, shows its gestures, or the welcome window
    /// that's still open.
    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows: Bool) -> Bool {
        (AppWindow.welcome.isOpen ? AppWindow.welcome : AppWindow.gestures).show()
        return false
    }

    private var launchedAtLogin: Bool {
        let event = NSAppleEventManager.shared().currentAppleEvent
        return event?.eventID == kAEOpenApplication
            && event?.paramDescriptor(forKeyword: keyAEPropData)?.enumCodeValue == keyAELaunchedAsLogInItem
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
    var tileAutomatically: Bool
    /// The apps whose windows tiling never minimizes for lack of room, by bundle ID.
    var neverMinimized: [String]
    /// How many fingers draw on the trackpad: 3 or 4, or 0 for none.
    var trackpadFingers: Int
    /// What four fingers do with the window under the pointer while three draw gestures:
    /// "off", "move" or "resize".
    var fourFingers: String
    var shortcutLabel: String
    var showPath: Bool
    /// The button that draws, numbered as on Linux: 3 right, 2 middle, 8 back, 9 forward.
    var drawButton: Int
    var overviewClick: Bool
    /// Whether the window under the pointer where a gesture starts becomes active before its
    /// action runs: "Target App".
    var actOnWindowUnderPointer: Bool
    /// Whether going past an action wheel's edge runs the action there, without a click:
    /// "Selection Mode".
    var wheelsSwipe: Bool
    /// How long an action wheel stays open with Swipe: "fast", "normal" or "slow".
    var wheelsSwipeTimeout: String
}

/// What the menu and the Settings window show, read from Rust again whenever it changes.
final class GestosModel: ObservableObject {
    static let shared = GestosModel()

    @Published private(set) var trusted = false
    /// Whether macOS keeps the Accessibility permission for an earlier build of Gestos, signed
    /// another way, which turning it off and on in Settings doesn't change.
    @Published private(set) var permissionKeptForAnotherBuild = false
    @Published private(set) var tiling = false
    /// Whether gestures run, or the user stopped them.
    @Published private(set) var running = true
    @Published private(set) var settings = GestosSettings(windowGap: 8, tileShortcut: "Control+Alt+T", tileAutomatically: false, neverMinimized: [], trackpadFingers: 0, fourFingers: "off", shortcutLabel: "⌃⌥T", showPath: true, drawButton: 3, overviewClick: false, actOnWindowUnderPointer: false, wheelsSwipe: false, wheelsSwipeTimeout: "normal")
    /// What went wrong when settings were last saved, if anything did.
    @Published var problem: String?

    func refresh() {
        trusted = gestos_is_trusted()
        permissionKeptForAnotherBuild = !trusted && gestos_permission_kept_for_another_build()
        tiling = gestos_is_tiling()
        running = gestos_gestures_running()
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
        followLogin()
    }

    /// Turns mouse gestures on or off, as "Off" in "Mouse Gestures" does.
    func setRunning(_ running: Bool) {
        gestos_set_gestures_running(running)
        refresh()
        followLogin()
    }

    /// Whether macOS asks the user to allow Gestos in Login Items, before it starts at login.
    @Published private(set) var loginNeedsApproval = false
    @Published var loginProblem: String?

    /// Starts Gestos at login while mouse or touchpad gestures are on, and not while both are off,
    /// as on Linux, where "Start When I Log In" was a setting of its own.
    func followLogin() {
        let wanted = running || settings.trackpadFingers != 0
        let service = SMAppService.mainApp
        let enabled = service.status == .enabled || service.status == .requiresApproval
        do {
            if wanted && !enabled {
                try service.register()
            } else if !wanted && enabled {
                try service.unregister()
            }
            loginProblem = nil
        } catch {
            loginProblem = "Couldn't change whether Gestos starts at login: \(error.localizedDescription)"
        }
        loginNeedsApproval = service.status == .requiresApproval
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
        if model.permissionKeptForAnotherBuild {
            Button("Reset Accessibility Permission…") {
                gestos_reset_accessibility()
                model.refresh()
            }
            Divider()
        } else if !model.trusted {
            Button("Allow Gestos to Control Windows…") { gestos_open_accessibility_settings() }
            Divider()
        }
        tileToggle
            .disabled(!model.trusted)
        Divider()
        Button("Gestures…") { AppWindow.gestures.show() }
        Divider()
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
}

/// Starts over once Gestos's app is replaced, as an update or a build does, as the Linux daemon
/// does. The version running would otherwise run until it's quit, and macOS may stop honoring
/// its permissions, refusing the clicks and keys it sends.
enum AppUpdates {
    /// How long the program must stay unchanged before the new one is run, as an update writes
    /// many files.
    private static let settle: TimeInterval = 3
    private static let queue = DispatchQueue(label: "app updates", qos: .utility)
    private static var stream: FSEventStreamRef?
    private static var started: FileIdentity?
    private static var pending: DispatchWorkItem?

    /// Watches the app's folder with FSEvents, which tells about files changing as they change,
    /// as the Linux daemon watches its program with GIO. The folder holding the app, as an update
    /// can replace the whole app.
    static func restartWhenReplaced() {
        guard let program = Bundle.main.executableURL?.path else { return }
        started = identity(of: program)
        let folder = Bundle.main.bundleURL.deletingLastPathComponent().path
        var context = FSEventStreamContext()
        let flags = FSEventStreamCreateFlags(kFSEventStreamCreateFlagFileEvents | kFSEventStreamCreateFlagUseCFTypes)
        guard let stream = FSEventStreamCreate(nil, { _, _, count, paths, _, _ in
            let paths = unsafeBitCast(paths, to: NSArray.self)
            let app = Bundle.main.bundleURL.path
            if (0..<count).contains(where: { (paths[$0] as? String)?.hasPrefix(app) == true }) {
                AppUpdates.changed()
            }
        }, &context, [folder] as CFArray, FSEventStreamEventId(kFSEventStreamEventIdSinceNow), 0.5, flags) else {
            print("gestos: Gestos can't watch for updates, so it won't restart after one.")
            return
        }
        FSEventStreamSetDispatchQueue(stream, queue)
        FSEventStreamStart(stream)
        self.stream = stream
    }

    /// Each change puts off restarting, until the program has stayed the same for a while.
    private static func changed() {
        pending?.cancel()
        let check = DispatchWorkItem {
            guard let program = Bundle.main.executableURL?.path, identity(of: program) != started,
                  // Only once there's a whole program there again to run.
                  FileManager.default.isExecutableFile(atPath: program) else { return }
            if let stream {
                FSEventStreamStop(stream)
                FSEventStreamInvalidate(stream)
                FSEventStreamRelease(stream)
                self.stream = nil
            }
            DispatchQueue.main.async(execute: restart)
        }
        pending = check
        queue.asyncAfter(deadline: .now() + settle, execute: check)
    }

    private struct FileIdentity: Equatable {
        let file: Int
        let modified: Date?
        let size: Int
    }

    private static func identity(of path: String) -> FileIdentity? {
        guard let attributes = try? FileManager.default.attributesOfItem(atPath: path) else { return nil }
        return FileIdentity(file: (attributes[.systemFileNumber] as? Int) ?? 0,
                            modified: attributes[.modificationDate] as? Date,
                            size: (attributes[.size] as? Int) ?? 0)
    }

    /// Opens the new app, which waits for this one to quit, then quits.
    private static func restart() {
        print("gestos: Gestos was updated. Restarting...")
        let configuration = NSWorkspace.OpenConfiguration()
        configuration.createsNewApplicationInstance = true
        configuration.activates = false
        configuration.arguments = ["--replacing", String(ProcessInfo.processInfo.processIdentifier)]
        NSWorkspace.shared.openApplication(at: Bundle.main.bundleURL, configuration: configuration) { _, error in
            DispatchQueue.main.async {
                if let error {
                    print("gestos: The new Gestos didn't open, so this one keeps running: \(error.localizedDescription)")
                    return
                }
                // Not asked to quit, as an open sheet can refuse that, and the new one is waiting.
                // Windows get their sizes back and the mouse is let go as on quitting.
                gestos_stop()
                exit(0)
            }
        }
    }
}
