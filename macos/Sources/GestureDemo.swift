// What "Draw Gesture" and the welcome show before a gesture is drawn, as the onboarding designs have
// it, in three moments: the button that draws lights up while the pointer waits at the start; the
// pointer draws the shape at a hand's speed, with its trail behind it; the button goes dark and the
// finished shape shows with an arrow at its end, then fades, and another shape starts. A mouse
// beside the pointer moves with it, with the button held lit.

import SwiftUI

struct GestureDemo: View {
    /// The button that draws, numbered as on Linux: 3 right, 2 middle, 8 back, 9 forward.
    let button: Int
    /// A shape to show, as a gesture's points are, like the one suggested for an action. Without
    /// one, a few shapes take turns.
    var shape: [[Double]]? = nil
    /// When it started, so that what shows beside it can follow its moments.
    var start = Date()

    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    // How long one example takes, and when each of its moments ends, in seconds.
    static let loop = 3.8
    static let press = 0.6
    static let moveEnd = 2.2
    static let release = 2.5

    /// The moment an example is at: 0 while the button is held at the start, 1 while it draws, and 2
    /// once it's let go.
    static func moment(since start: Date, at now: Date = Date()) -> Int {
        let t = now.timeIntervalSince(start).truncatingRemainder(dividingBy: loop)
        return t < press ? 0 : t < release ? 1 : 2
    }

    /// The shapes that take turns, as points from -1 to 1 around the drawing's center: an L, a line
    /// to the left, and a line up, as "Close Window", "Back" and "Mission Control" suggest.
    private static let shapes: [[CGPoint]] = [
        [CGPoint(x: -0.6, y: -0.8), CGPoint(x: -0.6, y: 0.6), CGPoint(x: 0.8, y: 0.6)],
        [CGPoint(x: 0.8, y: 0), CGPoint(x: -0.8, y: 0)],
        [CGPoint(x: 0, y: 0.8), CGPoint(x: 0, y: -0.8)],
    ]

    var body: some View {
        TimelineView(.animation(paused: reduceMotion)) { timeline in
            Canvas { context, size in
                // Without motion, one still picture: the shape drawn, with the button held.
                let seconds = reduceMotion ? Self.release - 0.05 : timeline.date.timeIntervalSince(start)
                draw(&context, size, seconds: seconds)
            }
        }
        .accessibilityLabel("A pointer drawing a gesture while the mouse button is held")
    }

    /// The shape shown in its turn, as points from -1 to 1.
    private func shapeShown(_ turn: Int) -> [CGPoint] {
        if let shape, let fitted = Self.fitted(shape) { return fitted }
        return Self.shapes[turn % Self.shapes.count]
    }

    /// A gesture's points, centered and scaled to fit from -0.8 to 0.8, keeping their proportions.
    static func fitted(_ points: [[Double]]) -> [CGPoint]? {
        let path = points.map { CGPoint(x: $0[0], y: $0[1]) }
        guard path.count >= 2 else { return nil }
        let xs = path.map(\.x), ys = path.map(\.y)
        let (minX, maxX, minY, maxY) = (xs.min()!, xs.max()!, ys.min()!, ys.max()!)
        let largest = max(maxX - minX, maxY - minY)
        guard largest > 0 else { return nil }
        let middle = CGPoint(x: (minX + maxX) / 2, y: (minY + maxY) / 2)
        return path.map { CGPoint(x: ($0.x - middle.x) / largest * 1.6, y: ($0.y - middle.y) / largest * 1.6) }
    }

