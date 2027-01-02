// The small windows a gesture is made with, as the Linux app has them: "Draw Gesture", drawn with
// the real gesture button anywhere on the screen; "Set Shortcut", which takes the next keys typed;
// and "Edit Command".

import SwiftUI

/// A drawing handed over by Rust while "Draw Gesture" is open: its points, from the top left of
/// the screen, and the keys held as it was drawn.
struct Drawing: Decodable {
    var points: [[Double]]
    var held: HeldKeys
}

/// Where Rust's drawings arrive, for the "Draw Gesture" window that's open.
enum DrawingInbox {
    static var handler: ((Drawing) -> Void)?

    static func receive(_ json: String) {
        let decoder = JSONDecoder()
        guard let data = json.data(using: .utf8), let drawing = try? decoder.decode(Drawing.self, from: data) else { return }
        handler?(drawing)
    }
}

/// The modifier keys held, as small keycaps, in the order macOS writes them.
struct HeldKeycaps: View {
    let held: HeldKeys

    var body: some View {
        HStack(spacing: 4) {
            if held.control { keycap("⌃", "Control") }
            if held.option { keycap("⌥", "Option") }
            if held.shift { keycap("⇧", "Shift") }
            if held.command { keycap("⌘", "Command") }
        }
    }

    private func keycap(_ symbol: String, _ name: String) -> some View {
        Text(symbol)
            .frame(minWidth: 14)
            .padding(.horizontal, 4)
            .padding(.vertical, 2)
            .background(Color.secondary.opacity(0.15), in: RoundedRectangle(cornerRadius: 5))
            .accessibilityLabel(name)
    }
}

/// A color for the light appearance and one for the dark, which follows the system's, as the rest of
/// Gestos does.
private func drawColor(light: NSColor, dark: NSColor) -> Color {
    Color(nsColor: NSColor(name: nil) { appearance in
        appearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua ? dark : light
    })
}

/// A window without a frame that takes the keyboard, for Escape and the keys held.
private final class DrawPanel: NSPanel {
    var cancelled: (() -> Void)?
    override var canBecomeKey: Bool { true }
    override func cancelOperation(_ sender: Any?) { cancelled?() }
}

/// The layer "Draw Gesture" is in: it darkens every screen, over all windows and under the trail of
/// the gesture being drawn, so there's no window over the action's details.
@MainActor enum DrawLayer {
    private static var panels: [DrawPanel] = []
    private static var observers: [NSObjectProtocol] = []
    /// The window that had the keyboard, which gets it back.
    private static weak var previous: NSWindow?

    /// Opens it, with what it says on the screen of the window it's opened from.
    /// It shows the gesture there is until another is drawn, and `clear`, if given, deletes it.
    static func open(name: String, draft: Draft, clear: (() -> Void)? = nil, drawn: @escaping (Drawing) -> Void) {
        close()
        let current = draft.id == nil ? nil : Drawing(points: draft.points, held: draft.held)
        previous = NSApp.keyWindow
        let main = previous?.screen ?? NSScreen.main
        for screen in NSScreen.screens {
            let panel = DrawPanel(contentRect: screen.frame, styleMask: [.borderless], backing: .buffered, defer: false)
            panel.level = .popUpMenu
            panel.collectionBehavior = [.canJoinAllSpaces, .stationary, .fullScreenAuxiliary, .ignoresCycle]
            panel.isOpaque = false
            panel.backgroundColor = .clear
            panel.hasShadow = false
            panel.isReleasedWhenClosed = false
            panel.cancelled = { close() }
            if screen == main {
                panel.contentView = NSHostingView(rootView: DrawView(name: name, apps: draft.apps, except: draft.id, current: current, drawn: { drawing in
                    close()
                    drawn(drawing)
                }, cancel: { close() }, clear: clear.map { clear in { close(); clear() } }))
            } else {
                panel.contentView = NSHostingView(rootView: DrawView.shade)
            }
            panel.setFrame(screen.frame, display: true)
            panel.alphaValue = 0
            panels.append(panel)
            if screen == main { panel.makeKeyAndOrderFront(nil) } else { panel.orderFrontRegardless() }
        }
        NSAnimationContext.runAnimationGroup { context in
            context.duration = 0.15
            for panel in panels { panel.animator().alphaValue = 1 }
        }
        // It never stays over another app, or over screens that changed.
        observers = [NSApplication.didResignActiveNotification, NSApplication.didChangeScreenParametersNotification].map {
            NotificationCenter.default.addObserver(forName: $0, object: nil, queue: .main) { _ in
                MainActor.assumeIsolated { close() }
            }
        }
    }

