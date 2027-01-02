//! The details of an action, which its row opens, as on macOS: its gesture, drawn by clicking it,
//! its name, which can be changed if the user made it, and its settings, if it has any. Every change
//! is saved as it's made. Drawing, recording keys and the other settings each have a window of their
//! own over it. What makes a new action, and what customizes a template's steps, are here too.

use crate::daemon::reload_daemon;
use crate::own_actions;
use crate::state::{AppState, EditorActionOption};
use crate::ui::editor::{
    get_default_gesture_name, is_automatic_name, is_automatic_shortcut_name, is_own_shortcut, name_from_search,
    opens_in_editor, option_for_gesture, raw_movement, shortcut_notice, unique_gesture_name,
};
use crate::ui::gesture_recorder::{drawing_corner, open_gesture_recorder, DrawFor, Drawing, ModifierKeys};
use crate::ui::keyboard_steps::{command_summary, keycaps, StepsEditor};
use crate::ui::main_window::{dialog_parent, refresh_gesture_list, show_new_gesture};
use crate::ui::shortcut_recorder::open_shortcut_recorder;
use adw::prelude::*;
use gestos::command_variables::ShellCommand;
use gestos::config::{generate_unique_id, ActionType, Gesture, OwnAction};
use gestos::key_steps::{format_steps, parse_steps, KeyStep};
use gtk::glib;
use gtk4 as gtk;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

const WIDTH: i32 = 460;
/// A wheel's details are wider, for the wheel drawn large.
const WHEEL_WIDTH: i32 = 600;
/// How large a wheel's gesture is drawn beside its buttons.
const SMALL_DRAWING_WIDTH: i32 = 112;
const SMALL_DRAWING_HEIGHT: i32 = 56;
const STEPS_WIDTH: i32 = 600;
/// Tall enough for a few steps, as the window doesn't grow as they're added.
const STEPS_HEIGHT: i32 = 600;
const MARGIN: i32 = 24;
const DRAWING_HEIGHT: i32 = 160;

/// The action whose details are open, with its gesture, if it has one.
#[derive(Clone)]
struct Subject {
    option: EditorActionOption,
    action: ActionType,
    /// What it's called: for one the user made, the name they gave it, which can be empty.
    name: String,
    apps: Vec<String>,
    gesture: Option<Gesture>,
    /// Whether the user made it, so its name and what it does can be changed, and it can be deleted.
    own: bool,
}

impl Subject {
    fn of_gesture(gesture: Gesture, options: &[EditorActionOption]) -> Option<Self> {
        let option = option_for_gesture(&gesture, options)?;
        let action = gesture.actions.first()?.clone();
        let own = is_own_shortcut(&gesture) || opens_in_editor(&option);
        let made_name = match &action {
            ActionType::Keypress(_) => is_automatic_shortcut_name(&gesture.name),
            _ => is_automatic_name(&gesture.name, &option.name),
        };
        let name = match &action {
            _ if own && made_name => String::new(),
            // It may have another name since its gesture was made.
            ActionType::OpenActionWheel(_) => option.name.clone(),
            _ => gesture.name.clone(),
        };
        Some(Subject { option, action, name, apps: gesture.apps.clone(), gesture: Some(gesture), own })
    }

    /// The keys, command or steps, as they're written.
    fn detail(&self) -> String {
        match &self.action {
            ActionType::Keypress(keys) => keys.clone(),
            ActionType::Execute(command) => command.text.clone(),
            ActionType::Keyboard(steps) => format_steps(steps),
            _ => String::new(),
        }
    }

    /// What one the user made is called without a name of theirs.
    fn default_name(&self) -> String {
        get_default_gesture_name(&self.option, &self.detail())
    }

    fn title(&self) -> String {
        if self.name.is_empty() { self.default_name() } else { self.name.clone() }
    }

    /// Whether its gesture is all there is to change, so that it's drawn without the details.
    fn only_draws(&self) -> bool {
        !self.own
            && match &self.action {
                ActionType::OpenActionWheel(_) => false,
                ActionType::Template(id) => gestos::action_templates::find(id).is_none(),
                _ => true,
            }
    }

    fn draw_for(&self) -> DrawFor {
        let gesture = self.gesture.as_ref().map(|gesture| {
            (gesture.id.clone(), Drawing { points: gesture.points.clone(), modifiers: gesture.modifiers })
        });
        DrawFor { name: self.title(), apps: self.apps.clone(), gesture }
    }

    /// What the action needs that isn't there, or that it uses.
    fn needs(&self, status: &crate::extension::ExtensionStatus) -> Option<&'static str> {
        // An app's gesture also needs the app in use to be known.
        crate::ui::main_window::extension_note(&self.action, status).or_else(|| {
            (!self.apps.is_empty())
                .then(|| crate::ui::app_picker::apps_note(status, gestos::active_app::can_tell_without_extension()))
                .flatten()
        })
    }

    fn as_own(&self) -> OwnAction {
        OwnAction { action: self.action.to_string(), name: self.name.clone(), apps: self.apps.clone() }
    }
}

struct Details {
    state: std::rc::Weak<RefCell<AppState>>,
    window: gtk::Window,
    title: gtk::Label,
    content: gtk::Box,
    name: gtk::Entry,
    problem: gtk::Label,
    subject: RefCell<Subject>,
    /// What offers to undo clearing the gesture, which would make a second one once another is drawn.
    undo: RefCell<Option<adw::Toast>>,
    made_on_main_page: Cell<bool>,
}

/// Opens a gesture's details, from its row.
pub fn open_gesture(state_rc: &Rc<RefCell<AppState>>, gesture: Gesture) {
    let subject = Subject::of_gesture(gesture, &state_rc.borrow().action_options);
    if let Some(subject) = subject {
        open(state_rc, subject);
    }
}

/// Opens what an action's row is: its details, or what makes a new one of one's own.
pub fn open_action(state_rc: &Rc<RefCell<AppState>>, option: EditorActionOption, apps: &[String]) {
    if own_actions::makes_own(&option) {
        new_action(state_rc, option, apps);
    } else if crate::actions::is_other_folder(&option) {
        choose_folder(state_rc, apps.to_vec());
    } else {
        let action = option.action_type.clone();
        let name = option.name.clone();
        open_or_existing(state_rc, Subject { option, action, name, apps: apps.to_vec(), gesture: None, own: false });
    }
}

