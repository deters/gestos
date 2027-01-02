//! The layer a gesture is drawn in, which darkens the whole screen, with a card in the middle, as on
//! macOS: the action's name, the area the drawing shows in, which stays empty until there's one,
//! the three steps of drawing a gesture, and the buttons. Each drawing shows in place of the one
//! before, and "Set" keeps the one shown. Escape and "Cancel" leave the gesture as it was.

use gtk::prelude::*;
use gtk::glib;
use gestos::protractor::{confused_with, Point2D};
use gestos::modifiers::Modifiers;
use gtk4 as gtk;
use std::rc::Rc;
use std::cell::{Cell, RefCell};
use crate::state::AppState;

/// How wide the card is, and how tall the area in it that the drawing shows in.
const CARD_WIDTH: i32 = 640;
const AREA_HEIGHT: i32 = 290;

/// A gesture as it's drawn: its shape, and the modifier keys held while drawing it.
#[derive(Clone, Default)]
pub struct Drawing {
    pub points: Vec<Point2D>,
    pub modifiers: Modifiers,
}

/// The modifier keys a gesture needs, which are those held while it's drawn. They're shown as the
/// keyboard's keys name them, as on a Mac's, or as there being none. While keys are held in the
/// window, they show instead, lit up, so that the key each name means can be found by pressing it.
#[derive(Clone)]
pub struct ModifierKeys {
    recorded: Rc<Cell<Modifiers>>,
    held: Rc<Cell<Modifiers>>,
    pub keys: gtk::Box,
}

impl ModifierKeys {
    pub fn new(initial: Modifiers) -> Self {
        // In the drawing's corner, as they're part of the gesture drawn there. Without any, the
        // corner is empty.
        let keys = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        keys.set_can_target(false);
        let modifier_keys = ModifierKeys {
            recorded: Rc::new(Cell::new(initial)),
            held: Rc::new(Cell::new(Modifiers::default())),
            keys,
        };
        modifier_keys.show();
        modifier_keys
    }

    pub fn set(&self, modifiers: Modifiers) {
        self.recorded.set(modifiers);
        self.show();
    }

    pub fn get(&self) -> Modifiers {
        self.recorded.get()
    }

    fn show(&self) {
        let held = self.held.get();
        let shown = if held.is_empty() { self.recorded.get() } else { held };
        while let Some(child) = self.keys.first_child() {
            self.keys.remove(&child);
        }
        let names = gestos::keyboards::modifier_names();
        for (i, name) in shown.shown_labels(&names).into_iter().enumerate() {
            if i > 0 {
                let plus = gtk::Label::new(Some("+"));
                plus.add_css_class("dim-label");
                self.keys.append(&plus);
            }
            let key = gtk::Label::new(Some(name));
            key.add_css_class("keycap");
            if !held.is_empty() {
                key.add_css_class("key-held");
            }
            self.keys.append(&key);
        }
    }

    /// The modifier a key is, by its key.
    fn modifier_of(key: gtk::gdk::Key) -> Option<Modifiers> {
        use gtk::gdk::Key;
        let mut modifier = Modifiers::default();
        match key {
            Key::Control_L | Key::Control_R => modifier.ctrl = true,
            Key::Alt_L | Key::Alt_R | Key::ISO_Level3_Shift => modifier.alt = true,
            Key::Shift_L | Key::Shift_R => modifier.shift = true,
            // Some keyboards' Super key comes as Meta or Hyper.
            Key::Super_L | Key::Super_R | Key::Meta_L | Key::Meta_R | Key::Hyper_L
            | Key::Hyper_R => modifier.super_key = true,
            _ => return None,
        }
        Some(modifier)
    }

