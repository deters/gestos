// The Gestures window, as the Linux app has it: a sidebar with "Your Gestures" and the categories,
// beside the page picked in it, and an app's page over its category's, with the gestures on each
// and the actions to make new ones from. What each page
// shows is worked out in Rust (editing.rs), as Linux works it out.

import ServiceManagement
import SwiftUI

// MARK: - What Rust answers

struct HeldKeys: Codable, Equatable, Hashable {
    var control = false
    var option = false
    var shift = false
    var command = false

    var label: String {
        (control ? "⌃" : "") + (option ? "⌥" : "") + (shift ? "⇧" : "") + (command ? "⌘" : "")
    }
}

struct Shown: Decodable, Identifiable, Hashable {
    var id: String
    var name: String
    var title: String
    var points: [[Double]]
    var held: HeldKeys
    var apps: [String]
    var description: String
    var keys: String?
    var symbol: String
    var app: String?
    var worksHere: Bool
    var option: String
    var optionName: String
    var detail: String
    var variables: Bool
    /// Whether the user named it, rather than its action.
    var named = true
    /// The action wheel it opens, which a button in its row changes.
    var wheel: String?
    /// The action template it runs, whose steps a button in its row customizes.
    var template: String?
    /// Whether it's a shortcut the user recorded, whose keys a button in its row changes.
    var ownShortcut: Bool
}

struct OptionShown: Decodable, Hashable {
    var key: String
    var name: String
    var symbol: String
    var app: String?
    var count: Int
    /// For an app's row, whether gestures are disabled in it.
    var paused: Bool
    var category: String?
    var opensPage: Bool
    /// Whether it makes something new, so its row ends in a plus instead of a pencil.
    var createsNew: Bool
    var apps: [String]
    /// For one of an app's shortcuts, its keys, and how its row shows them.
    var detail: String?
    var keys: String?
    /// For an action wheel's row, the wheel, which a button in it changes.
    var wheel: String?
    /// For an action template's row, its ID, whose steps a button in it customizes.
    var template: String?
    /// Whether the command in `detail` is given what's copied or selected.
    var variables = false
    /// For an action the user made that has no gesture yet, the action, which a button in its row
    /// changes or deletes, and what selects its row.
    var own: OwnAction?
    var ownRow: String?

    /// What selects its row, for one the user can make.
    var rowID: String? {
        ownRow ?? wheel.map(Self.wheelRowID)
    }

    static func wheelRowID(_ wheel: String) -> String { "wheel \(wheel)" }
}

/// A row: a gesture, which is its action with its drawing at the end, or an action without one
/// yet, a category or an app.
struct PageRow: Decodable {
    var gesture: Shown?
    /// The apps a gesture works in, named after its title, on the main page.
    var inside: String?
    var option: OptionShown?
    /// The row that reads the app's menus again, on an app's page.
    var readsMenus: Bool

    /// Whether a button beside it opens its action's settings.
    var hasSettings: Bool {
        gesture.map { $0.wheel != nil || $0.template != nil || $0.ownShortcut } ?? false
            || option.map { $0.wheel != nil || $0.template != nil || $0.own != nil } ?? false
    }
}

struct PageSection: Decodable {
    var heading: String?
    var rows: [PageRow]
    var apart: Bool
    /// A heading of the app's own, like a menu's title.
    var minor: Bool
}

struct PageContent: Decodable {
    var title: String?
    var symbol: String?
    var app: String?
    var sections: [PageSection]
    var empty: [String?]?
    var noMatch: String?
    /// On an app's page, whether the shortcuts in its menus were ever read.
    var menusRead: Bool?
}

/// A shortcut, command or advanced action the user made, which is offered as an action until it has
/// a gesture.
struct OwnAction: Codable, Hashable {
    var action: String
    var name: String?
    var apps: [String]?

    enum CodingKeys: String, CodingKey {
        case action = "do", name, apps
    }
}

/// A change to the user's actions, as Rust takes it: a new one, one changed, or without a new one,
/// one deleted.
struct OwnChange: Encodable {
    var old: OwnAction?
    var new: Draft?
}

/// Where a change to the user's actions shows: what selects its row, and its category.
struct OwnSaved: Decodable {
    var row: String
    var category: String?
}

struct SavedAt: Decodable {
    var name: String
    var category: String?
    var app: String?
}

private struct Answer<T: Decodable>: Decodable {
    var ok: T?
    var error: String?
}

extension String: @retroactive Error {}

/// Reads an answer from Rust, of the form {"ok": …} or {"error": "…"}.
func answer<T: Decodable>(_ text: UnsafeMutablePointer<CChar>?, as type: T.Type) -> Result<T, String> {
    let decoder = JSONDecoder()
    decoder.keyDecodingStrategy = .convertFromSnakeCase
    guard let json = taken(text)?.data(using: .utf8),
          let read = try? decoder.decode(Answer<T>.self, from: json) else {
        return .failure("Gestos gave an answer that couldn't be read.")
    }
    if let error = read.error { return .failure(error) }
    guard let ok = read.ok else { return .failure("Gestos gave no answer.") }
    return .success(ok)
}

func encoded<T: Encodable>(_ value: T) -> String {
    let encoder = JSONEncoder()
    encoder.keyEncodingStrategy = .convertToSnakeCase
    return (try? encoder.encode(value)).flatMap { String(data: $0, encoding: .utf8) } ?? "{}"
}

func call<T: Decodable, I: Encodable>(_ function: (UnsafePointer<CChar>?) -> UnsafeMutablePointer<CChar>?, _ input: I, as type: T.Type) -> Result<T, String> {
    encoded(input).withCString { answer(function($0), as: type) }
}

// MARK: - Apps

