// A gesture or an action as it's being made or changed; the window where a new shortcut, command or
// advanced action is filled in, whose gesture is set from its details; and the steps of an action
// template.

import SwiftUI

/// A gesture as it's being made or changed, as Rust's `editing::Edited` takes it.
struct Draft: Encodable, Equatable {
    var id: String?
    /// The name typed. Empty, it's named after its action.
    var name = ""
    var option: String
    var detail = ""
    var variables = false
    var points: [[Double]] = []
    var held = HeldKeys()
    var apps: [String] = []
    /// Made from the search of "Your Gestures", which is cleared once it's saved, so it's seen.
    var madeOnMainPage = false

    enum CodingKeys: String, CodingKey {
        case id, name, option, detail, variables, points, held, apps
    }

    static func new(option: OptionShown, query: String) -> Draft {
        var draft = Draft(option: option.key, detail: option.detail ?? "", apps: option.apps,
                          madeOnMainPage: GesturesWindowModel.shared.onGesturesPage)
        // An action the user made has its own name, if any, whatever is searched.
        if let own = option.own {
            draft.name = own.name ?? ""
            draft.variables = option.variables
            return draft
        }
        // An advanced action or a custom shortcut made from a search is named after it.
        let info = draft.info
        if info?.ownName == true, let name = nameFromSearch(query, actionName: info?.name ?? "") {
            draft.name = name
        }
        return draft
    }

    static func existing(_ gesture: Shown) -> Draft {
        Draft(id: gesture.id, name: gesture.name, option: gesture.option, detail: gesture.detail,
              variables: gesture.variables, points: gesture.points, held: gesture.held, apps: gesture.apps)
    }

    var info: OptionInfo? {
        try? call(gestos_option_info, self, as: OptionInfo.self).get()
    }

    /// The gesture a draft was saved as, or that its action has, as it's kept now.
    static func kept(_ draft: Draft) -> Draft? {
        guard case .success(let gesture?) = call(gestos_existing_gesture, draft, as: Shown?.self) else { return nil }
        return ActionDetails(gesture: gesture).draft
    }

    /// Whether it's "Run Command in Shell" or "Advanced Action", which are filled in first.
    var usesEditor: Bool {
        info?.usesEditor ?? false
    }

    /// What the windows it's made in are titled: the name it has, or else the one its action
    /// gives it.
    var title: String {
        name.isEmpty ? (info?.defaultName ?? "") : name
    }
}

struct OptionInfo: Decodable, Equatable {
    var name: String
    var ownName: Bool
    var defaultName: String
    var detail: String?
    var usesEditor: Bool
    var worksHere: Bool
    var missing: String?
    /// What the action itself still needs, whatever its drawing.
    var missingInAction: String?
}

/// A name from a search, with its first letter capitalized, unless the search was for the action
/// itself, as the Linux app's `name_from_search`.
func nameFromSearch(_ query: String, actionName: String) -> String? {
    let query = query.trimmingCharacters(in: .whitespaces)
    guard let first = query.first else { return nil }
    var remaining = actionName.lowercased()[...]
    var matches = true
    for word in query.lowercased().split(separator: " ") {
        guard let found = remaining.range(of: word) else { matches = false; break }
        remaining = remaining[found.upperBound...]
    }
    return matches ? nil : first.uppercased() + query.dropFirst()
}

struct Similar: Encodable {
    var points: [[Double]]
    var except: String?
    var held: HeldKeys
    var apps: [String]
}

/// A new shortcut, command or advanced action: its name, and what it does. It's then in the list,
/// where its details set its gesture.
struct NewActionSheet: View {
    @State var draft: Draft
    @ObservedObject private var model = GesturesWindowModel.shared
    @State private var info: OptionInfo?
    @State private var editingCommand = false
    @State private var recordingKeys = false
    @State private var problem: String?

    var body: some View {
        VStack(spacing: 0) {
            Text(info?.detail == "steps" ? "New Advanced Action" : info?.name ?? "")
                .font(.headline)
                .lineLimit(1)
                .padding(.vertical, 16)
                .padding(.horizontal)
            ScrollView {
                Clamped {
                    VStack(alignment: .leading, spacing: 12) {
                        details
                        if info?.worksHere == false {
                            Text("This action doesn't work on macOS.")
                                .foregroundStyle(.secondary)
                        }
                        if let problem {
                            Label(problem, systemImage: "exclamationmark.circle").foregroundStyle(.red)
                        }
                    }
                    .padding(.top, 2)
                    .padding(.bottom, 24)
                }
            }

            Divider()
            HStack {
                Spacer()
                Button("Cancel", role: .cancel) { model.flow = nil }
                    .keyboardShortcut(.cancelAction)
                Button("Save") { problem = model.changeOwn(OwnChange(new: draft)) }
                    .keyboardShortcut(.defaultAction)
                    .disabled(info?.missingInAction != nil)
                    .help(info?.missingInAction ?? "")
            }
            .padding()
        }
        .frame(width: 640)
        // Steps need room for a few of them under the name.
        .frame(minHeight: 320, idealHeight: draft.info?.detail == "steps" ? 600 : 400)
        .onAppear(perform: refresh)
        .onChange(of: draft) { _, _ in refresh() }
        .sheet(isPresented: $recordingKeys) {
            ShortcutSheet(title: draft.name, keys: draft.detail, notice: { keys in
                keys == draft.detail ? nil : shortcutInUse(keys, by: nil)
            }) { keys in
                draft.detail = keys
                recordingKeys = false
            } cancel: {
                recordingKeys = false
            }
        }
        .sheet(isPresented: $editingCommand) {
            CommandSheet(command: draft.detail, variables: draft.variables) { command, variables in
                draft.detail = command
                draft.variables = variables
                editingCommand = false
            } cancel: {
                editingCommand = false
            }
        }
    }

