//! The welcome's animation, without words, in the "Noturno brilhante" style the designs chose, as
//! on macOS (`macos/Sources/WelcomeAnimation.swift`): on a dark screen, the pointer draws three
//! gestures in smooth curves, at a hand's speed, inside and outside the window, with a trail that
//! glows from violet to blue, and each one's action follows: a window closes, a page goes back, and
//! three windows spread out side by side.

use gtk::cairo;
use gtk::prelude::*;
use gtk4 as gtk;

// How long each moment of one gesture takes, in seconds.
const CURSOR_IN: f64 = 0.5;
const DRAWING: f64 = 1.5;
const SETTLE: f64 = 0.35;
const ACTING: f64 = 1.3;
const REST: f64 = 0.9;
const ONE: f64 = CURSOR_IN + DRAWING + SETTLE + ACTING + REST;

pub const VIOLET: (f64, f64, f64) = (0.61, 0.42, 1.0);
pub const BLUE: (f64, f64, f64) = (0.29, 0.64, 1.0);

#[derive(Clone, Copy)]
enum Action {
    Close,
    Back,
    Overview,
}

/// Each gesture's action, and the points its curve goes through, around the middle of a scene 480
/// by 300: a hook around the window, a sweep to the left over its top, and a flick up on the desk
/// away from the windows, as gestures are drawn anywhere on the screen.
const GESTURES: [(Action, &[(f64, f64)]); 3] = [
    (Action::Close, &[(-150.0, -96.0), (-146.0, -20.0), (-128.0, 50.0), (-70.0, 92.0), (30.0, 96.0), (150.0, 84.0)]),
    (Action::Back, &[(196.0, -30.0), (110.0, -74.0), (0.0, -84.0), (-110.0, -66.0), (-196.0, -24.0)]),
    (Action::Overview, &[(178.0, 118.0), (170.0, 50.0), (172.0, -20.0), (186.0, -78.0), (204.0, -112.0)]),
];

/// The area the animation plays in, as long as it's shown.
pub fn area() -> gtk::DrawingArea {
    let area = gtk::DrawingArea::new();
    area.set_content_height(300);
    area.set_hexpand(true);
    area.set_accessible_role(gtk::AccessibleRole::Img);
    area.update_property(&[gtk::accessible::Property::Label(
        "A pointer draws three gestures, and each runs its action: a window closes, a page goes back, and all windows spread out",
    )]);
    let curves: Vec<Vec<(f64, f64)>> = GESTURES.iter().map(|(_, points)| smooth_curve(points)).collect();
    let started = std::rc::Rc::new(std::cell::Cell::new(None::<i64>));
    let seconds = std::rc::Rc::new(std::cell::Cell::new(0.0));
    {
        let seconds = std::rc::Rc::clone(&seconds);
        area.set_draw_func(move |_, cr, width, height| {
            draw(cr, f64::from(width), f64::from(height), seconds.get(), &curves);
        });
    }
    area.add_tick_callback(move |area, clock| {
        let now = clock.frame_time();
        let start = started.get().unwrap_or(now);
        started.set(Some(start));
        seconds.set((now - start) as f64 / 1_000_000.0);
        area.queue_draw();
        gtk::glib::ControlFlow::Continue
    });
    area
}

