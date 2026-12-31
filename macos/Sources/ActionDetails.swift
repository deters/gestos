// The details of an action, which its row opens: its gesture, drawn by clicking it, its name, which
// can be changed if the user made it, and its settings, if it has any. Every change is saved as it's
// made. Drawing, recording keys and the other settings each have a window of their own over it.

import SwiftUI

/// The action whose details are open, with its gesture, if it has one.
struct ActionDetails {
    var draft: Draft
    /// Whether the user made it, so its name and what it does can be changed, and it can be deleted.
    var own: Bool
    /// The action wheel it opens, and the action template it runs, if it does.
    var wheel: String?
    var template: String?

    init(gesture: Shown) {
        draft = Draft.existing(gesture)
        let info = draft.info
        // One named after its keys, command or steps has no name of its own.
        if info?.ownName == true, !gesture.named { draft.name = "" }
        own = gesture.ownShortcut || info?.usesEditor == true
        wheel = gesture.wheel
        template = gesture.template
    }

    init(draft: Draft, option: OptionShown) {
        self.draft = draft
        own = option.own != nil
        wheel = option.wheel
        template = option.template
    }

    /// Whether its gesture is all there is to change, so that it's drawn without the details.
    var onlyDraws: Bool {
        !own && wheel == nil && template == nil && draft.info?.worksHere != false
    }
}

struct DetailsSheet: View {
    /// What's shown, and changed.
    @State private var draft: Draft
    /// It as it was saved last.
    @State private var saved: Draft
    private let own: Bool
    private let wheel: String?
    private let template: String?

    @ObservedObject private var model = GesturesWindowModel.shared
    @State private var info: OptionInfo?
    /// The action wheel it opens, if it's one the user made, and its name as it's typed.
    @State private var ownWheel: WheelPage?
    @State private var wheelName = ""
    @State private var opened: Opened?
    @State private var removingWheel = false
    @State private var problem: String?
    /// The gesture cleared here, which Undo doesn't bring back once another is drawn.
    @State private var cleared: String?
    @FocusState private var naming: Bool

    /// The window open over it.
    private enum Opened: String, Identifiable {
        case keys, command, steps, wheel, template
        var id: String { rawValue }
    }

    init(details: ActionDetails) {
        _draft = State(initialValue: details.draft)
        _saved = State(initialValue: details.draft)
        own = details.own
        wheel = details.wheel
        template = details.template
    }

    private var hasGesture: Bool { draft.id != nil }

    private var title: String {
        own && !draft.name.isEmpty ? draft.name : info?.defaultName ?? ""
    }

    /// The keys it presses, if it presses any.
    private var keys: String? {
        if info?.detail == "keys" { return draft.detail }
        let standard = "keypress "
        return draft.option.hasPrefix(standard) ? String(draft.option.dropFirst(standard.count)) : nil
    }

    /// Whether its name can be changed. One that can't is only in the title.
    private var hasName: Bool { own || ownWheel != nil }

    /// The keys to show in a row: the user's, which can be changed, or others the title doesn't say.
    private var shownKeys: String? {
        guard let keys, !keys.isEmpty, own || !title.contains(shortcutLabel(keys)) else { return nil }
        return keys
    }

    private var hasSettings: Bool {
        shownKeys != nil || info?.detail == "command" || info?.detail == "steps" || wheel != nil || template != nil
    }

    var body: some View {
        VStack(spacing: 16) {
            Text(title).font(.headline).lineLimit(1).truncationMode(.middle)
            gestureButton
            if hasName || hasSettings || !draft.apps.isEmpty {
                Boxed {
                    if hasName { nameRow }
                    if hasName && hasSettings { RowDivider() }
                    settings
                    if !draft.apps.isEmpty {
                        if hasName || hasSettings { RowDivider() }
                        SettingsRow(title: "Works in") {
                            ForEach(draft.apps, id: \.self) { app in
                                AppIcon(bundleID: app, size: 16)
                                Text(appName(app)).foregroundStyle(.secondary).lineLimit(1)
                            }
                        }
                    }
                }
            }
            if info?.worksHere == false {
                Text("This action doesn't work on macOS.").foregroundStyle(.secondary)
            }
            if let problem {
                Label(problem, systemImage: "exclamationmark.circle")
                    .foregroundStyle(.red)
                    .fixedSize(horizontal: false, vertical: true)
            }
            HStack(spacing: 12) {
                if hasGesture {
                    Button("Clear Gesture", action: clear)
                }
                if own || ownWheel != nil {
                    Button(ownWheel != nil ? "Delete Wheel" : "Delete", role: .destructive, action: delete)
                }
                Spacer()
                Button("Done", action: done).keyboardShortcut(.defaultAction)
            }
        }
        .padding(20)
        .frame(width: 440)
        // Escape closes it too, as every change is saved as it's made, but not a name being typed.
        .interactiveDismissDisabled()
        .onExitCommand {
            draft = saved
            wheelName = ownWheel?.name ?? ""
            model.flow = nil
        }
        .onAppear {
            refresh()
            loadWheel()
        }
        .onChange(of: draft) { _, _ in refresh() }
        .onChange(of: naming) { _, isNaming in
            if !isNaming { saveName() }
        }
        .sheet(item: $opened) { window($0) }
        .confirmationDialog("Delete the wheel \u{201c}\(ownWheel?.name ?? "")\u{201d}?", isPresented: $removingWheel) {
            Button("Delete", role: .destructive, action: removeWheel)
        } message: {
            Text("Its gesture is deleted too. Slots of other wheels that open it become empty.")
        }
    }

