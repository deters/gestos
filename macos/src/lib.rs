//! Gestos on macOS: gestures drawn with the right mouse button, and window tiling. This is the
//! part that does the work, built as a library that the Swift app, in `Sources/`, starts and
//! shows the settings of, through the functions in `ffi.rs`. Gestures are read from the same
//! `gestos.yaml` as on Linux.

mod actions;
mod app;
mod catalog;
mod editing;
mod ffi;
mod gestures;
mod hotkey;
mod housekeeping;
mod keycodes;
mod mac_actions;
mod menus;
mod mouse;
mod permission;
mod trail;
mod wheels;

// Gestures, their configuration and matching, shared with Linux. Built from the files directly, as
// `gestos-input` is, so the Mac app needs none of the Linux app's libraries.
#[allow(dead_code)]
#[path = "../../src/action_templates.rs"]
mod action_templates;
#[allow(dead_code)]
#[path = "../../src/action_wheels.rs"]
mod action_wheels;
#[allow(dead_code)]
#[path = "../../src/app_cache.rs"]
mod app_cache;
#[allow(dead_code)]
#[path = "../../src/command_variables.rs"]
mod command_variables;
#[allow(dead_code)]
#[path = "../../src/config.rs"]
mod config;
#[allow(dead_code)]
#[path = "../../src/folders.rs"]
mod folders;
#[allow(dead_code)]
#[path = "../../src/gesture.rs"]
mod gesture;
#[allow(dead_code)]
#[path = "../../src/key_steps.rs"]
mod key_steps;
#[allow(dead_code)]
#[path = "../../src/modifiers.rs"]
mod modifiers;
#[allow(dead_code)]
#[path = "../../src/protractor.rs"]
mod protractor;
#[allow(dead_code)]
#[path = "../../src/slider.rs"]
mod slider;

mod layout;
mod settings;
mod sizes;
mod tiling;
mod trackpad;
mod windows;

use std::path::PathBuf;

pub fn log_path() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_default();
    PathBuf::from(home).join("Library").join("Logs").join("Gestos").join("gestos.log")
}

/// Started from Finder, an app's output goes nowhere, so it's written to the log instead.
pub fn log_to_file() {
    if unsafe { libc::isatty(1) } == 1 {
        return;
    }
    let path = log_path();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let Ok(file) = std::fs::OpenOptions::new().create(true).append(true).open(&path) else { return };
    use std::os::fd::AsRawFd;
    unsafe {
        libc::dup2(file.as_raw_fd(), 1);
        libc::dup2(file.as_raw_fd(), 2);
    }
}