/// Opens the details of one of an app's own shortcuts, in that app only, named as the app names it.
pub fn open_app_shortcut(state_rc: &Rc<RefCell<AppState>>, app: &str, keys: &str) {
    let action = ActionType::Keypress(keys.to_string());
    let name = gestos::app_shortcuts::title_for(app, keys)
        .unwrap_or_else(|| crate::ui::components::get_action_human_readable(&action));
    let option = EditorActionOption { category: 0, action_type: action.clone(), name: name.clone(), tooltip: String::new() };
    open_or_existing(state_rc, Subject { option, action, name, apps: vec![app.to_string()], gesture: None, own: false });
}

/// Opens the details of an action the user made that has no gesture.
pub fn open_own(state_rc: &Rc<RefCell<AppState>>, own: &OwnAction) {
    let Some(action) = own_actions::action_of(own) else { return };
    let option = state_rc.borrow().action_options.iter().find(|option| own_actions::is_made_with(&action, option)).cloned();
    let Some(option) = option else { return };
    open(state_rc, Subject { option, action, name: own.name.clone(), apps: own.apps.clone(), gesture: None, own: true });
}

/// An action has one gesture in the same apps, so one that has it already opens with it.
fn open_or_existing(state_rc: &Rc<RefCell<AppState>>, subject: Subject) {
    let existing = state_rc.borrow().config.gestures.iter().find(|gesture| {
        !gesture.is_deleted
            && own_actions::same_apps(&gesture.apps, &subject.apps)
            && gesture.actions.first().is_some_and(|its| crate::suggestions::same_action(its, &subject.action))
    }).cloned();
    match existing {
        Some(gesture) => open_gesture(state_rc, gesture),
        None => open(state_rc, subject),
    }
}

/// Asks for the folder "Other Folder" opens, then shows its details.
fn choose_folder(state_rc: &Rc<RefCell<AppState>>, apps: Vec<String>) {
    let window = dialog_parent(&state_rc.borrow());
    let chooser = gtk::FileChooserNative::new(
        Some("Choose a Folder"),
        Some(&window),
        gtk::FileChooserAction::SelectFolder,
        Some("_Choose"),
        Some("_Cancel"),
    );
    let state_set = Rc::downgrade(state_rc);
    chooser.connect_response(move |chooser, response| {
        let folder = chooser.file().filter(|_| response == gtk::ResponseType::Accept);
        chooser.destroy();
        let (Some(folder), Some(state_rc)) = (folder, state_set.upgrade()) else { return };
        // Kept as a path where it has one, as bookmarks are, and otherwise by its address.
        let location = folder.path().map_or_else(|| folder.uri().to_string(), |path| path.to_string_lossy().into_owned());
        let option = crate::actions::folder_option(gestos::folders::Folder {
            name: gestos::folders::folder_name(&location),
            location,
        });
        open_action(&state_rc, option, &apps);
    });
    crate::ui::settings::show_until_answered(chooser);
}

/// A window over another, with its title and a button at each end of its header.
fn window(parent: &gtk::Window, title: &str, width: i32) -> (gtk::Window, gtk::HeaderBar, gtk::Label) {
    let window = gtk::Window::new();
    window.set_transient_for(Some(parent));
    window.set_modal(true);
    window.set_destroy_with_parent(true);
    window.set_title(Some(title));
    window.set_default_size(width, -1);
    let header = gtk::HeaderBar::new();
    header.set_show_title_buttons(false);
    let label = gtk::Label::new(Some(title));
    label.add_css_class("title");
    label.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
    header.set_title_widget(Some(&label));
    window.set_titlebar(Some(&header));
    crate::ui::components::close_with_keys(&window);
    (window, header, label)
}

fn content_box() -> gtk::Box {
    let content = gtk::Box::new(gtk::Orientation::Vertical, 18);
    content.add_css_class("dialog-content");
    content.set_margin_top(18);
    content.set_margin_bottom(MARGIN);
    content.set_margin_start(MARGIN);
    content.set_margin_end(MARGIN);
    content
}

fn boxed_list() -> gtk::ListBox {
    let list = gtk::ListBox::new();
    list.add_css_class("boxed-list");
    list.set_selection_mode(gtk::SelectionMode::None);
    list
}

/// A row of a boxed list: what it is, and at its end, its value or what changes it.
fn setting_row(name: &str, value: &impl IsA<gtk::Widget>) -> gtk::ListBoxRow {
    let content = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    content.add_css_class("settings-row");
    let label = gtk::Label::new(Some(name));
    label.set_xalign(0.0);
    label.set_hexpand(true);
    content.append(&label);
    value.set_halign(gtk::Align::End);
    value.set_valign(gtk::Align::Center);
    content.append(value);
    let row = gtk::ListBoxRow::new();
    row.set_activatable(false);
    row.set_child(Some(&content));
    row
}

fn problem_label() -> gtk::Label {
    let problem = gtk::Label::new(None);
    problem.add_css_class("error");
    problem.set_xalign(0.0);
    problem.set_wrap(true);
    problem.set_visible(false);
    problem
}

fn note(text: &str) -> gtk::Label {
    let note = gtk::Label::new(Some(text));
    note.add_css_class("dim-label");
    note.set_xalign(0.0);
    note.set_wrap(true);
    note
}

fn say(problem: &gtk::Label, text: Option<&str>) {
    problem.set_text(text.unwrap_or_default());
    problem.set_visible(text.is_some());
}

/// Whether the main window's lists of gestures are open, whose search may hide a new one.
fn on_main_page(state: &AppState) -> bool {
    state.open_category.is_none() && state.setup_page.is_none() && state.app_page.is_none()
}

fn open(state_rc: &Rc<RefCell<AppState>>, subject: Subject) {
    let status = state_rc.borrow().extension_status.clone();
    // What an action still needs is said in its details.
    let ready = matches!(status, crate::extension::ExtensionStatus::Running) || subject.needs(&status).is_none();
    if subject.only_draws() && ready {
        draw_only(state_rc, subject);
    } else {
        open_details(state_rc, subject);
    }
}

thread_local! {
    /// The gesture cleared last without its action's details, and what offers to undo it.
    static CLEARED: RefCell<Option<(Subject, adw::Toast)>> = const { RefCell::new(None) };
}

