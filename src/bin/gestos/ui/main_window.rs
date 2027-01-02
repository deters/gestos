use adw::prelude::*;
use gtk::{gdk, glib};
use crate::ui::components::get_action_human_readable;
use gtk4 as gtk;
use std::rc::Rc;
use std::cell::RefCell;
use gestos::config::{Configuration, Gesture, OwnAction};
use crate::state::AppState;
use crate::actions::{
    app_action_options, fetch_gnome_action_options, fetch_kde_action_options,
    get_static_action_options,
};
use crate::suggestions::{
    action_category, arrange_suggestions, find_suggestions, gesture_category, gestures_by_category, search_matches,
    Category, Suggestion,
};
use crate::ui::components::get_action_category_icon;
use crate::own_actions;
use crate::ui::action_details::{open_action, open_app_shortcut, open_gesture, open_own};
use crate::ui::components::{chevron, create_gesture_row};
use crate::ui::gesture_status::GestureStatus;

/// The gestures shown: in a category, those in it, and otherwise those that match the search.
pub fn get_visible_gestures(state: &AppState, category: Option<Category>) -> Vec<Gesture> {
    let filter = if category.is_some() { String::new() } else { state.search_entry.text().to_string() };

    let gestures: Vec<Gesture> = state
        .config
        .gestures
        .iter()
        .filter(|g| !g.is_deleted)
        .filter(|g| {
            category.is_none_or(|category| {
                gesture_category(g, &state.action_options) == Some(category)
            })
        })
        .filter(|g| {
            search_matches(&g.name, &filter)
                || (!g.actions.is_empty()
                    && search_matches(&get_action_human_readable(&g.actions[0]), &filter))
        })
        .cloned()
        .collect();

    gestures
}
/// What an action that needs the GNOME extension says about it, or None for any other action.
pub fn extension_note(
    action: &gestos::config::ActionType,
    status: &crate::extension::ExtensionStatus,
) -> Option<&'static str> {
    if !action.needs_gnome_extension() {
        return None;
    }
    Some(match status {
        // Named as GNOME's Extensions app lists it, so it can be found there.
        crate::extension::ExtensionStatus::Running => {
            "Uses the \u{201c}Gestos\u{201d} GNOME extension"
        }
        crate::extension::ExtensionStatus::Outdated(_) => {
            "Needs the \u{201c}Gestos\u{201d} GNOME extension to be updated"
        }
        _ => "Needs the \u{201c}Gestos\u{201d} GNOME extension",
    })
}

/// A category's page, beside the sidebar: the gestures in it, then its actions to make more, with
/// the one to make its own of first.
#[derive(Clone)]
pub struct CategoryPage {
    page: gtk::Widget,
    /// Those to make one's own of, like a custom shortcut, with the gestures made with them, apart,
    /// then the rest.
    apart: gtk::ListBox,
    actions: gtk::ListBox,
    /// What the lists show, by row, for when one is activated.
    shown: Rc<RefCell<(Vec<Entry>, Vec<Entry>)>>,
}

/// The window the editor and other dialogs open over: the main window, whichever page it shows.
pub fn dialog_parent(state: &AppState) -> gtk::Window {
    state.window.clone().upcast()
}

/// Shows a category's or an app's page in place of the one shown: an app's slides in over its
/// category's, with the back button to go back to it, and a category's takes the place of the page
/// shown, as the sidebar picks it. Typing goes to the page then, rather than to the search of "Your
/// Gestures".
fn show_page(state_rc: &Rc<RefCell<AppState>>, page: &gtk::Widget, slide: bool) {
    let state = state_rc.borrow();
    state.pages.set_transition_type(if slide {
        gtk::StackTransitionType::SlideLeftRight
    } else {
        gtk::StackTransitionType::None
    });
    state.pages.add_child(page);
    state.pages.set_visible_child(page);
    state.search_entry.set_key_capture_widget(None::<&gtk::Widget>);
    update_header(&state);
    drop(state);
    // The keyboard goes on in the page, not in the one it replaced.
    page.child_focus(gtk::DirectionType::TabForward);
    drop_hidden_pages(state_rc);
}

/// The content's header, for the page shown: its title, and the back button while there's a page
/// to go back to: the category's from an app's, or the sidebar, when the window is too narrow to
/// show both.
fn update_header(state: &AppState) {
    state.back_button.set_visible(state.app_page.is_some() || state.leaflet.is_folded());
    let title = match (&state.app_page, state.open_category, &state.setup_page) {
        (Some(page), _, _) => crate::ui::app_picker::app_name(&page.app),
        (None, Some(category), _) => category.name().to_string(),
        (None, None, Some((setup, _))) => setup.name().to_string(),
        (None, None, None) => GESTURES_PAGE_TITLE.to_string(),
    };
    state.content_title.set_title(&title);
}

/// Goes back a page: from an app's to the category's it was opened from, or, when the window is
/// too narrow to show the sidebar beside the page, to the sidebar. Whether there was a page to go
/// back from.
pub fn go_back(state_rc: &Rc<RefCell<AppState>>) -> bool {
    let mut state = state_rc.borrow_mut();
    if state.app_page.take().is_some() {
        if let Some(page) = state.category_page.as_ref().map(|page| page.page.clone()) {
            state.pages.set_transition_type(gtk::StackTransitionType::SlideLeftRight);
            state.pages.set_visible_child(&page);
            page.child_focus(gtk::DirectionType::TabForward);
        }
        update_header(&state);
        drop(state);
        drop_hidden_pages(state_rc);
        return true;
    }
    if state.leaflet.is_folded() && state.leaflet.visible_child_name().as_deref() == Some(CONTENT) {
        state.leaflet.set_visible_child_name(SIDEBAR);
        if let Some(row) = state.sidebar.selected_row() {
            row.grab_focus();
        }
        return true;
    }
    false
}

/// The leaflet's two sides, by name: the sidebar, and the page it picks.
const SIDEBAR: &str = "sidebar";
const CONTENT: &str = "content";

/// The first page in the sidebar, of every gesture made, without categories.
const GESTURES_PAGE_TITLE: &str = "Your Gestures";

/// The main page's name among the pages.
const MAIN_PAGE: &str = "main";

/// Lets go of the pages gone back from, or replaced, once they've slid out of sight.
fn drop_hidden_pages(state_rc: &Rc<RefCell<AppState>>) {
    let Ok(state) = state_rc.try_borrow() else { return };
    if state.pages.is_transition_running() {
        return;
    }
    let kept: Vec<gtk::Widget> = [
        state.pages.child_by_name(MAIN_PAGE),
        state.category_page.as_ref().map(|page| page.page.clone()),
        state.app_page.as_ref().map(|page| page.page.clone()),
        state.setup_page.as_ref().map(|(_, page)| page.clone()),
    ]
    .into_iter()
    .flatten()
    .collect();
    let mut child = state.pages.first_child();
    while let Some(page) = child {
        child = page.next_sibling();
        if !kept.contains(&page) {
            state.pages.remove(&page);
        }
    }
}

/// A keyboard shortcut of one's own for an app, named for it, as it's for that app alone, and so
/// are the gestures named after it.
fn shortcut_on_app(state: &AppState, app: &str) -> Option<crate::state::EditorActionOption> {
    let option = state
        .action_options
        .iter()
        .find(|option| crate::suggestions::is_custom_shortcut(option))?;
    Some(crate::state::EditorActionOption {
        name: format!("Custom Keyboard Shortcut on {}", crate::ui::app_picker::app_name(app)),
        ..option.clone()
    })
}

/// An app's own page: each action inside it, each with its gesture's drawing if it has one. It's
/// made again each time it's shown, as an action's row becomes its gesture's.
#[derive(Clone)]
pub struct AppPage {
    page: gtk::Widget,
    content: gtk::Box,
    app: String,
}

/// The gestures made inside an app, which work only there, and maybe in others too.
fn gestures_inside<'a>(state: &'a AppState, app: &'a str) -> impl Iterator<Item = &'a Gesture> {
    state.config.gestures.iter().filter(move |g| !g.is_deleted && g.apps.iter().any(|its| its == app))
}

/// Opens an app's own page in place of its category's.
fn open_app_page(state_rc: &Rc<RefCell<AppState>>, app: &str) {
    // One app's at a time, in place of its category's, never of another app's.
    state_rc.borrow_mut().app_page = None;
    let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let scrolled = gtk::ScrolledWindow::new();
    scrolled.set_vexpand(true);
    scrolled.set_hscrollbar_policy(gtk::PolicyType::Never);
    scrolled.set_child(Some(&clamped(&content)));
    state_rc.borrow_mut().app_page =
        Some(AppPage { page: scrolled.clone().upcast(), content, app: app.to_string() });
    refresh_app_page(state_rc, None);
    show_page(state_rc, &scrolled.upcast(), true);
}

/// A list of rows on an app's page, each opening what it shows.
fn entry_list(state_rc: &Rc<RefCell<AppState>>, entries: Vec<Entry>, rows: Vec<gtk::ListBoxRow>) -> gtk::ListBox {
    let list = gtk::ListBox::new();
    list.add_css_class("boxed-list");
    list.set_selection_mode(gtk::SelectionMode::None);
    list.set_margin_bottom(24);
    for row in &rows {
        list.append(row);
    }
    let state_open = Rc::downgrade(state_rc);
    list.connect_row_activated(move |_, row| {
        if let (Some(state_rc), Some(entry)) = (state_open.upgrade(), entries.get(row.index() as usize)) {
            open_entry(&state_rc, entry.clone());
        }
    });
    list
}

