// The Gestures window: every gesture, in categories, each with its shape, to add, change or
// delete. The gestures are kept in gestos.yaml, which Rust reads and writes, as on Linux.

import SwiftUI

struct HeldKeys: Codable, Equatable, Hashable {
    var control = false
    var option = false
    var shift = false
    var command = false

    var label: String {
        (control ? "⌃" : "") + (option ? "⌥" : "") + (shift ? "⇧" : "") + (command ? "⌘" : "")
    }
}

struct GestureItem: Codable, Identifiable, Equatable {
    var id: String
    var name: String
    var points: [[Double]]
    var action: String
    var actionName: String
    var category: String
    var symbol: String
    var worksHere: Bool
    var held: HeldKeys
    var apps: [String]
}

struct ActionPreset: Codable, Hashable {
    var action: String
    var name: String
    var category: String
    var symbol: String
}

private struct Answer<T: Decodable>: Decodable {
    var ok: T?
    var error: String?
}

private struct ActionList: Decodable {
    var presets: [ActionPreset]
    var categories: [String]
}

/// Reads an answer from Rust, of the form {"ok": …} or {"error": "…"}.
func answer<T: Decodable>(_ text: UnsafeMutablePointer<CChar>?, as type: T.Type) -> Result<T, String> {
    let decoder = JSONDecoder()
    decoder.keyDecodingStrategy = .convertFromSnakeCase
    guard let json = taken(text)?.data(using: .utf8),
          let read = try? decoder.decode(Answer<T>.self, from: json) else {
        return .failure("Gestos gave an answer that couldn't be read.")
    }
    if let error = read.error { return .failure(error) }
    guard let ok = read.ok else { return .failure("Gestos gave no answer.") }
    return .success(ok)
}

extension String: @retroactive Error {}

func encoded<T: Encodable>(_ value: T) -> String {
    let encoder = JSONEncoder()
    encoder.keyEncodingStrategy = .convertToSnakeCase
    return (try? encoder.encode(value)).flatMap { String(data: $0, encoding: .utf8) } ?? "{}"
}

/// The gestures and the actions they can do, read again after every change.
final class GesturesModel: ObservableObject {
    static let shared = GesturesModel()

    @Published private(set) var gestures: [GestureItem] = []
    @Published private(set) var presets: [ActionPreset] = []
    @Published private(set) var categories: [String] = []
    @Published var problem: String?

    func refresh() {
        switch answer(gestos_gestures(), as: [GestureItem].self) {
        case .success(let read):
            gestures = read
        case .failure(let problem):
            self.problem = problem
        }
        if case .success(let list) = answer(gestos_actions(), as: ActionList.self) {
            presets = list.presets
            categories = list.categories
        }
    }

    func delete(_ gesture: GestureItem) {
        let result = gesture.id.withCString { answer(gestos_delete_gesture($0), as: Bool.self) }
        if case .failure(let problem) = result { self.problem = problem }
        refresh()
    }

    /// The categories that have gestures, in order, each with its gestures by name.
    func grouped(matching search: String) -> [(String, [GestureItem])] {
        let shown = gestures.filter { gesture in
            search.isEmpty
                || gesture.name.localizedCaseInsensitiveContains(search)
                || gesture.actionName.localizedCaseInsensitiveContains(search)
        }
        return categories.compactMap { category in
            let inside = shown.filter { $0.category == category }
                .sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
            return inside.isEmpty ? nil : (category, inside)
        }
    }
}

struct GesturesView: View {
    @ObservedObject private var model = GesturesModel.shared
    @State private var search = ""
    @State private var editing: EditorTarget?
    @State private var deleting: GestureItem?

