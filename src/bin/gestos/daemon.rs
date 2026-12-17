use gtk::prelude::*;
use crate::system::{set_stopped_by_user, start_overlay_if_enabled, stop_overlay};
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use crate::ui::components::show_error_dialog_titled;
use gtk4 as gtk;

pub fn is_daemon_running(conn: Option<&zbus::blocking::Connection>) -> bool {
    let dbus_name = gestos::config::get_dbus_name();

    let check_status = |c: &zbus::blocking::Connection| -> Option<bool> {
        let dbus_proxy = zbus::blocking::fdo::DBusProxy::new(c).ok()?;
        let bus_name = zbus::names::BusName::try_from(dbus_name.clone()).ok()?;
        dbus_proxy.name_has_owner(bus_name).ok()
    };

    if let Some(c) = conn {
        if let Some(running) = check_status(c) {
            return running;
        }
    }

    if let Ok(new_conn) = zbus::blocking::Connection::session() {
        if let Some(running) = check_status(&new_conn) {
            return running;
        }
    }
    false
}
/// The daemon installed beside this app, so that nothing in the current folder can be run
/// by accident.
fn daemon_binary() -> std::path::PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join("gestosd")))
        .filter(|path| path.exists())
        .unwrap_or_else(|| "gestosd".into())
}

fn start_log_path() -> Option<std::path::PathBuf> {
    std::env::var_os("XDG_RUNTIME_DIR").map(|dir| std::path::PathBuf::from(dir).join("gestosd-start.log"))
}

/// A stream into the system journal, under the name `gestosd`, for the daemon's output. It's
/// how journald takes a service's output, and lasts as long as the daemon, whatever this app does.
fn journal_stream() -> Option<Stdio> {
    let stream = std::os::unix::net::UnixStream::connect("/run/systemd/journal/stdout").ok()?;
    // Its name, no unit, the info level, no level prefixes, and not forwarded anywhere else.
    std::io::Write::write_all(&mut &stream, b"gestosd\n\n6\n0\n0\n0\n0\n").ok()?;
    stream.shutdown(std::net::Shutdown::Read).ok()?;
    Some(Stdio::from(std::os::fd::OwnedFd::from(stream)))
}

/// Makes the daemon's startup output readable, dropping the banner lines around its errors.
fn clean_start_error(output: &str) -> String {
    output
        .lines()
        .filter(|line| !line.starts_with("====="))
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string()
}

pub fn start_daemon(conn: Option<&zbus::blocking::Connection>) -> Result<(), String> {
    if is_daemon_running(conn) {
        return Ok(());
    }

    // The daemon outlives this app, so its output can't go to a pipe that closes with the app:
    // writing to it would make the daemon panic. What it does goes to the journal, and its
    // errors to a file, to tell why it didn't start.
    let log_path = start_log_path();
    let stderr = log_path
        .as_ref()
        .and_then(|path| {
            std::fs::OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(true)
                .mode(0o600)
                .open(path)
                .ok()
        })
        .map_or_else(Stdio::null, Stdio::from);

    let mut child = Command::new(daemon_binary())
        .stdin(Stdio::null())
        .stdout(journal_stream().unwrap_or_else(Stdio::null))
        .stderr(stderr)
        .process_group(0)
        .spawn()
        .map_err(|e| format!("Failed to start the daemon: {}", e))?;

    // Wait a short duration to see if the process exits immediately
    std::thread::sleep(std::time::Duration::from_millis(300));

    match child.try_wait() {
        Ok(Some(status)) => {
            let output = log_path
                .and_then(|path| std::fs::read_to_string(path).ok())
                .unwrap_or_default();
            let message = clean_start_error(&output);
            if message.is_empty() {
                Err(format!("The daemon exited immediately with {}", status))
            } else {
                Err(message)
            }
        }
        Ok(None) => {
            // Collect its exit status later, so that it doesn't linger as a zombie.
            std::thread::spawn(move || {
                let _ = child.wait();
            });
            Ok(())
        }
        Err(e) => Err(format!("Failed to query the daemon's status: {}", e)),
    }
}

pub fn stop_daemon(conn: Option<&zbus::blocking::Connection>) {
    // The name is D-Bus activatable, so calling Stop with nothing running would start a daemon.
    if is_daemon_running(conn) {
        let dbus_name = gestos::config::get_dbus_name();
        let stop_via_dbus = |c: &zbus::blocking::Connection| -> zbus::Result<()> {
            let proxy = zbus::blocking::Proxy::new(
                c,
                dbus_name.clone(),
                "/io/github/deters/Gestos/Daemon",
                "io.github.deters.Gestos.Daemon",
            )?;
            let _: () = proxy.call("Stop", &())?;
            Ok(())
        };
        // The daemon exits without replying, so an error here is the expected result.
        match conn {
            Some(c) => {
                let _ = stop_via_dbus(c);
            }
            None => {
                if let Ok(new_conn) = zbus::blocking::Connection::session() {
                    let _ = stop_via_dbus(&new_conn);
                }
            }
        }
        for _ in 0..50 {
            if !is_daemon_running(conn) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(40));
        }
    }

    // Not reachable over D-Bus, or not responding.
    for process in gestos::processes::running() {
        if process.name == "gestosd" && process.is_own() {
            let _ = nix::sys::signal::kill(
                nix::unistd::Pid::from_raw(process.pid),
                nix::sys::signal::Signal::SIGTERM,
            );
        }
    }
}

