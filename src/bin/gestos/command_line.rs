//! Runs the commands `gestos` takes on the command line, without opening the window.

use crate::daemon::{ask_to_reload, is_daemon_running, running_version, turn_off, turn_on};
use crate::system::follow_login;
use gestos::cli::{Command, EXIT_NOT_RUNNING, HELP};

/// The app's own name and path on D-Bus, where GTK lists its actions, like "quit".
const APP_NAME: &str = "io.github.deters.Gestos";
const APP_PATH: &str = "/io/github/deters/Gestos";

/// Runs a command and returns the exit status, or `None` for `open`, which opens the window.
pub fn run(command: Command) -> Option<i32> {
    let conn = zbus::blocking::Connection::session().ok();
    let conn = conn.as_ref();
    Some(match command {
        Command::Open => return None,
        Command::Help => {
            print!("{HELP}");
            0
        }
        Command::Version => {
            println!("gestos {}", env!("GESTOS_SHOWN_VERSION"));
            0
        }
        Command::Start => match turn_on(conn) {
            Ok(()) => {
                warn_about_login(follow_login(true));
                println!("Gestures are on.");
                0
            }
            Err(message) => {
                eprintln!("{message}");
                1
            }
        },
        Command::Stop => {
            turn_off(conn);
            warn_about_login(follow_login(false));
            println!("Gestures are off.");
            0
        }
        Command::Status => match running_version(conn) {
            Some(version) => {
                println!("Gestures are on, version {version}.");
                0
            }
            None if is_daemon_running(conn) => {
                println!("Gestures are on.");
                0
            }
            None => {
                println!("Gestures are off.");
                EXIT_NOT_RUNNING
            }
        },
        // Asking a daemon that isn't running would start one.
        Command::Reload if !is_daemon_running(conn) => {
            eprintln!("Gestures are off, so there is nothing to reload.");
            EXIT_NOT_RUNNING
        }
        Command::Reload => match ask_to_reload(conn) {
            Ok(()) => {
                println!("Your gestures and settings were read again.");
                0
            }
            Err(error) => {
                eprintln!("Couldn't reload your gestures: {}", reload_error(&error));
                1
            }
        },
        Command::Quit => match close_window(conn) {
            Ok(true) => {
                println!("Gestos's window was closed.");
                0
            }
            Ok(false) => {
                println!("Gestos's window isn't open.");
                0
            }
            Err(error) => {
                eprintln!("Couldn't close Gestos's window: {error}");
                1
            }
        },
    })
}

fn warn_about_login(result: std::io::Result<()>) {
    if let Err(e) = result {
        eprintln!("Could not change whether gestures start at login: {e}");
    }
}

/// The daemon's own message, like "Invalid configuration file format", without zbus's wording.
fn reload_error(error: &zbus::Error) -> String {
    match error {
        zbus::Error::FDO(fdo) => fdo.to_string(),
        other => other.to_string(),
    }
}

/// Asks the open app to quit, as its menu's Quit does. Says whether it was open.
fn close_window(conn: Option<&zbus::blocking::Connection>) -> zbus::Result<bool> {
    use std::collections::HashMap;
    use zbus::zvariant::Value;
    let owned;
    let conn = match conn {
        Some(conn) => conn,
        None => {
            owned = zbus::blocking::Connection::session()?;
            &owned
        }
    };
    let bus = zbus::blocking::fdo::DBusProxy::new(conn)?;
    if !bus.name_has_owner(zbus::names::BusName::try_from(APP_NAME)?)? {
        return Ok(false);
    }
    let actions = zbus::blocking::Proxy::new(conn, APP_NAME, APP_PATH, "org.gtk.Actions")?;
    let parameter: Vec<Value> = Vec::new();
    let platform_data: HashMap<&str, Value> = HashMap::new();
    let _: () = actions.call("Activate", &("quit", parameter, platform_data))?;
    Ok(true)
}
