// Action wheels, as on Linux: up to eight actions around the pointer, one in each direction, that
// a gesture opens. Moving the pointer toward one picks it, and a click of the gesture button runs
// it, or, if the user chose that, moving past the wheel's edge there. A click in the middle, Escape,
// or a while without an action closes it. The Action Wheels page shows Gestos's own wheels and the
// user's, and chooses what each slot does.

import SwiftUI

// MARK: - The geometry, as on Linux

private enum WheelGeometry {
    /// Slots are further apart across than down, as they're wider than they're high, so the ones
    /// beside each other don't overlap.
    static let across: CGFloat = 176
    static let down: CGFloat = 112
    static let slotWidth: CGFloat = 120
    static let slotHeight: CGFloat = 52
    static let ringAcross: CGFloat = 212
    static let ringDown: CGFloat = 150
    static let centerRadius: CGFloat = 38
    /// With Swipe, the ring has an edge, in a part for each action, that lights up as the pointer
    /// goes past it. The wheel stays for that long, so it's seen.
    static let edgeWidth: CGFloat = 6
    static let edgeGap: CGFloat = 0.03
    static let litMillis = 120
    /// How far from the middle the pointer goes before a slot is picked.
    static let deadZone: CGFloat = 28
    static let reachAcross = across + slotWidth / 2 + 8
    static let reachDown = down + slotHeight / 2 + 24

    /// The slot the pointer picks this far from the middle, with y going down: none near the
    /// middle, and otherwise the direction it's closest to, 0 being up, clockwise.
    static func slot(dx: CGFloat, dyDown: CGFloat) -> Int? {
        guard hypot(dx, dyDown) >= deadZone else { return nil }
        var degrees = atan2(dx, -dyDown) * 180 / .pi
        if degrees < 0 { degrees += 360 }
        return Int((degrees / 45).rounded()) % 8
    }

    /// Where the ring is in a direction, clockwise from up, from the middle, with y going down.
    static func onRing(_ direction: CGFloat) -> CGPoint {
        let (x, y) = (sin(direction), -cos(direction))
        let reach = 1 / hypot(x / ringAcross, y / ringDown)
        return CGPoint(x: x * reach, y: y * reach)
    }