/// Makes the app's page open, if one is, again: what can be done inside it, its templates, the shortcuts its Keyboard Shortcuts window lists, under their groups, and those of
/// one's own, each action with its gesture's drawing if it has one. The gesture named, such as the
/// one just saved, gets the focus.
fn refresh_app_page(state_rc: &Rc<RefCell<AppState>>, select_name: Option<&str>) {
    let state = state_rc.borrow();
    let Some(page) = state.app_page.clone() else { return };
    let app = page.app.as_str();
    let name = crate::ui::app_picker::app_name(app);
    while let Some(child) = page.content.first_child() {
        page.content.remove(&child);
    }

    let heading = gtk::Box::new(gtk::Orientation::Vertical, 6);
    heading.set_margin_top(12);
    heading.set_margin_bottom(18);
    heading.set_halign(gtk::Align::Center);
    heading.append(&crate::ui::app_picker::app_icon(app, 64));
    let title = gtk::Label::new(Some(&format!("Actions inside {name}")));
    title.add_css_class("title-1");
    title.set_wrap(true);
    title.set_justify(gtk::Justification::Center);
    heading.append(&title);
    page.content.append(&heading);
    // A list's rows and what each opens, made together.
    struct Rows(Vec<Entry>, Vec<gtk::ListBoxRow>);
    let gesture_rows = |rows: &mut Rows, gestures: &[Gesture]| {
        for gesture in gestures {
            let row = create_gesture_row(gesture, state_rc, false);
            if select_name == Some(gesture.name.as_str()) {
                let row = row.clone();
                glib::idle_add_local_once(move || {
                    row.grab_focus();
                    scroll_to(&row);
                });
            }
            rows.1.push(row);
            rows.0.push(Entry::Gesture(gesture.id.clone()));
        }
    };

    let mut inside: Vec<Gesture> = gestures_inside(&state, app).cloned().collect();

    let only_here = vec![app.to_string()];
    // First, the action templates for this app, by its ID or its kind, like a file manager's, as
    // they do more than one of its shortcuts.
    let categories = gtk::gio::DesktopAppInfo::new(&format!("{}.desktop", app.trim_end_matches(".desktop")))
        .map(|info| {
            let categories = info.categories().map(|categories| categories.to_string()).unwrap_or_default();
            gestos::action_templates::app_categories(&categories, &info.supported_types())
        })
        .unwrap_or_default();
    let templates: Vec<_> = state
        .app_templates
        .iter()
        .filter(|template| template.is_for(app, &categories))
        .map(crate::action_templates::option)
        .collect();
    let mut rows = Rows(Vec::new(), Vec::new());
    for option in &templates {
        let its = take_gestures(&mut inside, |g| {
            g.actions.first().is_some_and(|action| crate::suggestions::is_action_of(action, option))
        });
        if its.is_empty() {
            rows.1.push(suggestion_row(option, &state.extension_status, ""));
            rows.0.push(Entry::ActionIn(option.clone(), only_here.clone()));
        }
        gesture_rows(&mut rows, &its);
    }
    if !rows.0.is_empty() {
        page.content.append(&entry_list(state_rc, rows.0, rows.1));
    }

    // The app's own shortcuts, each group of them under its name. The names are the app's, so
    // they're smaller and dimmer than Gestos's own headings.
    let shortcuts = gestos::app_shortcuts::shortcuts_of(app);
    let mut sections: Vec<(&str, Vec<&gestos::app_shortcuts::AppShortcut>)> = Vec::new();
    for shortcut in shortcuts.iter() {
        match sections.iter_mut().find(|(section, _)| *section == shortcut.section) {
            Some((_, in_it)) => in_it.push(shortcut),
            None => sections.push((&shortcut.section, vec![shortcut])),
        }
    }
    for (section, in_it) in sections {
        if !section.is_empty() {
            let label = gtk::Label::new(Some(section));
            label.add_css_class("caption-heading");
            label.add_css_class("dim-label");
            label.set_xalign(0.0);
            label.set_margin_bottom(6);
            page.content.append(&label);
        }
        let mut rows = Rows(Vec::new(), Vec::new());
        for shortcut in in_it {
            let its = take_gestures(&mut inside, |g| {
                matches!(g.actions.first(),
                    Some(gestos::config::ActionType::Keypress(keys)) if crate::actions::same_keys(keys, &shortcut.keys))
            });
            if its.is_empty() {
                rows.1.push(app_shortcut_row(shortcut));
                rows.0.push(Entry::AppShortcut(app.to_string(), shortcut.keys.clone()));
            }
            gesture_rows(&mut rows, &its);
        }
        page.content.append(&entry_list(state_rc, rows.0, rows.1));
    }

    // Last, for a shortcut it doesn't list and for an advanced action, each named for the app it's
    // made in, then the gestures made with them, and any other made for the app.
    let advanced = state
        .action_options
        .iter()
        .find(|option| {
            matches!(&option.action_type, gestos::config::ActionType::Keyboard(steps) if steps.is_empty())
        })
        .cloned();
    let custom_shortcut = shortcut_on_app(&state, app).map(|option| (option.clone(), option));
    let advanced = advanced.map(|option| {
        let shown = crate::state::EditorActionOption { name: format!("{} on {name}", option.name), ..option.clone() };
        (shown, option)
    });
    let mut rows = Rows(Vec::new(), Vec::new());
    for (shown, option) in [custom_shortcut, advanced].into_iter().flatten() {
        let row = suggestion_row(&shown, &state.extension_status, "");
        row.add_css_class("build-your-own");
        rows.1.push(row);
        rows.0.push(Entry::ActionIn(option, only_here.clone()));
    }
    gesture_rows(&mut rows, &inside);
    for own in own_actions::without_gesture(&state.config.own_actions, &state.config.gestures) {
        if own.apps.iter().any(|its| its == app) {
            rows.1.push(own_row(own));
            rows.0.push(Entry::Own(own.clone()));
        }
    }
    if !rows.0.is_empty() {
        page.content.append(&entry_list(state_rc, rows.0, rows.1));
    }
}

/// An app, which opens its own page, with how many gestures are made for it, if any.
fn app_row(state: &AppState, app: &str) -> gtk::ListBoxRow {
    app_row_named(state, app, &crate::ui::app_picker::app_name(app))
}

/// An app's row under a name of its own, where the page it's on doesn't say what it leads to, with
/// how many gestures are made inside it, or that they're paused there.
fn app_row_named(state: &AppState, app: &str, title: &str) -> gtk::ListBoxRow {
    let count = gestures_inside(state, app).count();
    let paused = state.config.gestures_paused.iter().any(|other| other == app);
    let row = gtk::ListBoxRow::new();
    let row_box = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    row_box.set_margin_start(16);
    row_box.set_margin_end(16);
    row_box.set_margin_top(12);
    row_box.set_margin_bottom(12);
    row_box.append(&crate::ui::app_picker::app_icon(app, 16));
    let name = gtk::Label::new(Some(title));
    name.set_xalign(0.0);
    name.set_hexpand(true);
    name.set_ellipsize(gtk::pango::EllipsizeMode::End);
    row_box.append(&name);
    // Where gestures are paused, that's what matters about it, rather than how many it has.
    let count_label = gtk::Label::new(Some(&if paused { "Paused".to_string() } else { count.to_string() }));
    count_label.add_css_class("dim-label");
    count_label.set_visible(paused || count > 0);
    row_box.append(&count_label);
    row_box.append(&chevron());
    row.set_child(Some(&row_box));
    row
}

/// The apps Gestos tells by their windows that are listed among the apps: those turned on, and
/// those with gestures made inside them, so that turning one off doesn't hide its gestures.
fn apps_told_by_windows(state: &AppState) -> Vec<gestos::programs::Program> {
    gestos::programs::list()
        .into_iter()
        .filter(|listed| listed.on || gestures_inside(state, &listed.program.app_id()).count() > 0)
        .map(|listed| listed.program)
        .collect()
}

/// Every app that gestures can be made inside, as gestures name it, with its name: the installed
/// ones and those Gestos tells by their windows, by name.
fn apps_to_be_inside(state: &AppState) -> Vec<(String, String)> {
    let mut apps: Vec<(String, String)> = state
        .action_options
        .iter()
        .filter_map(|option| crate::ui::app_picker::opened_app(&option.action_type))
        .map(|app| (app.to_string(), crate::ui::app_picker::app_name(app)))
        .chain(apps_told_by_windows(state).into_iter().map(|program| (program.app_id(), program.name)))
        .collect();
    apps.sort_by_cached_key(|(_, name)| name.to_lowercase());
    apps
}

/// Pauses or resumes gestures in an app, and has the daemon and the pages follow. If it can't be
/// saved, it's said why, and nothing changes.
pub fn set_gestures_paused(state_rc: &Rc<RefCell<AppState>>, app: &str, paused: bool) {
    // Busy only while a page is refreshed to show what's saved, which already is this.
    let Ok(mut state) = state_rc.try_borrow_mut() else { return };
    if state.config.gestures_paused.iter().any(|other| other == app) == paused {
        return;
    }
    let before = state.config.gestures_paused.clone();
    state.config.gestures_paused.retain(|other| other != app);
    if paused {
        state.config.gestures_paused.push(app.to_string());
    }
    let parent = dialog_parent(&state);
    if let Err(e) = state.config.save_to_file() {
        state.config.gestures_paused = before;
        drop(state);
        crate::ui::components::show_error_dialog(&parent, &format!("Couldn't save the change: {e}"));
        refresh_gesture_list(state_rc, None);
        return;
    }
    let conn = state.dbus_conn.clone();
    drop(state);
    crate::daemon::reload_daemon(conn.as_ref(), Some(&parent));
    refresh_gesture_list(state_rc, None);
}

/// Turns gestures on or off with an input device, or with `None` leaves that to Gestos, and has the
/// daemon follow. Whether it was saved; if not, it's said why, and nothing changes.
pub fn set_device_choice(state_rc: &Rc<RefCell<AppState>>, device: &str, choice: Option<bool>) -> bool {
    let Ok(mut state) = state_rc.try_borrow_mut() else { return false };
    let before = state.config.devices.clone();
    match choice {
        Some(on) => state.config.devices.insert(device.to_string(), on),
        None => state.config.devices.remove(device),
    };
    let parent = dialog_parent(&state);
    if let Err(e) = state.config.save_to_file() {
        state.config.devices = before;
        drop(state);
        crate::ui::components::show_error_dialog(&parent, &format!("Couldn't save the change: {e}"));
        return false;
    }
    let conn = state.dbus_conn.clone();
    drop(state);
    crate::daemon::reload_daemon(conn.as_ref(), Some(&parent));
    true
}

/// One of an app's shortcuts: its name, and its keys as shortcuts' names write them.
fn app_shortcut_row(shortcut: &gestos::app_shortcuts::AppShortcut) -> gtk::ListBoxRow {
    let row = gtk::ListBoxRow::new();
    let row_box = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    row_box.set_margin_start(16);
    row_box.set_margin_end(16);
    row_box.set_margin_top(12);
    row_box.set_margin_bottom(12);
    let title = gtk::Label::new(Some(&shortcut.title));
    title.set_xalign(0.0);
    title.set_hexpand(true);
    title.set_wrap(true);
    row_box.append(&title);
    let keys = gtk::Label::new(Some(&shortcut.keys.replace("Control", "Ctrl")));
    keys.add_css_class("dim-label");
    row_box.append(&keys);
    row_box.append(&chevron());
    row.set_child(Some(&row_box));
    row
}

/// Opens a category's page beside the sidebar, or with None, the page of every gesture, and picks
/// it in the sidebar. The window opens on it next time.
pub fn open_category(state_rc: &Rc<RefCell<AppState>>, category: Option<Category>) {
    let Some(category) = category else {
        open_gestures_page(state_rc);
        return;
    };
    {
        let mut state = state_rc.borrow_mut();
        state.app_page = None;
        state.category_page = None;
        state.setup_page = None;
        state.open_category = Some(category);
        state.restore_page = None;
    }
    remember_page(category.name());

    let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
    content.set_margin_top(24);
    let list = || {
        let list = gtk::ListBox::new();
        list.add_css_class("boxed-list");
        list.set_selection_mode(gtk::SelectionMode::None);
        list.set_margin_bottom(24);
        content.append(&list);
        list
    };
    let apart = list();
    apart.set_margin_bottom(16);
    let actions = list();
    let scrolled = gtk::ScrolledWindow::new();
    scrolled.set_vexpand(true);
    scrolled.set_hscrollbar_policy(gtk::PolicyType::Never);
    scrolled.set_child(Some(&clamped(&content)));

    let page = CategoryPage {
        page: scrolled.clone().upcast(),
        apart,
        actions,
        shown: Default::default(),
    };
    for (index, list) in [(0, &page.apart), (1, &page.actions)] {
        let state_rc = Rc::downgrade(state_rc);
        let shown = Rc::clone(&page.shown);
        list.connect_row_activated(move |_, row| {
            let shown = shown.borrow();
            let entries = if index == 0 { &shown.0 } else { &shown.1 };
            let entry = entries.get(row.index() as usize).cloned();
            drop(shown);
            if let (Some(state_rc), Some(entry)) = (state_rc.upgrade(), entry) {
                open_entry(&state_rc, entry);
            }
        });
    }

    state_rc.borrow_mut().category_page = Some(page);
    refresh_category_page(state_rc, None);
    show_page(state_rc, &scrolled.upcast(), false);
    select_in_sidebar(state_rc);
}

