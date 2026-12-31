// "Your Gestures" while there are none, as the design "Three arrows" has it, drawn as a pencil
// sketch and still: the page says only that there are none yet, and three hand-drawn arrows, each
// on its own, point to the sidebar's places with a short note: where gestures are listed, the
// actions' categories, where a gesture is made, and Settings, for the button and the rest. The
// arrows find the rows by where the tour has them say they are.

import SwiftUI

struct NoGesturesView: View {
    @ObservedObject private var gestos = GestosModel.shared
    @ObservedObject private var tour = TourModel.shared
    @Environment(\.colorScheme) private var scheme

    private static let notes: [(spot: TourSpot, text: String)] = [
        (.gestures, "your gestures will be listed here"),
        (.actions, "pick an action and draw its gesture"),
        (.settings, "choose the mouse button and more"),
    ]

    /// Graphite, darker on a light page and lighter on a dark one.
    private var pencil: Color { scheme == .dark ? Color(white: 0.78) : Color(white: 0.3) }

    var body: some View {
        GeometryReader { geometry in
            let page = geometry.frame(in: .global)
            let targets = Self.notes.map { note in
                tour.frame(of: note.spot).map { $0.midY - page.minY }
            }
            let arrows = Self.arrows(in: geometry.size, targets: targets)
            ZStack {
                Canvas { context, _ in
                    for arrow in arrows {
                        Self.sketch(&context, arrow, color: pencil)
                    }
                }
                .allowsHitTesting(false)
                .accessibilityHidden(true)
                VStack(spacing: 8) {
                    Text("No Gestures Yet")
                        .font(.title2.weight(.semibold))
                        .foregroundStyle(.secondary)
                    if !gestos.running {
                        Text("Mouse gestures are off. Turn them on in Settings.")
                            .foregroundStyle(.secondary)
                    }
                    if !gestos.trusted {
                        Text("Gestures need Accessibility access first.")
                            .foregroundStyle(.secondary)
                        Button("Open Privacy & Security Settings…") { gestos_open_accessibility_settings() }
                    }
                }
                .multilineTextAlignment(.center)
                .position(x: geometry.size.width / 2, y: Self.titleY(arrows, height: geometry.size.height))
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityLabel("No gestures yet. In the sidebar, Your Gestures lists your gestures, the actions' categories are where you pick an action and draw its gesture, and Settings has the mouse button and more.")
    }

    /// One arrow: its note, where the line leaves the note, the two pulls of its curve, and its tip
    /// at the page's left edge, beside the row it points to.
    struct Arrow {
        let note: String
        let noteAt: CGPoint
        let from: CGPoint
        let pull1: CGPoint
        let pull2: CGPoint
        let tip: CGPoint

        func point(_ time: Double) -> CGPoint {
            let t = CGFloat(time), u = 1 - t
            let a = u * u * u, b = 3 * u * u * t, c = 3 * u * t * t, d = t * t * t
            return CGPoint(x: a * from.x + b * pull1.x + c * pull2.x + d * tip.x,
                           y: a * from.y + b * pull1.y + c * pull2.y + d * tip.y)
        }
    }

    /// The notes to the right of the sidebar's places: under "Your Gestures", under the middle of
    /// the categories, above Settings. Without a place in sight, its usual height in the window.
    private static func arrows(in size: CGSize, targets: [CGFloat?]) -> [Arrow] {
        let fallback: [CGFloat] = [0.12, 0.38, 0.92]
        let below: [CGFloat] = [62, 66, -68]
        let x = min(max(size.width * 0.28, 140), 300)
        return notes.indices.map { index in
            let y = targets[index] ?? size.height * fallback[index]
            let tipY = min(max(y, 12), size.height - 12)
            let noteY = min(max(tipY + below[index], 30), size.height - 24)
            let from = CGPoint(x: x - 12, y: noteY - 6)
            let tip = CGPoint(x: 12, y: tipY)
            let run = from.x - tip.x
            return Arrow(note: notes[index].text, noteAt: CGPoint(x: x, y: noteY), from: from,
                         pull1: CGPoint(x: from.x - run * 0.3, y: from.y),
                         pull2: CGPoint(x: tip.x + run * 0.35, y: tip.y), tip: tip)
        }
    }

    /// Between the second note and the third, where nothing else is.
    private static func titleY(_ arrows: [Arrow], height: CGFloat) -> CGFloat {
        guard arrows.count == 3 else { return height / 2 }
        return (arrows[1].noteAt.y + arrows[2].noteAt.y) / 2
    }

    /// A pencil line: the curve gone over twice, the second time a little off, and lighter, as a
    /// hand does; the arrowhead in two short strokes; the note in handwriting.
    private static func sketch(_ context: inout GraphicsContext, _ arrow: Arrow, color: Color) {
        let steps = 60
        for pass in 0..<2 {
            var line = Path()
            for step in 0...steps {
                let t = Double(step) / Double(steps)
                var point = arrow.point(t)
                if pass == 1 {
                    // A small, even sway along the line, the same every time it's drawn.
                    point.x += CGFloat(0.9 * sin(t * 9 + 1.3))
                    point.y += CGFloat(1.1 * sin(t * 7 + 0.4))
                }
                if step == 0 { line.move(to: point) } else { line.addLine(to: point) }
            }
            context.stroke(line, with: .color(color.opacity(pass == 0 ? 0.85 : 0.4)),
                           style: StrokeStyle(lineWidth: pass == 0 ? 1.7 : 1.1, lineCap: .round, lineJoin: .round))
        }
        let end = arrow.tip, before = arrow.point(0.96)
        let angle: CGFloat = atan2(end.y - before.y, end.x - before.x)
        for (side, length) in [(CGFloat(-0.5), CGFloat(14)), (CGFloat(0.55), CGFloat(12.5))] {
            var head = Path()
            head.move(to: CGPoint(x: end.x - length * cos(angle + side), y: end.y - length * sin(angle + side)))
            head.addQuadCurve(to: CGPoint(x: end.x + 1, y: end.y),
                              control: CGPoint(x: end.x - length * CGFloat(0.4) * cos(angle + side * CGFloat(0.6)),
                                               y: end.y - length * CGFloat(0.4) * sin(angle + side * CGFloat(0.6))))
            context.stroke(head, with: .color(color.opacity(0.85)), style: StrokeStyle(lineWidth: 1.7, lineCap: .round))
        }
        let note = Text(arrow.note)
            .font(.custom("Noteworthy-Bold", size: 19))
            .foregroundColor(color)
        context.draw(note, at: arrow.noteAt, anchor: .leading)
    }
}