    static func close() {
        guard !panels.isEmpty else { return }
        observers.forEach(NotificationCenter.default.removeObserver)
        observers = []
        let closing = panels
        panels = []
        for panel in closing {
            panel.orderOut(nil)
            // Its view goes with it, which stops waiting for a drawing.
            panel.contentView = nil
        }
        if NSApp.isActive { previous?.makeKey() }
    }
}

/// "Draw Gesture": the next gesture drawn with the right button, anywhere, is the one kept, with
/// the keys held while drawing it. Escape leaves the gesture as it was. On the Mac, unlike Linux,
/// the drawing shows here, and drawing again replaces it, until it's set.
struct DrawView: View {
    /// Darker in Dark Mode, where the screen is dark already.
    static var shade: some View { drawColor(light: NSColor.black.withAlphaComponent(0.4), dark: NSColor.black.withAlphaComponent(0.75)).ignoresSafeArea() }

    let name: String
    let apps: [String]
    /// The gesture drawn again, which a drawing isn't compared with.
    var except: String? = nil
    /// The drawing it has, shown until there's another.
    var current: Drawing? = nil
    let drawn: (Drawing) -> Void
    let cancel: () -> Void
    /// Deletes the gesture it has, if that's offered here.
    var clear: (() -> Void)? = nil

    @State private var held = HeldKeys()
    @State private var similar: String?
    @State private var monitor: Any?
    /// The drawing made last, which "Set" keeps.
    @State private var drawing: Drawing?

    var body: some View {
        VStack(spacing: 16) {
            header
            area
            steps
            caption
                .foregroundStyle(.secondary)
                .multilineTextAlignment(.center)
            buttons
        }
        .font(.title3)
        .padding(.horizontal, 36)
        .padding(.top, 28)
        .padding(.bottom, 22)
        .frame(width: 640)
        .background(Color(nsColor: .windowBackgroundColor), in: RoundedRectangle(cornerRadius: 20))
        .overlay(RoundedRectangle(cornerRadius: 20).strokeBorder(Color.primary.opacity(0.1)))
        .shadow(color: .black.opacity(0.5), radius: 40, y: 20)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(Self.shade)
        .onAppear(perform: start)
        .onDisappear(perform: stop)
    }

    /// The action's name, large, under what's asked, and the apps it's for, if it's for some.
    private var header: some View {
        VStack(spacing: 4) {
            Text(name.isEmpty ? "Draw a gesture" : "Draw a gesture for")
                .font(name.isEmpty ? .title.weight(.semibold) : .callout)
                .foregroundStyle(name.isEmpty ? HierarchicalShapeStyle.primary : HierarchicalShapeStyle.secondary)
            if !name.isEmpty {
                Text(name)
                    .font(.title.weight(.bold))
                    .multilineTextAlignment(.center)
            }
            if !apps.isEmpty {
                Text("Only in " + ListFormatter.localizedString(byJoining: apps.map(appName)))
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .padding(.horizontal, 10)
                    .padding(.vertical, 3)
                    .background(Color.primary.opacity(0.07), in: Capsule())
            }
        }
    }

    /// The drawing, or until there's one, an empty area. In its corner, the keys held now, or else
    /// those the drawing was made with.
    private var area: some View {
        ZStack(alignment: .topTrailing) {
            DotGrid()
            if let shown {
                GestureShape(points: shown.points)
                    .padding(20)
            }
            HeldKeycaps(held: held != HeldKeys() ? held : shown?.held ?? held)
                .padding(12)
        }
        .frame(height: 290)
        .background(drawColor(light: .controlBackgroundColor, dark: NSColor(red: 0.07, green: 0.07, blue: 0.14, alpha: 1)),
                    in: RoundedRectangle(cornerRadius: 16))
        .overlay(RoundedRectangle(cornerRadius: 16).strokeBorder(Color(nsColor: .separatorColor)))
        .clipShape(RoundedRectangle(cornerRadius: 16))
    }

    private var shown: Drawing? { drawing ?? current }