/// A smooth curve through the points, as a hand draws, with its points spaced evenly along it, so
/// the timing alone gives its speed.
pub fn smooth_curve(points: &[(f64, f64)]) -> Vec<(f64, f64)> {
    if points.len() < 2 {
        return points.to_vec();
    }
    let mut p = vec![points[0]];
    p.extend_from_slice(points);
    p.push(points[points.len() - 1]);
    let mut out = Vec::new();
    for i in 1..p.len() - 2 {
        for step in 0..24 {
            let t = f64::from(step) / 24.0;
            let (t2, t3) = (t * t, t * t * t);
            let f = |a: f64, b: f64, c: f64, d: f64| {
                0.5 * (2.0 * b + (-a + c) * t + (2.0 * a - 5.0 * b + 4.0 * c - d) * t2 + (-a + 3.0 * b - 3.0 * c + d) * t3)
            };
            out.push((f(p[i - 1].0, p[i].0, p[i + 1].0, p[i + 2].0), f(p[i - 1].1, p[i].1, p[i + 1].1, p[i + 2].1)));
        }
    }
    out.push(points[points.len() - 1]);
    let mut lengths = vec![0.0];
    for i in 1..out.len() {
        lengths.push(lengths[i - 1] + (out[i].0 - out[i - 1].0).hypot(out[i].1 - out[i - 1].1));
    }
    let total = *lengths.last().unwrap_or(&0.0);
    let mut even = Vec::new();
    let mut j = 0;
    for n in 0..=90 {
        let d = total * f64::from(n) / 90.0;
        while j < lengths.len() - 2 && lengths[j + 1] < d {
            j += 1;
        }
        let span = lengths[j + 1] - lengths[j];
        let f = if span > 0.0 { (d - lengths[j]) / span } else { 0.0 };
        even.push((out[j].0 + (out[j + 1].0 - out[j].0) * f, out[j].1 + (out[j + 1].1 - out[j].1) * f));
    }
    even
}

fn ease(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// How far along a hand is: slow to start, fast in the middle, slow to stop.
pub fn hand(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * t * (10.0 - 15.0 * t + 6.0 * t * t)
}

fn rounded(cr: &cairo::Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    let r = r.min(w / 2.0).min(h / 2.0);
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -std::f64::consts::FRAC_PI_2, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, std::f64::consts::FRAC_PI_2);
    cr.arc(x + r, y + h - r, r, std::f64::consts::FRAC_PI_2, std::f64::consts::PI);
    cr.arc(x + r, y + r, r, std::f64::consts::PI, 3.0 * std::f64::consts::FRAC_PI_2);
    cr.close_path();
}

fn draw(cr: &cairo::Context, w: f64, h: f64, seconds: f64, curves: &[Vec<(f64, f64)>]) {
    let k = (w / 480.0).min(h / 300.0);
    let turn = (seconds / ONE) as usize % GESTURES.len();
    let t = seconds % ONE;
    let action = GESTURES[turn].0;
    let curve = &curves[turn];

    rounded(cr, 0.0, 0.0, w, h, 16.0);
    cr.clip();
    let sky = cairo::RadialGradient::new(w / 2.0, h * 0.35, 10.0, w / 2.0, h * 0.35, w * 0.7);
    sky.add_color_stop_rgb(0.0, 0.11, 0.11, 0.25);
    sky.add_color_stop_rgb(1.0, 0.04, 0.04, 0.08);
    let _ = cr.set_source(&sky);
    let _ = cr.paint();

    let (cx, cy) = (w / 2.0, h / 2.0);
    let drawn = (t - CURSOR_IN) / DRAWING;
    let acted = ease((t - CURSOR_IN - DRAWING - SETTLE) / ACTING);
    let (ww, wh) = (210.0 * k, 135.0 * k);
    desk(cr, w, h, k);

    match action {
        Action::Close => {
            let scale = 1.0 - 0.25 * acted;
            let alpha = 1.0 - ease((t - CURSOR_IN - DRAWING - SETTLE) / ACTING * 1.2);
            let _ = cr.save();
            cr.translate(cx, cy);
            cr.scale(scale, scale);
            cr.push_group();
            window(cr, -ww / 2.0, -wh / 2.0, ww, wh, false);
            let _ = cr.pop_group_to_source();
            let _ = cr.paint_with_alpha(alpha);
            let _ = cr.restore();
        }
        Action::Back => {
            let _ = cr.save();
            rounded(cr, cx - ww / 2.0 - 10.0 * k, cy - wh / 2.0 - 10.0 * k, ww + 20.0 * k, wh + 20.0 * k, 16.0 * k);
            cr.clip();
            let offset = ww * 1.15 * acted;
            window(cr, cx - ww / 2.0 - ww * 1.15 + offset, cy - wh / 2.0, ww, wh, true);
            window(cr, cx - ww / 2.0 + offset, cy - wh / 2.0, ww, wh, false);
            let _ = cr.restore();
        }
        Action::Overview => {
            // Three windows, stacked, then side by side, smaller.
            for i in [2_i32, 1, 0] {
                let d = f64::from(i - 1);
                let stacked = (cx - ww / 2.0 + d * 22.0 * k, cy - wh / 2.0 + d * 16.0 * k);
                let scale = 1.0 - 0.55 * acted;
                let spread = (cx + d * 130.0 * k - ww * 0.45 / 2.0, cy - 20.0 * k - wh * 0.45 / 2.0);
                let at = (stacked.0 + (spread.0 - stacked.0) * acted, stacked.1 + (spread.1 - stacked.1) * acted);
                let _ = cr.save();
                cr.translate(at.0, at.1);
                cr.scale(scale, scale);
                window(cr, 0.0, 0.0, ww, wh, i == 1);
                let _ = cr.restore();
            }
        }
    }

    // The trail, drawn by the pointer, which fades as the action happens.
    let place = |p: &(f64, f64)| (cx + p.0 * k, cy + p.1 * k);
    let fade = 1.0 - ease((t - CURSOR_IN - DRAWING) / (SETTLE + 0.3));
    let count = ((curve.len() as f64 * hand(drawn)) as usize).max(2).min(curve.len());
    let points: Vec<(f64, f64)> = curve[..count].iter().map(place).collect();
    let mut tip = place(&curve[0]);
    if drawn > 0.0 && points.len() >= 2 {
        tip = points[points.len() - 1];
        trail(cr, &points, 6.0 * k, fade);
    }
    let shown = ease(t / CURSOR_IN).min(1.0 - ease((t - CURSOR_IN - DRAWING - SETTLE - ACTING * 0.5) / 0.4));
    pointer(cr, tip, k * 1.1, shown);
}

