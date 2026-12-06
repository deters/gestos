// What Gestos shows over other apps, as the Linux app does: a message at the bottom of the screen
// saying what a gesture did, that it failed, or that it wasn't recognized, as the GNOME
// extension's panel; and a card at the pointer with the gestures a drawing is close to, to choose
// which runs, as the Linux gesture chooser. Neither takes the app in front out of the front.

import SwiftUI

/// The material macOS draws its HUDs and menus with, behind a window's content.
struct VisualEffect: NSViewRepresentable {
    let material: NSVisualEffectView.Material
    var cornerRadius: CGFloat

    func makeNSView(context: Context) -> NSVisualEffectView {
        let view = NSVisualEffectView()
        view.material = material
        view.blendingMode = .behindWindow
        view.state = .active
        view.wantsLayer = true
        view.layer?.cornerRadius = cornerRadius
        view.layer?.masksToBounds = true
        return view
    }

    func updateNSView(_ view: NSVisualEffectView, context: Context) {}
}

/// A window over every app and Space that doesn't take the app in front out of the front.
private func floatingPanel<Panel: NSPanel>(_ type: Panel.Type, level: NSWindow.Level) -> Panel {
    let panel = Panel(contentRect: .zero, styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
    panel.isOpaque = false
    panel.backgroundColor = .clear
    panel.hasShadow = true
    panel.level = level
    panel.isReleasedWhenClosed = false
    panel.collectionBehavior = [.canJoinAllSpaces, .stationary, .fullScreenAuxiliary, .ignoresCycle]
    return panel
}

/// The screen the pointer is on.
private func screenWithPointer() -> NSScreen? {
    NSScreen.screens.first { NSMouseInRect(NSEvent.mouseLocation, $0.frame, false) } ?? NSScreen.main
}

// MARK: - Messages

struct Notice: Decodable {
    /// An SF Symbol.
    var symbol: String
    var text: String
    /// A failure stands out, and shows longer, as there's more to read in it.
    var failed: Bool
    /// For what a command printed, the seconds it shows for. It's in a fixed-width font, lined
    /// up on the left, as it printed it.
    var printed: Double?
}

struct NoticeView: View {
    let notice: Notice

    var body: some View {
        HStack(spacing: 10) {
            Image(systemName: notice.symbol)
                // In shades, so a window layout's other windows show apart from the one in front.
                .symbolRenderingMode(.hierarchical)
                .font(.system(size: 17, weight: .medium))
            Text(notice.text)
                .font(notice.printed == nil ? .headline : .body.monospaced())
                .multilineTextAlignment(.leading)
                .lineLimit(notice.printed == nil ? 4 : 24)
                .frame(maxWidth: notice.printed == nil ? 480 : 720, alignment: .leading)
                .fixedSize(horizontal: false, vertical: true)
        }
        .foregroundStyle(.white)
        .padding(.horizontal, 18)
        .padding(.vertical, 10)
        .background {
            if notice.failed {
                RoundedRectangle(cornerRadius: 14).fill(Color(red: 0.47, green: 0.08, blue: 0.08).opacity(0.9))
            } else {
                VisualEffect(material: .hudWindow, cornerRadius: 14)
            }
        }
        .environment(\.colorScheme, .dark)
        .fixedSize()
    }
}

/// A message at the bottom of the screen the pointer is on, which fades away by itself and takes
/// no clicks, as the GNOME extension's panel.
enum NoticePanel {
    private static let shownTime = 1.2
    private static let failedShownTime = 3.5
    private static let bottomMargin: CGFloat = 72

    private static var panel: NSPanel?
    private static var hiding: DispatchWorkItem?

    static func show(_ json: String) {
        guard let data = json.data(using: .utf8), let notice = try? JSONDecoder().decode(Notice.self, from: data),
              let screen = screenWithPointer() else { return }
        let panel = self.panel ?? floatingPanel(NSPanel.self, level: .statusBar)
        panel.ignoresMouseEvents = true
        self.panel = panel
        let content = NSHostingView(rootView: NoticeView(notice: notice))
        let size = content.fittingSize
        panel.contentView = content
        panel.setFrame(NSRect(x: screen.frame.midX - size.width / 2, y: screen.frame.minY + bottomMargin,
                              width: size.width, height: size.height), display: true)
        hiding?.cancel()
        panel.alphaValue = panel.isVisible ? panel.alphaValue : 0
        panel.orderFrontRegardless()
        NSAnimationContext.runAnimationGroup { context in
            context.duration = 0.1
            panel.animator().alphaValue = 1
        }
        let hide = DispatchWorkItem {
            NSAnimationContext.runAnimationGroup({ context in
                context.duration = 0.2
                panel.animator().alphaValue = 0
            }, completionHandler: {
                if panel.alphaValue == 0 { panel.orderOut(nil) }
            })
        }
        hiding = hide
        let shown = notice.printed ?? (notice.failed ? failedShownTime : shownTime)
        DispatchQueue.main.asyncAfter(deadline: .now() + shown, execute: hide)
    }
}

// MARK: - The gesture chooser

struct ChooserEntry: Decodable {
    var name: String
    var description: String
    var points: [[Double]]
}

/// The chooser's window: clicking an option doesn't take the keyboard from the app in front,
/// which a gesture like Close Window acts on.
final class ChoosingPanel: NSPanel {
    override var canBecomeKey: Bool { true }
}

/// Takes the first click, so an option is chosen even though the window isn't the key one.
final class FirstClickHostingView<Content: View>: NSHostingView<Content> {
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
}

private struct ChooserRow: View {
    let entry: ChooserEntry
    let choose: () -> Void
    @State private var hovered = false

    var body: some View {
        Button(action: choose) {
            HStack(spacing: 12) {
                GestureShape(points: entry.points)
                    .frame(width: 72, height: 48)
                VStack(alignment: .leading, spacing: 2) {
                    Text(entry.name).font(.headline)
                    if !entry.description.isEmpty && entry.description != entry.name {
                        Text(entry.description).foregroundStyle(.secondary)
                    }
                }
                Spacer(minLength: 0)
            }
            .padding(.horizontal, 8)
            .padding(.vertical, 6)
            .contentShape(Rectangle())
            .background(hovered ? Color.accentColor.opacity(0.2) : .clear, in: RoundedRectangle(cornerRadius: 6))
        }
        .buttonStyle(.plain)
        .onHover { hovered = $0 }
    }
}

struct ChooserCard: View {
    let entries: [ChooserEntry]
    let choose: (Int) -> Void

    var body: some View {
        VStack(spacing: 4) {
            ForEach(Array(entries.enumerated()), id: \.offset) { index, entry in
                ChooserRow(entry: entry) { choose(index) }
            }
        }
        .frame(minWidth: 260)
        .padding(8)
        .background(VisualEffect(material: .menu, cornerRadius: 12))
        .overlay(RoundedRectangle(cornerRadius: 12).strokeBorder(Color(nsColor: .separatorColor), lineWidth: 0.5))
        .fixedSize()
    }
}

/// The gestures a drawing is close to, on a card at the pointer: clicking one runs it, and
/// Escape, a click anywhere else, or a while without choosing, runs none, as on Linux.
enum ChooserPanel {
    private static let cancelAfter = 15.0
    private static let margin: CGFloat = 12

    private static var panel: ChoosingPanel?
    private static var monitors: [Any] = []
    private static var timeout: DispatchWorkItem?

    static func show(_ json: String) {
        guard let data = json.data(using: .utf8), let entries = try? JSONDecoder().decode([ChooserEntry].self, from: data),
              !entries.isEmpty, let screen = screenWithPointer() else {
            gestos_chosen(-1)
            return
        }
        // A new drawing replaced the choice that was open.
        close()
        let panel = floatingPanel(ChoosingPanel.self, level: .popUpMenu)
        panel.becomesKeyOnlyIfNeeded = true
        self.panel = panel
        let content = FirstClickHostingView(rootView: ChooserCard(entries: entries) { finish($0) })
        let size = content.fittingSize
        panel.contentView = content
        // Centered on the pointer, kept on the screen.
        let pointer = NSEvent.mouseLocation
        let area = screen.visibleFrame
        let x = min(max(pointer.x - size.width / 2, area.minX + margin), area.maxX - size.width - margin)
        let y = min(max(pointer.y - size.height / 2, area.minY + margin), area.maxY - size.height - margin)
        panel.setFrame(NSRect(x: x, y: y, width: size.width, height: size.height), display: true)
        panel.orderFrontRegardless()

        if let clicks = NSEvent.addGlobalMonitorForEvents(matching: [.leftMouseDown, .rightMouseDown, .otherMouseDown], handler: { _ in
            finish(nil)
        }) {
            monitors.append(clicks)
        }
        // Escape, watched for while the app in front keeps the keyboard, as Gestos may.
        if let keys = NSEvent.addGlobalMonitorForEvents(matching: .keyDown, handler: { event in
            if event.keyCode == 53 { finish(nil) }
        }) {
            monitors.append(keys)
        }
        let cancel = DispatchWorkItem { finish(nil) }
        timeout = cancel
        DispatchQueue.main.asyncAfter(deadline: .now() + cancelAfter, execute: cancel)
    }

    private static func close() {
        timeout?.cancel()
        timeout = nil
        monitors.forEach(NSEvent.removeMonitor)
        monitors = []
        panel?.orderOut(nil)
        panel = nil
    }

    /// Runs the gesture chosen, by its place, or none.
    private static func finish(_ index: Int?) {
        guard panel != nil else { return }
        close()
        gestos_chosen(Int32(index ?? -1))
    }
}
