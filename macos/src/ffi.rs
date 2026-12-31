//! What the Swift app calls, as plain C functions. All of them are called on the main thread.
//! Strings handed back are freed with `gestos_free`.

use crate::app;
use std::ffi::{c_char, CStr, CString};
use std::ptr;

fn handed_back(text: impl Into<String>) -> *mut c_char {
    CString::new(text.into()).map(CString::into_raw).unwrap_or(ptr::null_mut())
}

fn given(text: *const c_char) -> Option<String> {
    (!text.is_null()).then(|| unsafe { CStr::from_ptr(text) }.to_string_lossy().into_owned())
}

#[no_mangle]
pub extern "C" fn gestos_free(text: *mut c_char) {
    if !text.is_null() {
        drop(unsafe { CString::from_raw(text) });
    }
}

#[no_mangle]
pub extern "C" fn gestos_start(changed: Option<extern "C" fn()>, drawn: Option<extern "C" fn(*const c_char)>, ask: bool) {
    crate::log_to_file();
    let version = crate::permission::version().unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_string());
    println!("gestos: Gestos {version} for macOS.");
    app::start(changed, drawn, ask);
}

#[no_mangle]
pub extern "C" fn gestos_stop() {
    app::stop();
}

#[no_mangle]
pub extern "C" fn gestos_is_trusted() -> bool {
    app::is_trusted()
}

#[no_mangle]
pub extern "C" fn gestos_open_accessibility_settings() {
    app::open_accessibility_settings();
}

#[no_mangle]
pub extern "C" fn gestos_permission_kept_for_another_build() -> bool {
    app::permission_kept_for_another_build()
}

#[no_mangle]
pub extern "C" fn gestos_reset_accessibility() {
    app::reset_accessibility();
}

#[no_mangle]
pub extern "C" fn gestos_is_tiling() -> bool {
    app::is_tiling()
}

#[no_mangle]
pub extern "C" fn gestos_toggle_tiling() {
    app::toggle();
}

#[no_mangle]
pub extern "C" fn gestos_open_gestures_file() {
    app::open_gestures_file();
}

#[no_mangle]
pub extern "C" fn gestos_open_log() {
    app::open_log();
}

/// The settings, as JSON.
#[no_mangle]
pub extern "C" fn gestos_settings() -> *mut c_char {
    handed_back(serde_json::to_string(&app::settings_view()).unwrap_or_default())
}

/// Saves settings given as JSON. Hands back nothing when they're saved, or what went wrong.
#[no_mangle]
pub extern "C" fn gestos_save_settings(json: *const c_char) -> *mut c_char {
    let saved = given(json)
        .ok_or_else(|| "No settings were given".to_string())
        .and_then(|json| serde_json::from_str::<app::SettingsView>(&json).map_err(|e| e.to_string()))
        .and_then(|view| app::save_settings(&view));
    match saved {
        Ok(()) => ptr::null_mut(),
        Err(problem) => handed_back(problem),
    }
}

/// A shortcut typed in the settings window, as Gestos writes it, from the key's code and the
/// event's modifier flags. Nothing for a key Gestos doesn't know.
#[no_mangle]
pub extern "C" fn gestos_shortcut_text(key_code: u16, flags: u64) -> *mut c_char {
    crate::keycodes::shortcut_text(key_code, flags).map(handed_back).unwrap_or(ptr::null_mut())
}

#[no_mangle]
pub extern "C" fn gestos_pause_shortcut(paused: bool) {
    app::pause_shortcut(paused);
}

/// How a shortcut written like `Control+Alt+T` is shown: `⌃⌥T`.
#[no_mangle]
pub extern "C" fn gestos_shortcut_label(text: *const c_char) -> *mut c_char {
    given(text).and_then(|text| crate::keycodes::label(&text)).map(handed_back).unwrap_or(ptr::null_mut())
}

