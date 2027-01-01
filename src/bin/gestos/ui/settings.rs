use adw::prelude::*;
use gtk::{gio, glib};
use gestos::config::Configuration;
use crate::ui::main_window::refresh_gesture_list;
use crate::ui::components::{show_error_dialog, show_confirm_dialog};
use gtk4 as gtk;
use std::rc::Rc;
use std::cell::RefCell;
use crate::state::AppState;
use crate::daemon::reload_daemon;
use crate::extension::{self, ExtensionStatus};
use crate::system::{follow_login, is_stopped_by_user};

/// Buttons pressed one after another start and stop the daemon in that order, not at once.
static CHANGING_DAEMON: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// A row's subtitle, which also says when a setting couldn't be changed.
#[derive(Clone)]
struct Subtitle(adw::ActionRow);

impl Subtitle {
    fn set_text(&self, text: &str) {
        self.0.set_subtitle(text);
    }
}

/// A row with a title, a subtitle under it, and a box at its end for its controls.
fn settings_row(title: &str, subtitle: &str) -> (adw::ActionRow, gtk::Box, Subtitle) {
    let row = adw::ActionRow::builder().title(title).subtitle(subtitle).build();
    let controls = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    controls.set_valign(gtk::Align::Center);
    row.add_suffix(&controls);
    let subtitle = Subtitle(row.clone());
    (row, controls, subtitle)
}

/// A titled group of rows, as GNOME's settings pages have them.
fn append_section(page: &adw::PreferencesPage, title: &str) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder().title(title).build();
    page.add(&group);
    group
}

fn settings_switch(label: &str) -> gtk::Switch {
    let switch = gtk::Switch::new();
    switch.set_valign(gtk::Align::Center);
    switch.update_property(&[gtk::accessible::Property::Label(label)]);
    switch
}

/// Whether what the extension does can be set: it's there to do it.
fn extension_settings_usable(status: &ExtensionStatus) -> bool {
    matches!(status, ExtensionStatus::Running | ExtensionStatus::Outdated(_))
}

/// Gestures start at login while they're on. A desktop that only starts them from its own config
/// file gets the line to add there.
fn append_autostart_row(list: &adw::PreferencesGroup) {
    let Some((desktop, config_file, line)) =
        gestos::config::manual_autostart_for(gestos::config::get_environment_suffix())
    else {
        return;
    };
    let (row, row_box, _) = settings_row(
        "Start When I Log In",
        &format!("{desktop} only starts gestures from its own settings. Add this line to {config_file}:"),
    );
    let config_line = gtk::Label::new(Some(line));
    config_line.add_css_class("monospace");
    config_line.set_selectable(true);
    row_box.append(&config_line);
    list.add(&row);
}

/// The mouse buttons gestures can be drawn with, numbered as in `gestosd --button`.
pub const DRAW_BUTTONS: [(&str, i32); 4] = [("Right", 3), ("Middle", 2), ("Back", 8), ("Forward", 9)];
pub const DEFAULT_DRAW_BUTTON: i32 = 3;

/// Which mouse button draws gestures, or "Off", which stops them, at login too, until a button is
/// picked again. The daemon only picks the button as it starts, so a change restarts gestures if
/// they're on.
fn append_button_row(
    state_rc: &Rc<RefCell<AppState>>,
    list: &adw::PreferencesGroup,
    dialog: &gtk::Window,
    right_only: Vec<gtk::Widget>,
) {
    let (row, row_box, subtitle) =
        settings_row("Mouse Gestures", "");
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    buttons.add_css_class("linked");
    buttons.set_valign(gtk::Align::Center);
    let current = state_rc.borrow().config.button.unwrap_or(DEFAULT_DRAW_BUTTON);
    let off = gtk::ToggleButton::with_label("Off");
    off.set_active(is_stopped_by_user());
    {
        let state_rc = Rc::clone(state_rc);
        let subtitle = subtitle.clone();
        let right_only = right_only.clone();
        off.connect_toggled(move |off| {
            if !off.is_active() {
                return;
            }
            for widget in &right_only {
                widget.set_sensitive(false);
            }
            let conn = state_rc.borrow().dbus_conn.clone();
            // Stopping waits for the daemon to end, which would freeze the window.
            let stopped = gio::spawn_blocking(move || {
                let _one_at_a_time = CHANGING_DAEMON.lock().unwrap_or_else(|e| e.into_inner());
                crate::daemon::turn_off(conn.as_ref())
            });
            let subtitle = subtitle.clone();
            glib::spawn_future_local(async move {
                let _ = stopped.await;
                if let Err(e) = follow_login(false) {
                    subtitle.set_text(&format!("Could not change whether gestures start at login: {e}"));
                }
            });
        });
    }
    buttons.append(&off);
    let mut first: Option<gtk::ToggleButton> = Some(off.clone());
    for (label, button) in DRAW_BUTTONS {
        let toggle = gtk::ToggleButton::with_label(label);
        toggle.set_group(first.as_ref());
        toggle.set_active(!is_stopped_by_user() && button == current);
        let state_rc = Rc::clone(state_rc);
        let dialog = dialog.clone();
        let subtitle = subtitle.clone();
        let right_only = right_only.clone();
        toggle.connect_toggled(move |toggle| {
            if !toggle.is_active() {
                return;
            }
            for widget in &right_only {
                widget.set_sensitive(button == DEFAULT_DRAW_BUTTON);
            }
            let mut state = state_rc.borrow_mut();
            let picked = (button != DEFAULT_DRAW_BUTTON).then_some(button);
            let turning_on = is_stopped_by_user();
            if state.config.button == picked && !turning_on {
                return;
            }
            state.config.button = picked;
            if let Err(e) = state.config.save_to_file() {
                subtitle.set_text(&format!("Could not change this setting: {e}"));
                return;
            }
            let conn = state.dbus_conn.clone();
            drop(state);
            // From "Off", gestures start, at login too. Starting and stopping wait for the
            // daemon, which would freeze the window, so they're done on another thread.
            let changed = gio::spawn_blocking(move || {
                let _one_at_a_time = CHANGING_DAEMON.lock().unwrap_or_else(|e| e.into_inner());
                if turning_on {
                    crate::daemon::turn_on(conn.as_ref())
                } else if crate::daemon::is_daemon_running(conn.as_ref()) {
                    crate::daemon::stop_daemon(conn.as_ref());
                    crate::daemon::start_daemon(conn.as_ref())
                } else {
                    Ok(())
                }
            });
            let (dialog, subtitle) = (dialog.clone(), subtitle.clone());
            glib::spawn_future_local(async move {
                let result = changed.await.unwrap_or_else(|_| Err("The operation stopped unexpectedly.".to_string()));
                if let Err(e) = result {
                    show_error_dialog(&dialog, &e);
                }
                if turning_on {
                    if let Err(e) = follow_login(true) {
                        subtitle.set_text(&format!("Could not change whether gestures start at login: {e}"));
                    }
                }
            });
        });
        first.get_or_insert(toggle.clone());
        buttons.append(&toggle);
    }
    row_box.append(&buttons);
    list.add(&row);
}


/// Makes `button` the one gestures are drawn with, as "Mouse Button" in Settings does, and turns
/// gestures on if they're off. What goes wrong is said over `parent`.
pub fn choose_draw_button(state_rc: &Rc<RefCell<AppState>>, parent: &gtk::Window, button: i32) {
    let mut state = state_rc.borrow_mut();
    let picked = (button != DEFAULT_DRAW_BUTTON).then_some(button);
    let turning_on = is_stopped_by_user();
    if state.config.button == picked && !turning_on {
        return;
    }
    state.config.button = picked;
    if let Err(e) = state.config.save_to_file() {
        show_error_dialog(parent, &format!("Could not change this setting: {e}"));
        return;
    }
    let conn = state.dbus_conn.clone();
    drop(state);
    let changed = gio::spawn_blocking(move || {
        let _one_at_a_time = CHANGING_DAEMON.lock().unwrap_or_else(|e| e.into_inner());
        if turning_on {
            crate::daemon::turn_on(conn.as_ref())
        } else if crate::daemon::is_daemon_running(conn.as_ref()) {
            crate::daemon::stop_daemon(conn.as_ref());
            crate::daemon::start_daemon(conn.as_ref())
        } else {
            Ok(())
        }
    });
    let parent = parent.clone();
    glib::spawn_future_local(async move {
        let result = changed.await.unwrap_or_else(|_| Err("The operation stopped unexpectedly.".to_string()));
        if let Err(e) = result {
            show_error_dialog(&parent, &e);
        }
        if turning_on {
            if let Err(e) = follow_login(true) {
                show_error_dialog(&parent, &format!("Could not change whether gestures start at login: {e}"));
            }
        }
    });
}

