mod state;
mod suggestions;
mod action_templates;
mod actions;
mod command_line;
mod daemon;
mod debug_info;
mod extension;
mod own_actions;
mod system;
mod ui;

use gtk::prelude::*;
use gtk::glib;
use gtk4 as gtk;
use ui::main_window::build_ui;
use ui::overlay::build_overlay_ui;

/// Run by the daemon when gestures are too similar to tell apart. It reads the options from
/// standard input and prints the one picked.
fn run_gesture_chooser() {
    let mut input = String::new();
    if std::io::Read::read_to_string(&mut std::io::stdin(), &mut input).is_err() {
        std::process::exit(2);
    }
    let entries = gestos::chooser::decode_entries(&input);
    if entries.is_empty() {
        std::process::exit(2);
    }

    let app = adw::Application::builder()
        .application_id("io.github.deters.Gestos.Chooser")
        .flags(gtk::gio::ApplicationFlags::NON_UNIQUE)
        .build();
    app.connect_startup(|_| {
        set_window_icon();
        log_start("the list to choose a gesture from, for a gesture that's drawn the same as others");
    });
    app.connect_shutdown(|_| gestos::process_log::exiting("gestos", "a gesture was chosen, or none"));
    app.connect_activate(move |app| ui::gesture_chooser::build_chooser_ui(app.upcast_ref(), &entries));
    app.run_with_args::<glib::GString>(&[]);
}

/// Run by the daemon to show an action wheel where the desktop can't show it itself. It reads the
/// wheel from standard input and prints the slot picked.
fn run_action_wheel() {
    let mut input = String::new();
    if std::io::Read::read_to_string(&mut std::io::stdin(), &mut input).is_err() {
        std::process::exit(2);
    }
    let Ok(wheel) = serde_json::from_str::<gestos::action_wheels::ShownWheel>(&input) else {
        std::process::exit(2);
    };
    if wheel.slots.len() != 8 {
        std::process::exit(2);
    }

    // The gesture chooser's ID, which GNOME's extension already leaves untiled.
    let app = adw::Application::builder()
        .application_id("io.github.deters.Gestos.Chooser")
        .flags(gtk::gio::ApplicationFlags::NON_UNIQUE)
        .build();
    app.connect_startup(|_| {
        set_window_icon();
        log_start("an action wheel");
    });
    app.connect_shutdown(|_| gestos::process_log::exiting("gestos", "the action wheel was closed"));
    app.connect_activate(move |app| ui::action_wheel::build_wheel_ui(app.upcast_ref(), wheel.clone()));
    app.run_with_args::<glib::GString>(&[]);
}

/// Logs that this process started, and what for. A second start of the app, which only shows the
/// one running, logs nothing, as it isn't the one that runs.
fn log_start(role: &str) {
    gestos::process_log::started("gestos", role);
    gestos::process_log::log_signals("gestos");
}

/// Gives Gestos's windows the icon the desktop file names. GTK gives a window no icon of its own,
/// so on X11 the taskbar and the window switcher otherwise show a blank one.
fn set_window_icon() {
    gtk::Window::set_default_icon_name("gestos");
}

fn main() {
    gestos::config::migrate_legacy_user_files(
        &gestos::config::config_home(),
        gestos::config::autostart_dir().as_deref(),
    );

    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|arg| arg == "--debug-info") {
        print!("{}", debug_info::report());
        return;
    }
    if args.iter().any(|arg| arg == "--start") {
        std::process::exit(daemon::run_command(true));
    }
    if args.iter().any(|arg| arg == "--stop") {
        std::process::exit(daemon::run_command(false));
    }

    if args.iter().any(|arg| arg == "--choose-gesture") {
        run_gesture_chooser();
        return;
    }
    if args.iter().any(|arg| arg == "--action-wheel") {
        run_action_wheel();
        return;
    }

    match gestos::cli::parse(&args[1..]) {
        Ok(Some(command)) => {
            if let Some(status) = command_line::run(command) {
                std::process::exit(status);
            }
        }
        Ok(None) => {}
        Err(word) => {
            eprintln!("gestos: Unknown command \"{word}\".\n");
            eprint!("{}", gestos::cli::HELP);
            std::process::exit(gestos::cli::EXIT_USAGE);
        }
    }

    let is_overlay = args.iter().any(|arg| arg == "--overlay");

    // libadwaita styles every window as GNOME's own apps, and follows the desktop's dark style.
    let app = adw::Application::builder()
        .application_id(if is_overlay {
            "io.github.deters.Gestos.Overlay"
        } else {
            "io.github.deters.Gestos"
        })
        .build();
    app.connect_startup(move |_| {
        set_window_icon();
        log_start(if is_overlay {
            "the overlay, which shows the path of a gesture and what it did"
        } else {
            "the app, the window that edits gestures and settings"
        });
    });
    app.connect_shutdown(move |_| {
        gestos::process_log::exiting("gestos", if is_overlay { "the overlay closed" } else { "the app quit" })
    });

    // Started again while it runs, as from the app grid or when gestures are turned on, the
    // window there is shown again. Another would have its own copy of the gestures, which the
    // two would save over each other's, and another overlay would draw each path twice.
    if is_overlay {
        app.connect_activate(|app| {
            if app.windows().is_empty() {
                build_overlay_ui(app.upcast_ref());
            }
        });
    } else {
        app.connect_activate(|app| match app.windows().first() {
            Some(window) => window.present(),
            None => build_ui(app.upcast_ref()),
        });
    }
    app.run_with_args::<glib::GString>(&[]);
}