    /// Shows the keys held in the window, while they are.
    fn light_up_held_keys(&self, window: &gtk::Window) {
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let pressed = self.clone();
        keys.connect_key_pressed(move |_, key, _, _| {
            if let Some(modifier) = Self::modifier_of(key) {
                let held = pressed.held.get();
                pressed.held.set(Modifiers {
                    ctrl: held.ctrl || modifier.ctrl,
                    alt: held.alt || modifier.alt,
                    shift: held.shift || modifier.shift,
                    super_key: held.super_key || modifier.super_key,
                });
                pressed.show();
            }
            glib::Propagation::Proceed
        });
        let released = self.clone();
        keys.connect_key_released(move |_, key, _, _| {
            if let Some(modifier) = Self::modifier_of(key) {
                let held = released.held.get();
                released.held.set(Modifiers {
                    ctrl: held.ctrl && !modifier.ctrl,
                    alt: held.alt && !modifier.alt,
                    shift: held.shift && !modifier.shift,
                    super_key: held.super_key && !modifier.super_key,
                });
                released.show();
            }
        });
        window.add_controller(keys);
        // A key let go in another window would stay lit.
        let left = self.clone();
        window.connect_is_active_notify(move |window| {
            if !window.is_active() {
                left.held.set(Modifiers::default());
                left.show();
            }
        });
    }
}

/// The modifiers in a state GTK gives. On X11, Alt can come as Meta, and Super as Hyper, or only as
/// X's own Mod4, which GTK passes on without naming it.
fn held_modifiers(state: gtk::gdk::ModifierType) -> Modifiers {
    use gtk::gdk::ModifierType;
    const X11_MOD4: u32 = 1 << 6;
    Modifiers {
        ctrl: state.contains(ModifierType::CONTROL_MASK),
        alt: state.intersects(ModifierType::ALT_MASK | ModifierType::META_MASK),
        shift: state.contains(ModifierType::SHIFT_MASK),
        super_key: state.intersects(ModifierType::SUPER_MASK | ModifierType::HYPER_MASK)
            || state.bits() & X11_MOD4 != 0,
    }
}

/// The first of the steps of drawing a gesture: the button held, as Settings names it.
fn hold_step(button: i32) -> String {
    match crate::ui::settings::DRAW_BUTTONS.iter().find(|(_, number)| *number == button) {
        Some((name, _)) => format!("Hold the {} button", name.to_lowercase()),
        None => format!("Hold button {button}"),
    }
}

/// The three moments of drawing a gesture, under the area it's drawn in, each done, next, or still
/// to come.
#[derive(Clone)]
struct Steps {
    row: gtk::Box,
    chips: Vec<(gtk::Box, gtk::Label)>,
}

impl Steps {
    fn new(button: i32) -> Self {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        row.set_halign(gtk::Align::Center);
        let mut chips = Vec::new();
        for (index, text) in [hold_step(button), "Draw the shape".to_string(), "Let go".to_string()].iter().enumerate() {
            let chip = gtk::Box::new(gtk::Orientation::Horizontal, 6);
            chip.add_css_class("step-chip");
            let mark = gtk::Label::new(Some(&(index + 1).to_string()));
            mark.add_css_class("step-mark");
            chip.append(&mark);
            let label = gtk::Label::new(Some(text));
            label.add_css_class("step-text");
            chip.append(&label);
            row.append(&chip);
            chips.push((chip, mark));
        }
        row.set_accessible_role(gtk::AccessibleRole::Group);
        Steps { row, chips }
    }

    /// All done once there's a drawing, or else the first next.
    fn show(&self, drawn: bool) {
        for (index, (chip, mark)) in self.chips.iter().enumerate() {
            for class in ["step-done", "step-now", "step-later"] {
                chip.remove_css_class(class);
            }
            let class = if drawn { "step-done" } else if index == 0 { "step-now" } else { "step-later" };
            chip.add_css_class(class);
            mark.set_text(&if drawn { "\u{2713}".to_string() } else { (index + 1).to_string() });
        }
    }
}

/// Dots on the area a gesture is drawn in, as on graph paper: light ones on a dark area, and dark
/// ones on a light one.
fn draw_dots(cr: &gtk::cairo::Context, width: f64, height: f64, dark: bool) {
    let gap = 22.0;
    if dark {
        cr.set_source_rgba(1.0, 1.0, 1.0, 0.1);
    } else {
        cr.set_source_rgba(0.0, 0.0, 0.0, 0.12);
    }
    let mut y = gap / 2.0;
    while y < height {
        let mut x = gap / 2.0;
        while x < width {
            cr.arc(x, y, 1.2, 0.0, std::f64::consts::TAU);
            let _ = cr.fill();
            x += gap;
        }
        y += gap;
    }
}

