//! The steps of an advanced action, as a numbered list: what it does, in order. Each step's value is
//! a button or a field that changes it, its handle moves it, and "Add Step…", where the next one
//! goes, has every kind of step.

use crate::state::AppState;
use crate::ui::shortcut_recorder::open_shortcut_recorder;
use gestos::command_variables::{ShellCommand, TypedText};
use gestos::key_steps::{parse_steps, CopyKind, KeyStep, MAX_SHOW_SECONDS, MAX_WAIT_MILLIS};
use gtk::prelude::*;
use gtk::{gdk, gio, glib};
use gtk4 as gtk;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

// How much a wait changes with each click of its buttons, in seconds.
const WAIT_STEP_SECONDS: f64 = 0.05;
// The wait a new step starts with: about what an app takes to open a dialog.
const NEW_WAIT_MILLIS: u32 = 200;
// How long a new step shows the result: enough to read a few lines.
const NEW_SHOW_SECONDS: u32 = 5;
// How tall the box for text to type is before it holds more than about three lines.
const TYPE_BOX_HEIGHT: i32 = 72;
// The size of the icon of an app to open, or of an action to do.
const VALUE_ICON_SIZE: i32 = 16;

// The icon for each kind of step, on the row of a gesture that starts with it.
const OPEN_ICON: &str = "view-app-grid-symbolic";
const PRESS_ICON: &str = "input-keyboard-symbolic";
const TYPE_ICON: &str = "insert-text-symbolic";
const WAIT_ICON: &str = "alarm-symbolic";
const RUN_ICON: &str = "utilities-terminal-symbolic";
const COPY_ICON: &str = "edit-copy-symbolic";
const PASTE_ICON: &str = "edit-paste-symbolic";
const SHOW_ICON: &str = "view-reveal-symbolic";

/// What a step does, as its row starts, before its value.
fn verb(step: &KeyStep) -> &'static str {
    match step {
        KeyStep::Open(_) => "Open",
        KeyStep::Press(_) => "Press",
        KeyStep::Type(_) => "Type",
        KeyStep::Wait(_) => "Wait",
        KeyStep::Run(_) | KeyStep::AppleScript(_) => "Run",
        KeyStep::Copy(_) => "Copy",
        KeyStep::Paste => "Paste",
        KeyStep::Show(_) => "Show the Result for",
        KeyStep::Action(_) => "Do",
    }
}

/// The icon of a kind of step, on its rows, and on the gesture whose advanced action starts with
/// it.
pub fn step_icon(step: &KeyStep) -> &'static str {
    match step {
        KeyStep::Open(_) => OPEN_ICON,
        KeyStep::Press(_) => PRESS_ICON,
        KeyStep::Type(_) => TYPE_ICON,
        KeyStep::Wait(_) => WAIT_ICON,
        KeyStep::Run(_) => RUN_ICON,
        KeyStep::Copy(_) => COPY_ICON,
        KeyStep::Paste => PASTE_ICON,
        KeyStep::Show(_) => SHOW_ICON,
        KeyStep::AppleScript(_) => RUN_ICON,
        KeyStep::Action(_) => OPEN_ICON,
    }
}

/// The list of steps, and what puts other steps in it.
pub struct StepsEditor {
    pub widget: gtk::Box,
    parent: gtk::Window,
    state: std::rc::Weak<RefCell<AppState>>,
    list: gtk::ListBox,
    add_menu: gtk::MenuButton,
    steps: RefCell<Vec<KeyStep>>,
    changed: Rc<dyn Fn(&[KeyStep])>,
    // Whether the box of a text step just added takes the focus, to type in right away.
    focus_new_text: Cell<bool>,
}

