//! An action wheel as its details show it, Gestos's own or one of the user's: the wheel as it
//! opens, drawn large, with a button in each of its eight slots that chooses what the slot does in a
//! popover beside it. The rest of its details, its name and its gesture, are in `action_details`.

use crate::state::{AppState, EditorActionOption};
use crate::suggestions::{category_of, Category};
use gestos::action_wheels::{slot_label, slot_offset, wheel_title, Wheel, DIRECTION_NAMES};
use gestos::config::ActionType;
use gestos::key_steps::KeyStep;
use adw::prelude::*;
use gtk::{gdk, glib};
use gtk4 as gtk;
use std::cell::RefCell;
use std::rc::Rc;

/// The wheel drawn in its details, about as large as the one that opens.
const ACROSS: f64 = 180.0;
const DOWN: f64 = 112.0;
const SLOT_WIDTH: i32 = 116;
const SLOT_HEIGHT: i32 = 52;
const CENTER_RADIUS: f64 = 42.0;
/// How large the popover that chooses a slot's action is.
const CHOOSER_WIDTH: i32 = 360;
const CHOOSER_HEIGHT: i32 = 460;
const WHEEL_WIDTH: i32 = (2.0 * ACROSS) as i32 + SLOT_WIDTH + 12;
const WHEEL_HEIGHT: i32 = (2.0 * DOWN) as i32 + SLOT_HEIGHT + 12;

const CSS: &str = "\
.wheel-editor-slot { padding: 4px 6px; border-radius: 14px; }\n\
.wheel-editor-slot.empty { background: none; border: 2px dashed alpha(currentColor, 0.25); color: alpha(currentColor, 0.55); }\n\
.wheel-editor-slot.picked { box-shadow: inset 0 0 0 2px @accent_bg_color; background: alpha(@accent_bg_color, 0.12); }\n\
.wheel-changed-dot { background-color: #f6d32d; border-radius: 5px; min-width: 10px; min-height: 10px; margin: 2px; }\n\
.wheel-center-name { font-weight: bold; }\n";