/// Draws the gesture of an action that has nothing else to change, or clears it.
fn draw_only(state_rc: &Rc<RefCell<AppState>>, subject: Subject) {
    let parent = dialog_parent(&state_rc.borrow());
    let made_on_main_page = on_main_page(&state_rc.borrow());
    let draw_for = subject.draw_for();
    let on_clear: Option<Rc<dyn Fn()>> = subject.gesture.clone().map(|gesture| {
        let (state_weak, subject) = (Rc::downgrade(state_rc), subject.clone());
        Rc::new(move || {
            let Some(state_rc) = state_weak.upgrade() else { return };
            if let Some(toast) = crate::ui::editor::delete_gesture(&state_rc, &gesture.id) {
                CLEARED.set(Some((subject.clone(), toast)));
            }
        }) as Rc<dyn Fn()>
    });
    let state_weak = Rc::downgrade(state_rc);
    let on_set: Rc<dyn Fn(Drawing)> = Rc::new(move |drawing| {
        let Some(state_rc) = state_weak.upgrade() else { return };
        let mut new = subject.clone();
        set_drawing(&mut new, drawing);
        if let Err(why) = save(&state_rc, &subject, &mut new) {
            crate::ui::components::show_error_dialog(&dialog_parent(&state_rc.borrow()), &why);
            return;
        }
        let name = new.gesture.as_ref().map(|gesture| gesture.name.clone()).unwrap_or_default();
        let is_new = subject.gesture.is_none();
        // Undoing what was cleared would make a second gesture for the action.
        let same = |cleared: &Subject| {
            own_actions::same_apps(&cleared.apps, &new.apps) && crate::suggestions::same_action(&cleared.action, &new.action)
        };
        if is_new && CLEARED.with_borrow(|cleared| cleared.as_ref().is_some_and(|(cleared, _)| same(cleared))) {
            if let Some((_, toast)) = CLEARED.take() {
                toast.dismiss();
            }
        }
        if is_new && made_on_main_page {
            show_new_gesture(&state_rc, &name);
        } else {
            refresh_gesture_list(&state_rc, Some(&name));
        }
    });
    open_gesture_recorder(&parent, state_rc, draw_for, on_set, on_clear);
}

fn open_details(state_rc: &Rc<RefCell<AppState>>, subject: Subject) -> Rc<Details> {
    let parent = dialog_parent(&state_rc.borrow());
    let width = if matches!(subject.action, ActionType::OpenActionWheel(_)) { WHEEL_WIDTH } else { WIDTH };
    let (window, header, title) = window(&parent, &subject.title(), width);
    window.set_resizable(false);
    let done = gtk::Button::with_mnemonic("_Done");
    done.add_css_class("suggested-action");
    header.pack_end(&done);
    let content = content_box();
    content.set_size_request(width - 2 * MARGIN, -1);
    window.set_child(Some(&content));
    let name = gtk::Entry::new();
    name.set_width_chars(26);
    name.set_text(&subject.name);
    let made_on_main_page = on_main_page(&state_rc.borrow());
    let details = Rc::new(Details {
        state: Rc::downgrade(state_rc),
        window,
        title,
        content,
        name,
        problem: problem_label(),
        subject: RefCell::new(subject),
        undo: RefCell::new(None),
        made_on_main_page: Cell::new(made_on_main_page),
    });
    // The name is saved once it's typed: with Enter, on leaving the field, or with Done.
    details.name.connect_activate({
        let details = Rc::downgrade(&details);
        move |_| {
            if let Some(details) = details.upgrade() {
                details.save_name();
            }
        }
    });
    let focus = gtk::EventControllerFocus::new();
    focus.connect_leave({
        let details = Rc::downgrade(&details);
        move |_| {
            let details = details.clone();
            // Not while the focus moves, as saving makes the lists again.
            glib::idle_add_local_once(move || {
                if let Some(details) = details.upgrade().filter(|details| details.window.is_visible()) {
                    details.save_name();
                }
            });
        }
    });
    details.name.add_controller(focus);
    // This closure keeps the details for as long as the window has its button.
    done.connect_clicked({
        let details = Rc::clone(&details);
        move |_| {
            if details.save_name() {
                details.window.destroy();
            }
        }
    });
    details.show();
    details.window.present();
    done.grab_focus();
    details
}

/// Opens the details of a wheel just made, to choose its actions and draw its gesture. It isn't
/// kept if it's closed as it was made, with no actions, gesture or other name.
pub fn open_new_wheel(state_rc: &Rc<RefCell<AppState>>, id: &str) {
    let wheel_action = ActionType::OpenActionWheel(id.to_string());
    let option = state_rc.borrow().action_options.iter().find(|option| option.action_type == wheel_action).cloned();
    let Some(option) = option else { return };
    let first_name = state_rc.borrow().config.action_wheels.find(id).map(|wheel| wheel.name);
    let name = option.name.clone();
    let subject = Subject { option, action: wheel_action.clone(), name, apps: Vec::new(), gesture: None, own: false };
    let details = open_details(state_rc, subject);
    let (state_weak, id) = (Rc::downgrade(state_rc), id.to_string());
    details.window.connect_destroy(move |_| {
        let (state_weak, id, first_name, wheel_action) = (state_weak.clone(), id.clone(), first_name.clone(), wheel_action.clone());
        glib::idle_add_local_once(move || {
            let Some(state_rc) = state_weak.upgrade() else { return };
            let (wheel, has_gesture) = {
                let state = state_rc.borrow();
                let has_gesture = state.config.gestures.iter().any(|gesture| {
                    !gesture.is_deleted && gesture.actions.first() == Some(&wheel_action)
                });
                (state.config.action_wheels.find(&id), has_gesture)
            };
            let Some(wheel) = wheel else { return };
            if !has_gesture && wheel.slots.iter().all(Option::is_none) && Some(&wheel.name) == first_name.as_ref() {
                crate::ui::action_wheels::change(&state_rc, |wheels| wheels.remove_own(&id));
            }
        });
    });
}

impl Details {
    /// Makes what the window shows again, as the action is now.
    fn show(self: &Rc<Self>) {
        let Some(state_rc) = self.state.upgrade() else { return };
        while let Some(child) = self.content.first_child() {
            self.content.remove(&child);
        }
        // The name's field is used again, so its row lets go of it first.
        if let Some(row) = self.name.parent().and_downcast::<gtk::Box>() {
            row.remove(&self.name);
        }
        let subject = self.subject.borrow().clone();
        self.show_title();
        if let ActionType::OpenActionWheel(id) = &subject.action {
            self.show_wheel(&state_rc, &subject, id);
            return;
        }
        self.content.append(&self.gesture_button(&subject));

        let list = boxed_list();
        if subject.own {
            self.name.set_placeholder_text(Some(&subject.default_name()));
            list.append(&setting_row("Name", &self.name));
        }
        self.add_settings(&list, &subject);
        if !subject.apps.is_empty() {
            let apps = gtk::Label::new(Some(&crate::ui::app_picker::apps_named(&subject.apps)));
            apps.add_css_class("dim-label");
            apps.set_ellipsize(gtk::pango::EllipsizeMode::End);
            list.append(&setting_row("Works in", &apps));
        }
        if list.first_child().is_some() {
            self.content.append(&list);
        }
        let status = state_rc.borrow().extension_status.clone();
        if let Some(needs) = subject.needs(&status) {
            self.content.append(&note(needs));
        }
        self.content.append(&self.problem);
        self.add_buttons(&subject);
    }