/// Clicking left while holding right shows the overview, as on a Mac. Only desktops with an
/// overview have it, and it only works while the right button draws.
fn overview_click_row(state_rc: &Rc<RefCell<AppState>>) -> Option<(adw::ActionRow, gtk::Switch)> {
    if !matches!(gestos::config::get_environment_suffix(), Some("gnome" | "kde")) {
        return None;
    }
    Some(right_button_switch_row(
        state_rc,
        "Show Overview With Both Buttons",
        "Hold right, then click left",
        |config| &mut config.overview_click,
    ))
}

/// Dragging with the middle button held moves the window under the pointer, and scrolling resizes
/// it. The extension moves and resizes it, and the middle button is only held back from apps while
/// the right button draws, as the mouse is only grabbed then.
fn middle_button_windows_row(state_rc: &Rc<RefCell<AppState>>) -> (adw::ActionRow, gtk::Switch) {
    right_button_switch_row(
        state_rc,
        "Control Windows With the Middle Button",
        "Hold it and drag to move, or scroll to resize",
        |config| &mut config.middle_button_windows,
    )
}

/// GNOME's own setting for pasting the selected text with a middle click, as GNOME Tweaks has it.
fn middle_click_paste_row() -> Option<adw::ActionRow> {
    const SCHEMA: &str = "org.gnome.desktop.interface";
    const KEY: &str = "gtk-enable-primary-paste";
    gio::SettingsSchemaSource::default()?.lookup(SCHEMA, true).filter(|schema| schema.has_key(KEY))?;
    let settings = gio::Settings::new(SCHEMA);
    let title = "Allow Middle Click Paste";
    let (row, row_box, _) = settings_row(title, "");
    let switch = settings_switch(title);
    settings.bind(KEY, &switch, "active").build();
    // The binding needs the settings for as long as the switch is there.
    switch.connect_destroy(move |_| {
        let _ = &settings;
    });
    row_box.append(&switch);
    Some(row)
}

/// A switch for a setting of the daemon's that only works while the right button draws.
fn right_button_switch_row(
    state_rc: &Rc<RefCell<AppState>>,
    title: &'static str,
    description: &'static str,
    setting: fn(&mut gestos::config::Configuration) -> &mut bool,
) -> (adw::ActionRow, gtk::Switch) {
    let (row, row_box, subtitle) = settings_row(title, description);
    let switch = settings_switch(title);
    {
        let mut state = state_rc.borrow_mut();
        switch.set_active(*setting(&mut state.config));
        switch.set_sensitive(state.config.button.unwrap_or(DEFAULT_DRAW_BUTTON) == DEFAULT_DRAW_BUTTON);
    }
    let state_rc = Rc::clone(state_rc);
    switch.connect_state_set(move |switch, enabled| {
        let mut state = state_rc.borrow_mut();
        *setting(&mut state.config) = enabled;
        if let Err(e) = state.config.save_to_file() {
            *setting(&mut state.config) = !enabled;
            subtitle.set_text(&format!("Could not change this setting: {e}"));
            return glib::Propagation::Stop;
        }
        subtitle.set_text(description);
        let parent = switch.root().and_downcast::<gtk::Window>();
        reload_daemon(state.dbus_conn.as_ref(), parent.as_ref());
        glib::Propagation::Proceed
    });
    row_box.append(&switch);
    (row, switch)
}

/// How a gesture's path looks on GNOME, as the extension draws it, or "Off", chosen as the mouse
/// button is.
fn path_style_buttons(settings: Option<&gio::Settings>) -> gtk::Box {
    const STYLES: [(&str, &str); 3] = [("Line", "line"), ("Fire", "fire"), ("Magic Powder", "powder")];
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    buttons.add_css_class("linked");
    buttons.set_valign(gtk::Align::Center);
    let shown = settings.map_or(true, |settings| settings.boolean("show-gesture-path"));
    let current = settings.map(|settings| settings.string("gesture-path-style"));
    let off = gtk::ToggleButton::with_label("Off");
    off.set_active(!shown);
    if let Some(settings) = settings {
        let settings = settings.clone();
        off.connect_toggled(move |off| {
            if off.is_active() {
                let _ = settings.set_boolean("show-gesture-path", false);
            }
        });
    }
    buttons.append(&off);
    for (label, style) in STYLES {
        let toggle = gtk::ToggleButton::with_label(label);
        toggle.set_group(Some(&off));
        toggle.set_active(shown && current.as_deref().unwrap_or("line") == style);
        if let Some(settings) = settings {
            let settings = settings.clone();
            toggle.connect_toggled(move |toggle| {
                if toggle.is_active() {
                    let _ = settings.set_string("gesture-path-style", style);
                    let _ = settings.set_boolean("show-gesture-path", true);
                }
            });
        }
        buttons.append(&toggle);
    }
    buttons
}

/// "Off" and "Tile Automatically", side by side, for the extension's tile-automatically key.
fn automatic_tiling_buttons(settings: Option<&gio::Settings>) -> gtk::Box {
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    buttons.add_css_class("linked");
    buttons.set_valign(gtk::Align::Center);
    let automatic = settings.is_some_and(|settings| settings.boolean("tile-automatically"));
    let off = gtk::ToggleButton::with_label("Off");
    let on = gtk::ToggleButton::with_label("Tile Automatically");
    on.set_group(Some(&off));
    off.set_active(!automatic);
    on.set_active(automatic);
    if let Some(settings) = settings {
        let settings = settings.clone();
        on.connect_toggled(move |on| {
            let _ = settings.set_boolean("tile-automatically", on.is_active());
        });
    }
    buttons.append(&off);
    buttons.append(&on);
    buttons
}

/// "Target App": whether a gesture's action applies to the active app, or to the app whose window
/// is under the pointer where the gesture starts, which is made active first. On GNOME, where the
/// extension knows that window.
fn target_app_row(state_rc: &Rc<RefCell<AppState>>) -> adw::ActionRow {
    let (row, row_box, subtitle) = settings_row("Target App", "");
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    buttons.add_css_class("linked");
    buttons.set_valign(gtk::Align::Center);
    let active = gtk::ToggleButton::with_label("Active App");
    let under = gtk::ToggleButton::with_label("App Under Pointer");
    under.set_group(Some(&active));
    let on = state_rc.borrow().config.act_on_window_under_pointer;
    active.set_active(!on);
    under.set_active(on);
    let state_rc = Rc::clone(state_rc);
    under.connect_toggled(move |under| {
        let on = under.is_active();
        let mut state = state_rc.borrow_mut();
        if state.config.act_on_window_under_pointer == on {
            return;
        }
        state.config.act_on_window_under_pointer = on;
        if let Err(e) = state.config.save_to_file() {
            state.config.act_on_window_under_pointer = !on;
            subtitle.set_text(&format!("Could not change this setting: {e}"));
            return;
        }
        subtitle.set_text("");
        let parent = under.root().and_downcast::<gtk::Window>();
        reload_daemon(state.dbus_conn.as_ref(), parent.as_ref());
    });
    buttons.append(&active);
    buttons.append(&under);
    row_box.append(&buttons);
    row
}

/// Buttons side by side, of which one is on, as the mouse button is chosen.
fn linked_buttons(labels: &[&str], current: usize) -> (gtk::Box, Vec<gtk::ToggleButton>) {
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    buttons.add_css_class("linked");
    buttons.set_valign(gtk::Align::Center);
    let toggles: Vec<gtk::ToggleButton> = labels.iter().map(|label| gtk::ToggleButton::with_label(label)).collect();
    for (index, toggle) in toggles.iter().enumerate() {
        toggle.set_group(toggles.first().filter(|_| index > 0));
        toggle.set_active(index == current);
        buttons.append(toggle);
    }
    (buttons, toggles)
}

/// Changes how action wheels work, saves it, and has the daemon follow it. Whether it was saved.
fn change_wheels(
    state_rc: &Rc<RefCell<AppState>>,
    toggle: &gtk::ToggleButton,
    subtitle: &Subtitle,
    change: impl FnOnce(&mut gestos::action_wheels::WheelSettings),
) -> bool {
    let mut state = state_rc.borrow_mut();
    let before = state.config.action_wheels.clone();
    change(&mut state.config.action_wheels);
    if let Err(e) = state.config.save_to_file() {
        state.config.action_wheels = before;
        subtitle.set_text(&format!("Could not change this setting: {e}"));
        return false;
    }
    let parent = toggle.root().and_downcast::<gtk::Window>();
    reload_daemon(state.dbus_conn.as_ref(), parent.as_ref());
    true
}