/// The installed apps, by bundle ID and name, as the Applications folders have them, and the
/// folders in them, where browsers keep the web apps they install, like "Chrome Apps".
enum InstalledApps {
    static func find() -> [(String, String)] {
        let folders = ["/Applications", "/System/Applications",
                       (NSHomeDirectory() as NSString).appendingPathComponent("Applications")]
        var found: [String: String] = [:]
        // A name two apps have, like Calendar and the Calendar web app, is told apart by the
        // folder of the one in a folder of its own.
        var names: [String: Int] = [:]
        func add(_ url: URL, from folder: String?) {
            guard let id = Bundle(url: url)?.bundleIdentifier, found[id] == nil else { return }
            var name = FileManager.default.displayName(atPath: url.path).replacingOccurrences(of: ".app", with: "")
            if let folder { name += "\u{0}" + folder }
            found[id] = name
            names[name.components(separatedBy: "\u{0}")[0], default: 0] += 1
        }
        func contents(_ folder: URL) -> [URL] {
            (try? FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: [.isDirectoryKey])) ?? []
        }
        // Finder, and the system's other apps a person opens, which macOS keeps apart, as
        // Spotlight finds them.
        add(URL(fileURLWithPath: "/System/Library/CoreServices/Finder.app"), from: nil)
        for url in contents(URL(fileURLWithPath: "/System/Library/CoreServices/Applications")) where url.pathExtension == "app" {
            add(url, from: nil)
        }
        for folder in folders {
            for url in contents(URL(fileURLWithPath: folder)) {
                if url.pathExtension == "app" {
                    add(url, from: nil)
                } else if (try? url.resourceValues(forKeys: [.isDirectoryKey]).isDirectory) == true {
                    let inside = FileManager.default.displayName(atPath: url.path)
                    for app in contents(url) where app.pathExtension == "app" {
                        add(app, from: inside)
                    }
                }
            }
        }
        return found.map { id, name in
            let parts = name.components(separatedBy: "\u{0}")
            let shown = parts.count > 1 && names[parts[0], default: 0] > 1 ? "\(parts[0]) (\(parts[1]))" : parts[0]
            return (id, shown)
        }
        .sorted { $0.1.localizedStandardCompare($1.1) == .orderedAscending }
    }

    /// Tells Rust which apps there are, for the Apps category.
    static func share() {
        let pairs = find().map { [$0.0, $0.1] }
        encoded(pairs).withCString { gestos_set_apps($0) }
    }
}

func appName(_ bundleID: String) -> String {
    guard let url = NSWorkspace.shared.urlForApplication(withBundleIdentifier: bundleID) else { return bundleID }
    return FileManager.default.displayName(atPath: url.path).replacingOccurrences(of: ".app", with: "")
}

struct AppIcon: View {
    let bundleID: String
    var size: CGFloat = 20

    var body: some View {
        if let url = NSWorkspace.shared.urlForApplication(withBundleIdentifier: bundleID) {
            Image(nsImage: NSWorkspace.shared.icon(forFile: url.path))
                .resizable()
                .frame(width: size, height: size)
        } else {
            Image(systemName: "app.dashed")
                .font(.system(size: size * 0.8))
                .frame(width: size, height: size)
        }
    }
}

// MARK: - The window's state

enum Route: Hashable {
    case category(String)
    case app(String)
}

/// What the sidebar picks: the page of every gesture, a category's, by its key, like "Windows", or
/// Settings, last, apart from the categories, as on Linux.
enum SidebarItem: Hashable {
    case gestures
    case category(String)
    case settings

    /// As Settings is kept, apart from the categories' keys.
    private static let settingsKept = "#settings"
    /// Betas had a page for the wheels, which are changed from their category's now.
    private static let wheelsKept = "#action-wheels"

    /// As it's kept between launches: empty for "Your Gestures".
    var kept: String {
        switch self {
        case .gestures: return ""
        case .category(let category): return category
        case .settings: return Self.settingsKept
        }
    }

    init(kept: String) {
        switch kept {
        case "": self = .gestures
        case Self.settingsKept: self = .settings
        case Self.wheelsKept: self = .category("Wheels")
        default: self = .category(kept)
        }
    }
}

/// The sidebar, as Rust lists it.
struct SidebarContent: Decodable {
    struct Category: Decodable, Hashable {
        var category: String
        var name: String
        var symbol: String
        var count: Int
    }

    var all: Int
    var categories: [Category]
}

/// The Gestures window: its pages, what's being made, and the gesture deleted last, for Undo.
final class GesturesWindowModel: ObservableObject {
    static let shared = GesturesWindowModel()

    /// The page the sidebar picks, which the window opens on next time.
    @Published var selection: SidebarItem? = SidebarItem(kept: UserDefaults.standard.string(forKey: "page") ?? "") {
        didSet {
            guard selection != oldValue else { return }
            path = []
            pageSearch = ""
            if let selection { UserDefaults.standard.set(selection.kept, forKey: "page") }
        }
    }
    /// The pages open over the one the sidebar picks, like an app's over "Actions inside Apps",
    /// each with its own search, which starts empty on every page opened.
    @Published var path: [Route] = [] {
        didSet { if path != oldValue { pageSearch = "" } }
    }

    /// Whether the window is too narrow for the sidebar beside the page. They take turns then, as
    /// on Linux: the sidebar's list is a page of its own, which opens the page picked in it.
    @Published var narrow = false
    /// While the window is narrow, whether the list is in front, rather than the page.
    @Published var listShown = false

    /// Whether there's a page to go back to: an app's page's category, or the list, while the
    /// window is narrow.
    var canGoBack: Bool {
        !path.isEmpty || (narrow && !listShown)
    }

    /// Goes back a page, if there's one to go back to.
    @discardableResult
    func goBack() -> Bool {
        if !path.isEmpty {
            path.removeLast()
        } else if narrow && !listShown {
            listShown = true
        } else {
            return false
        }
        return true
    }

    /// Whether "Your Gestures" is in front, whose search is the window's, rather than a page's.
    var onGesturesPage: Bool {
        path.isEmpty && (selection ?? .gestures) == .gestures && !(narrow && listShown)
    }
    @Published var search = ""
    /// The search of the category's or app's page in front.
    @Published var pageSearch = ""
    /// Raised whenever gestures change, so every page reads itself again.
    @Published private(set) var revision = 0
    @Published var flow: Flow?
    @Published var deleted: (id: String, name: String)?
    /// The gesture just saved, which its page selects.
    @Published var selected: String?
    @Published var problem: String?
    /// Opens Settings, in the sidebar, as ⌘, does.
    func showSettings() {
        selection = .settings
        listShown = false
    }

    func changed() {
        revision += 1
    }