/// Shows the page of every gesture, with its search, and picks it in the sidebar. The window opens
/// on it next time.
fn open_gestures_page(state_rc: &Rc<RefCell<AppState>>) {
    {
        let mut state = state_rc.borrow_mut();
        state.app_page = None;
        state.category_page = None;
        state.setup_page = None;
        state.open_category = None;
        state.restore_page = None;
        state.pages.set_transition_type(gtk::StackTransitionType::None);
        state.pages.set_visible_child_name(MAIN_PAGE);
        state.search_entry.set_key_capture_widget(Some(&state.window));
        update_header(&state);
    }
    remember_page("");
    drop_hidden_pages(state_rc);
    select_in_sidebar(state_rc);
}

/// Picks the page shown in the sidebar, which then does nothing more, as it's open already.
fn select_in_sidebar(state_rc: &Rc<RefCell<AppState>>) {
    let state = state_rc.borrow();
    let open = state.open_category;
    let index = match &state.setup_page {
        Some((setup, _)) => SetupPage::ALL.iter().position(|s| s == setup).map(|i| state.sidebar_rows.len() + i),
        None => state.sidebar_rows.iter().position(|(entry, _)| *entry == open),
    };
    let row = index.and_then(|index| state.sidebar.row_at_index(index as i32));
    let sidebar = state.sidebar.clone();
    drop(state);
    match row {
        Some(row) => sidebar.select_row(Some(&row)),
        None => sidebar.unselect_all(),
    }
}

/// Opens what a row of the sidebar picks, unless it's open already, as picking it again, or
/// picking it in code, changes nothing.
fn open_from_sidebar(state_rc: &Rc<RefCell<AppState>>, index: i32) {
    let Ok(state) = state_rc.try_borrow() else { return };
    let index = index as usize;
    if let Some(setup) = index.checked_sub(state.sidebar_rows.len()).and_then(|i| SetupPage::ALL.get(i)) {
        let open = state.setup_page.as_ref().is_some_and(|(shown, _)| shown == setup);
        drop(state);
        if !open {
            open_setup_page(state_rc, *setup);
        }
        return;
    }
    let Some(entry) = state.sidebar_rows.get(index).map(|(entry, _)| *entry) else { return };
    let open = state.app_page.is_none() && state.setup_page.is_none() && state.open_category == entry
        && (entry.is_some() || state.pages.visible_child_name().as_deref() == Some(MAIN_PAGE));
    drop(state);
    if !open {
        open_category(state_rc, entry);
    }
}

/// Where the page the window opens on next is kept: what's shown, rather than a setting, so not
/// with the gestures.
fn page_file() -> Option<std::path::PathBuf> {
    let state = std::env::var_os("XDG_STATE_HOME")
        .map(std::path::PathBuf::from)
        .filter(|dir| dir.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|home| std::path::PathBuf::from(home).join(".local/state")))?;
    Some(state.join("gestos").join("page"))
}

/// Keeps the page shown, by its name: a category's, a setup page's key, or none for the page of
/// every gesture.
fn remember_page(name: &str) {
    let Some(file) = page_file() else { return };
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(&file, name);
}

/// The category the window was showing when it was last closed, by its name, if it was one.
fn remembered_page() -> Option<String> {
    let name = std::fs::read_to_string(page_file()?).ok()?;
    let name = name.trim();
    // Betas had a page for the wheels, which are changed from this category's now.
    let name = if name == "#action-wheels" { Category::Wheels.name() } else { name };
    (!name.is_empty()).then(|| name.to_string())
}

/// One of the sidebar's rows: the page of every gesture or a category, with how many gestures
/// there are in it, if any.
fn sidebar_row(category: Option<Category>, count: usize) -> (gtk::ListBoxRow, gtk::Label) {
    let row = gtk::ListBoxRow::new();
    let row_box = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    let icon = match category {
        Some(category) => category.icon(),
        None => gtk::Image::from_icon_name("input-mouse-symbolic"),
    };
    row_box.append(&icon);
    let name = gtk::Label::new(Some(category.map(Category::name).unwrap_or(GESTURES_PAGE_TITLE)));
    name.set_xalign(0.0);
    name.set_hexpand(true);
    name.set_ellipsize(gtk::pango::EllipsizeMode::End);
    row_box.append(&name);
    let count_label = gtk::Label::new(Some(&count.to_string()));
    count_label.add_css_class("dim-label");
    count_label.set_visible(count > 0);
    row_box.append(&count_label);
    row.set_child(Some(&row_box));
    (row, count_label)
}

/// Lists the page of every gesture and the categories in the sidebar, each with how many gestures
/// are in it. Only the counts change while the categories stay the same, so the row picked, and the
/// keyboard's place, stay too. The page the window was last closed on opens once its category is
/// listed.
fn refresh_sidebar(state_rc: &Rc<RefCell<AppState>>) {
    let state = state_rc.borrow();
    let categories = crate::suggestions::sidebar_categories(&state.action_options, &state.config.gestures);
    let all = state.config.gestures.iter().filter(|g| !g.is_deleted).count();
    let entries: Vec<(Option<Category>, usize)> = std::iter::once((None, all))
        .chain(categories.iter().map(|(category, count)| (Some(*category), *count)))
        .collect();
    let same = state.sidebar_rows.len() == entries.len()
        && state.sidebar_rows.iter().zip(&entries).all(|((shown, _), (entry, _))| shown == entry);
    if same {
        for ((_, label), (_, count)) in state.sidebar_rows.iter().zip(&entries) {
            label.set_text(&count.to_string());
            label.set_visible(*count > 0);
        }
    } else {
        let sidebar = state.sidebar.clone();
        drop(state);
        state_rc.borrow_mut().sidebar_rows.clear();
        while let Some(child) = sidebar.first_child() {
            sidebar.remove(&child);
        }
        let mut rows = Vec::new();
        for (entry, count) in &entries {
            let (row, label) = sidebar_row(*entry, *count);
            sidebar.append(&row);
            rows.push((*entry, label));
        }
        for setup in SetupPage::ALL {
            sidebar.append(&setup_row(setup));
        }
        state_rc.borrow_mut().sidebar_rows = rows;
        select_in_sidebar(state_rc);
    }

    let state = state_rc.borrow();
    let (restore, loaded, open) = (state.restore_page.clone(), !state.action_options.is_empty(), state.open_category);
    drop(state);
    if let Some(setup) = restore.as_deref().and_then(SetupPage::from_key) {
        open_setup_page(state_rc, setup);
    } else if let Some(name) = restore {
        if let Some((category, _)) = categories.iter().find(|(category, _)| category.name() == name) {
            open_category(state_rc, Some(*category));
        } else if loaded {
            state_rc.borrow_mut().restore_page = None;
        }
    } else if loaded && open.is_some_and(|open| !categories.iter().any(|(category, _)| *category == open)) {
        // A category with nothing left in it, like one whose actions were all turned off.
        open_gestures_page(state_rc);
    }
}

/// The pages after the categories in the sidebar, apart from them, for setting Gestos up rather
/// than for actions: what used to be in the Preferences window.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SetupPage {
    CustomActions,
    CustomApps,
    Settings,
}

impl SetupPage {
    const ALL: [SetupPage; 3] = [SetupPage::CustomActions, SetupPage::CustomApps, SetupPage::Settings];

    pub fn name(self) -> &'static str {
        match self {
            SetupPage::CustomActions => "Custom Actions",
            SetupPage::CustomApps => "Custom Apps",
            SetupPage::Settings => "Settings",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            SetupPage::CustomActions => "system-run-symbolic",
            SetupPage::CustomApps => "view-app-grid-symbolic",
            SetupPage::Settings => "emblem-system-symbolic",
        }
    }

    /// As the page the window opens on is kept, apart from the categories' names.
    fn key(self) -> &'static str {
        match self {
            SetupPage::CustomActions => "#custom-actions",
            SetupPage::CustomApps => "#custom-apps",
            SetupPage::Settings => "#settings",
        }
    }

    fn from_key(key: &str) -> Option<SetupPage> {
        SetupPage::ALL.into_iter().find(|setup| setup.key() == key)
    }
}

/// The name of the first setup page's row, which the sidebar sets apart with a line above it.
const FIRST_SETUP_ROW: &str = "first-setup-row";

fn setup_row(setup: SetupPage) -> gtk::ListBoxRow {
    let row = gtk::ListBoxRow::new();
    if setup == SetupPage::ALL[0] {
        row.set_widget_name(FIRST_SETUP_ROW);
    }
    let row_box = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    row_box.append(&gtk::Image::from_icon_name(setup.icon()));
    let name = gtk::Label::new(Some(setup.name()));
    name.set_xalign(0.0);
    name.set_hexpand(true);
    name.set_ellipsize(gtk::pango::EllipsizeMode::End);
    row_box.append(&name);
    row.set_child(Some(&row_box));
    row
}

/// Opens a setup page beside the sidebar, made anew, as what it shows may have changed, and picks
/// it in the sidebar. The window opens on it next time.
pub fn open_setup_page(state_rc: &Rc<RefCell<AppState>>, setup: SetupPage) {
    let parent: gtk::Window = state_rc.borrow().window.clone().upcast();
    let page: gtk::Widget = match setup {
        SetupPage::CustomActions => crate::ui::settings::actions_page(state_rc, &parent).upcast(),
        SetupPage::CustomApps => crate::ui::settings::programs_page(state_rc, &parent).upcast(),
        SetupPage::Settings => crate::ui::settings::general_page(state_rc, &parent).upcast(),
    };
    {
        let mut state = state_rc.borrow_mut();
        state.app_page = None;
        state.category_page = None;
        state.open_category = None;
        state.restore_page = None;
        state.setup_page = Some((setup, page.clone()));
    }
    remember_page(setup.key());
    show_page(state_rc, &page, false);
    select_in_sidebar(state_rc);
}

/// What a row in a list of actions is: a gesture, which is an action with its drawing, an action
/// without one yet, or a page of them.
#[derive(Clone)]
pub enum Entry {
    Gesture(String),
    Action(crate::state::EditorActionOption),
    /// An action made to work only in some apps.
    ActionIn(crate::state::EditorActionOption, Vec<String>),
    /// One of an app's own shortcuts, by its keys.
    AppShortcut(String, String),
    /// An app's page, of what's done inside it.
    AppPage(String),
    Category(Category),
    /// Makes an action wheel.
    NewWheel,
    /// One the user made that has no gesture.
    Own(OwnAction),
}

