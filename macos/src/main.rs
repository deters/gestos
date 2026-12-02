//! Gestos on macOS. For now it only tiles windows, switched on and off from the menu bar or with
//! a shortcut, to try tiling on a Mac before gestures come.

mod app;
mod hotkey;
mod layout;
mod settings;
mod tiling;
mod windows;

use std::path::PathBuf;

pub fn log_path() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_default();
    PathBuf::from(home).join("Library").join("Logs").join("Gestos").join("gestos.log")
}

/// Started from Finder, an app's output goes nowhere, so it's written to the log instead.
fn log_to_file() {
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

fn main() {
    log_to_file();
    println!("gestos: Gestos {} for macOS, tiling only.", env!("CARGO_PKG_VERSION"));
    app::run();
}