    private func draw(_ context: inout GraphicsContext, _ size: CGSize, seconds: Double) {
        let shape = shapeShown(Int(seconds / Self.loop))
        let t = seconds.truncatingRemainder(dividingBy: Self.loop)
        let scale = min(size.width, size.height) * 0.32
        // Up and left of the center, so the shape and the mouse beside it are centered together.
        let place = { (p: CGPoint) in CGPoint(x: size.width / 2 - 22 + p.x * scale, y: size.height / 2 - 18 + p.y * scale) }

        let progress = min(max((t - Self.press) / (Self.moveEnd - Self.press), 0), 1)
        let trail = Self.pointsAlong(shape, share: progress)
        let tip = place(trail.last!)
        let pressed = (0.15..<Self.release).contains(t)
        // It fades in where it starts, and out once it has shown the finished shape.
        let fadeIn = min(t / 0.25, 1)
        let fadeOut = t > Self.release + 0.6 ? max(1 - (t - Self.release - 0.6) / (Self.loop - Self.release - 0.6), 0) : 1
        let alpha = fadeIn * fadeOut

        let violet = Color(red: 0.61, green: 0.42, blue: 1)
        let blue = Color(red: 0.29, green: 0.64, blue: 1)
        let start = place(shape[0])
        if trail.count > 1 {
            var path = Path()
            path.move(to: start)
            for point in trail.dropFirst() { path.addLine(to: place(point)) }
            let gradient = GraphicsContext.Shading.linearGradient(
                Gradient(colors: [violet.opacity(alpha), blue.opacity(alpha)]),
                startPoint: start, endPoint: place(shape.last!))
            // The finished shape glows for a moment once the button is let go.
            if t >= Self.release {
                let glow = max(1 - (t - Self.release) / 0.8, 0)
                context.stroke(path, with: .color(blue.opacity(0.35 * glow * alpha)),
                               style: StrokeStyle(lineWidth: 16, lineCap: .round, lineJoin: .round))
            }
            context.stroke(path, with: gradient, style: StrokeStyle(lineWidth: 6, lineCap: .round, lineJoin: .round))
            if t >= Self.release, let last = trail.dropLast().last {
                drawArrowhead(&context, from: place(last), to: tip, color: blue.opacity(alpha))
            }
        }
        // Where it starts.
        context.fill(Path(ellipseIn: CGRect(x: start.x - 6, y: start.y - 6, width: 12, height: 12)), with: .color(violet.opacity(alpha)))
        drawMouse(&context, at: CGPoint(x: tip.x + 30, y: tip.y + 26), pressed: pressed, pulse: t, alpha: alpha)
        drawPointer(&context, at: tip, alpha: alpha)
    }

    /// The shape's points up to `share` of its length, the last one where it has got to. Each line of
    /// it is drawn slow at its start and end, as a hand slows at corners.
    static func pointsAlong(_ shape: [CGPoint], share: Double) -> [CGPoint] {
        let pairs = Array(zip(shape, shape.dropFirst()))
        let lengths = pairs.map { hypot($1.x - $0.x, $1.y - $0.y) }
        let total = lengths.reduce(0, +)
        guard total > 0 else { return [shape[0]] }
        var left = total * share
        var points = [shape[0]]
        for ((from, to), length) in zip(pairs, lengths) {
            if left >= length {
                points.append(to)
                left -= length
            } else {
                let f = ease(left / length)
                points.append(CGPoint(x: from.x + (to.x - from.x) * f, y: from.y + (to.y - from.y) * f))
                break
            }
        }
        return points
    }

    /// Slow at the start and end, as a hand moves.
    static func ease(_ t: Double) -> Double {
        t * t * (3 - 2 * t)
    }

    private func drawArrowhead(_ context: inout GraphicsContext, from: CGPoint, to: CGPoint, color: Color) {
        let angle = atan2(to.y - from.y, to.x - from.x)
        let length: CGFloat = 13
        var head = Path()
        for side in [-1.0, 1.0] {
            head.move(to: to)
            head.addLine(to: CGPoint(x: to.x - length * cos(angle + side * 0.6), y: to.y - length * sin(angle + side * 0.6)))
        }
        context.stroke(head, with: .color(color), style: StrokeStyle(lineWidth: 5, lineCap: .round))
    }