/// Opens what a row is: the details of an action, with its gesture if it has one, what makes a new
/// one, or a page: an app's, or a category's.
fn open_entry(state_rc: &Rc<RefCell<AppState>>, entry: Entry) {
    match entry {
        Entry::Gesture(id) => {
            let gesture = state_rc.borrow().config.gestures.iter().find(|g| g.id == id).cloned();
            if let Some(gesture) = gesture {
                open_gesture(state_rc, gesture);
            }
        }
        Entry::Action(option) => open_action(state_rc, option, &[]),
        Entry::AppPage(app) => open_app_page(state_rc, &app),
        Entry::ActionIn(option, apps) => open_action(state_rc, option, &apps),
        Entry::AppShortcut(app, keys) => open_app_shortcut(state_rc, &app, &keys),
        Entry::Category(category) => open_category(state_rc, Some(category)),
        Entry::NewWheel => crate::ui::action_wheels::new_wheel(state_rc),
        Entry::Own(own) => open_own(state_rc, &own),
    }
}

/// Adds a gesture's row to a list, and to what the list shows, giving it the focus if it's the one
/// named.
fn add_gesture_row(
    state_rc: &Rc<RefCell<AppState>>,
    list: &gtk::ListBox,
    entries: &mut Vec<Entry>,
    gesture: &Gesture,
    select_name: Option<&str>,
) {
    let row = create_gesture_row(gesture, state_rc, false);
    list.append(&row);
    entries.push(Entry::Gesture(gesture.id.clone()));
    if select_name == Some(gesture.name.as_str()) {
        row.grab_focus();
        scroll_to(&row);
    }
}

/// Takes the gestures out of `left` that `is_its` says are an action's, in their order.
fn take_gestures(left: &mut Vec<Gesture>, is_its: impl Fn(&Gesture) -> bool) -> Vec<Gesture> {
    let (taken, kept) = std::mem::take(left).into_iter().partition(|g| is_its(g));
    *left = kept;
    taken
}

/// Shows what's in the category open, if one is: each action, with its gesture's drawing if it has
/// one, in the order they're offered. Those of one's own, like a command, follow the action they're
/// made with. The gesture named, such as the one just saved, gets the focus.
fn refresh_category_page(state_rc: &Rc<RefCell<AppState>>, select_name: Option<&str>) {
    let state = state_rc.borrow();
    let (Some(page), Some(category)) = (state.category_page.clone(), state.open_category) else {
        return;
    };
    for list in [&page.apart, &page.actions] {
        while let Some(child) = list.first_child() {
            list.remove(&child);
        }
    }
    let (mut apart_shown, mut actions_shown) = (Vec::new(), Vec::new());

    // Every action, those with a gesture too, as a gesture shows on its action's row.
    let found = find_suggestions(&state.action_options, &[], "");
    let gestures_in = gestures_by_category(&state.config.gestures, &state.action_options);
    let (apart, found) = arrange_suggestions(found, false, Some(category), &gestures_in);

    if category == Category::InsideApps {
        // Every app, those Gestos tells by their windows among them, as each opens its own page,
        // by name, in one list, with how many gestures are made inside it.
        for (app, name) in apps_to_be_inside(&state) {
            page.actions.append(&app_row_named(&state, &app, &format!("Actions inside {name}")));
            actions_shown.push(Entry::AppPage(app));
        }
    } else {
        let mut left = get_visible_gestures(&state, Some(category));
        for option in &apart {
            let row = suggestion_row(option, &state.extension_status, "");
            row.add_css_class("build-your-own");
            page.apart.append(&row);
            apart_shown.push(Entry::Action(option.clone()));
            let own = take_gestures(&mut left, |g| {
                g.actions.first().is_some_and(|action| crate::actions::action_matches(action, option))
            });
            for gesture in &own {
                add_gesture_row(state_rc, &page.apart, &mut apart_shown, gesture, select_name);
            }
            // Those without a gesture, for every app: the others are on their apps' pages.
            for own in own_actions::without_gesture(&state.config.own_actions, &state.config.gestures) {
                let action = own_actions::action_of(own);
                if own.apps.is_empty() && action.is_some_and(|action| own_actions::is_made_with(&action, option)) {
                    page.apart.append(&own_row(own));
                    apart_shown.push(Entry::Own(own.clone()));
                }
            }
        }
        // The apps' own shortcuts are on their pages, which "Actions inside Apps" leads to, after
        // the custom shortcut, as both are for shortcuts this page doesn't list.
        if category == Category::KeyboardShortcuts {
            let row = category_row_named(Category::InsideApps, "Shortcuts in Apps", 0);
            row.add_css_class("build-your-own");
            page.apart.append(&row);
            apart_shown.push(Entry::Category(Category::InsideApps));
        }
        // Wheels are made here, as custom shortcuts are on their page.
        if category == Category::Wheels {
            let option = crate::state::EditorActionOption {
                category: 7,
                action_type: gestos::config::ActionType::OpenActionWheel(String::new()),
                name: "New Wheel".to_string(),
                tooltip: String::new(),
            };
            let row = suggestion_row(&option, &state.extension_status, "");
            row.add_css_class("build-your-own");
            page.apart.append(&row);
            apart_shown.push(Entry::NewWheel);
        }
        for suggestion in &found {
            match suggestion {
                Suggestion::Action(option) => {
                    let its = take_gestures(&mut left, |g| {
                        g.actions.first().is_some_and(|action| crate::suggestions::is_action_of(action, option))
                    });
                    if its.is_empty() {
                        page.actions.append(&suggestion_row(option, &state.extension_status, ""));
                        actions_shown.push(Entry::Action(option.clone()));
                    }
                    for gesture in &its {
                        add_gesture_row(state_rc, &page.actions, &mut actions_shown, gesture, select_name);
                    }
                }
                Suggestion::Category(category, count) => {
                    page.actions.append(&category_row(*category, *count));
                    actions_shown.push(Entry::Category(*category));
                }
                Suggestion::Own(own) => {
                    page.actions.append(&own_row(own));
                    actions_shown.push(Entry::Own(own.clone()));
                }
                Suggestion::App(app) => {
                    page.actions.append(&app_row(&state, app));
                    actions_shown.push(Entry::AppPage(app.clone()));
                }
            }
        }
        // Any whose action isn't offered here, last.
        for gesture in &left {
            add_gesture_row(state_rc, &page.actions, &mut actions_shown, gesture, select_name);
        }
    }
    page.apart.set_visible(!apart_shown.is_empty());
    page.actions.set_visible(!actions_shown.is_empty());
    *page.shown.borrow_mut() = (apart_shown, actions_shown);
}

/// A category, with how many gestures there are in it, if any, which opens its page.
fn category_row(category: Category, count: usize) -> gtk::ListBoxRow {
    category_row_named(category, category.name(), count)
}

/// A category's row under a name of its own, where the page it's on says what it leads to.
fn category_row_named(category: Category, title: &str, count: usize) -> gtk::ListBoxRow {
    let row = gtk::ListBoxRow::new();
    let row_box = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    row_box.set_margin_start(16);
    row_box.set_margin_end(16);
    row_box.set_margin_top(12);
    row_box.set_margin_bottom(12);
    row_box.append(&category.icon());
    let name = gtk::Label::new(Some(title));
    name.set_xalign(0.0);
    name.set_hexpand(true);
    row_box.append(&name);
    let count_label = gtk::Label::new(Some(&count.to_string()));
    count_label.add_css_class("dim-label");
    count_label.set_visible(count > 0);
    row_box.append(&count_label);
    row_box.append(&chevron());
    row.set_child(Some(&row_box));
    row
}

/// A banner across the top of the window, right under the header bar, while the extension running
/// is older than this Gestos, as that lasts until it's updated. It has a short title, and a button
/// for what updates it, as libadwaita's banners do from 1.3 on.
#[derive(Clone)]
pub struct ExtensionBanner {
    area: gtk::Box,
    title: gtk::Label,
    button: gtk::Button,
}

impl ExtensionBanner {
    fn new() -> Self {
        let area = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        area.add_css_class("extension-banner");
        area.set_visible(false);
        let content = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        content.set_hexpand(true);
        content.set_halign(gtk::Align::Center);
        area.append(&content);
        let title = gtk::Label::new(None);
        title.set_wrap(true);
        title.set_justify(gtk::Justification::Center);
        content.append(&title);
        let button = gtk::Button::new();
        button.set_valign(gtk::Align::Center);
        content.append(&button);
        ExtensionBanner { area, title, button }
    }

    fn show(&self, status: &crate::extension::ExtensionStatus) {
        use crate::extension::{ExtensionStatus, OldCopy};
        let (title, button) = match status {
            ExtensionStatus::Outdated(OldCopy::Replaced) => {
                ("Log out to finish updating the GNOME extension", Some("_Log Out"))
            }
            ExtensionStatus::Outdated(OldCopy::InUserFolder(_)) => {
                ("An old copy of the GNOME extension is in use", Some("_Remove Old Copy"))
            }
            ExtensionStatus::Outdated(OldCopy::NotReplaced) => {
                ("The GNOME extension is older than Gestos", None)
            }
            _ => {
                self.area.set_visible(false);
                return;
            }
        };
        self.title.set_text(title);
        if let Some(label) = button {
            self.button.set_label(label);
            self.button.set_use_underline(true);
        }
        self.button.set_visible(button.is_some());
        self.area.set_visible(true);
    }
}

/// What the banner's button does, for the status shown when it's clicked.
fn update_extension(state_rc: &Rc<RefCell<AppState>>) {
    use crate::extension::{ExtensionStatus, OldCopy};
    let status = state_rc.borrow().extension_status.clone();
    match status {
        ExtensionStatus::Outdated(OldCopy::Replaced) => {
            let conn = state_rc.borrow().dbus_conn.clone();
            if let Some(Err(e)) = conn.map(|conn| crate::extension::log_out(&conn)) {
                eprintln!("Could not log out: {e}");
            }
        }
        ExtensionStatus::Outdated(OldCopy::InUserFolder(copy)) => {
            // To the trash, so that it can be put back.
            match crate::extension::trash_copy(&copy) {
                Ok(()) => refresh_extension_status(state_rc),
                Err(e) => eprintln!("Could not remove {}: {e}", copy.display()),
            }
        }
        _ => {}
    }
}

/// The label of a row that makes something, once it has asked for more: with an ellipsis, as
/// GNOME's labels have for that.
fn asks_more(label: &str) -> String {
    if label.ends_with('…') {
        label.to_string()
    } else {
        format!("{label}…")
    }
}

