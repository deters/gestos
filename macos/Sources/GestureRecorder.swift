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
            panel.appearance = NSAppearance(named: .darkAqua)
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
    static var shade: some View { Color.black.opacity(0.75).ignoresSafeArea() }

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
        VStack(spacing: 20) {
            Text(title)
                .font(.title.weight(.semibold))
                .multilineTextAlignment(.center)
            area
            caption
                .foregroundStyle(.secondary)
                .multilineTextAlignment(.center)
            HStack(spacing: 12) {
                Button("Cancel", role: .cancel, action: cancel)
                    .keyboardShortcut(.cancelAction)
                if let clear, current != nil, drawing == nil {
                    Button("Clear Gesture", action: clear)
                }
                if let drawing {
                    Button("Set") {
                        stop()
                        drawn(drawing)
                    }
                    .keyboardShortcut(.defaultAction)
                }
            }
            .controlSize(.large)
        }
        .font(.title3)
        .frame(maxWidth: 640)
        .padding(40)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(Self.shade)
        .environment(\.colorScheme, .dark)
        .onAppear(perform: start)
        .onDisappear(perform: stop)
    }

    private var title: String {
        let what = name.isEmpty ? "Draw a gesture" : "Draw a gesture for “\(name)”"
        return apps.isEmpty ? what : what + " in " + ListFormatter.localizedString(byJoining: apps.map(appName))
    }

    /// The drawing, or until there's one, a mouse that shows how, with the button it's drawn with,
    /// as gestures are drawn anywhere on the screen. Over it, the keys held now, or else those the
    /// drawing was made with.
    private var area: some View {
        VStack(spacing: 12) {
            HeldKeycaps(held: held != HeldKeys() ? held : shown?.held ?? held).frame(height: 28)
            if let shown {
                GestureShape(points: shown.points)
            } else {
                GestureDemo(button: GestosModel.shared.settings.drawButton)
                Text(drawHint).multilineTextAlignment(.center)
            }
        }
        .frame(height: 280)
    }

    private var shown: Drawing? { drawing ?? current }

    /// The one thing to say under the drawing.
    @ViewBuilder private var caption: some View {
        if let similar {
            Label("Very similar to “\(similar)”", systemImage: "exclamationmark.triangle")
        } else if shown != nil {
            Text("Draw again to replace it")
        } else {
            Text("To add keys, hold ⌃ ⌥ ⇧ or ⌘ while you draw")
        }
    }

    /// What a gesture is drawn with, as Linux names the button.
    private var drawHint: String {
        let settings = GestosModel.shared.settings
        let button = drawButtons.first { $0.1 == settings.drawButton }?.0 ?? "Right"
        let mouse = "Hold the \(button.lowercased()) button and draw"
        guard settings.trackpadFingers != 0 else { return mouse }
        return mouse + ", or use \(settings.trackpadFingers == 3 ? "three" : "four") fingers on the trackpad"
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