/// "Selection Mode": whether an action wheel's action runs with a click, or as the pointer goes
/// past the wheel's edge. The timeout is only for the second.
fn selection_mode_row(state_rc: &Rc<RefCell<AppState>>, timeout_row: &adw::ActionRow) -> adw::ActionRow {
    let describe = |swipe: bool| {
        if swipe { "Move past the edge of the wheel to run an action" } else { "Move toward an action and click to run it" }
    };
    let swipe = state_rc.borrow().config.action_wheels.swipe;
    let (row, row_box, subtitle) = settings_row("Selection Mode", describe(swipe));
    let (buttons, toggles) = linked_buttons(&["Click", "Swipe"], usize::from(swipe));
    timeout_row.set_sensitive(swipe);
    let timeout_row = timeout_row.clone();
    let state_rc = Rc::clone(state_rc);
    toggles[1].connect_toggled(move |toggle| {
        let swipe = toggle.is_active();
        if change_wheels(&state_rc, toggle, &subtitle, |wheels| wheels.swipe = swipe) {
            subtitle.set_text(describe(swipe));
            timeout_row.set_sensitive(swipe);
        }
    });
    row_box.append(&buttons);
    row
}

/// "Swipe Timeout": how long an action wheel stays open with Swipe.
fn swipe_timeout_row(state_rc: &Rc<RefCell<AppState>>) -> adw::ActionRow {
    use gestos::action_wheels::SwipeTimeout;
    const DESCRIPTION: &str = "The wheel closes if you do not choose an action";
    let (row, row_box, subtitle) = settings_row("Swipe Timeout", DESCRIPTION);
    let current = state_rc.borrow().config.action_wheels.swipe_timeout;
    let place = SwipeTimeout::ALL.iter().position(|timeout| *timeout == current).unwrap_or(0);
    let (buttons, toggles) = linked_buttons(&SwipeTimeout::ALL.map(SwipeTimeout::name), place);
    for (timeout, toggle) in SwipeTimeout::ALL.into_iter().zip(&toggles) {
        let (state_rc, subtitle) = (Rc::clone(state_rc), subtitle.clone());
        toggle.connect_toggled(move |toggle| {
            if toggle.is_active() && change_wheels(&state_rc, toggle, &subtitle, |wheels| wheels.swipe_timeout = timeout) {
                subtitle.set_text(DESCRIPTION);
            }
        });
    }
    row_box.append(&buttons);
    row
}

/// On X11 and KDE, Gestos draws gestures' paths itself, as its configuration says.
fn daemon_path_row(state_rc: &Rc<RefCell<AppState>>) -> adw::ActionRow {
    let title = "Show Gesture Path";
    let description = "";
    let (row, row_box, subtitle) = settings_row(title, description);
    let switch = settings_switch(title);
    switch.set_active(state_rc.borrow().config.show_path);
    let state_rc = Rc::clone(state_rc);
    switch.connect_state_set(move |switch, enabled| {
        let mut state = state_rc.borrow_mut();
        state.config.show_path = enabled;
        if let Err(e) = state.config.save_to_file() {
            state.config.show_path = !enabled;
            subtitle.set_text(&format!("Could not change this setting: {e}"));
            return glib::Propagation::Stop;
        }
        subtitle.set_text(description);
        let parent = switch.root().and_downcast::<gtk::Window>();
        reload_daemon(state.dbus_conn.as_ref(), parent.as_ref());
        glib::Propagation::Proceed
    });
    row_box.append(&switch);
    row
}

/// The extension's status, with a switch for it. The rows for what it does follow it, as they
/// can only be changed while it runs.
fn append_extension_row(
    state_rc: &Rc<RefCell<AppState>>,
    list: &adw::PreferencesGroup,
    needs_extension: Vec<adw::PreferencesRow>,
) {
    let status = state_rc.borrow().extension_status.clone();
    for row in &needs_extension {
        row.set_sensitive(extension_settings_usable(&status));
    }
    let (status_row, status_box, status_subtitle) =
        // Named as GNOME's Extensions app lists it.
        settings_row("Gestos", &status.description());
    if status.can_switch() {
        let switch = settings_switch("Gestos GNOME extension");
        switch.set_active(status != ExtensionStatus::Off);
        let state_switch = Rc::clone(state_rc);
        switch.connect_state_set(move |_, enabled| {
            let conn = state_switch.borrow().dbus_conn.clone();
            let Some(conn) = conn else {
                status_subtitle.set_text("Could not change this setting: no session bus");
                return glib::Propagation::Stop;
            };
            if let Err(e) = extension::set_enabled(&conn, enabled) {
                status_subtitle.set_text(&format!("Could not change this setting: {e}"));
                return glib::Propagation::Stop;
            }
            // GNOME takes a moment to start or stop it.
            let state_after = Rc::clone(&state_switch);
            let subtitle = status_subtitle.clone();
            let needs_extension = needs_extension.clone();
            glib::timeout_add_local_once(std::time::Duration::from_millis(500), move || {
                crate::ui::main_window::refresh_extension_status(&state_after);
                let status = state_after.borrow().extension_status.clone();
                subtitle.set_text(&status.description());
                for row in &needs_extension {
                    row.set_sensitive(extension_settings_usable(&status));
                }
            });
            glib::Propagation::Proceed
        });
        status_box.append(&switch);
    }
    list.add(&status_row);
}

/// The actions made of templates, each with a switch to offer it or not, and a way to save it to
/// a file. Imported ones are the user's own, and can be removed; one with the ID of an action that
/// came with Gestos takes its place.
pub fn actions_page(state_rc: &Rc<RefCell<AppState>>, dialog: &gtk::Window) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::builder().title("Custom Actions").icon_name("system-run-symbolic").build();
    let group = adw::PreferencesGroup::builder().title("Custom Actions").build();
    let import = gtk::Button::with_mnemonic("_Import…");
    import.set_valign(gtk::Align::Center);
    group.set_header_suffix(Some(&import));
    page.add(&group);
    let rows: Rc<RefCell<Vec<adw::ActionRow>>> = Rc::default();
    let fill: Rc<dyn Fn()> = {
        let state_rc = Rc::downgrade(state_rc);
        let group = group.clone();
        let dialog = dialog.clone();
        let rows = Rc::clone(&rows);
        // Filled again after each import or removal, as the list changes.
        // Weak, as the rows it makes hold it, and the import button keeps it.
        let fill_cell: Rc<RefCell<std::rc::Weak<dyn Fn()>>> = Rc::new(RefCell::new(std::rc::Weak::<Box<dyn Fn()>>::new()));
        let fill_again = Rc::clone(&fill_cell);
        let fill: Rc<dyn Fn()> = Rc::new(move || {
            let Some(state_rc) = state_rc.upgrade() else { return };
            for row in rows.borrow_mut().drain(..) {
                group.remove(&row);
            }
            let refill = fill_again.borrow().upgrade();
            for listed in gestos::action_templates::list() {
                let row = action_template_row(&state_rc, &dialog, &listed, refill.clone());
                group.add(&row);
                rows.borrow_mut().push(row);
            }
        });
        *fill_cell.borrow_mut() = Rc::downgrade(&fill);
        fill
    };
    fill();
    let state_import = Rc::downgrade(state_rc);
    let dialog_import = dialog.clone();
    import.connect_clicked(move |_| {
        if let Some(state_rc) = state_import.upgrade() {
            import_action_template(&state_rc, &dialog_import, Rc::clone(&fill));
        }
    });
    page
}