fn suggestion_row(
    option: &crate::state::EditorActionOption,
    status: &crate::extension::ExtensionStatus,
    query: &str,
) -> gtk::ListBoxRow {
    let row = gtk::ListBoxRow::new();
    let row_box = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    row_box.set_margin_start(16);
    row_box.set_margin_end(16);
    row_box.set_margin_top(12);
    row_box.set_margin_bottom(12);

    let icon = match crate::ui::app_picker::opened_app(&option.action_type) {
        Some(app) => crate::ui::app_picker::app_icon(app, 16),
        None => {
            let (icon_name, icon_class) = get_action_category_icon(&option.action_type);
            let icon = gtk::Image::from_icon_name(&icon_name);
            icon.add_css_class(icon_class);
            icon
        }
    };
    row_box.append(&icon);
    let text = gtk::Box::new(gtk::Orientation::Vertical, 2);
    text.set_hexpand(true);
    text.set_valign(gtk::Align::Center);
    // An advanced action or a keyboard shortcut created from a search is named after it, so they
    // offer to create that.
    let title = match &option.action_type {
        gestos::config::ActionType::Keyboard(steps) if steps.is_empty() => {
            crate::ui::editor::name_from_search(query, &option.name)
                .map(|name| format!("Create Advanced Action: \u{201c}{name}\u{201d}"))
        }
        gestos::config::ActionType::Keypress(keys) if keys.is_empty() => {
            crate::ui::editor::name_from_search(query, &option.name)
                .map(|name| format!("Create Keyboard Shortcut: \u{201c}{name}\u{201d}"))
        }
        _ => None,
    };
    let makes_new = own_actions::makes_own(option)
        || matches!(&option.action_type, gestos::config::ActionType::OpenActionWheel(id) if id.is_empty());
    let label = title.unwrap_or_else(|| option.name.clone());
    let label = if makes_new || crate::actions::is_other_folder(option) { asks_more(&label) } else { label };
    let name = gtk::Label::new(Some(&label));
    name.set_xalign(0.0);
    name.set_ellipsize(gtk::pango::EllipsizeMode::End);
    text.append(&name);
    if let Some(note) = extension_note(&option.action_type, status) {
        let subtitle = gtk::Label::new(Some(note));
        subtitle.add_css_class("dim-label");
        subtitle.add_css_class("caption");
        subtitle.set_xalign(0.0);
        subtitle.set_wrap(true);
        text.append(&subtitle);
    }
    row_box.append(&text);
    // One that makes something says so, and the others open their details.
    row_box.append(&if makes_new { gtk::Image::from_icon_name("list-add-symbolic") } else { chevron() });

    row.set_child(Some(&row_box));
    row
}

/// The row of an action the user made that has no gesture.
fn own_row(own: &OwnAction) -> gtk::ListBoxRow {
    let row = gtk::ListBoxRow::new();
    let row_box = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    row_box.set_margin_start(16);
    row_box.set_margin_end(16);
    row_box.set_margin_top(12);
    row_box.set_margin_bottom(12);
    let icon = match own_actions::action_of(own) {
        // As its gesture's row would show it: an advanced action by what it starts with.
        Some(gestos::config::ActionType::Keyboard(steps)) if !steps.is_empty() => {
            crate::ui::keyboard_steps::step_icon(&steps[0]).to_string()
        }
        Some(action) => get_action_category_icon(&action).0.to_string(),
        None => "dialog-question-symbolic".to_string(),
    };
    row_box.append(&gtk::Image::from_icon_name(&icon));
    let name = gtk::Label::new(Some(&own_actions::title(own)));
    name.set_xalign(0.0);
    name.set_hexpand(true);
    name.set_ellipsize(gtk::pango::EllipsizeMode::End);
    row_box.append(&name);
    row_box.append(&chevron());
    row.set_child(Some(&row_box));
    row
}

/// Shows an action the user just made in its list, where its gesture can be set: on the page
/// open, or, made from a search, on its category's.
pub fn show_own_action(state_rc: &Rc<RefCell<AppState>>, own: &OwnAction) {
    let category = {
        let state = state_rc.borrow();
        let action = own_actions::action_of(own);
        let made_with = state
            .action_options
            .iter()
            .find(|option| action.as_ref().is_some_and(|action| own_actions::is_made_with(action, option)));
        (state.open_category.is_none() && state.app_page.is_none())
            .then(|| made_with.map(crate::suggestions::category_of))
            .flatten()
    };
    refresh_gesture_list(state_rc, None);
    if let Some(category) = category {
        open_category(state_rc, Some(category));
    }
    let title = own_actions::title(own);
    let state = state_rc.borrow();
    let page = match (&state.app_page, &state.category_page) {
        (Some(page), _) => page.content.clone().upcast::<gtk::Widget>(),
        (None, Some(page)) => page.apart.clone().upcast(),
        (None, None) => return,
    };
    drop(state);
    if let Some(row) = row_titled(&page, &title) {
        row.grab_focus();
        scroll_to(&row);
    }
}

/// The row in a page's lists that has this title.
fn row_titled(widget: &gtk::Widget, title: &str) -> Option<gtk::ListBoxRow> {
    if let Some(label) = widget.downcast_ref::<gtk::Label>() {
        return (label.text() == title)
            .then(|| label.ancestor(gtk::ListBoxRow::static_type()).and_downcast())
            .flatten();
    }
    let mut child = widget.first_child();
    while let Some(inside) = child {
        if let Some(row) = row_titled(&inside, title) {
            return Some(row);
        }
        child = inside.next_sibling();
    }
    None
}

/// Scrolls the window to a row just made, so that it's seen, once it has its place: until then
/// it has no size, as a new row isn't laid out until the next frame.
pub fn scroll_to(row: &gtk::ListBoxRow) {
    row.add_tick_callback(|row, _| {
        if row.height() == 0 {
            return glib::ControlFlow::Continue;
        }
        let scrolled = row.ancestor(gtk::ScrolledWindow::static_type()).and_downcast::<gtk::ScrolledWindow>();
        // The scrolled content, where the row's place doesn't depend on the scrolling.
        let content = scrolled.as_ref().and_then(|s| s.child()).and_then(|viewport| viewport.first_child());
        if let (Some(scrolled), Some(content)) = (scrolled, content) {
            if let Some(bounds) = row.compute_bounds(&content) {
                let adjustment = scrolled.vadjustment();
                let (top, height) = (bounds.y() as f64, bounds.height() as f64);
                let page = adjustment.page_size();
                // Centered, unless it's already in sight.
                if top < adjustment.value() || top + height > adjustment.value() + page {
                    adjustment.set_value(top - (page - height).max(0.0) / 2.0);
                }
            }
        }
        glib::ControlFlow::Break
    });
}

/// Below the gestures found, offers the actions that match the search but no gesture uses yet.
fn refresh_suggestions(state_rc: &Rc<RefCell<AppState>>, no_gestures_shown: bool) {
    let state = state_rc.borrow();
    for list in [&state.suggestion_list, &state.apart_list] {
        while let Some(child) = list.first_child() {
            list.remove(&child);
        }
    }

    let query = state.search_entry.text().to_string();
    let searching = !query.trim().is_empty();
    // Without a search, the actions are in their categories, in the sidebar.
    if !searching {
        state.suggestion_box.set_visible(false);
        drop(state);
        let mut state = state_rc.borrow_mut();
        state.visible_apart = Vec::new();
        state.visible_suggestions = Vec::new();
        return;
    }
    let found = find_suggestions(&state.action_options, &state.config.gestures, &query);
    let gestures_in = gestures_by_category(&state.config.gestures, &state.action_options);
    let (apart, mut found) = arrange_suggestions(found, searching, None, &gestures_in);
    // An app searched for by its name leads to what's done inside it, after opening it, if that's
    // still offered, or first.
    if searching {
        let apps = apps_to_be_inside(&state)
            .into_iter()
            // By a word of its name starting with what's searched, so that a letter or two don't
            // bring every app.
            .filter(|(_, name)| {
                let name = name.to_lowercase();
                let first = query.trim().to_lowercase();
                let first = first.split_whitespace().next().unwrap_or_default().to_string();
                search_matches(&name, &query)
                    && name.split(|c: char| !c.is_alphanumeric()).any(|word| word.starts_with(&first))
            })
            .map(|(app, _)| app)
            .collect::<Vec<_>>();
        for (index, app) in apps.into_iter().enumerate() {
            let opens = found.iter().position(|suggestion| {
                matches!(suggestion, Suggestion::Action(option)
                    if crate::ui::app_picker::opened_app(&option.action_type) == Some(app.as_str()))
            });
            found.insert(opens.map_or(index, |opens| opens + 1), Suggestion::App(app));
        }
    }
    // Those the user made come first, as they're what they'd call them.
    let own = own_actions::without_gesture(&state.config.own_actions, &state.config.gestures)
        .filter(|own| search_matches(&own_actions::title(own), &query))
        .map(|own| Suggestion::Own(own.clone()));
    found.splice(0..0, own);
    for option in &apart {
        let row = suggestion_row(option, &state.extension_status, &query);
        row.add_css_class("build-your-own");
        state.apart_list.append(&row);
    }
    state.apart_list.set_visible(!apart.is_empty());
    for suggestion in &found {
        let row = match suggestion {
            Suggestion::Action(option) => suggestion_row(option, &state.extension_status, &query),
            Suggestion::Own(own) => own_row(own),
            Suggestion::Category(category, count) => category_row(*category, *count),
            Suggestion::App(app) => {
                let title = format!("Actions inside {}", crate::ui::app_picker::app_name(app));
                app_row_named(&state, app, &title)
            }
        };
        state.suggestion_list.append(&row);
    }
    state.suggestion_list.set_visible(!found.is_empty());

    state
        .suggestion_no_match
        .set_text(&format!("No gestures match \u{201c}{}\u{201d}.", query.trim()));
    state
        .suggestion_no_match
        .set_visible(no_gestures_shown && !query.trim().is_empty());
    let any = !found.is_empty() || !apart.is_empty();
    state.suggestion_box.set_visible(any);
    if no_gestures_shown && any {
        state.empty_state_box.set_visible(false);
    }
    drop(state);
    let mut state = state_rc.borrow_mut();
    state.visible_apart = apart;
    state.visible_suggestions = found;
}

pub fn refresh_extension_status(state_rc: &Rc<RefCell<AppState>>) {
    let status = crate::extension::status(state_rc.borrow().dbus_conn.as_ref());
    if state_rc.borrow().extension_status != status {
        state_rc.borrow().extension_banner.show(&status);
        state_rc.borrow_mut().extension_status = status;
        refresh_gesture_list(state_rc, None);
    }
}

/// Shows a gesture just made from the search of "Your Gestures" in its list there, which the search
/// that found its action would hide, so it's cleared.
pub fn show_new_gesture(state_rc: &Rc<RefCell<AppState>>, name: &str) {
    let search = state_rc.borrow().search_entry.clone();
    if !search.text().is_empty() {
        // Shown once the search is cleared, which takes a moment.
        state_rc.borrow_mut().show_after_search = Some(name.to_string());
        search.set_text("");
    }
    refresh_gesture_list(state_rc, Some(name));
}

pub fn refresh_gesture_list(state_rc: &Rc<RefCell<AppState>>, select_name: Option<&str>) {
    let no_gestures_shown = show_gestures(state_rc, select_name);
    refresh_suggestions(state_rc, no_gestures_shown);
    refresh_sidebar(state_rc);
    refresh_category_page(state_rc, select_name);
    refresh_app_page(state_rc, select_name);
}