/// A glowing trail along the points, from faint violet where it starts to blue at its tip: wide,
/// faint strokes under the line stand for the glow.
pub fn trail(cr: &cairo::Context, points: &[(f64, f64)], width: f64, alpha: f64) {
    if points.len() < 2 || alpha <= 0.0 {
        return;
    }
    let (first, last) = (points[0], points[points.len() - 1]);
    let _ = cr.save();
    cr.set_line_cap(cairo::LineCap::Round);
    cr.set_line_join(cairo::LineJoin::Round);
    for (grow, strength) in [(3.2, 0.07), (2.4, 0.1), (1.7, 0.16), (1.0, 1.0)] {
        let shading = cairo::LinearGradient::new(first.0, first.1, last.0, last.1);
        shading.add_color_stop_rgba(0.0, VIOLET.0, VIOLET.1, VIOLET.2, 0.3 * alpha * strength);
        shading.add_color_stop_rgba(1.0, BLUE.0, BLUE.1, BLUE.2, alpha * strength);
        let _ = cr.set_source(&shading);
        cr.set_line_width(width * grow);
        cr.move_to(first.0, first.1);
        for point in &points[1..] {
            cr.line_to(point.0, point.1);
        }
        let _ = cr.stroke();
    }
    let _ = cr.restore();
}

/// A bar at the top and a dock at the bottom, so the scene reads as the whole screen.
fn desk(cr: &cairo::Context, w: f64, h: f64, k: f64) {
    cr.set_source_rgba(1.0, 1.0, 1.0, 0.06);
    cr.rectangle(0.0, 0.0, w, 14.0 * k);
    let _ = cr.fill();
    let (dx, dy, dw, dh) = ((w - 150.0 * k) / 2.0, h - 34.0 * k, 150.0 * k, 26.0 * k);
    rounded(cr, dx, dy, dw, dh, 9.0 * k);
    let _ = cr.fill();
    let icons = [(0.44, 0.55, 1.0), (0.61, 0.42, 1.0), (0.24, 0.78, 0.65), (1.0, 0.54, 0.4), (1.0, 0.85, 0.3)];
    for (i, (r, g, b)) in icons.iter().enumerate() {
        cr.set_source_rgba(*r, *g, *b, 0.8);
        rounded(cr, dx + 12.0 * k + i as f64 * 27.0 * k, dy + 5.0 * k, 16.0 * k, 16.0 * k, 4.0 * k);
        let _ = cr.fill();
    }
}