impl StepsEditor {
    /// The editor, to go in the window `parent`. `changed` is given the steps each time they
    /// change.
    pub fn new(
        parent: &gtk::Window,
        state_rc: &Rc<RefCell<AppState>>,
        steps: &str,
        changed: Rc<dyn Fn(&[KeyStep])>,
    ) -> Rc<Self> {
        let widget = gtk::Box::new(gtk::Orientation::Vertical, 8);
        let intro = gtk::Label::new(Some("When you draw the gesture, Gestos does this in order:"));
        intro.add_css_class("dim-label");
        intro.set_xalign(0.0);
        intro.set_wrap(true);
        widget.append(&intro);
        let list = gtk::ListBox::new();
        list.add_css_class("boxed-list");
        list.set_selection_mode(gtk::SelectionMode::None);
        widget.append(&list);

        let label = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        label.append(&gtk::Image::from_icon_name("list-add-symbolic"));
        label.append(&gtk::Label::new(Some("Add Step\u{2026}")));
        let add_menu = gtk::MenuButton::new();
        add_menu.set_child(Some(&label));
        add_menu.add_css_class("flat");
        add_menu.set_halign(gtk::Align::Start);
        add_menu.set_margin_top(4);
        add_menu.set_margin_bottom(4);
        add_menu.set_margin_start(4);

        let editor = Rc::new(StepsEditor {
            widget,
            parent: parent.clone(),
            state: Rc::downgrade(state_rc),
            list,
            add_menu,
            steps: RefCell::new(parse_steps(steps)),
            changed,
            focus_new_text: Cell::new(false),
        });
        editor.add_actions();
        editor.rebuild();
        editor
    }

    /// Puts other steps in place of those there are.
    pub fn set_steps(self: &Rc<Self>, steps: &str) {
        *self.steps.borrow_mut() = parse_steps(steps);
        self.tell_changed();
        self.rebuild();
    }

    /// What each item of the "Add Step…" menu does. Those with "…" open a window, and the step is
    /// only added once it's set there.
    fn add_actions(self: &Rc<Self>) {
        let group = gio::SimpleActionGroup::new();
        let add = |name: &str, run: fn(&Rc<StepsEditor>)| {
            let action = gio::SimpleAction::new(name, None);
            let editor = Rc::downgrade(self);
            action.connect_activate(move |_, _| {
                let editor = editor.clone();
                // Once the menu has closed, as adding makes the list, with the menu's row, again.
                glib::idle_add_local_once(move || {
                    if let Some(editor) = editor.upgrade() {
                        run(&editor);
                    }
                });
            });
            group.add_action(&action);
        };
        add("open", |editor| editor.pick_app(None));
        add("press", |editor| editor.record(None));
        add("type", |editor| {
            editor.focus_new_text.set(true);
            editor.add(KeyStep::Type(TypedText::default()));
        });
        add("copy", |editor| editor.add(KeyStep::Copy(CopyKind::Files)));
        add("paste", |editor| editor.add(KeyStep::Paste));
        add("action", |editor| {
            let anchor = editor.add_menu.clone().upcast::<gtk::Widget>();
            editor.choose_action(None, &anchor);
        });
        add("wait", |editor| editor.add(KeyStep::Wait(NEW_WAIT_MILLIS)));
        add("run", |editor| editor.edit_command(None));
        add("show", |editor| editor.add(KeyStep::Show(NEW_SHOW_SECONDS)));
        self.widget.insert_action_group("add-step", Some(&group));
    }

    /// The menu of the kinds of steps. Without a command before it, there's no result to show.
    fn add_menu_model(&self) -> gio::Menu {
        let common = gio::Menu::new();
        for (label, action) in [
            ("Open an App\u{2026}", "open"),
            ("Press a Shortcut\u{2026}", "press"),
            ("Type Text", "type"),
            ("Copy What Is Selected", "copy"),
            ("Paste What Was Copied", "paste"),
            ("Do a Gestos Action\u{2026}", "action"),
            ("Wait", "wait"),
        ] {
            common.append(Some(label), Some(&format!("add-step.{action}")));
        }
        let scripts = gio::Menu::new();
        scripts.append(Some("Run a Shell Command\u{2026}"), Some("add-step.run"));
        if self.steps.borrow().iter().any(|step| matches!(step, KeyStep::Run(_))) {
            scripts.append(Some("Show the Command\u{2019}s Result"), Some("add-step.show"));
        }
        let menu = gio::Menu::new();
        menu.append_section(Some("Common"), &common);
        menu.append_section(Some("Scripts"), &scripts);
        menu
    }

    fn tell_changed(&self) {
        let steps = self.steps.borrow().clone();
        (self.changed)(&steps);
    }