thread_local! {
    /// The page's look, added once to the display.
    static STYLED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn add_style() {
    if STYLED.with(|styled| styled.replace(true)) {
        return;
    }
    let provider = gtk::CssProvider::new();
    provider.load_from_data(CSS);
    if let Some(display) = gdk::Display::default() {
        gtk::style_context_add_provider_for_display(&display, &provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
    }
}

/// The action that opens a wheel, for gestures and for slots of other wheels.
fn wheel_option(wheel: &Wheel) -> EditorActionOption {
    EditorActionOption {
        category: 7,
        action_type: ActionType::OpenActionWheel(wheel.id.clone()),
        name: wheel_title(&wheel.name),
        tooltip: "Open this action wheel around the pointer".to_string(),
    }
}

/// The actions that open each wheel.
pub fn wheel_options(config: &gestos::config::Configuration) -> Vec<EditorActionOption> {
    config.action_wheels.wheels().iter().map(wheel_option).collect()
}

/// Replaces the actions that open wheels with the wheels there are now, after one is made, renamed
/// or removed.
pub fn refresh_wheel_options(state_rc: &Rc<RefCell<AppState>>) {
    let mut state = state_rc.borrow_mut();
    let options = wheel_options(&state.config);
    state.action_options.retain(|option| !matches!(option.action_type, ActionType::OpenActionWheel(_)));
    state.action_options.extend(options);
}

/// What a slot's action is called on the page: as the list of actions names it, or as the wheel
/// does.
fn action_name(state: &AppState, action: &ActionType) -> String {
    state
        .action_options
        .iter()
        .find(|option| &option.action_type == action)
        .map(|option| option.name.clone())
        .unwrap_or_else(|| slot_label(action))
}

/// Saves the wheels as they are now, and has the daemon use them. If they can't be saved, they're
/// put back as they were, and that's said.
fn save(state_rc: &Rc<RefCell<AppState>>, before: gestos::action_wheels::WheelSettings) -> bool {
    let mut state = state_rc.borrow_mut();
    let parent = parent(&state);
    if let Err(e) = state.config.save_to_file() {
        state.config.action_wheels = before;
        drop(state);
        crate::ui::components::show_error_dialog(&parent, &format!("Couldn't save the change: {e}"));
        return false;
    }
    let conn = state.dbus_conn.clone();
    drop(state);
    crate::daemon::reload_daemon(conn.as_ref(), Some(&parent));
    true
}

/// What the windows opened from a wheel's details are over: the window in front, which is its
/// details, or else the main one.
fn parent(state: &AppState) -> gtk::Window {
    gtk::Window::list_toplevels()
        .into_iter()
        .filter_map(|window| window.downcast::<gtk::Window>().ok())
        .find(|window| window.is_active())
        .unwrap_or_else(|| crate::ui::main_window::dialog_parent(state))
}

/// Changes the wheels, saves them, and shows the change in the lists. What shows the wheel shows
/// it again itself.
pub fn change(state_rc: &Rc<RefCell<AppState>>, edit: impl FnOnce(&mut gestos::action_wheels::WheelSettings)) -> bool {
    let before = {
        let mut state = state_rc.borrow_mut();
        let before = state.config.action_wheels.clone();
        edit(&mut state.config.action_wheels);
        before
    };
    let saved = save(state_rc, before);
    if saved {
        refresh_wheel_options(state_rc);
        crate::ui::main_window::refresh_gesture_list(state_rc, None);
    }
    saved
}

/// Makes a wheel, and opens its details, to choose its actions and draw its gesture.
pub fn new_wheel(state_rc: &Rc<RefCell<AppState>>) {
    let mut id = String::new();
    let made = change(state_rc, |wheels| {
        let name = wheels.new_wheel_name();
        id = wheels.add_own(&name);
    });
    if made {
        crate::ui::action_details::open_new_wheel(state_rc, &id);
    }
}

/// The wheel as it opens: its eight slots around its name, each a button that chooses its action
/// in a popover. `on_change` runs once a slot has changed, to show the wheel again.
pub fn wheel_view(state_rc: &Rc<RefCell<AppState>>, wheel: &Wheel, on_change: Rc<dyn Fn()>) -> gtk::Widget {
    add_style();
    let fixed = gtk::Fixed::new();
    fixed.set_size_request(WHEEL_WIDTH, WHEEL_HEIGHT);
    let (cx, cy) = (WHEEL_WIDTH as f64 / 2.0, WHEEL_HEIGHT as f64 / 2.0);

    let ring = gtk::DrawingArea::new();
    ring.set_content_width(WHEEL_WIDTH);
    ring.set_content_height(WHEEL_HEIGHT);
    ring.set_draw_func(move |area, cr, _, _| {
        #[allow(deprecated)]
        let color = area.style_context().color();
        cr.save().ok();
        cr.translate(cx, cy);
        cr.scale((ACROSS + 30.0) / (DOWN + 30.0), 1.0);
        cr.set_source_rgba(color.red() as f64, color.green() as f64, color.blue() as f64, 0.06);
        cr.arc(0.0, 0.0, DOWN + 30.0, 0.0, 2.0 * std::f64::consts::PI);
        let _ = cr.fill();
        cr.restore().ok();
        cr.set_source_rgba(color.red() as f64, color.green() as f64, color.blue() as f64, 0.1);
        cr.arc(cx, cy, CENTER_RADIUS, 0.0, 2.0 * std::f64::consts::PI);
        let _ = cr.fill();
    });
    fixed.put(&ring, 0.0, 0.0);

    let name = gtk::Label::new(Some(&wheel.name));
    name.add_css_class("wheel-center-name");
    name.set_ellipsize(gtk::pango::EllipsizeMode::End);
    name.set_justify(gtk::Justification::Center);
    let name_width = (2.0 * CENTER_RADIUS) as i32 - 8;
    name.set_size_request(name_width, -1);
    let (_, name_height, _, _) = name.measure(gtk::Orientation::Vertical, name_width);
    fixed.put(&name, cx - name_width as f64 / 2.0, cy - name_height as f64 / 2.0);

    let state = state_rc.borrow();
    let original = wheel
        .built_in
        .then(|| gestos::action_wheels::built_in_wheels().into_iter().find(|built_in| built_in.id == wheel.id))
        .flatten();
    for slot in 0..8 {
        let changed = wheel.built_in && state.config.action_wheels.is_changed(&wheel.id, slot);
        let original_action = original.as_ref().and_then(|original| original.slots[slot].clone());
        let button = slot_button(&state, wheel.slots[slot].as_ref(), slot, changed, original_action.as_ref());
        let wheel_id = wheel.id.clone();
        let state_weak = Rc::downgrade(state_rc);
        let on_change = Rc::clone(&on_change);
        button.connect_clicked(move |button| {
            if let Some(state_rc) = state_weak.upgrade() {
                choose_action(&state_rc, button, &wheel_id, slot, Rc::clone(&on_change));
            }
        });
        let holder = gtk::Overlay::new();
        holder.set_child(Some(&button));
        if changed {
            let dot = gtk::Box::new(gtk::Orientation::Horizontal, 0);
            dot.add_css_class("wheel-changed-dot");
            dot.set_halign(gtk::Align::End);
            dot.set_valign(gtk::Align::Start);
            dot.set_can_target(false);
            holder.add_overlay(&dot);
        }
        let (dx, dy) = slot_offset(slot, 1.0);
        fixed.put(
            &holder,
            cx + dx * ACROSS - SLOT_WIDTH as f64 / 2.0,
            cy + dy * DOWN - SLOT_HEIGHT as f64 / 2.0,
        );
    }

    let centered = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    centered.set_halign(gtk::Align::Center);
    centered.append(&fixed);
    centered.upcast()
}

fn slot_button(
    state: &AppState,
    action: Option<&ActionType>,
    slot: usize,
    changed: bool,
    original: Option<&ActionType>,
) -> gtk::Button {
    let content = gtk::Box::new(gtk::Orientation::Vertical, 2);
    content.set_valign(gtk::Align::Center);
    let label = gtk::Label::new(None);
    label.set_ellipsize(gtk::pango::EllipsizeMode::End);
    label.set_max_width_chars(14);
    let button = gtk::Button::new();
    button.add_css_class("wheel-editor-slot");
    button.set_size_request(SLOT_WIDTH, SLOT_HEIGHT);
    let direction = DIRECTION_NAMES[slot];
    let mut tooltip = match action {
        Some(action) => {
            let icon = gtk::Image::from_icon_name(&action.get_icon_name());
            content.append(&icon);
            let text = slot_label(action);
            label.set_text(&if matches!(action, ActionType::OpenActionWheel(_)) { format!("{text} ›") } else { text });
            format!("{direction}: {}", action_name(state, action))
        }
        None => {
            button.add_css_class("empty");
            label.set_text("Empty");
            format!("{direction}: empty")
        }
    };
    if changed {
        let had = original.map_or_else(|| "nothing".to_string(), |original| action_name(state, original));
        tooltip.push_str(&format!("\nChanged. Gestos has {had} here."));
    }
    content.append(&label);
    button.set_child(Some(&content));
    button.set_tooltip_text(Some(&tooltip));
    button.update_property(&[gtk::accessible::Property::Label(&tooltip)]);
    button
}

/// Asks whether to delete one of the user's wheels, and runs `removed` once it's deleted.
pub fn confirm_removal(state_rc: &Rc<RefCell<AppState>>, parent: &gtk::Window, id: &str, name: &str, removed: Rc<dyn Fn()>) {
    let dialog = adw::MessageDialog::new(
        Some(parent),
        Some(&format!("Delete the wheel \"{name}\"?")),
        Some("Gestures that open it no longer do anything. Slots of other wheels that open it become empty."),
    );
    dialog.add_response("cancel", "_Cancel");
    dialog.add_response("delete", "_Delete");
    dialog.set_response_appearance("delete", adw::ResponseAppearance::Destructive);
    dialog.set_close_response("cancel");
    let (state_weak, id) = (Rc::downgrade(state_rc), id.to_string());
    dialog.connect_response(None, move |_, response| {
        if response != "delete" {
            return;
        }
        if let Some(state_rc) = state_weak.upgrade() {
            if change(&state_rc, |wheels| wheels.remove_own(&id)) {
                removed();
            }
        }
    });
    dialog.present();
}

/// Whether an action can go in a slot as it's listed: those that need keys, a command or a
/// button chosen first can't, nor can ignoring a gesture.
fn fits_in_slot(option: &EditorActionOption) -> bool {
    !crate::actions::action_needs_parameter(option)
        && !crate::actions::is_other_folder(option)
        && option.action_type != ActionType::Abort
}

/// The categories a wheel's actions are in, which the list of actions starts with. None for a
/// wheel with no actions yet, which starts with all.
fn wheel_categories(state: &AppState, wheel_id: &str) -> Option<Vec<Category>> {
    let wheels = state.config.action_wheels.wheels();
    let wheel = wheels.iter().find(|wheel| wheel.id == wheel_id)?;
    // Gestos's own wheel is about what Gestos put in it, whatever the user changed.
    let built_in = gestos::action_wheels::built_in_wheels().into_iter().find(|built_in| built_in.id == wheel_id);
    let slots = built_in.as_ref().map_or(&wheel.slots, |built_in| &built_in.slots);
    let mut categories: Vec<Category> = slots
        .iter()
        .flatten()
        .filter(|action| !matches!(action, ActionType::OpenActionWheel(_)))
        .map(|action| {
            let option = EditorActionOption {
                category: 0,
                action_type: action.clone(),
                name: String::new(),
                tooltip: String::new(),
            };
            category_of(&option)
        })
        .collect();
    if categories.is_empty() {
        return None;
    }
    // The category most of its actions are in first.
    let count = |category: &Category| categories.iter().filter(|c| *c == category).count();
    let mut ranked = categories.clone();
    ranked.sort_by_key(|category| (std::cmp::Reverse(count(category)), *category));
    ranked.dedup();
    categories = ranked;
    // Opening apps goes with the launchers, as both start an app.
    if let Some(place) = categories.iter().position(|c| *c == Category::Launchers) {
        if !categories.contains(&Category::Apps) {
            categories.insert(place + 1, Category::Apps);
        }
    }
    categories.push(Category::Wheels);
    Some(categories)
}

/// Where a category's actions go in the list: the wheel's own categories first, the most used
/// first, then the others, and opening other wheels last.
fn rank(category: Category, wheel_categories: Option<&[Category]>) -> (usize, Category) {
    if category == Category::Wheels {
        return (usize::MAX, category);
    }
    let place = wheel_categories
        .and_then(|wanted| wanted.iter().position(|c| *c == category))
        .unwrap_or(usize::MAX - 1);
    (place, category)
}

/// A row for an action in the list, with its icon and name.
fn option_row(option: &EditorActionOption) -> gtk::ListBoxRow {
    let row = gtk::ListBoxRow::new();
    let content = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    content.set_margin_top(8);
    content.set_margin_bottom(8);
    content.set_margin_start(12);
    content.set_margin_end(12);
    content.append(&gtk::Image::from_icon_name(&option.action_type.get_icon_name()));
    let name = gtk::Label::new(Some(&option.name));
    name.set_xalign(0.0);
    name.set_hexpand(true);
    name.set_ellipsize(gtk::pango::EllipsizeMode::End);
    content.append(&name);
    row.set_child(Some(&content));
    if !option.tooltip.is_empty() {
        row.set_tooltip_text(Some(&option.tooltip));
    }
    row
}

/// Whether an action's name has each word searched for, in any case and without accents, as
/// "max" finds "Maximize Window".
fn matches_search(option: &EditorActionOption, search: &str) -> bool {
    let fold = |text: &str| {
        use unicode_normalization::UnicodeNormalization;
        text.nfd().filter(|c| c.is_alphanumeric() || c.is_whitespace()).collect::<String>().to_lowercase()
    };
    let name = fold(&format!("{} {}", option.name, option.tooltip));
    fold(search).split_whitespace().all(|word| name.contains(word))
}

/// How an action written in a step shows: its icon, and what it's called.
pub fn shown_action(state: &AppState, written: &str) -> (String, String) {
    let Some(action) = ActionType::from_string(written) else {
        return ("dialog-question-symbolic".to_string(), written.to_string());
    };
    let name = match (&action, state.app_templates.iter().find(|template| action == ActionType::Template(template.id.clone()))) {
        (_, Some(template)) => template.name.clone(),
        _ => action_name(state, &action),
    };
    (action.get_icon_name().to_string(), name)
}

/// Asks for one of Gestos's actions for a step of an advanced action, in a popover on `anchor`, as
/// a wheel's slot chooses its action.
pub fn choose_step(state_rc: &Rc<RefCell<AppState>>, anchor: &impl IsA<gtk::Widget>, chosen: impl Fn(KeyStep) + 'static) {
    let step_of = |action: &ActionType| gestos::key_steps::step_for_action(&action.to_string());
    let mut options: Vec<(Category, EditorActionOption)> = state_rc
        .borrow()
        .action_options
        .iter()
        .filter(|option| fits_in_slot(option) && step_of(&option.action_type).is_some())
        .map(|option| (category_of(option), option.clone()))
        .collect();
    options.sort_by_key(|(category, _)| *category);
    let popover = gtk::Popover::new();
    popover.set_parent(anchor);
    // It goes once it's closed, as the steps are made again after a change.
    popover.connect_closed(|popover| {
        let popover = popover.clone();
        glib::idle_add_local_once(move || popover.unparent());
    });
    let pick: Rc<dyn Fn(ActionType)> = {
        let popover = popover.downgrade();
        let chosen = Rc::new(chosen);
        Rc::new(move |action| {
            if let Some(popover) = popover.upgrade() {
                popover.popdown();
            }
            // Once the popover has closed, as the step it's on is made again.
            if let Some(step) = step_of(&action) {
                let chosen = Rc::clone(&chosen);
                glib::idle_add_local_once(move || chosen(step));
            }
        })
    };
    let content = chooser_content();
    content.set_size_request(CHOOSER_WIDTH, CHOOSER_HEIGHT);
    let heading = gtk::Label::new(Some("Do a Gestos Action"));
    heading.add_css_class("heading");
    heading.set_xalign(0.0);
    content.append(&heading);
    let search = add_action_list(&content, options, None, None, pick);
    popover.set_child(Some(&content));
    popover.popup();
    search.grab_focus();
}

fn chooser_content() -> gtk::Box {
    let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
    content.set_margin_top(12);
    content.set_margin_bottom(12);
    content.set_margin_start(12);
    content.set_margin_end(12);
    content
}

/// Asks what a slot does, in a popover on its button: an action from the list, which can be
/// searched, another wheel, or nothing. For a slot of Gestos's wheel that was changed, it says what
/// Gestos has there and puts it back. `on_change` runs once the slot has changed.
fn choose_action(state_rc: &Rc<RefCell<AppState>>, button: &gtk::Button, wheel_id: &str, slot: usize, on_change: Rc<dyn Fn()>) {
    let state = state_rc.borrow();

    let mut options: Vec<(Category, EditorActionOption)> = state
        .action_options
        .iter()
        .filter(|option| fits_in_slot(option))
        .filter(|option| option.action_type != ActionType::OpenActionWheel(wheel_id.to_string()))
        .map(|option| (category_of(option), option.clone()))
        .collect();
    let categories = wheel_categories(&state, wheel_id);
    // Stable, so each category keeps its own order.
    options.sort_by_key(|(category, _)| rank(*category, categories.as_deref()));
    let built_in = gestos::action_wheels::built_in_wheels().into_iter().find(|built_in| built_in.id == wheel_id);
    let changed = built_in.is_some() && state.config.action_wheels.is_changed(wheel_id, slot);
    let original = built_in.and_then(|built_in| built_in.slots[slot].clone());
    let original_name = original.as_ref().map(|action| action_name(&state, action));
    drop(state);

    let popover = gtk::Popover::new();
    popover.set_parent(button);
    button.add_css_class("picked");
    // It goes once it's closed, as the wheel is made again after a change.
    popover.connect_closed({
        let button = button.downgrade();
        move |popover| {
            if let Some(button) = button.upgrade() {
                button.remove_css_class("picked");
            }
            let popover = popover.clone();
            glib::idle_add_local_once(move || popover.unparent());
        }
    });
    let content = chooser_content();
    content.set_size_request(CHOOSER_WIDTH, CHOOSER_HEIGHT);
    let direction = gtk::Label::new(Some(DIRECTION_NAMES[slot]));
    direction.add_css_class("heading");
    direction.set_xalign(0.0);
    content.append(&direction);

    let choose: Rc<dyn Fn(Option<ActionType>, bool)> = {
        let state_weak = Rc::downgrade(state_rc);
        let popover = popover.downgrade();
        let wheel_id = wheel_id.to_string();
        Rc::new(move |action: Option<ActionType>, restore: bool| {
            if let Some(popover) = popover.upgrade() {
                popover.popdown();
            }
            let (state_weak, wheel_id, on_change) = (state_weak.clone(), wheel_id.clone(), Rc::clone(&on_change));
            // Once the popover has closed, as the wheel it's on is made again.
            glib::idle_add_local_once(move || {
                let Some(state_rc) = state_weak.upgrade() else { return };
                change(&state_rc, |wheels| {
                    if restore {
                        wheels.restore_slot(&wheel_id, slot);
                    } else {
                        wheels.set_slot(&wheel_id, slot, action);
                    }
                });
                on_change();
            });
        })
    };

    if changed {
        let note = adw::ActionRow::builder()
            .title("You changed this slot")
            .subtitle(glib::markup_escape_text(&format!(
                "Gestos has {} here.",
                original_name.as_deref().unwrap_or("nothing")
            )).as_str())
            .build();
        let restore = gtk::Button::with_mnemonic("Restore _Default");
        restore.set_valign(gtk::Align::Center);
        let choose = Rc::clone(&choose);
        restore.connect_clicked(move |_| choose(None, true));
        note.add_suffix(&restore);
        let list = gtk::ListBox::new();
        list.add_css_class("boxed-list");
        list.set_selection_mode(gtk::SelectionMode::None);
        list.append(&note);
        content.append(&list);
    }

    let empty = gtk::Button::with_mnemonic("_Empty");
    empty.set_tooltip_text(Some("Leave this slot empty"));
    {
        let choose = Rc::clone(&choose);
        empty.connect_clicked(move |_| choose(None, false));
    }
    let pick: Rc<dyn Fn(ActionType)> = Rc::new(move |action| choose(Some(action), false));
    let search = add_action_list(&content, options, categories, Some(&empty), pick);
    popover.set_child(Some(&content));
    popover.popup();
    search.grab_focus();
}

/// Adds actions to choose from, by category, and the field that searches them, which it answers
/// with. With `categories`, only theirs show until all are asked for. `beside` goes after the
/// search field.
fn add_action_list(
    content: &gtk::Box,
    options: Vec<(Category, EditorActionOption)>,
    categories: Option<Vec<Category>>,
    beside: Option<&gtk::Button>,
    pick: Rc<dyn Fn(ActionType)>,
) -> gtk::SearchEntry {
    let top = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let search = gtk::SearchEntry::new();
    search.set_hexpand(true);
    search.set_placeholder_text(Some("Search actions"));
    top.append(&search);
    if let Some(beside) = beside {
        top.append(beside);
    }
    content.append(&top);

    let show_all = gtk::CheckButton::with_mnemonic("Show _all actions");
    show_all.set_active(categories.is_none());
    show_all.set_visible(categories.is_some());
    content.append(&show_all);

    let list = gtk::ListBox::new();
    list.add_css_class("boxed-list");
    list.set_selection_mode(gtk::SelectionMode::None);
    let rows: Vec<(Category, EditorActionOption, gtk::ListBoxRow)> = options
        .into_iter()
        .map(|(category, option)| {
            let row = option_row(&option);
            list.append(&row);
            (category, option, row)
        })
        .collect();
    let rows = Rc::new(rows);
    let no_match = gtk::Label::new(Some(if categories.is_some() {
        "No actions match. Try \"Show all actions\"."
    } else {
        "No actions match."
    }));
    no_match.add_css_class("dim-label");
    no_match.set_margin_top(24);
    list.set_placeholder(Some(&no_match));

    // A heading over each category's first row that shows.
    {
        let rows = Rc::clone(&rows);
        list.set_header_func(move |row, before| {
            let category = |row: &gtk::ListBoxRow| rows.iter().find(|(_, _, r)| r == row).map(|(c, _, _)| *c);
            let this = category(row);
            if this.is_some() && this != before.and_then(category) {
                let heading = gtk::Label::new(this.map(Category::name));
                heading.add_css_class("heading");
                heading.set_xalign(0.0);
                heading.set_margin_top(12);
                heading.set_margin_bottom(4);
                heading.set_margin_start(12);
                row.set_header(Some(&heading));
            } else {
                row.set_header(None::<&gtk::Widget>);
            }
        });
    }

    let filter: Rc<dyn Fn()> = {
        let rows = Rc::clone(&rows);
        let search = search.clone();
        let show_all = show_all.clone();
        let list = list.clone();
        let categories = categories.clone();
        Rc::new(move || {
            let text = search.text().to_string();
            let all = show_all.is_active() || categories.is_none();
            for (category, option, row) in rows.iter() {
                let in_category = all || categories.as_ref().is_some_and(|wanted| wanted.contains(category));
                row.set_visible(in_category && matches_search(option, &text));
            }
            list.invalidate_headers();
        })
    };
    filter();
    {
        let filter = Rc::clone(&filter);
        search.connect_search_changed(move |_| filter());
    }
    {
        let filter = Rc::clone(&filter);
        show_all.connect_toggled(move |_| filter());
    }
    {
        let rows = Rc::clone(&rows);
        let pick = Rc::clone(&pick);
        list.set_activate_on_single_click(true);
        list.connect_row_activated(move |_, row| {
            if let Some((_, option, _)) = rows.iter().find(|(_, _, r)| r == row) {
                pick(option.action_type.clone());
            }
        });
    }
    // Enter picks the first action that shows, as in a list of commands.
    {
        let rows = Rc::clone(&rows);
        let pick = Rc::clone(&pick);
        search.connect_activate(move |_| {
            if let Some((_, option, _)) = rows.iter().find(|(_, _, row)| row.is_visible()) {
                pick(option.action_type.clone());
            }
        });
    }

    let scrolled = gtk::ScrolledWindow::new();
    scrolled.set_hscrollbar_policy(gtk::PolicyType::Never);
    scrolled.set_vexpand(true);
    scrolled.set_child(Some(&list));
    content.append(&scrolled);
    search
}

#[cfg(test)]
mod tests {
    use super::*;

    fn option(name: &str) -> EditorActionOption {
        EditorActionOption { category: 1, action_type: ActionType::Kill, name: name.to_string(), tooltip: String::new() }
    }

    #[test]
    fn search_finds_words_anywhere() {
        assert!(matches_search(&option("Maximize Window"), "max"));
        assert!(matches_search(&option("Maximize Window"), "win max"));
        assert!(matches_search(&option("Café"), "cafe"));
        assert!(!matches_search(&option("Close Window"), "max"));
        assert!(matches_search(&option("Close Window"), ""));
    }

    #[test]
    fn the_page_wheel_slots_do_not_overlap() {
        for slot in 0..8 {
            let (x1, y1) = slot_offset(slot, 1.0);
            let (x2, y2) = slot_offset((slot + 1) % 8, 1.0);
            let apart_across = ((x1 - x2) * ACROSS).abs() >= SLOT_WIDTH as f64;
            let apart_down = ((y1 - y2) * DOWN).abs() >= SLOT_HEIGHT as f64;
            assert!(apart_across || apart_down, "slots {slot} and {}", (slot + 1) % 8);
        }
    }
}