    // MARK: What it shows

    /// The gesture, large, or room for one. Clicking it draws it.
    private var gestureButton: some View {
        Button(action: draw) {
            VStack(spacing: 6) {
                if hasGesture {
                    DrawingThumbnail(points: draft.points, held: draft.held, apps: [])
                        .frame(maxWidth: .infinity)
                    Text("Click to draw again").font(.callout).foregroundStyle(.secondary)
                } else {
                    Image(systemName: "hand.draw").font(.system(size: 28)).foregroundStyle(Color.accentColor)
                    Text("Click to draw a gesture")
                }
            }
            .padding(12)
            .frame(maxWidth: .infinity)
            .frame(height: 160)
            .background {
                let shape = RoundedRectangle(cornerRadius: 10)
                if hasGesture {
                    shape.fill(Color(nsColor: .controlBackgroundColor))
                    shape.strokeBorder(Color(nsColor: .separatorColor))
                } else {
                    shape.strokeBorder(Color.secondary.opacity(0.5), style: StrokeStyle(lineWidth: 1.5, dash: [5, 4]))
                }
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(hasGesture ? "Draw the gesture again" : "Draw Gesture")
    }

    @ViewBuilder private var nameRow: some View {
        SettingsRow(title: "Name") {
            if own {
                nameField($draft.name, prompt: info?.defaultName ?? "")
            } else {
                nameField($wheelName, prompt: "")
            }
        }
    }

    private func nameField(_ name: Binding<String>, prompt: String) -> some View {
        TextField("Name", text: name, prompt: Text(prompt))
            .labelsHidden()
            .focused($naming)
            .frame(maxWidth: 260)
    }

    /// What the action has to set, each opened by a button, or only told, for keys that aren't the
    /// user's.
    @ViewBuilder private var settings: some View {
        if let keys = shownKeys {
            SettingsRow(title: "Shortcut") {
                if own {
                    Button(shortcutLabel(keys)) { opened = .keys }.help("Set Shortcut")
                } else {
                    Text(shortcutLabel(keys)).foregroundStyle(.secondary)
                }
            }
        }
        if info?.detail == "command" {
            SettingsRow(title: "Command") {
                Text(draft.detail)
                    .font(.body.monospaced())
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
                    .truncationMode(.tail)
                Button("Edit Command…") { opened = .command }
            }
        }
        if info?.detail == "steps" {
            SettingsRow(title: "Steps") {
                Button("Edit Steps…") { opened = .steps }
            }
        }
        if wheel != nil {
            SettingsRow(title: "Slots") {
                Button("Edit Wheel…") { opened = .wheel }
            }
        }
        if template != nil {
            SettingsRow(title: "Steps") {
                Button("Customize Steps…") { opened = .template }
            }
        }
    }

    private func draw() {
        DrawLayer.open(name: title, draft: draft) { drawing in
            change {
                $0.points = drawing.points
                $0.held = drawing.held
            }
        }
    }

    @ViewBuilder private func window(_ which: Opened) -> some View {
        let close = { opened = nil }
        switch which {
        case .keys:
            ShortcutSheet(title: title, keys: draft.detail, notice: { keys in
                keys == draft.detail ? nil : shortcutInUse(keys, by: draft.id)
            }) { keys in
                close()
                change { $0.detail = keys }
            } cancel: {
                close()
            }
        case .command:
            CommandSheet(command: draft.detail, variables: draft.variables) { command, variables in
                close()
                change {
                    $0.detail = command
                    $0.variables = variables
                }
            } cancel: {
                close()
            }
        case .steps:
            StepsSheet(steps: draft.detail) { steps in
                close()
                change { $0.detail = steps }
            } cancel: {
                close()
            }
        case .wheel:
            if let wheel {
                WheelSheet(id: wheel, isNew: false, close: close)
            }
        case .template:
            if let template {
                TemplateSheet(id: template, close: close)
            }
        }
    }

    // MARK: What it changes

    private func refresh() {
        info = draft.info
    }

    private func loadWheel() {
        guard let wheel, let page = WheelPage.find(wheel), !page.builtIn else { return }
        ownWheel = page
        wheelName = page.name
    }

    /// Changes what isn't its name, and saves it. If it can't be saved, only the name typed stays.
    private func change(_ make: (inout Draft) -> Void) {
        make(&draft)
        if !save() {
            let typed = draft.name
            draft = saved
            draft.name = typed
        }
    }

    /// Saves what changed: the gesture, or the action itself, while it has none. Whether it could.
    @discardableResult
    private func save() -> Bool {
        guard draft != saved else {
            problem = nil
            return true
        }
        problem = draft.points.isEmpty ? model.keepOwn(OwnChange(old: own ? saved : nil, new: draft), then: show)
            : keepGesture()
        return problem == nil
    }

    private func keepGesture() -> String? {
        let isNew = draft.id == nil
        switch call(gestos_save_gesture, draft, as: SavedAt.self) {
        case .success(let at):
            // As it's kept, with its ID.
            if let kept = Draft.kept(draft) { show(kept) }
            if isNew, model.deleted?.id == cleared { model.deleted = nil }
            model.saved(at, madeOnMainPage: isNew && draft.madeOnMainPage)
            return nil
        case .failure(let problem):
            return problem
        }
    }

    /// Shows the action as it was saved.
    private func show(_ kept: Draft) {
        var kept = kept
        kept.madeOnMainPage = draft.madeOnMainPage
        draft = kept
        saved = kept
        refresh()
    }

    /// Saves the name typed. Whether it could.
    @discardableResult
    private func saveName() -> Bool {
        guard let wheel, let page = ownWheel else { return save() }
        guard wheelName != page.name else { return true }
        switch call(gestos_change_wheels, WheelChange(kind: "rename", wheel: wheel, name: wheelName), as: String.self) {
        case .success:
            problem = nil
            loadWheel()
            refresh()
            model.changed()
            return true
        case .failure(let failure):
            problem = failure
            return false
        }
    }

    private func done() {
        if saveName() { model.flow = nil }
    }

    /// Deletes the gesture, which can be undone, and leaves the action, which can have another.
    private func clear() {
        guard saveName(), let id = draft.id else { return }
        var action = draft
        action.id = nil
        action.points = []
        action.held = HeldKeys()
        problem = model.delete(id)
        guard problem == nil else { return }
        cleared = id
        // An action the user made is kept even if it was only in its gesture until now.
        if own {
            problem = model.keepOwn(OwnChange(new: action), then: show)
        } else {
            action.name = ""
            show(action)
        }
    }

    /// Deletes an action the user made, and its gesture, which can be undone.
    private func delete() {
        if ownWheel != nil {
            removingWheel = true
            return
        }
        if let id = saved.id {
            problem = model.delete(id)
            guard problem == nil else { return }
        }
        problem = model.changeOwn(OwnChange(old: saved))
    }

    private func removeWheel() {
        guard let wheel else { return }
        if case .failure(let failure) = call(gestos_change_wheels, WheelChange(kind: "remove", wheel: wheel), as: String.self) {
            problem = failure
            return
        }
        // Without Undo, as the wheel it would open is gone.
        if let id = saved.id {
            problem = model.delete(id)
            model.deleted = nil
        }
        model.changed()
        if problem == nil { model.flow = nil }
    }
}

/// "Edit Steps": what an advanced action does.
struct StepsSheet: View {
    @State var steps: String
    let set: (String) -> Void
    let cancel: () -> Void

    var body: some View {
        VStack(spacing: 0) {
            Text("Edit Steps").font(.headline).padding(.top, 16)
            ScrollView {
                Clamped {
                    StepsEditor(text: $steps)
                        .padding(.vertical, 18)
                }
            }
            Divider()
            HStack {
                Spacer()
                Button("Cancel", role: .cancel, action: cancel)
                    .keyboardShortcut(.cancelAction)
                Button("Set") { set(steps) }
                    .keyboardShortcut(.defaultAction)
                    .disabled(Steps.read(steps).isEmpty)
            }
            .padding()
        }
        .frame(width: 600)
        .frame(minHeight: 360, idealHeight: 480)
    }
}
