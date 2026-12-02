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