    fn add(self: &Rc<Self>, step: KeyStep) {
        self.set(None, step);
    }

    /// Puts a step in another's place, or last.
    fn set(self: &Rc<Self>, i: Option<usize>, step: KeyStep) {
        {
            let mut steps = self.steps.borrow_mut();
            match i {
                None => steps.push(step),
                Some(i) if i < steps.len() => steps[i] = step,
                Some(_) => {}
            }
        }
        self.tell_changed();
        self.rebuild();
    }

    /// Changes a step from its own field, which shows the change already.
    fn update(&self, i: usize, step: KeyStep) {
        if let Some(place) = self.steps.borrow_mut().get_mut(i) {
            *place = step;
        }
        self.tell_changed();
    }

    fn remove(self: &Rc<Self>, i: usize) {
        if i < self.steps.borrow().len() {
            self.steps.borrow_mut().remove(i);
            self.tell_changed();
            self.rebuild();
        }
    }

    /// Moves a step to another's place, and those between them along.
    fn move_step(self: &Rc<Self>, from: usize, to: usize) {
        {
            let mut steps = self.steps.borrow_mut();
            if from == to || from >= steps.len() || to >= steps.len() {
                return;
            }
            let step = steps.remove(from);
            steps.insert(to, step);
        }
        self.tell_changed();
        self.rebuild();
    }

    fn rebuild(self: &Rc<Self>) {
        while let Some(row) = self.list.first_child() {
            // The menu button is used again, so its row lets go of it first.
            if let Some(row) = row.downcast_ref::<gtk::ListBoxRow>() {
                row.set_child(None::<&gtk::Widget>);
            }
            self.list.remove(&row);
        }
        let steps = self.steps.borrow().clone();
        for (i, step) in steps.iter().enumerate() {
            self.list.append(&self.step_row(i, step, steps.len()));
        }
        self.add_menu.set_menu_model(Some(&self.add_menu_model()));
        let row = gtk::ListBoxRow::new();
        row.set_activatable(false);
        row.set_focusable(false);
        row.set_child(Some(&self.add_menu));
        self.list.append(&row);
    }

    /// A step: its number, what it does, its value, and what moves and removes it.
    fn step_row(self: &Rc<Self>, i: usize, step: &KeyStep, count: usize) -> gtk::ListBoxRow {
        let list_row = gtk::ListBoxRow::new();
        list_row.set_activatable(false);
        list_row.set_focusable(false);
        list_row.update_property(&[gtk::accessible::Property::Label(&format!("Step {}", i + 1))]);
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        row.add_css_class("settings-row");
        let number = gtk::Label::new(Some(&(i + 1).to_string()));
        number.add_css_class("dim-label");
        number.add_css_class("numeric");
        number.set_width_chars(2);
        number.set_xalign(1.0);
        row.append(&number);
        row.append(&gtk::Label::new(Some(verb(step))));
        let content = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        content.set_hexpand(true);
        content.set_valign(gtk::Align::Center);
        self.add_value(&content, i, step, count);
        row.append(&content);
        row.append(&self.more_button(i, count));
        row.append(&self.handle(i));
        list_row.set_child(Some(&row));

        // A step dropped on another takes its place.
        let target = gtk::DropTarget::new(glib::types::Type::I32, gdk::DragAction::MOVE);
        let editor = Rc::downgrade(self);
        target.connect_drop(move |_, value, _, _| {
            let Ok(from) = value.get::<i32>() else { return false };
            let editor = editor.clone();
            // Once the drag is over, as the rows are made again.
            glib::idle_add_local_once(move || {
                if let Some(editor) = editor.upgrade() {
                    editor.move_step(from as usize, i);
                }
            });
            true
        });
        list_row.add_controller(target);
        list_row
    }

    fn handle(&self, i: usize) -> gtk::Image {
        let handle = gtk::Image::from_icon_name("list-drag-handle-symbolic");
        handle.add_css_class("dim-label");
        handle.set_tooltip_text(Some("Drag to reorder"));
        handle.set_cursor_from_name(Some("grab"));
        let source = gtk::DragSource::new();
        source.set_actions(gdk::DragAction::MOVE);
        source.set_content(Some(&gdk::ContentProvider::for_value(&(i as i32).to_value())));
        handle.add_controller(source);
        handle
    }

