// The welcome's animation, without words, in the "Noturno brilhante" style the designs chose: on a
// dark screen, the pointer draws three gestures in smooth curves, at a hand's speed, inside and
// outside the window, with a trail
// that glows from violet to blue, and each one's action follows: a window closes, a page goes back,
// and three windows spread out side by side. Without motion, it's one still picture.

import SwiftUI

struct WelcomeAnimation: View {
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var start = Date()
    /// Whether it plays though motion is reduced, after a click on its play button.
    @State private var playing = false

    private var still: Bool { reduceMotion && !playing }

    var body: some View {
        TimelineView(.animation(paused: still)) { timeline in
            Canvas { context, size in
                let seconds = still ? Self.cursorIn + Self.drawing : timeline.date.timeIntervalSince(start)
                Self.draw(&context, size: size, seconds: seconds)
            }
        }
        .aspectRatio(16 / 10, contentMode: .fit)
        .clipShape(RoundedRectangle(cornerRadius: 16))
        .overlay {
            if still {
                PlayButton {
                    start = Date()
                    playing = true
                }
            }
        }
        .accessibilityLabel("A pointer draws three gestures, and each runs its action: a window closes, a page goes back, and all windows spread out")
    }

    // How long each moment of one gesture takes, in seconds.
    private static let cursorIn = 0.5
    private static let drawing = 1.5
    private static let settle = 0.35
    private static let acting = 1.3
    private static let rest = 0.9
    private static let one = cursorIn + drawing + settle + acting + rest

    private enum Action { case close, back, overview }

    /// Each gesture's action, and the points its curve goes through, around the middle of a scene
    /// 480 by 300: a hook around the window, a sweep to the left over its top, and a flick up on
    /// the desk away from the windows, as gestures are drawn anywhere on the screen.
    private static let gestures: [(Action, [CGPoint])] = [
        (.close, [(-150, -96), (-146, -20), (-128, 50), (-70, 92), (30, 96), (150, 84)].map { CGPoint(x: $0.0, y: $0.1) }),
        (.back, [(196, -30), (110, -74), (0, -84), (-110, -66), (-196, -24)].map { CGPoint(x: $0.0, y: $0.1) }),
        (.overview, [(178, 118), (170, 50), (172, -20), (186, -78), (204, -112)].map { CGPoint(x: $0.0, y: $0.1) }),
    ]
    private static let curves: [[CGPoint]] = gestures.map { smoothCurve(through: $0.1) }

    /// A smooth curve through the points, as a hand draws, with its points spaced evenly along it,
    /// so the timing alone gives its speed.
    static func smoothCurve(through points: [CGPoint]) -> [CGPoint] {
        let p = [points[0]] + points + [points[points.count - 1]]
        var out: [CGPoint] = []
        for i in 1..<(p.count - 2) {
            for step in 0..<24 {
                let t = Double(step) / 24, t2 = t * t, t3 = t2 * t
                func f(_ a: Double, _ b: Double, _ c: Double, _ d: Double) -> Double {
                    0.5 * (2 * b + (-a + c) * t + (2 * a - 5 * b + 4 * c - d) * t2 + (-a + 3 * b - 3 * c + d) * t3)
                }
                out.append(CGPoint(x: f(p[i - 1].x, p[i].x, p[i + 1].x, p[i + 2].x),
                                   y: f(p[i - 1].y, p[i].y, p[i + 1].y, p[i + 2].y)))
            }
        }
        out.append(points[points.count - 1])
        var lengths: [Double] = [0]
        for i in 1..<out.count {
            lengths.append(lengths[i - 1] + hypot(out[i].x - out[i - 1].x, out[i].y - out[i - 1].y))
        }
        let total = lengths.last ?? 0
        var even: [CGPoint] = []
        var j = 0
        for n in 0...90 {
            let d = total * Double(n) / 90
            while j < lengths.count - 2 && lengths[j + 1] < d { j += 1 }
            let span = lengths[j + 1] - lengths[j]
            let f = span > 0 ? (d - lengths[j]) / span : 0
            even.append(CGPoint(x: out[j].x + (out[j + 1].x - out[j].x) * f, y: out[j].y + (out[j + 1].y - out[j].y) * f))
        }
        return even
    }

    private static func ease(_ t: Double) -> Double {
        let t = min(max(t, 0), 1)
        return t * t * (3 - 2 * t)
    }

    /// How far along a hand is: slow to start, fast in the middle, slow to stop.
    static func hand(_ t: Double) -> Double {
        let t = min(max(t, 0), 1)
        return t * t * t * (10 - 15 * t + 6 * t * t)
    }