/// A row of a settings section with a list of apps under it, each with a button that removes it,
/// and one that adds one. The names are said under the title while the list is closed.
fn apps_row(
    title: &str,
    dialog: &gtk::Window,
    custom_apps: bool,
    apps: Rc<dyn Fn() -> Vec<String>>,
    set: Rc<dyn Fn(&str, bool)>,
) -> adw::ExpanderRow {
    let expander = adw::ExpanderRow::builder().title(title).build();
    let add = gtk::Button::with_mnemonic("_Add App…");
    add.set_valign(gtk::Align::Center);
    #[allow(deprecated)]
    expander.add_action(&add);
    let rows: Rc<RefCell<Vec<adw::ActionRow>>> = Rc::default();
    // Filled again after each change. Weak, as the rows it makes hold it, and the button keeps it.
    let fill_cell: Rc<RefCell<std::rc::Weak<dyn Fn()>>> = Rc::new(RefCell::new(std::rc::Weak::<Box<dyn Fn()>>::new()));
    let fill: Rc<dyn Fn()> = {
        let expander = expander.downgrade();
        let rows = Rc::clone(&rows);
        let fill_again = Rc::clone(&fill_cell);
        let (apps, set) = (Rc::clone(&apps), Rc::clone(&set));
        Rc::new(move || {
            let Some(expander) = expander.upgrade() else { return };
            for row in rows.borrow_mut().drain(..) {
                expander.remove(&row);
            }
            let listed = apps();
            expander.set_subtitle(&glib::markup_escape_text(&crate::ui::app_picker::apps_named(&listed)));
            for app in listed {
                let row = adw::ActionRow::builder()
                    .title(glib::markup_escape_text(&crate::ui::app_picker::app_name(&app)).as_str())
                    .build();
                row.add_prefix(&crate::ui::app_picker::app_icon(&app, 32));
                let remove = gtk::Button::from_icon_name("list-remove-symbolic");
                remove.set_tooltip_text(Some("Remove"));
                remove.update_property(&[gtk::accessible::Property::Label("Remove")]);
                remove.add_css_class("flat");
                remove.set_valign(gtk::Align::Center);
                let set = Rc::clone(&set);
                let refill = fill_again.borrow().upgrade();
                remove.connect_clicked(move |_| {
                    set(&app, false);
                    if let Some(refill) = &refill {
                        refill();
                    }
                });
                row.add_suffix(&remove);
                expander.add_row(&row);
                rows.borrow_mut().push(row);
            }
        })
    };
    *fill_cell.borrow_mut() = Rc::downgrade(&fill);
    fill();
    let dialog_add = dialog.clone();
    let expander_add = expander.downgrade();
    add.connect_clicked(move |_| {
        let (set, fill, expander) = (Rc::clone(&set), Rc::clone(&fill), expander_add.clone());
        crate::ui::app_picker::open_app_picker(&dialog_add, &apps(), custom_apps, move |app| {
            set(&app, true);
            fill();
            // The app added is shown.
            if let Some(expander) = expander.upgrade() {
                expander.set_expanded(true);
            }
        });
    });
    expander
}

/// An input device that can draw gestures, as its row shows it.
#[derive(Clone, PartialEq)]
struct ListedDevice {
    id: String,
    name: String,
    pointer: gestos::mice::Pointer,
    on: bool,
    /// X11 was told to leave it alone, so it can't be turned on here.
    off_in_x11: bool,
}

/// The input devices that can draw gestures with the button picked. Two of the same model are
/// one, as they're turned on and off together.
fn listed_devices(config: &Configuration, choices: &gestos::mice::Choices) -> Vec<ListedDevice> {
    use gestos::mice::Verdict;
    let button = config.button.and_then(gestos::uinput::trigger_button_code);
    let button = button.or(gestos::uinput::trigger_button_code(3)).unwrap_or_default();
    let mut devices: Vec<ListedDevice> = Vec::new();
    for node in gestos::mice::survey_now(button, choices) {
        let Some(pointer) = node.pointer else { continue };
        let off_in_x11 = node.verdict == Verdict::OffInX11;
        // One that isn't ready yet is about to be used.
        let on = matches!(node.verdict, Verdict::Used | Verdict::NotReady);
        match devices.iter_mut().find(|device| device.id == node.id) {
            Some(device) => {
                device.on |= on;
                device.off_in_x11 &= off_in_x11;
            }
            None => devices.push(ListedDevice { id: node.id, name: node.name, pointer, on, off_in_x11 }),
        }
    }
    devices
}

/// What a device is, and what to know before turning it on.
fn device_subtitle(device: &ListedDevice) -> &'static str {
    use gestos::mice::Pointer;
    match device.pointer {
        _ if device.off_in_x11 => "Disabled in X11",
        Pointer::Mouse => "Mouse",
        Pointer::Touchpad => "Touchpad. Its multitouch does not work while this is on",
        Pointer::Tablet => "Tablet",
        Pointer::VirtualMachine => "Virtual machine pointer",
    }
}

/// The devices that draw gestures, each with a switch. Follows devices as they come and go.
fn devices_row(state_rc: &Rc<RefCell<AppState>>) -> adw::ExpanderRow {
    let expander = adw::ExpanderRow::builder().title("Devices").build();
    let shown: Rc<RefCell<Vec<ListedDevice>>> = Rc::default();
    let rows: Rc<RefCell<Vec<adw::ActionRow>>> = Rc::default();
    let subtitle = |devices: &[ListedDevice]| {
        let on: Vec<&str> = devices.iter().filter(|device| device.on).map(|device| device.name.as_str()).collect();
        glib::markup_escape_text(&if on.is_empty() { "None".to_string() } else { on.join(", ") })
    };
    let fill: Rc<dyn Fn()> = {
        let (expander, state_rc) = (expander.downgrade(), Rc::downgrade(state_rc));
        Rc::new(move || {
            let (Some(expander), Some(state_rc)) = (expander.upgrade(), state_rc.upgrade()) else { return };
            // Busy only while something else is saved. The next change to the devices fills it.
            let Ok(state) = state_rc.try_borrow() else { return };
            let devices = listed_devices(&state.config, &state.config.devices);
            drop(state);
            if *shown.borrow() == devices && !rows.borrow().is_empty() {
                return;
            }
            for row in rows.borrow_mut().drain(..) {
                expander.remove(&row);
            }
            expander.set_subtitle(&subtitle(&devices));
            for device in &devices {
                let row = adw::ActionRow::builder()
                    .title(glib::markup_escape_text(&device.name).as_str())
                    .subtitle(device_subtitle(device))
                    .sensitive(!device.off_in_x11)
                    .build();
                let switch = settings_switch(&device.name);
                switch.set_active(device.on);
                let (id, state_rc) = (device.id.clone(), Rc::downgrade(&state_rc));
                let (shown, expander_switch) = (Rc::clone(&shown), expander.downgrade());
                switch.connect_state_set(move |_, on| {
                    let Some(state_rc) = state_rc.upgrade() else { return glib::Propagation::Proceed };
                    // Only a choice other than what Gestos would do by itself is kept.
                    let by_itself = {
                        let config = &state_rc.borrow().config;
                        let mut others = config.devices.clone();
                        others.remove(&id);
                        listed_devices(config, &others).iter().any(|device| device.id == id && device.on)
                    };
                    let choice = (on != by_itself).then_some(on);
                    if !crate::ui::main_window::set_device_choice(&state_rc, &id, choice) {
                        return glib::Propagation::Stop;
                    }
                    let mut shown = shown.borrow_mut();
                    if let Some(device) = shown.iter_mut().find(|device| device.id == id) {
                        device.on = on;
                    }
                    if let Some(expander) = expander_switch.upgrade() {
                        expander.set_subtitle(&subtitle(&shown));
                    }
                    glib::Propagation::Proceed
                });
                row.add_suffix(&switch);
                row.set_activatable_widget(Some(&switch));
                expander.add_row(&row);
                rows.borrow_mut().push(row);
            }
            *shown.borrow_mut() = devices;
        })
    };
    fill();
    let inputs = gio::File::for_path("/dev/input");
    if let Ok(monitor) = inputs.monitor_directory(gio::FileMonitorFlags::NONE, gio::Cancellable::NONE) {
        monitor.connect_changed(move |_, _, _, _| fill());
        // It's watched for as long as the row is there.
        expander.connect_destroy(move |_| {
            monitor.cancel();
        });
    }
    expander
}

/// The apps where gestures are disabled while they're in focus.
fn paused_apps_row(state_rc: &Rc<RefCell<AppState>>, dialog: &gtk::Window) -> adw::ExpanderRow {
    let state_apps = Rc::downgrade(state_rc);
    let state_set = Rc::downgrade(state_rc);
    apps_row(
        "Disable Gestures In",
        dialog,
        true,
        Rc::new(move || state_apps.upgrade().map(|s| s.borrow().config.gestures_paused.clone()).unwrap_or_default()),
        Rc::new(move |app, paused| {
            if let Some(state_rc) = state_set.upgrade() {
                crate::ui::main_window::set_gestures_paused(&state_rc, app, paused);
            }
        }),
    )
}

