//! The action wheel in a window of its own, where the desktop can't show it without one: a
//! transparent layer over the screen, with the wheel where the pointer is. Moving the pointer toward
//! a slot picks it, and a click runs it, or moving past the edge, as in GNOME's extension.

use gestos::action_wheels::{slot_at, slot_offset, EdgeCrossing, ShownWheel, DEAD_ZONE};
use gtk::prelude::*;
use gtk::{gdk, glib};
use gtk4 as gtk;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

const POINTER_WAIT_MILLIS: u64 = 500;
const POINTER_ASK_MILLIS: u64 = 50;
const EXIT_CLOSED: i32 = 1;

/// As the extension draws it: a disc, with each slot's icon and label on it, in the direction the
/// slot is. The slots fit between the middle and the disc's edge without touching each other.
const RADIUS: f64 = 180.0;
const SLOT_DISTANCE: f64 = 120.0;
const SLOT_WIDTH: i32 = 84;
const SLOT_HEIGHT: i32 = 58;
const CENTER_RADIUS: f64 = 40.0;
/// With Swipe, the disc has an edge, in a part for each action, that lights up as the pointer goes
/// past it. The wheel stays for that long, so it's seen.
const EDGE_WIDTH: f64 = 6.0;
const EDGE_GAP: f64 = 0.03;
const LIT_MILLIS: u64 = 120;
/// How far the wheel reaches from its center.
const REACH: f64 = RADIUS + 8.0;

fn pick(slot: usize) -> ! {
    println!("{slot}");
    std::process::exit(0);
}

fn close() -> ! {
    std::process::exit(EXIT_CLOSED);
}

/// Where the wheel's center goes along one side so that all of it shows: at the pointer, moved in
/// from the edges where it would be cut off.
fn center_on_screen(pointer: f64, reach: f64, size: f64) -> f64 {
    if size <= 2.0 * reach {
        return size / 2.0;
    }
    pointer.clamp(reach, size - reach)
}

fn slot_widget(slot: &gestos::action_wheels::ShownSlot) -> gtk::Box {
    let content = gtk::Box::new(gtk::Orientation::Vertical, 3);
    content.add_css_class("wheel-slot");
    content.set_size_request(SLOT_WIDTH, SLOT_HEIGHT);
    // In the middle of the slot, whether the label takes one line or two.
    let icon = gtk::Image::from_icon_name(if slot.icon.is_empty() { "system-run-symbolic" } else { &slot.icon });
    icon.set_pixel_size(20);
    icon.set_vexpand(true);
    icon.set_valign(gtk::Align::End);
    content.append(&icon);
    let text = if slot.opens_wheel { format!("{} ›", slot.label) } else { slot.label.clone() };
    let label = gtk::Label::new(Some(&text));
    label.set_wrap(true);
    label.set_wrap_mode(gtk::pango::WrapMode::WordChar);
    label.set_lines(2);
    label.set_ellipsize(gtk::pango::EllipsizeMode::End);
    label.set_justify(gtk::Justification::Center);
    label.set_width_chars(1);
    label.set_max_width_chars(1);
    label.set_vexpand(true);
    label.set_valign(gtk::Align::Start);
    content.append(&label);
    content
}

fn empty_slot_widget() -> gtk::Box {
    let dot = gtk::Box::new(gtk::Orientation::Vertical, 0);
    dot.add_css_class("wheel-empty");
    dot.set_size_request(10, 10);
    dot
}

/// Where the pointer is over the window, where the desktop says so.
fn pointer_over(window: &gtk::ApplicationWindow) -> Option<(f64, f64)> {
    let surface = window.surface()?;
    let pointer = gdk::Display::default()?.default_seat()?.pointer()?;
    let (over, x, y) = pointer.surface_at_position();
    (over.as_ref() == Some(&surface) && window.width() > 0).then_some((x, y))
}

/// The angles where a slot's part of the disc starts and ends, as Cairo has them, from the right.
fn slot_angles(slot: usize) -> (f64, f64) {
    use std::f64::consts::PI;
    let middle = slot as f64 * PI / 4.0 - PI / 2.0;
    (middle - PI / 8.0, middle + PI / 8.0)
}