    /// Whether a point this far from the middle is past the ring's edge.
    static func isPastEdge(dx: CGFloat, dyDown: CGFloat) -> Bool {
        hypot(dx / ringAcross, dyDown / ringDown) >= 1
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
        } else if fromMiddle && WheelGeometry.isPastEdge(dx: dx, dyDown: dy) {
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

        let ring = NSBezierPath(ovalIn: NSRect(x: center.x - WheelGeometry.ringAcross, y: center.y - WheelGeometry.ringDown,
                                               width: 2 * WheelGeometry.ringAcross, height: 2 * WheelGeometry.ringDown))
        NSColor.black.withAlphaComponent(0.42).setFill()
        ring.fill()

        if let picked {
            // The picked direction's part of the ring, from the middle circle out, an eighth wide.
            let wedge = NSBezierPath()
            let steps = 16
            let middle = CGFloat(picked) * .pi / 4
            for step in 0...steps {
                let angle = middle - .pi / 8 + CGFloat(step) * (.pi / 4) / CGFloat(steps)
                let ring = WheelGeometry.onRing(angle)
                let outer = CGPoint(x: center.x + ring.x, y: center.y + ring.y)
                if step == 0 { wedge.move(to: outer) } else { wedge.line(to: outer) }
            }
            for step in (0...steps).reversed() {
                let angle = middle - .pi / 8 + CGFloat(step) * (.pi / 4) / CGFloat(steps)
                let r = WheelGeometry.centerRadius
                wedge.line(to: CGPoint(x: center.x + r * sin(angle), y: center.y - r * cos(angle)))
            }
            wedge.close()
            NSColor.controlAccentColor.withAlphaComponent(0.45).setFill()
            wedge.fill()
        }

        if wheel.swipe {
            for index in wheel.slots.indices where wheel.slots[index] != nil {
                let edge = NSBezierPath()
                edge.lineWidth = WheelGeometry.edgeWidth
                let steps = 16
                let half = CGFloat.pi / 8 - WheelGeometry.edgeGap
                for step in 0...steps {
                    let angle = CGFloat(index) * .pi / 4 - half + CGFloat(step) * 2 * half / CGFloat(steps)
                    let ring = WheelGeometry.onRing(angle)
                    let at = CGPoint(x: center.x + ring.x, y: center.y + ring.y)
                    if step == 0 { edge.move(to: at) } else { edge.line(to: at) }
                }
                (index == lit ? NSColor(calibratedRed: 1, green: 0.82, blue: 0.25, alpha: 1)
                    : NSColor.white.withAlphaComponent(0.55)).setStroke()
                edge.stroke()
            }
        }

        let r = WheelGeometry.centerRadius
        NSColor(calibratedRed: 0.1, green: 0.1, blue: 0.12, alpha: 0.9).setFill()
        NSBezierPath(ovalIn: NSRect(x: center.x - r, y: center.y - r, width: 2 * r, height: 2 * r)).fill()
        draw(text: wheel.name, in: NSRect(x: center.x - r + 5, y: center.y - 8, width: 2 * r - 10, height: 16), bold: true)

        for (index, slot) in wheel.slots.enumerated() where index < 8 {
            let offset = WheelGeometry.offset(index, across: WheelGeometry.across, down: WheelGeometry.down)
            let middle = CGPoint(x: center.x + offset.x, y: center.y + offset.y)
            guard let slot else {
                NSColor.white.withAlphaComponent(0.25).setFill()
                NSBezierPath(ovalIn: NSRect(x: middle.x - 5, y: middle.y - 5, width: 10, height: 10)).fill()
                continue
            }
            let frame = NSRect(x: middle.x - WheelGeometry.slotWidth / 2, y: middle.y - WheelGeometry.slotHeight / 2,
                               width: WheelGeometry.slotWidth, height: WheelGeometry.slotHeight)
            (index == picked ? NSColor.controlAccentColor : NSColor(calibratedRed: 0.14, green: 0.14, blue: 0.16, alpha: 0.94)).setFill()
            NSBezierPath(roundedRect: frame, xRadius: 14, yRadius: 14).fill()
            let configuration = NSImage.SymbolConfiguration(pointSize: 14, weight: .medium)
                .applying(NSImage.SymbolConfiguration(paletteColors: [.white]))
            if let image = NSImage(systemSymbolName: slot.symbol, accessibilityDescription: nil)?
                .withSymbolConfiguration(configuration) {
                let size = image.size
                image.draw(in: NSRect(x: middle.x - size.width / 2, y: frame.minY + 8, width: size.width, height: size.height),
                           from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: true, hints: nil)
            }
            let label = slot.opensWheel ? "\(slot.label) ›" : slot.label
            draw(text: label, in: NSRect(x: frame.minX + 6, y: frame.minY + 28, width: frame.width - 12, height: 16), bold: false)
        }
    }

