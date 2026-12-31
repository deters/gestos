// Action wheels, as on Linux: up to eight actions around the pointer, one in each direction, that
// a gesture opens. Moving the pointer toward one picks it, and a click of the gesture button runs
// it, or, if the user chose that, moving past the wheel's edge there. A click in the middle, Escape,
// or a while without an action closes it. Each wheel is changed in a window of its own, which chooses
// what each slot does.

import SwiftUI

// MARK: - The geometry, as on Linux

private enum WheelGeometry {
    /// A disc, with each slot's icon and label on it, in the direction the slot is. The slots fit
    /// between the middle and the disc's edge without touching each other.
    static let radius: CGFloat = 180
    static let slotDistance: CGFloat = 120
    static let slotWidth: CGFloat = 84
    static let slotHeight: CGFloat = 58
    static let centerRadius: CGFloat = 40
    /// With Swipe, the disc has an edge, in a part for each action, that lights up as the pointer
    /// goes past it. The wheel stays for that long, so it's seen.
    static let edgeWidth: CGFloat = 6
    /// Between the edge's parts, on each side, in degrees.
    static let edgeGap: CGFloat = 1.7
    static let litMillis = 120
    /// How far from the middle the pointer goes before a slot is picked.
    static let deadZone: CGFloat = 28
    /// How far the wheel reaches from its middle.
    static let reach = radius + 8

    /// The slot the pointer picks this far from the middle, with y going down: none near the
    /// middle, and otherwise the direction it's closest to, 0 being up, clockwise.
    static func slot(dx: CGFloat, dyDown: CGFloat) -> Int? {
        guard hypot(dx, dyDown) >= deadZone else { return nil }
        var degrees = atan2(dx, -dyDown) * 180 / .pi
        if degrees < 0 { degrees += 360 }
        return Int((degrees / 45).rounded()) % 8
    }

    /// Where a slot's middle is from the wheel's, with y going down, scaled across and down.
    static func offset(_ slot: Int, across: CGFloat, down: CGFloat) -> CGPoint {
        let angle = CGFloat(slot) * .pi / 4
        return CGPoint(x: across * sin(angle), y: -down * cos(angle))
    }
}

// MARK: - The wheel at the pointer

private struct WheelSlotShown: Decodable {
    var label: String
    var symbol: String
    var opensWheel: Bool
}

private struct WheelToShow: Decodable {
    var name: String
    var slots: [WheelSlotShown?]
    /// Whether moving past its edge runs the action there, without a click.
    var swipe: Bool
    /// How long it stays open without an action.
    var closeAfterMs: Int
}

/// Draws the wheel, with y going down, and follows the pointer and its clicks.
private final class WheelView: NSView {
    var wheel: WheelToShow
    var center: CGPoint
    var picked: Int?
    var clicked: (Int?) -> Void
    var moved: () -> Void = {}
    /// Whether the pointer has been in the middle since it last went out past the edge. Near the
    /// screen's edge the wheel can open away from the pointer, which isn't choosing anything.
    private var fromMiddle = false
    /// The slot whose edge the pointer went past. Its action runs in a moment, whatever comes next.
    private(set) var lit: Int?

    init(frame: NSRect, wheel: WheelToShow, center: CGPoint, clicked: @escaping (Int?) -> Void) {
        self.wheel = wheel
        self.center = center
        self.clicked = clicked
        super.init(frame: frame)
    }

    required init?(coder: NSCoder) { nil }