fn answer<T: serde::Serialize>(result: Result<T, String>) -> *mut c_char {
    let json = match result {
        Ok(value) => serde_json::json!({ "ok": value }),
        Err(problem) => serde_json::json!({ "error": problem }),
    };
    handed_back(json.to_string())
}

fn read<T: serde::de::DeserializeOwned>(json: *const c_char) -> Result<T, String> {
    let json = given(json).ok_or_else(|| "Nothing was given".to_string())?;
    serde_json::from_str(&json).map_err(|e| e.to_string())
}

/// The draw window is open: the next gesture drawn is handed to it, through the `drawn` given to
/// `gestos_start`, instead of running.
#[no_mangle]
pub extern "C" fn gestos_record_drawing(recording: bool) {
    app::record_drawing(recording);
}

/// The installed apps, as JSON pairs of bundle ID and name.
#[no_mangle]
pub extern "C" fn gestos_set_apps(json: *const c_char) {
    if let Ok(apps) = read::<Vec<(String, String)>>(json) {
        crate::catalog::set_apps(apps);
    }
}

/// A page of the Gestures window, for a request like `{"category": "Windows"}`, as JSON.
#[no_mangle]
pub extern "C" fn gestos_page(json: *const c_char) -> *mut c_char {
    answer(read::<crate::editing::PageRequest>(json).and_then(|request| crate::editing::page(&request)))
}

/// The Gestures window's sidebar: "Your Gestures" and the categories, with their counts, as JSON.
#[no_mangle]
pub extern "C" fn gestos_sidebar() -> *mut c_char {
    answer(crate::editing::sidebar())
}

/// Reads an app's menus again, if it's running, as its page is shown, or as asked. The windows
/// are told once they're read, if they changed, or always, when asked.
#[no_mangle]
pub extern "C" fn gestos_read_app_shortcuts(app: *const c_char, asked: bool) {
    if let Some(app) = given(app) {
        crate::menus::refresh_app(&app, asked, crate::app::shortcuts_read);
    }
}

/// The variables commands, or text to type, can use, as the editor offers them: a JSON list of
/// what each holds and how it's written, as Linux has them.
#[no_mangle]
pub extern "C" fn gestos_offered_variables(for_typing: bool) -> *mut c_char {
    let offered: &[(&str, &str)] =
        if for_typing { &crate::command_variables::OFFERED_FOR_TYPING } else { &crate::command_variables::OFFERED };
    answer(Ok(offered.to_vec()))
}

/// Whether gestures run, as the user left them.
#[no_mangle]
pub extern "C" fn gestos_gestures_running() -> bool {
    crate::app::is_running()
}

/// Starts or stops gestures. Stopped, the mouse and the trackpad work as without Gestos.
#[no_mangle]
pub extern "C" fn gestos_set_gestures_running(running: bool) {
    crate::app::set_running(running);
}

/// The apps gestures are disabled in, as a JSON list of bundle IDs.
#[no_mangle]
pub extern "C" fn gestos_paused_apps() -> *mut c_char {
    answer(crate::editing::paused_apps())
}

/// Disables gestures in an app, or enables them there again. Answers with what's wrong, if
/// anything.
#[no_mangle]
pub extern "C" fn gestos_set_paused(app: *const c_char, paused: bool) -> *mut c_char {
    let Some(app) = given(app) else { return ptr::null_mut() };
    let result = crate::editing::set_paused(&app, paused);
    crate::app::paused_changed();
    match result {
        Ok(()) => ptr::null_mut(),
        Err(problem) => handed_back(problem),
    }
}

/// Where messages show, and the gestures a drawing is close to are offered, both given as JSON.
#[no_mangle]
pub extern "C" fn gestos_set_panels(
    notice: Option<extern "C" fn(*const c_char)>,
    choose: Option<extern "C" fn(*const c_char)>,
) {
    crate::app::set_panels(notice, choose);
}

/// Where action wheels are shown, given as JSON, to pick one of their slots.
#[no_mangle]
pub extern "C" fn gestos_set_wheel_panel(show: Option<extern "C" fn(*const c_char)>) {
    crate::app::set_wheel_panel(show);
}