    /// Starts making a gesture from an action, by drawing it. A custom shortcut, a command or an
    /// advanced action is only made at first, and its own row then sets its gesture.
    func create(from option: OptionShown) {
        var draft = Draft.new(option: option, query: onGesturesPage ? search : "")
        // "Other Folder" opens the folder chosen first.
        if option.key == "open-folder" {
            guard let folder = chooseFolder() else { return }
            draft.detail = folder
            flow = drawOrOpen(draft)
            return
        }
        // One of an app's shortcuts, or an action already made, has its keys, command or steps.
        if option.detail == nil, option.key == "keypress" || draft.usesEditor {
            flow = .ownEditor(draft, nil)
        } else {
            flow = drawOrOpen(draft)
        }
    }

    /// Draws the new gesture, unless its action already has one in the same apps, as an action has
    /// one gesture: that one opens instead, as on Linux.
    func drawOrOpen(_ draft: Draft) -> Flow {
        if case .success(let existing?) = call(gestos_existing_gesture, draft, as: Shown?.self) {
            return editing(existing)
        }
        return .draw(draft)
    }

    /// A new gesture's drawing is set: it's saved at once. One very like another gesture is saved
    /// too, as "Draw Gesture" said so before it was set.
    func drawn(_ draft: Draft) {
        switch call(gestos_save_gesture, draft, as: SavedAt.self) {
        case .success(let at):
            saved(at, madeOnMainPage: draft.madeOnMainPage)
        case .failure(let problem):
            if draft.usesEditor {
                flow = .editor(draft)
            } else {
                flow = nil
                self.problem = problem
            }
        }
    }

    /// Opens "Run Command in Shell" and "Advanced Action" in the editor. Any other gesture only
    /// has its drawing, so "Draw Gesture" opens, with it, to draw a new one or delete it.
    func edit(_ gesture: Shown) {
        flow = editing(gesture)
    }

    private func editing(_ gesture: Shown) -> Flow {
        var draft = Draft.existing(gesture)
        guard draft.usesEditor else { return .redraw(draft) }
        // One named after its command or steps has no name to change, and is named after new ones.
        if !gesture.named { draft.name = "" }
        return .editor(draft)
    }

    /// Changes the name or the keys of a shortcut of the user's. Its gesture stays. One named after
    /// its keys, which its row then shows, has no name to change, and is named after the new ones.
    func changeShortcut(_ gesture: Shown) {
        var draft = Draft.existing(gesture)
        if gesture.keys != nil { draft.name = "" }
        flow = .ownEditor(draft, nil)
    }

    /// Adds, changes or deletes an action of the user's that has no gesture, and shows its row
    /// selected, on its category's page. What went wrong, if anything did.
    func changeOwn(_ change: OwnChange) -> String? {
        switch call(gestos_change_own, change, as: OwnSaved.self) {
        case .success(let saved):
            flow = nil
            if change.new?.madeOnMainPage == true { search = "" }
            // One for an app is made and changed on the app's page.
            if let category = saved.category, change.new?.apps.isEmpty == true, selection != .category(category) {
                open(category: category)
            }
            pageSearch = ""
            selected = saved.row
            changed()
            return nil
        case .failure(let problem):
            return problem
        }
    }

    /// Makes a wheel, and opens it to choose its actions.
    func newWheel() {
        switch call(gestos_change_wheels, WheelChange(kind: "add"), as: String.self) {
        case .success(let id):
            changed()
            flow = .wheel(id, isNew: true)
        case .failure(let problem):
            self.problem = problem
        }
    }

    /// Saves a gesture changed in "Draw Gesture" or "Set Shortcut".
    func redrawn(_ draft: Draft) {
        switch call(gestos_save_gesture, draft, as: SavedAt.self) {
        case .success(let at):
            saved(at, madeOnMainPage: false)
        case .failure(let problem):
            flow = nil
            self.problem = problem
        }
    }

    /// Deletes a gesture at once, offering to bring it back.
    func delete(_ id: String) {
        switch id.withCString({ answer(gestos_delete_gesture($0), as: String.self) }) {
        case .success(let name):
            deleted = (id, name)
            changed()
            let shown = id
            DispatchQueue.main.asyncAfter(deadline: .now() + 10) { [weak self] in
                if self?.deleted?.id == shown { self?.deleted = nil }
            }
        case .failure(let problem):
            self.problem = problem
        }
    }

    func undo() {
        guard let deleted else { return }
        self.deleted = nil
        switch deleted.id.withCString({ answer(gestos_restore_gesture($0), as: String.self) }) {
        case .success(let name):
            selected = name
            changed()
        case .failure(let problem):
            self.problem = problem
        }
    }

    /// Selects a gesture just saved on its page, as Linux does. One made from the search of "Your
    /// Gestures" is shown in its list there, which the search would hide, so it's cleared.
    func saved(_ at: SavedAt, madeOnMainPage: Bool) {
        flow = nil
        selected = at.name
        if madeOnMainPage {
            search = ""
        }
        changed()
    }

    /// Opens a category's page, picking it in the sidebar, and an app's page over it, if one is
    /// given.
    func open(category: String, app: String? = nil) {
        selection = .category(category)
        listShown = false
        if let app { path = [.app(app)] }
    }
}

/// What's open over the window while a gesture is made or changed.
enum Flow: Identifiable {
    case draw(Draft)
    /// A gesture with only its drawing, drawn again.
    case redraw(Draft)
    case editor(Draft)
    /// A shortcut, command or advanced action of the user's, without its drawing: a new one, one
    /// already made, or a shortcut that has a gesture, which the draft then is.
    case ownEditor(Draft, OwnAction?)
    /// An action wheel, by its ID, and whether it was just made.
    case wheel(String, isNew: Bool)
    /// The steps of an action template, by its ID.
    case template(String)

    var id: String {
        switch self {
        case .draw: return "draw"
        case .redraw: return "redraw"
        case .editor: return "editor"
        case .ownEditor: return "ownEditor"
        case .wheel: return "wheel"
        case .template: return "template"
        }
    }
}

// MARK: - The window

struct GesturesView: View {
    @ObservedObject private var model = GesturesWindowModel.shared
    @ObservedObject private var gestos = GestosModel.shared

    /// Whether gestures run, under the window's title, as the Linux app's header says: with the
    /// mouse, or with fingers on the trackpad. Settings turns them on and off.
    private var status: String {
        gestos.running || gestos.settings.trackpadFingers != 0 ? "Running" : "Stopped"
    }

    /// Below this width, the sidebar and the page take turns, as on Linux.
    private static let narrowWidth: CGFloat = 620