    override var isFlipped: Bool { true }
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }

    override func updateTrackingAreas() {
        trackingAreas.forEach(removeTrackingArea)
        addTrackingArea(NSTrackingArea(rect: bounds, options: [.mouseMoved, .activeAlways, .inVisibleRect],
                                       owner: self, userInfo: nil))
        super.updateTrackingAreas()
    }

    private func slot(at point: CGPoint) -> Int? {
        guard let slot = WheelGeometry.slot(dx: point.x - center.x, dyDown: point.y - center.y),
              slot < wheel.slots.count, wheel.slots[slot] != nil else { return nil }
        return slot
    }

    func follow(_ point: CGPoint) {
        guard lit == nil else { return }
        let slot = slot(at: point)
        if slot != picked {
            picked = slot
            needsDisplay = true
        }
        guard wheel.swipe else { return }
        let (dx, dy) = (point.x - center.x, point.y - center.y)
        if hypot(dx, dy) < WheelGeometry.deadZone {
            fromMiddle = true
        } else if fromMiddle && hypot(dx, dy) >= WheelGeometry.radius {
            fromMiddle = false
            guard let slot else { return }
            lit = slot
            needsDisplay = true
            DispatchQueue.main.asyncAfter(deadline: .now() + .milliseconds(WheelGeometry.litMillis)) { [weak self] in
                self?.clicked(slot)
            }
        }
    }

    override func mouseMoved(with event: NSEvent) {
        moved()
        follow(convert(event.locationInWindow, from: nil))
    }

    // Any button runs what's picked, as the gesture button's click comes here like any other.
    // Nothing picked closes the wheel.
    private func click(_ event: NSEvent) {
        guard lit == nil else { return }
        clicked(slot(at: convert(event.locationInWindow, from: nil)))
    }

    override func mouseDown(with event: NSEvent) { click(event) }
    override func rightMouseDown(with event: NSEvent) { click(event) }
    override func otherMouseDown(with event: NSEvent) { click(event) }

    override func draw(_ dirtyRect: NSRect) {
        NSColor.clear.setFill()
        dirtyRect.fill(using: .copy)

        func circle(_ middle: CGPoint, _ radius: CGFloat) -> NSBezierPath {
            NSBezierPath(ovalIn: NSRect(x: middle.x - radius, y: middle.y - radius, width: 2 * radius, height: 2 * radius))
        }
        // A slot's part of a circle around the middle, in degrees from the right. With y going
        // down, they go clockwise.
        func arc(_ path: NSBezierPath, _ slot: Int, radius: CGFloat, gap: CGFloat = 0, back: Bool = false) {
            let middle = CGFloat(slot) * 45 - 90
            let (start, end) = (middle - 22.5 + gap, middle + 22.5 - gap)
            path.appendArc(withCenter: center, radius: radius, startAngle: back ? end : start,
                           endAngle: back ? start : end, clockwise: back)
        }

        NSColor(calibratedRed: 0.1, green: 0.1, blue: 0.12, alpha: 0.8).setFill()
        circle(center, WheelGeometry.radius).fill()

        if let picked {
            // The picked direction's part of the disc, from the middle circle out.
            let wedge = NSBezierPath()
            arc(wedge, picked, radius: WheelGeometry.radius)
            arc(wedge, picked, radius: WheelGeometry.centerRadius, back: true)
            wedge.close()
            NSColor.controlAccentColor.withAlphaComponent(0.75).setFill()
            wedge.fill()
        }

        if wheel.swipe {
            for (index, slot) in wheel.slots.enumerated() {
                guard let slot else { continue }
                let edge = NSBezierPath()
                edge.lineWidth = WheelGeometry.edgeWidth
                arc(edge, index, radius: WheelGeometry.radius - WheelGeometry.edgeWidth / 2, gap: WheelGeometry.edgeGap)
                if index == lit {
                    NSColor(calibratedRed: 1, green: 0.82, blue: 0.25, alpha: 1).setStroke()
                } else if slot.opensWheel {
                    // Opening another wheel has a color of its own.
                    NSColor(calibratedRed: 0.24, green: 0.88, blue: 0.76, alpha: 0.95).setStroke()
                } else {
                    NSColor.white.withAlphaComponent(0.75).setStroke()
                }
                edge.stroke()
            }
        }

        let r = WheelGeometry.centerRadius
        NSColor(calibratedRed: 0.06, green: 0.06, blue: 0.08, alpha: 1).setFill()
        circle(center, r).fill()
        draw(text: wheel.name, in: NSRect(x: center.x - r + 5, y: center.y - 8, width: 2 * r - 10, height: 16), bold: true)

        for (index, slot) in wheel.slots.enumerated() where index < 8 {
            let offset = WheelGeometry.offset(index, across: WheelGeometry.slotDistance, down: WheelGeometry.slotDistance)
            let middle = CGPoint(x: center.x + offset.x, y: center.y + offset.y)
            guard let slot else {
                NSColor.white.withAlphaComponent(0.25).setFill()
                circle(middle, 5).fill()
                continue
            }
            // The icon and the label together, in the middle of the slot, whether the label takes
            // one line or two.
            let label = attributed(slot.opensWheel ? "\(slot.label) ›" : slot.label, bold: false)
            let iconHeight: CGFloat = 20
            let most = WheelGeometry.slotHeight - iconHeight - 3
            let needed = label.boundingRect(with: NSSize(width: WheelGeometry.slotWidth, height: .greatestFiniteMagnitude),
                                            options: [.usesLineFragmentOrigin]).height.rounded(.up)
            let labelHeight = min(needed, most)
            let top = middle.y - (iconHeight + 3 + labelHeight) / 2
            let configuration = NSImage.SymbolConfiguration(pointSize: 15, weight: .medium)
                .applying(NSImage.SymbolConfiguration(paletteColors: [.white]))
            if let image = NSImage(systemSymbolName: slot.symbol, accessibilityDescription: nil)?
                .withSymbolConfiguration(configuration) {
                let size = image.size
                image.draw(in: NSRect(x: middle.x - size.width / 2, y: top + (iconHeight - size.height) / 2,
                                      width: size.width, height: size.height),
                           from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: true, hints: nil)
            }
            label.draw(with: NSRect(x: middle.x - WheelGeometry.slotWidth / 2, y: top + iconHeight + 3,
                                    width: WheelGeometry.slotWidth, height: labelHeight),
                       options: [.usesLineFragmentOrigin, .truncatesLastVisibleLine])
        }
    }

    private func attributed(_ text: String, bold: Bool) -> NSAttributedString {
        let paragraph = NSMutableParagraphStyle()
        paragraph.alignment = .center
        // A label can take two lines. The name in the middle has room for one.
        paragraph.lineBreakMode = bold ? .byTruncatingTail : .byWordWrapping
        return NSAttributedString(string: text, attributes: [
            .font: NSFont.systemFont(ofSize: 11, weight: bold ? .bold : .medium),
            .foregroundColor: NSColor.white,
            .paragraphStyle: paragraph,
        ])
    }

    private func draw(text: String, in rect: NSRect, bold: Bool) {
        attributed(text, bold: bold).draw(with: rect, options: [.usesLineFragmentOrigin, .truncatesLastVisibleLine])
    }
}