/// The apps whose windows tiling never minimizes for lack of room, as the extension keeps them.
/// Only installed apps, as the extension knows windows by their app's ID.
fn never_minimized_row(settings: &gio::Settings, dialog: &gtk::Window) -> adw::ExpanderRow {
    const KEY: &str = "never-minimized-apps";
    let settings_apps = settings.clone();
    let settings_set = settings.clone();
    apps_row(
        "Never Minimize",
        dialog,
        false,
        Rc::new(move || settings_apps.strv(KEY).iter().map(|app| app.to_string()).collect()),
        Rc::new(move |app, kept| {
            let mut apps: Vec<String> = settings_set.strv(KEY).iter().map(|app| app.to_string()).collect();
            apps.retain(|listed| listed != app);
            if kept {
                apps.push(app.to_string());
            }
            let _ = settings_set.set_strv(KEY, apps.iter().map(String::as_str).collect::<Vec<_>>());
        }),
    )
}

/// An action's row: its name and description, a button to export it, one to remove it if it's
/// the user's own, and a switch to offer it or not.
fn action_template_row(
    state_rc: &Rc<RefCell<AppState>>,
    dialog: &gtk::Window,
    listed: &gestos::action_templates::Listed,
    refill: Option<Rc<dyn Fn()>>,
) -> adw::ActionRow {
    let template = &listed.template;
    let row = adw::ActionRow::builder()
        .title(glib::markup_escape_text(&template.name).as_str())
        .subtitle(glib::markup_escape_text(&template.description).as_str())
        .build();
    if let Some(icon) = &template.icon {
        row.add_prefix(&gtk::Image::from_icon_name(icon));
    }

    let export = gtk::Button::from_icon_name("document-save-symbolic");
    export.set_tooltip_text(Some("Export…"));
    export.update_property(&[gtk::accessible::Property::Label("Export…")]);
    export.add_css_class("flat");
    export.set_valign(gtk::Align::Center);
    let text = listed.text.clone();
    let id = template.id.clone();
    let dialog_export = dialog.clone();
    export.connect_clicked(move |_| {
        let chooser = gtk::FileChooserNative::new(
            Some("Export Action"),
            Some(&dialog_export),
            gtk::FileChooserAction::Save,
            Some("_Export"),
            Some("_Cancel"),
        );
        chooser.set_current_name(&format!("{id}.yaml"));
        let text = text.clone();
        let parent = dialog_export.clone();
        chooser.connect_response(move |chooser, response| {
            if response == gtk::ResponseType::Accept {
                if let Some(to) = chooser.file().and_then(|file| file.path()) {
                    match std::fs::write(&to, &text) {
                        Ok(()) => open_in_text_editor(&parent, &to, "Action Exported"),
                        Err(e) => show_error_dialog(&parent, &format!("Couldn't export the action: {e}")),
                    }
                }
            }
            chooser.destroy();
        });
        show_until_answered(chooser);
    });
    row.add_suffix(&export);

    if listed.own {
        let remove = gtk::Button::from_icon_name("user-trash-symbolic");
        remove.set_tooltip_text(Some("Remove"));
        remove.update_property(&[gtk::accessible::Property::Label("Remove")]);
        remove.add_css_class("flat");
        remove.set_valign(gtk::Align::Center);
        let (id, name, replaces) = (template.id.clone(), template.name.clone(), listed.replaces);
        let state_remove = Rc::downgrade(state_rc);
        let dialog_remove = dialog.clone();
        remove.connect_clicked(move |_| {
            let message = if replaces {
                "The action that came with Gestos is offered again in its place."
            } else {
                "Gestures made with it stop working."
            };
            let (id, state_remove, parent, refill) =
                (id.clone(), state_remove.clone(), dialog_remove.clone(), refill.clone());
            show_confirm_dialog(&dialog_remove, &format!("Remove \u{201c}{name}\u{201d}?"), message, "Remove", true, move || {
                let Some(state_rc) = state_remove.upgrade() else { return };
                if change_own_templates(&state_rc, &parent, |own| {
                    own.remove(&id);
                }) {
                    if let Some(refill) = &refill {
                        refill();
                    }
                }
            });
        });
        row.add_suffix(&remove);
    }

    let switch = settings_switch(&template.name);
    switch.set_active(!state_rc.borrow().config.disabled_templates.contains(&template.id));
    let id = template.id.clone();
    let state_switch = Rc::downgrade(state_rc);
    switch.connect_state_set(move |_, enabled| {
        let Some(state_rc) = state_switch.upgrade() else { return glib::Propagation::Proceed };
        {
            let mut state = state_rc.borrow_mut();
            let before = state.config.disabled_templates.clone();
            state.config.disabled_templates.retain(|disabled| *disabled != id);
            if !enabled {
                state.config.disabled_templates.push(id.clone());
            }
            if state.config.save_to_file().is_err() {
                state.config.disabled_templates = before;
                return glib::Propagation::Stop;
            }
        }
        crate::ui::main_window::load_action_options(&state_rc);
        glib::Propagation::Proceed
    });
    row.add_suffix(&switch);
    row.set_activatable_widget(Some(&switch));
    row
}

/// Opens a file just exported in the default text editor: the app set to open plain text,
/// whatever the file's own type, as a .yaml file often has no app of its own. Without one, as on a
/// system with no text editor, it's said where the file was saved, which is no error, as the
/// export worked: `saved` is the dialog's heading, like "Action Exported".
fn open_in_text_editor(parent: &gtk::Window, path: &std::path::Path, saved: &str) {
    // Started with this, so that it comes to the front, on Wayland too.
    let context = WidgetExt::display(parent).app_launch_context();
    let opened = match gio::AppInfo::default_for_type("text/plain", false) {
        Some(editor) => editor.launch(&[gio::File::for_path(path)], Some(&context)).map_err(|e| e.to_string()),
        None => Err("No app is set to open text files".to_string()),
    };
    if let Err(why) = opened {
        eprintln!("gestos: Couldn't open {} in a text editor: {why}", path.display());
        let dialog = adw::MessageDialog::new(Some(parent), Some(saved), Some(&path.display().to_string()));
        dialog.add_response("close", "Close");
        dialog.add_response("copy", "Copy Path");
        dialog.set_default_response(Some("close"));
        dialog.set_close_response("close");
        let copied = path.display().to_string();
        dialog.connect_response(Some("copy"), move |dialog, _| dialog.clipboard().set_text(&copied));
        dialog.present();
    }
}

/// Shows a file chooser and holds it until it's answered. GTK doesn't hold it: through the portal,
/// the portal's request does, but GTK's own window, used without a portal, closes as soon as
/// nothing holds the chooser.
pub(crate) fn show_until_answered(chooser: gtk::FileChooserNative) {
    let held = RefCell::new(Some(chooser.clone()));
    chooser.connect_response(move |_, _| {
        held.borrow_mut().take();
    });
    chooser.show();
}

/// Changes the user's own action templates in their configuration, and has the daemon and the
/// lists of actions follow. Whether it was saved; if not, it's said why, and nothing changed.
fn change_own_templates(
    state_rc: &Rc<RefCell<AppState>>,
    parent: &gtk::Window,
    change: impl FnOnce(&mut std::collections::BTreeMap<String, String>),
) -> bool {
    let mut state = state_rc.borrow_mut();
    let before = state.config.action_templates.clone();
    change(&mut state.config.action_templates);
    if let Err(e) = state.config.save_to_file() {
        state.config.action_templates = before;
        drop(state);
        show_error_dialog(parent, &format!("Couldn't save your actions: {e}"));
        return false;
    }
    let conn = state.dbus_conn.clone();
    drop(state);
    reload_daemon(conn.as_ref(), Some(parent));
    crate::ui::main_window::load_action_options(state_rc);
    true
}

