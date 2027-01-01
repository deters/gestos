//! The example of drawing a gesture, on the welcome's step that draws it, in the welcome
//! animation's style, as on macOS (`macos/Sources/GestureDemo.swift`): the pointer presses, shown
//! by a ring, draws the suggested shape in a smooth curve with a glowing trail, and lets go, shown
//! by an arrowhead at its end. It plays over and over while it's shown.

use crate::ui::welcome_animation::{hand, pointer, smooth_curve, trail, BLUE};
use gtk::cairo;
use gtk::prelude::*;
use gtk4 as gtk;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

// The moments of one loop, in seconds.
const PRESS: f64 = 0.45;
const MOVE_END: f64 = 1.9;
const RELEASE: f64 = 2.3;
const LOOP: f64 = 3.2;

/// The area the example plays in, and the shape it draws, in any units: it's fitted to the area.
pub fn area(height: i32) -> (gtk::DrawingArea, Rc<RefCell<Vec<(f64, f64)>>>) {
    let area = gtk::DrawingArea::new();
    area.set_content_height(height);
    area.set_hexpand(true);
    area.set_accessible_role(gtk::AccessibleRole::Img);
    area.update_property(&[gtk::accessible::Property::Label("The pointer draws the suggested shape")]);
    let shape: Rc<RefCell<Vec<(f64, f64)>>> = Rc::default();
    let seconds = Rc::new(Cell::new(0.0));
    {
        let (shape, seconds) = (Rc::clone(&shape), Rc::clone(&seconds));
        area.set_draw_func(move |_, cr, width, height| {
            draw(cr, f64::from(width), f64::from(height), seconds.get(), &shape.borrow());
        });
    }
    let started = Cell::new(None::<i64>);
    area.add_tick_callback(move |area, clock| {
        let now = clock.frame_time();
        let start = started.get().unwrap_or(now);
        started.set(Some(start));
        seconds.set((now - start) as f64 / 1_000_000.0);
        area.queue_draw();
        gtk::glib::ControlFlow::Continue
    });
    (area, shape)
}

fn ease(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The shape fitted in the middle of the area, keeping its proportions, and made a smooth curve.
fn fitted(shape: &[(f64, f64)], width: f64, height: f64) -> Vec<(f64, f64)> {
    let (min_x, max_x) = shape.iter().fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p.0), b.max(p.0)));
    let (min_y, max_y) = shape.iter().fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p.1), b.max(p.1)));
    let size = (max_x - min_x).max(max_y - min_y).max(1.0);
    let room = (width.min(height) - 60.0).max(20.0);
    let scale = room / size;
    let (cx, cy) = ((min_x + max_x) / 2.0, (min_y + max_y) / 2.0);
    let placed: Vec<(f64, f64)> =
        shape.iter().map(|p| (width / 2.0 + (p.0 - cx) * scale, height / 2.0 + (p.1 - cy) * scale)).collect();
    smooth_curve(&placed)
}

fn draw(cr: &cairo::Context, width: f64, height: f64, seconds: f64, shape: &[(f64, f64)]) {
    if shape.len() < 2 {
        return;
    }
    let curve = fitted(shape, width, height);
    let t = seconds % LOOP;
    let drawn = hand((t - PRESS) / (MOVE_END - PRESS));
    let fade = 1.0 - ease((t - RELEASE) / (LOOP - RELEASE));
    let count = ((curve.len() as f64 * drawn) as usize).clamp(1, curve.len());
    let points = &curve[..count];
    let tip = points[points.len() - 1];
    // The ring where the button is pressed.
    let pressed = (t - PRESS + 0.15) / 0.5;
    if (0.0..1.0).contains(&pressed) {
        let start = curve[0];
        cr.set_source_rgba(BLUE.0, BLUE.1, BLUE.2, 0.8 * (1.0 - pressed));
        cr.set_line_width(2.0);
        cr.arc(start.0, start.1, 6.0 + 16.0 * pressed, 0.0, std::f64::consts::TAU);
        let _ = cr.stroke();
    }
    if t > PRESS && points.len() >= 2 {
        // Brighter for a moment as the button is let go.
        let flash = if t > MOVE_END { 1.0 + 0.3 * (1.0 - ((t - MOVE_END) / 0.4).clamp(0.0, 1.0)) } else { 1.0 };
        trail(cr, points, 5.0 * flash, fade);
        // The arrowhead once it's let go, the way it went.
        if t > MOVE_END {
            let before = curve[curve.len().saturating_sub(4)];
            let angle = (tip.1 - before.1).atan2(tip.0 - before.0);
            cr.set_source_rgba(BLUE.0, BLUE.1, BLUE.2, fade);
            cr.set_line_width(4.0);
            cr.set_line_cap(cairo::LineCap::Round);
            for side in [-0.55, 0.55] {
                cr.move_to(tip.0 - 14.0 * (angle + side).cos(), tip.1 - 14.0 * (angle + side).sin());
                cr.line_to(tip.0, tip.1);
            }
            let _ = cr.stroke();
        }
    }
    let shown = ease(t / 0.35).min(fade);
    pointer(cr, tip, 1.0, shown);
}