    /// A wheel's details, all in one window, as the wheel opens: its name, if the user made it,
    /// its gesture, and its slots around it, each of which chooses its action in a popover.
    fn show_wheel(self: &Rc<Self>, state_rc: &Rc<RefCell<AppState>>, subject: &Subject, id: &str) {
        let wheel = state_rc.borrow().config.action_wheels.find(id);
        let Some(wheel) = wheel else { return };
        let list = boxed_list();
        if !wheel.built_in {
            self.name.set_text(&wheel.name);
            self.name.set_placeholder_text(None);
            list.append(&setting_row("Name", &self.name));
        }
        list.append(&setting_row("Gesture", &self.wheel_gesture(subject)));
        self.content.append(&list);

        let heading = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        let actions = gtk::Label::new(Some("Actions"));
        actions.add_css_class("heading");
        heading.append(&actions);
        let hint = gtk::Label::new(Some("Click a direction to choose its action"));
        hint.add_css_class("dim-label");
        hint.set_hexpand(true);
        hint.set_xalign(1.0);
        heading.append(&hint);
        self.content.append(&heading);

        let changed: Rc<dyn Fn()> = {
            let details = Rc::downgrade(self);
            Rc::new(move || {
                if let Some(details) = details.upgrade() {
                    details.show();
                }
            })
        };
        self.content.append(&crate::ui::action_wheels::wheel_view(state_rc, &wheel, changed));

        let status = state_rc.borrow().extension_status.clone();
        if let Some(needs) = subject.needs(&status) {
            self.content.append(&note(needs));
        }
        self.content.append(&self.problem);

        let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        buttons.set_halign(gtk::Align::Center);
        if wheel.built_in {
            let restore = gtk::Button::with_mnemonic("_Restore Wheel");
            restore.set_tooltip_text(Some("Make every slot do what Gestos has there"));
            restore.set_sensitive(state_rc.borrow().config.action_wheels.wheel_is_changed(id));
            let (details, id) = (Rc::downgrade(self), id.to_string());
            restore.connect_clicked(move |_| {
                let Some(details) = details.upgrade() else { return };
                let Some(state_rc) = details.state.upgrade() else { return };
                if crate::ui::action_wheels::change(&state_rc, |wheels| wheels.restore_wheel(&id)) {
                    details.show();
                }
            });
            buttons.append(&restore);
        } else {
            let remove = gtk::Button::with_mnemonic("D_elete Wheel");
            remove.add_css_class("destructive-action");
            let (details, id, name) = (Rc::downgrade(self), id.to_string(), wheel.name.clone());
            remove.connect_clicked(move |_| {
                let Some(details) = details.upgrade() else { return };
                let Some(state_rc) = details.state.upgrade() else { return };
                let window = details.window.downgrade();
                let removed: Rc<dyn Fn()> = Rc::new(move || {
                    if let Some(window) = window.upgrade() {
                        window.destroy();
                    }
                });
                crate::ui::action_wheels::confirm_removal(&state_rc, &details.window, &id, &name, removed);
            });
            buttons.append(&remove);
        }
        self.content.append(&buttons);
    }

    /// A wheel's gesture, small, which draws it when clicked, and the buttons that draw and clear it.
    fn wheel_gesture(self: &Rc<Self>, subject: &Subject) -> gtk::Box {
        let value = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        let drawn = gtk::Button::new();
        drawn.set_size_request(SMALL_DRAWING_WIDTH, SMALL_DRAWING_HEIGHT);
        let side = gtk::Box::new(gtk::Orientation::Vertical, 6);
        side.set_valign(gtk::Align::Center);
        let add = |label: &str, run: fn(&Rc<Details>)| {
            let button = gtk::Button::with_mnemonic(label);
            let details = Rc::downgrade(self);
            button.connect_clicked(move |_| {
                if let Some(details) = details.upgrade() {
                    run(&details);
                }
            });
            side.append(&button);
        };
        match &subject.gesture {
            Some(gesture) => {
                let drawing = gtk::DrawingArea::new();
                let points = gesture.points.clone();
                drawing.set_draw_func(move |_, cr, width, height| {
                    crate::ui::components::draw_gesture_path(cr, &points, width as f64, height as f64, None, true);
                });
                let overlay = gtk::Overlay::new();
                overlay.set_child(Some(&drawing));
                overlay.add_overlay(&drawing_corner(&ModifierKeys::new(gesture.modifiers)));
                drawn.set_child(Some(&overlay));
                drawn.add_css_class("gesture-drawn");
                drawn.update_property(&[gtk::accessible::Property::Label("Draw the gesture again")]);
                add("Draw _Again\u{2026}", Details::draw);
                add("_Clear Gesture", Details::clear);
            }
            None => {
                let icon = gtk::Image::from_icon_name("document-edit-symbolic");
                icon.set_pixel_size(24);
                icon.add_css_class("accent");
                drawn.set_child(Some(&icon));
                drawn.add_css_class("gesture-missing");
                drawn.update_property(&[gtk::accessible::Property::Label("Draw a gesture")]);
                add("_Draw Gesture\u{2026}", Details::draw);
            }
        }
        let details = Rc::downgrade(self);
        drawn.connect_clicked(move |_| {
            if let Some(details) = details.upgrade() {
                details.draw();
            }
        });
        value.append(&drawn);
        value.append(&side);
        value
    }

    fn show_title(&self) {
        let title = self.subject.borrow().title();
        self.window.set_title(Some(&title));
        self.title.set_text(&title);
    }