    /// The page the sidebar picks, with an app's page over its category's.
    private var pages: some View {
        NavigationStack(path: $model.path) {
            Group {
                switch model.selection ?? .gestures {
                case .gestures:
                    PageView(route: nil)
                        // The search of "Your Gestures" finds gestures and actions, as on Linux.
                        .searchable(text: $model.search, placement: .toolbar, prompt: "Search")
                case .category(let category):
                    PageView(route: .category(category))
                        // A category's page has its own search, which only looks in that page.
                        .searchable(text: $model.pageSearch, placement: .toolbar, prompt: "Search")
                        .id(category)
                case .settings:
                    // Without a search, as on Linux.
                    SettingsView()
                        .environmentObject(GestosModel.shared)
                        .navigationTitle("Settings")
                }
            }
            .navigationSubtitle(status)
            .navigationDestination(for: Route.self) { route in
                PageView(route: route)
                    // An app's page has its own search, which only looks in that page.
                    .searchable(text: $model.pageSearch, placement: .toolbar, prompt: "Search")
                    .navigationSubtitle(status)
                    // The window's own back button is the one, as on Linux.
                    .navigationBarBackButtonHidden(true)
            }
        }
    }

    var body: some View {
        Group {
            if !model.narrow {
                NavigationSplitView {
                    SidebarView(asPage: false)
                        .navigationSplitViewColumnWidth(min: 200, ideal: 220, max: 300)
                } detail: {
                    pages
                }
            } else if model.listShown {
                NavigationStack {
                    SidebarView(asPage: true)
                        .navigationTitle("Gestos")
                        .navigationSubtitle(status)
                }
            } else {
                pages
            }
        }
        .toolbar {
            // Always there, greyed out on the main page, as Mac apps keep theirs, so it never
            // appears beside the window's close button by surprise; and set a little apart from
            // that button, as System Settings sets its own.
            ToolbarItem(placement: .navigation) {
                HStack(spacing: 0) {
                    Color.clear.frame(width: 8, height: 1)
                    Button {
                        model.goBack()
                    } label: {
                        Label("Back", systemImage: "chevron.left")
                    }
                    .help("Back")
                    .disabled(!model.canGoBack)
                }
            }
        }
        .safeAreaInset(edge: .bottom) {
            if let deleted = model.deleted {
                UndoBar(name: deleted.name) { model.undo() }
            }
        }
        .sheet(item: $model.flow) { flow in
            FlowSheet(flow: flow)
        }
        .alert("Something Went Wrong", isPresented: Binding(get: { model.problem != nil }, set: { if !$0 { model.problem = nil } })) {
            Button("OK") { model.problem = nil }
        } message: {
            Text(model.problem ?? "")
        }

        .frame(minWidth: 360, minHeight: 480)
        .background {
            GeometryReader { geometry in
                Color.clear.onChange(of: geometry.size.width < Self.narrowWidth, initial: true) { _, isNarrow in
                    // Narrowed, the page shown stays, as on Linux, and Back goes to the list.
                    model.narrow = isNarrow
                    model.listShown = false
                }
            }
        }
        .onAppear {
            InstalledApps.share()
            model.changed()
            WindowKeys.install()
        }
        .onReceive(NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification)) { _ in
            // The file may have been changed in an editor meanwhile.
            DispatchQueue.main.async { model.changed() }
        }
    }
}

/// The Gestures window's keys, as the Linux app's: Back with Escape, ⌘[ (the Mac's Back, where
/// Linux has Alt+Left) or the mouse's back button; ⌘F for the search of the page in front, and typing
/// on a page goes to it. The menu bar Gestos has while a window is open has the others: ⌘, for
/// Settings, ⌘? for the Keyboard Shortcuts window and ⌘Q to quit. ⌘W closes a Gestos window.
enum WindowKeys {
    private static var monitor: Any?

    static func install() {
        guard monitor == nil else { return }
        monitor = NSEvent.addLocalMonitorForEvents(matching: [.keyDown, .otherMouseDown]) { event in
            handle(event) ? nil : event
        }
    }

    private static func handle(_ event: NSEvent) -> Bool {
        guard let window = event.window, window.isKeyWindow, window.attachedSheet == nil else { return false }
        let mods = event.modifierFlags.intersection([.command, .control, .option, .shift])
        // ⌘W closes any Gestos window, whether or not the menu bar's Close item is there.
        if event.type == .keyDown, mods == .command, event.keyCode == 13,
           window.identifier?.rawValue.hasPrefix("gestos.") == true {
            window.performClose(nil)
            return true
        }
        guard window.identifier?.rawValue == "gestos.Gestures" else { return false }
        let model = GesturesWindowModel.shared
        guard model.flow == nil else { return false }
        if event.type == .otherMouseDown {
            return event.buttonNumber == 3 && goBack()
        }
        switch (event.keyCode, mods) {
        case (53, []) where model.canGoBack, (33, .command):
            return goBack()
        case (3, .command):
            // Settings has no search, so ⌘F searches "Your Gestures", as on Linux.
            if model.selection == .settings { model.selection = .gestures }
            focusSearch(in: window, typing: nil)
            return true
        default:
            break
        }
        // Typing in Settings stays there, as it has no search.
        if model.selection == .settings && !(model.narrow && model.listShown) {
            return false
        }
        // Typing goes to the search of the page in front, unless something else takes text. The
        // list of a narrow window has no search.
        let typing = window.firstResponder is NSText || window.firstResponder is NSTextView
        if !typing, !(model.narrow && model.listShown), mods.subtracting(.shift).isEmpty,
           let characters = event.characters, let first = characters.unicodeScalars.first,
           !CharacterSet.controlCharacters.contains(first), first.value < 0xF700 {
            focusSearch(in: window, typing: characters)
            return true
        }
        return false
    }

    private static func goBack() -> Bool {
        GesturesWindowModel.shared.goBack()
    }

    private static func focusSearch(in window: NSWindow, typing: String?) {
        let model = GesturesWindowModel.shared
        if let typing {
            if model.onGesturesPage { model.search += typing } else { model.pageSearch += typing }
        }
        DispatchQueue.main.async {
            guard let item = window.toolbar?.items.compactMap({ $0 as? NSSearchToolbarItem }).first else { return }
            window.makeFirstResponder(item.searchField)
            // After what's typed, rather than selecting it, so the next key adds to it.
            let end = (item.searchField.stringValue as NSString).length
            item.searchField.currentEditor()?.selectedRange = NSRange(location: end, length: 0)
        }
    }
}