/// Asks for a template's file, and makes it the user's own, in their configuration. What it runs
/// is said first, and one of their own with the same ID is only replaced once they say so.
fn import_action_template(state_rc: &Rc<RefCell<AppState>>, dialog: &gtk::Window, refill: Rc<dyn Fn()>) {
    let chooser = gtk::FileChooserNative::new(
        Some("Import Action"),
        Some(dialog),
        gtk::FileChooserAction::Open,
        Some("_Import"),
        Some("_Cancel"),
    );
    let filter = gtk::FileFilter::new();
    filter.set_name(Some("Custom Actions"));
    filter.add_pattern("*.yaml");
    chooser.add_filter(&filter);
    let state_import = Rc::downgrade(state_rc);
    let parent = dialog.clone();
    chooser.connect_response(move |chooser, response| {
        let path = (response == gtk::ResponseType::Accept).then(|| chooser.file().and_then(|file| file.path())).flatten();
        chooser.destroy();
        let Some(path) = path else { return };
        let (template, text) = match gestos::action_templates::read_to_import(&path) {
            Ok(read) => read,
            Err(why) => {
                show_error_dialog(&parent, &format!("Couldn't import the action. {why}."));
                return;
            }
        };
        let Some(state_rc) = state_import.upgrade() else { return };
        let replaces = state_rc.borrow().config.action_templates.contains_key(&template.id);
        // It runs what's in it only once a gesture is made with it, but that's said first, as
        // importing a configuration does.
        let commands: Vec<String> = template
            .steps
            .iter()
            .filter_map(|step| match step {
                gestos::key_steps::KeyStep::Run(command) => Some(command.text.clone()),
                _ => None,
            })
            .collect();
        let mut message = String::new();
        if replaces {
            message.push_str("An action you imported before has the same ID. It's replaced by this one.");
        }
        if !commands.is_empty() {
            if !message.is_empty() {
                message.push_str("\n\n");
            }
            message.push_str("Its gestures run these commands:\n");
            for command in &commands {
                message.push_str(&format!("\n{command}"));
            }
        }
        let (parent_import, refill, id) = (parent.clone(), Rc::clone(&refill), template.id.clone());
        let import = move || {
            if change_own_templates(&state_rc, &parent_import, |own| {
                own.insert(id, text);
            }) {
                refill();
            }
        };
        if message.is_empty() {
            import();
        } else {
            show_confirm_dialog(
                &parent,
                &format!("Import \u{201c}{}\u{201d}?", template.name),
                &message,
                if replaces { "Replace" } else { "Import" },
                replaces,
                import,
            );
        }
    });
    show_until_answered(chooser);
}

/// The apps Gestos tells by their windows, which users see as apps like any other, each with a
/// switch to list it with the apps or not, and a way to save it to a file. Imported ones are the
/// user's own, and can be removed; one with the ID of one that came with Gestos takes its place.
pub fn programs_page(state_rc: &Rc<RefCell<AppState>>, dialog: &gtk::Window) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::builder()
        .title("Custom Apps")
        .icon_name("view-app-grid-symbolic")
        .build();
    let group = adw::PreferencesGroup::builder()
        .title("Custom Apps")
        .description("Apps that Gestos recognizes by their windows, such as games, so you can pause gestures in them or make gestures for them. Those you turn on are listed with your other apps.")
        .build();
    let import = gtk::Button::with_mnemonic("_Import…");
    import.set_valign(gtk::Align::Center);
    group.set_header_suffix(Some(&import));
    page.add(&group);
    let rows: Rc<RefCell<Vec<adw::ActionRow>>> = Rc::default();
    let fill: Rc<dyn Fn()> = {
        let state_rc = Rc::downgrade(state_rc);
        let group = group.clone();
        let dialog = dialog.clone();
        let rows = Rc::clone(&rows);
        // Filled again after each import or removal, as the list changes. Weak, as the rows it
        // makes hold it, and the import button keeps it.
        let fill_cell: Rc<RefCell<std::rc::Weak<dyn Fn()>>> = Rc::new(RefCell::new(std::rc::Weak::<Box<dyn Fn()>>::new()));
        let fill_again = Rc::clone(&fill_cell);
        let fill: Rc<dyn Fn()> = Rc::new(move || {
            let Some(state_rc) = state_rc.upgrade() else { return };
            for row in rows.borrow_mut().drain(..) {
                group.remove(&row);
            }
            let refill = fill_again.borrow().upgrade();
            for listed in gestos::programs::list() {
                let row = program_row(&state_rc, &dialog, &listed, refill.clone());
                group.add(&row);
                rows.borrow_mut().push(row);
            }
        });
        *fill_cell.borrow_mut() = Rc::downgrade(&fill);
        fill
    };
    fill();
    let state_import = Rc::downgrade(state_rc);
    let dialog_import = dialog.clone();
    import.connect_clicked(move |_| {
        if let Some(state_rc) = state_import.upgrade() {
            import_program(&state_rc, &dialog_import, Rc::clone(&fill));
        }
    });
    page
}

/// Its row: its name and description, a button to export it, one to remove it if it's the user's
/// own, and a switch to list it with the apps or not.
fn program_row(
    state_rc: &Rc<RefCell<AppState>>,
    dialog: &gtk::Window,
    listed: &gestos::programs::Listed,
    refill: Option<Rc<dyn Fn()>>,
) -> adw::ActionRow {
    let program = &listed.program;
    let row = adw::ActionRow::builder()
        .title(glib::markup_escape_text(&program.name).as_str())
        .subtitle(glib::markup_escape_text(&program.description).as_str())
        .build();
    row.add_prefix(&gtk::Image::from_icon_name(
        program.icon.as_deref().unwrap_or("application-x-executable-symbolic"),
    ));

    let export = gtk::Button::from_icon_name("document-save-symbolic");
    export.set_tooltip_text(Some("Export…"));
    export.update_property(&[gtk::accessible::Property::Label("Export…")]);
    export.add_css_class("flat");
    export.set_valign(gtk::Align::Center);
    let (text, id) = (listed.text.clone(), program.id.clone());
    let dialog_export = dialog.clone();
    export.connect_clicked(move |_| {
        let chooser = gtk::FileChooserNative::new(
            Some("Export App"),
            Some(&dialog_export),
            gtk::FileChooserAction::Save,
            Some("_Export"),
            Some("_Cancel"),
        );
        chooser.set_current_name(&format!("{id}.yaml"));
        let text = text.clone();
        let parent = dialog_export.clone();
        chooser.connect_response(move |chooser, response| {
            if response == gtk::ResponseType::Accept {
                if let Some(to) = chooser.file().and_then(|file| file.path()) {
                    match std::fs::write(&to, &text) {
                        Ok(()) => open_in_text_editor(&parent, &to, "App Exported"),
                        Err(e) => show_error_dialog(&parent, &format!("Couldn't export the app: {e}")),
                    }
                }
            }
            chooser.destroy();
        });
        show_until_answered(chooser);
    });
    row.add_suffix(&export);

    if listed.own {
        let remove = gtk::Button::from_icon_name("user-trash-symbolic");
        remove.set_tooltip_text(Some("Remove"));
        remove.update_property(&[gtk::accessible::Property::Label("Remove")]);
        remove.add_css_class("flat");
        remove.set_valign(gtk::Align::Center);
        let (id, name, replaces) = (program.id.clone(), program.name.clone(), listed.replaces);
        let state_remove = Rc::downgrade(state_rc);
        let dialog_remove = dialog.clone();
        remove.connect_clicked(move |_| {
            let message = if replaces {
                "The app that came with Gestos is offered again in its place, turned off."
            } else {
                "Gestures made for it stop working."
            };
            let (id, state_remove, parent, refill) =
                (id.clone(), state_remove.clone(), dialog_remove.clone(), refill.clone());
            show_confirm_dialog(&dialog_remove, &format!("Remove \u{201c}{name}\u{201d}?"), message, "Remove", true, move || {
                let Some(state_rc) = state_remove.upgrade() else { return };
                if change_programs(&state_rc, &parent, |own, on| {
                    own.remove(&id);
                    on.retain(|on| *on != id);
                }) {
                    if let Some(refill) = &refill {
                        refill();
                    }
                }
            });
        });
        row.add_suffix(&remove);
    }

    let switch = settings_switch(&program.name);
    switch.set_active(listed.on);
    let id = program.id.clone();
    let state_switch = Rc::downgrade(state_rc);
    let parent = dialog.clone();
    switch.connect_state_set(move |_, on| {
        let Some(state_rc) = state_switch.upgrade() else { return glib::Propagation::Proceed };
        let changed = change_programs(&state_rc, &parent, |_, turned_on| {
            turned_on.retain(|turned| *turned != id);
            if on {
                turned_on.push(id.clone());
            }
        });
        if changed {
            glib::Propagation::Proceed
        } else {
            glib::Propagation::Stop
        }
    });
    row.add_suffix(&switch);
    row.set_activatable_widget(Some(&switch));
    row
}

/// Changes the user's own apps told by their windows, or which are on, in their configuration,
/// and has the daemon and the list of apps follow. Whether it was saved; if not, it's said why, and nothing changed.
fn change_programs(
    state_rc: &Rc<RefCell<AppState>>,
    parent: &gtk::Window,
    change: impl FnOnce(&mut std::collections::BTreeMap<String, String>, &mut Vec<String>),
) -> bool {
    let mut state = state_rc.borrow_mut();
    let before = (state.config.own_programs.clone(), state.config.programs_on.clone());
    let config = &mut state.config;
    change(&mut config.own_programs, &mut config.programs_on);
    if let Err(e) = state.config.save_to_file() {
        (state.config.own_programs, state.config.programs_on) = before;
        drop(state);
        show_error_dialog(parent, &format!("Couldn't save your apps: {e}"));
        return false;
    }
    let conn = state.dbus_conn.clone();
    drop(state);
    reload_daemon(conn.as_ref(), Some(parent));
    refresh_gesture_list(state_rc, None);
    true
}

