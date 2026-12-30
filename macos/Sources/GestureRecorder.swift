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

/// Modifier keys as keycaps, lit when they're held, in the order macOS writes them.
struct ModifierKeycaps: View {
    let held: HeldKeys

    var body: some View {
        HStack(spacing: 6) {
            keycap("⌃ Control", held.control)
            keycap("⌥ Option", held.option)
            keycap("⇧ Shift", held.shift)
            keycap("⌘ Command", held.command)
        }
    }

    private func keycap(_ name: String, _ lit: Bool) -> some View {
        Text(name)
            .font(.callout)
            .padding(.horizontal, 8)
            .padding(.vertical, 4)
            .background(lit ? Color.accentColor : Color.secondary.opacity(0.15), in: RoundedRectangle(cornerRadius: 5))
            .foregroundStyle(lit ? Color.white : Color.secondary)
            .accessibilityLabel(lit ? "\(name), held" : name)
    }
}

/// "Draw Gesture": the next gesture drawn with the right button, anywhere, is the one kept, with
/// the keys held while drawing it. Escape leaves the gesture as it was. On the Mac, unlike Linux,
/// the drawing shows here, and drawing again replaces it, until it's set.
struct DrawSheet: View {
    let name: String
    let apps: [String]
    /// The drawing a gesture has, drawn again.
    var initial: Drawing? = nil
    /// The gesture drawn again, which a drawing isn't compared with.
    var except: String? = nil
    /// Deletes the gesture drawn again.
    var delete: (() -> Void)? = nil
    let drawn: (Drawing) -> Void
    let cancel: () -> Void

    @State private var held = HeldKeys()
    @State private var drawnHere = false
    @State private var similar: String?
    @State private var monitor: Any?
    /// The drawing made last, which "Set" keeps.
    @State private var drawing: Drawing?

    var body: some View {
        VStack(spacing: 14) {
            Text("Draw Gesture").font(.headline)
            if !name.isEmpty {
                Text(name).foregroundStyle(.secondary)
            }
            // A mouse shows how, with the button it's drawn with, as gestures aren't drawn here
            // but anywhere, as on Linux.
            Group {
                if let drawing {
                    GestureShape(points: drawing.points)
                } else {
                    GestureDemo(button: GestosModel.shared.settings.drawButton)
                }
            }
            .frame(height: 150)
            Text(drawing == nil ? drawHint : "Draw again to replace it.")
            if let similar {
                Label("Very similar to “\(similar)”", systemImage: "exclamationmark.triangle")
                    .foregroundStyle(.secondary)
            }
            // The keys held now, or else those the drawing was made with.
            ModifierKeycaps(held: held != HeldKeys() ? held : drawing?.held ?? held)
            Text("Hold the keys the gesture needs while you draw it.")
                .font(.callout)
                .foregroundStyle(.secondary)
            if !apps.isEmpty {
                HStack(spacing: 4) {
                    Text("Works in").foregroundStyle(.secondary)
                    ForEach(apps, id: \.self) { app in
                        AppIcon(bundleID: app, size: 16)
                        Text(appName(app))
                    }
                }
                .font(.callout)
            }
            HStack {
                if let delete {
                    // "Clear", with the icon of a key that clears, as GNOME's shortcuts have.
                    Button(role: .destructive) {
                        stop()
                        delete()
                    } label: {
                        Label("Clear", systemImage: "delete.left")
                    }
                    .help("Clear the gesture, which deletes it")
                }
                Spacer()
                Button("Cancel", role: .cancel, action: cancel)
                    .keyboardShortcut(.cancelAction)
                Button("Set") {
                    guard let drawing else { return }
                    stop()
                    drawn(drawing)
                }
                .keyboardShortcut(.defaultAction)
                .disabled(drawing == nil || !drawnHere)
            }
            .padding(.top, 6)
        }
        .padding(24)
        .frame(width: 420)
        .onAppear(perform: start)
        .onDisappear(perform: stop)
    }

    /// What a gesture is drawn with, as Linux names the button.
    private var drawHint: String {
        let button = GestosModel.shared.settings.drawButton
        let name = drawButtons.first { $0.1 == button }?.0 ?? "right"
        let fingers = GestosModel.shared.settings.trackpadFingers
        let mouse = "Use the \(name.lowercased()) button of the mouse"
        return fingers == 0 ? mouse + "." : mouse + ", or \(fingers == 3 ? "three" : "four") fingers on the trackpad."
    }

    private func start() {
        // Each drawing replaces the one before, and the next is waited for.
        if drawing == nil { drawing = initial }
        DrawingInbox.handler = { drawn in
            drawing = drawn
            drawnHere = true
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
