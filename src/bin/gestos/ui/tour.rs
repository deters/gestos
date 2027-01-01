//! The tour of the main window, as the onboarding designs' "Holofote" has it, and as on macOS
//! (`macos/Sources/Tour.swift`): the window dims, and one place in its sidebar at a time stays lit,
//! with a note beside it: "Your Gestures", the actions' categories, then Settings. Each step opens
//! its page too: the actions' is the category of the last gesture made, or the first one with a
//! gesture. It ends back on "Your Gestures". It follows the welcome's "Done", and Settings opens it
//! again.

use crate::state::AppState;
use crate::ui::main_window::{open_category, open_setup_page, SetupPage};
use gtk::prelude::*;
use gtk4 as gtk;
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Spot {
    Gestures,
    Actions,
    Settings,
}

const SPOTS: [Spot; 3] = [Spot::Gestures, Spot::Actions, Spot::Settings];

impl Spot {
    fn title(self) -> &'static str {
        match self {
            Spot::Gestures => "Your Gestures",
            Spot::Actions => "Actions",
            Spot::Settings => "Settings",
        }
    }

    fn text(self) -> &'static str {
        match self {
            Spot::Gestures => "Every gesture you made is here, with its shape and what it does. Click one to change it.",
            Spot::Actions => "Everything Gestos can do, by category. Pick an action and draw a shape for it.",
            Spot::Settings => "The button that draws, the touchpad, and this tour again.",
        }
    }
}

const NOTE_WIDTH: i32 = 330;

struct Tour {
    state: Weak<RefCell<AppState>>,
    shade: gtk::DrawingArea,
    note: gtk::Box,
    count: gtk::Label,
    title: gtk::Label,
    text: gtk::Label,
    next: gtk::Button,
    step: Cell<usize>,
}

thread_local! {
    static TOUR: RefCell<Option<Rc<Tour>>> = const { RefCell::new(None) };
}

/// Starts it over the main window, once its rows are in place.
pub fn start(state_rc: &Rc<RefCell<AppState>>) {
    end_now();
    let host = state_rc.borrow().tour_host.clone();
    let shade = gtk::DrawingArea::new();
    shade.set_hexpand(true);
    shade.set_vexpand(true);
    // Clicks don't reach the window while the tour shows.
    shade.add_controller(gtk::GestureClick::new());

    let note = gtk::Box::new(gtk::Orientation::Vertical, 6);
    note.add_css_class("tour-note");
    note.set_halign(gtk::Align::Start);
    note.set_valign(gtk::Align::Start);
    note.set_size_request(NOTE_WIDTH, -1);
    let count = gtk::Label::new(None);
    count.add_css_class("caption-heading");
    count.add_css_class("dim-label");
    count.set_xalign(0.0);
    let title = gtk::Label::new(None);
    title.add_css_class("heading");
    title.set_xalign(0.0);
    let text = gtk::Label::new(None);
    text.add_css_class("dim-label");
    text.set_wrap(true);
    text.set_xalign(0.0);
    text.set_max_width_chars(40);
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    buttons.set_margin_top(6);
    let skip = gtk::Button::with_mnemonic("_Skip Tour");
    skip.add_css_class("flat");
    let gap = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    gap.set_hexpand(true);
    let next = gtk::Button::new();
    next.add_css_class("suggested-action");
    buttons.append(&skip);
    buttons.append(&gap);
    buttons.append(&next);
    for child in [count.upcast_ref::<gtk::Widget>(), title.upcast_ref(), text.upcast_ref(), buttons.upcast_ref()] {
        note.append(child);
    }
    note.set_accessible_role(gtk::AccessibleRole::Dialog);

    host.add_overlay(&shade);
    host.add_overlay(&note);
    let tour = Rc::new(Tour {
        state: Rc::downgrade(state_rc),
        shade: shade.clone(),
        note,
        count,
        title,
        text,
        next: next.clone(),
        step: Cell::new(0),
    });
    {
        let weak = Rc::downgrade(&tour);
        shade.set_draw_func(move |_, cr, width, height| {
            if let Some(tour) = weak.upgrade() {
                tour.draw(cr, f64::from(width), f64::from(height));
            }
        });
        let weak = Rc::downgrade(&tour);
        shade.connect_resize(move |_, _, _| {
            if let Some(tour) = weak.upgrade() {
                tour.follow();
            }
        });
    }
    skip.connect_clicked(|_| end());
    {
        let weak = Rc::downgrade(&tour);
        next.connect_clicked(move |_| {
            if let Some(tour) = weak.upgrade() {
                tour.next();
            }
        });
    }
    // Escape skips it.
    let keys = gtk::EventControllerKey::new();
    keys.connect_key_pressed(|_, key, _, _| {
        if key == gtk::gdk::Key::Escape {
            end();
            return gtk::glib::Propagation::Stop;
        }
        gtk::glib::Propagation::Proceed
    });
    tour.note.add_controller(keys);
    TOUR.with_borrow_mut(|kept| *kept = Some(Rc::clone(&tour)));
    tour.show(0);
}