    static let violet = Color(red: 0.61, green: 0.42, blue: 1)
    static let blue = Color(red: 0.29, green: 0.64, blue: 1)

    private static func draw(_ context: inout GraphicsContext, size: CGSize, seconds: Double) {
        let (w, h) = (size.width, size.height)
        let k = min(w / 480, h / 300)
        let turn = Int(seconds / one) % gestures.count
        let t = seconds.truncatingRemainder(dividingBy: one)
        let (action, _) = gestures[turn]
        let curve = curves[turn]

        context.fill(Path(CGRect(origin: .zero, size: size)), with: .radialGradient(
            Gradient(colors: [Color(red: 0.11, green: 0.11, blue: 0.25), Color(red: 0.04, green: 0.04, blue: 0.08)]),
            center: CGPoint(x: w / 2, y: h * 0.35), startRadius: 10, endRadius: w * 0.7))

        let center = CGPoint(x: w / 2, y: h / 2)
        let drawn = (t - cursorIn) / drawing
        let acted = ease((t - cursorIn - drawing - settle) / acting)
        let ww = 210 * k, wh = 135 * k
        desk(&context, size: size, k: k)

        switch action {
        case .close:
            var c = context
            let scale = 1 - 0.25 * acted
            c.translateBy(x: center.x, y: center.y)
            c.scaleBy(x: scale, y: scale)
            c.opacity = 1 - ease((t - cursorIn - drawing - settle) / acting * 1.2)
            window(&c, CGRect(x: -ww / 2, y: -wh / 2, width: ww, height: wh), page: false, k: k)
        case .back:
            var c = context
            c.clip(to: Path(roundedRect: CGRect(x: center.x - ww / 2 - 10 * k, y: center.y - wh / 2 - 10 * k,
                                                width: ww + 20 * k, height: wh + 20 * k), cornerRadius: 16 * k))
            let offset = ww * 1.15 * acted
            window(&c, CGRect(x: center.x - ww / 2 - ww * 1.15 + offset, y: center.y - wh / 2, width: ww, height: wh), page: true, k: k)
            window(&c, CGRect(x: center.x - ww / 2 + offset, y: center.y - wh / 2, width: ww, height: wh), page: false, k: k)
        case .overview:
            // Three windows, stacked, then side by side, smaller.
            for i in [2, 1, 0] {
                let stacked = CGPoint(x: center.x - ww / 2 + Double(i - 1) * 22 * k, y: center.y - wh / 2 + Double(i - 1) * 16 * k)
                let scale = 1 - 0.55 * acted
                let spread = CGPoint(x: center.x + Double(i - 1) * 130 * k - ww * 0.45 / 2, y: center.y - 20 * k - wh * 0.45 / 2)
                let at = CGPoint(x: stacked.x + (spread.x - stacked.x) * acted, y: stacked.y + (spread.y - stacked.y) * acted)
                var c = context
                c.translateBy(x: at.x, y: at.y)
                c.scaleBy(x: scale, y: scale)
                window(&c, CGRect(x: 0, y: 0, width: ww, height: wh), page: i == 1, k: k)
            }
        }

        // The trail, drawn by the pointer, which fades as the action happens.
        let place = { (p: CGPoint) in CGPoint(x: center.x + p.x * k, y: center.y + p.y * k) }
        let fade = 1 - ease((t - cursorIn - drawing) / (settle + 0.3))
        let count = max(2, Int(Double(curve.count) * hand(drawn)))
        let points = curve.prefix(count).map(place)
        var tip = place(curve[0])
        if drawn > 0, points.count >= 2 {
            var trail = Path()
            trail.addLines(points)
            tip = points[points.count - 1]
            let shading = GraphicsContext.Shading.linearGradient(
                Gradient(colors: [violet.opacity(0.3 * fade), blue.opacity(fade)]),
                startPoint: points[0], endPoint: tip)
            var glow = context
            glow.addFilter(.blur(radius: 8 * k))
            glow.stroke(trail, with: shading, style: StrokeStyle(lineWidth: 12 * k, lineCap: .round, lineJoin: .round))
            context.stroke(trail, with: shading, style: StrokeStyle(lineWidth: 6 * k, lineCap: .round, lineJoin: .round))
        }
        let shown = min(ease(t / cursorIn), 1 - ease((t - cursorIn - drawing - settle - acting * 0.5) / 0.4))
        pointer(&context, at: tip, scale: k * 1.1, alpha: shown)
    }