    private func draw(text: String, in rect: NSRect, bold: Bool) {
        let paragraph = NSMutableParagraphStyle()
        paragraph.alignment = .center
        paragraph.lineBreakMode = .byTruncatingTail
        let attributes: [NSAttributedString.Key: Any] = [
            .font: NSFont.systemFont(ofSize: 11, weight: bold ? .bold : .medium),
            .foregroundColor: NSColor.white,
            .paragraphStyle: paragraph,
        ]
        NSAttributedString(string: text, attributes: attributes)
            .draw(with: rect, options: [.usesLineFragmentOrigin, .truncatesLastVisibleLine])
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
        let center = CGPoint(x: placed(pointer.x, frame.minX, frame.width, WheelGeometry.reachAcross),
                             y: placed(pointer.y, frame.minY, frame.height, WheelGeometry.reachDown))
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
        // Moved fast, the pointer can go on to another screen, which the wheel doesn't cover.
        if wheel.swipe,
           let moves = NSEvent.addGlobalMonitorForEvents(matching: .mouseMoved, handler: { _ in followPointer() }) {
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
        // Not once an action is about to run.
        let cancel = DispatchWorkItem { [weak view] in
            if view?.lit == nil { finish(nil) }
        }
        timeout = cancel
        DispatchQueue.main.asyncAfter(deadline: .now() + .milliseconds(wheel.closeAfterMs), execute: cancel)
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

// MARK: - The Action Wheels page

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
    var gestures: [Shown]
    var opener: OptionShown
}

private struct WheelsContent: Decodable {
    var wheels: [WheelPage]
}

struct WheelAction: Decodable, Hashable {
    var action: String
    var name: String
    var symbol: String
}

struct WheelActionGroup: Decodable, Hashable {
    var name: String
    var own: Bool
    var actions: [WheelAction]
}

/// A change to the wheels, as Rust takes it.
private struct WheelChange: Encodable {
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

/// The wheel shown, kept between visits to the page.
private enum ShownWheel {
    static var id = "window"
}

struct ActionWheelsView: View {
    @ObservedObject private var model = GesturesWindowModel.shared
    @State private var wheels: [WheelPage] = []
    @State private var shown = ShownWheel.id
    @State private var picking: SlotPick?
    @State private var renaming = false
    @State private var newName = ""
    @State private var removing = false

    private var wheel: WheelPage? {
        wheels.first { $0.id == shown } ?? wheels.first
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                Text(GestosModel.shared.settings.wheelsSwipe
                    ? "A gesture can open a wheel of up to eight actions around the pointer. Move the pointer past the edge of the wheel, toward an action, to run it. Click in the middle to close the wheel."
                    : "A gesture can open a wheel of up to eight actions around the pointer. Move the pointer toward an action and click the gesture button to run it. Click in the middle to close the wheel.")
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
                tabs
                if let wheel {
                    WheelEditor(wheel: wheel) { slot in picking = SlotPick(wheel: wheel, slot: slot) }
                        .frame(maxWidth: .infinity)
                    buttons(for: wheel)
                    gestures(of: wheel)
                }
            }
            .padding(24)
            .frame(maxWidth: 600)
            .frame(maxWidth: .infinity)
        }
        .onAppear(perform: load)
        .onChange(of: model.revision) { _, _ in load() }
        .sheet(item: $picking) { pick in
            SlotPicker(wheel: pick.wheel, slot: pick.slot) { change in
                picking = nil
                if let change { apply(change) }
            }
        }
        .alert("Rename Wheel", isPresented: $renaming) {
            TextField("Name", text: $newName)
            Button("Cancel", role: .cancel) {}
            Button("Rename") {
                apply(WheelChange(kind: "rename", wheel: shown, name: newName))
            }
        }
        .confirmationDialog("Delete the wheel \u{201c}\(wheel?.name ?? "")\u{201d}?", isPresented: $removing) {
            Button("Delete", role: .destructive) {
                apply(WheelChange(kind: "remove", wheel: shown))
            }
        } message: {
            Text("Gestures that open it no longer do anything. Slots of other wheels that open it become empty.")
        }
    }

    /// A tab for each wheel, Gestos's first, then a button that makes a new one.
    private var tabs: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 6) {
                ForEach(wheels) { wheel in
                    if wheel.id == (self.wheel?.id ?? "") {
                        Button(wheel.name) { select(wheel.id) }.buttonStyle(.borderedProminent)
                    } else {
                        Button(wheel.name) { select(wheel.id) }.buttonStyle(.bordered)
                            .help(wheel.builtIn ? "" : "One of your wheels")
                    }
                }
                Button {
                    apply(WheelChange(kind: "add"))
                } label: {
                    Label("New Wheel", systemImage: "plus")
                }
                .buttonStyle(.borderless)
                .help("Make a wheel of your own")
            }
        }
    }

    @ViewBuilder
    private func buttons(for wheel: WheelPage) -> some View {
        HStack(spacing: 12) {
            if wheel.builtIn {
                Button("Restore Wheel") { apply(WheelChange(kind: "restore_wheel", wheel: wheel.id)) }
                    .disabled(!wheel.changed)
                    .help("Make every slot do what Gestos has there")
            } else {
                Button("Rename…") {
                    newName = wheel.name
                    renaming = true
                }
                Button("Delete Wheel", role: .destructive) { removing = true }
            }
        }
        .frame(maxWidth: .infinity)
    }

    @ViewBuilder
    private func gestures(of wheel: WheelPage) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack {
                Text("Gestures").font(.headline)
                Spacer()
                Button("Add Gesture…") { model.create(from: wheel.opener) }
                    .help("Draw a gesture that opens this wheel")
            }
            if wheel.gestures.isEmpty {
                Text("No gesture opens this wheel yet.").foregroundStyle(.secondary)
            }
            ForEach(wheel.gestures) { gesture in
                Button {
                    model.edit(gesture)
                } label: {
                    HStack {
                        Text(gesture.name)
                        Spacer()
                        Image(systemName: "chevron.right").foregroundStyle(.tertiary)
                    }
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .padding(.vertical, 4)
            }
        }
    }

    private func select(_ id: String) {
        shown = id
        ShownWheel.id = id
    }

    private func load() {
        if case .success(let content) = answer(gestos_wheels(), as: WheelsContent.self) {
            wheels = content.wheels
        }
    }

    /// Saves a change, shows the wheel it gives, and has every page read itself again, as the
    /// wheels are actions too.
    private func apply(_ change: WheelChange) {
        switch call(gestos_change_wheels, change, as: String.self) {
        case .success(let show):
            select(show)
            load()
            model.changed()
        case .failure(let problem):
            model.problem = problem
        }
    }
}