/// Draws the disc's edge at each slot that has an action, given with whether it opens another
/// wheel, which has a color of its own. Where the pointer went past it, it's in another color.
fn draw_edge(cr: &gtk::cairo::Context, (x, y): (f64, f64), slots: &[Option<bool>], lit: Option<usize>) {
    cr.set_line_width(EDGE_WIDTH);
    for (slot, opens_wheel) in slots.iter().enumerate().filter_map(|(slot, opens)| Some((slot, (*opens)?))) {
        let (start, end) = slot_angles(slot);
        if lit == Some(slot) {
            cr.set_source_rgb(1.0, 0.82, 0.25);
        } else if opens_wheel {
            cr.set_source_rgba(0.24, 0.88, 0.76, 0.95);
        } else {
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.75);
        }
        cr.new_path();
        cr.arc(x, y, RADIUS - EDGE_WIDTH / 2.0, start + EDGE_GAP, end - EDGE_GAP);
        let _ = cr.stroke();
    }
}

/// Draws the disc, the picked direction's part of it lit, and the circle in the middle.
fn draw_ring(cr: &gtk::cairo::Context, (x, y): (f64, f64), picked: Option<usize>) {
    use std::f64::consts::PI;
    cr.set_source_rgba(0.1, 0.1, 0.12, 0.8);
    cr.arc(x, y, RADIUS, 0.0, 2.0 * PI);
    let _ = cr.fill();
    if let Some(slot) = picked {
        let (start, end) = slot_angles(slot);
        cr.set_source_rgba(0.21, 0.52, 0.89, 0.75);
        cr.arc(x, y, RADIUS, start, end);
        cr.arc_negative(x, y, CENTER_RADIUS, end, start);
        cr.close_path();
        let _ = cr.fill();
    }
    cr.set_source_rgba(0.06, 0.06, 0.08, 1.0);
    cr.arc(x, y, CENTER_RADIUS, 0.0, 2.0 * PI);
    let _ = cr.fill();
}