/// Ends it, back on "Your Gestures".
fn end() {
    let Some(tour) = TOUR.with_borrow(Clone::clone) else { return };
    end_now();
    if let Some(state) = tour.state.upgrade() {
        open_category(&state, None);
    }
}

fn end_now() {
    let Some(tour) = TOUR.with_borrow_mut(Option::take) else { return };
    for widget in [tour.shade.upcast_ref::<gtk::Widget>(), tour.note.upcast_ref()] {
        if let Some(host) = widget.parent().and_downcast::<gtk::Overlay>() {
            host.remove_overlay(widget);
        }
    }
}

impl Tour {
    fn next(self: &Rc<Self>) {
        let step = self.step.get() + 1;
        if step < SPOTS.len() {
            self.show(step);
        } else {
            end();
        }
    }

    /// Lights a place, and opens its page.
    fn show(self: &Rc<Self>, step: usize) {
        self.step.set(step);
        let spot = SPOTS[step];
        self.count.set_text(&format!("{} of {}", step + 1, SPOTS.len()));
        self.title.set_text(spot.title());
        self.text.set_text(spot.text());
        let last = step + 1 == SPOTS.len();
        self.next.set_label(if last { "_Done" } else { "_Next" });
        self.next.set_use_underline(true);
        if let Some(state) = self.state.upgrade() {
            match spot {
                Spot::Gestures => open_category(&state, None),
                Spot::Actions => {
                    let category = actions_shown(&state.borrow());
                    open_category(&state, category);
                }
                Spot::Settings => open_setup_page(&state, SetupPage::Settings),
            }
            // In sight, as the sidebar may be scrolled away from it.
            if let Some(row) = rows(&state.borrow(), spot).last() {
                crate::ui::main_window::scroll_to(row);
            }
        }
        self.next.grab_focus();
        self.follow();
    }

    /// Where the place shown is, over the window.
    fn hole(&self) -> Option<(f64, f64, f64, f64)> {
        let state = self.state.upgrade()?;
        let spot = SPOTS[self.step.get()];
        let area = &self.shade;
        {
            let state = state.borrow();
            let sidebar = state.sidebar.parent().and_then(|viewport| viewport.parent()).unwrap_or_else(|| state.sidebar.clone().upcast());
            let seen = sidebar.compute_bounds(area);
            rows(&state, spot)
                .iter()
                .filter_map(|row| row.compute_bounds(area))
                .filter_map(|bounds| match &seen {
                    Some(seen) => bounds.intersection(seen),
                    None => Some(bounds),
                })
                .reduce(|a, b| a.union(&b))
                .map(|r| (f64::from(r.x()) - 6.0, f64::from(r.y()) - 4.0, f64::from(r.width()) + 12.0, f64::from(r.height()) + 8.0))
        }
    }