/// The wheel as it opens, smaller: its eight slots around its name, each a button that chooses its
/// action. A slot changed in Gestos's wheel has a yellow dot.
private struct WheelEditor: View {
    let wheel: WheelPage
    let choose: (Int) -> Void

    private static let across: CGFloat = 172
    private static let down: CGFloat = 104
    private static let slotWidth: CGFloat = 120
    private static let slotHeight: CGFloat = 54
    private static let width = 2 * across + slotWidth + 12
    private static let height = 2 * down + slotHeight + 12

    var body: some View {
        ZStack {
            Ellipse()
                .fill(Color.primary.opacity(0.06))
                .frame(width: 2 * (Self.across + 30), height: 2 * (Self.down + 30))
            Circle()
                .fill(Color.primary.opacity(0.1))
                .frame(width: 80, height: 80)
            Text(wheel.name).font(.headline).lineLimit(1).frame(width: 72)
            ForEach(Array(wheel.slots.enumerated()), id: \.offset) { index, slot in
                let offset = WheelGeometry.offset(index, across: Self.across, down: Self.down)
                slotButton(slot, index)
                    .position(x: Self.width / 2 + offset.x, y: Self.height / 2 + offset.y)
            }
        }
        .frame(width: Self.width, height: Self.height)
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
            .frame(width: Self.slotWidth, height: Self.slotHeight)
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
/// nothing. It starts with the wheel's own kinds of actions, and "Show All Actions" shows the
/// rest. A slot of Gestos's wheel that was changed says what Gestos has there, and puts it back.
private struct SlotPicker: View {
    let wheel: WheelPage
    let slot: Int
    let done: (WheelChange?) -> Void
    @State private var groups: [WheelActionGroup] = []
    @State private var search = ""
    @State private var showAll = false
    @FocusState private var searching: Bool

    private var hasOwn: Bool { groups.contains { $0.own && !$0.actions.isEmpty } && groups.contains { !$0.own } }

    private func matches(_ action: WheelAction) -> Bool {
        let fold = { (text: String) in text.folding(options: [.caseInsensitive, .diacriticInsensitive], locale: nil) }
        let name = fold(action.name)
        return fold(search).split(separator: " ").allSatisfy { name.contains($0) }
    }

    private var shownGroups: [WheelActionGroup] {
        groups
            .filter { showAll || !hasOwn || $0.own }
            .map { WheelActionGroup(name: $0.name, own: $0.own, actions: $0.actions.filter(matches)) }
            .filter { !$0.actions.isEmpty }
    }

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
            HStack {
                TextField("Search actions", text: $search)
                    .textFieldStyle(.roundedBorder)
                    .focused($searching)
                    // Return picks the first action that shows, as in a list of commands.
                    .onSubmit {
                        if let first = shownGroups.first?.actions.first {
                            done(WheelChange(kind: "slot", wheel: wheel.id, slot: slot, action: first.action))
                        }
                    }
                Button("Empty") { done(WheelChange(kind: "slot", wheel: wheel.id, slot: slot)) }
                    .help("Leave this slot empty")
            }
            if hasOwn {
                Toggle("Show all actions", isOn: $showAll)
            }
            List {
                ForEach(shownGroups, id: \.name) { group in
                    Section(group.name) {
                        ForEach(group.actions, id: \.action) { action in
                            Button {
                                done(WheelChange(kind: "slot", wheel: wheel.id, slot: slot, action: action.action))
                            } label: {
                                Label(action.name, systemImage: action.symbol)
                                    .frame(maxWidth: .infinity, alignment: .leading)
                                    .contentShape(Rectangle())
                            }
                            .buttonStyle(.plain)
                        }
                    }
                }
            }
            .overlay {
                if shownGroups.isEmpty && !groups.isEmpty {
                    Text(hasOwn && !showAll ? "No actions match. Try \u{201c}Show all actions\u{201d}." : "No actions match.")
                        .foregroundStyle(.secondary)
                }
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
            searching = true
        }
    }
}