    /// The gesture, large, or room for one. Clicking it draws it.
    fn gesture_button(self: &Rc<Self>, subject: &Subject) -> gtk::Button {
        let inside = gtk::Box::new(gtk::Orientation::Vertical, 6);
        let button = gtk::Button::new();
        button.set_size_request(-1, DRAWING_HEIGHT);
        let label = match &subject.gesture {
            Some(gesture) => {
                let drawing = gtk::DrawingArea::new();
                drawing.set_vexpand(true);
                let points = gesture.points.clone();
                drawing.set_draw_func(move |_, cr, width, height| {
                    crate::ui::components::draw_gesture_path(cr, &points, width as f64, height as f64, None, true);
                });
                let overlay = gtk::Overlay::new();
                overlay.set_child(Some(&drawing));
                // The keys to hold show on the drawing, as they're part of the gesture.
                overlay.add_overlay(&drawing_corner(&ModifierKeys::new(gesture.modifiers)));
                inside.append(&overlay);
                let again = gtk::Label::new(Some("Click to draw again"));
                again.add_css_class("dim-label");
                inside.append(&again);
                button.add_css_class("gesture-drawn");
                "Draw the gesture again"
            }
            None => {
                inside.set_valign(gtk::Align::Center);
                let icon = gtk::Image::from_icon_name("document-edit-symbolic");
                icon.set_pixel_size(32);
                icon.add_css_class("accent");
                inside.append(&icon);
                inside.append(&gtk::Label::new(Some("Click to draw a gesture")));
                button.add_css_class("gesture-missing");
                "Draw a gesture"
            }
        };
        button.set_child(Some(&inside));
        button.update_property(&[gtk::accessible::Property::Label(label)]);
        let details = Rc::downgrade(self);
        button.connect_clicked(move |_| {
            if let Some(details) = details.upgrade() {
                details.draw();
            }
        });
        button
    }

    /// What the action has to set, each opened by a button, or only told, for keys that aren't the
    /// user's.
    fn add_settings(self: &Rc<Self>, list: &gtk::ListBox, subject: &Subject) {
        let button = |label: &str, open: fn(&Rc<Details>)| {
            let button = gtk::Button::with_label(label);
            let details = Rc::downgrade(self);
            button.connect_clicked(move |_| {
                if let Some(details) = details.upgrade() {
                    open(&details);
                }
            });
            button
        };
        match &subject.action {
            ActionType::Keypress(keys) if subject.own => {
                let change = button("", Details::record_keys);
                change.set_child(Some(&keycaps(keys)));
                change.set_tooltip_text(Some("Set Shortcut"));
                list.append(&setting_row("Shortcut", &change));
            }
            // A standard shortcut's name says its keys, and an app's doesn't.
            ActionType::Keypress(keys) if !subject.apps.is_empty() => {
                list.append(&setting_row("Shortcut", &keycaps(keys)));
            }
            ActionType::Execute(command) if subject.own => {
                let value = gtk::Box::new(gtk::Orientation::Horizontal, 12);
                let shown = gtk::Label::new(Some(&command_summary(command)));
                shown.add_css_class("monospace");
                shown.add_css_class("dim-label");
                shown.set_ellipsize(gtk::pango::EllipsizeMode::End);
                shown.set_max_width_chars(20);
                value.append(&shown);
                value.append(&button("Edit Command\u{2026}", Details::edit_command));
                list.append(&setting_row("Command", &value));
            }
            ActionType::Keyboard(_) if subject.own => {
                list.append(&setting_row("Steps", &button("Edit Steps\u{2026}", Details::edit_steps)));
            }
            ActionType::Template(id) if gestos::action_templates::find(id).is_some() => {
                list.append(&setting_row("Steps", &button("Customize Steps\u{2026}", Details::customize_template)));
            }
            _ => {}
        }
    }

    fn add_buttons(self: &Rc<Self>, subject: &Subject) {
        let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        buttons.set_halign(gtk::Align::Center);
        let add = |label: &str, run: fn(&Rc<Details>)| {
            let button = gtk::Button::with_mnemonic(label);
            let details = Rc::downgrade(self);
            button.connect_clicked(move |_| {
                if let Some(details) = details.upgrade() {
                    run(&details);
                }
            });
            buttons.append(&button);
            button
        };
        if subject.gesture.is_some() {
            add("_Clear Gesture", Details::clear);
        }
        if subject.own {
            add("D_elete", Details::delete).add_css_class("destructive-action");
        }
        if buttons.first_child().is_some() {
            self.content.append(&buttons);
        }
    }

    // What it changes

    /// Changes the action and saves it. If it can't be saved, it stays as it was, and that's said.
    fn change(self: &Rc<Self>, make: impl FnOnce(&mut Subject)) -> bool {
        let Some(state_rc) = self.state.upgrade() else { return false };
        let old = self.subject.borrow().clone();
        let mut new = old.clone();
        make(&mut new);
        match save(&state_rc, &old, &mut new) {
            Ok(()) => {
                say(&self.problem, None);
                let made = old.gesture.is_none().then(|| new.gesture.as_ref().map(|gesture| gesture.name.clone())).flatten();
                let named = new.gesture.as_ref().map(|gesture| gesture.name.clone());
                *self.subject.borrow_mut() = new;
                match made {
                    Some(name) => {
                        // Undoing what was cleared would make a second gesture for the action.
                        if let Some(toast) = self.undo.take() {
                            toast.dismiss();
                        }
                        // The search that found the action may hide its gesture.
                        if self.made_on_main_page.get() {
                            show_new_gesture(&state_rc, &name);
                        } else {
                            refresh_gesture_list(&state_rc, Some(&name));
                        }
                    }
                    None => refresh_gesture_list(&state_rc, named.as_deref()),
                }
                true
            }
            Err(why) => {
                say(&self.problem, Some(&why));
                false
            }
        }
    }

    /// Saves the name typed, and says whether it could. What the window shows isn't made again, as
    /// the button that was clicked would go with it.
    fn save_name(self: &Rc<Self>) -> bool {
        let wheel = match &self.subject.borrow().action {
            ActionType::OpenActionWheel(id) => Some(id.clone()),
            _ => None,
        };
        if let Some(id) = wheel {
            return self.save_wheel_name(&id);
        }
        let typed = self.name.text().trim().to_string();
        let unchanged = {
            let subject = self.subject.borrow();
            !subject.own || subject.name == typed
        };
        if unchanged {
            return true;
        }
        let saved = self.change(|subject| subject.name = typed);
        if saved {
            self.show_title();
        }
        saved
    }

    fn change_and_show(self: &Rc<Self>, make: impl FnOnce(&mut Subject)) {
        self.save_name();
        if self.change(make) {
            self.show();
        }
    }