/// How to have a gesture need keys, by the names on the user's keyboard.
fn keys_hint() -> String {
    let names = gestos::keyboards::modifier_names();
    format!("To add keys, hold {}, {}, {} or {} while you draw", names.ctrl, names.alt, names.shift, names.super_key)
}

/// Whether there's a gesture drawn, rather than a click.
pub fn has_drawing(points: &[Point2D]) -> bool {
    points.len() >= 2
}

/// The modifier keys in a drawing's corner, as they're one gesture with its shape. A gesture
/// without keys shows none.
pub fn drawing_corner(keys: &ModifierKeys) -> gtk::Box {
    let corner = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    corner.set_halign(gtk::Align::Start);
    corner.set_valign(gtk::Align::Start);
    corner.set_margin_start(12);
    corner.set_margin_top(12);
    corner.set_can_target(false);
    corner.append(&keys.keys);
    corner
}

/// The gesture most like a drawing that could run instead of it: one with the same modifier keys,
/// in the same apps. One for some apps and one for all of them don't conflict, as the app's own
/// wins there. `own_id` is the gesture drawn again, which can't be confused with itself.
pub fn similar_gesture(
    state: &AppState,
    drawing: &Drawing,
    apps: &[String],
    own_id: Option<&str>,
) -> Option<String> {
    if !has_drawing(&drawing.points) {
        return None;
    }
    let same_apps = |other: &[String]| {
        other.is_empty() == apps.is_empty()
            && (apps.is_empty() || other.iter().any(|app| apps.contains(app)))
    };
    let templates: Vec<(String, Vec<Point2D>)> = state
        .config
        .gestures
        .iter()
        .filter(|g| !g.is_deleted && Some(g.id.as_str()) != own_id)
        .filter(|g| g.modifiers == drawing.modifiers && same_apps(&g.apps))
        .map(|g| (g.name.clone(), g.points.clone()))
        .collect();
    confused_with(&drawing.points, &templates)
}

/// What a gesture is drawn for.
pub struct DrawFor {
    /// The action's name, and the apps it's for.
    pub name: String,
    pub apps: Vec<String>,
    /// The gesture it has, if it has one: its ID, which a drawing isn't compared with, and its
    /// drawing, shown until there's another.
    pub gesture: Option<(String, Drawing)>,
}

