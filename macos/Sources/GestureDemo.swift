// What "Draw Gesture" and the welcome show before a gesture is drawn, in the welcome animation's
// "Noturno brilhante" style: the pointer waits at the start while a ring there shows the button
// going down, draws the shape in a smooth curve at a hand's speed with a trail that glows from
// violet to blue, and lets go: the finished shape glows once with an arrow at its end, fades, and
// another shape starts. The steps under it name the button.

import SwiftUI

struct GestureDemo: View {
    /// The button that draws, numbered as on Linux: 3 right, 2 middle, 8 back, 9 forward. The
    /// steps beside the example name it.
    let button: Int
    /// A shape to show, as a gesture's points are, like the one suggested for an action. Without
    /// one, a few shapes take turns.
    var shape: [[Double]]? = nil
    /// When it started, so that what shows beside it can follow its moments.
    var start = Date()

    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    /// Whether it plays though motion is reduced, after a click on its play button.
    @State private var playing = false
    @State private var playedFrom = Date()

    private var still: Bool { reduceMotion && !playing }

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

    /// The shapes that take turns, as points from -1 to 1 around the drawing's center, with the
    /// round corners a hand draws: a hook down and to the right, a sweep to the left, and a flick up,
    /// as "Close Window", "Back" and "Mission Control" suggest.
    private static let shapes: [[CGPoint]] = [
        [(-0.6, -0.8), (-0.6, 0.15), (-0.45, 0.52), (-0.1, 0.62), (0.8, 0.58)],
        [(0.8, 0.05), (0.3, -0.1), (-0.3, -0.1), (-0.8, 0.06)],
        [(0.02, 0.8), (-0.04, 0.2), (0.0, -0.4), (0.1, -0.8)],
    ].map { points in WelcomeAnimation.smoothCurve(through: points.map { CGPoint(x: $0.0, y: $0.1) }) }

    var body: some View {
        TimelineView(.animation(paused: still)) { timeline in
            Canvas { context, size in
                // Kept still, one picture: the shape drawn, just before it's let go.
                let seconds = still ? Self.release - 0.05 : timeline.date.timeIntervalSince(playing ? playedFrom : start)
                draw(&context, size, seconds: seconds)
            }
        }
        .overlay {
            if still {
                PlayButton {
                    playedFrom = Date()
                    playing = true
                }
            }
        }
        .accessibilityLabel("The pointer drawing a gesture")
    }

    /// The shape shown in its turn, as points from -1 to 1.
    private func shapeShown(_ turn: Int) -> [CGPoint] {
        if let shape, let fitted = Self.fitted(shape) { return WelcomeAnimation.smoothCurve(through: fitted) }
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
        let scale = min(size.width, size.height) * 0.34
        let place = { (p: CGPoint) in CGPoint(x: size.width / 2 + p.x * scale, y: size.height / 2 + p.y * scale) }

        let progress = WelcomeAnimation.hand((t - Self.press) / (Self.moveEnd - Self.press))
        let count = max(1, Int(Double(shape.count) * progress))
        let points = shape.prefix(count).map(place)
        let start = place(shape[0])
        let tip = points.last ?? start
        // It fades in where it starts, and out once it has shown the finished shape.
        let fadeIn = min(t / 0.25, 1)
        let fadeOut = t > Self.release + 0.6 ? max(1 - (t - Self.release - 0.6) / (Self.loop - Self.release - 0.6), 0) : 1
        let alpha = fadeIn * fadeOut
        let violet = WelcomeAnimation.violet, blue = WelcomeAnimation.blue

        if points.count >= 2 {
            var trail = Path()
            trail.addLines(points)
            let shading = GraphicsContext.Shading.linearGradient(
                Gradient(colors: [violet.opacity(0.35 * alpha), blue.opacity(alpha)]),
                startPoint: start, endPoint: tip)
            // The glow, brighter for a moment once the button is let go.
            let flash = t >= Self.release ? max(1 - (t - Self.release) / 0.8, 0) : 0
            var glow = context
            glow.addFilter(.blur(radius: 7 + 6 * flash))
            glow.stroke(trail, with: shading, style: StrokeStyle(lineWidth: 12 + 6 * flash, lineCap: .round, lineJoin: .round))
            context.stroke(trail, with: shading, style: StrokeStyle(lineWidth: 6, lineCap: .round, lineJoin: .round))
            if t >= Self.release, points.count >= 4 {
                drawArrowhead(&context, from: points[points.count - 4], to: tip, color: blue.opacity(alpha))
            }
        }
        // Where it starts, and a ring there as the button goes down.
        context.fill(Path(ellipseIn: CGRect(x: start.x - 6, y: start.y - 6, width: 12, height: 12)), with: .color(violet.opacity(alpha)))
        let since = t - 0.15
        if since > 0 && since < 0.6 {
            let share = since / 0.6
            let radius = 8 + 18 * share
            context.stroke(Path(ellipseIn: CGRect(x: start.x - radius, y: start.y - radius, width: radius * 2, height: radius * 2)),
                           with: .color(blue.opacity((1 - share) * 0.8 * alpha)), lineWidth: 2)
        }
        WelcomeAnimation.pointer(&context, at: tip, scale: 1.1, alpha: alpha)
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
}