    fn draw(self: &Rc<Self>) {
        let Some(state_rc) = self.state.upgrade() else { return };
        self.save_name();
        let subject = self.subject.borrow().clone();
        let details = Rc::downgrade(self);
        let on_set: Rc<dyn Fn(Drawing)> = Rc::new(move |drawing| {
            if let Some(details) = details.upgrade() {
                details.change_and_show(|subject| set_drawing(subject, drawing));
            }
        });
        open_gesture_recorder(&self.window, &state_rc, subject.draw_for(), on_set, None);
    }

    fn record_keys(self: &Rc<Self>) {
        let Some(state_rc) = self.state.upgrade() else { return };
        let subject = self.subject.borrow().clone();
        let recorded = gtk::Entry::new();
        let id = subject.gesture.as_ref().map(|gesture| gesture.id.clone());
        let details = Rc::downgrade(self);
        let keys_set = recorded.clone();
        let on_set: Rc<dyn Fn()> = Rc::new(move || {
            let keys = keys_set.text().to_string();
            if let (Some(details), false) = (details.upgrade(), keys.is_empty()) {
                details.change_and_show(|subject| subject.action = ActionType::Keypress(keys));
            }
        });
        open_shortcut_recorder(&self.window, &subject.title(), &recorded, Some(shortcut_notice(&state_rc, id)), on_set);
    }

    fn edit_command(self: &Rc<Self>) {
        let ActionType::Execute(command) = self.subject.borrow().action.clone() else { return };
        let details = Rc::downgrade(self);
        let on_set: Rc<dyn Fn(ShellCommand)> = Rc::new(move |command| {
            if let Some(details) = details.upgrade() {
                details.change_and_show(|subject| subject.action = ActionType::Execute(command));
            }
        });
        crate::ui::command_editor::open_command_editor(&self.window, &command, on_set);
    }

    fn edit_steps(self: &Rc<Self>) {
        let Some(state_rc) = self.state.upgrade() else { return };
        let steps = self.subject.borrow().detail();
        let details = Rc::downgrade(self);
        steps_window(&state_rc, &self.window, "Edit Steps", None, &steps, None, "_Set", move |steps| {
            if let Some(details) = details.upgrade() {
                details.change_and_show(|subject| subject.action = ActionType::Keyboard(steps));
            }
            Ok(())
        });
    }

    /// Renames one of the user's wheels as its name is typed, and shows its new name. An empty name
    /// goes back to the one it has.
    fn save_wheel_name(self: &Rc<Self>, id: &str) -> bool {
        let Some(state_rc) = self.state.upgrade() else { return false };
        let typed = self.name.text().trim().to_string();
        let wheel = state_rc.borrow().config.action_wheels.find(id);
        let Some(wheel) = wheel.filter(|wheel| !wheel.built_in) else { return true };
        if typed.is_empty() {
            self.name.set_text(&wheel.name);
            return true;
        }
        if typed == wheel.name {
            return true;
        }
        if !crate::ui::action_wheels::change(&state_rc, |wheels| wheels.rename_own(id, &typed)) {
            self.name.set_text(&wheel.name);
            return false;
        }
        // Its action has the new name, and so does the gesture that opens it, in the lists.
        let action = ActionType::OpenActionWheel(id.to_string());
        let option = state_rc.borrow().action_options.iter().find(|option| option.action_type == action).cloned();
        if let Some(option) = option {
            let mut subject = self.subject.borrow_mut();
            subject.name = option.name.clone();
            subject.option = option;
        }
        self.show_title();
        true
    }

    fn customize_template(self: &Rc<Self>) {
        let Some(state_rc) = self.state.upgrade() else { return };
        let ActionType::Template(id) = self.subject.borrow().action.clone() else { return };
        let Some(template) = gestos::action_templates::find(&id) else { return };
        let defaults = gestos::action_templates::installed(&id).map(|(template, _)| format_steps(&template.steps));
        let state_weak = Rc::downgrade(&state_rc);
        steps_window(
            &state_rc,
            &self.window,
            &template.name,
            Some(&template.description),
            &format_steps(&template.steps),
            defaults,
            "_Save",
            move |steps| match state_weak.upgrade() {
                Some(state_rc) => save_template(&state_rc, &id, &steps),
                None => Ok(()),
            },
        );
    }

    /// Deletes the gesture, which can be undone, and leaves the action, which can have another.
    fn clear(self: &Rc<Self>) {
        let Some(state_rc) = self.state.upgrade() else { return };
        self.save_name();
        let subject = self.subject.borrow().clone();
        let Some(gesture) = subject.gesture.as_ref() else { return };
        // An action the user made is kept even if it was only in its gesture until now.
        if subject.own {
            own_actions::replace(&mut state_rc.borrow_mut().config.own_actions, None, Some(subject.as_own()));
        }
        *self.undo.borrow_mut() = crate::ui::editor::delete_gesture(&state_rc, &gesture.id);
        self.subject.borrow_mut().gesture = None;
        self.show();
    }

    /// Deletes an action the user made, and its gesture, which can be undone.
    fn delete(self: &Rc<Self>) {
        let Some(state_rc) = self.state.upgrade() else { return };
        let subject = self.subject.borrow().clone();
        own_actions::replace(&mut state_rc.borrow_mut().config.own_actions, Some(&subject.as_own()), None);
        match &subject.gesture {
            Some(gesture) => {
                crate::ui::editor::delete_gesture(&state_rc, &gesture.id);
            }
            None => {
                let saved = state_rc.borrow_mut().config.save_to_file();
                if let Err(e) = saved {
                    say(&self.problem, Some(&format!("Couldn't delete the action: {e}")));
                    return;
                }
                refresh_gesture_list(&state_rc, None);
            }
        }
        self.window.destroy();
    }
}

/// Gives an action a gesture drawn elsewhere, as in the welcome, in place of the one it has, and
/// saves it. Returns the gesture's name.
pub fn set_gesture(state_rc: &Rc<RefCell<AppState>>, option: EditorActionOption, drawing: Drawing) -> Result<String, String> {
    let action = option.action_type.clone();
    let existing = state_rc.borrow().config.gestures.iter().find(|gesture| {
        !gesture.is_deleted
            && gesture.apps.is_empty()
            && gesture.actions.first().is_some_and(|its| crate::suggestions::same_action(its, &action))
    }).cloned();
    let name = option.name.clone();
    let old = Subject { option, action, name, apps: Vec::new(), gesture: existing, own: false };
    let mut new = old.clone();
    set_drawing(&mut new, drawing);
    save(state_rc, &old, &mut new)?;
    Ok(new.gesture.map(|gesture| gesture.name).unwrap_or_default())
}