/// Opens the layer to draw a gesture in, over `parent` and everything else on its screen.
/// `on_clear` deletes the gesture there is, for when nothing else offers to.
pub fn open_gesture_recorder(
    parent: &gtk::Window,
    state_rc: &Rc<RefCell<AppState>>,
    draw_for: DrawFor,
    on_set: Rc<dyn Fn(Drawing)>,
    on_clear: Option<Rc<dyn Fn()>>,
) {
    let DrawFor { name, apps, gesture } = draw_for;
    let (own_id, current) = gesture.unzip();
    // Not modal, as GNOME ties a modal window to its parent, and doesn't let it cover the screen.
    // Nothing under it can be clicked anyway.
    let dialog = gtk::Window::new();
    dialog.set_transient_for(Some(parent));
    dialog.set_destroy_with_parent(true);
    dialog.set_decorated(false);
    dialog.set_title(Some("Draw Gesture"));
    dialog.add_css_class("draw-layer");
    // Light or dark, as the rest of the app is. Dark, it's darker around the card, and its area is
    // the deep blue of macOS's.
    let dark = adw::StyleManager::default().is_dark();
    if dark {
        dialog.add_css_class("dark");
    }
    crate::ui::components::close_with_keys(&dialog);

    let cancel_btn = gtk::Button::with_mnemonic("_Cancel");
    let esc = gtk::Label::new(Some("esc"));
    esc.add_css_class("caption");
    esc.add_css_class("dim-label");
    {
        let dialog = dialog.clone();
        cancel_btn.connect_clicked(move |_| dialog.destroy());
    }
    let clear_btn = gtk::Button::with_mnemonic("C_lear Gesture");
    clear_btn.set_visible(current.is_some() && on_clear.is_some());
    if let Some(on_clear) = on_clear {
        let dialog = dialog.clone();
        clear_btn.connect_clicked(move |_| {
            dialog.destroy();
            on_clear();
        });
    }
    // Always there, and only pressed once there's a drawing to keep.
    let set_btn = gtk::Button::with_mnemonic("_Set");
    set_btn.add_css_class("suggested-action");
    set_btn.set_sensitive(false);
    // Cancel on the left, with the key that does it too, and the rest on the right.
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    buttons.set_margin_top(4);
    buttons.append(&cancel_btn);
    buttons.append(&esc);
    let gap = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    gap.set_hexpand(true);
    buttons.append(&gap);
    buttons.append(&clear_btn);
    buttons.append(&set_btn);
    for button in [&cancel_btn, &clear_btn, &set_btn] {
        button.add_css_class("pill");
    }

    let content = gtk::Box::new(gtk::Orientation::Vertical, 16);
    content.add_css_class("draw-card");
    content.set_halign(gtk::Align::Center);
    content.set_valign(gtk::Align::Center);
    content.set_size_request(CARD_WIDTH, -1);
    dialog.set_child(Some(&content));

    // The action's name, large, under what's asked, and the apps it's for, if it's for some.
    let header = gtk::Box::new(gtk::Orientation::Vertical, 4);
    let asked = gtk::Label::new(Some(if name.is_empty() { "Draw a gesture" } else { "Draw a gesture for" }));
    asked.add_css_class(if name.is_empty() { "title-1" } else { "dim-label" });
    header.append(&asked);
    if !name.is_empty() {
        let named = gtk::Label::new(Some(&name));
        named.add_css_class("title-1");
        named.set_wrap(true);
        named.set_max_width_chars(36);
        named.set_justify(gtk::Justification::Center);
        header.append(&named);
    }
    if !apps.is_empty() {
        let only = gtk::Label::new(Some(&format!("Only in {}", crate::ui::app_picker::apps_named(&apps))));
        only.add_css_class("caption");
        only.add_css_class("apps-chip");
        only.set_halign(gtk::Align::Center);
        header.append(&only);
    }
    content.append(&header);

    let canvas = gtk::DrawingArea::new();
    canvas.set_content_height(AREA_HEIGHT);
    canvas.set_hexpand(true);
    // The drawing shown: the one the gesture has, until there's another, which Set keeps.
    let current_keys = current.as_ref().map(|drawing| drawing.modifiers).unwrap_or_default();
    let chosen: Rc<RefCell<Option<Drawing>>> = Rc::new(RefCell::new(current));
    let points: Rc<RefCell<Vec<Point2D>>> = Rc::default();
    let is_recording = Rc::new(Cell::new(false));
    // Drawn with Gestos's own button, anywhere on screen, rather than in the drawing area.
    let drawn_on_screen = Rc::new(Cell::new(false));

    // Empty until a gesture is drawn, but for dots, as on graph paper. While it's drawn, the
    // drawing shows as it grows.
    let draw_button = state_rc
        .borrow()
        .config
        .button
        .unwrap_or(crate::ui::settings::DEFAULT_DRAW_BUTTON);
    {
        let points = Rc::clone(&points);
        let chosen = Rc::clone(&chosen);
        let is_recording = Rc::clone(&is_recording);
        canvas.set_draw_func(move |_, cr, width, height| {
            draw_dots(cr, f64::from(width), f64::from(height), dark);
            let points = points.borrow();
            if is_recording.get() {
                if has_drawing(&points) {
                    crate::ui::components::draw_gesture_path(cr, &points, width as f64, height as f64, None, true);
                }
                return;
            }
            if let Some(drawing) = chosen.borrow().as_ref() {
                crate::ui::components::draw_gesture_path(cr, &drawing.points, width as f64, height as f64, None, true);
            }
        });
    }
    // The three moments of drawing a gesture: the first is next until there's a drawing, and all
    // are done then.
    let steps = Steps::new(draw_button);
    steps.show(chosen.borrow().is_some());
    let caption = gtk::Label::new(None);
    caption.add_css_class("dim-label");
    caption.set_wrap(true);
    caption.set_justify(gtk::Justification::Center);
    let modifier_keys = ModifierKeys::new(current_keys);
    modifier_keys.light_up_held_keys(&dialog);

    // The one thing to say under the drawing: that it's close to another gesture's, which could run
    // instead of it, how to change it, or how to add keys.
    let show_caption: Rc<dyn Fn()> = {
        let state_rc = Rc::clone(state_rc);
        let chosen = Rc::clone(&chosen);
        let caption = caption.clone();
        let keys_hint = keys_hint();
        Rc::new(move || {
            let chosen = chosen.borrow();
            let Some(drawing) = chosen.as_ref() else {
                caption.set_text(&keys_hint);
                return;
            };
            match similar_gesture(&state_rc.borrow(), drawing, &apps, own_id.as_deref()) {
                Some(name) => caption.set_text(&format!("\u{26a0} Very similar to \u{201c}{name}\u{201d}")),
                None => caption.set_text("Draw again to replace it"),
            }
        })
    };
    show_caption();

    // The keys held as it's drawn are the ones it needs.
    let start_drawing = {
        let points = Rc::clone(&points);
        let is_recording = Rc::clone(&is_recording);
        let drawn_on_screen = Rc::clone(&drawn_on_screen);
        let keys = modifier_keys.clone();
        let canvas = canvas.clone();
        Rc::new(move |start: Vec<Point2D>, held: Modifiers, on_screen: bool| {
            is_recording.set(true);
            drawn_on_screen.set(on_screen);
            keys.set(held);
            *points.borrow_mut() = start;
            canvas.queue_draw();
        })
    };
    // A gesture drawn shows in place of the one before, for Set to keep. A click that drew nothing
    // isn't one, and the one before stays.
    let finish_drawing = {
        let points = Rc::clone(&points);
        let chosen = Rc::clone(&chosen);
        let is_recording = Rc::clone(&is_recording);
        let keys = modifier_keys.clone();
        let canvas = canvas.clone();
        let set_btn = set_btn.clone();
        let clear_btn = clear_btn.clone();
        let steps = steps.clone();
        let dialog = dialog.downgrade();
        Rc::new(move || {
            is_recording.set(false);
            let drawn = std::mem::take(&mut *points.borrow_mut());
            if has_drawing(&drawn) {
                *chosen.borrow_mut() = Some(Drawing { points: drawn, modifiers: keys.get() });
                clear_btn.set_visible(false);
                set_btn.set_sensitive(true);
                steps.show(true);
                if let Some(dialog) = dialog.upgrade() {
                    dialog.set_default_widget(Some(&set_btn));
                }
                set_btn.grab_focus();
                show_caption();
            } else {
                keys.set(chosen.borrow().as_ref().map(|d| d.modifiers).unwrap_or_default());
            }
            canvas.queue_draw();
        })
    };
    {
        let chosen = Rc::clone(&chosen);
        let dialog = dialog.clone();
        set_btn.connect_clicked(move |_| {
            let Some(drawing) = chosen.borrow_mut().take() else { return };
            dialog.destroy();
            on_set(drawing);
        });
    }

    let listening = listen(&dialog, draw_button, &points, &is_recording, &drawn_on_screen, {
        let canvas = canvas.clone();
        Rc::new(move || canvas.queue_draw())
    }, start_drawing.clone() as Rc<dyn Fn(Vec<Point2D>, Modifiers, bool)>, finish_drawing.clone() as Rc<dyn Fn()>);
    // Kept until the window goes from the screen, rather than until it's destroyed: GTK only
    // destroys a window once nothing holds it, and the window's own handlers do.
    let listening = RefCell::new(Some(listening));
    dialog.connect_unrealize(move |_| drop(listening.take()));

    // The area, with the keys held in its corner.
    modifier_keys.keys.set_halign(gtk::Align::End);
    modifier_keys.keys.set_valign(gtk::Align::Start);
    modifier_keys.keys.set_margin_top(12);
    modifier_keys.keys.set_margin_end(12);
    let area = gtk::Overlay::new();
    area.add_css_class("draw-area");
    area.set_overflow(gtk::Overflow::Hidden);
    area.set_child(Some(&canvas));
    area.add_overlay(&modifier_keys.keys);
    content.append(&area);
    content.append(&steps.row);
    content.append(&caption);
    content.append(&buttons);

    if gestos::config::get_environment_suffix() == Some("gnome") {
        // GNOME shows black behind a fullscreen window, however see-through, so there it's
        // maximized, which only leaves the top bar as it is.
        dialog.maximize();
    } else {
        // On the screen of the window it's opened from.
        match parent.surface().and_then(|surface| surface.display().monitor_at_surface(&surface)) {
            Some(monitor) => dialog.fullscreen_on_monitor(&monitor),
            None => dialog.fullscreen(),
        }
    }
    dialog.present();
    cancel_btn.grab_focus();
}