/// The wheel's window, over the whole screen the pointer is on, so it gets the pointer's moves and
/// the click. It doesn't take the app in front out of the front, which the action acts on.
private final class WheelWindow: NSPanel {
    override var canBecomeKey: Bool { false }
}

enum WheelPanel {
    private static var panel: WheelWindow?
    private static var monitors: [Any] = []
    private static var timeout: DispatchWorkItem?
    /// When the pointer last moved, or else when the wheel opened.
    private static var lastMove = DispatchTime.now()

    static func show(_ json: String) {
        guard let data = json.data(using: .utf8), let wheel = try? JSONDecoder().decode(WheelToShow.self, from: data),
              wheel.slots.count == 8 else {
            gestos_wheel_chosen(-1)
            return
        }
        let pointer = NSEvent.mouseLocation
        guard let screen = NSScreen.screens.first(where: { NSMouseInRect(pointer, $0.frame, false) }) ?? NSScreen.main else {
            gestos_wheel_chosen(-1)
            return
        }
        // A wheel opened from another's slot takes its place.
        close()
        let frame = screen.frame
        // At the pointer, moved in from the edges where it would be cut off.
        func placed(_ at: CGFloat, _ start: CGFloat, _ size: CGFloat, _ reach: CGFloat) -> CGFloat {
            size <= 2 * reach ? start + size / 2 : min(max(at, start + reach), start + size - reach)
        }
        let center = CGPoint(x: placed(pointer.x, frame.minX, frame.width, WheelGeometry.reach),
                             y: placed(pointer.y, frame.minY, frame.height, WheelGeometry.reach))
        if center != pointer, let primary = NSScreen.screens.first {
            // The pointer goes to the middle with the wheel, so it starts on nothing.
            CGWarpMouseCursorPosition(CGPoint(x: center.x, y: primary.frame.maxY - center.y))
            CGAssociateMouseAndMouseCursorPosition(1)
        }

        let panel = WheelWindow(contentRect: frame, styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
        panel.isOpaque = false
        panel.backgroundColor = .clear
        panel.hasShadow = false
        panel.level = .popUpMenu
        panel.isReleasedWhenClosed = false
        panel.acceptsMouseMovedEvents = true
        panel.collectionBehavior = [.canJoinAllSpaces, .stationary, .fullScreenAuxiliary, .ignoresCycle]
        let view = WheelView(frame: NSRect(origin: .zero, size: frame.size), wheel: wheel,
                             center: CGPoint(x: center.x - frame.minX, y: frame.maxY - center.y)) { finish($0) }
        panel.contentView = view
        panel.setFrame(frame, display: true)
        self.panel = panel
        panel.orderFrontRegardless()
        // Where the pointer is now, as it's only reported once it moves.
        func followPointer() {
            let at = NSEvent.mouseLocation
            view.follow(CGPoint(x: at.x - frame.minX, y: frame.maxY - at.y))
        }
        followPointer()
        lastMove = .now()
        view.moved = { lastMove = .now() }
        // Moved fast, the pointer can go on to another screen, which the wheel doesn't cover.
        if let moves = NSEvent.addGlobalMonitorForEvents(matching: .mouseMoved, handler: { _ in
            lastMove = .now()
            if wheel.swipe { followPointer() }
        }) {
            monitors.append(moves)
        }

        // A click on another screen closes it, as the wheel only covers this one.
        if let clicks = NSEvent.addGlobalMonitorForEvents(matching: [.leftMouseDown, .rightMouseDown, .otherMouseDown], handler: { _ in
            finish(nil)
        }) {
            monitors.append(clicks)
        }
        // Escape, watched for while the app in front keeps the keyboard.
        if let keys = NSEvent.addGlobalMonitorForEvents(matching: .keyDown, handler: { event in
            if event.keyCode == 53 { finish(nil) }
        }) {
            monitors.append(keys)
        }
        closeOnceStill(view, after: .milliseconds(wheel.closeAfterMs))
    }

    /// Closes the wheel once the pointer hasn't moved for this long, though not once an action is
    /// about to run.
    private static func closeOnceStill(_ view: WheelView, after still: DispatchTimeInterval) {
        let check = DispatchWorkItem { [weak view] in
            guard let view, view.lit == nil else { return }
            if lastMove + still > .now() {
                closeOnceStill(view, after: still)
            } else {
                finish(nil)
            }
        }
        timeout = check
        DispatchQueue.main.asyncAfter(deadline: lastMove + still, execute: check)
    }

    private static func close() {
        timeout?.cancel()
        timeout = nil
        monitors.forEach(NSEvent.removeMonitor)
        monitors = []
        panel?.orderOut(nil)
        panel = nil
    }

    /// Runs the action of the slot picked, or none.
    private static func finish(_ slot: Int?) {
        guard panel != nil else { return }
        close()
        gestos_wheel_chosen(Int32(slot ?? -1))
    }
}

// MARK: - Changing a wheel

struct WheelPageSlot: Decodable, Hashable {
    var direction: String
    var action: String?
    var label: String
    var symbol: String
    var opensWheel: Bool
    var changed: Bool
    var defaultLabel: String?
}

struct WheelPage: Decodable, Identifiable, Hashable {
    var id: String
    var name: String
    var builtIn: Bool
    var changed: Bool
    var slots: [WheelPageSlot]
    /// Its name where it isn't clear that it's a wheel.
    var title: String
}

private struct WheelsContent: Decodable {
    var wheels: [WheelPage]
}

extension WheelPage {
    static func find(_ id: String) -> WheelPage? {
        guard case .success(let content) = answer(gestos_wheels(), as: WheelsContent.self) else { return nil }
        return content.wheels.first { $0.id == id }
    }
}

struct WheelAction: Decodable, Hashable {
    var action: String
    var name: String
    var symbol: String
}

struct WheelActionGroup: Decodable, Hashable {
    var name: String
    var symbol: String
    var own: Bool
    var actions: [WheelAction]
}

/// A change to the wheels, as Rust takes it.
struct WheelChange: Encodable {
    var kind: String
    var wheel: String?
    var slot: Int?
    var action: String?
    var name: String?
}

/// The slot whose action is being chosen.
private struct SlotPick: Identifiable {
    var wheel: WheelPage
    var slot: Int
    var id: String { "\(wheel.id)-\(slot)" }
}

/// Changes a wheel's slots, Gestos's own or one of the user's. A new one is then in the list, where
/// its details set its gesture, and one left without actions or a name isn't kept.
struct WheelSheet: View {
    let id: String
    let isNew: Bool
    let close: () -> Void
    @ObservedObject private var model = GesturesWindowModel.shared
    @State private var wheel: WheelPage?
    /// The name a new wheel was made with.
    @State private var firstName: String?
    @State private var picking: SlotPick?
    @State private var renaming = false
    @State private var newName = ""
    @State private var removing = false
    @State private var problem: String?