/// Gives an action its gesture's drawing, or a new gesture.
fn set_drawing(subject: &mut Subject, drawing: Drawing) {
    let raw_movement = raw_movement(&drawing.points);
    let gesture = subject.gesture.get_or_insert_with(|| Gesture {
        id: generate_unique_id(),
        name: String::new(),
        raw_movement: String::new(),
        points: Vec::new(),
        actions: Vec::new(),
        is_custom: true,
        is_modified: false,
        is_deleted: false,
        modifiers: Default::default(),
        apps: subject.apps.clone(),
    });
    gesture.raw_movement = raw_movement;
    gesture.points = drawing.points;
    gesture.modifiers = drawing.modifiers;
}

/// Saves an action as it is now: its gesture, if it has one, and what the user made. If it can't
/// be saved, everything is as it was.
fn save(state_rc: &Rc<RefCell<AppState>>, old: &Subject, new: &mut Subject) -> Result<(), String> {
    let title = new.title();
    let mut state = state_rc.borrow_mut();
    let before = (state.config.gestures.clone(), state.config.own_actions.clone());
    if let Some(gesture) = new.gesture.as_mut() {
        gesture.name = unique_gesture_name(&title, &before.0, Some(&gesture.id));
        gesture.actions = vec![new.action.clone()];
        match state.config.gestures.iter_mut().find(|its| its.id == gesture.id) {
            Some(its) => *its = gesture.clone(),
            None => {
                state.config.gestures.push(gesture.clone());
                state.newly_added_gestures.push(gesture.name.clone());
            }
        }
    }
    if new.own && (new.gesture.is_none() || own_actions::contains(&before.1, &old.as_own())) {
        own_actions::replace(&mut state.config.own_actions, Some(&old.as_own()), Some(new.as_own()));
    }
    if let Err(e) = state.config.save_to_file() {
        (state.config.gestures, state.config.own_actions) = before;
        return Err(format!("Couldn't save the change: {e}"));
    }
    if new.gesture.is_some() {
        reload_daemon(state.dbus_conn.as_ref(), Some(&dialog_parent(&state)));
    }
    Ok(())
}

/// Saves an action template's steps, for every gesture that runs it. Customized ones are kept as
/// the user's own template in place of Gestos's. With the steps Gestos has, that one is removed, so
/// that updates to Gestos's reach it again.
fn save_template(state_rc: &Rc<RefCell<AppState>>, id: &str, steps: &[KeyStep]) -> Result<(), String> {
    let mut state = state_rc.borrow_mut();
    let before = state.config.action_templates.clone();
    let installed = gestos::action_templates::installed(id);
    if installed.as_ref().is_some_and(|(template, _)| format_steps(&template.steps) == format_steps(steps)) {
        state.config.action_templates.remove(id);
    } else {
        // From the user's own, if there's one, as it may have another name.
        let text = before.get(id).cloned().or(installed.map(|(_, text)| text));
        let text = gestos::action_templates::with_steps(&text.ok_or("That action is no longer there")?, steps)?;
        state.config.action_templates.insert(id.to_string(), text);
    }
    if let Err(e) = state.config.save_to_file() {
        state.config.action_templates = before;
        return Err(format!("Couldn't save the action: {e}"));
    }
    reload_daemon(state.dbus_conn.as_ref(), Some(&dialog_parent(&state)));
    drop(state);
    crate::ui::main_window::load_action_options(state_rc);
    Ok(())
}

/// A window with an action's steps to change. `defaults` are those Gestos has, which a button
/// brings back. `set` is given the steps, and says why they can't be set, if they can't.
#[allow(clippy::too_many_arguments)]
fn steps_window(
    state_rc: &Rc<RefCell<AppState>>,
    parent: &gtk::Window,
    title: &str,
    description: Option<&str>,
    steps: &str,
    defaults: Option<String>,
    set_label: &str,
    set: impl Fn(Vec<KeyStep>) -> Result<(), String> + 'static,
) {
    let (window, header, _) = window(parent, title, STEPS_WIDTH);
    let cancel = gtk::Button::with_mnemonic("_Cancel");
    cancel.connect_clicked({
        let window = window.clone();
        move |_| window.destroy()
    });
    header.pack_start(&cancel);
    let set_button = gtk::Button::with_mnemonic(set_label);
    set_button.add_css_class("suggested-action");
    set_button.set_sensitive(false);
    header.pack_end(&set_button);

    let content = content_box();
    if let Some(description) = description.filter(|description| !description.is_empty()) {
        content.append(&note(description));
    }
    let restore = gtk::Button::with_mnemonic("_Restore Default");
    let written = Rc::new(RefCell::new(format_steps(&parse_steps(steps))));
    let changed: Rc<dyn Fn(&[KeyStep])> = {
        let (written, set_button, restore) = (Rc::clone(&written), set_button.clone(), restore.clone());
        let (first, defaults) = (written.borrow().clone(), defaults.clone());
        Rc::new(move |steps| {
            let now = format_steps(steps);
            set_button.set_sensitive(!parse_steps(&now).is_empty() && now != first);
            restore.set_sensitive(defaults.as_ref() != Some(&now));
            *written.borrow_mut() = now;
        })
    };
    let editor = StepsEditor::new(&window, state_rc, steps, changed);
    content.append(&editor.widget);
    if description.is_some() {
        content.append(&note("Changes apply to every gesture that uses this action."));
    }
    if let Some(defaults) = defaults {
        restore.set_halign(gtk::Align::Start);
        restore.set_tooltip_text(Some("Bring back the steps that Gestos has for this action"));
        restore.set_sensitive(defaults != *written.borrow());
        let editor = Rc::clone(&editor);
        restore.connect_clicked(move |_| editor.set_steps(&defaults));
        content.append(&restore);
    }
    let problem = problem_label();
    content.append(&problem);
    set_button.connect_clicked({
        let window = window.clone();
        move |_| {
            // This closure keeps the editor for as long as the window has its button.
            let _ = &editor;
            let steps = parse_steps(&written.borrow());
            match set(steps) {
                Ok(()) => window.destroy(),
                Err(why) => say(&problem, Some(&why)),
            }
        }
    });
    window.set_default_size(STEPS_WIDTH, STEPS_HEIGHT);
    window.set_child(Some(&scrolled(&content)));
    window.present();
}

