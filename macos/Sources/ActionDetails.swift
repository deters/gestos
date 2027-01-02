// The details of an action, which its row opens, all in one window, as an action wheel's are: its
// name, if the user made it, and its gesture, small, in a box at the top, with what else it has to
// set; then, for a wheel, a custom shortcut, a command or an advanced action, what it does, large
// in the middle, changed in place; and at the bottom, Delete and Done. Every change is saved as
// it's made. A new shortcut, command or advanced action opens the same window, and is kept once it
// does something.

import SwiftUI

/// The action whose details are open, with its gesture, if it has one.
struct ActionDetails {
    var draft: Draft
    /// Whether the user made it, so its name and what it does can be changed, and it can be deleted.
    var own: Bool
    /// The action wheel it opens, and the action template it runs, if it does.
    var wheel: String?
    var template: String?
    /// Whether it opens a wheel just made, which isn't kept if it's closed as it was made.
    var isNewWheel = false
    /// Whether it's a shortcut, command or advanced action of the user's that isn't kept yet.
    var isNewOwn = false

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

    /// For a wheel just made, by its ID, which has no gesture yet.
    init(newWheel id: String) {
        draft = Draft(option: "action-wheel \(id)")
        own = false
        wheel = id
        template = nil
        isNewWheel = true
    }