/// Asks for an app's file, and makes it the user's own, in their configuration, turned on. One of
/// their own with the same ID is only replaced once they say so.
fn import_program(state_rc: &Rc<RefCell<AppState>>, dialog: &gtk::Window, refill: Rc<dyn Fn()>) {
    let chooser = gtk::FileChooserNative::new(
        Some("Import App"),
        Some(dialog),
        gtk::FileChooserAction::Open,
        Some("_Import"),
        Some("_Cancel"),
    );
    let filter = gtk::FileFilter::new();
    filter.set_name(Some("Custom Apps"));
    filter.add_pattern("*.yaml");
    chooser.add_filter(&filter);
    let state_import = Rc::downgrade(state_rc);
    let parent = dialog.clone();
    chooser.connect_response(move |chooser, response| {
        let path = (response == gtk::ResponseType::Accept).then(|| chooser.file().and_then(|file| file.path())).flatten();
        chooser.destroy();
        let Some(path) = path else { return };
        let (program, text) = match gestos::programs::read_to_import(&path) {
            Ok(read) => read,
            Err(why) => {
                show_error_dialog(&parent, &format!("Couldn't import the app. {why}."));
                return;
            }
        };
        let Some(state_rc) = state_import.upgrade() else { return };
        let replaces = state_rc.borrow().config.own_programs.contains_key(&program.id);
        let (parent_import, refill, id) = (parent.clone(), Rc::clone(&refill), program.id.clone());
        let import = move || {
            if change_programs(&state_rc, &parent_import, |own, on| {
                own.insert(id.clone(), text);
                if !on.contains(&id) {
                    on.push(id);
                }
            }) {
                refill();
            }
        };
        if replaces {
            show_confirm_dialog(
                &parent,
                &format!("Import \u{201c}{}\u{201d}?", program.name),
                "An app you imported before has the same ID. It's replaced by this one.",
                "Replace",
                true,
                import,
            );
        } else {
            import();
        }
    });
    show_until_answered(chooser);
}