/// Takes the drawings made while `window` is open: with the button gestures are drawn with, in the
/// window, or, while Gestos runs, anywhere on screen, as the daemon follows them. The window holds
/// the editor lock while it's open, so that the daemon doesn't run what's drawn. Each drawing
/// starts with `start_drawing`, grows in `points`, which `redraw` shows, and ends with
/// `finish_drawing`.
#[allow(clippy::too_many_arguments)]
pub fn listen(
    window: &gtk::Window,
    draw_button: i32,
    points: &Rc<RefCell<Vec<Point2D>>>,
    is_recording: &Rc<Cell<bool>>,
    drawn_on_screen: &Rc<Cell<bool>>,
    redraw: Rc<dyn Fn()>,
    start_drawing: Rc<dyn Fn(Vec<Point2D>, Modifiers, bool)>,
    finish_drawing: Rc<dyn Fn()>,
) -> Listening {
    // Only the button gestures are drawn with draws here, for when gestures are off and the
    // daemon doesn't record it from the screen.
    let drag = gtk::GestureDrag::new();
    drag.set_button(draw_button as u32);
    {
        let start_drawing = Rc::clone(&start_drawing);
        drag.connect_drag_begin(move |gesture, x, y| {
            start_drawing(vec![Point2D { x, y }], held_modifiers(gesture.current_event_state()), false);
        });
    }
    {
        let points = Rc::clone(&points);
        let is_recording = Rc::clone(&is_recording);
        let redraw = Rc::clone(&redraw);
        drag.connect_drag_update(move |gesture, offset_x, offset_y| {
            let Some((start_x, start_y)) = gesture.start_point() else { return };
            if !is_recording.get() {
                return;
            }
            let (x, y) = (start_x + offset_x, start_y + offset_y);
            let mut points = points.borrow_mut();
            // Filter jitter
            let far_enough = points.last().map_or(true, |last| {
                let (dx, dy) = (x - last.x, y - last.y);
                dx * dx + dy * dy >= 9.0
            });
            if far_enough {
                points.push(Point2D { x, y });
                redraw();
            }
        });
    }
    {
        let is_recording = Rc::clone(&is_recording);
        let finish_drawing = Rc::clone(&finish_drawing);
        drag.connect_drag_end(move |_, _, _| {
            if is_recording.get() {
                finish_drawing();
            }
        });
    }
    // Anywhere on the screen, as gestures are drawn.
    window.add_controller(drag.clone());

    // While Gestos runs, the button it draws with doesn't reach any window: the gesture is drawn
    // on screen, and its path comes from the daemon as it's drawn. This window holds the editor
    // lock while it's open, so that the daemon doesn't run what's drawn. Only one window records
    // at a time.
    let editor_lock = gestos::ipc::EditorLock::acquire().ok();
    let recording_from_screen = editor_lock.is_some();
    let bus = gtk::gio::bus_get_sync(gtk::gio::BusType::Session, gtk::gio::Cancellable::NONE).ok();
    let mut subscriptions = Vec::new();
    if let (Some(bus), true) = (&bus, recording_from_screen) {
        let subscribe = |signal: &str, handler: Box<dyn Fn(&glib::Variant)>| {
            bus.signal_subscribe(
                None,
                Some("io.github.deters.Gestos.Daemon"),
                Some(signal),
                Some("/io/github/deters/Gestos/Daemon"),
                None,
                gtk::gio::DBusSignalFlags::NONE,
                move |_, _, _, _, _, parameters| handler(parameters),
            )
        };
        // The path so far, which only takes the place of the one drawn once it moves, as a
        // click with the button starts one too.
        let new_path: Rc<RefCell<Vec<Point2D>>> = Rc::default();
        let held_at_start = Rc::new(Cell::new(Modifiers::default()));
        {
            let path = Rc::clone(&new_path);
            let held = Rc::clone(&held_at_start);
            let display = WidgetExt::display(window);
            subscriptions.push(subscribe("GestureStarted", Box::new(move |parameters| {
                let Some((x, y)) = parameters.get::<(f64, f64)>() else { return };
                *path.borrow_mut() = vec![Point2D { x, y }];
                // On X11, GTK only follows the keys for the window with focus, which this one may
                // not be, so the X server is asked.
                let on_x11 = gestos::active_app::is_x11_session()
                    .then(Modifiers::held_on_x11)
                    .flatten();
                held.set(on_x11.unwrap_or_else(|| {
                    display
                        .default_seat()
                        .and_then(|seat| seat.keyboard())
                        .map(|keyboard| held_modifiers(keyboard.modifier_state()))
                        .unwrap_or_default()
                }));
            })));
        }
        {
            let path = Rc::clone(&new_path);
            let held = Rc::clone(&held_at_start);
            let points = Rc::clone(&points);
            let is_recording = Rc::clone(&is_recording);
            let start_drawing = Rc::clone(&start_drawing);
            let redraw = Rc::clone(&redraw);
            subscriptions.push(subscribe("GestureUpdated", Box::new(move |parameters| {
                let Some((x, y)) = parameters.get::<(f64, f64)>() else { return };
                let mut path = path.borrow_mut();
                if path.is_empty() {
                    return;
                }
                path.push(Point2D { x, y });
                if !is_recording.get() {
                    start_drawing(Vec::new(), held.get(), true);
                }
                *points.borrow_mut() = path.clone();
                redraw();
            })));
        }
        {
            let path = Rc::clone(&new_path);
            let is_recording = Rc::clone(&is_recording);
            let drawn_on_screen = Rc::clone(&drawn_on_screen);
            let finish_drawing = Rc::clone(&finish_drawing);
            subscriptions.push(subscribe("GestureEnded", Box::new(move |_| {
                path.borrow_mut().clear();
                if is_recording.get() && drawn_on_screen.get() {
                    finish_drawing();
                }
            })));
        }
    }
    Listening { window: window.downgrade(), drag, bus, subscriptions, lock: editor_lock }
}