/// A window: its title bar with three dots, and blocks for what's in it, either of two pages.
fn window(cr: &cairo::Context, x: f64, y: f64, w: f64, h: f64, page: bool) {
    let _ = cr.save();
    // Its shadow, under it.
    for (spread, alpha) in [(10.0, 0.06), (6.0, 0.08), (3.0, 0.1)] {
        cr.set_source_rgba(0.0, 0.0, 0.0, alpha);
        rounded(cr, x - spread / 2.0, y + 6.0 - spread / 2.0, w + spread, h + spread, 12.0 + spread / 2.0);
        let _ = cr.fill();
    }
    rounded(cr, x, y, w, h, 12.0);
    cr.set_source_rgb(0.11, 0.11, 0.2);
    let _ = cr.fill_preserve();
    let _ = cr.save();
    cr.clip();
    cr.set_source_rgb(0.15, 0.15, 0.25);
    cr.rectangle(x, y, w, 22.0);
    let _ = cr.fill();
    for (i, (r, g, b)) in [(1.0, 0.37, 0.34), (1.0, 0.74, 0.18), (0.16, 0.78, 0.25)].iter().enumerate() {
        cr.set_source_rgb(*r, *g, *b);
        cr.arc(x + 14.0 + i as f64 * 13.0, y + 11.0, 4.0, 0.0, std::f64::consts::TAU);
        let _ = cr.fill();
    }
    let block = (0.19, 0.19, 0.31);
    let other = (0.17, 0.24, 0.37);
    let blocks: [(f64, f64, f64, f64, (f64, f64, f64)); 4] = if page {
        [(0.08, 0.2, 0.84, 0.22, other), (0.08, 0.5, 0.4, 0.36, block), (0.52, 0.5, 0.4, 0.16, block), (0.52, 0.7, 0.4, 0.16, block)]
    } else {
        [(0.08, 0.2, 0.5, 0.1, block), (0.08, 0.36, 0.84, 0.08, block), (0.08, 0.5, 0.84, 0.08, block), (0.08, 0.64, 0.6, 0.08, block)]
    };
    for (bx, by, bw, bh, (r, g, b)) in blocks {
        cr.set_source_rgb(r, g, b);
        rounded(cr, x + bx * w, y + by * h, bw * w, bh * h, 5.0);
        let _ = cr.fill();
    }
    let _ = cr.restore();
    rounded(cr, x, y, w, h, 12.0);
    cr.set_source_rgba(1.0, 1.0, 1.0, 0.08);
    cr.set_line_width(1.0);
    let _ = cr.stroke();
    let _ = cr.restore();
}

/// The pointer, with its tip at `tip`.
pub fn pointer(cr: &cairo::Context, tip: (f64, f64), scale: f64, alpha: f64) {
    if alpha <= 0.0 {
        return;
    }
    let offsets = [(0.0, 0.0), (0.0, 22.0), (6.0, 17.0), (10.0, 26.0), (14.0, 24.0), (10.0, 15.0), (18.0, 15.0)];
    let _ = cr.save();
    cr.move_to(tip.0, tip.1);
    for (dx, dy) in &offsets[1..] {
        cr.line_to(tip.0 + dx * scale, tip.1 + dy * scale);
    }
    cr.close_path();
    cr.set_source_rgba(1.0, 1.0, 1.0, alpha);
    let _ = cr.fill_preserve();
    cr.set_source_rgba(0.0, 0.0, 0.0, alpha);
    cr.set_line_width(1.5);
    cr.set_line_join(cairo::LineJoin::Round);
    let _ = cr.stroke();
    let _ = cr.restore();
}
