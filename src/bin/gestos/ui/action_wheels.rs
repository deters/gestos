//! The window that changes an action wheel, Gestos's own or one of the user's: the wheel as it
//! opens, with a button in each of its eight slots that chooses what the slot does.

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

/// The wheel drawn on the page, a little smaller than the one that opens.
const ACROSS: f64 = 172.0;
const DOWN: f64 = 104.0;
const SLOT_WIDTH: i32 = 120;
const SLOT_HEIGHT: i32 = 54;
const CENTER_RADIUS: f64 = 40.0;
const WHEEL_WIDTH: i32 = (2.0 * ACROSS) as i32 + SLOT_WIDTH + 12;
const WHEEL_HEIGHT: i32 = (2.0 * DOWN) as i32 + SLOT_HEIGHT + 12;

const CSS: &str = "\
.wheel-editor-slot { padding: 4px 6px; border-radius: 14px; }\n\
.wheel-editor-slot.empty { background: none; border: 2px dashed alpha(currentColor, 0.25); color: alpha(currentColor, 0.55); }\n\
.wheel-changed-dot { background-color: #f6d32d; border-radius: 5px; min-width: 10px; min-height: 10px; margin: 2px; }\n\
.wheel-center-name { font-weight: bold; }\n";

thread_local! {
    /// The page's look, added once to the display.
    static STYLED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The window open, what's in it, made again after each change, and its wheel's ID.
    static OPEN: RefCell<Option<(glib::WeakRef<gtk::Window>, glib::WeakRef<gtk::Box>, String)>> =
        const { RefCell::new(None) };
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

/// What the windows opened from the wheel's are over: the wheel's, or the main one without it.
fn parent(state: &AppState) -> gtk::Window {
    OPEN.with(|open| open.borrow().as_ref().and_then(|(window, _, _)| window.upgrade()))
        .unwrap_or_else(|| crate::ui::main_window::dialog_parent(state))
}

/// Changes the wheels, saves them, and shows the change, in the wheel's window and in the lists.
fn change(state_rc: &Rc<RefCell<AppState>>, edit: impl FnOnce(&mut gestos::action_wheels::WheelSettings)) -> bool {
    let before = {
        let mut state = state_rc.borrow_mut();
        let before = state.config.action_wheels.clone();
        edit(&mut state.config.action_wheels);
        before
    };
    let saved = save(state_rc, before);
    if saved {
        refresh_wheel_options(state_rc);
    }
    show_wheel(state_rc);
    if saved {
        crate::ui::main_window::refresh_gesture_list(state_rc, None);
    }
    saved
}

/// Shows the wheel in its window as it is now.
fn show_wheel(state_rc: &Rc<RefCell<AppState>>) {
    let open = OPEN.with(|open| {
        open.borrow().as_ref().and_then(|(window, content, id)| Some((window.upgrade()?, content.upgrade()?, id.clone())))
    });
    let Some((window, content, id)) = open else { return };
    let wheel = state_rc.borrow().config.action_wheels.find(&id);
    let Some(wheel) = wheel else { return };
    window.set_title(Some(&wheel_title(&wheel.name)));
    while let Some(child) = content.first_child() {
        content.remove(&child);
    }
    let hint = gtk::Label::new(Some("Click a slot to choose its action"));
    hint.add_css_class("dim-label");
    content.append(&hint);
    content.append(&wheel_view(state_rc, &wheel));
    content.append(&wheel_buttons(state_rc, &wheel));
}

/// Makes a wheel, and opens it to choose its actions.
pub fn new_wheel(state_rc: &Rc<RefCell<AppState>>) {
    let mut id = String::new();
    let made = change(state_rc, |wheels| {
        let name = wheels.new_wheel_name();
        id = wheels.add_own(&name);
    });
    if made {
        let main = crate::ui::main_window::dialog_parent(&state_rc.borrow());
        open_wheel(state_rc, &main, &id, true, None);
    }
}

/// Opens the window that changes a wheel, over another. `closed` runs once it has closed. A new
/// one's row sets its gesture, and one left without actions or a name isn't kept.
pub fn open_wheel(
    state_rc: &Rc<RefCell<AppState>>,
    over: &gtk::Window,
    id: &str,
    is_new: bool,
    closed: Option<Rc<dyn Fn()>>,
) {
    add_style();
    let window = gtk::Window::builder().transient_for(over).modal(true).resizable(false).build();
    let header = gtk::HeaderBar::new();
    header.set_show_title_buttons(false);
    let done = gtk::Button::with_mnemonic("_Done");
    done.add_css_class("suggested-action");
    header.pack_end(&done);
    window.set_titlebar(Some(&header));
    crate::ui::components::close_with_keys(&window);

    let content = gtk::Box::new(gtk::Orientation::Vertical, 18);
    content.set_margin_top(18);
    content.set_margin_bottom(24);
    content.set_margin_start(24);
    content.set_margin_end(24);
    window.set_child(Some(&content));
    OPEN.with(|open| *open.borrow_mut() = Some((window.downgrade(), content.downgrade(), id.to_string())));
    show_wheel(state_rc);

    done.connect_clicked({
        let window = window.downgrade();
        move |_| {
            if let Some(window) = window.upgrade() {
                window.close();
            }
        }
    });
    let first_name = state_rc.borrow().config.action_wheels.find(id).map(|wheel| wheel.name);
    let (state_weak, id) = (Rc::downgrade(state_rc), id.to_string());
    window.connect_unmap(move |_| {
        let was_open = OPEN.with(|open| open.borrow_mut().take()).is_some();
        if !was_open {
            return;
        }
        if let Some(closed) = closed.clone() {
            glib::idle_add_local_once(move || closed());
        }
        if !is_new {
            return;
        }
        let (state_weak, id, first_name) = (state_weak.clone(), id.clone(), first_name.clone());
        glib::idle_add_local_once(move || {
            let Some(state_rc) = state_weak.upgrade() else { return };
            let wheel = state_rc.borrow().config.action_wheels.find(&id);
            let Some(wheel) = wheel else { return };
            if wheel.slots.iter().all(Option::is_none) && Some(&wheel.name) == first_name.as_ref() {
                change(&state_rc, |wheels| wheels.remove_own(&id));
            }
        });
    });
    window.present();
    done.grab_focus();
}

/// The wheel as it opens: its eight slots around its name, each a button that chooses its action.
fn wheel_view(state_rc: &Rc<RefCell<AppState>>, wheel: &Wheel) -> gtk::Widget {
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
        button.connect_clicked(move |_| {
            if let Some(state_rc) = state_weak.upgrade() {
                choose_action(&state_rc, &wheel_id, slot);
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

/// Under the wheel: putting Gestos's own wheel back as it was, or renaming or removing one of the
/// user's.
fn wheel_buttons(state_rc: &Rc<RefCell<AppState>>, wheel: &Wheel) -> gtk::Box {
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    buttons.set_halign(gtk::Align::Center);
    let state_weak = Rc::downgrade(state_rc);
    let id = wheel.id.clone();
    if wheel.built_in {
        let restore = gtk::Button::with_mnemonic("_Restore Wheel");
        restore.set_tooltip_text(Some("Make every slot do what Gestos has there"));
        restore.set_sensitive(state_rc.borrow().config.action_wheels.wheel_is_changed(&wheel.id));
        restore.connect_clicked(move |_| {
            if let Some(state_rc) = state_weak.upgrade() {
                change(&state_rc, |wheels| {
                    wheels.restore_wheel(&id);
                });
            }
        });
        buttons.append(&restore);
    } else {
        let rename = gtk::Button::with_mnemonic("Re_name…");
        let (state_rename, id_rename, name) = (state_weak.clone(), id.clone(), wheel.name.clone());
        rename.connect_clicked(move |_| {
            if let Some(state_rc) = state_rename.upgrade() {
                ask_name(&state_rc, &id_rename, &name);
            }
        });
        buttons.append(&rename);
        let remove = gtk::Button::with_mnemonic("_Delete Wheel");
        remove.add_css_class("destructive-action");
        let name = wheel.name.clone();
        remove.connect_clicked(move |_| {
            if let Some(state_rc) = state_weak.upgrade() {
                confirm_removal(&state_rc, &id, &name);
            }
        });
        buttons.append(&remove);
    }
    buttons
}

fn ask_name(state_rc: &Rc<RefCell<AppState>>, id: &str, name: &str) {
    let parent = parent(&state_rc.borrow());
    let dialog = adw::MessageDialog::new(Some(&parent), Some("Rename Wheel"), None);
    let entry = gtk::Entry::new();
    entry.set_text(name);
    entry.set_activates_default(true);
    dialog.set_extra_child(Some(&entry));
    dialog.add_response("cancel", "_Cancel");
    dialog.add_response("rename", "_Rename");
    dialog.set_response_appearance("rename", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("rename"));
    dialog.set_close_response("cancel");
    let (state_weak, id) = (Rc::downgrade(state_rc), id.to_string());
    dialog.connect_response(None, move |_, response| {
        let name = entry.text().trim().to_string();
        if response != "rename" || name.is_empty() {
            return;
        }
        if let Some(state_rc) = state_weak.upgrade() {
            change(&state_rc, |wheels| {
                wheels.rename_own(&id, &name);
            });
        }
    });
    dialog.present();
}

fn confirm_removal(state_rc: &Rc<RefCell<AppState>>, id: &str, name: &str) {
    let parent = parent(&state_rc.borrow());
    let dialog = adw::MessageDialog::new(
        Some(&parent),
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
                let window = OPEN.with(|open| open.borrow().as_ref().and_then(|(window, _, _)| window.upgrade()));
                if let Some(window) = window {
                    window.close();
                }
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

/// Asks for one of Gestos's actions for a step of an advanced action, over `parent`.
pub fn choose_step(state_rc: &Rc<RefCell<AppState>>, parent: &gtk::Window, chosen: impl Fn(KeyStep) + 'static) {
    let step_of = |action: &ActionType| gestos::key_steps::step_for_action(&action.to_string());
    let mut options: Vec<(Category, EditorActionOption)> = state_rc
        .borrow()
        .action_options
        .iter()
        .filter(|option| fits_in_slot(option) && step_of(&option.action_type).is_some())
        .map(|option| (category_of(option), option.clone()))
        .collect();
    options.sort_by_key(|(category, _)| *category);
    let window = chooser_window("Choose an Action", parent);
    let pick: Rc<dyn Fn(ActionType)> = {
        let window = window.clone();
        Rc::new(move |action| {
            window.close();
            if let Some(step) = step_of(&action) {
                chosen(step);
            }
        })
    };
    let content = chooser_content();
    let search = add_action_list(&content, options, None, None, pick);
    window.set_child(Some(&content));
    window.present();
    search.grab_focus();
}

/// A window to choose an action in, which Escape closes.
fn chooser_window(title: &str, parent: &gtk::Window) -> gtk::Window {
    let window = gtk::Window::builder()
        .title(title)
        .transient_for(parent)
        .modal(true)
        .default_width(460)
        .default_height(600)
        .build();
    window.set_titlebar(Some(&gtk::HeaderBar::new()));
    let keys = gtk::EventControllerKey::new();
    let closing = window.downgrade();
    keys.connect_key_pressed(move |_, key, _, _| match closing.upgrade() {
        Some(window) if key == gdk::Key::Escape => {
            window.close();
            glib::Propagation::Stop
        }
        _ => glib::Propagation::Proceed,
    });
    window.add_controller(keys);
    window
}

fn chooser_content() -> gtk::Box {
    let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
    content.set_margin_top(12);
    content.set_margin_bottom(12);
    content.set_margin_start(12);
    content.set_margin_end(12);
    content
}

/// Asks what a slot does: an action from the list, which can be searched, another wheel, or
/// nothing. For a slot of Gestos's wheel that was changed, it says what Gestos has there and puts
/// it back.
fn choose_action(state_rc: &Rc<RefCell<AppState>>, wheel_id: &str, slot: usize) {
    let state = state_rc.borrow();
    let parent = parent(&state);
    let wheel = state.config.action_wheels.find(wheel_id);
    let wheel_name = wheel.as_ref().map(|wheel| wheel.name.clone()).unwrap_or_default();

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

    let window = chooser_window(&format!("{} – {}", wheel_name, DIRECTION_NAMES[slot]), &parent);
    let content = chooser_content();

    let choose: Rc<dyn Fn(Option<ActionType>, bool)> = {
        let state_weak = Rc::downgrade(state_rc);
        let window = window.clone();
        let wheel_id = wheel_id.to_string();
        Rc::new(move |action: Option<ActionType>, restore: bool| {
            window.close();
            let Some(state_rc) = state_weak.upgrade() else { return };
            change(&state_rc, |wheels| {
                if restore {
                    wheels.restore_slot(&wheel_id, slot);
                } else {
                    wheels.set_slot(&wheel_id, slot, action);
                }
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
    window.set_child(Some(&content));
    window.present();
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