/// The page "Settings" in the main window's sidebar: how gestures are drawn, the apps they're
/// disabled in, tiling, and the gestures' file. Dialogs it opens are over the main window.
pub fn general_page(state_rc: &Rc<RefCell<AppState>>, dialog: &gtk::Window) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::new();

    let on_gnome = state_rc.borrow().extension_status != ExtensionStatus::Unavailable;
    // The extension keeps its settings with it, so they can only be bound while it's installed.
    let extension_settings = extension::settings();
    let mut needs_extension = Vec::new();

    // --- Gestures ---
    let gestures_list = append_section(&page, "Gestures");
    append_autostart_row(&gestures_list);
    let overview_row = overview_click_row(state_rc);
    let middle_button_windows = on_gnome.then(|| middle_button_windows_row(state_rc));
    let right_only = overview_row.iter().chain(&middle_button_windows)
        .map(|(_, switch)| switch.clone().upcast())
        .collect();
    append_button_row(state_rc, &gestures_list, &dialog, right_only);
    // The welcome and the tour, again, as on macOS.
    {
        let (row, controls, _) = settings_row("Welcome to Gestos", "");
        let open = gtk::Button::with_mnemonic("_Open…");
        let state_rc = Rc::clone(state_rc);
        open.connect_clicked(move |_| crate::ui::welcome::open(&state_rc));
        controls.append(&open);
        gestures_list.add(&row);
    }
    {
        let (row, controls, _) = settings_row("Tour of the Window", "");
        let show = gtk::Button::with_mnemonic("Show _Tour");
        let state_rc = Rc::clone(state_rc);
        show.connect_clicked(move |_| crate::ui::tour::start(&state_rc));
        controls.append(&show);
        gestures_list.add(&row);
    }
    if let Some((row, _)) = &overview_row {
        gestures_list.add(row);
    }
    if let Some((row, _)) = &middle_button_windows {
        gestures_list.add(row);
        needs_extension.push(row.clone().upcast());
    }
    if on_gnome {
        if let Some(row) = middle_click_paste_row() {
            gestures_list.add(&row);
        }
    }
    // On GNOME the extension draws it, with its own setting; on X11 and KDE, Gestos does.
    if on_gnome {
        let (path_row, path_box, _) = settings_row("Gesture Path", "");
        path_box.append(&path_style_buttons(extension_settings.as_ref()));
        gestures_list.add(&path_row);
        needs_extension.push(path_row.upcast());
    } else if gestos::active_app::is_x11_session() || gestos::active_app::is_kde() {
        gestures_list.add(&daemon_path_row(state_rc));
    }
    if on_gnome {
        let row = target_app_row(state_rc);
        gestures_list.add(&row);
        needs_extension.push(row.upcast());
    }
    gestures_list.add(&devices_row(state_rc));
    gestures_list.add(&paused_apps_row(state_rc, dialog));

    // --- Action Wheels ---
    let wheels_list = append_section(&page, "Action Wheels");
    let timeout_row = swipe_timeout_row(state_rc);
    wheels_list.add(&selection_mode_row(state_rc, &timeout_row));
    wheels_list.add(&timeout_row);

    if on_gnome {
        // --- Window Tiling ---
        let tiling_list = append_section(&page, "Window Tiling");
        let (auto_row, auto_box, _) =
            settings_row("Automatic Tiling", "Tile every workspace, also new ones");
        let auto = automatic_tiling_buttons(extension_settings.as_ref());
        let (gap_row, gap_box, _) = settings_row("Window Gap", "");
        let gap = gtk::SpinButton::with_range(0.0, 100.0, 1.0);
        gap.set_valign(gtk::Align::Center);
        gap.update_property(&[gtk::accessible::Property::Label("Window Gap")]);
        if let Some(settings) = extension_settings.clone() {
            settings.bind("window-gap", &gap, "value").build();
            // The bindings need the settings for as long as the controls are there.
            gap.connect_destroy(move |_| {
                let _ = &settings;
            });
        }
        auto_box.append(&auto);
        tiling_list.add(&auto_row);
        gap_box.append(&gap);
        tiling_list.add(&gap_row);
        needs_extension.push(auto_row.upcast());
        needs_extension.push(gap_row.upcast());
        // Only when the extension installed has the setting, as older ones don't.
        let has_never_minimized = extension_settings.as_ref().and_then(|settings| settings.settings_schema())
            .is_some_and(|schema| schema.has_key("never-minimized-apps"));
        if let (Some(settings), true) = (&extension_settings, has_never_minimized) {
            let row = never_minimized_row(settings, dialog);
            tiling_list.add(&row);
            needs_extension.push(row.upcast());
        }

        // --- GNOME Extension ---
        let extension_list = append_section(&page, "GNOME Extension");
        append_extension_row(state_rc, &extension_list, needs_extension);
    }

    // --- Your Gestures ---
    let config_list = append_section(&page, "Your Gestures");

    let (export_row, export_box, _) =
        settings_row("Export Gestures", "");
    let export_btn = gtk::Button::with_mnemonic("_Export…");
    export_btn.set_valign(gtk::Align::Center);
    let parent_clone = dialog.clone();
    export_btn.connect_clicked(move |_| {
        let chooser = gtk::FileChooserNative::new(
            Some("Export Gestures"),
            Some(&parent_clone),
            gtk::FileChooserAction::Save,
            Some("_Export"),
            Some("_Cancel"),
        );
        if let Ok(cwd) = std::env::current_dir() {
            let file = gio::File::for_path(cwd);
            let _ = chooser.set_current_folder(Some(&file));
        } else if let Ok(home) = std::env::var("HOME") {
            let file = gio::File::for_path(home);
            let _ = chooser.set_current_folder(Some(&file));
        }
        // Dated, so that exports made on different days don't replace each other.
        let today = glib::DateTime::now_local().ok().and_then(|now| now.format("%F").ok());
        chooser.set_current_name(&match today {
            Some(today) => format!("Gestos {today}.yaml"),
            None => "Gestos.yaml".to_string(),
        });
        
        let filter = gtk::FileFilter::new();
        filter.set_name(Some("YAML Files"));
        filter.add_pattern("*.yaml");
        filter.add_pattern("*.yml");
        chooser.add_filter(&filter);

        let parent_err_clone = parent_clone.clone();
        chooser.connect_response(move |c, response| {
            if response == gtk::ResponseType::Accept {
                if let Some(file) = c.file() {
                    if let Some(path) = file.path() {
                        let config_path = gestos::config::get_default_config_path();
                        let saved = if config_path.exists() {
                            std::fs::copy(&config_path, &path).map(|_| ()).map_err(|e| e.to_string())
                        } else {
                            let mut temp_cfg = Configuration::load_from_defaults();
                            temp_cfg.user_config_path = path.clone();
                            temp_cfg.save_to_file().map_err(|e| e.to_string())
                        };
                        match saved {
                            Ok(()) => open_in_text_editor(&parent_err_clone, &path, "Configuration Exported"),
                            Err(e) => show_error_dialog(&parent_err_clone, &format!("Failed to export config: {}", e)),
                        }
                    }
                }
            }
            c.destroy();
        });
        show_until_answered(chooser);
    });
    export_box.append(&export_btn);
    config_list.add(&export_row);

    // A file from someone else can run anything as this user, so what it runs is shown first.
    fn import_message(commands: &[String]) -> String {
        const SHOWN: usize = 10;
        const LONGEST: usize = 200;
        let mut message = "Are you sure you want to import this configuration? This will overwrite your existing gestures.".to_string();
        if commands.is_empty() {
            return message;
        }
        message.push_str("\n\nIts gestures run these commands:\n");
        for command in commands.iter().take(SHOWN) {
            let shown: String = command.chars().take(LONGEST).collect();
            let more = if shown.len() < command.len() { "…" } else { "" };
            message.push_str(&format!("\n{shown}{more}"));
        }
        if commands.len() > SHOWN {
            message.push_str(&format!("\nand {} more", commands.len() - SHOWN));
        }
        message
    }
    let (import_row, import_box, _) =
        settings_row("Import Gestures", "");
    let import_btn = gtk::Button::with_mnemonic("_Import…");
    import_btn.set_valign(gtk::Align::Center);
    let parent_clone = dialog.clone();
    let state_rc_clone = Rc::clone(state_rc);
    import_btn.connect_clicked(move |_| {
        let chooser = gtk::FileChooserNative::new(
            Some("Import Gestures"),
            Some(&parent_clone),
            gtk::FileChooserAction::Open,
            Some("_Import"),
            Some("_Cancel"),
        );
        if let Ok(cwd) = std::env::current_dir() {
            let file = gio::File::for_path(cwd);
            let _ = chooser.set_current_folder(Some(&file));
        } else if let Ok(home) = std::env::var("HOME") {
            let file = gio::File::for_path(home);
            let _ = chooser.set_current_folder(Some(&file));
        }
        
        let filter = gtk::FileFilter::new();
        filter.set_name(Some("YAML Files"));
        filter.add_pattern("*.yaml");
        filter.add_pattern("*.yml");
        chooser.add_filter(&filter);

        let parent_err_clone = parent_clone.clone();
        let state_rc_inner = Rc::clone(&state_rc_clone);
        chooser.connect_response(move |c, response| {
            if response == gtk::ResponseType::Accept {
                if let Some(file) = c.file() {
                    if let Some(path) = file.path() {
                        if let Some(mut new_config) = Configuration::load_from_file(&path) {
                            let parent_confirm = parent_err_clone.clone();
                            let state_rc_confirm = Rc::clone(&state_rc_inner);
                            let message = import_message(&new_config.commands());
                            show_confirm_dialog(
                                &parent_err_clone,
                                "Confirm Import",
                                &message,
                                "Import",
                                false,
                                move || {
                                    let default_path = gestos::config::get_default_config_path();
                                    // Written beside it and then put in its place, so that the
                                    // daemon never reads half of it.
                                    let target = std::fs::canonicalize(&default_path).unwrap_or(default_path.clone());
                                    let mut temporary = target.clone().into_os_string();
                                    temporary.push(".import");
                                    let temporary = std::path::PathBuf::from(temporary);
                                    let imported = std::fs::copy(&path, &temporary)
                                        .and_then(|_| gestos::config::remove_write_access_for_others(&temporary))
                                        .and_then(|_| std::fs::rename(&temporary, &target));
                                    if imported.is_err() {
                                        let _ = std::fs::remove_file(&temporary);
                                    }
                                    if let Err(e) = imported {
                                        show_error_dialog(&parent_confirm, &format!("Failed to copy config file: {}", e));
                                    } else {
                                        new_config.user_config_path = default_path;
                                        let mut state = state_rc_confirm.borrow_mut();
                                        state.config = new_config;
                                        drop(state);
                                        refresh_gesture_list(&state_rc_confirm, None);
                                        let state = state_rc_confirm.borrow();
                                        reload_daemon(state.dbus_conn.as_ref(), Some(&parent_confirm));
                                    }
                                }
                            );
                        } else {
                            show_error_dialog(&parent_err_clone, "Invalid configuration file. Please select a valid YAML gestos configuration.");
                        }
                    }
                }
            }
            c.destroy();
        });
        show_until_answered(chooser);
    });
    import_box.append(&import_btn);
    config_list.add(&import_row);

    let (reset_row, reset_box, _) =
        settings_row("Remove All Gestures", "");
    let reset_btn = gtk::Button::with_mnemonic("_Remove All…");
    reset_btn.set_valign(gtk::Align::Center);
    reset_btn.add_css_class("destructive-action");
    let parent_clone = dialog.clone();
    let state_rc_clone2 = Rc::clone(state_rc);
    reset_btn.connect_clicked(move |_| {
        let parent_confirm = parent_clone.clone();
        let state_rc_inner = Rc::clone(&state_rc_clone2);
        show_confirm_dialog(
            &parent_clone,
            "Remove All Gestures?",
            "Every gesture will be deleted. This can't be undone.",
            "Remove All",
            true,
            move || {
                let default_path = gestos::config::get_default_config_path();
                if default_path.exists() {
                    let _ = std::fs::remove_file(&default_path);
                }
                if let Err(e) = gestos::config::initialize_user_config_if_missing() {
                    show_error_dialog(&parent_confirm, &format!("Failed to reset config: {}", e));
                    return;
                }
                let new_config = Configuration::load_from_defaults();
                let mut state = state_rc_inner.borrow_mut();
                state.config = new_config;
                drop(state);
                refresh_gesture_list(&state_rc_inner, None);
                let state = state_rc_inner.borrow();
                reload_daemon(state.dbus_conn.as_ref(), Some(&parent_confirm));
            }
        );
    });
    reset_box.append(&reset_btn);
    config_list.add(&reset_row);

    // --- Troubleshooting ---
    // For bug reports: the user's setup and what Gestos logged, opened in their text editor.
    let troubleshooting_list = append_section(&page, "Troubleshooting");
    let (debug_row, debug_box, _) =
        settings_row("Debugging Information", "Details about your setup for a bug report");
    let copy_btn = gtk::Button::with_mnemonic("_Copy");
    copy_btn.set_valign(gtk::Align::Center);
    copy_btn.connect_clicked(|button| {
        crate::debug_info::copy(button);
        // Said on the button for a moment, as copying shows nothing else.
        button.set_label("Copied");
        let button = button.downgrade();
        glib::timeout_add_local_once(std::time::Duration::from_secs(2), move || {
            if let Some(button) = button.upgrade() {
                button.set_label("_Copy");
            }
        });
    });
    debug_box.append(&copy_btn);
    troubleshooting_list.add(&debug_row);
    let (report_row, report_box, _) =
        settings_row("Report a Problem", "Open a new issue on GitHub, and paste the debugging information in it");
    let report_btn = gtk::Button::with_mnemonic("_Open GitHub");
    report_btn.set_valign(gtk::Align::Center);
    let report_parent = dialog.clone();
    report_btn.connect_clicked(move |_| {
        let context = WidgetExt::display(&report_parent).app_launch_context();
        let link = crate::debug_info::new_issue_link();
        if let Err(e) = gio::AppInfo::launch_default_for_uri(&link, Some(&context)) {
            show_error_dialog(
                &report_parent,
                &format!("Couldn't open your browser: {e}. To report a problem, open {} in a browser.", crate::debug_info::NEW_ISSUE),
            );
        }
    });
    report_box.append(&report_btn);
    troubleshooting_list.add(&report_row);

    let about_btn = gtk::Button::with_label("About Gestos");
    about_btn.add_css_class("flat");
    about_btn.set_halign(gtk::Align::Center);
    let about_parent = dialog.clone();
    about_btn.connect_clicked(move |_| {
        crate::ui::main_window::show_about_dialog(&about_parent);
    });
    let about_group = adw::PreferencesGroup::new();
    about_group.add(&about_btn);
    page.add(&about_group);
    page
}