    /// For a new shortcut, command or advanced action of the user's, which is filled in here.
    init(newOwn draft: Draft) {
        self.draft = draft
        own = true
        wheel = nil
        template = nil
        isNewOwn = true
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
    private let isNewWheel: Bool
    /// Whether the action is kept: false for a new one of the user's, until it does something.
    @State private var isKept: Bool

    @ObservedObject private var model = GesturesWindowModel.shared
    @State private var info: OptionInfo?
    /// The action wheel it opens, with its slots, and the same if it's one the user made, with its
    /// name as it's typed.
    @State private var wheelPage: WheelPage?
    @State private var ownWheel: WheelPage?
    @State private var wheelName = ""
    /// The name a new wheel was made with.
    @State private var firstWheelName: String?
    /// The wheel's slot whose action is being chosen.
    @State private var picking: Int?
    /// Whether new keys for a custom shortcut are being recorded.
    @State private var recordingKeys = false
    /// A command, or the steps of an advanced action, as they're written, saved a moment after.
    @State private var commandText: String
    @State private var commandVariables: Bool
    @State private var stepsText: String
    @StateObject private var inserter = VariableInserter()
    @State private var customizing = false
    @State private var removingWheel = false
    @State private var problem: String?
    /// The gesture cleared here, which Undo doesn't bring back once another is drawn.
    @State private var cleared: String?
    @FocusState private var naming: Bool

    init(details: ActionDetails) {
        _draft = State(initialValue: details.draft)
        _saved = State(initialValue: details.draft)
        own = details.own
        wheel = details.wheel
        template = details.template
        isNewWheel = details.isNewWheel
        _isKept = State(initialValue: !details.isNewOwn)
        _commandText = State(initialValue: details.draft.detail)
        _commandVariables = State(initialValue: details.draft.variables)
        _stepsText = State(initialValue: details.draft.detail)
    }

    /// What an action of the user's does, which is shown large in the middle.
    private enum Kind {
        case keys, command, steps
    }

    private var kind: Kind? {
        guard own, wheel == nil else { return nil }
        switch info?.detail {
        case "keys": return .keys
        case "command": return .command
        case "steps": return .steps
        default: return nil
        }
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

    /// Keys that aren't the user's, which are only told in a row, when the title doesn't say them.
    private var shownKeys: String? {
        guard !own, let keys, !keys.isEmpty, !title.contains(shortcutLabel(keys)) else { return nil }
        return keys
    }

    /// Why its gesture can't be drawn yet: a new action of the user's has to do something first.
    private var notReadyToDraw: String? {
        isKept ? nil : info?.missingInAction
    }

    var body: some View {
        VStack(spacing: 14) {
            Text(wheelPage?.title ?? title).font(.headline).lineLimit(1).truncationMode(.middle)
            Boxed {
                if hasName {
                    nameRow
                    RowDivider()
                }
                SettingsRow(title: "Gesture") { gestureControls }
                if let keys = shownKeys {
                    RowDivider()
                    SettingsRow(title: "Shortcut") {
                        Text(shortcutLabel(keys)).foregroundStyle(.secondary)
                    }
                }
                if template != nil {
                    RowDivider()
                    SettingsRow(title: "Steps") {
                        Button("Customize Steps…") { customizing = true }
                    }
                }
                if !draft.apps.isEmpty {
                    RowDivider()
                    SettingsRow(title: "Works in") {
                        ForEach(draft.apps, id: \.self) { app in
                            AppIcon(bundleID: app, size: 16)
                            Text(appName(app)).foregroundStyle(.secondary).lineLimit(1)
                        }
                    }
                }
            }
            middle
            if info?.worksHere == false {
                Text("This action doesn't work on macOS.").foregroundStyle(.secondary)
            }
            if let problem {
                Label(problem, systemImage: "exclamationmark.circle")
                    .foregroundStyle(.red)
                    .fixedSize(horizontal: false, vertical: true)
            }
            HStack(spacing: 12) {
                if let wheelPage, wheelPage.builtIn {
                    Button("Restore Wheel") { changeWheel(WheelChange(kind: "restore_wheel", wheel: wheel)) }
                        .disabled(!wheelPage.changed)
                        .help("Make every slot do what Gestos has there")
                } else if ownWheel != nil {
                    Button("Delete Wheel", role: .destructive, action: delete)
                } else if own && isKept {
                    Button(deleteLabel, role: .destructive, action: delete)
                }
                Spacer()
                Button("Done", action: done).keyboardShortcut(.defaultAction)
            }
        }
        .padding(20)
        .frame(width: 600)
        // Escape closes it too, as every change is saved as it's made, but not a name being typed.
        .interactiveDismissDisabled()
        .onExitCommand {
            draft.name = saved.name
            wheelName = ownWheel?.name ?? ""
            commitPending()
            finish()
        }
        .onAppear {
            refresh()
            loadWheel()
            // A new custom shortcut starts by recording its keys.
            if !isKept, kind == .keys, draft.detail.isEmpty { recordingKeys = true }
        }
        .onChange(of: draft) { _, _ in refresh() }
        .onChange(of: naming) { _, isNaming in
            if isNaming {
                recordingKeys = false
            } else {
                saveName()
            }
        }
        // What's written is saved once the typing stops for a moment.
        .task(id: stepsText) {
            guard (try? await Task.sleep(nanoseconds: 600_000_000)) != nil else { return }
            commitSteps()
        }
        .task(id: "\(commandVariables) \(commandText)") {
            guard (try? await Task.sleep(nanoseconds: 600_000_000)) != nil else { return }
            commitCommand()
        }
        .sheet(isPresented: $customizing) {
            if let template {
                TemplateSheet(id: template) { customizing = false }
            }
        }
        .confirmationDialog("Delete the wheel \u{201c}\(ownWheel?.name ?? "")\u{201d}?", isPresented: $removingWheel) {
            Button("Delete", role: .destructive, action: removeWheel)
        } message: {
            Text("Its gesture is deleted too. Slots of other wheels that open it become empty.")
        }
    }

    private var deleteLabel: String {
        switch kind {
        case .keys: return "Delete Shortcut"
        case .command: return "Delete Command"
        default: return "Delete Action"
        }
    }

    // MARK: What it shows

    /// What the action does, large, under its heading: a wheel's slots, a shortcut's keys, a
    /// command or the steps of an advanced action.
    @ViewBuilder private var middle: some View {
        if wheel != nil {
            partHeading("Actions", hint: "Click a direction to choose its action")
            if let wheelPage {
                WheelEditor(wheel: wheelPage, picked: $picking) { slot in
                    SlotChooser(wheel: wheelPage, slot: slot) { change in
                        picking = nil
                        changeWheel(change)
                    }
                }
            }
        } else {
            switch kind {
            case .keys:
                partHeading("Shortcut", hint: recordingKeys ? "Press Escape to stop" : "Click to record a new shortcut")
                KeysArea(keys: draft.detail, recording: $recordingKeys, notice: { keys in
                    keys == draft.detail ? nil : shortcutInUse(keys, by: draft.id)
                }) { keys in
                    change { $0.detail = keys }
                }
            case .command:
                partHeading("Command", hint: "Runs in the shell when you draw the gesture")
                ScriptTextView(text: $commandText, monospaced: true, inserter: inserter)
                    .frame(height: 140)
                    .overlay(alignment: .topLeading) {
                        if commandText.isEmpty {
                            Text("e.g. open -a Notes").foregroundStyle(.tertiary).font(.body.monospaced())
                                .padding(.horizontal, 9).padding(.vertical, 7).allowsHitTesting(false)
                        }
                    }
                    .accessibilityLabel("Command")
                VariablesControls(variables: $commandVariables, target: .command, inserter: inserter)
                    .frame(maxWidth: .infinity, alignment: .leading)
            case .steps:
                partHeading("Steps", hint: "Gestos does them in order")
                ScrollView {
                    StepsEditor(text: $stepsText, intro: false)
                        .padding(.bottom, 2)
                }
                .frame(height: 320)
            case nil:
                EmptyView()
            }
        }
    }

    private func partHeading(_ name: String, hint: String) -> some View {
        HStack(alignment: .firstTextBaseline) {
            Text(name).fontWeight(.semibold)
            Spacer()
            Text(hint).font(.callout).foregroundStyle(.secondary)
        }
        .padding(.horizontal, 4)
    }

    /// The gesture, small, which draws it when clicked, and the buttons that draw and clear it.
    @ViewBuilder private var gestureControls: some View {
        Button(action: draw) {
            Group {
                if hasGesture {
                    DrawingThumbnail(points: draft.points, held: draft.held, apps: [])
                } else {
                    Image(systemName: "hand.draw").font(.system(size: 20))
                        .foregroundStyle(notReadyToDraw == nil ? Color.accentColor : Color.secondary)
                }
            }
            .padding(6)
            .frame(width: 112, height: 56)
            .background {
                let shape = RoundedRectangle(cornerRadius: 8)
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
        .disabled(notReadyToDraw != nil)
        .help(notReadyToDraw ?? "")
        .accessibilityLabel(hasGesture ? "Draw the gesture again" : "Draw Gesture")
        VStack(alignment: .leading, spacing: 6) {
            Button(hasGesture ? "Draw Again…" : "Draw Gesture…", action: draw)
                .disabled(notReadyToDraw != nil)
                .help(notReadyToDraw ?? "")
            if hasGesture {
                Button("Clear Gesture", action: clear)
            }
        }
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

    private func draw() {
        recordingKeys = false
        commitPending()
        DrawLayer.open(name: title, draft: draft) { drawing in
            change {
                $0.points = drawing.points
                $0.held = drawing.held
            }
        }
    }

    // MARK: What it changes

    private func refresh() {
        info = draft.info
    }

    private func loadWheel() {
        guard let wheel, let page = WheelPage.find(wheel) else { return }
        wheelPage = page
        if firstWheelName == nil { firstWheelName = page.name }
        guard !page.builtIn else { return }
        ownWheel = page
        wheelName = page.name
    }

    /// Saves a change to the wheel's slots, shows it, and has every page read itself again, as the
    /// wheels are actions too.
    private func changeWheel(_ change: WheelChange) {
        guard saveName() else { return }
        switch call(gestos_change_wheels, change, as: String.self) {
        case .success:
            problem = nil
            loadWheel()
            refresh()
            model.changed()
        case .failure(let failure):
            problem = failure
        }
    }

    /// Saves the steps written, if they changed and there's at least one.
    private func commitSteps() {
        guard kind == .steps else { return }
        let steps = Steps.read(stepsText)
        guard !steps.isEmpty, steps != Steps.read(draft.detail) else { return }
        let written = stepsText
        change { $0.detail = written }
    }

    /// Saves the command written, if it changed and isn't empty.
    private func commitCommand() {
        guard kind == .command else { return }
        guard !commandText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
              commandText != draft.detail || commandVariables != draft.variables else { return }
        let command = commandText
        let variables = commandVariables
        change {
            $0.detail = command
            $0.variables = variables
        }
    }

    /// Saves what's still being written, before the window closes or the gesture is drawn.
    private func commitPending() {
        commitSteps()
        commitCommand()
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

    /// Saves what changed: the gesture, or the action itself, while it has none. A new action of the
    /// user's is only kept once it does something, and its category's page then shows it. Whether
    /// it could.
    @discardableResult
    private func save() -> Bool {
        guard draft != saved else {
            problem = nil
            return true
        }
        if !isKept, draft.points.isEmpty, draft.info?.missingInAction != nil {
            problem = nil
            return true
        }
        if draft.points.isEmpty {
            let first = !isKept
            let madeOnMainPage = draft.madeOnMainPage
            problem = model.keepOwn(OwnChange(old: own && isKept ? saved : nil, new: draft), following: first, then: show)
            if problem == nil, first {
                isKept = true
                if madeOnMainPage { model.search = "" }
            }
        } else {
            problem = keepGesture()
        }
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
        recordingKeys = false
        commitPending()
        if saveName() { finish() }
    }

    /// Closes it. A wheel just made is then selected in the list, or isn't kept if it was left as
    /// it was made, with no actions, gesture or other name. A new action of the user's that does
    /// nothing yet isn't kept either, as it never was.
    private func finish() {
        if isNewWheel, let wheel {
            let page = WheelPage.find(wheel)
            let untouched = page.map { $0.name == firstWheelName && $0.slots.allSatisfy { $0.action == nil } } ?? false
            if untouched && saved.id == nil {
                _ = call(gestos_change_wheels, WheelChange(kind: "remove", wheel: wheel), as: String.self)
            } else if page != nil {
                model.pageSearch = ""
                model.selected = OptionShown.wheelRowID(wheel)
            }
            model.changed()
        }
        model.flow = nil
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
