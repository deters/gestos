// The tour of the Gestures window, as the onboarding designs' "Holofote" has it: the window dims,
// and one place in its sidebar at a time stays lit, with a note beside it: "Your Gestures", the
// actions' categories, then Settings. Each step opens its page too: the actions' is the category of
// the gesture just made in the welcome, or the first one with a gesture. It ends back on "Your
// Gestures". It follows the welcome's "Done", and Settings opens it again.

import SwiftUI

/// The places in the sidebar the tour shows, in its order.
enum TourSpot: Int, CaseIterable {
    case gestures, actions, settings

    var title: String {
        switch self {
        case .gestures: return "Your Gestures"
        case .actions: return "Actions"
        case .settings: return "Settings"
        }
    }

    var text: String {
        switch self {
        case .gestures: return "Every gesture you made is here, with its shape and what it does. Click one to change it."
        case .actions: return "Everything Gestos can do, by category. Pick an action and draw a shape for it."
        case .settings: return "The button that draws, the trackpad, tiling, and this tour again."
        }
    }
}

/// Which step of the tour shows, if it's on, and where the sidebar's places are in the window, as
/// their rows say.
final class TourModel: ObservableObject {
    static let shared = TourModel()

    @Published private(set) var step: TourSpot?
    /// Where each row is, in the window, by what it is: "Your Gestures", Settings, or a category.
    @Published private(set) var rows: [String: (spot: TourSpot, frame: CGRect)] = [:]

    /// Starts it once the Gestures window is open, so its rows have said where they are.
    func start() {
        step = nil
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.4) {
            self.show(.gestures)
        }
    }

    func next() {
        guard let step else { return }
        if let next = TourSpot(rawValue: step.rawValue + 1) {
            show(next)
        } else {
            end()
        }
    }

    /// Ends it, back on "Your Gestures".
    func end() {
        step = nil
        let window = GesturesWindowModel.shared
        window.path = []
        window.selection = .gestures
    }

    /// Lights a place, and opens its page.
    private func show(_ spot: TourSpot) {
        step = spot
        let window = GesturesWindowModel.shared
        window.path = []
        switch spot {
        case .gestures: window.selection = .gestures
        case .actions: if let category = actionsShown { window.selection = .category(category) }
        case .settings: window.selection = .settings
        }
    }

    /// The category the tour opens for the actions: the one of the gesture made in the welcome, or
    /// else the first with a gesture, or else the first.
    private var actionsShown: String? {
        if let made = WelcomeModel.shared.madeIn { return made }
        guard case .success(let sidebar) = answer(gestos_sidebar(), as: SidebarContent.self) else { return nil }
        return (sidebar.categories.first { $0.count > 0 } ?? sidebar.categories.first)?.category
    }

    func report(_ id: String, spot: TourSpot, frame: CGRect) {
        guard rows[id]?.frame != frame else { return }
        rows[id] = (spot, frame)
    }

    func forget(_ id: String) {
        rows[id] = nil
    }

    /// Where a place is in the window: all the rows that make it up, together.
    func frame(of spot: TourSpot) -> CGRect? {
        let frames = rows.values.filter { $0.spot == spot && !$0.frame.isEmpty }.map(\.frame)
        guard let first = frames.first else { return nil }
        return frames.dropFirst().reduce(first) { $0.union($1) }
    }
}

extension View {
    /// Says where this row of the sidebar is, for the tour.
    func tourRow(_ id: String, spot: TourSpot) -> some View {
        background {
            GeometryReader { geometry in
                let frame = geometry.frame(in: .global)
                Color.clear
                    .onAppear { TourModel.shared.report(id, spot: spot, frame: frame) }
                    .onChange(of: frame) { _, frame in TourModel.shared.report(id, spot: spot, frame: frame) }
                    .onDisappear { TourModel.shared.forget(id) }
            }
        }
    }
}

/// The tour over the Gestures window: everything dimmed but the place shown, lit with an outline,
/// and the note about it beside it. Without the place in sight, as while the window is too narrow
/// for its sidebar, the note shows in the middle.
struct TourOverlay: View {
    @ObservedObject private var tour = TourModel.shared

    var body: some View {
        if let step = tour.step {
            GeometryReader { geometry in
                let window = geometry.frame(in: .global)
                let hole = tour.frame(of: step).map {
                    $0.offsetBy(dx: -window.minX, dy: -window.minY).insetBy(dx: -6, dy: -4)
                }
                ZStack(alignment: .topLeading) {
                    Canvas { context, size in
                        var shade = Path(CGRect(origin: .zero, size: size))
                        if let hole { shade.addPath(Path(roundedRect: hole, cornerRadius: 10)) }
                        context.fill(shade, with: .color(.black.opacity(0.55)), style: FillStyle(eoFill: true))
                        if let hole {
                            context.stroke(Path(roundedRect: hole, cornerRadius: 10), with: .color(.accentColor), lineWidth: 2)
                        }
                    }
                    // Clicks don't reach the window while the tour shows.
                    .contentShape(Rectangle())
                    .onTapGesture {}
                    TourNote(step: step)
                        .frame(width: 330)
                        .offset(place(note: hole, in: geometry.size))
                }
            }
            .transition(.opacity)
        }
    }

    /// Beside the place, at its top, kept inside the window; or in the middle, without a place.
    private func place(note hole: CGRect?, in size: CGSize) -> CGSize {
        let height: CGFloat = 170
        guard let hole else {
            return CGSize(width: max((size.width - 330) / 2, 0), height: max((size.height - height) / 2, 0))
        }
        let x = min(hole.maxX + 18, max(size.width - 330 - 12, 12))
        let y = min(max(hole.minY - 6, 12), max(size.height - height - 12, 12))
        return CGSize(width: x, height: y)
    }
}

/// The note about one place: which step it is, its name, what it's for, and the buttons.
private struct TourNote: View {
    let step: TourSpot
    @ObservedObject private var tour = TourModel.shared

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text("\(step.rawValue + 1) of \(TourSpot.allCases.count)")
                .font(.caption.weight(.semibold))
                .foregroundStyle(.secondary)
            Text(step.title)
                .font(.headline)
            Text(step.text)
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
            HStack {
                Button("Skip Tour") { tour.end() }
                    .buttonStyle(.borderless)
                    .keyboardShortcut(.cancelAction)
                Spacer()
                let last = step == TourSpot.allCases.last
                Button(last ? "Done" : "Next") {
                    withAnimation(.easeOut(duration: 0.2)) { tour.next() }
                }
                .keyboardShortcut(.defaultAction)
            }
            .padding(.top, 6)
        }
        .padding(16)
        .background(Color(nsColor: .windowBackgroundColor), in: RoundedRectangle(cornerRadius: 14))
        .shadow(color: .black.opacity(0.3), radius: 20, y: 10)
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Tour, \(step.rawValue + 1) of \(TourSpot.allCases.count): \(step.title)")
    }
}