    /// What there is to fill in for the action: a name of its own, in a box of its own, as it
    /// names the whole gesture, then its keys, command or steps.
    @ViewBuilder private var details: some View {
        if let info, info.ownName || info.detail != nil {
            if info.ownName {
                Boxed {
                    SettingsRow(title: "Name") {
                        TextField("Name", text: $draft.name, prompt: Text(info.defaultName))
                            .labelsHidden()
                            .frame(maxWidth: 300)
                    }
                }
            }
            switch info.detail {
            case "command":
                Boxed {
                    SettingsRow(title: "Command") {
                        Text(draft.detail.isEmpty ? "None" : draft.detail)
                            .font(.body.monospaced())
                            .foregroundStyle(draft.detail.isEmpty ? .tertiary : .secondary)
                            .lineLimit(1)
                            .truncationMode(.tail)
                        Button("Edit Command…") { editingCommand = true }
                    }
                }
            case "keys":
                Boxed {
                    SettingsRow(title: "Shortcut") {
                        Text(draft.detail.isEmpty ? "None" : shortcutLabel(draft.detail))
                            .foregroundStyle(draft.detail.isEmpty ? .tertiary : .secondary)
                        Button("Set Shortcut…") { recordingKeys = true }
                    }
                }
            case "steps":
                StepsEditor(text: $draft.detail)
            default:
                EmptyView()
            }
        }
    }

    private func refresh() {
        info = draft.info
        problem = nil
    }
}

/// An action template as Rust gives it.
private struct TemplateShown: Decodable {
    var name: String
    var description: String
    var steps: String
    /// The steps Gestos has for it, if it comes with Gestos.
    var defaultSteps: String?
}

private struct TemplateEdited: Encodable {
    var id: String
    var steps: String
}

/// The steps of an action template, which every gesture that runs it follows. Those Gestos has can
/// be brought back, but not deleted.
struct TemplateSheet: View {
    let id: String
    let close: () -> Void
    @ObservedObject private var model = GesturesWindowModel.shared
    @State private var template: TemplateShown?
    @State private var steps = ""
    @State private var problem: String?

    var body: some View {
        VStack(spacing: 0) {
            VStack(spacing: 6) {
                Text(template?.name ?? "").font(.headline).lineLimit(1)
                Text(template?.description ?? "")
                    .foregroundStyle(.secondary)
                    .multilineTextAlignment(.center)
            }
            .padding(.top, 16)
            .padding(.horizontal)
            ScrollView {
                Clamped {
                    VStack(alignment: .leading, spacing: 12) {
                        StepsEditor(text: $steps)
                        Text("Changes apply to every gesture that uses this action.")
                            .font(.callout)
                            .foregroundStyle(.secondary)
                        if let problem {
                            Label(problem, systemImage: "exclamationmark.circle").foregroundStyle(.red)
                        }
                    }
                    .padding(.vertical, 18)
                }
            }
            Divider()
            HStack {
                if let defaultSteps = template?.defaultSteps {
                    Button("Restore Default") { steps = defaultSteps }
                        .disabled(steps == defaultSteps)
                        .help("Bring back the steps that Gestos has for this action")
                }
                Spacer()
                Button("Cancel", role: .cancel, action: close)
                    .keyboardShortcut(.cancelAction)
                Button("Save", action: save)
                    .keyboardShortcut(.defaultAction)
                    .disabled(template == nil || steps == template?.steps || Steps.read(steps).isEmpty)
            }
            .padding()
        }
        .frame(width: 640)
        .frame(minHeight: 360, idealHeight: 480)
        .onAppear(perform: load)
    }

    private func load() {
        switch id.withCString({ answer(gestos_template($0), as: TemplateShown.self) }) {
        case .success(let shown):
            template = shown
            steps = shown.steps
        case .failure(let failure):
            problem = failure
        }
    }

    private func save() {
        switch call(gestos_save_template, TemplateEdited(id: id, steps: steps), as: Bool.self) {
        case .success:
            model.changed()
            close()
        case .failure(let failure):
            problem = failure
        }
    }
}