    var body: some View {
        VStack(spacing: 18) {
            VStack(spacing: 6) {
                Text(wheel?.title ?? "").font(.headline)
                Text("Click a slot to choose its action").foregroundStyle(.secondary)
            }
            if let wheel {
                WheelEditor(wheel: wheel) { slot in picking = SlotPick(wheel: wheel, slot: slot) }
                HStack(spacing: 12) {
                    if wheel.builtIn {
                        Button("Restore Wheel") { apply(WheelChange(kind: "restore_wheel", wheel: id)) }
                            .disabled(!wheel.changed)
                            .help("Make every slot do what Gestos has there")
                    } else if isNew {
                        // Once made, its details do both.
                        Button("Rename…") {
                            newName = wheel.name
                            renaming = true
                        }
                        Button("Delete Wheel", role: .destructive) { removing = true }
                    }
                    Spacer()
                    Button("Done", action: done).keyboardShortcut(.defaultAction)
                }
            }
            if let problem {
                Label(problem, systemImage: "exclamationmark.circle").foregroundStyle(.red)
            }
        }
        .padding(24)
        .frame(width: 524)
        // Escape is done too, as every change is saved as it's made.
        .interactiveDismissDisabled()
        .onExitCommand(perform: done)
        .onAppear(perform: load)
        .sheet(item: $picking) { pick in
            SlotPicker(wheel: pick.wheel, slot: pick.slot) { change in
                picking = nil
                if let change { apply(change) }
            }
        }
        .alert("Rename Wheel", isPresented: $renaming) {
            TextField("Name", text: $newName)
            Button("Cancel", role: .cancel) {}
            Button("Rename") { apply(WheelChange(kind: "rename", wheel: id, name: newName)) }
        }
        .confirmationDialog("Delete the wheel \u{201c}\(wheel?.name ?? "")\u{201d}?", isPresented: $removing) {
            Button("Delete", role: .destructive) {
                if apply(WheelChange(kind: "remove", wheel: id)) { close() }
            }
        }
    }