/// Shows the gestures that match the search. The one named, such as the one just saved, gets the
/// focus, so that the keyboard carries on from it.
/// Gestures by the category of what they do, in the categories' order, those that work only inside
/// some apps in theirs, or None when they're all in the same one, which needs no grouping.
fn by_category(state: &AppState, gestures: &[Gesture]) -> Option<Vec<(Category, Vec<Gesture>)>> {
    let mut groups: Vec<(Category, Vec<Gesture>)> = Vec::new();
    for gesture in gestures {
        let category = if gesture.apps.is_empty() {
            action_category(gesture, &state.action_options).unwrap_or(Category::Other)
        } else {
            Category::InsideApps
        };
        match groups.iter_mut().find(|(other, _)| *other == category) {
            Some((_, in_it)) => in_it.push(gesture.clone()),
            None => groups.push((category, vec![gesture.clone()])),
        }
    }
    if groups.len() < 2 {
        return None;
    }
    groups.sort_by_key(|(category, _)| *category);
    Some(groups)
}

fn show_gestures(state_rc: &Rc<RefCell<AppState>>, select_name: Option<&str>) -> bool {
    let state = state_rc.borrow();

    // Clear list
    while let Some(child) = state.main_list.first_child() {
        state.main_list.remove(&child);
    }
    while let Some(child) = state.gesture_groups.first_child() {
        state.gesture_groups.remove(&child);
    }
    let visible = get_visible_gestures(&state, None);
    let mut focused = false;

    let searching = !state.search_entry.text().trim().is_empty();
    // With no gestures at all, the page is left to the arrows, which say it.
    let none_yet = visible.is_empty() && !searching;
    state.empty_arrows.set_visible(none_yet);
    if none_yet {
        state.empty_state_box.set_visible(false);
        state.main_list.set_visible(false);
        state.empty_arrows.queue_draw();
    } else if visible.is_empty() {
        state.empty_state_box.set_icon_name(Some(if searching { "edit-find-symbolic" } else { "input-mouse-symbolic" }));
        state.empty_state_box.set_title(if searching { "Nothing Found" } else { "No Gestures" });
        state.empty_state_box.set_description(Some(if searching {
            "Try different words."
        } else {
            "Pick a category and give one of its actions a gesture."
        }));
        state.empty_state_box.set_visible(true);
        state.main_list.set_visible(false);
    } else if let Some(groups) = by_category(&state, &visible) {
        state.empty_state_box.set_visible(false);
        state.main_list.set_visible(false);
        for (category, gestures) in groups {
            let heading = gtk::Label::new(Some(category.name()));
            heading.add_css_class("section-header");
            heading.set_xalign(0.0);
            state.gesture_groups.append(&heading);
            let list = gtk::ListBox::new();
            list.add_css_class("boxed-list");
            list.set_selection_mode(gtk::SelectionMode::None);
            list.set_margin_bottom(24);
            for gesture in &gestures {
                let row = create_gesture_row(gesture, state_rc, true);
                list.append(&row);
                if select_name == Some(gesture.name.as_str()) {
                    focused = row.grab_focus();
                    scroll_to(&row);
                }
            }
            let ids: Vec<String> = gestures.iter().map(|g| g.id.clone()).collect();
            let state_edit = Rc::downgrade(state_rc);
            list.connect_row_activated(move |_, row| {
                let Some(state_rc) = state_edit.upgrade() else { return };
                let gesture = ids.get(row.index() as usize).and_then(|id| {
                    state_rc.borrow().config.gestures.iter().find(|g| &g.id == id).cloned()
                });
                if let Some(gesture) = gesture {
                    open_gesture(&state_rc, gesture);
                }
            });
            state.gesture_groups.append(&list);
        }
    } else {
        state.empty_state_box.set_visible(false);
        state.main_list.set_visible(true);

        for gesture in &visible {
            let row = create_gesture_row(gesture, state_rc, true);
            state.main_list.append(&row);

            if select_name == Some(gesture.name.as_str()) {
                focused = row.grab_focus();
                scroll_to(&row);
            }
        }
    }
    // One the search hides can't take it, so it goes back to the search.
    if select_name.is_some() && !focused {
        state.search_entry.grab_focus();
    }
    visible.is_empty()
}
pub fn show_about_dialog<W: IsA<gtk::Window>>(parent: &W) {
    let dialog = adw::AboutWindow::builder()
        .transient_for(parent)
        .modal(true)
        .application_name("Gestos")
        .application_icon("gestos")
        .version(env!("GESTOS_SHOWN_VERSION"))
        .comments("Mouse gestures for Linux")
        .developer_name("Lucas Augusto Deters")
        .developers(["Lucas Augusto Deters <lucasdeters@gmail.com>"])
        .website("https://github.com/deters/gestos")
        .issue_url("https://github.com/deters/gestos/issues")
        .license_type(gtk::License::Gpl20)
        .build();
    crate::ui::components::close_with_ctrl_w(&dialog);
    dialog.present();
}

const SHORTCUTS_UI: &str = r#"<interface>
  <object class="GtkShortcutsWindow" id="shortcuts">
    <property name="modal">1</property>
    <child>
      <object class="GtkShortcutsSection">
        <property name="section-name">shortcuts</property>
        <child>
          <object class="GtkShortcutsGroup">
            <property name="title">General</property>
            <child>
              <object class="GtkShortcutsShortcut">
                <property name="title">Search</property>
                <property name="accelerator">&lt;Control&gt;f</property>
              </object>
            </child>
            <child>
              <object class="GtkShortcutsShortcut">
                <property name="title">Settings</property>
                <property name="accelerator">&lt;Control&gt;comma</property>
              </object>
            </child>
            <child>
              <object class="GtkShortcutsShortcut">
                <property name="title">Keyboard Shortcuts</property>
                <property name="accelerator">&lt;Control&gt;question</property>
              </object>
            </child>
            <child>
              <object class="GtkShortcutsShortcut">
                <property name="title">Close Window</property>
                <property name="accelerator">&lt;Control&gt;w</property>
              </object>
            </child>
            <child>
              <object class="GtkShortcutsShortcut">
                <property name="title">Quit</property>
                <property name="accelerator">&lt;Control&gt;q</property>
              </object>
            </child>
          </object>
        </child>
      </object>
    </child>
  </object>
</interface>"#;

fn show_shortcuts_window(parent: &gtk::ApplicationWindow) {
    let builder = gtk::Builder::from_string(SHORTCUTS_UI);
    let window: gtk::ShortcutsWindow = builder.object("shortcuts").expect("shortcuts window");
    window.set_transient_for(Some(parent));
    crate::ui::components::close_with_ctrl_w(&window);
    window.present();
}

/// The window's keyboard shortcuts, as actions, the way GNOME's own apps have them. Dialogs aren't
/// part of the app, so in them Ctrl+Q does nothing, and their unsaved changes are never lost to it.
fn add_actions(app: &gtk::Application, state: &Rc<RefCell<AppState>>) {
    let window = state.borrow().window.clone();

    // The search is on the page of every gesture, which it shows first.
    let search = gtk::gio::SimpleAction::new("search", None);
    let state_search = Rc::downgrade(state);
    search.connect_activate(move |_, _| {
        let Some(state) = state_search.upgrade() else { return };
        let elsewhere = state.borrow().open_category.is_some() || state.borrow().setup_page.is_some();
        if elsewhere {
            open_category(&state, None);
        }
        let state = state.borrow();
        state.leaflet.set_visible_child_name(CONTENT);
        state.search_entry.grab_focus();
    });
    window.add_action(&search);

    let preferences = gtk::gio::SimpleAction::new("preferences", None);
    let state_preferences = Rc::clone(state);
    preferences.connect_activate(move |_, _| {
        open_setup_page(&state_preferences, SetupPage::Settings);
        state_preferences.borrow().leaflet.set_visible_child_name(CONTENT);
    });
    app.add_action(&preferences);

    let shortcuts = gtk::gio::SimpleAction::new("shortcuts", None);
    let shortcuts_parent = window.clone();
    shortcuts.connect_activate(move |_, _| show_shortcuts_window(&shortcuts_parent));
    app.add_action(&shortcuts);

    // Gestures keep working once Gestos is closed, as the daemon runs them.
    let quit = gtk::gio::SimpleAction::new("quit", None);
    let quit_app = app.clone();
    quit.connect_activate(move |_, _| quit_app.quit());
    app.add_action(&quit);

    app.set_accels_for_action("win.search", &["<Control>f"]);
    app.set_accels_for_action("app.preferences", &["<Control>comma"]);
    app.set_accels_for_action("app.shortcuts", &["<Control>question"]);
    app.set_accels_for_action("window.close", &["<Control>w"]);
    app.set_accels_for_action("app.quit", &["<Control>q"]);
}

/// Holds the window's content at the width it reads best at, with room at the sides, and lets it
/// narrow along with the window.
fn clamped(child: &impl IsA<gtk::Widget>) -> adw::Clamp {
    let clamp = adw::Clamp::new();
    clamp.set_maximum_size(500);
    clamp.set_tightening_threshold(500);
    clamp.set_margin_start(24);
    clamp.set_margin_end(24);
    clamp.set_child(Some(child));
    clamp
}

/// The actions to make gestures for. Reading the desktop's action lists can be slow, so it doesn't
/// happen on the UI thread.
pub fn load_action_options(state: &Rc<RefCell<AppState>>) {
    let load_options = gtk::gio::spawn_blocking(|| {
        let mut options = get_static_action_options();
        options.extend(fetch_gnome_action_options());
        options.extend(fetch_kde_action_options());
        options.extend(app_action_options());
        options.extend(crate::actions::folder_action_options());
        // Templates for any app are offered as other actions are, and the others on their apps'
        // pages only.
        let (for_some_apps, for_any): (Vec<_>, Vec<_>) =
            crate::action_templates::load().into_iter().partition(|template| !template.apps.is_empty());
        options.extend(for_any.iter().map(crate::action_templates::option));
        (options, for_some_apps)
    });
    let state_options = Rc::clone(state);
    glib::spawn_future_local(async move {
        if let Ok((options, app_templates)) = load_options.await {
            let mut state = state_options.borrow_mut();
            // Templates turned off in Settings aren't offered.
            let disabled = state.config.disabled_templates.clone();
            let off = |id: &str| disabled.iter().any(|disabled| disabled == id);
            state.action_options = options
                .into_iter()
                .filter(|option| !matches!(&option.action_type, gestos::config::ActionType::Template(id) if off(id)))
                .collect();
            state.app_templates = app_templates.into_iter().filter(|template| !off(&template.id)).collect();
            let wheels = crate::ui::action_wheels::wheel_options(&state.config);
            state.action_options.extend(wheels);
            drop(state);
            refresh_gesture_list(&state_options, None);
        }
    });
}