/// The Keyboard Shortcuts window, as the Linux app's: the shortcuts of Gestos's own windows.
struct ShortcutsView: View {
    private let general: [(String, String)] = [
        ("Search", "⌘F"),
        ("Settings", "⌘,"),
        ("Keyboard Shortcuts", "⌘?"),
        ("Close Window", "⌘W"),
    ]

    var body: some View {
        Form {
            Section("General") {
                ForEach(general, id: \.0) { name, keys in
                    LabeledContent(name) {
                        Text(keys).font(.body.monospaced()).foregroundStyle(.secondary)
                    }
                }
            }
        }
        .formStyle(.grouped)
        .frame(width: 340)
        .fixedSize(horizontal: false, vertical: true)
    }
}

/// Says a gesture was deleted, and brings it back, as Linux's toast does.
struct UndoBar: View {
    let name: String
    let undo: () -> Void

    var body: some View {
        HStack {
            Text("“\(name)” deleted")
            Spacer()
            Button("Undo", action: undo)
                .keyboardShortcut("z", modifiers: .command)
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 10)
        .background(.regularMaterial)
        .overlay(alignment: .top) { Divider() }
    }
}

struct FlowSheet: View {
    let flow: Flow
    @ObservedObject private var model = GesturesWindowModel.shared

    var body: some View {
        switch flow {
        case .draw(let draft):
            DrawSheet(name: draft.title, apps: draft.apps) { drawing in
                var draft = draft
                draft.points = drawing.points
                draft.held = drawing.held
                model.drawn(draft)
            } cancel: {
                model.flow = nil
            }
        case .redraw(let draft):
            DrawSheet(name: draft.title, apps: draft.apps, initial: Drawing(points: draft.points, held: draft.held),
                      except: draft.id, delete: {
                model.flow = nil
                if let id = draft.id { model.delete(id) }
            }) { drawing in
                var draft = draft
                draft.points = drawing.points
                draft.held = drawing.held
                model.redrawn(draft)
            } cancel: {
                model.flow = nil
            }
        case .editor(let draft):
            GestureEditor(draft: draft)
        case .ownEditor(let draft, let own):
            GestureEditor(draft: draft, withoutGesture: true, own: own)
        case .wheel(let id, let isNew):
            WheelSheet(id: id, isNew: isNew)
        case .template(let id):
            TemplateSheet(id: id)
        }
    }
}

// MARK: - Sidebar

/// "Your Gestures", then the categories, each with how many gestures are in it, as the Linux app's
/// sidebar lists them.
struct SidebarView: View {
    /// Whether it's the window's page, while the window is too narrow for it beside the page it
    /// picks: each row then opens its page, with an arrow, as rows that open a page have.
    let asPage: Bool
    @ObservedObject private var model = GesturesWindowModel.shared
    @State private var content: SidebarContent?

    var body: some View {
        List(selection: asPage ? nil : $model.selection) {
            row("Your Gestures", symbol: "hand.draw", count: content?.all ?? 0, item: .gestures)
            Section("Actions") {
                ForEach(content?.categories ?? [], id: \.self) { category in
                    row(category.name, symbol: category.symbol, count: category.count,
                        item: .category(category.category))
                }
            }
            // Last, apart from the actions, as on Linux.
            Section {
                row("Settings", symbol: "gearshape", count: 0, item: .settings)
            }
        }
        .onChange(of: model.revision) { _, _ in load() }
        .onAppear { load() }
    }

