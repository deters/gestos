// The "Welcome to Gestos" window, which opens the first time Gestos does, as the onboarding designs
// have it: a word on what Gestos is, then which mouse button draws, the Accessibility permission, an action for a first gesture,
// drawing it, and trying it, which runs nothing. "Skip" or closing the window ends it, and the Help
// menu opens it again. And what "Your Gestures" shows while it's empty.

import SwiftUI

/// An action offered for a first gesture, as Rust's `editing::FirstAction` has it: the action as a
/// row offers it, its category's name, and a shape that suits it.
struct FirstAction: Decodable, Hashable {
    var option: OptionShown
    var category: String
    var shape: [[Double]]
}

/// The actions offered for a first gesture: "Close Window", "Back" and "Mission Control".
func firstActions() -> [FirstAction] {
    (try? answer(gestos_first_actions(), as: [FirstAction].self).get()) ?? []
}

/// The points a drawing is tried with, as Rust's `ffi::Tried` takes them.
private struct Tried: Encodable {
    var points: [[Double]]
    var held: HeldKeys
}

/// Where the window is, kept apart from its view so that opening it again starts over.
final class WelcomeModel: ObservableObject {
    static let shared = WelcomeModel()

    enum Step {
        case hello, button, permission, action, draw, test
    }

    /// Whether it was finished, skipped or closed.
    private static let seenKey = "welcomed"

    @Published var step = Step.hello
    /// Whether the steps include the permission's: only when Gestos didn't have it as they began.
    @Published var asksPermission: Bool?
    /// The action picked for a gesture.
    @Published var picked: FirstAction?
    /// The gesture made here, as it was saved, which drawing it again changes.
    @Published var made: Draft?
    /// The category the gesture made here is in, whose page the tour opens.
    var madeIn: String?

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

    /// Opens it again, from the start, alone: the Gestures window shows again once it's finished.
    func open() {
        startOver()
        AppWindow.welcome.show()
        AppWindow.gestures.hide()
    }

    func startOver() {
        step = .hello
        asksPermission = nil
        picked = nil
        made = nil
        madeIn = nil
    }

    /// The steps, as the dots at the bottom count them. The welcome before them isn't one.
    var steps: [Step] {
        asksPermission == false ? [.button, .action, .draw, .test] : [.button, .permission, .action, .draw, .test]
    }

    func next() {
        if step == .hello {
            step = .button
        } else if let at = steps.firstIndex(of: step), at + 1 < steps.count {
            step = steps[at + 1]
        }
    }

    func back() {
        if let at = steps.firstIndex(of: step) {
            step = at > 0 ? steps[at - 1] : .hello
        }
    }
}

struct WelcomeView: View {
    /// Closes the window, and opens the Gestures window if asked.
    let finish: (_ showGestures: Bool) -> Void

    @ObservedObject private var welcome = WelcomeModel.shared
    @ObservedObject private var model = GestosModel.shared
    @State private var actions: [FirstAction] = []
    /// What macOS does itself with the fingers that draw, which runs as well.
    @State private var conflicts: [TrackpadConflict] = []
    /// The last drawing, on the step that draws the gesture, which "Set" keeps.
    @State private var drawing: Drawing?
    @State private var similar: String?
    /// The last drawing tried, and the gesture it runs, if any.
    @State private var tried: Drawing?
    @State private var found: String?
    @State private var problem: String?

    var body: some View {
        VStack(spacing: 0) {
            ScrollView {
                VStack(alignment: .leading, spacing: 16) {
                    switch welcome.step {
                    case .hello: helloPage
                    case .button: buttonPage
                    case .permission: permissionPage
                    case .action: actionPage
                    case .draw: drawPage
                    case .test: testPage
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, 40)
                .padding(.vertical, 28)
            }
            Divider()
            footer
                .padding(.horizontal, 20)
                .padding(.vertical, 14)
        }
        .frame(width: 680, height: 580)
        .onAppear(perform: begin)
        .onDisappear(perform: stopRecording)
        .onChange(of: welcome.step) { _, _ in follow() }
        .onChange(of: model.settings.trackpadFingers) { _, _ in readConflicts() }
        .onReceive(NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification)) { _ in
            // Back from System Settings, where the trackpad's gestures may have been changed.
            readConflicts()
        }
        .onChange(of: model.trusted) { _, trusted in
            // The step moves on by itself once the permission is given, and the window comes back
            // in front of System Settings, where it was given.
            if trusted && welcome.step == .permission {
                AppWindow.welcome.show()
                welcome.next()
            } else {
                follow()
            }
        }
    }