/// The version of the daemon running, as it says it. Asked only once it's known to run, as the
/// name is D-Bus activatable and asking would start one.
pub fn running_version(conn: Option<&zbus::blocking::Connection>) -> Option<String> {
    if !is_daemon_running(conn) {
        return None;
    }
    let ask = |conn: &zbus::blocking::Connection| {
        zbus::blocking::Proxy::new(
            conn,
            gestos::config::get_dbus_name(),
            "/io/github/deters/Gestos/Daemon",
            "io.github.deters.Gestos.Daemon",
        )
        .ok()?
        .get_property::<String>("Version")
        .ok()
    };
    match conn {
        Some(conn) => ask(conn),
        None => ask(&zbus::blocking::Connection::session().ok()?),
    }
}

/// Whether a daemon of this version would be one of another version than this app: one still
/// running from before Gestos was updated, which doesn't know what this version saves.
pub fn is_outdated(version: &str) -> bool {
    version != env!("GESTOS_SHOWN_VERSION")
}

/// Restarts a daemon still running from another version, as updating Gestos replaces its files
/// but not what's running. Says whether it did.
pub fn restart_if_outdated(conn: Option<&zbus::blocking::Connection>) -> Result<bool, String> {
    let Some(version) = running_version(conn) else { return Ok(false) };
    if !is_outdated(&version) {
        return Ok(false);
    }
    println!("Restarting the gestures, which were still running version {version}");
    stop_daemon(conn);
    start_daemon(conn)?;
    Ok(true)
}

/// Starts gestures, including the overlay if the user has it enabled.
pub fn turn_on(conn: Option<&zbus::blocking::Connection>) -> Result<(), String> {
    set_stopped_by_user(false);
    crate::system::initialize_config()
        .map_err(|e| format!("Could not create the configuration: {}", e))?;
    start_daemon(conn)?;
    start_overlay_if_enabled();
    Ok(())
}

/// Stops gestures completely, including the overlay.
pub fn turn_off(conn: Option<&zbus::blocking::Connection>) {
    set_stopped_by_user(true);
    stop_daemon(conn);
    stop_overlay();
}

fn send_notification(summary: &str, body: &str) {
    let Ok(conn) = zbus::blocking::Connection::session() else {
        return;
    };
    let _ = conn.call_method(
        Some("org.freedesktop.Notifications"),
        "/org/freedesktop/Notifications",
        Some("org.freedesktop.Notifications"),
        "Notify",
        &(
            "Gestos",
            0u32,
            "gestos",
            summary,
            body,
            Vec::<&str>::new(),
            std::collections::HashMap::<&str, zbus::zvariant::Value>::new(),
            -1i32,
        ),
    );
}

/// Handles `gestos --start` and `gestos --stop`, which also run from the app icon's menu. Only a
/// failure is worth a notification there. Returns the process exit code.
pub fn run_command(enable: bool) -> i32 {
    let conn = zbus::blocking::Connection::session().ok();
    if enable {
        match turn_on(conn.as_ref()) {
            Ok(()) => 0,
            Err(message) => {
                eprintln!("{}", message);
                send_notification(
                    "Could not start gestures",
                    "Open Gestos and start them there for details.",
                );
                1
            }
        }
    } else {
        turn_off(conn.as_ref());
        0
    }
}

pub fn reload_daemon<W: IsA<gtk::Window>>(
    conn: Option<&zbus::blocking::Connection>,
    parent: Option<&W>,
) {
    // The name is D-Bus activatable, so reloading with gestures stopped would start them.
    if !is_daemon_running(conn) {
        return;
    }

    if let Err(zbus::Error::FDO(ref fdo_err)) = ask_to_reload(conn) {
        if let Some(p) = parent {
            // The message alone, like "Invalid configuration file format", doesn't say what failed.
            show_error_dialog_titled(p, Some("Couldn't Reload Your Gestures"), &fdo_err.to_string());
        } else {
            eprintln!("gestos reload error: {}", fdo_err);
        }
    }
}

/// Asks the running daemon to read the gestures and settings again. Only for a daemon known to
/// run, as asking would start one.
pub fn ask_to_reload(conn: Option<&zbus::blocking::Connection>) -> zbus::Result<()> {
    let dbus_name = gestos::config::get_dbus_name();
    let conn = conn.cloned();
    let reload_via_dbus = move || -> zbus::Result<()> {
        let proxy = if let Some(c) = &conn {
            zbus::blocking::Proxy::new(
                c,
                dbus_name.clone(),
                "/io/github/deters/Gestos/Daemon",
                "io.github.deters.Gestos.Daemon",
            )
        } else {
            let new_conn = zbus::blocking::Connection::session()?;
            zbus::blocking::Proxy::new(
                &new_conn,
                dbus_name.clone(),
                "/io/github/deters/Gestos/Daemon",
                "io.github.deters.Gestos.Daemon",
            )
        }?;
        let _: () = proxy.call("Reload", &())?;
        Ok(())
    };
    // A daemon that's stuck would otherwise freeze the window at each change saved.
    gestos::bus::within(RELOAD_TIMEOUT, reload_via_dbus)
        .unwrap_or_else(|| Err(zbus::Error::Failure("Gestos didn't answer in time".to_string())))
}

/// How long the daemon gets to say it read the gestures again. It answers at once when it runs.
const RELOAD_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(3);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn start_errors_lose_their_banner_lines() {
        let output = "\n=====\nERROR: Missing permissions\n - Cannot read device\n=====\n\n";
        assert_eq!(
            clean_start_error(output),
            "ERROR: Missing permissions\n - Cannot read device"
        );
        assert_eq!(clean_start_error("=====\n"), "");
    }
}