    private func load() {
        guard let found = WheelPage.find(id) else { return }
        wheel = found
        if firstName == nil { firstName = wheel?.name }
    }

    /// Saves a change, shows it, and has every page read itself again, as the wheels are actions too.
    /// Whether it was saved.
    @discardableResult
    private func apply(_ change: WheelChange) -> Bool {
        switch call(gestos_change_wheels, change, as: String.self) {
        case .success:
            problem = nil
            load()
            model.changed()
            return true
        case .failure(let failure):
            problem = failure
            return false
        }
    }

    private func done() {
        guard isNew, let wheel else {
            close()
            return
        }
        // Its row, which sets its gesture, is selected. One left as it was made isn't kept.
        if wheel.name == firstName, wheel.slots.allSatisfy({ $0.action == nil }) {
            apply(WheelChange(kind: "remove", wheel: id))
        } else {
            model.pageSearch = ""
            model.selected = OptionShown.wheelRowID(id)
            model.changed()
        }
        close()
    }
}

/// The wheel as it opens, smaller: its eight slots around its name, each a button that chooses its
/// action. A slot changed in Gestos's wheel has a yellow dot.
private struct WheelEditor: View {
    let wheel: WheelPage
    let choose: (Int) -> Void
    private let across: CGFloat = 172
    private let down: CGFloat = 104
    private let slotWidth: CGFloat = 120
    private let slotHeight: CGFloat = 54
    private var width: CGFloat { 2 * across + slotWidth + 12 }
    private var height: CGFloat { 2 * down + slotHeight + 12 }