/// A transparent layer over the desktop with the wheel at the pointer. It's this large because
/// that's the only way to place something at the pointer on Wayland.
pub fn build_wheel_ui(app: &gtk::Application, wheel: ShownWheel) {
    let window = gtk::ApplicationWindow::new(app);
    window.set_decorated(false);
    window.add_css_class("action-wheel");

    let provider = gtk::CssProvider::new();
    provider.load_from_data(
        "window.action-wheel { background: transparent; }\n\
         .wheel-slot { color: white; font-size: 9pt; }\n\
         .wheel-empty { background-color: rgba(255, 255, 255, 0.25); border-radius: 5px; }\n\
         .wheel-name { color: white; font-size: 9pt; font-weight: bold; }\n",
    );
    if let Some(display) = gdk::Display::default() {
        gtk::style_context_add_provider_for_display(&display, &provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
    }

    let center = Rc::new(Cell::new(None::<(f64, f64)>));
    let picked = Rc::new(Cell::new(None::<usize>));
    // The slot whose edge the pointer went past. Its action runs in a moment, whatever comes next.
    let lit = Rc::new(Cell::new(None::<usize>));

    let ring = gtk::DrawingArea::new();
    ring.set_hexpand(true);
    ring.set_vexpand(true);
    {
        let center = Rc::clone(&center);
        let picked = Rc::clone(&picked);
        let lit = Rc::clone(&lit);
        let edges: Option<Vec<Option<bool>>> =
            wheel.swipe.then(|| wheel.slots.iter().map(|slot| slot.as_ref().map(|slot| slot.opens_wheel)).collect());
        ring.set_draw_func(move |_, cr, _, _| {
            if let Some(at) = center.get() {
                draw_ring(cr, at, picked.get());
                if let Some(edges) = &edges {
                    draw_edge(cr, at, edges, lit.get());
                }
            }
        });
    }

    let layer = gtk::Fixed::new();
    layer.set_can_target(false);
    let name = gtk::Label::new(Some(&wheel.name));
    name.add_css_class("wheel-name");
    name.set_ellipsize(gtk::pango::EllipsizeMode::End);
    name.set_size_request(2 * CENTER_RADIUS as i32 - 10, -1);
    name.set_justify(gtk::Justification::Center);
    let slots: Vec<Option<gtk::Box>> =
        wheel.slots.iter().map(|slot| slot.as_ref().map(slot_widget)).collect();
    let empties: Vec<gtk::Box> = wheel.slots.iter().filter(|slot| slot.is_none()).map(|_| empty_slot_widget()).collect();

    let overlay = gtk::Overlay::new();
    overlay.set_child(Some(&ring));
    overlay.add_overlay(&layer);
    window.set_child(Some(&overlay));
    layer.set_visible(false);

    // Placed once, where the pointer is when the layer appears, so the wheel doesn't move away.
    let place = {
        let window = window.clone();
        let layer = layer.clone();
        let ring = ring.clone();
        let center = Rc::clone(&center);
        let slots = slots.clone();
        let empties = empties.clone();
        let name = name.clone();
        move |x: f64, y: f64| {
            if center.get().is_some() || window.width() <= 0 || window.height() <= 0 {
                return;
            }
            let at = (
                center_on_screen(x, REACH, window.width() as f64),
                center_on_screen(y, REACH, window.height() as f64),
            );
            center.set(Some(at));
            let mut empties = empties.iter();
            for (index, slot) in slots.iter().enumerate() {
                let (dx, dy) = slot_offset(index, SLOT_DISTANCE);
                match slot {
                    Some(widget) => layer.put(
                        widget,
                        at.0 + dx - SLOT_WIDTH as f64 / 2.0,
                        at.1 + dy - SLOT_HEIGHT as f64 / 2.0,
                    ),
                    None => {
                        if let Some(dot) = empties.next() {
                            layer.put(dot, at.0 + dx - 5.0, at.1 + dy - 5.0);
                        }
                    }
                }
            }
            let width = 2 * CENTER_RADIUS as i32 - 10;
            let (_, height, _, _) = name.measure(gtk::Orientation::Vertical, width);
            layer.put(&name, at.0 - width as f64 / 2.0, at.1 - height as f64 / 2.0);
            layer.set_visible(true);
            ring.queue_draw();
        }
    };

    let update = {
        let ring = ring.clone();
        let center = Rc::clone(&center);
        let picked = Rc::clone(&picked);
        let slots = slots.clone();
        let lit = Rc::clone(&lit);
        move |x: f64, y: f64| {
            if lit.get().is_some() {
                return;
            }
            let Some((cx, cy)) = center.get() else { return };
            let slot = slot_at(x - cx, y - cy, DEAD_ZONE).filter(|&slot| slots[slot].is_some());
            if slot == picked.get() {
                return;
            }
            picked.set(slot);
            ring.queue_draw();
        }
    };

    // Without a click, going out past the ring's edge runs what's there.
    let crossing = wheel.swipe.then(|| Rc::new(RefCell::new(EdgeCrossing::default())));
    let run_lit = {
        let lit = Rc::clone(&lit);
        let ring = ring.clone();
        move |slot: usize| {
            if lit.get().is_none() {
                lit.set(Some(slot));
                ring.queue_draw();
                glib::timeout_add_local_once(std::time::Duration::from_millis(LIT_MILLIS), move || pick(slot));
            }
        }
    };
    let cross = {
        let run_lit = run_lit.clone();
        let center = Rc::clone(&center);
        let slots = slots.clone();
        let crossing = crossing.clone();
        move |x: f64, y: f64| {
            let (Some(crossing), Some((cx, cy))) = (&crossing, center.get()) else { return };
            let out = crossing.borrow_mut().moved((x - cx, y - cy), RADIUS);
            if let Some(slot) = out.filter(|&slot| slots[slot].is_some()) {
                run_lit(slot);
            }
        }
    };

    let motion = gtk::EventControllerMotion::new();
    {
        let place = place.clone();
        let update = update.clone();
        let cross = cross.clone();
        motion.connect_enter(move |_, x, y| {
            place(x, y);
            update(x, y);
            cross(x, y);
        });
    }
    {
        let place = place.clone();
        motion.connect_motion(move |_, x, y| {
            place(x, y);
            update(x, y);
            cross(x, y);
        });
    }
    // Moved fast, the pointer can go from inside the ring to a panel or another screen, where
    // this window can't follow it. The whole ring is in the window, so it's past the edge there.
    if let Some(crossing) = crossing {
        let picked = Rc::clone(&picked);
        motion.connect_leave(move |_| {
            if let (Some(slot), true) = (picked.get(), crossing.borrow_mut().left()) {
                run_lit(slot);
            }
        });
    }
    window.add_controller(motion);

    let keys = gtk::EventControllerKey::new();
    keys.connect_key_pressed(|_, keyval, _, _| {
        if keyval == gdk::Key::Escape {
            close();
        }
        glib::Propagation::Proceed
    });
    window.add_controller(keys);

    // Any button runs what's picked, as the gesture button's click reaches here like any other.
    // Nothing picked closes the wheel.
    let click = gtk::GestureClick::new();
    click.set_button(0);
    {
        let center = Rc::clone(&center);
        let slots = slots.clone();
        let lit = Rc::clone(&lit);
        click.connect_pressed(move |_, _, x, y| {
            if lit.get().is_some() {
                return;
            }
            let Some((cx, cy)) = center.get() else { close() };
            match slot_at(x - cx, y - cy, DEAD_ZONE).filter(|&slot| slots[slot].is_some()) {
                Some(slot) => pick(slot),
                None => close(),
            }
        });
    }
    window.add_controller(click);

    // The pointer is reported when it moves over the window. Where the desktop says where it is
    // without that, as X11 does, it's asked as soon as the window shows, so the wheel opens at the
    // pointer even when it's still.
    let asked = Rc::new(Cell::new(0u32));
    glib::timeout_add_local(std::time::Duration::from_millis(POINTER_ASK_MILLIS), {
        let window = window.clone();
        let place = place.clone();
        move || {
            if let Some((x, y)) = pointer_over(&window) {
                place(x, y);
                return glib::ControlFlow::Break;
            }
            asked.set(asked.get() + 1);
            if u64::from(asked.get()) * POINTER_ASK_MILLIS < POINTER_WAIT_MILLIS {
                return glib::ControlFlow::Continue;
            }
            // It might not be over this window, such as on the top bar. Rather than stay hidden,
            // the wheel shows in the middle.
            place(window.width() as f64 / 2.0, window.height() as f64 / 2.0);
            glib::ControlFlow::Break
        }
    });
    glib::timeout_add_local_once(std::time::Duration::from_millis(wheel.close_after_ms.into()), move || {
        if lit.get().is_none() {
            close();
        }
    });

    // Maximized rather than fullscreen, as the gesture chooser is, so what's behind it shows.
    if let Some(monitor) = gdk::Display::default()
        .and_then(|display| display.monitors().item(0))
        .and_then(|monitor| monitor.downcast::<gdk::Monitor>().ok())
    {
        let geometry = monitor.geometry();
        window.set_default_size(geometry.width(), geometry.height());
    }
    window.maximize();
    window.present();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wheel_stays_on_screen() {
        assert_eq!(center_on_screen(500.0, 200.0, 1000.0), 500.0);
        assert_eq!(center_on_screen(10.0, 200.0, 1000.0), 200.0);
        assert_eq!(center_on_screen(995.0, 200.0, 1000.0), 800.0);
        assert_eq!(center_on_screen(10.0, 200.0, 300.0), 150.0);
    }

    #[test]
    fn each_part_of_the_edge_is_where_the_pointer_goes_out_for_its_slot() {
        for slot in 0..8 {
            let (start, end) = slot_angles(slot);
            for angle in [start + EDGE_GAP, (start + end) / 2.0, end - EDGE_GAP] {
                assert_eq!(slot_at(RADIUS * angle.cos(), RADIUS * angle.sin(), DEAD_ZONE), Some(slot));
            }
        }
    }

    #[test]
    fn slots_stay_between_the_middle_and_the_edge() {
        let half = (SLOT_WIDTH as f64 / 2.0, SLOT_HEIGHT as f64 / 2.0);
        for slot in 0..8 {
            let (x, y) = slot_offset(slot, SLOT_DISTANCE);
            assert!((x.abs() + half.0).hypot(y.abs() + half.1) < RADIUS - EDGE_WIDTH, "slot {slot}");
            assert!((x.abs() - half.0).max(0.0).hypot((y.abs() - half.1).max(0.0)) > CENTER_RADIUS, "slot {slot}");
        }
    }

    #[test]
    fn slots_beside_each_other_do_not_overlap() {
        for slot in 0..8 {
            let (x1, y1) = slot_offset(slot, SLOT_DISTANCE);
            let (x2, y2) = slot_offset((slot + 1) % 8, SLOT_DISTANCE);
            let apart_across = (x1 - x2).abs() >= SLOT_WIDTH as f64;
            let apart_down = (y1 - y2).abs() >= SLOT_HEIGHT as f64;
            assert!(apart_across || apart_down, "slots {slot} and {}", (slot + 1) % 8);
        }
    }
}