    /// The three moments of drawing: the first is next until there's a drawing, and all are done then.
    private var steps: some View {
        let at = shown != nil ? 3 : 0
        return HStack(spacing: 8) {
            ForEach(Array(stepNames.enumerated()), id: \.offset) { index, step in
                StepChip(number: index + 1, text: step, state: index < at ? .done : index == at ? .now : .later)
            }
        }
        .accessibilityElement(children: .combine)
    }

    private var stepNames: [String] {
        let button = drawButtons.first { $0.1 == GestosModel.shared.settings.drawButton }?.0 ?? "Right"
        return ["Hold the \(button.lowercased()) button", "Draw the shape", "Let go"]
    }

    /// The one thing to say under the drawing.
    @ViewBuilder private var caption: some View {
        if let similar {
            Label("Very similar to “\(similar)”. Draw again to replace it.", systemImage: "exclamationmark.triangle")
                .foregroundStyle(drawColor(light: .systemOrange, dark: .systemYellow))
        } else if shown != nil {
            Text("Draw again to replace it")
        } else {
            Text(drawHint)
        }
    }

    private var buttons: some View {
        HStack(spacing: 12) {
            Button("Cancel", role: .cancel, action: cancel)
                .keyboardShortcut(.cancelAction)
            Text("esc")
                .font(.caption)
                .foregroundStyle(.tertiary)
            Spacer()
            if let clear, current != nil, drawing == nil {
                Button("Clear Gesture", action: clear)
            }
            Button("Set") {
                guard let drawing else { return }
                stop()
                drawn(drawing)
            }
            .keyboardShortcut(.defaultAction)
            .disabled(drawing == nil)
        }
        .controlSize(.large)
        .padding(.top, 4)
    }

    /// What a gesture is drawn with, as Linux names the button.
    private var drawHint: String {
        let settings = GestosModel.shared.settings
        let keys = "To add keys, hold ⌃ ⌥ ⇧ or ⌘ while you draw"
        guard settings.trackpadFingers != 0 else { return keys }
        return "You can also draw with \(settings.trackpadFingers == 3 ? "three" : "four") fingers on the trackpad. " + keys
    }

    private func start() {
        // Each drawing replaces the one before, and the next is waited for.
        DrawingInbox.handler = { drawn in
            drawing = drawn
            let compared = Similar(points: drawn.points, except: except, held: drawn.held, apps: apps)
            similar = encoded(compared).withCString { taken(gestos_similar_gesture($0)) }
            gestos_record_drawing(true)
        }
        gestos_record_drawing(true)
        // The keys held light up, so the one each name means can be found by pressing it.
        monitor = NSEvent.addLocalMonitorForEvents(matching: .flagsChanged) { event in
            let flags = event.modifierFlags
            held = HeldKeys(control: flags.contains(.control), option: flags.contains(.option),
                            shift: flags.contains(.shift), command: flags.contains(.command))
            return event
        }
    }

    private func stop() {
        gestos_record_drawing(false)
        DrawingInbox.handler = nil
        if let monitor { NSEvent.removeMonitor(monitor) }
        monitor = nil
    }
}

/// How a shortcut written like `Super+T` is shown: `⌘T`.
func shortcutLabel(_ keys: String) -> String {
    keys.isEmpty ? "" : (keys.withCString { taken(gestos_shortcut_label($0)) } ?? keys)
}

private struct RecordedKeys: Encodable {
    var keys: String
    var id: String?
}

/// What to say about keys that something else has already, other than the gesture they're for.
func shortcutInUse(_ keys: String, by id: String?) -> String? {
    (try? call(gestos_shortcut_in_use, RecordedKeys(keys: keys, id: id), as: String?.self).get()) ?? nil
}

/// "Set Shortcut": the next keys typed are the shortcut. Escape cancels. With something to say about
/// them, they're set once the user has seen it, or others are typed.
struct ShortcutSheet: View {
    let title: String
    let keys: String
    var notice: ((String) -> String?)? = nil
    let set: (String) -> Void
    let cancel: () -> Void

    @State private var monitor: Any?
    @State private var unknown = false
    /// The keys typed that there's something to say about, and what.
    @State private var typed: (keys: String, notice: String)?