    /// The same as dragging, from the keyboard too, and removing the step.
    fn more_button(self: &Rc<Self>, i: usize, count: usize) -> gtk::MenuButton {
        let group = gio::SimpleActionGroup::new();
        let menu = gio::Menu::new();
        let add = |label: &str, name: &str, run: Box<dyn Fn(&Rc<StepsEditor>)>| {
            menu.append(Some(label), Some(&format!("step.{name}")));
            let action = gio::SimpleAction::new(name, None);
            let editor = Rc::downgrade(self);
            let run: Rc<dyn Fn(&Rc<StepsEditor>)> = run.into();
            action.connect_activate(move |_, _| {
                let (editor, run) = (editor.clone(), Rc::clone(&run));
                // Once the menu has closed, as its row is made again.
                glib::idle_add_local_once(move || {
                    if let Some(editor) = editor.upgrade() {
                        run(&editor);
                    }
                });
            });
            group.add_action(&action);
        };
        if i > 0 {
            add("Move _Up", "up", Box::new(move |editor| editor.move_step(i, i - 1)));
        }
        if i + 1 < count {
            add("Move _Down", "down", Box::new(move |editor| editor.move_step(i, i + 1)));
        }
        add("_Remove", "remove", Box::new(move |editor| editor.remove(i)));
        let button = gtk::MenuButton::new();
        button.set_icon_name("view-more-symbolic");
        button.add_css_class("flat");
        button.set_valign(gtk::Align::Center);
        button.set_tooltip_text(Some("Move or Remove"));
        button.set_menu_model(Some(&menu));
        button.insert_action_group("step", Some(&group));
        button
    }