    /// The pointer, as macOS draws it, with its tip at `at`.
    private func drawPointer(_ context: inout GraphicsContext, at tip: CGPoint, alpha: Double) {
        let offsets: [(CGFloat, CGFloat)] = [(0, 0), (0, 22), (6, 17), (10, 26), (14, 24), (10, 15), (18, 15)]
        let corners = offsets.map { CGPoint(x: tip.x + $0.0, y: tip.y + $0.1) }
        var arrow = Path()
        arrow.addLines(corners)
        arrow.closeSubpath()
        context.fill(arrow, with: .color(.white.opacity(alpha)))
        context.stroke(arrow, with: .color(.black.opacity(0.85 * alpha)), style: StrokeStyle(lineWidth: 1.5, lineJoin: .round))
    }

    /// A mouse seen from above, its top left corner at `at`, with its shadow, and the button that
    /// draws lit while pressed: the right one, the wheel, or Back or Forward on its side. As it's
    /// pressed, a ring around the button grows and fades once.
    private func drawMouse(_ context: inout GraphicsContext, at origin: CGPoint, pressed: Bool, pulse t: Double, alpha: Double) {
        let (w, h): (CGFloat, CGFloat) = (34, 52)
        let top = h * 0.42
        let (x, y) = (origin.x, origin.y)
        let shell = Path(roundedRect: CGRect(x: x, y: y, width: w, height: h), cornerRadius: w / 2)
        let wheel = CGRect(x: x + w / 2 - 3, y: y + h * 0.13, width: 6, height: h * 0.18)
        // Forward above Back, on its left side, where the thumb is.
        let sides: [(Int, CGRect)] = [(9, CGRect(x: x - 4, y: y + h * 0.48, width: 5, height: 8)),
                                      (8, CGRect(x: x - 4, y: y + h * 0.66, width: 5, height: 8))]
        let lit = Color(red: 0.29, green: 0.64, blue: 1).opacity(alpha)
        let ink = GraphicsContext.Shading.color(Color.primary.opacity(0.8 * alpha))

        context.fill(Path(ellipseIn: CGRect(x: x - 2, y: y + h - 2, width: w + 4, height: 10)), with: .color(.black.opacity(0.25 * alpha)))
        context.fill(shell, with: .color(Color(nsColor: .windowBackgroundColor).opacity(alpha)))
        var buttonCenter = CGPoint(x: x + w * 0.75, y: y + top / 2)
        if pressed {
            var clipped = context
            clipped.clip(to: shell)
            switch button {
            case 3: clipped.fill(Path(CGRect(x: x + w / 2, y: y, width: w / 2, height: top)), with: .color(lit))
            case 2:
                clipped.fill(Path(roundedRect: wheel, cornerRadius: 3), with: .color(lit))
                buttonCenter = CGPoint(x: wheel.midX, y: wheel.midY)
            default: break
            }
        }
        context.stroke(shell, with: ink, lineWidth: 2)
        var lines = Path()
        lines.move(to: CGPoint(x: x, y: y + top))
        lines.addLine(to: CGPoint(x: x + w, y: y + top))
        lines.move(to: CGPoint(x: x + w / 2, y: y))
        lines.addLine(to: CGPoint(x: x + w / 2, y: wheel.minY))
        lines.move(to: CGPoint(x: x + w / 2, y: wheel.maxY))
        lines.addLine(to: CGPoint(x: x + w / 2, y: y + top))
        context.stroke(lines, with: ink, lineWidth: 2)
        context.stroke(Path(roundedRect: wheel, cornerRadius: 3), with: ink, lineWidth: 1.5)
        for (side, rect) in sides {
            let path = Path(roundedRect: rect, cornerRadius: 2)
            if pressed && side == button {
                context.fill(path, with: .color(lit))
                buttonCenter = CGPoint(x: rect.midX, y: rect.midY)
            }
            context.stroke(path, with: ink, lineWidth: 1.5)
        }
        // The ring, once, as the button goes down.
        let since = t - 0.15
        if pressed && since < 0.6 {
            let share = since / 0.6
            let radius = 8 + 14 * share
            context.stroke(Path(ellipseIn: CGRect(x: buttonCenter.x - radius, y: buttonCenter.y - radius, width: radius * 2, height: radius * 2)),
                           with: .color(lit.opacity((1 - share) * 0.8)), lineWidth: 2)
        }
    }
}