/// The slot picked in the action wheel shown, from 0 for the one up, clockwise, or -1 for none.
#[no_mangle]
pub extern "C" fn gestos_wheel_chosen(slot: i32) {
    crate::app::wheel_chosen(slot);
}

/// The action wheels, as the Action Wheels page shows them.
#[no_mangle]
pub extern "C" fn gestos_wheels() -> *mut c_char {
    answer(crate::wheels::wheels())
}

/// The actions a wheel's slot can have, given its wheel's ID, with the categories the wheel's
/// actions are in first.
#[no_mangle]
pub extern "C" fn gestos_wheel_actions(id: *const c_char) -> *mut c_char {
    answer(given(id).ok_or_else(|| "No wheel was given".to_string()).and_then(|id| crate::wheels::actions(&id)))
}

/// The actions a step of an advanced action can do, by category.
#[no_mangle]
pub extern "C" fn gestos_step_actions() -> *mut c_char {
    answer(Ok(crate::wheels::step_actions()))
}

/// Changes the wheels, as given as JSON, and answers with the wheel to show then.
#[no_mangle]
pub extern "C" fn gestos_change_wheels(json: *const c_char) -> *mut c_char {
    answer(read::<crate::wheels::Change>(json).and_then(|change| crate::wheels::change(&change)))
}

/// The gesture chosen from those offered, by its place among them, or -1 for none.
#[no_mangle]
pub extern "C" fn gestos_chosen(index: i32) {
    crate::app::chosen(index);
}

/// The gesture an action already has in the same apps, which a new one for it opens instead, or
/// null.
#[no_mangle]
pub extern "C" fn gestos_existing_gesture(json: *const c_char) -> *mut c_char {
    answer(read::<crate::editing::Edited>(json).and_then(|edited| crate::editing::existing(&edited)))
}

/// What to say about the keys recorded for a shortcut, given as JSON, if something has them already.
#[no_mangle]
pub extern "C" fn gestos_shortcut_in_use(json: *const c_char) -> *mut c_char {
    answer(read::<crate::editing::Recorded>(json).and_then(|recorded| crate::editing::shortcut_in_use(&recorded)))
}

/// Adds, changes or deletes one of the user's own actions, given as JSON.
#[no_mangle]
pub extern "C" fn gestos_change_own(json: *const c_char) -> *mut c_char {
    answer(read::<crate::editing::OwnChange>(json).and_then(crate::editing::change_own))
}

/// What the editor shows for the gesture as it's being edited.
#[no_mangle]
pub extern "C" fn gestos_option_info(json: *const c_char) -> *mut c_char {
    answer(read::<crate::editing::Edited>(json).and_then(|edited| crate::editing::option_info(&edited)))
}

/// Saves a gesture given as JSON. Answers with its name, or what's wrong.
#[no_mangle]
pub extern "C" fn gestos_save_gesture(json: *const c_char) -> *mut c_char {
    answer(read::<crate::editing::Edited>(json).and_then(|edited| crate::editing::save(&edited)))
}

/// Deletes a gesture at once, answering with its name, for Undo.
#[no_mangle]
pub extern "C" fn gestos_delete_gesture(id: *const c_char) -> *mut c_char {
    answer(given(id).ok_or_else(|| "No gesture was given".to_string()).and_then(|id| crate::editing::delete(&id)))
}

#[no_mangle]
pub extern "C" fn gestos_restore_gesture(id: *const c_char) -> *mut c_char {
    answer(given(id).ok_or_else(|| "No gesture was given".to_string()).and_then(|id| crate::editing::restore(&id)))
}

#[derive(serde::Deserialize)]
struct Drawn {
    points: Vec<[f64; 2]>,
    except: Option<String>,
    #[serde(default)]
    held: crate::editing::Held,
    #[serde(default)]
    apps: Vec<String>,
}