    var body: some View {
        VStack(spacing: 14) {
            Text("Set Shortcut").font(.headline)
            Text(title.isEmpty ? "Enter the new shortcut" : "Enter the new shortcut for “\(title)”")
                .multilineTextAlignment(.center)
            Image(systemName: "keyboard")
                .font(.system(size: 40))
                .foregroundStyle(.secondary)
                .padding(.vertical, 6)
            if !(typed?.keys ?? keys).isEmpty {
                Text(shortcutLabel(typed?.keys ?? keys)).font(.title3.monospaced())
            }
            if let typed {
                Text(typed.notice)
                    .multilineTextAlignment(.center)
                    .fixedSize(horizontal: false, vertical: true)
            }
            Text(unknown ? "Gestos doesn't know that key. Try another one." : "Press Escape to cancel.")
                .font(.callout)
                .foregroundStyle(.secondary)
            HStack {
                Spacer()
                Button("Cancel", role: .cancel, action: cancel)
                if let typed {
                    Button("Set") {
                        stop()
                        set(typed.keys)
                    }
                    .buttonStyle(.borderedProminent)
                }
            }
        }
        .padding(24)
        .frame(width: 380)
        .onAppear(perform: start)
        .onDisappear(perform: stop)
    }

    private func start() {
        // So typing the tiling shortcut here doesn't switch tiling.
        gestos_pause_shortcut(true)
        monitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { event in
            if event.keyCode == 53 {
                stop()
                cancel()
                return nil
            }
            let flags = UInt64(event.modifierFlags.intersection(.deviceIndependentFlagsMask).rawValue)
            if let pressed = taken(gestos_shortcut_text(event.keyCode, flags)) {
                unknown = false
                if let said = notice?(pressed) {
                    typed = (pressed, said)
                } else {
                    stop()
                    set(pressed)
                }
            } else {
                unknown = true
            }
            return nil
        }
    }

    private func stop() {
        if let monitor {
            NSEvent.removeMonitor(monitor)
            gestos_pause_shortcut(false)
        }
        monitor = nil
    }
}

/// A custom shortcut's keys, large, in its details. Clicking them records new ones in place, as
/// "Set Shortcut" does, and Escape stops. Keys that there's something to say about are set once the
/// user has seen it, or others are typed.
struct KeysArea: View {
    let keys: String
    @Binding var recording: Bool
    var notice: ((String) -> String?)? = nil
    let set: (String) -> Void

    @State private var monitor: Any?
    @State private var unknown = false
    /// The keys typed that there's something to say about, and what.
    @State private var typed: (keys: String, notice: String)?

