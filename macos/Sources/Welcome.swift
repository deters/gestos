// The "Welcome to Gestos" window, which opens the first time Gestos does: how a gesture is drawn,
// what draws it, the Accessibility permission, and a first gesture. "Skip" or closing the window ends
// it, and the Help menu opens it again.

import SwiftUI

/// Where the window is, kept apart from its view so that opening it again starts over.
final class WelcomeModel: ObservableObject {
    static let shared = WelcomeModel()

    enum Step {
        case hello, input, permission, action, done
    }

    /// Whether it was finished, skipped or closed.
    private static let seenKey = "welcomed"

    @Published var step = Step.hello
    /// The gesture made here, if one was.
    @Published var made: Draft?

    /// Whether Gestos opens it: only once, and only for someone without gestures, so it doesn't open
    /// for someone who updates Gestos. Asked before Gestos starts, which makes the gestures' file.
    static var isNeeded: Bool {
        guard !UserDefaults.standard.bool(forKey: seenKey),
              case .success(let sidebar) = answer(gestos_sidebar(), as: SidebarContent.self) else { return false }
        return sidebar.all == 0
    }

    static func seen() {
        UserDefaults.standard.set(true, forKey: seenKey)
    }

    func startOver() {
        step = .hello
        made = nil
    }

    /// The next step, without the permission's once Gestos has it.
    func next(trusted: Bool) {
        switch step {
        case .hello: step = .input
        case .input: step = trusted ? .action : .permission
        case .permission: step = .action
        case .action, .done: step = .done
        }
    }

    func back() {
        switch step {
        case .hello, .input: step = .hello
        case .permission, .action: step = .input
        case .done: step = .action
        }
    }
}

struct WelcomeView: View {
    /// Closes the window, and opens the Gestures window if asked.
    let finish: (_ showGestures: Bool) -> Void

    @ObservedObject private var welcome = WelcomeModel.shared
    @ObservedObject private var model = GestosModel.shared
    /// What macOS does itself with three fingers, which runs as well.
    @State private var conflicts: [TrackpadConflict] = []
    @State private var problem: String?

    /// Actions that show at once that a gesture worked, and change nothing for good.
    private static let firstActions = ["show-overview", "show-desktop", "iconify"]