/// The name of another gesture a drawing would be taken for, if there's one.
#[no_mangle]
pub extern "C" fn gestos_similar_gesture(json: *const c_char) -> *mut c_char {
    read::<Drawn>(json)
        .ok()
        .and_then(|drawn| crate::editing::similar(&drawn.points, drawn.except.as_deref(), drawn.held, &drawn.apps))
        .map(handed_back)
        .unwrap_or(ptr::null_mut())
}

#[derive(serde::Deserialize)]
struct Tried {
    points: Vec<[f64; 2]>,
    #[serde(default)]
    held: crate::editing::Held,
}

/// The name of the gesture a drawing runs, if there's one, without running it, for the welcome's
/// test.
#[no_mangle]
pub extern "C" fn gestos_recognized_gesture(json: *const c_char) -> *mut c_char {
    read::<Tried>(json)
        .ok()
        .and_then(|tried| crate::editing::recognized(&tried.points, tried.held))
        .map(handed_back)
        .unwrap_or(ptr::null_mut())
}

/// The actions the welcome offers for a first gesture, as JSON.
#[no_mangle]
pub extern "C" fn gestos_first_actions() -> *mut c_char {
    answer(crate::editing::first_actions())
}

/// An action template, by its ID, for the window that customizes it, as JSON.
#[no_mangle]
pub extern "C" fn gestos_template(id: *const c_char) -> *mut c_char {
    answer(given(id).ok_or_else(|| "No action was given".to_string()).and_then(|id| crate::editing::template_shown(&id)))
}

/// Saves an action template's steps, given as JSON.
#[no_mangle]
pub extern "C" fn gestos_save_template(json: *const c_char) -> *mut c_char {
    answer(read::<crate::editing::TemplateEdited>(json).and_then(|edited| crate::editing::save_template(&edited)))
}

/// An advanced action's steps, from their text, as JSON.
#[no_mangle]
pub extern "C" fn gestos_steps(text: *const c_char) -> *mut c_char {
    answer(Ok(crate::editing::steps_of(&given(text).unwrap_or_default())))
}

/// An advanced action's steps given as JSON, as their text.
#[no_mangle]
pub extern "C" fn gestos_steps_text(json: *const c_char) -> *mut c_char {
    answer(read::<Vec<crate::key_steps::KeyStep>>(json).map(|steps| crate::editing::steps_text(&steps)))
}

/// The commands a file to import would run, as JSON, or why it can't be imported.
#[no_mangle]
pub extern "C" fn gestos_import_preview(path: *const c_char) -> *mut c_char {
    answer(given(path).ok_or_else(|| "No file was given".to_string()).and_then(|p| crate::housekeeping::import_preview(std::path::Path::new(&p))))
}

#[no_mangle]
pub extern "C" fn gestos_import_gestures(path: *const c_char) -> *mut c_char {
    answer(given(path).ok_or_else(|| "No file was given".to_string()).and_then(|p| crate::housekeeping::import(std::path::Path::new(&p))).map(|()| true))
}

#[no_mangle]
pub extern "C" fn gestos_export_gestures(path: *const c_char) -> *mut c_char {
    answer(given(path).ok_or_else(|| "No file was given".to_string()).and_then(|p| crate::housekeeping::export(std::path::Path::new(&p))).map(|()| true))
}

/// The name an export is suggested.
#[no_mangle]
pub extern "C" fn gestos_export_name() -> *mut c_char {
    handed_back(crate::housekeeping::export_name())
}

#[no_mangle]
pub extern "C" fn gestos_remove_all_gestures() -> *mut c_char {
    answer(crate::housekeeping::remove_all().map(|()| true))
}

/// The debugging report, to copy and paste in an issue.
#[no_mangle]
pub extern "C" fn gestos_report() -> *mut c_char {
    answer(app::report())
}

/// What macOS does itself with that many fingers on the trackpad, as JSON.
#[no_mangle]
pub extern "C" fn gestos_trackpad_conflicts(fingers: u8) -> *mut c_char {
    answer(Ok(crate::trackpad::conflicts(fingers)))
}