    var body: some View {
        VStack(spacing: 10) {
            Button { recording.toggle() } label: {
                VStack(spacing: 10) {
                    if recording {
                        if let typed {
                            Keycaps(keys: typed.keys, large: true)
                        } else {
                            Image(systemName: "keyboard").font(.system(size: 28)).foregroundStyle(Color.accentColor)
                        }
                        Text(unknown ? "Gestos doesn't know that key. Try another one." : "Press the new shortcut.")
                            .foregroundStyle(.secondary)
                    } else if keys.isEmpty {
                        Image(systemName: "keyboard").font(.system(size: 28)).foregroundStyle(Color.accentColor)
                        Text("Click to record the shortcut")
                    } else {
                        Keycaps(keys: keys, large: true)
                    }
                }
                .padding(12)
                .frame(maxWidth: .infinity)
                .frame(height: 140)
                .background {
                    let shape = RoundedRectangle(cornerRadius: 10)
                    if recording {
                        shape.fill(Color.accentColor.opacity(0.08))
                        shape.strokeBorder(Color.accentColor, lineWidth: 2)
                    } else if keys.isEmpty {
                        shape.strokeBorder(Color.secondary.opacity(0.5), style: StrokeStyle(lineWidth: 1.5, dash: [5, 4]))
                    } else {
                        shape.fill(Color(nsColor: .controlBackgroundColor))
                        shape.strokeBorder(Color(nsColor: .separatorColor))
                    }
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel(Text(spoken))
            if recording, let typed {
                HStack(alignment: .firstTextBaseline, spacing: 12) {
                    Text(typed.notice)
                        .fixedSize(horizontal: false, vertical: true)
                        .frame(maxWidth: .infinity, alignment: .leading)
                    Button("Set") {
                        let keys = typed.keys
                        recording = false
                        set(keys)
                    }
                    .buttonStyle(.borderedProminent)
                }
            }
        }
        .onChange(of: recording) { _, on in
            if on { start() } else { stop() }
        }
        .onAppear {
            if recording { start() }
        }
        .onDisappear(perform: stop)
    }

    /// What VoiceOver says for the keys.
    private var spoken: String {
        keys.isEmpty ? "Record the shortcut" : "Shortcut \(shortcutLabel(keys)). Record a new one"
    }

    private func start() {
        guard monitor == nil else { return }
        typed = nil
        unknown = false
        // So typing the tiling shortcut here doesn't switch tiling.
        gestos_pause_shortcut(true)
        monitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { event in
            if event.keyCode == 53 {
                recording = false
                return nil
            }
            let flags = UInt64(event.modifierFlags.intersection(.deviceIndependentFlagsMask).rawValue)
            if let pressed = taken(gestos_shortcut_text(event.keyCode, flags)) {
                unknown = false
                if let said = notice?(pressed) {
                    typed = (pressed, said)
                } else {
                    recording = false
                    set(pressed)
                }
            } else {
                unknown = true
            }
            return nil
        }
    }

    private func stop() {
        if let monitor {
            NSEvent.removeMonitor(monitor)
            gestos_pause_shortcut(false)
        }
        monitor = nil
        typed = nil
        unknown = false
    }
}

/// "Edit Command": the command, with room for it, whether it's given the variables, and a menu
/// of them, as the Linux app's command window.
struct CommandSheet: View {
    @State var command: String
    @State var variables: Bool
    let set: (String, Bool) -> Void
    let cancel: () -> Void
    @StateObject private var inserter = VariableInserter()

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Edit Command").font(.headline).frame(maxWidth: .infinity)
            ScriptTextView(text: $command, monospaced: true, inserter: inserter)
                .frame(minHeight: 140)
                .overlay(alignment: .topLeading) {
                    if command.isEmpty {
                        Text("e.g. open -a Notes").foregroundStyle(.tertiary).font(.body.monospaced())
                            .padding(.horizontal, 9).padding(.vertical, 7).allowsHitTesting(false)
                    }
                }
                .accessibilityLabel("Command")
            VariablesControls(variables: $variables, target: .command, inserter: inserter)
            HStack {
                Spacer()
                Button("Cancel", role: .cancel, action: cancel)
                    .keyboardShortcut(.cancelAction)
                Button("Set") { set(command, variables) }
                    .keyboardShortcut(.defaultAction)
                    .disabled(command.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            }
        }
        .padding(20)
        .frame(width: 520)
    }
}

/// Dots on the area a gesture is drawn in, as on graph paper.
struct DotGrid: View {
    var body: some View {
        Canvas { context, size in
            let gap: CGFloat = 22
            var y = gap / 2
            while y < size.height {
                var x = gap / 2
                while x < size.width {
                    context.fill(Path(ellipseIn: CGRect(x: x - 1.2, y: y - 1.2, width: 2.4, height: 2.4)), with: .color(Color.primary.opacity(0.12)))
                    x += gap
                }
                y += gap
            }
        }
        .accessibilityHidden(true)
    }
}

/// One moment of drawing a gesture, under the area it's drawn in: done, now, or still to come.
struct StepChip: View {
    enum Progress { case done, now, later }

    let number: Int
    let text: String
    let state: Progress

    var body: some View {
        HStack(spacing: 6) {
            Group {
                if state == .done {
                    Image(systemName: "checkmark")
                } else {
                    Text("\(number)")
                }
            }
            .font(.caption.weight(.bold))
            .frame(width: 18, height: 18)
            .background(state == .now ? Color.black.opacity(0.75) : Color.primary.opacity(0.1), in: Circle())
            .foregroundStyle(state == .now ? Color.white : Color.primary)
            Text(text)
                .font(.callout.weight(.semibold))
                .lineLimit(1)
        }
        .padding(.leading, 6)
        .padding(.trailing, 12)
        .padding(.vertical, 5)
        .background(background, in: Capsule())
        .foregroundStyle(state == .now ? Color.black : state == .done ? Color.accentColor : Color.secondary)
        .animation(.easeOut(duration: 0.2), value: state)
    }

    private var background: Color {
        switch state {
        case .now: return Color(red: 0.29, green: 0.64, blue: 1)
        case .done: return Color.accentColor.opacity(0.18)
        case .later: return Color.primary.opacity(0.07)
        }
    }
}