    private func begin() {
        if welcome.asksPermission == nil { welcome.asksPermission = !model.trusted }
        actions = firstActions()
        if welcome.picked == nil { welcome.picked = actions.first }
        readConflicts()
        follow()
    }

    // MARK: Steps

    private func heading(_ title: String, _ text: String) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(title)
                .font(.title.weight(.semibold))
            Text(text)
                .font(.title3)
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
        }
    }

    /// What Gestos is, in a sentence, before anything is asked.
    private var helloPage: some View {
        VStack(spacing: 18) {
            Text("Welcome to Gestos")
                .font(.largeTitle.weight(.bold))
            Text("Draw a shape with the mouse, and Gestos runs the action that you gave it, such as closing a window or going back a page.")
                .font(.title3)
                .foregroundStyle(.secondary)
                .multilineTextAlignment(.center)
                .fixedSize(horizontal: false, vertical: true)
                .frame(maxWidth: 500)
            GestureDemo(button: model.settings.drawButton)
                .frame(height: 250)
                .frame(maxWidth: .infinity)
                .background(Color(nsColor: .controlBackgroundColor), in: RoundedRectangle(cornerRadius: 16))
            Text("Next, you choose the button that draws and make your first gesture.")
                .foregroundStyle(.secondary)
        }
        .frame(maxWidth: .infinity)
    }

    private var buttonPage: some View {
        VStack(alignment: .leading, spacing: 16) {
            heading("Which mouse button draws gestures?",
                    "Hold the button down, move the mouse to draw a shape, then let go. Gestos runs the action that has that shape.")
            HStack(spacing: 12) {
                ForEach(drawButtons, id: \.1) { name, number in
                    buttonCard(name: name, number: number)
                }
            }
            Boxed {
                SettingsRow(title: "Touchpad Gestures", subtitle: "Draw with fingers on the trackpad too") {
                    Picker("Touchpad Gestures", selection: trackpadFingers) {
                        Text("Off").tag(0)
                        Text("Three Fingers").tag(3)
                        Text("Four Fingers").tag(4)
                    }
                    .pickerStyle(.segmented)
                    .labelsHidden()
                    .fixedSize()
                }
            }
            if model.settings.trackpadFingers != 0 && !conflicts.isEmpty {
                TrackpadNote(fingers: model.settings.trackpadFingers, conflicts: conflicts)
            }
            Text("You can change this later in Settings, in “Mouse Gestures”.")
                .foregroundStyle(.secondary)
        }
    }

    private func buttonCard(name: String, number: Int) -> some View {
        let chosen = model.running && model.settings.drawButton == number
        return Button {
            choose(button: number)
        } label: {
            VStack(spacing: 8) {
                MouseFigure(button: number)
                    .frame(width: 44, height: 64)
                Text(name).font(.headline)
                Text(number == 3 ? "Recommended" : number == 2 ? "The wheel button" : "On the side of some mice")
                    .font(.caption)
                    .foregroundStyle(number == 3 ? Color.accentColor : Color.secondary)
                    .multilineTextAlignment(.center)
                    .fixedSize(horizontal: false, vertical: true)
            }
            .frame(maxWidth: .infinity, minHeight: 150)
            .padding(8)
            .background(Color(nsColor: .controlBackgroundColor), in: RoundedRectangle(cornerRadius: 10))
            .overlay(RoundedRectangle(cornerRadius: 10)
                .strokeBorder(chosen ? Color.accentColor : Color(nsColor: .separatorColor), lineWidth: chosen ? 2 : 0.5))
            .contentShape(RoundedRectangle(cornerRadius: 10))
        }
        .buttonStyle(.plain)
        .accessibilityLabel(name)
        .accessibilityAddTraits(chosen ? .isSelected : [])
    }

    private var permissionPage: some View {
        VStack(alignment: .leading, spacing: 16) {
            HStack(alignment: .top, spacing: 16) {
                Image(systemName: "accessibility")
                    .font(.system(size: 40))
                    .foregroundStyle(Color.accentColor)
                    .accessibilityHidden(true)
                heading(model.permissionKeptForAnotherBuild ? "Gestos Needs Accessibility Access Again" : "Gestos Needs Accessibility Access",
                        "Gestures and window tiling need permission to control your computer. macOS lets only you turn this on.")
            }
            Boxed {
                VStack(alignment: .leading, spacing: 12) {
                    if model.permissionKeptForAnotherBuild {
                        numbered(1, "Click “Reset Permission and Open Settings…”. macOS still lists Gestos, but for an earlier build.")
                    } else {
                        numbered(1, "Click “Open Privacy & Security Settings…”.")
                    }
                    numbered(2, "In the Accessibility list, turn on Gestos.")
                    numbered(3, "Come back here. This page moves on by itself once access is on.")
                }
                .padding(16)
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            HStack {
                if model.trusted {
                    Label("Gestos has Accessibility access", systemImage: "checkmark.circle.fill")
                        .foregroundStyle(.green)
                } else {
                    HStack(spacing: 8) {
                        ProgressView().controlSize(.small)
                        Text("Waiting for access…").foregroundStyle(.secondary)
                    }
                }
                Spacer()
                if model.permissionKeptForAnotherBuild {
                    Button("Reset Permission and Open Settings…") {
                        gestos_reset_accessibility()
                        model.refresh()
                    }
                } else if !model.trusted {
                    Button("Open Privacy & Security Settings…") { gestos_open_accessibility_settings() }
                }
            }
        }
    }

    private func numbered(_ number: Int, _ text: String) -> some View {
        HStack(alignment: .top, spacing: 10) {
            Text("\(number)")
                .font(.callout.weight(.semibold))
                .frame(width: 22, height: 22)
                .background(Color.secondary.opacity(0.15), in: Circle())
            Text(text)
                .fixedSize(horizontal: false, vertical: true)
                .padding(.top, 2)
        }
    }

    private var actionPage: some View {
        VStack(alignment: .leading, spacing: 16) {
            heading("Pick an action for your first gesture",
                    "Every gesture starts from an action. These three are the most used. You can give a gesture to any other action later, from the list.")
            Boxed {
                ForEach(Array(actions.enumerated()), id: \.element) { index, action in
                    if index > 0 { RowDivider() }
                    actionRow(action)
                }
            }
            if actions.isEmpty {
                Text("Gestos couldn't read its actions. You can give any action a gesture from the list.")
                    .foregroundStyle(.secondary)
            }
        }
    }

    private func actionRow(_ action: FirstAction) -> some View {
        let chosen = welcome.picked == action
        return Button {
            if !chosen {
                welcome.picked = action
                welcome.made = nil
            }
        } label: {
            HStack(spacing: 12) {
                Image(systemName: chosen ? "largecircle.fill.circle" : "circle")
                    .foregroundStyle(chosen ? Color.accentColor : Color.secondary)
                    .font(.title3)
                VStack(alignment: .leading, spacing: 2) {
                    Text(action.option.name).font(.headline)
                    Text(action.category).foregroundStyle(.secondary)
                }
                Spacer()
                VStack(spacing: 2) {
                    Text("Suggested shape").font(.caption).foregroundStyle(.secondary)
                    GestureShape(points: action.shape, inRow: true)
                        .frame(width: 40, height: 40)
                }
            }
            .padding(12)
            .background(chosen ? Color.accentColor.opacity(0.08) : Color.clear)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(chosen ? .isSelected : [])
    }

    private var drawPage: some View {
        VStack(alignment: .leading, spacing: 16) {
            heading("Draw the gesture for “\(pickedName)”",
                    "Hold the \(buttonName) button anywhere on the screen, draw a shape and let go. The suggested shape works well.")
            if !model.trusted {
                accessNeeded
            }
            area(height: 240) {
                if let shown = drawing.map({ $0.points }) ?? welcome.made?.points {
                    GestureShape(points: shown)
                } else {
                    VStack(spacing: 8) {
                        GestureDemo(button: model.settings.drawButton, shape: welcome.picked?.shape)
                            .frame(height: 170)
                        if let picked = welcome.picked {
                            HStack(spacing: 6) {
                                Text("Suggested shape:").foregroundStyle(.secondary)
                                GestureShape(points: picked.shape, inRow: true).frame(width: 28, height: 28)
                            }
                        }
                    }
                }
            }
            Group {
                if let similar {
                    Label("Very similar to “\(similar)”", systemImage: "exclamationmark.triangle")
                } else if drawing != nil || welcome.made != nil {
                    Text("Draw again to replace it")
                } else {
                    Text("To add keys, hold ⌃ ⌥ ⇧ or ⌘ while you draw")
                }
            }
            .foregroundStyle(.secondary)
            if let problem {
                Label(problem, systemImage: "exclamationmark.circle").foregroundStyle(.red)
            }
        }
    }

    private var testPage: some View {
        VStack(alignment: .leading, spacing: 16) {
            heading("Try your gesture",
                    "Draw it anywhere on the screen. Gestos says which gesture it found, and nothing runs while you try.")
            if !model.trusted {
                accessNeeded
            }
            area(height: 210) {
                if let tried {
                    GestureShape(points: tried.points)
                } else if let made = welcome.made {
                    GestureShape(points: made.points).opacity(0.3)
                }
            }
            .overlay(alignment: .top) {
                if tried != nil {
                    result
                        .font(.headline)
                        .foregroundStyle(.white)
                        .padding(.horizontal, 12)
                        .padding(.vertical, 6)
                        .background(found == nil ? Color.orange : Color.green, in: Capsule())
                        .padding(.top, 14)
                }
            }
            if let name = welcome.made?.title {
                Text("From now on, draw it over any window and Gestos runs “\(name)”. All your gestures are in “Your Gestures”.")
                    .fixedSize(horizontal: false, vertical: true)
            }
            Label("Gestos stays in the menu bar. Click its icon to open your gestures.", systemImage: "rectangle.split.3x1")
                .foregroundStyle(.secondary)
        }
    }

    @ViewBuilder private var result: some View {
        if let found {
            Label("Recognized: \(found)", systemImage: "checkmark.circle.fill")
        } else {
            Label("Not recognized. Draw it again as you set it.", systemImage: "questionmark.circle")
        }
    }

    /// Where a drawing shows: a box with a dashed edge.
    private func area<Content: View>(height: CGFloat, @ViewBuilder _ content: () -> Content) -> some View {
        content()
            .frame(maxWidth: .infinity)
            .frame(height: height)
            .background(Color(nsColor: .controlBackgroundColor), in: RoundedRectangle(cornerRadius: 12))
            .overlay(RoundedRectangle(cornerRadius: 12)
                .strokeBorder(Color.accentColor.opacity(0.35), style: StrokeStyle(lineWidth: 1.5, dash: [6, 5])))
    }

    /// Without the Accessibility permission, Gestos can't see what's drawn.
    private var accessNeeded: some View {
        WarningBox {
            Text("Gestos Needs Accessibility Access").font(.headline)
            Text("Gestos can't see what you draw until you turn it on in Privacy & Security.")
                .foregroundStyle(.secondary)
            Button("Open Privacy & Security Settings…") { gestos_open_accessibility_settings() }
        }
    }

    // MARK: Buttons

    private var footer: some View {
        HStack(spacing: 12) {
            dots
            Spacer()
            if welcome.step != .test {
                Button("Skip") { finish(true) }
            }
            if welcome.step != .hello && welcome.step != .test {
                Button("Back") { welcome.back() }
            }
            switch welcome.step {
            case .hello:
                Button("Get Started") { welcome.next() }
                    .keyboardShortcut(.defaultAction)
            case .button:
                Button("Continue") { welcome.next() }
                    .keyboardShortcut(.defaultAction)
                    .disabled(!model.running && model.settings.trackpadFingers == 0)
            case .permission:
                Button("Skip for Now") { welcome.next() }
                Button("Continue") { welcome.next() }
                    .keyboardShortcut(.defaultAction)
                    .disabled(!model.trusted)
            case .action:
                Button("Continue") { welcome.next() }
                    .keyboardShortcut(.defaultAction)
                    .disabled(welcome.picked == nil)
            case .draw:
                if drawing == nil && welcome.made != nil {
                    Button("Continue") { welcome.next() }
                        .keyboardShortcut(.defaultAction)
                } else {
                    Button("Set") { set() }
                        .keyboardShortcut(.defaultAction)
                        .disabled(drawing == nil)
                }
            case .test:
                Button("Make Another Gesture") { another() }
                Button("Done") {
                    // The tour of the Gestures window follows.
                    TourModel.shared.start()
                    finish(true)
                }
                    .keyboardShortcut(.defaultAction)
            }
        }
        .controlSize(.large)
    }

    private var dots: some View {
        let steps = welcome.steps
        let at = steps.firstIndex(of: welcome.step) ?? 0
        return HStack(spacing: 6) {
            if welcome.step != .hello {
                ForEach(steps.indices, id: \.self) { index in
                    Capsule()
                        .fill(index == at ? Color.accentColor : Color.secondary.opacity(0.35))
                        .frame(width: index == at ? 18 : 7, height: 7)
                }
                Text("Step \(at + 1) of \(steps.count)")
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .padding(.leading, 4)
            }
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(welcome.step == .hello ? "" : "Step \(at + 1) of \(steps.count)")
    }

    // MARK: What it does

    private var buttonName: String {
        (drawButtons.first { $0.1 == model.settings.drawButton }?.0 ?? "Right").lowercased()
    }

    private var pickedName: String {
        welcome.picked?.option.name ?? ""
    }

    /// Picks the button that draws, and turns mouse gestures on, as "Mouse Gestures" does.
    private func choose(button: Int) {
        if button != model.settings.drawButton {
            var changed = model.settings
            changed.drawButton = button
            model.save(changed)
            problem = model.problem
        }
        if !model.running {
            model.setRunning(true)
        }
    }

    private var trackpadFingers: Binding<Int> {
        Binding(
            get: { model.settings.trackpadFingers },
            set: { fingers in
                var changed = model.settings
                changed.trackpadFingers = fingers
                model.save(changed)
                problem = model.problem
            }
        )
    }

    private func readConflicts() {
        let fingers = UInt8(clamping: model.settings.trackpadFingers)
        conflicts = (try? answer(gestos_trackpad_conflicts(fingers), as: [TrackpadConflict].self).get()) ?? []
    }

    /// Waits for drawings on the steps that draw, and only there, so gestures run everywhere else.
    private func follow() {
        stopRecording()
        guard model.trusted else { return }
        switch welcome.step {
        case .draw:
            record { drawn in
                drawing = drawn
                problem = nil
                let compared = Similar(points: drawn.points, except: welcome.made?.id, held: drawn.held, apps: [])
                similar = encoded(compared).withCString { taken(gestos_similar_gesture($0)) }
            }
        case .test:
            tried = nil
            found = nil
            record { drawn in
                tried = drawn
                found = encoded(Tried(points: drawn.points, held: drawn.held)).withCString { taken(gestos_recognized_gesture($0)) }
            }
        default:
            break
        }
    }

    /// Each drawing goes to `drawn`, and the next one is waited for, as "Draw Gesture" waits.
    private func record(_ drawn: @escaping (Drawing) -> Void) {
        DrawingInbox.handler = { drawing in
            drawn(drawing)
            gestos_record_drawing(true)
        }
        gestos_record_drawing(true)
    }

    private func stopRecording() {
        gestos_record_drawing(false)
        DrawingInbox.handler = nil
    }

    /// Saves the gesture drawn for the action picked, or changes the one it has, as when going
    /// back.
    private func set() {
        guard let drawing, let picked = welcome.picked else { return }
        let new = Draft.new(option: picked.option, query: "")
        var draft = welcome.made ?? Draft.kept(new) ?? new
        draft.points = drawing.points
        draft.held = drawing.held
        switch call(gestos_save_gesture, draft, as: SavedAt.self) {
        case .success(let at):
            welcome.made = Draft.kept(draft) ?? draft
            welcome.madeIn = at.category
            // Selected on its page, which the tour opens.
            GesturesWindowModel.shared.saved(at, madeOnMainPage: false)
            self.drawing = nil
            similar = nil
            welcome.next()
        case .failure(let failure):
            problem = failure
        }
    }

    /// Goes back to pick another action: the next one offered.
    private func another() {
        let next = actions.firstIndex { $0 == welcome.picked }.map { ($0 + 1) % actions.count } ?? 0
        welcome.picked = actions.indices.contains(next) ? actions[next] : actions.first
        welcome.made = nil
        drawing = nil
        similar = nil
        welcome.step = .action
    }
}

/// A mouse seen from above, with one of its buttons lit: the right one, the wheel, or Back or
/// Forward on its side, numbered as on Linux. With 0, none is lit.
struct MouseFigure: View {
    let button: Int

    var body: some View {
        Canvas { context, size in
            let w = size.width * 0.8, h = size.height
            let x = size.width - w
            let top = h * 0.42
            let shell = Path(roundedRect: CGRect(x: x, y: 0, width: w, height: h), cornerRadius: w / 2)
            let wheel = CGRect(x: x + w / 2 - w * 0.09, y: h * 0.13, width: w * 0.18, height: h * 0.18)
            let sides: [(Int, CGRect)] = [(9, CGRect(x: 0, y: h * 0.48, width: x * 0.8, height: h * 0.14)),
                                          (8, CGRect(x: 0, y: h * 0.66, width: x * 0.8, height: h * 0.14))]
            let lit = GraphicsContext.Shading.color(.accentColor)
            let ink = GraphicsContext.Shading.color(Color.primary.opacity(0.75))
            if button == 3 {
                var clipped = context
                clipped.clip(to: shell)
                clipped.fill(Path(CGRect(x: x + w / 2, y: 0, width: w / 2, height: top)), with: lit)
            }
            context.stroke(shell, with: ink, lineWidth: 2)
            var lines = Path()
            lines.move(to: CGPoint(x: x, y: top))
            lines.addLine(to: CGPoint(x: x + w, y: top))
            lines.move(to: CGPoint(x: x + w / 2, y: 0))
            lines.addLine(to: CGPoint(x: x + w / 2, y: wheel.minY))
            lines.move(to: CGPoint(x: x + w / 2, y: wheel.maxY))
            lines.addLine(to: CGPoint(x: x + w / 2, y: top))
            context.stroke(lines, with: ink, lineWidth: 2)
            let wheelPath = Path(roundedRect: wheel, cornerRadius: wheel.width / 2)
            if button == 2 { context.fill(wheelPath, with: lit) }
            context.stroke(wheelPath, with: ink, lineWidth: 1.5)
            for (side, rect) in sides {
                let path = Path(roundedRect: rect, cornerRadius: 2)
                if side == button { context.fill(path, with: lit) }
                context.stroke(path, with: ink, lineWidth: 1.5)
            }
        }
        .accessibilityHidden(true)
    }
}

/// "Your Gestures" while there are none: how gestures are drawn, and the actions most used, to
/// start with one.
struct NoGesturesView: View {
    @ObservedObject private var gestos = GestosModel.shared
    @ObservedObject private var model = GesturesWindowModel.shared
    @State private var actions: [FirstAction] = []

    private var buttonName: String {
        (drawButtons.first { $0.1 == gestos.settings.drawButton }?.0 ?? "Right").lowercased()
    }

    var body: some View {
        VStack(spacing: 14) {
            MouseFigure(button: gestos.running ? gestos.settings.drawButton : 0)
                .frame(width: 50, height: 72)
            Text("No Gestures Yet")
                .font(.title2.weight(.semibold))
            Text(gestos.running
                 ? "Hold the \(buttonName) button, draw a shape and let go. Each shape runs one action. Start with one of these:"
                 : "Mouse gestures are off. Turn them on in Settings, or start with one of these actions:")
                .multilineTextAlignment(.center)
                .foregroundStyle(.secondary)
                .frame(maxWidth: 420)
                .fixedSize(horizontal: false, vertical: true)
            HStack(spacing: 10) {
                ForEach(actions, id: \.self) { action in
                    Button {
                        model.create(from: action.option)
                    } label: {
                        HStack(spacing: 6) {
                            GestureShape(points: action.shape, inRow: true).frame(width: 22, height: 22)
                            Text(action.option.name)
                        }
                    }
                    .controlSize(.large)
                }
            }
            HStack(spacing: 16) {
                Button("Change the Button…") { model.showSettings() }
                Button("Show the Welcome Again") { WelcomeModel.shared.open() }
            }
            .buttonStyle(.link)
            .padding(.top, 4)
            if !gestos.trusted {
                Text("Gestures need Accessibility access first.")
                    .foregroundStyle(.secondary)
                Button("Open Privacy & Security Settings…") { gestos_open_accessibility_settings() }
            }
        }
        .padding(24)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .onAppear { actions = firstActions() }
    }
}