pub fn build_ui(app: &gtk::Application) {
    let window = adw::ApplicationWindow::new(app);
    window.set_title(Some("Gestos"));
    println!("gestos: Main window opened, in PID {}.", std::process::id());
    window.connect_destroy(|_| println!("gestos: Main window closed, in PID {}.", std::process::id()));
    // Wide enough for the sidebar beside a page as wide as it reads best at. Narrower, the sidebar
    // and the page take turns, as in GNOME's Settings.
    window.set_default_size(880, 700);

    // The sidebar: the page of every gesture, then the categories, as GNOME's Settings lists its
    // pages, and last, apart, the pages that set Gestos up, with Settings.
    let sidebar_header = adw::HeaderBar::new();
    let sidebar = gtk::ListBox::new();
    sidebar.add_css_class("navigation-sidebar");
    sidebar.set_selection_mode(gtk::SelectionMode::Single);
    // The categories under a heading of their own, apart from the gestures.
    sidebar.set_header_func(|row, _| {
        if row.index() == 1 {
            let heading = gtk::Label::new(Some("Actions"));
            heading.add_css_class("caption-heading");
            heading.add_css_class("dim-label");
            heading.set_xalign(0.0);
            heading.set_margin_start(12);
            heading.set_margin_top(12);
            heading.set_margin_bottom(6);
            row.set_header(Some(&heading));
        } else if row.widget_name() == FIRST_SETUP_ROW {
            let line = gtk::Separator::new(gtk::Orientation::Horizontal);
            line.set_margin_top(6);
            line.set_margin_bottom(6);
            row.set_header(Some(&line));
        } else {
            row.set_header(None::<&gtk::Widget>);
        }
    });
    let sidebar_scrolled = gtk::ScrolledWindow::new();
    sidebar_scrolled.set_hscrollbar_policy(gtk::PolicyType::Never);
    sidebar_scrolled.set_vexpand(true);
    sidebar_scrolled.set_child(Some(&sidebar));
    let sidebar_box = gtk::Box::new(gtk::Orientation::Vertical, 0);
    sidebar_box.set_width_request(240);
    sidebar_box.append(&sidebar_header);
    sidebar_box.append(&sidebar_scrolled);

    // The page the sidebar picks, with its name in the header, and the back button: from an app's
    // page to its category's, or to the sidebar while they take turns.
    let content_header = adw::HeaderBar::new();
    let content_title = adw::WindowTitle::new(GESTURES_PAGE_TITLE, "");
    content_header.set_title_widget(Some(&content_title));
    let back_button = gtk::Button::from_icon_name("go-previous-symbolic");
    back_button.set_tooltip_text(Some("Back"));
    back_button.update_property(&[gtk::accessible::Property::Label("Back")]);
    back_button.set_visible(false);
    content_header.pack_start(&back_button);

    // The page of every gesture, with the search.
    let content_vbox = gtk::Box::new(gtk::Orientation::Vertical, 0);
    content_vbox.add_css_class("main-window-content");
    // A category's page takes its place, and an app's slides in over its category's, and back out.
    let pages = gtk::Stack::new();
    pages.set_vexpand(true);
    // Over it while there are no gestures, the arrows to the sidebar's places.
    let main_overlay = gtk::Overlay::new();
    main_overlay.set_child(Some(&content_vbox));
    pages.add_named(&main_overlay, Some(MAIN_PAGE));
    let content_box = gtk::Box::new(gtk::Orientation::Vertical, 0);
    content_box.set_hexpand(true);
    content_box.set_width_request(360);
    content_box.add_css_class("main-window-content");
    content_box.append(&content_header);
    content_box.append(&pages);

    let leaflet = adw::Leaflet::new();
    leaflet.set_can_navigate_back(true);
    leaflet.append(&sidebar_box).set_name(Some(SIDEBAR));
    leaflet.append(&gtk::Separator::new(gtk::Orientation::Vertical)).set_navigatable(false);
    leaflet.append(&content_box).set_name(Some(CONTENT));
    leaflet.set_visible_child(&content_box);
    // The window's buttons are on the header of the side shown, or on both ends while side by side.
    leaflet.bind_property("folded", &sidebar_header, "show-end-title-buttons").sync_create().build();
    leaflet.bind_property("folded", &content_header, "show-start-title-buttons").sync_create().build();
    // Over it all, the tour, when it shows.
    let tour_host = gtk::Overlay::new();
    tour_host.set_child(Some(&leaflet));
    let toasts = adw::ToastOverlay::new();
    toasts.set_child(Some(&tour_host));
    window.set_content(Some(&toasts));
    let window: gtk::ApplicationWindow = window.upcast();

    // The search stays visible, since it's also how new gestures start. Typing anywhere in the
    // window goes to it.
    let search_entry = gtk::SearchEntry::new();
    search_entry.set_margin_top(12);
    search_entry.set_margin_bottom(12);
    search_entry.set_placeholder_text(Some("Search gestures and actions…"));
    search_entry.set_key_capture_widget(Some(&window));
    search_entry.connect_stop_search(|entry| entry.set_text(""));
    let search_clamp = clamped(&search_entry);
    content_vbox.append(&search_clamp);

    let scrolled = gtk::ScrolledWindow::new();
    scrolled.set_vexpand(true);
    // Over the page while there are no gestures: arrows to the sidebar's places, drawn where its
    // rows are, as it scrolls and the window changes size.
    let empty_arrows = {
        let sidebar = sidebar.downgrade();
        crate::ui::empty_gestures::area(move || {
            let rows: Vec<gtk::Widget> = sidebar
                .upgrade()
                .map(|sidebar| {
                    let mut rows = Vec::new();
                    let mut index = 0;
                    while let Some(row) = sidebar.row_at_index(index) {
                        rows.push(row.upcast::<gtk::Widget>());
                        index += 1;
                    }
                    rows
                })
                .unwrap_or_default();
            // The row of every gesture, the categories, then the setup pages, Settings last.
            let setups = SetupPage::ALL.len();
            let actions = if rows.len() > setups + 1 { rows[1..rows.len() - setups].to_vec() } else { Vec::new() };
            crate::ui::empty_gestures::Targets {
                gestures: rows.first().cloned(),
                actions,
                settings: (rows.len() > setups).then(|| rows[rows.len() - 1].clone()),
            }
        })
    };
    empty_arrows.set_visible(false);
    {
        let arrows = empty_arrows.downgrade();
        sidebar_scrolled.vadjustment().connect_value_changed(move |_| {
            if let Some(arrows) = arrows.upgrade() {
                arrows.queue_draw();
            }
        });
    }
    main_overlay.add_overlay(&empty_arrows);
    content_vbox.append(&scrolled);

    let list_container = gtk::Box::new(gtk::Orientation::Vertical, 0);

    let main_list = gtk::ListBox::new();
    main_list.set_margin_bottom(24);
    main_list.add_css_class("boxed-list");
    main_list.set_selection_mode(gtk::SelectionMode::None);
    list_container.append(&main_list);
    let gesture_groups = gtk::Box::new(gtk::Orientation::Vertical, 0);
    list_container.append(&gesture_groups);

    let empty_state_box = adw::StatusPage::new();
    empty_state_box.set_icon_name(Some("edit-find-symbolic"));
    empty_state_box.set_vexpand(true);
    list_container.append(&empty_state_box);

    let suggestion_box = gtk::Box::new(gtk::Orientation::Vertical, 8);
    suggestion_box.set_margin_bottom(24);
    suggestion_box.set_visible(false);

    let suggestion_no_match = gtk::Label::new(None);
    suggestion_no_match.set_xalign(0.0);
    suggestion_no_match.set_margin_top(24);
    suggestion_no_match.set_margin_bottom(8);
    suggestion_box.append(&suggestion_no_match);

    let suggestion_heading = gtk::Label::new(Some("Create New Gesture"));
    suggestion_heading.add_css_class("section-header");
    suggestion_heading.set_xalign(0.0);
    suggestion_box.append(&suggestion_heading);

    let apart_list = gtk::ListBox::new();
    apart_list.add_css_class("boxed-list");
    apart_list.set_selection_mode(gtk::SelectionMode::None);
    apart_list.set_margin_bottom(16);
    suggestion_box.append(&apart_list);

    let suggestion_list = gtk::ListBox::new();
    suggestion_list.add_css_class("boxed-list");
    suggestion_list.set_selection_mode(gtk::SelectionMode::None);
    suggestion_box.append(&suggestion_list);

    list_container.append(&suggestion_box);
    scrolled.set_child(Some(&clamped(&list_container)));

    if let Err(e) = crate::system::initialize_config() {
        eprintln!("Warning: Failed to initialize configuration: {}", e);
    }
    let mut config = Configuration::load_from_defaults();
    let dbus_conn = zbus::blocking::Connection::session().ok();
    // A gesture is for one app or for all of them, so one for several becomes one for each.
    if config.split_gestures_for_several_apps(gestos::key_steps::app_name) {
        match config.save_to_file() {
            Ok(()) => crate::daemon::reload_daemon(dbus_conn.as_ref(), Some(&window)),
            Err(e) => eprintln!("Could not save the gestures made one per app: {e}"),
        }
    }

    let gesture_status = GestureStatus::new("Gestos", dbus_conn.clone());
    let extension_status = crate::extension::status(dbus_conn.as_ref());
    sidebar_header.set_title_widget(Some(gesture_status.title()));
    content_vbox.insert_child_after(&clamped(gesture_status.error_area()), Some(&search_clamp));
    let extension_banner = ExtensionBanner::new();
    extension_banner.show(&extension_status);
    content_vbox.prepend(&extension_banner.area);

    let state = Rc::new(RefCell::new(AppState {
        toasts,
        config,
        main_list,
        gesture_groups,
        search_entry,
        window,
        newly_added_gestures: Vec::new(),
        show_after_search: None,
        dbus_conn,
        empty_state_box,
        empty_arrows,
        tour_host,
        action_options: Vec::new(),
        app_templates: Vec::new(),
        visible_suggestions: Vec::new(),
        apart_list,
        visible_apart: Vec::new(),
        suggestion_box,
        suggestion_no_match,
        suggestion_list,
        extension_status,
        extension_banner: extension_banner.clone(),
        open_category: None,
        category_page: None,
        app_page: None,
        pages,
        back_button,
        leaflet,
        content_title,
        sidebar,
        sidebar_rows: Vec::new(),
        setup_page: None,
        restore_page: remembered_page(),
    }));

    // Back with the header's button, Escape, Alt+Left or the mouse's back button, as in GNOME's
    // own apps. Escape is otherwise left to the search.
    let state_back = Rc::downgrade(&state);
    state.borrow().back_button.connect_clicked(move |_| {
        if let Some(state) = state_back.upgrade() {
            go_back(&state);
        }
    });
    let keys = gtk::ShortcutController::new();
    let state_back = Rc::downgrade(&state);
    keys.add_shortcut(gtk::Shortcut::new(
        gtk::ShortcutTrigger::parse_string("Escape|<Alt>Left"),
        Some(gtk::CallbackAction::new(move |_, _| match state_back.upgrade() {
            Some(state) if go_back(&state) => glib::Propagation::Stop,
            _ => glib::Propagation::Proceed,
        })),
    ));
    state.borrow().window.add_controller(keys);
    let mouse_back = gtk::GestureClick::new();
    mouse_back.set_button(8);
    let state_back = Rc::downgrade(&state);
    mouse_back.connect_pressed(move |_, _, _, _| {
        if let Some(state) = state_back.upgrade() {
            go_back(&state);
        }
    });
    state.borrow().window.add_controller(mouse_back);
    // A row picked with the keyboard or the mouse opens its page, and while the sidebar and the page
    // take turns, clicking it shows the page.
    let state_sidebar = Rc::downgrade(&state);
    state.borrow().sidebar.connect_row_selected(move |_, row| {
        if let (Some(state), Some(row)) = (state_sidebar.upgrade(), row) {
            open_from_sidebar(&state, row.index());
        }
    });
    let state_sidebar = Rc::downgrade(&state);
    state.borrow().sidebar.connect_row_activated(move |_, row| {
        if let Some(state) = state_sidebar.upgrade() {
            open_from_sidebar(&state, row.index());
            state.borrow().leaflet.set_visible_child_name(CONTENT);
        }
    });
    let state_folded = Rc::downgrade(&state);
    state.borrow().leaflet.connect_folded_notify(move |_| {
        if let Some(Ok(state)) = state_folded.upgrade().as_ref().map(|state| state.try_borrow()) {
            update_header(&state);
        }
        // As the sidebar goes out of sight, GTK gives the focus of its row to the next one, which
        // would open that one's page. So the page shown takes it first.
        let sides = state_folded.upgrade().and_then(|state| {
            let state = state.try_borrow().ok()?;
            Some((state.window.clone(), state.sidebar.clone(), state.leaflet.clone()))
        });
        if let Some((window, sidebar, leaflet)) = sides {
            let in_sidebar = gtk::prelude::GtkWindowExt::focus(&window).is_some_and(|focus| focus.is_ancestor(&sidebar));
            if in_sidebar && leaflet.is_folded() && leaflet.visible_child_name().as_deref() == Some(CONTENT) {
                gtk::prelude::GtkWindowExt::set_focus(&window, None::<&gtk::Widget>);
            }
        }
    });
    let state_pages = Rc::downgrade(&state);
    state.borrow().pages.connect_transition_running_notify(move |_| {
        if let Some(state) = state_pages.upgrade() {
            drop_hidden_pages(&state);
        }
    });


    let state_banner = Rc::clone(&state);
    extension_banner.button.connect_clicked(move |_| update_extension(&state_banner));

    // The extension can be turned on, off, or installed elsewhere, so its status is read again
    // whenever the window comes back to the front.
    let state_active = Rc::clone(&state);
    state.borrow().window.connect_is_active_notify(move |window| {
        if window.is_active() {
            refresh_extension_status(&state_active);
        }
    });

    // Refresh initially
    refresh_gesture_list(&state, None);

    // Connect search entry
    let state_clone = Rc::clone(&state);
    state
        .borrow()
        .search_entry
        .connect_search_changed(move |_| {
            let show = state_clone.borrow_mut().show_after_search.take();
            refresh_gesture_list(&state_clone, show.as_deref());
        });

    let state_suggestion = Rc::clone(&state);
    state
        .borrow()
        .suggestion_list
        .connect_row_activated(move |_, row| {
            let suggestion = state_suggestion
                .borrow()
                .visible_suggestions
                .get(row.index() as usize)
                .cloned();
            match suggestion {
                Some(Suggestion::Action(option)) => open_action(&state_suggestion, option, &[]),
                Some(Suggestion::Own(own)) => open_own(&state_suggestion, &own),
                Some(Suggestion::App(app)) => {
                    open_category(&state_suggestion, Some(Category::InsideApps));
                    open_app_page(&state_suggestion, &app);
                }
                Some(Suggestion::Category(category, _)) => {
                    open_category(&state_suggestion, Some(category))
                }
                None => {}
            }
        });

    let state_build = Rc::clone(&state);
    state.borrow().apart_list.connect_row_activated(move |_, row| {
        let option = state_build.borrow().visible_apart.get(row.index() as usize).cloned();
        if let Some(option) = option {
            open_action(&state_build, option, &[]);
        }
    });

    load_action_options(&state);
    // Apps installed or removed while Gestos is open come and go from the list too.
    let apps = gtk::gio::AppInfoMonitor::get();
    let state_apps = Rc::downgrade(&state);
    apps.connect_changed(move |_| {
        if let Some(state) = state_apps.upgrade() {
            load_action_options(&state);
        }
    });
    // So do folders bookmarked or no longer bookmarked in Files.
    let bookmarks = gestos::folders::bookmarks_file().and_then(|file| {
        gtk::gio::File::for_path(file)
            .monitor_file(gtk::gio::FileMonitorFlags::WATCH_MOVES, gtk::gio::Cancellable::NONE)
            .ok()
    });
    if let Some(bookmarks) = &bookmarks {
        let state_bookmarks = Rc::downgrade(&state);
        bookmarks.connect_changed(move |_, _, _, event| {
            let changed = matches!(
                event,
                gtk::gio::FileMonitorEvent::ChangesDoneHint
                    | gtk::gio::FileMonitorEvent::Deleted
                    | gtk::gio::FileMonitorEvent::Created
                    | gtk::gio::FileMonitorEvent::MovedIn
                    | gtk::gio::FileMonitorEvent::Renamed
            );
            if let Some(state) = state_bookmarks.upgrade().filter(|_| changed) {
                load_action_options(&state);
            }
        });
    }
    // The monitors only say what changed for as long as they're kept.
    state.borrow().window.connect_destroy(move |_| {
        let _ = (&apps, &bookmarks);
    });


    // Connect row activation for editing
    let state_clone3 = Rc::clone(&state);
    state
        .borrow()
        .main_list
        .connect_row_activated(move |_, row| {
            let idx = row.index();
            let state_borrow = state_clone3.borrow();

            let visible_gestures = get_visible_gestures(&state_borrow, None);

            if idx >= 0 && (idx as usize) < visible_gestures.len() {
                let gesture = visible_gestures[idx as usize].clone();
                drop(state_borrow);
                open_gesture(&state_clone3, gesture);
            }
        });

    add_actions(app, &state);

    // Stylesheet injection
    let provider = gtk::CssProvider::new();
    provider.load_from_data(
        "headerbar { background: @window_bg_color; border: none; box-shadow: none; }\n\
         .main-window-content, .dialog-content { background-color: @window_bg_color; }\n\
         searchentry, entry.search { border-radius: 18px; }\n\
         .context-title { font-size: 1.5em; font-weight: bold; }\n\
         .icon-purple { color: @purple_2; }\n\
         .action-label { font-size: 0.9em; opacity: 0.7; }\n\
         .settings-row { padding: 8px; }\n\
         .section-header { font-weight: bold; margin-top: 8px; margin-bottom: 4px; }\n\
         .status-label { font-weight: bold; }\n\
         .extension-banner { padding: 6px 12px; min-height: 36px; background-color: alpha(@warning_color, 0.15); }\n\
         .keycap-small { padding: 0 4px; background-color: alpha(currentColor, 0.08); border: 1px solid alpha(currentColor, 0.15); border-radius: 4px; font-weight: bold; font-size: 0.7em; }\n\
         .keycap-row { padding: 0 6px; background-color: alpha(currentColor, 0.08); border: 1px solid alpha(currentColor, 0.15); border-radius: 4px; font-weight: bold; font-size: 0.85em; }\n\
         .keycap { padding: 6px 12px; background-color: alpha(currentColor, 0.08); border: 1px solid alpha(currentColor, 0.15); border-radius: 6px; font-weight: bold; font-size: 1.1em; }\n\
         .build-your-own label { font-weight: bold; }\n\
         .gesture-missing { border: 2px dashed alpha(@accent_color, 0.5); background: alpha(@accent_bg_color, 0.06); }\n\
         .gesture-drawn { background: alpha(currentColor, 0.04); }\n\
         .keys-recording { box-shadow: inset 0 0 0 2px @accent_bg_color; background: alpha(@accent_bg_color, 0.12); }\n\
         togglebutton.key-held, button.key-held { box-shadow: 0 0 0 3px alpha(@accent_bg_color, 0.6); }\n\
         window.draw-layer { background: rgba(0, 0, 0, 0.4); animation: draw-layer-in 150ms; }\n\
         window.draw-layer.dark { background: rgba(0, 0, 0, 0.75); }\n\
         @keyframes draw-layer-in { from { opacity: 0; } to { opacity: 1; } }\n\
         .draw-card { background: @window_bg_color; color: @window_fg_color; border: 1px solid alpha(@window_fg_color, 0.1); border-radius: 20px; padding: 28px 36px 22px 36px; box-shadow: 0 20px 40px rgba(0, 0, 0, 0.5); }\n\
         .draw-area { background: @view_bg_color; border: 1px solid alpha(@window_fg_color, 0.12); border-radius: 16px; }\n\
         window.draw-layer.dark .draw-area { background: rgb(18, 18, 36); }\n\
         .apps-chip { padding: 3px 10px; border-radius: 999px; background: alpha(@window_fg_color, 0.07); }\n\
         .step-chip { padding: 5px 12px 5px 6px; border-radius: 999px; }\n\
         .step-chip .step-mark { min-width: 18px; min-height: 18px; border-radius: 999px; font-size: 0.8em; font-weight: bold; }\n\
         .step-chip .step-text { font-weight: 600; }\n\
         window.draw-layer .step-now { background: rgb(74, 163, 255); }\n\
         window.draw-layer .step-now label { color: black; }\n\
         window.draw-layer .step-now .step-mark { background: rgba(0, 0, 0, 0.75); color: white; }\n\
         .step-done { background: alpha(@accent_bg_color, 0.25); }\n\
         .step-done .step-mark { background: alpha(@window_fg_color, 0.12); }\n\
         .step-later { background: alpha(@window_fg_color, 0.07); }\n\
         window.draw-layer .step-later label { color: alpha(@window_fg_color, 0.6); }\n\
         .step-later .step-mark { background: alpha(@window_fg_color, 0.12); }\n\
         .welcome-drawing { border: 1.5px dashed alpha(@accent_color, 0.35); border-radius: 12px; background: alpha(currentColor, 0.03); }\n\
         .welcome-card { padding: 8px; border-radius: 10px; }\n\
         .welcome-card:checked { background: alpha(@accent_bg_color, 0.12); box-shadow: inset 0 0 0 2px @accent_bg_color; color: @window_fg_color; }\n\
         .welcome-result { padding: 6px 12px; border-radius: 999px; color: white; font-weight: bold; }\n\
         .welcome-result.found { background: @success_bg_color; }\n\
         .welcome-result.not-found { background: @warning_bg_color; }\n\
         .tour-note { padding: 16px; border-radius: 14px; background: @window_bg_color; box-shadow: 0 10px 20px rgba(0, 0, 0, 0.3); }\n\
         .dialog-content scrolledwindow > undershoot.bottom { box-shadow: inset 0 -12px 12px -12px alpha(black, 0.25); }\n\
         .dialog-content scrolledwindow > undershoot.top { box-shadow: inset 0 12px 12px -12px alpha(black, 0.25); }\n"
    );

    if let Some(display) = gdk::Display::default() {
        gtk::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }

    // The first time, the welcome shows, alone, and the window follows it.
    let welcome = crate::ui::welcome::is_needed(&state.borrow());
    if welcome {
        crate::ui::welcome::open(&state);
    } else {
        state.borrow().window.present();
    }
    state.borrow().search_entry.grab_focus();
}