    var body: some View {
        let groups = model.grouped(matching: search)
        List {
            ForEach(groups, id: \.0) { category, gestures in
                Section(category) {
                    ForEach(gestures) { gesture in
                        GestureRow(gesture: gesture)
                            .contentShape(Rectangle())
                            .onTapGesture(count: 2) { editing = .existing(gesture) }
                            .contextMenu {
                                Button("Edit…") { editing = .existing(gesture) }
                                Button("Delete", role: .destructive) { deleting = gesture }
                            }
                    }
                }
            }
        }
        .overlay {
            if groups.isEmpty {
                if search.isEmpty {
                    ContentUnavailableView {
                        Label("No Gestures", systemImage: "hand.draw")
                    } description: {
                        Text("Add a gesture, then hold the right mouse button and draw it anywhere.")
                    } actions: {
                        Button("Add Gesture…") { editing = .new }
                    }
                } else {
                    ContentUnavailableView.search(text: search)
                }
            }
        }
        .searchable(text: $search, placement: .toolbar, prompt: "Search Gestures")
        .toolbar {
            ToolbarItem(placement: .primaryAction) {
                Button { editing = .new } label: { Label("Add Gesture", systemImage: "plus") }
                    .help("Add a gesture")
            }
        }
        .sheet(item: $editing) { target in
            GestureEditor(target: target) { editing = nil }
        }
        .confirmationDialog(
            "Delete \"\(deleting?.name ?? "")\"?",
            isPresented: Binding(get: { deleting != nil }, set: { if !$0 { deleting = nil } }),
            presenting: deleting
        ) { gesture in
            Button("Delete", role: .destructive) { model.delete(gesture) }
        } message: { _ in
            Text("The gesture is removed from your gestures file.")
        }
        .alert("Something Went Wrong", isPresented: Binding(get: { model.problem != nil }, set: { if !$0 { model.problem = nil } })) {
            Button("OK") { model.problem = nil }
        } message: {
            Text(model.problem ?? "")
        }
        .frame(minWidth: 460, minHeight: 420)
        // Read after the list is laid out, as changing it while it is isn't allowed.
        .onAppear { DispatchQueue.main.async { model.refresh() } }
        .onReceive(NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification)) { _ in
            // The file may have been changed in an editor meanwhile.
            DispatchQueue.main.async { model.refresh() }
        }
    }
}

enum EditorTarget: Identifiable {
    case new
    case existing(GestureItem)

    var id: String {
        switch self {
        case .new: return "new"
        case .existing(let gesture): return gesture.id
        }
    }
}

struct GestureRow: View {
    let gesture: GestureItem

    var body: some View {
        HStack(spacing: 12) {
            GestureShape(points: gesture.points)
                .frame(width: 36, height: 36)
            VStack(alignment: .leading, spacing: 2) {
                Text(gesture.name)
                HStack(spacing: 4) {
                    Image(systemName: gesture.symbol)
                    Text(gesture.actionName)
                        .lineLimit(1)
                        .truncationMode(.middle)
                }
                .font(.callout)
                .foregroundStyle(.secondary)
            }
            Spacer()
            if !gesture.held.label.isEmpty {
                Text(gesture.held.label)
                    .font(.callout.monospaced())
                    .foregroundStyle(.secondary)
                    .help("Drawn while holding \(gesture.held.label)")
            }
            if !gesture.apps.isEmpty {
                Image(systemName: "app.badge")
                    .foregroundStyle(.secondary)
                    .help("Only in \(gesture.apps.map(appName).joined(separator: ", "))")
            }
            if !gesture.worksHere {
                Image(systemName: "exclamationmark.triangle")
                    .foregroundStyle(.yellow)
                    .help("This action doesn't work on macOS.")
            }
        }
        .padding(.vertical, 2)
    }
}

/// A gesture's path, fitted in its frame, with a dot where it starts.
struct GestureShape: View {
    let points: [[Double]]
    var lineWidth: CGFloat = 2

    var body: some View {
        Canvas { context, size in
            let fitted = fit(points, in: size)
            guard let first = fitted.first else { return }
            var path = Path()
            path.move(to: first)
            for point in fitted.dropFirst() { path.addLine(to: point) }
            context.stroke(path, with: .color(.accentColor), style: StrokeStyle(lineWidth: lineWidth, lineCap: .round, lineJoin: .round))
            let dot = lineWidth * 2.5
            context.fill(Path(ellipseIn: CGRect(x: first.x - dot / 2, y: first.y - dot / 2, width: dot, height: dot)), with: .color(.accentColor))
        }
        .accessibilityHidden(true)
    }

    private func fit(_ points: [[Double]], in size: CGSize) -> [CGPoint] {
        let xs = points.compactMap(\.first), ys = points.compactMap(\.last)
        guard let minX = xs.min(), let maxX = xs.max(), let minY = ys.min(), let maxY = ys.max() else { return [] }
        let margin = lineWidth * 2
        let width = max(maxX - minX, 1), height = max(maxY - minY, 1)
        let scale = min((size.width - margin * 2) / width, (size.height - margin * 2) / height)
        let offsetX = (size.width - width * scale) / 2, offsetY = (size.height - height * scale) / 2
        return points.map { p in CGPoint(x: (p[0] - minX) * scale + offsetX, y: (p[1] - minY) * scale + offsetY) }
    }
}

/// An app's name, from its bundle ID, or the ID when it isn't installed.
func appName(_ bundleID: String) -> String {
    guard let url = NSWorkspace.shared.urlForApplication(withBundleIdentifier: bundleID) else { return bundleID }
    return FileManager.default.displayName(atPath: url.path).replacingOccurrences(of: ".app", with: "")
}