/// Drawings taken while it's kept: dropping it stops that, and lets the daemon run gestures again.
pub struct Listening {
    window: gtk::glib::WeakRef<gtk::Window>,
    drag: gtk::GestureDrag,
    bus: Option<gtk::gio::DBusConnection>,
    subscriptions: Vec<gtk::gio::SignalSubscriptionId>,
    lock: Option<gestos::ipc::EditorLock>,
}

impl Drop for Listening {
    // The lock is let go a moment later, as the daemon asks for it once a gesture ends, which
    // would run the one just drawn.
    fn drop(&mut self) {
        if let Some(window) = self.window.upgrade() {
            window.remove_controller(&self.drag);
        }
        if let Some(bus) = &self.bus {
            for id in std::mem::take(&mut self.subscriptions) {
                bus.signal_unsubscribe(id);
            }
        }
        let lock = self.lock.take();
        glib::timeout_add_local_once(std::time::Duration::from_millis(500), move || drop(lock));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_step_names_the_button_gestures_are_drawn_with() {
        assert_eq!(hold_step(3), "Hold the right button");
        assert_eq!(hold_step(8), "Hold the back button");
        assert_eq!(hold_step(12), "Hold button 12");
    }

    #[test]
    fn alt_and_super_are_found_however_x11_reports_them() {
        use gtk::gdk::ModifierType;
        let all = Modifiers { ctrl: true, alt: true, shift: true, super_key: true };
        let named = ModifierType::CONTROL_MASK | ModifierType::ALT_MASK | ModifierType::SHIFT_MASK
            | ModifierType::SUPER_MASK;
        assert_eq!(held_modifiers(named), all);
        let as_meta_and_hyper = ModifierType::CONTROL_MASK | ModifierType::META_MASK
            | ModifierType::SHIFT_MASK | ModifierType::HYPER_MASK;
        assert_eq!(held_modifiers(as_meta_and_hyper), all);
        // Super as X11's Mod4, with Num Lock on, as GTK passed it on in a test.
        let mod4 = ModifierType::from_bits_retain(80);
        assert_eq!(held_modifiers(mod4), Modifiers { super_key: true, ..Default::default() });
    }
}