    @ViewBuilder
    private func row(_ name: String, symbol: String, count: Int, item: SidebarItem) -> some View {
        if asPage {
            Button {
                model.selection = item
                model.listShown = false
            } label: {
                HStack {
                    Label(name, systemImage: symbol)
                    Spacer()
                    if count > 0 {
                        Text("\(count)").foregroundStyle(.secondary)
                    }
                    Image(systemName: "chevron.right").foregroundStyle(.tertiary)
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .padding(.vertical, 4)
        } else {
            Label(name, systemImage: symbol)
                .badge(count)
                .tag(item)
        }
    }

    private func load() {
        DispatchQueue.main.async {
            guard case .success(let sidebar) = answer(gestos_sidebar(), as: SidebarContent.self) else { return }
            let first = content == nil
            content = sidebar
            // A category with nothing left in it, like one kept from before, opens "Your Gestures".
            // Not on the first reading, which may come before the apps are known.
            if !first, case .category(let category) = model.selection,
               !sidebar.categories.contains(where: { $0.category == category }) {
                model.selection = .gestures
            }
        }
    }
}

// MARK: - Pages

private struct PageRequest: Encodable {
    var category: String?
    var app: String?
    var query: String
}

struct PageView: View {
    let route: Route?
    @ObservedObject private var model = GesturesWindowModel.shared
    @State private var content: PageContent?

    var body: some View {
        ScrollViewReader { scroller in
            ScrollView {
                // Laid out as the Linux app's pages: one column in the middle, with a heading over
                // each list.
                Clamped(margin: 48) {
                    VStack(alignment: .leading, spacing: 0) {
                        if let content {
                            // The sidebar and the title name a category, so only an app's page has a
                            // heading, with its icon.
                            if case .app = route {
                                PageHeading(content: content)
                            }
                            if let noMatch = content.noMatch {
                                Text(noMatch)
                                    .foregroundStyle(.secondary)
                                    .padding(.top, 24)
                                    .padding(.bottom, 8)
                            }
                            ForEach(Array(content.sections.enumerated()), id: \.offset) { _, section in
                                BoxedList(heading: section.heading, minor: section.minor, items: section.rows) { row in
                                    if let gesture = row.gesture {
                                        GestureRow(gesture: gesture, inside: row.inside, selected: model.selected == gesture.name)
                                            .id(gesture.name)
                                    } else if let option = row.option {
                                        let selected = option.rowID != nil && option.rowID == model.selected
                                        OptionRow(option: option, apart: section.apart, selected: selected) { open(option) }
                                            .id(option.rowID)
                                    } else if row.readsMenus, case .app(let app) = route {
                                        MenusRow(app: app, name: content.title ?? "", read: content.menusRead == true)
                                    }
                                }
                                // A box with settings beside a row is narrower, so the button ends
                                // where the other boxes do.
                                .padding(.trailing, section.rows.contains(where: \.hasSettings) ? RowIconButton.besideWidth : 0)
                                .padding(.bottom, section.apart ? 16 : 24)
                            }
                        }
                    }
                    .padding(.top, 12)
                }
            }
            .overlay {
                if let empty = content?.empty, let title = empty.first ?? nil {
                    ContentUnavailableView(title, systemImage: "hand.draw", description: (empty.last ?? nil).map { Text($0) })
                }
            }
            .onChange(of: model.revision) { _, _ in load(scroller) }
            .onChange(of: model.search) { _, _ in if route == nil { load(scroller) } }
            .onChange(of: model.pageSearch) { _, _ in if route != nil { load(scroller) } }
            .onAppear {
                load(scroller)
                // Its menus are read again if it's running, and the page follows once they are.
                if case .app(let app) = route {
                    app.withCString { gestos_read_app_shortcuts($0, false) }
                }
            }
        }
        .navigationTitle(content?.title ?? "Gestures")
    }

    private func load(_ scroller: ScrollViewProxy) {
        let request: PageRequest
        switch route {
        case .category(let category): request = PageRequest(category: category, query: model.pageSearch)
        case .app(let app): request = PageRequest(app: app, query: model.pageSearch)
        case nil: request = PageRequest(query: model.search)
        }
        // Read after the page is laid out, as changing a list while it is isn't allowed.
        DispatchQueue.main.async {
            switch call(gestos_page, request, as: PageContent.self) {
            case .success(let page):
                content = page
                if let selected = model.selected {
                    DispatchQueue.main.async { withAnimation { scroller.scrollTo(selected, anchor: .center) } }
                }
            case .failure(let problem):
                model.problem = problem
            }
        }
    }

    /// A category opens its page, picking it in the sidebar, and an app its own, over "Actions
    /// inside Apps", as on Linux. Any other action makes a gesture.
    private func open(_ option: OptionShown) {
        model.selected = nil
        if option.key == "new-wheel" {
            model.newWheel()
        } else if let category = option.category {
            model.open(category: category)
        } else if option.opensPage, let app = option.app {
            if route == nil {
                model.open(category: "InsideApps", app: app)
            } else {
                model.path.append(.app(app))
            }
        } else {
            model.create(from: option)
        }
    }
}

/// Reads the shortcuts in an app's menus again, which change as the app does. An app that isn't
/// running is opened first, behind the Gestures window, as its menus only exist while it runs, and
/// read once it's made them, and again a little later, for apps slow to make them.
struct MenusRow: View {
    let app: String
    let name: String
    /// Whether they were ever read.
    let read: Bool
    @ObservedObject private var model = GesturesWindowModel.shared
    @State private var reading = false
    /// Whether the app runs, which says whether choosing the row opens it. Followed as apps open
    /// and quit.
    @State private var running = false

    private func checkRunning() {
        running = !NSRunningApplication.runningApplications(withBundleIdentifier: app).isEmpty
    }

    /// Says plainly when choosing it opens the app, as that's more than reading.
    private var title: String {
        if !running { return "Open \(name) and Read Its Menus" }
        return read ? "Read Shortcuts from Menus Again" : "Read Shortcuts from Menus"
    }

    private var subtitle: String? {
        running ? nil : "Opens behind this window"
    }

    var body: some View {
        Button(action: readMenus) {
            HStack(spacing: 12) {
                Image(systemName: running ? "arrow.clockwise" : "arrow.up.forward.app")
                    .frame(width: 16)
                    .foregroundStyle(Color.accentColor)
                VStack(alignment: .leading, spacing: 2) {
                    Text(title)
                    if let subtitle {
                        Text(subtitle)
                            .font(.callout)
                            .foregroundStyle(.secondary)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                if reading {
                    ProgressView().controlSize(.small)
                }
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 10)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .disabled(reading)
        // The page shows what was read, which ends the reading.
        .onChange(of: model.revision) { _, _ in reading = false }
        .onAppear(perform: checkRunning)
        .onReceive(NSWorkspace.shared.notificationCenter.publisher(for: NSWorkspace.didLaunchApplicationNotification)) { _ in checkRunning() }
        .onReceive(NSWorkspace.shared.notificationCenter.publisher(for: NSWorkspace.didTerminateApplicationNotification)) { _ in checkRunning() }
    }

    private func readMenus() {
        reading = true
        let read = { app.withCString { gestos_read_app_shortcuts($0, true) } }
        if running {
            read()
        } else if let url = NSWorkspace.shared.urlForApplication(withBundleIdentifier: app) {
            let configuration = NSWorkspace.OpenConfiguration()
            configuration.activates = false
            NSWorkspace.shared.openApplication(at: url, configuration: configuration) { _, _ in
                for delay in [1.5, 4.0, 8.0] {
                    DispatchQueue.main.asyncAfter(deadline: .now() + delay, execute: read)
                }
            }
        }
        // Back to a row to choose, if nothing was read meanwhile.
        DispatchQueue.main.asyncAfter(deadline: .now() + 10) { reading = false }
    }
}

/// At the top of a category's or an app's page, so it's plain which it is: its icon, large, with
/// its name.
struct PageHeading: View {
    let content: PageContent

    var body: some View {
        VStack(spacing: 6) {
            if let app = content.app {
                AppIcon(bundleID: app, size: 64)
            } else if let symbol = content.symbol {
                Image(systemName: symbol)
                    .font(.system(size: 52))
                    .foregroundStyle(.secondary)
                    .frame(height: 64)
            }
            if let title = content.title {
                Text(title)
                    .font(.title.bold())
                    .multilineTextAlignment(.center)
            }
        }
        .frame(maxWidth: .infinity)
        .padding(.bottom, 18)
    }
}

// MARK: - Rows

/// A small button in a row, with a symbol and no border.
struct RowIconButton: View {
    static let size: CGFloat = 28
    /// The room one takes beside a box, with the space between them.
    static let besideWidth = size + 8

    let symbol: String
    let label: String
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Image(systemName: symbol)
                .frame(width: Self.size, height: Self.size)
                .contentShape(Rectangle())
        }
        .buttonStyle(.borderless)
        .help(label)
        .accessibilityLabel(label)
    }
}

extension View {
    /// Puts the button that opens the settings of a row's action beside the row, out of its box,
    /// which leaves it the room.
    func settingsBeside(_ label: String, action: (() -> Void)?) -> some View {
        overlay(alignment: .trailing) {
            if let action {
                RowIconButton(symbol: "slider.horizontal.3", label: label, action: action)
                    .offset(x: RowIconButton.besideWidth)
            }
        }
    }
}

/// A gesture, as the Linux app's rows show one: its action's row, as tall as the others, with what
/// triggers it at the end, where a shortcut's keys would be: the keys to hold, small, then its
/// drawing, plain, in the text's colour.
struct GestureRow: View {
    let gesture: Shown
    /// The apps it works in, named after its title.
    var inside: String? = nil
    let selected: Bool
    @ObservedObject private var model = GesturesWindowModel.shared

    var body: some View {
        HStack(spacing: 0) {
            row
            // Edits the gesture, as the row itself does.
            RowIconButton(symbol: "pencil", label: "Edit Gesture", action: edit)
                .padding(.trailing, 10)
        }
        .background(selected ? Color.accentColor.opacity(0.12) : .clear)
        .settingsBeside(settingsLabel, action: settings)
        .contextMenu {
            Button("Delete Gesture", role: .destructive) { model.delete(gesture.id) }
        }
    }

    private func edit() {
        model.selected = nil
        model.edit(gesture)
    }

    private var settingsLabel: String {
        gesture.wheel != nil ? "Edit Wheel" : gesture.template != nil ? "Customize Action" : "Change Shortcut"
    }

    /// Opens the settings of its action, where it has some: an action wheel's, an action
    /// template's steps, or a custom shortcut's keys.
    private var settings: (() -> Void)? {
        if let wheel = gesture.wheel {
            return { model.flow = .wheel(wheel, isNew: false) }
        }
        if let template = gesture.template {
            return { model.flow = .template(template) }
        }
        return gesture.ownShortcut ? { model.changeShortcut(gesture) } : nil
    }

    private var row: some View {
        Button(action: edit) {
            // As far from the icon as an action's row has its name, so the names line up.
            HStack(spacing: 12) {
                // A custom shortcut shows its keys instead, unless it's for one app, whose icon it
                // shows beside them.
                if gesture.keys == nil || gesture.app != nil {
                    Group {
                        if let app = gesture.app {
                            AppIcon(bundleID: app, size: 16)
                        } else {
                            Image(systemName: gesture.symbol)
                                // In shades, so a window layout's other windows show apart.
                                .symbolRenderingMode(.hierarchical)
                                .foregroundStyle(.secondary)
                        }
                    }
                    .frame(width: 16)
                }
                HStack(spacing: 6) {
                    Text(gesture.keys ?? gesture.title)
                        .lineLimit(1)
                        .layoutPriority(1)
                    if let inside {
                        Text("· \(inside)")
                            .foregroundStyle(.secondary)
                            .lineLimit(1)
                            .truncationMode(.tail)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.vertical, 12)
                if !gesture.worksHere {
                    Image(systemName: "exclamationmark.triangle")
                        .foregroundStyle(.yellow)
                        .help("This action doesn't work on macOS.")
                }
                if !gesture.held.label.isEmpty {
                    Text(gesture.held.label)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
                // Wide enough for any drawing as tall as the row, and close to the pencil after it.
                GestureShape(points: gesture.points, inRow: true)
                    .frame(width: 48)
                    .padding(.vertical, 4)
            }
            .padding(.leading, 16)
            .padding(.trailing, 8)
            .frame(maxHeight: 44)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(gesture.title)
        .accessibilityHint("Edit the gesture")
    }
}

/// An action without a gesture, a category or an app, as the Linux app's rows: its icon and name.
/// An action ends in an ellipsis, as it opens the editor, which asks for the gesture first, and in
/// a pencil, or a plus where it makes something new. A
/// category or an app opens a page, so it ends in a chevron, after how many gestures it has.
struct OptionRow: View {
    let option: OptionShown
    let apart: Bool
    let selected: Bool
    let open: () -> Void

    private var title: String {
        option.opensPage || option.name.hasSuffix("…") ? option.name : option.name + "…"
    }

    var body: some View {
        HStack(spacing: 0) {
            row
            // Does what the row does, as in the gestures' rows. Rows that open a page have a
            // chevron instead.
            if !option.opensPage {
                RowIconButton(symbol: option.createsNew ? "plus" : "pencil",
                              label: option.createsNew ? "Create New" : "Set Gesture", action: open)
                    .padding(.trailing, 10)
            }
        }
        .background(selected ? Color.accentColor.opacity(0.12) : .clear)
        .settingsBeside(settingsLabel, action: settings)
    }

    private var settingsLabel: String {
        if option.wheel != nil { return "Edit Wheel" }
        if option.template != nil { return "Customize Action" }
        return option.key == "keypress" ? "Change Shortcut" : "Edit Action"
    }

    private var settings: (() -> Void)? {
        let flow = option.wheel.map { Flow.wheel($0, isNew: false) } ?? option.template.map { Flow.template($0) }
            ?? option.own.map { own in
                Flow.ownEditor(Draft.new(option: option, query: ""), own)
            }
        return flow.map { flow in { GesturesWindowModel.shared.flow = flow } }
    }

    private var row: some View {
        Button(action: open) {
            HStack(spacing: 12) {
                if let app = option.app {
                    AppIcon(bundleID: app, size: 16)
                } else {
                    Image(systemName: option.symbol)
                        // In shades, so a window layout's other windows show apart.
                        .symbolRenderingMode(.hierarchical)
                        .frame(width: 16)
                        .foregroundStyle(apart ? Color.accentColor : .secondary)
                }
                Text(title)
                    .lineLimit(1)
                    .truncationMode(.tail)
                    .frame(maxWidth: .infinity, alignment: .leading)
                if let keys = option.keys {
                    Text(keys).foregroundStyle(.secondary)
                }
                if option.opensPage {
                    // Where gestures are disabled, that's what matters about it, rather than how
                    // many it has.
                    if option.paused {
                        Text("Paused").foregroundStyle(.secondary)
                    } else if option.count > 0 {
                        Text("\(option.count)").foregroundStyle(.secondary)
                    }
                    Image(systemName: "chevron.right")
                        .font(.footnote)
                        .foregroundStyle(.tertiary)
                }
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 12)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }
}

/// A gesture's path, as the Linux app draws it (`draw_gesture_path` in components.rs): in curves
/// through its points, with its sharp corners kept, scaled to fit its frame and centered, with an
/// arrowhead at its end, pointing the way it was drawn. In a row it's thinner and fills more of its
/// room, in the text's colour; elsewhere it's larger, in the accent colour.
struct GestureShape: View {
    let points: [[Double]]
    var inRow = false

    var body: some View {
        Canvas { context, size in
            let path = points.map { CGPoint(x: $0[0], y: $0[1]) }
            guard path.count >= 2 else { return }
            let xs = path.map(\.x), ys = path.map(\.y)
            let (minX, maxX, minY, maxY) = (xs.min()!, xs.max()!, ys.min()!, ys.max()!)
            let largest = max(maxX - minX, maxY - minY)
            let fill = inRow ? 0.8 : 0.62
            let scale = largest > 1 ? min(size.width, size.height) * fill / largest : 1
            let middle = CGPoint(x: (minX + maxX) / 2, y: (minY + maxY) / 2)
            let place = { (p: CGPoint) in
                CGPoint(x: size.width / 2 + (p.x - middle.x) * scale, y: size.height / 2 + (p.y - middle.y) * scale)
            }
            let thin: CGFloat = inRow ? 0.5 : 1
            let ink = inRow ? Color.primary.opacity(0.7) : Color.accentColor.opacity(0.9)
            let tipInk = inRow ? Color.primary.opacity(0.7) : Color.accentColor

            var line = Path()
            line.move(to: place(path[0]))
            for curve in smoothCurves(path) {
                line.addCurve(to: place(curve.to), control1: place(curve.control1), control2: place(curve.control2))
            }
            context.stroke(line, with: .color(ink), style: StrokeStyle(lineWidth: 4 * thin, lineCap: .round, lineJoin: .round))

            // The arrowhead, pointing from the last point a few pixels back from the end, as the
            // last points are often on top of each other where the drawing stopped. Only a drawing
            // that never moved that far has a dot.
            let end = place(path[path.count - 1])
            let before = path.reversed().map(place).first { hypot($0.x - end.x, $0.y - end.y) >= 3 } ?? end
            let (dx, dy) = (end.x - before.x, end.y - before.y)
            if (dx * dx + dy * dy).squareRoot() > 0.001 {
                let angle = atan2(dy, dx)
                let (length, halfWidth) = (12 * thin, 5 * thin)
                let across = angle + .pi / 2
                var arrow = Path()
                arrow.move(to: CGPoint(x: end.x + length * cos(angle), y: end.y + length * sin(angle)))
                arrow.addLine(to: CGPoint(x: end.x + halfWidth * cos(across), y: end.y + halfWidth * sin(across)))
                arrow.addLine(to: CGPoint(x: end.x - halfWidth * cos(across), y: end.y - halfWidth * sin(across)))
                arrow.closeSubpath()
                context.fill(arrow, with: .color(tipInk))
            } else {
                let radius = 5 * thin
                context.fill(Path(ellipseIn: CGRect(x: end.x - radius, y: end.y - radius, width: radius * 2, height: radius * 2)),
                             with: .color(tipInk))
            }
        }
        .accessibilityHidden(true)
    }
}

/// One curve of a path, from where the last one ended.
struct PathCurve {
    var control1: CGPoint
    var control2: CGPoint
    var to: CGPoint
}

/// A drawn path made into curves, as a hand would have drawn it, keeping its sharp turns as
/// corners, as the Linux app shows it (`smooth` in src/smooth.rs, which this follows). Points too
/// close to the one before are left out, as their direction is only jitter.
func smoothCurves(_ points: [CGPoint]) -> [PathCurve] {
    let cornerDegrees = 50.0
    var kept: [CGPoint] = []
    for point in points {
        if let last = kept.last, hypot(point.x - last.x, point.y - last.y) <= 0.5 { continue }
        kept.append(point)
    }
    func turnDegrees(_ before: CGPoint, _ at: CGPoint, _ after: CGPoint) -> Double {
        let incoming = atan2(at.y - before.y, at.x - before.x)
        let outgoing = atan2(after.y - at.y, after.x - at.x)
        var turn = (outgoing - incoming) * 180 / .pi
        turn = turn.truncatingRemainder(dividingBy: 360)
        if turn < 0 { turn += 360 }
        return min(turn, 360 - turn)
    }
    func isCorner(_ i: Int) -> Bool {
        i == 0 || i + 1 >= kept.count || turnDegrees(kept[i - 1], kept[i], kept[i + 1]) >= cornerDegrees
    }
    guard kept.count >= 2 else { return [] }
    return (0..<(kept.count - 1)).map { i in
        let (from, to) = (kept[i], kept[i + 1])
        // Where the curve heads at each end: along the line through its neighbors, or at a corner
        // or an end, straight along this piece, so the corner stays sharp.
        let before = isCorner(i) ? from : kept[i - 1]
        let after = isCorner(i + 1) ? to : kept[i + 2]
        return PathCurve(
            control1: CGPoint(x: from.x + (to.x - before.x) / 6, y: from.y + (to.y - before.y) / 6),
            control2: CGPoint(x: to.x - (after.x - from.x) / 6, y: to.y - (after.y - from.y) / 6),
            to: to)
    }
}

/// A drawing with the keys to hold and the apps it's for in its corner, as they're one gesture
/// with its shape.
struct DrawingThumbnail: View {
    let points: [[Double]]
    let held: HeldKeys
    let apps: [String]

    var body: some View {
        // As on Linux: in the top-left corner, with the path drawn below them, so they don't hide
        // it.
        ZStack(alignment: .topLeading) {
            GestureShape(points: points)
                .padding(.top, apps.isEmpty ? (held.label.isEmpty ? 0 : 16) : 20)
            HStack(spacing: 2) {
                if !held.label.isEmpty {
                    Text(held.label)
                        .font(.caption2.monospaced())
                        .padding(.horizontal, 3)
                        .background(.quaternary, in: RoundedRectangle(cornerRadius: 3))
                }
                ForEach(apps.prefix(3), id: \.self) { app in
                    AppIcon(bundleID: app, size: 12)
                }
            }
        }
    }
}
