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
pub extern "C" fn gestos_start(changed: Option<extern "C" fn()>) {
    crate::log_to_file();
    println!("gestos: Gestos {} for macOS.", env!("CARGO_PKG_VERSION"));
    app::start(changed);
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

/// The gestures, as JSON: `{"ok": [...]}`, or `{"error": "..."}` when the file can't be read.
#[no_mangle]
pub extern "C" fn gestos_gestures() -> *mut c_char {
    answer(crate::editing::list())
}

/// The actions offered for gestures, and their categories in order, as JSON.
#[no_mangle]
pub extern "C" fn gestos_actions() -> *mut c_char {
    answer(Ok(serde_json::json!({
        "presets": crate::catalog::presets(),
        "categories": crate::catalog::CATEGORIES,
    })))
}

/// Saves a gesture given as JSON. Answers with its ID, or what's wrong.
#[no_mangle]
pub extern "C" fn gestos_save_gesture(json: *const c_char) -> *mut c_char {
    let edited = given(json)
        .ok_or_else(|| "No gesture was given".to_string())
        .and_then(|json| serde_json::from_str::<crate::editing::Edited>(&json).map_err(|e| e.to_string()));
    answer(edited.and_then(|edited| crate::editing::save(&edited)))
}

#[no_mangle]
pub extern "C" fn gestos_delete_gesture(id: *const c_char) -> *mut c_char {
    answer(given(id).ok_or_else(|| "No gesture was given".to_string()).and_then(|id| crate::editing::delete(&id)).map(|()| true))
}

#[derive(serde::Deserialize)]
struct Drawn {
    points: Vec<[f64; 2]>,
    except: Option<String>,
    #[serde(default)]
    held: crate::editing::Held,
}

/// The name of another gesture a drawing would be taken for, if there's one.
#[no_mangle]
pub extern "C" fn gestos_similar_gesture(json: *const c_char) -> *mut c_char {
    given(json)
        .and_then(|json| serde_json::from_str::<Drawn>(&json).ok())
        .and_then(|drawn| crate::editing::similar(&drawn.points, drawn.except.as_deref(), drawn.held))
        .map(handed_back)
        .unwrap_or(ptr::null_mut())
}