    var body: some View {
        ZStack {
            Ellipse()
                .fill(Color.primary.opacity(0.06))
                .frame(width: 2 * (across + 30), height: 2 * (down + 30))
            Circle()
                .fill(Color.primary.opacity(0.1))
                .frame(width: 80, height: 80)
            Text(wheel.name).font(.headline).lineLimit(1).frame(width: 72)
            ForEach(Array(wheel.slots.enumerated()), id: \.offset) { index, slot in
                let offset = WheelGeometry.offset(index, across: across, down: down)
                slotButton(slot, index)
                    .position(x: width / 2 + offset.x, y: height / 2 + offset.y)
            }
        }
        .frame(width: width, height: height)
    }

    private func slotButton(_ slot: WheelPageSlot, _ index: Int) -> some View {
        let empty = slot.action == nil
        var help = "\(slot.direction): \(empty ? "empty" : slot.label)"
        if slot.changed {
            help += "\nChanged. Gestos has \(slot.defaultLabel ?? "nothing") here."
        }
        return Button {
            choose(index)
        } label: {
            VStack(spacing: 3) {
                if !empty {
                    Image(systemName: slot.symbol)
                }
                Text(slot.opensWheel ? "\(slot.label) ›" : slot.label)
                    .lineLimit(1)
                    .truncationMode(.tail)
            }
            .foregroundStyle(empty ? .secondary : .primary)
            .frame(width: slotWidth, height: slotHeight)
            .background {
                if empty {
                    RoundedRectangle(cornerRadius: 14)
                        .strokeBorder(Color.secondary.opacity(0.5), style: StrokeStyle(lineWidth: 1.5, dash: [5, 4]))
                } else {
                    RoundedRectangle(cornerRadius: 14).fill(Color(nsColor: .controlBackgroundColor))
                    RoundedRectangle(cornerRadius: 14).strokeBorder(Color(nsColor: .separatorColor))
                }
            }
            .overlay(alignment: .topTrailing) {
                if slot.changed {
                    Circle().fill(Color.yellow).frame(width: 10, height: 10).padding(3)
                }
            }
            .contentShape(RoundedRectangle(cornerRadius: 14))
        }
        .buttonStyle(.plain)
        .help(help)
        .accessibilityLabel(help)
    }
}

/// Chooses what a slot does: an action from the list, which can be searched, another wheel, or
/// nothing. It starts with the wheel's own kinds of actions, before the
/// rest. A slot of Gestos's wheel that was changed says what Gestos has there, and puts it back.
private struct SlotPicker: View {
    let wheel: WheelPage
    let slot: Int
    let done: (WheelChange?) -> Void
    @State private var groups: [WheelActionGroup] = []