    /// What a step does it with, which clicking changes.
    fn add_value(self: &Rc<Self>, content: &gtk::Box, i: usize, step: &KeyStep, count: usize) {
        match step {
            KeyStep::Open(app) => {
                let icon = crate::ui::app_picker::app_icon(app, VALUE_ICON_SIZE);
                let button = value_button(Some(icon), &crate::ui::app_picker::app_name(app), "Choose Another App");
                let editor = Rc::clone(self);
                button.connect_clicked(move |_| editor.pick_app(Some(i)));
                content.append(&button);
            }
            KeyStep::Press(keys) => {
                let button = gtk::Button::new();
                button.set_child(Some(&keycaps(keys)));
                button.add_css_class("flat");
                button.set_tooltip_text(Some("Set Shortcut"));
                let editor = Rc::clone(self);
                button.connect_clicked(move |_| editor.record(Some(i)));
                content.append(&button);
            }
            // Several lines, for text like a signature. Each line break is typed as Enter. Under it,
            // what fills in variables like what's copied or the result of the command before it.
            KeyStep::Type(typed) => {
                let view = gtk::TextView::new();
                view.set_wrap_mode(gtk::WrapMode::WordChar);
                view.set_accepts_tab(true);
                view.set_left_margin(8);
                view.set_right_margin(8);
                view.set_top_margin(6);
                view.set_bottom_margin(6);
                // About three lines tall, so it reads as a box for several, and growing with them.
                view.set_size_request(-1, TYPE_BOX_HEIGHT);
                view.buffer().set_text(typed);
                let (variables, check, _) = crate::ui::variables_menu::variables_controls(
                    &view,
                    typed.variables,
                    crate::ui::variables_menu::VariablesFor::Typing,
                );
                variables.set_halign(gtk::Align::Start);
                let save: Rc<dyn Fn()> = {
                    let editor = Rc::clone(self);
                    let (view, check) = (view.clone(), check.clone());
                    Rc::new(move || {
                        let buffer = view.buffer();
                        let (start, end) = buffer.bounds();
                        let text = buffer.text(&start, &end, false).to_string();
                        editor.update(i, KeyStep::Type(TypedText::new(text, check.is_active())));
                    })
                };
                let saving = Rc::clone(&save);
                view.buffer().connect_changed(move |_| saving());
                check.connect_toggled(move |_| save());
                let frame = gtk::Frame::new(None);
                frame.set_child(Some(&view));
                let text_box = gtk::Box::new(gtk::Orientation::Vertical, 6);
                text_box.set_hexpand(true);
                text_box.append(&frame);
                text_box.append(&variables);
                content.append(&text_box);
                // Once it's on screen, which is when it can take the focus.
                if i + 1 == count && self.focus_new_text.take() {
                    gtk::glib::idle_add_local_once(move || {
                        view.grab_focus();
                    });
                }
            }
            // Written in a window of its own, and shown here on one line.
            KeyStep::Run(command) => {
                let button = value_button(None, &command_summary(command), "Edit Command");
                button.add_css_class("monospace");
                let editor = Rc::clone(self);
                button.connect_clicked(move |_| editor.edit_command(Some(i)));
                content.append(&button);
            }
            // The selected files or text, as two buttons, for the step after it.
            KeyStep::Copy(kind) => {
                let choices = gtk::Box::new(gtk::Orientation::Horizontal, 0);
                choices.add_css_class("linked");
                let files = gtk::ToggleButton::with_label("Selected Files");
                let text = gtk::ToggleButton::with_label("Selected Text");
                text.set_group(Some(&files));
                files.set_active(*kind == CopyKind::Files);
                text.set_active(*kind == CopyKind::Text);
                for (button, chosen) in [(&files, CopyKind::Files), (&text, CopyKind::Text)] {
                    let editor = Rc::clone(self);
                    button.connect_toggled(move |button| {
                        if button.is_active() {
                            editor.update(i, KeyStep::Copy(chosen));
                        }
                    });
                    choices.append(button);
                }
                content.append(&choices);
            }
            KeyStep::Paste => {
                let label = gtk::Label::new(Some("what was copied"));
                label.add_css_class("dim-label");
                content.append(&label);
            }
            KeyStep::Wait(millis) => {
                let spin = gtk::SpinButton::with_range(0.0, f64::from(MAX_WAIT_MILLIS) / 1000.0, WAIT_STEP_SECONDS);
                spin.set_digits(2);
                spin.set_value(f64::from(*millis) / 1000.0);
                let editor = Rc::clone(self);
                spin.connect_value_changed(move |spin| {
                    editor.update(i, KeyStep::Wait((spin.value() * 1000.0).round() as u32));
                });
                content.append(&spin);
                content.append(&gtk::Label::new(Some("s")));
            }
            // Made on macOS, where it runs. Here it's shown, to be kept or removed.
            KeyStep::AppleScript(script) => {
                let first = script.lines().next().unwrap_or_default();
                let label = gtk::Label::new(Some(&format!("{first} (only on macOS)")));
                label.set_xalign(0.0);
                label.set_ellipsize(gtk::pango::EllipsizeMode::End);
                label.add_css_class("dim-label");
                content.append(&label);
            }
            KeyStep::Action(action) => {
                let (icon, name) = match self.state.upgrade() {
                    Some(state_rc) => crate::ui::action_wheels::shown_action(&state_rc.borrow(), action),
                    None => (OPEN_ICON.to_string(), action.clone()),
                };
                let button = value_button(Some(gtk::Image::from_icon_name(&icon)), &name, "Choose Another Action");
                let editor = Rc::clone(self);
                button.connect_clicked(move |button| editor.choose_action(Some(i), button.upcast_ref()));
                content.append(&button);
            }
            KeyStep::Show(seconds) => {
                let spin = gtk::SpinButton::with_range(1.0, f64::from(MAX_SHOW_SECONDS), 1.0);
                spin.set_value(f64::from(*seconds));
                let editor = Rc::clone(self);
                spin.connect_value_changed(move |spin| editor.update(i, KeyStep::Show(spin.value_as_int() as u32)));
                content.append(&spin);
                content.append(&gtk::Label::new(Some("s")));
            }
        }
    }

    fn pick_app(self: &Rc<Self>, i: Option<usize>) {
        let editor = Rc::clone(self);
        crate::ui::app_picker::open_app_picker(&self.parent, &[], false, move |app| editor.set(i, KeyStep::Open(app)));
    }

    /// Asks for one of Gestos's actions, in a popover on the step's value, or for a new step on
    /// "Add Step…". One that's a shortcut or a command is that step itself.
    fn choose_action(self: &Rc<Self>, i: Option<usize>, anchor: &gtk::Widget) {
        let Some(state_rc) = self.state.upgrade() else { return };
        let editor = Rc::clone(self);
        crate::ui::action_wheels::choose_step(&state_rc, anchor, move |step| editor.set(i, step));
    }