    /// The window dimmed but the place shown, which is outlined.
    fn draw(&self, cr: &gtk::cairo::Context, width: f64, height: f64) {
        let hole = self.hole();
        cr.set_fill_rule(gtk::cairo::FillRule::EvenOdd);
        cr.rectangle(0.0, 0.0, width, height);
        if let Some((x, y, w, h)) = hole {
            rounded(cr, x, y, w, h, 10.0);
        }
        cr.set_source_rgba(0.0, 0.0, 0.0, 0.55);
        let _ = cr.fill();
        if let Some((x, y, w, h)) = hole {
            rounded(cr, x, y, w, h, 10.0);
            cr.set_source_rgba(0.21, 0.52, 0.89, 1.0);
            cr.set_line_width(2.0);
            let _ = cr.stroke();
        }
    }

    /// The note beside the place, at its top, kept inside the window; or in the middle, without
    /// one. Moved once the window is laid out, rather than while it's drawn.
    fn place(&self) {
        let hole = self.hole();
        let (width, height) = (f64::from(self.shade.width()), f64::from(self.shade.height()));
        let note_height = f64::from(self.note.height().max(170));
        let (x, y) = match hole {
            Some((x, y, w, _)) => (
                (x + w + 18.0).min((width - f64::from(NOTE_WIDTH) - 12.0).max(12.0)),
                (y - 6.0).max(12.0).min((height - note_height - 12.0).max(12.0)),
            ),
            None => (((width - f64::from(NOTE_WIDTH)) / 2.0).max(0.0), ((height - note_height) / 2.0).max(0.0)),
        };
        let (x, y) = (x.round() as i32, y.round() as i32);
        if self.note.margin_start() != x || self.note.margin_top() != y {
            self.note.set_margin_start(x);
            self.note.set_margin_top(y);
        }
        self.shade.queue_draw();
    }

    /// Places the note and lights the place once the window has been laid out again.
    fn follow(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(60), move || {
            if let Some(tour) = weak.upgrade() {
                tour.place();
            }
        });
    }
}

/// The category the tour opens for the actions: the one of the last gesture made, or else the first
/// with a gesture, or else the first.
fn actions_shown(state: &AppState) -> Option<crate::suggestions::Category> {
    let categories = crate::suggestions::sidebar_categories(&state.action_options, &state.config.gestures);
    let made = state.newly_added_gestures.last().and_then(|name| {
        let gesture = state.config.gestures.iter().find(|gesture| &gesture.name == name)?;
        crate::suggestions::action_category(gesture, &state.action_options)
    });
    made.or_else(|| categories.iter().find(|(_, count)| *count > 0).map(|(category, _)| *category))
        .or_else(|| categories.first().map(|(category, _)| *category))
}

/// The sidebar's rows that make up a place.
fn rows(state: &AppState, spot: Spot) -> Vec<gtk::ListBoxRow> {
    let mut all = Vec::new();
    let mut index = 0;
    while let Some(row) = state.sidebar.row_at_index(index) {
        all.push(row);
        index += 1;
    }
    let setups = 3;
    match spot {
        Spot::Gestures => all.into_iter().take(1).collect(),
        Spot::Actions if all.len() > setups + 1 => all[1..all.len() - setups].to_vec(),
        Spot::Actions => Vec::new(),
        Spot::Settings => all.last().cloned().into_iter().collect(),
    }
}

fn rounded(cr: &gtk::cairo::Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -std::f64::consts::FRAC_PI_2, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, std::f64::consts::FRAC_PI_2);
    cr.arc(x + r, y + h - r, r, std::f64::consts::FRAC_PI_2, std::f64::consts::PI);
    cr.arc(x + r, y + r, r, std::f64::consts::PI, 3.0 * std::f64::consts::FRAC_PI_2);
    cr.close_path();
}