    var body: some View {
        let current = wheel.slots[slot]
        VStack(alignment: .leading, spacing: 12) {
            Text("\(wheel.name) – \(current.direction)").font(.headline)
            if current.changed {
                HStack {
                    VStack(alignment: .leading) {
                        Text("You changed this slot")
                        Text("Gestos has \(current.defaultLabel ?? "nothing") here.").foregroundStyle(.secondary)
                    }
                    Spacer()
                    Button("Restore Default") { done(WheelChange(kind: "restore_slot", wheel: wheel.id, slot: slot)) }
                }
                .padding(10)
                .background(RoundedRectangle(cornerRadius: 8).fill(Color.primary.opacity(0.05)))
            }
            ActionChooser(groups: groups) { action in
                done(WheelChange(kind: "slot", wheel: wheel.id, slot: slot, action: action.action))
            } beside: {
                Button("Empty") { done(WheelChange(kind: "slot", wheel: wheel.id, slot: slot)) }
                    .help("Leave this slot empty")
            }
            HStack {
                Spacer()
                Button("Cancel", role: .cancel) { done(nil) }
                    .keyboardShortcut(.cancelAction)
            }
        }
        .padding(16)
        .frame(width: 460, height: 600)
        .onAppear {
            if case .success(let found) = wheel.id.withCString({ answer(gestos_wheel_actions($0), as: [WheelActionGroup].self) }) {
                groups = found
            }
        }
    }
}

/// An action chosen from their categories, or from a search of them all, for an action wheel's slot
/// or a step.
struct ActionChooser<Beside: View>: View {
    let groups: [WheelActionGroup]
    let pick: (WheelAction) -> Void
    /// What's beside the search.
    @ViewBuilder let beside: () -> Beside
    @State private var search = ""
    /// The category whose actions show, by name, or none for the list of categories.
    @State private var opened: String?
    @FocusState private var searching: Bool

    private func matches(_ action: WheelAction) -> Bool {
        let fold = { (text: String) in text.folding(options: [.caseInsensitive, .diacriticInsensitive], locale: nil) }
        let name = fold(action.name)
        return fold(search).split(separator: " ").allSatisfy { name.contains($0) }
    }

    private var searchingText: Bool { !search.trimmingCharacters(in: .whitespaces).isEmpty }

    /// While searching, the actions of every category that match, in one list.
    private var found: [(group: WheelActionGroup, action: WheelAction)] {
        groups.flatMap { group in group.actions.filter(matches).map { (group: group, action: $0) } }
    }

    private func actionRow(_ action: WheelAction, in group: String? = nil) -> some View {
        Button { pick(action) } label: {
            HStack {
                Label(action.name, systemImage: action.symbol)
                Spacer()
                if let group {
                    Text(group).foregroundStyle(.secondary)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                TextField("Search actions", text: $search)
                    .textFieldStyle(.roundedBorder)
                    .focused($searching)
                    // Return picks the first action that shows, as in a list of commands.
                    .onSubmit {
                        if let first = found.first {
                            pick(first.action)
                        }
                    }
                beside()
            }
            // The categories, each with a chevron, as a Mac's menus have, then the actions of the
            // one opened. A search lists the actions of every category together.
            if searchingText {
                List {
                    ForEach(found, id: \.action.action) { item in
                        actionRow(item.action, in: item.group.name)
                    }
                }
                .overlay {
                    if found.isEmpty && !groups.isEmpty {
                        Text("No actions match.").foregroundStyle(.secondary)
                    }
                }
            } else if let opened, let group = groups.first(where: { $0.name == opened }) {
                Button {
                    self.opened = nil
                } label: {
                    Label("Categories", systemImage: "chevron.left")
                }
                .buttonStyle(.borderless)
                List {
                    Section(group.name) {
                        ForEach(group.actions, id: \.action) { action in
                            actionRow(action)
                        }
                    }
                }
            } else {
                List {
                    ForEach(groups, id: \.name) { group in
                        Button { opened = group.name } label: {
                            HStack {
                                Label(group.name, systemImage: group.symbol)
                                Spacer()
                                Image(systemName: "chevron.right")
                                    .font(.footnote)
                                    .foregroundStyle(.tertiary)
                            }
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                    }
                }
            }
        }
        .onAppear { searching = true }
    }
}