    var body: some View {
        VStack(spacing: 0) {
            Group {
                switch welcome.step {
                case .hello: hello
                case .input: input
                case .permission: permission
                case .action: action
                case .done: done
                }
            }
            .padding(.horizontal, 40)
            .padding(.top, 28)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            Divider()
            buttons
                .padding(.horizontal, 20)
                .padding(.vertical, 14)
        }
        .frame(width: 520, height: 500)
        .onAppear(perform: readConflicts)
        .onChange(of: model.settings.trackpadFingers) { _, _ in readConflicts() }
        .onReceive(NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification)) { _ in
            // Back from System Settings, where the trackpad's gestures may have been changed.
            readConflicts()
        }
        .onChange(of: model.trusted) { _, trusted in
            // System Settings is in front, as the permission was just given there.
            if trusted && welcome.step == .permission { AppWindow.welcome.show() }
        }
        .alert("Something Went Wrong", isPresented: Binding(get: { problem != nil }, set: { if !$0 { problem = nil } })) {
            Button("OK") { problem = nil }
        } message: {
            Text(problem ?? "")
        }
    }

    // MARK: Steps

    private func heading(_ title: String, _ text: String) -> some View {
        VStack(spacing: 8) {
            Text(title)
                .font(.title.weight(.semibold))
            Text(text)
                .foregroundStyle(.secondary)
        }
        .multilineTextAlignment(.center)
        .fixedSize(horizontal: false, vertical: true)
    }

    private var hello: some View {
        VStack(spacing: 20) {
            heading("Welcome to Gestos", "Draw a shape anywhere on the screen, and Gestos runs the action that you chose for it.")
            GestureDemo(button: model.settings.drawButton)
                .frame(maxHeight: 260)
            Text("Hold the \(buttonName) button, draw, then release the button.")
            Spacer(minLength: 0)
        }
    }

    private var input: some View {
        VStack(spacing: 20) {
            heading("What Do You Draw With?", "You can use both. Settings has more buttons and fingers.")
            Boxed {
                SettingsRow(title: "Mouse", subtitle: "Hold the \(buttonName) button and draw") {
                    RowSwitch(label: "Mouse", isOn: Binding(get: { model.running }, set: { model.setRunning($0) }))
                }
                RowDivider()
                SettingsRow(title: "Trackpad", subtitle: "Draw with \(model.settings.trackpadFingers == 4 ? "four" : "three") fingers") {
                    RowSwitch(label: "Trackpad", isOn: Binding(get: { model.settings.trackpadFingers != 0 }, set: { on in
                        var changed = model.settings
                        changed.trackpadFingers = on ? 3 : 0
                        model.save(changed)
                        problem = model.problem
                    }))
                }
            }
            if model.settings.trackpadFingers != 0 && !conflicts.isEmpty {
                TrackpadNote(fingers: model.settings.trackpadFingers, conflicts: conflicts)
            }
            Spacer(minLength: 0)
        }
    }

    private var permission: some View {
        VStack(spacing: 20) {
            heading("Allow Gestos to Control Your Mac", "Gestos needs the Accessibility permission to see what you draw and to run your actions.")
            Image(systemName: model.trusted ? "checkmark.circle.fill" : "hand.raised.circle")
                .font(.system(size: 72))
                .foregroundStyle(model.trusted ? Color.green : Color.accentColor)
                .padding(.vertical, 12)
                .accessibilityHidden(true)
            if model.trusted {
                Text("Gestos has the permission.")
            } else if model.permissionKeptForAnotherBuild {
                Text("macOS has this permission for an earlier version of Gestos. Reset it, then turn on Gestos in the list.")
                    .multilineTextAlignment(.center)
                Button("Reset Permission and Open Settings…") {
                    gestos_reset_accessibility()
                    model.refresh()
                }
                .controlSize(.large)
            } else {
                Text("In System Settings, turn on Gestos in the list.")
                Button("Open System Settings…") { gestos_open_accessibility_settings() }
                    .controlSize(.large)
            }
            Spacer(minLength: 0)
        }
    }

    private var action: some View {
        VStack(spacing: 20) {
            heading("Make Your First Gesture", "Choose an action, then draw the shape that you want for it.")
            Boxed {
                ForEach(Array(Self.firstActions.enumerated()), id: \.element) { index, key in
                    if index > 0 { RowDivider() }
                    if let info = Draft(option: key).info {
                        Button { draw(key, name: info.name) } label: {
                            HStack {
                                Text(info.name)
                                Spacer()
                                Image(systemName: "chevron.right").foregroundStyle(.tertiary)
                            }
                            .padding(.horizontal, 12)
                            .frame(minHeight: 44)
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                    }
                }
            }
            Text("Gestos has many more actions, which you can add later.")
                .font(.callout)
                .foregroundStyle(.secondary)
            Spacer(minLength: 0)
        }
    }

    private var done: some View {
        VStack(spacing: 20) {
            if let made = welcome.made {
                heading("Try Your Gesture", "Draw this shape anywhere to run “\(made.title)”.")
                HeldKeycaps(held: made.held).frame(height: 24)
                GestureShape(points: made.points)
                    .frame(height: 170)
            }
            Label("Gestos stays in the menu bar. Click its icon to open your gestures.", systemImage: "rectangle.split.3x1")
                .foregroundStyle(.secondary)
            Spacer(minLength: 0)
        }
    }

    // MARK: Buttons

    private var buttons: some View {
        HStack {
            if welcome.step != .done {
                Button("Skip") { finish(true) }
            }
            Spacer()
            if welcome.step != .hello && welcome.step != .done {
                Button("Back") { welcome.back() }
            }
            switch welcome.step {
            case .hello, .input, .permission:
                Button("Continue") { welcome.next(trusted: model.trusted) }
                    .keyboardShortcut(.defaultAction)
                    .disabled(!canContinue)
            case .action:
                EmptyView()
            case .done:
                Button("Add More Gestures") { finish(true) }
                Button("Done") { finish(false) }
                    .keyboardShortcut(.defaultAction)
            }
        }
        .controlSize(.large)
    }

    /// Something has to draw, and Gestos needs the permission before a gesture can be drawn.
    private var canContinue: Bool {
        switch welcome.step {
        case .input: return model.running || model.settings.trackpadFingers != 0
        case .permission: return model.trusted
        default: return true
        }
    }

    // MARK: What it does

    private var buttonName: String {
        (drawButtons.first { $0.1 == model.settings.drawButton }?.0 ?? "Right").lowercased()
    }

    private func readConflicts() {
        let fingers = UInt8(clamping: model.settings.trackpadFingers)
        conflicts = (try? answer(gestos_trackpad_conflicts(fingers), as: [TrackpadConflict].self).get()) ?? []
    }

    /// Draws the gesture as the Gestures window does, and saves it. An action that has one already,
    /// as when going back, gets the new drawing.
    private func draw(_ key: String, name: String) {
        let new = Draft(option: key)
        let draft = Draft.kept(new) ?? new
        DrawLayer.open(name: name, draft: draft) { drawing in
            var drawn = draft
            drawn.points = drawing.points
            drawn.held = drawing.held
            switch call(gestos_save_gesture, drawn, as: SavedAt.self) {
            case .success:
                GesturesWindowModel.shared.changed()
                welcome.made = drawn
                welcome.step = .done
            case .failure(let failure):
                problem = failure
            }
        }
    }
}