    /// A menu bar at the top and a Dock at the bottom, so the scene reads as the whole screen.
    private static func desk(_ context: inout GraphicsContext, size: CGSize, k: CGFloat) {
        let faint = GraphicsContext.Shading.color(.white.opacity(0.06))
        context.fill(Path(CGRect(x: 0, y: 0, width: size.width, height: 14 * k)), with: faint)
        let dock = CGRect(x: (size.width - 150 * k) / 2, y: size.height - 34 * k, width: 150 * k, height: 26 * k)
        context.fill(Path(roundedRect: dock, cornerRadius: 9 * k), with: faint)
        let icons = [Color(red: 0.44, green: 0.55, blue: 1), Color(red: 0.61, green: 0.42, blue: 1), Color(red: 0.24, green: 0.78, blue: 0.65),
                     Color(red: 1, green: 0.54, blue: 0.4), Color(red: 1, green: 0.85, blue: 0.3)]
        for (i, icon) in icons.enumerated() {
            context.fill(Path(roundedRect: CGRect(x: dock.minX + 12 * k + CGFloat(i) * 27 * k, y: dock.minY + 5 * k, width: 16 * k, height: 16 * k),
                              cornerRadius: 4 * k), with: .color(icon.opacity(0.8)))
        }
    }

    /// A window: its title bar with three dots, and blocks for what's in it, either of two pages.
    private static func window(_ context: inout GraphicsContext, _ rect: CGRect, page: Bool, k: Double) {
        let shape = Path(roundedRect: rect, cornerRadius: 12)
        var shadowed = context
        shadowed.addFilter(.shadow(color: .black.opacity(0.35), radius: 12, y: 6))
        shadowed.fill(shape, with: .color(Color(red: 0.11, green: 0.11, blue: 0.2)))
        var inside = context
        inside.clip(to: shape)
        inside.fill(Path(CGRect(x: rect.minX, y: rect.minY, width: rect.width, height: 22)), with: .color(Color(red: 0.15, green: 0.15, blue: 0.25)))
        let dots = [Color(red: 1, green: 0.37, blue: 0.34), Color(red: 1, green: 0.74, blue: 0.18), Color(red: 0.16, green: 0.78, blue: 0.25)]
        for (i, dot) in dots.enumerated() {
            inside.fill(Path(ellipseIn: CGRect(x: rect.minX + 10 + Double(i) * 13, y: rect.minY + 7, width: 8, height: 8)), with: .color(dot))
        }
        let block = Color(red: 0.19, green: 0.19, blue: 0.31)
        let other = Color(red: 0.17, green: 0.24, blue: 0.37)
        let blocks: [(Double, Double, Double, Double, Color)] = page
            ? [(0.08, 0.2, 0.84, 0.22, other), (0.08, 0.5, 0.4, 0.36, block), (0.52, 0.5, 0.4, 0.16, block), (0.52, 0.7, 0.4, 0.16, block)]
            : [(0.08, 0.2, 0.5, 0.1, block), (0.08, 0.36, 0.84, 0.08, block), (0.08, 0.5, 0.84, 0.08, block), (0.08, 0.64, 0.6, 0.08, block)]
        for (x, y, bw, bh, color) in blocks {
            inside.fill(Path(roundedRect: CGRect(x: rect.minX + x * rect.width, y: rect.minY + y * rect.height,
                                                 width: bw * rect.width, height: bh * rect.height), cornerRadius: 5),
                        with: .color(color))
        }
        context.stroke(shape, with: .color(.white.opacity(0.08)), lineWidth: 1)
    }

    /// The pointer, as macOS draws it, with its tip at `at`.
    static func pointer(_ context: inout GraphicsContext, at tip: CGPoint, scale: Double, alpha: Double) {
        guard alpha > 0 else { return }
        let offsets: [(Double, Double)] = [(0, 0), (0, 22), (6, 17), (10, 26), (14, 24), (10, 15), (18, 15)]
        var arrow = Path()
        arrow.addLines(offsets.map { CGPoint(x: tip.x + $0.0 * scale, y: tip.y + $0.1 * scale) })
        arrow.closeSubpath()
        context.fill(arrow, with: .color(.white.opacity(alpha)))
        context.stroke(arrow, with: .color(.black.opacity(alpha)), style: StrokeStyle(lineWidth: 1.5, lineJoin: .round))
    }
}

/// The button over an animation that motion settings keep still, which plays it anyway.
struct PlayButton: View {
    let play: () -> Void

    var body: some View {
        Button(action: play) {
            Image(systemName: "play.fill")
                .font(.title)
                .foregroundStyle(.white)
                .frame(width: 64, height: 64)
                .background(Color.black.opacity(0.55), in: Circle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel("Play the animation")
    }
}