fn scrolled(content: &gtk::Box) -> gtk::ScrolledWindow {
    let scrolled = gtk::ScrolledWindow::new();
    scrolled.set_hscrollbar_policy(gtk::PolicyType::Never);
    scrolled.set_vexpand(true);
    scrolled.set_child(Some(content));
    scrolled
}

/// Asks for a new shortcut, command or advanced action: its name, and what it does. Saved, it's in
/// its list, where its gesture can be drawn.
fn new_action(state_rc: &Rc<RefCell<AppState>>, option: EditorActionOption, apps: &[String]) {
    let parent = dialog_parent(&state_rc.borrow());
    let is_steps = matches!(option.action_type, ActionType::Keyboard(_));
    let title = if is_steps { "New Advanced Action" } else { option.name.as_str() };
    let (window, header, _) = window(&parent, title, if is_steps { STEPS_WIDTH } else { WIDTH });
    let cancel = gtk::Button::with_mnemonic("_Cancel");
    cancel.connect_clicked({
        let window = window.clone();
        move |_| window.destroy()
    });
    header.pack_start(&cancel);
    let save_button = gtk::Button::with_mnemonic("_Save");
    save_button.add_css_class("suggested-action");
    save_button.set_sensitive(false);
    header.pack_end(&save_button);

    let content = content_box();
    let list = boxed_list();
    let name = gtk::Entry::new();
    name.set_width_chars(26);
    name.set_placeholder_text(Some(&option.name));
    name.set_activates_default(true);
    // Named after what was searched for, as that's what it's for.
    if let Some(searched) = name_from_search(&state_rc.borrow().search_entry.text(), &option.name) {
        name.set_text(&searched);
    }
    list.append(&setting_row("Name", &name));
    content.append(&list);

    let action = Rc::new(RefCell::new(option.action_type.clone()));
    let set: Rc<dyn Fn(ActionType)> = {
        let (action, save_button, name, option) = (Rc::clone(&action), save_button.clone(), name.clone(), option.clone());
        Rc::new(move |new| {
            let filled = EditorActionOption { action_type: new.clone(), ..option.clone() };
            save_button.set_sensitive(!own_actions::makes_own(&filled));
            let subject = Subject {
                option: option.clone(),
                action: new.clone(),
                name: String::new(),
                apps: Vec::new(),
                gesture: None,
                own: true,
            };
            name.set_placeholder_text(Some(&subject.default_name()));
            *action.borrow_mut() = new;
        })
    };
    let mut steps_editor = None;
    match &option.action_type {
        ActionType::Keypress(_) => {
            let button = gtk::Button::with_label("Set Shortcut\u{2026}");
            list.append(&setting_row("Shortcut", &button));
            let (window, state_weak, set, name) = (window.clone(), Rc::downgrade(state_rc), Rc::clone(&set), name.clone());
            button.connect_clicked(move |button| {
                let Some(state_rc) = state_weak.upgrade() else { return };
                let recorded = gtk::Entry::new();
                let (keys_set, set, button) = (recorded.clone(), Rc::clone(&set), button.clone());
                let on_set: Rc<dyn Fn()> = Rc::new(move || {
                    let keys = keys_set.text().to_string();
                    if !keys.is_empty() {
                        button.set_child(Some(&keycaps(&keys)));
                        button.set_tooltip_text(Some("Set Shortcut"));
                        set(ActionType::Keypress(keys));
                    }
                });
                open_shortcut_recorder(&window, &name.text(), &recorded, Some(shortcut_notice(&state_rc, None)), on_set);
            });
        }
        ActionType::Execute(_) => {
            let value = gtk::Box::new(gtk::Orientation::Horizontal, 12);
            let shown = gtk::Label::new(Some("None"));
            shown.add_css_class("dim-label");
            shown.set_ellipsize(gtk::pango::EllipsizeMode::End);
            shown.set_max_width_chars(20);
            value.append(&shown);
            let button = gtk::Button::with_label("Edit Command\u{2026}");
            value.append(&button);
            list.append(&setting_row("Command", &value));
            let (window, set, action) = (window.clone(), Rc::clone(&set), Rc::clone(&action));
            button.connect_clicked(move |_| {
                let ActionType::Execute(command) = action.borrow().clone() else { return };
                let (set, shown) = (Rc::clone(&set), shown.clone());
                let on_set: Rc<dyn Fn(ShellCommand)> = Rc::new(move |command| {
                    shown.set_text(&command_summary(&command));
                    shown.add_css_class("monospace");
                    set(ActionType::Execute(command));
                });
                crate::ui::command_editor::open_command_editor(&window, &command, on_set);
            });
        }
        _ => {
            let set = Rc::clone(&set);
            // Only steps that are filled in are kept, as they're written.
            let changed: Rc<dyn Fn(&[KeyStep])> =
                Rc::new(move |steps| set(ActionType::Keyboard(parse_steps(&format_steps(steps)))));
            let editor = StepsEditor::new(&window, state_rc, "", changed);
            content.append(&editor.widget);
            steps_editor = Some(editor);
        }
    }
    let problem = problem_label();
    content.append(&problem);

    let (state_weak, apps) = (Rc::downgrade(state_rc), apps.to_vec());
    save_button.connect_clicked({
        let (window, name) = (window.clone(), name.clone());
        move |_| {
            // This closure keeps the editor for as long as the window has its button.
            let _ = &steps_editor;
            let Some(state_rc) = state_weak.upgrade() else { return };
            let own = OwnAction {
                action: action.borrow().to_string(),
                name: name.text().trim().to_string(),
                apps: apps.clone(),
            };
            let saved = {
                let mut state = state_rc.borrow_mut();
                let before = state.config.own_actions.clone();
                own_actions::replace(&mut state.config.own_actions, None, Some(own.clone()));
                state.config.save_to_file().inspect_err(|_| state.config.own_actions = before)
            };
            if let Err(e) = saved {
                say(&problem, Some(&format!("Couldn't save the action: {e}")));
                return;
            }
            window.destroy();
            crate::ui::main_window::show_own_action(&state_rc, &own);
        }
    });
    if is_steps {
        window.set_default_size(STEPS_WIDTH, STEPS_HEIGHT);
        window.set_child(Some(&scrolled(&content)));
    } else {
        window.set_resizable(false);
        window.set_child(Some(&content));
    }
    window.set_default_widget(Some(&save_button));
    window.present();
    name.grab_focus();
}
