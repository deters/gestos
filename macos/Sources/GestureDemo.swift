// What "Draw Gesture" shows before a gesture is drawn, as the Linux app's gesture_demo.rs: a mouse
// drawing one, with the button gestures are drawn with held down, over and over.

import SwiftUI

struct GestureDemo: View {
    /// The button that draws, numbered as on Linux: 3 right, 2 middle, 8 back, 9 forward.
    let button: Int

    // How long one gesture takes, from the button going down to its trail fading, in seconds.
    private static let loop = 3.2
    private static let press = 0.4
    private static let moveEnd = 1.9
    private static let release = 2.2

    /// The shapes drawn, one after another, as points from -1 to 1 around the drawing's center.
    /// They go right and down, so the mouse, to the lower right of where it draws, never covers its
    /// trail.
    private static let shapes: [[CGPoint]] = [
        [CGPoint(x: -0.6, y: -0.8), CGPoint(x: -0.6, y: 0.6), CGPoint(x: 0.8, y: 0.6)],
        [CGPoint(x: -0.8, y: -0.6), CGPoint(x: 0.6, y: -0.6), CGPoint(x: 0.6, y: 0.8)],
    ]

    @State private var started = Date()

    var body: some View {
        TimelineView(.animation) { timeline in
            Canvas { context, size in
                draw(&context, size, seconds: timeline.date.timeIntervalSince(started))
            }
        }
        .accessibilityLabel("A mouse drawing a gesture with its button held")
    }

    private func draw(_ context: inout GraphicsContext, _ size: CGSize, seconds: Double) {
        let shape = Self.shapes[Int(seconds / Self.loop) % Self.shapes.count]
        let t = seconds.truncatingRemainder(dividingBy: Self.loop)
        let scale = size.height * 0.3
        // Up and left of the center by half the mouse, so the shape and the mouse are centered.
        let place = { (p: CGPoint) in CGPoint(x: size.width / 2 - 16 + p.x * scale, y: size.height / 2 - 24 + p.y * scale) }

        let progress = min(max((t - Self.press) / (Self.moveEnd - Self.press), 0), 1)
        let trail = Self.pointsAlong(shape, share: Self.ease(progress))
        let tip = place(trail.last!)
        // It fades in where it starts, and its trail fades out once the button is up.
        let fadeIn = min(t / 0.3, 1)
        let fadeOut = t > Self.release ? 1 - (t - Self.release) / (Self.loop - Self.release) : 1

        if trail.count > 1 && fadeOut > 0 {
            var path = Path()
            path.move(to: place(trail[0]))
            for point in trail.dropFirst() { path.addLine(to: place(point)) }
            context.stroke(path, with: .color(Color.accentColor.opacity(0.4 * fadeOut)),
                           style: StrokeStyle(lineWidth: 4, lineCap: .round, lineJoin: .round))
        }
        let pressed = (Self.press..<Self.release).contains(t)
        drawMouse(&context, at: CGPoint(x: tip.x + 8, y: tip.y + 8), pressed: pressed, alpha: fadeIn * max(fadeOut, 0))
    }

    /// The shape's points up to `share` of its length, the last one where it has got to.
    static func pointsAlong(_ shape: [CGPoint], share: Double) -> [CGPoint] {
        let pairs = zip(shape, shape.dropFirst())
        let lengths = pairs.map { hypot($1.x - $0.x, $1.y - $0.y) }
        var left = lengths.reduce(0, +) * share
        var points = [shape[0]]
        for ((from, to), length) in zip(pairs, lengths) {
            if left >= length {
                points.append(to)
                left -= length
            } else {
                let f = left / length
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

    /// A mouse seen from above, its top left corner at `at`, with the button that draws lit while
    /// pressed: the right one, the wheel, or one of the side buttons for Back and Forward.
    private func drawMouse(_ context: inout GraphicsContext, at origin: CGPoint, pressed: Bool, alpha: Double) {
        let (w, h, buttons): (CGFloat, CGFloat, CGFloat) = (30, 46, 18)
        let (x, y) = (origin.x, origin.y)
        let body = Path(roundedRect: CGRect(x: x, y: y, width: w, height: h), cornerRadius: w / 2)
        let wheel = CGRect(x: x + w / 2 - 2.5, y: y + 6, width: 5, height: 9)
        // Forward above Back, on its left side, where the thumb is.
        let sides: [(Int, CGRect)] = [(9, CGRect(x: x - 3, y: y + 20, width: 4, height: 7)),
                                      (8, CGRect(x: x - 3, y: y + 29, width: 4, height: 7))]
        let lit = GraphicsContext.Shading.color(Color.accentColor.opacity(alpha))
        let ink = GraphicsContext.Shading.color(Color.primary.opacity(0.8 * alpha))

        if pressed {
            var clipped = context
            clipped.clip(to: body)
            switch button {
            case 3: clipped.fill(Path(CGRect(x: x + w / 2, y: y, width: w / 2, height: buttons)), with: lit)
            case 2: clipped.fill(Path(wheel), with: lit)
            default: break
            }
        }
        context.stroke(body, with: ink, lineWidth: 2)
        var lines = Path()
        lines.move(to: CGPoint(x: x, y: y + buttons))
        lines.addLine(to: CGPoint(x: x + w, y: y + buttons))
        lines.move(to: CGPoint(x: x + w / 2, y: y))
        lines.addLine(to: CGPoint(x: x + w / 2, y: wheel.minY))
        lines.move(to: CGPoint(x: x + w / 2, y: wheel.maxY))
        lines.addLine(to: CGPoint(x: x + w / 2, y: y + buttons))
        context.stroke(lines, with: ink, lineWidth: 2)
        context.stroke(Path(wheel), with: ink, lineWidth: 1.5)
        if button == 8 || button == 9 {
            for (side, rect) in sides {
                if pressed && side == button {
                    context.fill(Path(rect), with: lit)
                } else {
                    context.stroke(Path(rect), with: ink, lineWidth: 1.5)
                }
            }
        }
    }
}