    /// Leaves out the sentence over the steps, for a heading over the editor that says it.
    pub fn hide_intro(&self) {
        if let Some(intro) = self.widget.first_child() {
            intro.set_visible(false);
        }
    }

    /// Opens the window to write a step's command in, or a new one's, which is only added once it's
    /// set.
    fn edit_command(self: &Rc<Self>, i: Option<usize>) {
        let command = match i.and_then(|i| self.steps.borrow().get(i).cloned()) {
            Some(KeyStep::Run(command)) => command,
            _ => ShellCommand::default(),
        };
        let editor = Rc::clone(self);
        let on_set: Rc<dyn Fn(ShellCommand)> = Rc::new(move |command| editor.set(i, KeyStep::Run(command)));
        crate::ui::command_editor::open_command_editor(&self.parent, &command, on_set);
    }

    /// Asks for the keys of a step, or of a new one, with the recorder the other shortcuts use. A
    /// step without keys does nothing, so a new one is only added with keys, and clearing a
    /// step's keys removes it.
    fn record(self: &Rc<Self>, i: Option<usize>) {
        let entry = gtk::Entry::new();
        if let Some(KeyStep::Press(keys)) = i.and_then(|i| self.steps.borrow().get(i).cloned()) {
            entry.set_text(&keys);
        }
        let editor = Rc::clone(self);
        let recorded = entry.clone();
        let done: Rc<dyn Fn()> = Rc::new(move || {
            let keys = recorded.text().trim().to_string();
            match (i, keys.is_empty()) {
                (None, true) => {}
                (Some(i), true) => editor.remove(i),
                (i, false) => editor.set(i, KeyStep::Press(keys)),
            }
        });
        open_shortcut_recorder(&self.parent, "this step", &entry, None, done);
    }
}

/// A button that shows a step's value, and changes it.
fn value_button(icon: Option<gtk::Image>, text: &str, tooltip: &str) -> gtk::Button {
    let content = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    if let Some(icon) = icon {
        content.append(&icon);
    }
    let label = gtk::Label::new(Some(text));
    label.set_ellipsize(gtk::pango::EllipsizeMode::End);
    content.append(&label);
    let button = gtk::Button::new();
    button.set_child(Some(&content));
    button.set_tooltip_text(Some(tooltip));
    button
}

/// A command as it's shown on one line: itself, or for a longer script, which its first line says
/// little about, how many lines it has.
pub fn command_summary(script: &str) -> String {
    let lines: Vec<&str> = script.lines().filter(|line| !line.trim().is_empty()).collect();
    match lines.as_slice() {
        [] => String::new(),
        [line] => line.trim().to_string(),
        lines => format!("a script of {} lines", lines.len()),
    }
}

/// Keys as keycaps, like `Ctrl` `+` `L`, or a dimmed "None" before any are recorded.
pub fn keycaps(keys: &str) -> gtk::Box {
    let caps = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    caps.set_valign(gtk::Align::Center);
    let parts: Vec<&str> = keys.split('+').filter(|part| !part.trim().is_empty()).collect();
    if parts.is_empty() {
        let none = gtk::Label::new(Some("None"));
        none.set_opacity(0.5);
        caps.append(&none);
    }
    for (i, part) in parts.iter().enumerate() {
        if i > 0 {
            let plus = gtk::Label::new(Some("+"));
            plus.set_opacity(0.6);
            caps.append(&plus);
        }
        // As shortcuts' names write it.
        let part = if *part == "Control" { "Ctrl" } else { part };
        let cap = gtk::Label::new(Some(part));
        cap.add_css_class("keycap");
        caps.append(&cap);
    }
    caps
}

#[cfg(test)]
mod tests {
    use super::command_summary;

    #[test]
    fn a_long_command_is_summed_up() {
        assert_eq!(command_summary("firefox\n"), "firefox");
        assert_eq!(command_summary("echo a\n\necho b"), "a script of 2 lines");
        assert_eq!(command_summary(" "), "");
    }
}
