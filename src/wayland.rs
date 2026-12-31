use crate::chooser::ChooserEntry;
use crate::command_variables::{uris, CommandContext, Copied, ShellCommand};
use crate::config::ActionType;
use gio::prelude::*;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::OnceLock;

// How long GNOME gets to pick up a changed shortcut before it's used. The action can't start
// until this is over, so it's as short as seems safe.
const TEMPORARY_SHORTCUT_PICKUP_DELAY_MILLIS: u64 = 100;
// How long GNOME gets to act on the shortcut before it's restored. Nothing waits for this.
const TEMPORARY_SHORTCUT_RESTORE_DELAY: std::time::Duration = std::time::Duration::from_millis(300);

const GNOME_SHELL_NAME: &str = "org.gnome.Shell";
const GESTOS_EXTENSION_PATH: &str = "/io/github/deters/Gestos/Extension";
const GESTOS_EXTENSION_INTERFACE: &str = "io.github.deters.Gestos.Extension";
const NOTIFICATIONS_NAME: &str = "org.freedesktop.Notifications";
const NOTIFICATIONS_PATH: &str = "/org/freedesktop/Notifications";
/// Where GNOME keeps the shortcuts Gestos can run: the window manager's, Mutter's own, which
/// snap windows to a side, the media keys, and the Shell's.
pub const GNOME_SHORTCUT_SCHEMAS: [&str; 4] = [
    "org.gnome.desktop.wm.keybindings",
    "org.gnome.mutter.keybindings",
    "org.gnome.settings-daemon.plugins.media-keys",
    "org.gnome.shell.keybindings",
];

fn call_extension(conn: &zbus::blocking::Connection, shell: &str, method: &str) -> zbus::Result<()> {
    conn.call_method(
        Some(shell),
        GESTOS_EXTENSION_PATH,
        Some(GESTOS_EXTENSION_INTERFACE),
        method,
        &(),
    )?;
    Ok(())
}

/// The app of the focused window, from the GNOME extension, by its desktop file ID. `None` when no
/// window is focused, or the extension can't say, such as when it isn't running.
/// The app with focus, or None with none, as on the desktop. An error if the extension can't be
/// asked, as when it's off, or out of date.
pub fn focused_app_in_gnome_extension() -> zbus::Result<Option<String>> {
    let conn = crate::bus::session()?;
    ask_focused_app(&conn, GNOME_SHELL_NAME)
}

fn ask_focused_app(conn: &zbus::blocking::Connection, shell: &str) -> zbus::Result<Option<String>> {
    let reply = conn.call_method(
        Some(shell),
        GESTOS_EXTENSION_PATH,
        Some(GESTOS_EXTENSION_INTERFACE),
        "FocusedApp",
        &(),
    )?;
    let app: String = reply.body().deserialize()?;
    Ok((!app.is_empty()).then_some(app))
}

/// The app of the window that was under the pointer where the gesture being run started, from the
/// GNOME extension, by its desktop file ID, as `FocusedApp` gives the focused one's. `None` when
/// there was no window there.
pub fn gesture_app_in_gnome_extension() -> zbus::Result<Option<String>> {
    let conn = crate::bus::session()?;
    let reply = conn.call_method(Some(GNOME_SHELL_NAME), GESTOS_EXTENSION_PATH, Some(GESTOS_EXTENSION_INTERFACE), "GestureApp", &())?;
    let app: String = reply.body().deserialize()?;
    Ok((!app.is_empty()).then_some(app))
}

/// Makes the window that was under the pointer where the gesture being run started the active
/// one, through the GNOME extension. Whether there was one to make active.
pub fn activate_gesture_window_in_gnome_extension() -> zbus::Result<bool> {
    let conn = crate::bus::session()?;
    let reply = conn.call_method(Some(GNOME_SHELL_NAME), GESTOS_EXTENSION_PATH, Some(GESTOS_EXTENSION_INTERFACE), "ActivateGestureWindow", &())?;
    reply.body().deserialize()
}

fn focused_app_from(conn: &zbus::blocking::Connection, shell: &str) -> Option<String> {
    ask_focused_app(conn, shell).ok().flatten()
}

// How long an app gets to come to the front before the steps after it are left out, and how often
// that's checked.
// How long a command waits for a copy made for it to be there, before it's taken as nothing.
const COPY_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(1);
const COPY_POLL: std::time::Duration = std::time::Duration::from_millis(30);
// How long reading what's copied takes at most, in seconds, as `timeout` has it, and what
// `timeout` says when it's over.
const CLIPBOARD_READ_TIMEOUT: &str = "1";
const TIMED_OUT: i32 = 124;
// What `timeout` says when the program it was to run isn't installed.
const NOT_FOUND: i32 = 127;
/// How soon an app that stays open, such as a terminal, must end for that to be a failure to open.
const LAUNCH_FAILURE_WINDOW: std::time::Duration = std::time::Duration::from_secs(5);
const OPEN_APP_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);
const OPEN_APP_POLL: std::time::Duration = std::time::Duration::from_millis(100);
// Where nothing can say which app has focus, how long an app gets to open.
const OPEN_APP_WAIT: std::time::Duration = std::time::Duration::from_secs(2);

/// Opens an app, or brings its window to the front if it's open, for a custom action's next
/// steps, and says whether it's ready for them. On GNOME the extension opens it, as the Shell
/// lets nothing else bring a window to the front, and it's ready once it has focus. If it doesn't
/// get it, a notification says the rest didn't run. Elsewhere it's started, and given a moment.
pub fn open_app_for_steps(app: &str, is_gnome: bool) -> bool {
    if is_gnome {
        if let Ok(conn) = crate::bus::session() {
            if let Ok(found) = open_app_in(&conn, GNOME_SHELL_NAME, app) {
                if !found {
                    let name = crate::key_steps::app_name(app);
                    let _ = notify(
                        &conn,
                        NOTIFICATIONS_NAME,
                        &format!("{name} isn\u{2019}t installed"),
                        "The rest of the gesture didn\u{2019}t run.",
                    );
                    return false;
                }
                return wait_for_focus(&conn, GNOME_SHELL_NAME, NOTIFICATIONS_NAME, app);
            }
        }
    }
    let launched = gio::DesktopAppInfo::new(&format!("{app}.desktop"))
        .is_some_and(|info| info.launch(&[], None::<&gio::AppLaunchContext>).is_ok());
    if launched {
        std::thread::sleep(OPEN_APP_WAIT);
    }
    launched
}

fn open_app_in(conn: &zbus::blocking::Connection, shell: &str, app: &str) -> zbus::Result<bool> {
    let reply = conn.call_method(
        Some(shell),
        GESTOS_EXTENSION_PATH,
        Some(GESTOS_EXTENSION_INTERFACE),
        "OpenApp",
        &(app,),
    )?;
    reply.body().deserialize()
}

fn wait_for_focus(
    conn: &zbus::blocking::Connection,
    shell: &str,
    notifications: &str,
    app: &str,
) -> bool {
    let deadline = std::time::Instant::now() + OPEN_APP_TIMEOUT;
    while std::time::Instant::now() < deadline {
        if focused_app_from(conn, shell).as_deref() == Some(app) {
            return true;
        }
        std::thread::sleep(OPEN_APP_POLL);
    }
    let name = crate::key_steps::app_name(app);
    let _ = notify(
        conn,
        notifications,
        &format!("{name} didn\u{2019}t come to the front"),
        "The rest of the gesture didn\u{2019}t run.",
    );
    false
}

/// Asks the GNOME extension which of several gestures was meant, on a card the Shell draws at the
/// pointer. `None` means the user cancelled. An error means the extension can't ask, such as when
/// it isn't running, or is a version from before it could.
pub fn choose_in_gnome_extension(entries: &[ChooserEntry]) -> zbus::Result<Option<usize>> {
    let conn = crate::bus::session()?;
    choose_in_extension(&conn, GNOME_SHELL_NAME, entries)
}

fn choose_in_extension(
    conn: &zbus::blocking::Connection,
    shell: &str,
    entries: &[ChooserEntry],
) -> zbus::Result<Option<usize>> {
    // Each gesture's points go as one list, x and y in turn.
    let gestures: Vec<(&str, &str, Vec<f64>)> = entries
        .iter()
        .map(|entry| {
            let points = entry.points.iter().flat_map(|p| [p.x, p.y]).collect();
            (entry.name.as_str(), entry.description.as_str(), points)
        })
        .collect();
    let reply = conn.call_method(
        Some(shell),
        GESTOS_EXTENSION_PATH,
        Some(GESTOS_EXTENSION_INTERFACE),
        "ChooseGesture",
        &(gestures,),
    )?;
    let choice: i32 = reply.body().deserialize()?;
    Ok(usize::try_from(choice).ok().filter(|&choice| choice < entries.len()))
}

/// Shows an action wheel in GNOME's extension, and gives the slot picked. None means it was closed
/// without one.
pub fn show_action_wheel_in_gnome_extension(
    wheel: &crate::action_wheels::ShownWheel,
) -> zbus::Result<Option<usize>> {
    let conn = crate::bus::session()?;
    // An empty slot goes as one without an action, as D-Bus has no null.
    let slots: Vec<(bool, &str, &str, bool)> = wheel
        .slots
        .iter()
        .map(|slot| match slot {
            Some(slot) => (true, slot.label.as_str(), slot.icon.as_str(), slot.opens_wheel),
            None => (false, "", "", false),
        })
        .collect();
    let reply = conn.call_method(
        Some(GNOME_SHELL_NAME),
        GESTOS_EXTENSION_PATH,
        Some(GESTOS_EXTENSION_INTERFACE),
        "ShowActionWheel",
        &(wheel.name.as_str(), slots, wheel.swipe, wheel.close_after_ms),
    )?;
    let choice: i32 = reply.body().deserialize()?;
    Ok(usize::try_from(choice).ok().filter(|&choice| choice < wheel.slots.len()))
}

// Whether this session was told the extension running is out of date. It stays out of date until
// the next login, so saying it once is enough.
static TOLD_OUTDATED: AtomicBool = AtomicBool::new(false);

type FailureReporter = Box<dyn Fn(String) + Send + Sync>;
static FAILURE_REPORTER: OnceLock<FailureReporter> = OnceLock::new();

/// Where an action that couldn't run is told, said in a few words. Set once, by the daemon.
pub fn report_failures_to(reporter: impl Fn(String) + Send + Sync + 'static) {
    let _ = FAILURE_REPORTER.set(Box::new(reporter));
}

/// An action's result to show: a few words with an icon for them, as a sum's, or what a command
/// printed, which is shown for some seconds in a fixed-width font, lined up on the left as it
/// printed it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ActionResult {
    Message(String, &'static str),
    CommandOutput(String, u32),
}

type ResultReporter = Box<dyn Fn(ActionResult) + Send + Sync>;
static RESULT_REPORTER: OnceLock<ResultReporter> = OnceLock::new();

/// Where an action's result to show is told. Set once, by the daemon.
pub fn report_results_to(reporter: impl Fn(ActionResult) + Send + Sync + 'static) {
    let _ = RESULT_REPORTER.set(Box::new(reporter));
}

pub fn action_result(text: String, icon: &'static str) {
    println!("Action result: {text}");
    if let Some(report) = RESULT_REPORTER.get() {
        report(ActionResult::Message(text, icon));
    }
}

/// What a command printed, shown for some seconds by the step after it.
/// Shows the last lines a command printed, for a step that shows them.
pub fn command_output(printed: String, seconds: u32) {
    let lines: Vec<String> = printed.lines().map(str::to_string).collect();
    let Some(text) = shown_lines(&lines, SHOWN_OUTPUT_LINES, SHOWN_OUTPUT_CHARS) else { return };
    println!("Command output: {text}");
    if let Some(report) = RESULT_REPORTER.get() {
        report(ActionResult::CommandOutput(text, seconds));
    }
}

/// The text selected in another app, read through the Shell, which knows it on Wayland.
fn ask_selected_text(conn: &zbus::blocking::Connection, shell: &str) -> zbus::Result<String> {
    let reply = conn.call_method(
        Some(shell),
        GESTOS_EXTENSION_PATH,
        Some(GESTOS_EXTENSION_INTERFACE),
        "SelectedText",
        &(),
    )?;
    reply.body().deserialize()
}

/// What's copied and selected, as the extension says.
fn ask_copied(conn: &zbus::blocking::Connection, shell: &str) -> zbus::Result<Copied> {
    let reply = conn.call_method(
        Some(shell),
        GESTOS_EXTENSION_PATH,
        Some(GESTOS_EXTENSION_INTERFACE),
        "Copied",
        &(),
    )?;
    let (clipboard, selection, uri_list): (String, String, String) = reply.body().deserialize()?;
    Ok(Copied { clipboard, selection, uri_list })
}

/// Why the extension didn't answer: it's from before what was asked, until the user logs in
/// again, or it isn't on.
fn extension_failure(conn: &zbus::blocking::Connection) -> String {
    let outdated = crate::gnome_extension::info_from(conn, GNOME_SHELL_NAME).is_ok_and(|info| {
        crate::gnome_extension::is_running(&info) && !crate::gnome_extension::is_current(&info)
    });
    if outdated {
        "Log in again to finish updating the \u{201c}Gestos\u{201d} GNOME extension".to_string()
    } else {
        "The \u{201c}Gestos\u{201d} GNOME extension didn't answer".to_string()
    }
}

/// Says that the action being run failed, and why, in a few words.
/// Opens a folder in the file manager, as opening it from another app does. One on another
/// computer is reached by its address.
fn open_folder(location: &str) {
    if location.is_empty() {
        action_failed("No folder was chosen for this gesture".to_string());
        return;
    }
    let file = if location.contains("://") {
        gio::File::for_uri(location)
    } else {
        gio::File::for_path(location)
    };
    if file.query_file_type(gio::FileQueryInfoFlags::NONE, gio::Cancellable::NONE) == gio::FileType::Unknown
        && file.is_native()
    {
        action_failed(format!("The folder \u{201c}{location}\u{201d} isn\u{2019}t there anymore"));
        return;
    }
    if let Err(error) = gio::AppInfo::launch_default_for_uri(&file.uri(), None::<&gio::AppLaunchContext>) {
        action_failed(format!("\u{201c}{location}\u{201d} couldn\u{2019}t be opened: {error}"));
    }
}

pub fn action_failed(why: String) {
    // Printed, as what the daemon prints is its log in the journal, where a failure that wasn't
    // shown can still be found.
    println!("Action failed: {why}");
    if let Some(report) = FAILURE_REPORTER.get() {
        report(why);
    }
}

/// A command that runs a script with the program its first line names, as it would run from a
/// file: the program, the line's argument, then the script. The script is read from memory, as
/// /dev/fd/N, rather than saved to a file, and the file returned holds it until the command starts.
fn script_command(
    interpreter: &crate::command_variables::Interpreter,
    script: &str,
) -> std::io::Result<(Command, std::fs::File)> {
    use std::io::Write;
    use std::os::fd::FromRawFd;
    use std::os::unix::process::CommandExt;
    let fd = unsafe { libc::memfd_create(c"gestos-script".as_ptr(), libc::MFD_CLOEXEC) };
    if fd < 0 {
        return Err(std::io::Error::last_os_error());
    }
    let mut file = unsafe { std::fs::File::from_raw_fd(fd) };
    file.write_all(script.as_bytes())?;
    let mut command = Command::new(&interpreter.program);
    command.args(&interpreter.argument).arg(format!("/dev/fd/{fd}"));
    // Open in the command only, not in the other programs Gestos starts meanwhile.
    unsafe {
        command.pre_exec(move || {
            if libc::fcntl(fd, libc::F_SETFD, 0) < 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    Ok((command, file))
}

// How many of the last lines a command printed, or wrote as errors, are shown, and how much of them:
// as much of each printed line as fits a line of the panel, and a few words of each error. More
// of what it printed is kept, for a step that types it, and some empty lines after its errors.
const KEPT_OUTPUT_LINES: usize = 1000;
const KEPT_ERROR_LINES: usize = 20;
const SHOWN_OUTPUT_LINES: usize = 24;
const SHOWN_ERROR_LINES: usize = 3;
const SHOWN_OUTPUT_CHARS: usize = SHOWN_OUTPUT_LINES * 100;
const SHOWN_ERROR_CHARS: usize = 300;
// How long the last of a command's output is waited for once it ended. An app it started can keep
// writing to it for as long as it runs, and is then read on its own.
const OUTPUT_WAIT: std::time::Duration = std::time::Duration::from_millis(200);

/// The last lines read from a command's output, as it writes them, empty ones too, each passed on
/// to the journal.
struct KeptOutput {
    lines: std::sync::Arc<std::sync::Mutex<std::collections::VecDeque<String>>>,
    ended: std::sync::mpsc::Receiver<()>,
}

impl KeptOutput {
    fn read(pipe: impl std::io::Read + Send + 'static, keep: usize, errors: bool) -> Self {
        use std::io::BufRead;
        let lines: std::sync::Arc<std::sync::Mutex<std::collections::VecDeque<String>>> = Default::default();
        let (ended_tx, ended) = std::sync::mpsc::channel();
        let kept = std::sync::Arc::clone(&lines);
        std::thread::spawn(move || {
            let mut reader = std::io::BufReader::new(pipe);
            let mut bytes = Vec::new();
            while reader.read_until(b'\n', &mut bytes).is_ok_and(|read| read > 0) {
                let line = without_colors(String::from_utf8_lossy(&bytes).trim_end());
                bytes.clear();
                if errors {
                    eprintln!("{line}");
                } else {
                    println!("{line}");
                }
                let mut kept = kept.lock().unwrap_or_else(|e| e.into_inner());
                kept.push_back(line);
                if kept.len() > keep {
                    kept.pop_front();
                }
            }
            let _ = ended_tx.send(());
        });
        KeptOutput { lines, ended }
    }

    /// The lines kept, once the output ended or a moment after the command did.
    fn finish(self) -> Vec<String> {
        let _ = self.ended.recv_timeout(OUTPUT_WAIT);
        self.lines.lock().unwrap_or_else(|e| e.into_inner()).iter().cloned().collect()
    }
}

/// The last `count` lines that aren't empty, as a notification shows them: together, cut short at
/// the end past `max_chars`.
fn shown_lines(lines: &[String], count: usize, max_chars: usize) -> Option<String> {
    let lines: Vec<&str> = lines.iter().map(String::as_str).filter(|line| !line.trim().is_empty()).collect();
    let text = lines[lines.len().saturating_sub(count)..].join("\n");
    if text.is_empty() {
        return None;
    }
    let mut shown: String = text.chars().take(max_chars).collect();
    if shown.len() < text.len() {
        shown.push('…');
    }
    Some(shown)
}

/// A line without the codes terminals color text with.
fn without_colors(line: &str) -> String {
    let mut plain = String::new();
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' && chars.peek() == Some(&'[') {
            chars.next();
            for c in chars.by_ref() {
                if c.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            plain.push(c);
        }
    }
    plain
}

/// What a command that ended badly says about it, or None if it went well.
fn command_failure(program: &str, status: std::io::Result<std::process::ExitStatus>) -> Option<String> {
    match status {
        Ok(status) if status.success() => None,
        Ok(status) => Some(match status.code() {
            Some(code) => format!("{program} failed with code {code}"),
            None => format!("{program} was stopped"),
        }),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            Some(format!("{program} isn't installed"))
        }
        Err(e) => Some(format!("{program} couldn't start: {e}")),
    }
}

/// Runs a window action in the GNOME Shell extension. The extension stays as the user left it, so
/// when it isn't running, a notification says so instead of doing nothing. An old copy can lack
/// the action, or run it the way an older Gestos did, so a notification says that once a session.
fn run_extension_action(
    conn: &zbus::blocking::Connection,
    shell: &str,
    notifications: &str,
    method: &str,
) -> zbus::Result<()> {
    run_extension_action_telling(conn, shell, notifications, method, &TOLD_OUTDATED)
}

fn run_extension_action_telling(
    conn: &zbus::blocking::Connection,
    shell: &str,
    notifications: &str,
    method: &str,
    told_outdated: &AtomicBool,
) -> zbus::Result<()> {
    let ran = call_extension(conn, shell, method).is_ok();
    let outdated = crate::gnome_extension::info_from(conn, shell).is_ok_and(|info| {
        crate::gnome_extension::is_running(&info) && !crate::gnome_extension::is_current(&info)
    });
    if outdated {
        if !told_outdated.swap(true, Ordering::SeqCst) {
            notify(
                conn,
                notifications,
                "The \u{201c}Gestos\u{201d} GNOME extension is out of date",
                "Open Gestos to see how to update it.",
            )?;
        }
        return Ok(());
    }
    if ran {
        return Ok(());
    }
    notify(
        conn,
        notifications,
        "This action needs the \u{201c}Gestos\u{201d} GNOME extension",
        extension_needed_body(conn, shell),
    )
}

/// What gets the extension running: an update if this GNOME is newer than it supports, or else
/// turning it on.
fn extension_needed_body(conn: &zbus::blocking::Connection, shell: &str) -> &'static str {
    let unsupported = crate::gnome_extension::info_from(conn, shell).is_ok_and(|info| {
        crate::gnome_extension::value::<f64>(&info, "state")
            == Some(crate::gnome_extension::STATE_OUT_OF_DATE)
    });
    if unsupported {
        "It doesn't support this version of GNOME yet. Update Gestos to use it."
    } else {
        "Turn it on in Gestos Settings."
    }
}

/// Says that a gesture didn't run, as it needs the extension, which isn't running. On its own
/// thread, so that a busy Shell can't hold up the next gesture.
pub fn tell_gesture_needs_extension() {
    std::thread::spawn(|| {
        let Ok(conn) = crate::bus::session() else { return };
        let body = extension_needed_body(&conn, GNOME_SHELL_NAME);
        let summary = "This gesture needs the \u{201c}Gestos\u{201d} GNOME extension";
        if let Err(e) = notify(&conn, NOTIFICATIONS_NAME, summary, body) {
            log::warn!("Failed to say a gesture needs the extension: {}", e);
        }
    });
}

fn notify(
    conn: &zbus::blocking::Connection,
    notifications: &str,
    summary: &str,
    body: &str,
) -> zbus::Result<()> {
    conn.call_method(
        Some(notifications),
        NOTIFICATIONS_PATH,
        Some(NOTIFICATIONS_NAME),
        "Notify",
        &(
            "Gestos",
            0u32,
            "dialog-warning-symbolic",
            summary,
            body,
            Vec::<&str>::new(),
            HashMap::<&str, zbus::zvariant::Value>::new(),
            -1i32,
        ),
    )?;
    Ok(())
}

/// Experimental: GESTOS_SHORTCUT_DELAY_MS overrides the wait, to find what a desktop needs.
fn temporary_shortcut_pickup_delay(setting: Option<&str>) -> std::time::Duration {
    let millis = setting
        .and_then(|value| value.parse().ok())
        .unwrap_or(TEMPORARY_SHORTCUT_PICKUP_DELAY_MILLIS);
    std::time::Duration::from_millis(millis)
}

type GnomeSchema = (gio::Settings, gio::SettingsSchema);
enum GnomeSettingRequest {
    Read { schema: String, key: String, reply: Sender<Option<String>> },
    Write { schema: String, key: String, value: String, reply: Sender<bool> },
}

/// Without its dconf module GIO quietly reads built-in defaults instead of the user's settings.
pub fn gio_reads_user_settings() -> bool {
    static USES_DCONF: OnceLock<bool> = OnceLock::new();
    *USES_DCONF.get_or_init(|| {
        gio::SettingsBackend::default().type_().name() == "DConfSettingsBackend"
    })
}

/// Answers requests on one thread, because actions run on threads of their own and GIO's objects
/// can't be shared between them. It keeps schemas open, since opening one is the slow part.
/// Values aren't kept: reading one is quick and always sees a shortcut the user just changed.
fn gnome_settings_thread() -> Sender<GnomeSettingRequest> {
    let (sender, requests) = channel::<GnomeSettingRequest>();
    std::thread::spawn(move || {
        let mut schemas: HashMap<String, Option<GnomeSchema>> = HashMap::new();
        let mut open = |schema_id: String, key: &str| {
            let opened = schemas.entry(schema_id).or_insert_with_key(|schema_id| {
                // Opening a schema that isn't installed would abort the whole program.
                let schema = gio::SettingsSchemaSource::default()?.lookup(schema_id, true)?;
                Some((gio::Settings::new(schema_id), schema))
            });
            opened.as_ref().filter(|(_, schema)| schema.has_key(key)).map(|(settings, _)| settings.clone())
        };
        for request in requests {
            match request {
                GnomeSettingRequest::Read { schema, key, reply } => {
                    let value = open(schema, &key).map(|settings| settings.value(&key).print(true).to_string());
                    let _ = reply.send(value);
                }
                GnomeSettingRequest::Write { schema, key, value, reply } => {
                    let written = open(schema, &key).is_some_and(|settings| {
                        let kind = settings.value(&key).type_().to_owned();
                        gio::glib::Variant::parse(Some(&kind), &value)
                            .is_ok_and(|value| settings.set_value(&key, &value).is_ok())
                    });
                    // Written out before the answer, so that GNOME sees it by the time it's used.
                    gio::Settings::sync();
                    let _ = reply.send(written);
                }
            }
        }
    });
    sender
}

fn send_gnome_setting_request(request: GnomeSettingRequest) -> bool {
    static REQUESTS: OnceLock<Sender<GnomeSettingRequest>> = OnceLock::new();
    REQUESTS.get_or_init(gnome_settings_thread).send(request).is_ok()
}

/// A setting as text in gsettings' format, or nothing if this schema doesn't have the key, or the
/// user's settings can't be read here.
pub fn read_gnome_setting(schema_id: &str, key: &str) -> Option<String> {
    if !gio_reads_user_settings() {
        return None;
    }
    let (reply, answer) = channel();
    let request = GnomeSettingRequest::Read { schema: schema_id.to_string(), key: key.to_string(), reply };
    if !send_gnome_setting_request(request) {
        return None;
    }
    answer.recv().ok()?
}

/// Changes a setting to a value in gsettings' format. Whether it was changed.
pub fn write_gnome_setting(schema_id: &str, key: &str, value: &str) -> bool {
    if !gio_reads_user_settings() {
        return false;
    }
    let (reply, answer) = channel();
    let request = GnomeSettingRequest::Write {
        schema: schema_id.to_string(),
        key: key.to_string(),
        value: value.to_string(),
        reply,
    };
    send_gnome_setting_request(request) && answer.recv().unwrap_or(false)
}

/// The first shortcut in a gsettings value like `['<Alt>F10', 'XF86Foo']`, as keys to press. An
/// unassigned one reads `['']` or `@as []`.
fn parse_gnome_shortcut(raw: &str) -> Option<String> {
    let shortcut = raw.split('\'').skip(1).step_by(2).find(|entry| !entry.is_empty())?;
    if shortcut == "disabled" {
        return None;
    }

    let mut keys = String::new();
    let mut rest = shortcut;
    while let Some(after_bracket) = rest.strip_prefix('<') {
        let (modifier, after) = after_bracket.split_once('>')?;
        keys.push_str(match modifier {
            "Alt" => "Alt_L+",
            "Super" => "Super_L+",
            "Shift" => "Shift_L+",
            "Control" | "Ctrl" | "Primary" => "Control_L+",
            _ => return None,
        });
        rest = after;
    }
    keys.push_str(rest);
    Some(keys)
}

/// Whether a program can be found in PATH.
pub(crate) fn is_installed(program: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|path| {
        std::env::split_paths(&path).any(|dir| {
            use std::os::unix::fs::PermissionsExt;
            std::fs::metadata(dir.join(program))
                .is_ok_and(|file| file.is_file() && file.permissions().mode() & 0o111 != 0)
        })
    })
}

/// The first of these commands whose program passes the check, as its program and arguments.
fn first_installed<'a>(
    commands: &[&'a str],
    installed: impl Fn(&str) -> bool,
) -> Option<Vec<&'a str>> {
    commands
        .iter()
        .map(|command| command.split_whitespace().collect::<Vec<_>>())
        .find(|parts| parts.first().is_some_and(|program| installed(program)))
}

/// On its own thread, so that a busy Shell can't hold up the next gesture.
fn spawn_extension_action(method: &'static str) {
    std::thread::spawn(move || {
        let result = crate::bus::session().and_then(|conn| {
            run_extension_action(&conn, GNOME_SHELL_NAME, NOTIFICATIONS_NAME, method)
        });
        if let Err(e) = result {
            log::warn!("Failed to run {}: {}", method, e);
            action_failed("The \u{201c}Gestos\u{201d} GNOME extension didn't answer".to_string());
        }
    });
}

#[derive(Debug, Clone, Default)]
pub struct WaylandContext {
    pub is_gnome: bool,
    pub is_kde: bool,
    pub is_sway: bool,
    pub is_hypr: bool,
    pub is_xfce: bool,
    /// Another X11 desktop, such as Cinnamon or MATE, whose window manager is asked as EWMH says.
    pub is_other_x11: bool,
    pub sway_sock: String,
    pub hypr_sig: String,
    pub uid: u32,
}

impl WaylandContext {
    pub fn discover() -> Self {
        let mut ctx = WaylandContext::default();

        let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
        if desktop.contains("GNOME") || desktop.contains("gnome") || desktop.contains("Ubuntu") {
            ctx.is_gnome = true;
        } else if desktop.contains("KDE") || desktop.contains("kde") {
            ctx.is_kde = true;
        } else if desktop.contains("XFCE") || desktop.contains("xfce") {
            ctx.is_xfce = true;
        }

        if std::env::var("SWAYSOCK").is_ok() {
            ctx.is_sway = true;
            ctx.sway_sock = std::env::var("SWAYSOCK").unwrap();
        } else if std::env::var("HYPRLAND_INSTANCE_SIGNATURE").is_ok() {
            ctx.is_hypr = true;
            ctx.hypr_sig = std::env::var("HYPRLAND_INSTANCE_SIGNATURE").unwrap();
        }

        // Without the variables that name it, the desktop is found by what it runs.
        if !ctx.is_gnome && !ctx.is_kde && !ctx.is_xfce {
            let running = crate::processes::running();
            let runs = |name: &str| running.iter().any(|process| process.name == name);
            if runs("gnome-shell") {
                ctx.is_gnome = true;
            } else if runs("kwin_wayland") {
                ctx.is_kde = true;
            } else if runs("xfwm4") {
                ctx.is_xfce = true;
            }
        }

        ctx.uid = unsafe { libc::getuid() };

        // Find Sway socket or Hyprland signature if not already found in env
        if ctx.uid > 0 {
            let user_run_dir = PathBuf::from(format!("/run/user/{}", ctx.uid));
            if !ctx.is_sway && user_run_dir.exists() {
                if let Ok(entries) = fs::read_dir(&user_run_dir) {
                    for entry in entries.flatten() {
                        let name = entry.file_name().to_string_lossy().into_owned();
                        if name.contains("sway-ipc") && name.contains(".sock") {
                            ctx.sway_sock = user_run_dir.join(name).to_string_lossy().into_owned();
                            ctx.is_sway = true;
                            break;
                        }
                    }
                }
            }

            if !ctx.is_sway && !ctx.is_hypr {
                let hypr_dir = user_run_dir.join("hypr");
                if hypr_dir.exists() {
                    if let Ok(entries) = fs::read_dir(hypr_dir) {
                        for entry in entries.flatten() {
                            let name = entry.file_name().to_string_lossy().into_owned();
                            if name.len() >= 40 {
                                ctx.hypr_sig = name;
                                ctx.is_hypr = true;
                                break;
                            }
                        }
                    }
                }
            }
        }

        ctx.is_other_x11 = !ctx.is_gnome
            && !ctx.is_kde
            && !ctx.is_xfce
            && !ctx.is_sway
            && !ctx.is_hypr
            && crate::active_app::is_x11_session();

        ctx
    }

    pub fn execute_action(
        &self,
        action: &ActionType,
        context: &CommandContext,
        uinput_handler: &dyn Fn(&str),
    ) {
        match action {
            ActionType::Lookup => {
                let self_clone = self.clone();
                std::thread::spawn(move || self_clone.look_up_selection());
            }
            ActionType::Execute(cmd) => {
                // Spawn the command asynchronously in shell
                let self_clone = self.clone();
                let cmd_clone = cmd.clone();
                let context = context.clone();
                std::thread::spawn(move || {
                    self_clone.run_shell_cmd(&cmd_clone, &context, crate::key_steps::CopyWait::Nothing);
                });
            }
            ActionType::Keypress(keys) => {
                uinput_handler(keys);
            }
            ActionType::OpenFolder(location) => {
                let location = location.clone();
                std::thread::spawn(move || open_folder(&location));
            }
            _ => {
                if self.is_sway {
                    self.execute_sway(action, uinput_handler);
                } else if self.is_hypr {
                    self.execute_hypr(action, uinput_handler);
                } else if self.is_gnome {
                    self.execute_gnome(action, uinput_handler);
                } else if self.is_kde {
                    self.execute_kde(action, uinput_handler);
                } else if self.is_xfce {
                    self.execute_xfce(action, uinput_handler);
                } else if self.is_other_x11 {
                    self.execute_other_x11(action, uinput_handler);
                } else {
                    action_failed("This desktop can't run this action".to_string());
                }
            }
        }
    }

    fn execute_sway(&self, action: &ActionType, uinput_handler: &dyn Fn(&str)) {
        match action {
            ActionType::Iconify => self.run_swaymsg("move scratchpad"),
            ActionType::Kill => self.run_swaymsg("kill"),
            ActionType::Maximize => self.run_swaymsg("fullscreen enable"),
            ActionType::Restore => self.run_swaymsg("fullscreen disable"),
            ActionType::ToggleMaximized | ActionType::ToggleFullscreen => {
                self.run_swaymsg("fullscreen toggle")
            }
            ActionType::WorkspaceLeft => self.run_swaymsg("workspace prev_on_output"),
            ActionType::WorkspaceRight => self.run_swaymsg("workspace next_on_output"),
            ActionType::WorkspaceUp => self.run_swaymsg("workspace prev"),
            ActionType::WorkspaceDown => self.run_swaymsg("workspace next"),
            ActionType::ShowOverview => uinput_handler("Super_L"),
            ActionType::ShowAppGrid => uinput_handler("Super_L+d"),
            ActionType::ShowDesktop => uinput_handler("Super_L+d"),
            ActionType::LockScreen => {
                self.run_user_cmd("swaylock", &[]);
            }
            ActionType::Terminal => self.open_terminal(),
            ActionType::VolumeUp => uinput_handler("XF86AudioRaiseVolume"),
            ActionType::VolumeDown => uinput_handler("XF86AudioLowerVolume"),
            ActionType::VolumeMute => uinput_handler("XF86AudioMute"),
            ActionType::MediaPlay => uinput_handler("XF86AudioPlay"),
            ActionType::MediaNext => uinput_handler("XF86AudioNext"),
            ActionType::MediaPrev => uinput_handler("XF86AudioPrev"),
            ActionType::Www => uinput_handler("XF86WWW"),
            ActionType::Home => uinput_handler("XF86Explorer"),
            ActionType::Email => uinput_handler("XF86Mail"),
            ActionType::Search => uinput_handler("XF86Search"),
            ActionType::Calculator => uinput_handler("XF86Calculator"),
            ActionType::ControlCenter => self.open_control_center(),
            ActionType::Logout => uinput_handler("Control_L+Alt_L+Delete"),
            ActionType::Screenshot => uinput_handler("Print"),
            ActionType::ScreenshotWindow => uinput_handler("Alt_L+Print"),
            ActionType::ScreenshotArea => uinput_handler("Shift_L+Print"),
            _ => {}
        }
    }

    fn execute_hypr(&self, action: &ActionType, uinput_handler: &dyn Fn(&str)) {
        match action {
            ActionType::Iconify => {
                self.run_hyprctl("dispatch movetoworkspacesilent special:minimized")
            }
            ActionType::Kill => self.run_hyprctl("dispatch killactive"),
            ActionType::Raise => self.run_hyprctl("dispatch alterzorder top"),
            ActionType::Lower => self.run_hyprctl("dispatch alterzorder bottom"),
            ActionType::Maximize | ActionType::Restore | ActionType::ToggleMaximized => {
                self.run_hyprctl("dispatch fullscreen 1")
            }
            ActionType::ToggleFullscreen => self.run_hyprctl("dispatch fullscreen 0"),
            ActionType::WorkspaceLeft => self.run_hyprctl("dispatch workspace e-1"),
            ActionType::WorkspaceRight => self.run_hyprctl("dispatch workspace e+1"),
            ActionType::WorkspaceUp => self.run_hyprctl("dispatch workspace m-1"),
            ActionType::WorkspaceDown => self.run_hyprctl("dispatch workspace m+1"),
            ActionType::ShowOverview => self.run_hyprctl("dispatch togglespecialworkspace"),
            ActionType::ShowAppGrid => uinput_handler("Super_L+a"),
            ActionType::ShowDesktop => uinput_handler("Super_L+d"),
            ActionType::LockScreen => {
                self.run_user_cmd("hyprlock", &[]);
            }
            ActionType::Terminal => self.open_terminal(),
            ActionType::VolumeUp => uinput_handler("XF86AudioRaiseVolume"),
            ActionType::VolumeDown => uinput_handler("XF86AudioLowerVolume"),
            ActionType::VolumeMute => uinput_handler("XF86AudioMute"),
            ActionType::MediaPlay => uinput_handler("XF86AudioPlay"),
            ActionType::MediaNext => uinput_handler("XF86AudioNext"),
            ActionType::MediaPrev => uinput_handler("XF86AudioPrev"),
            ActionType::Www => uinput_handler("XF86WWW"),
            ActionType::Home => uinput_handler("XF86Explorer"),
            ActionType::Email => uinput_handler("XF86Mail"),
            ActionType::Search => uinput_handler("XF86Search"),
            ActionType::Calculator => uinput_handler("XF86Calculator"),
            ActionType::ControlCenter => self.open_control_center(),
            ActionType::Logout => uinput_handler("Control_L+Alt_L+Delete"),
            ActionType::Screenshot => uinput_handler("Print"),
            ActionType::ScreenshotWindow => uinput_handler("Alt_L+Print"),
            ActionType::ScreenshotArea => uinput_handler("Shift_L+Print"),
            _ => {}
        }
    }

    fn execute_gnome(&self, action: &ActionType, uinput_handler: &dyn Fn(&str)) {
        match action {
            ActionType::Iconify => self.run_gnome_shortcut("minimize", "Super_L+h", uinput_handler),
            ActionType::Kill => self.close_gnome_window(uinput_handler),
            ActionType::Lower => uinput_handler("Alt_L+Escape"),
            ActionType::Maximize => {
                self.run_gnome_shortcut("maximize", "Super_L+Up", uinput_handler)
            }
            ActionType::Restore => {
                self.run_gnome_shortcut("unmaximize", "Super_L+Down", uinput_handler)
            }
            ActionType::ToggleMaximized => {
                self.run_gnome_shortcut("toggle-maximized", "Alt_L+F10", uinput_handler)
            }
            ActionType::WorkspaceLeft => self.run_gnome_shortcut(
                "switch-to-workspace-left",
                "Control_L+Alt_L+Left",
                uinput_handler,
            ),
            ActionType::WorkspaceRight => self.run_gnome_shortcut(
                "switch-to-workspace-right",
                "Control_L+Alt_L+Right",
                uinput_handler,
            ),
            ActionType::WorkspaceUp => self.run_gnome_shortcut(
                "switch-to-workspace-up",
                "Control_L+Alt_L+Up",
                uinput_handler,
            ),
            ActionType::WorkspaceDown => self.run_gnome_shortcut(
                "switch-to-workspace-down",
                "Control_L+Alt_L+Down",
                uinput_handler,
            ),
            ActionType::ShowOverview => {
                self.run_gnome_shortcut("toggle-overview", "Super_L", uinput_handler)
            }
            ActionType::ShowAppGrid => {
                self.run_gnome_shortcut("toggle-application-view", "Super_L+a", uinput_handler)
            }
            ActionType::ToggleFullscreen => {
                self.run_gnome_shortcut("toggle-fullscreen", "F11", uinput_handler)
            }
            ActionType::ShowDesktop => {
                self.run_gnome_shortcut("show-desktop", "Super_L+d", uinput_handler)
            }
            ActionType::LockScreen => {
                self.run_gnome_shortcut("screensaver", "Super_L+l", uinput_handler)
            }
            ActionType::ToggleTileWindows => spawn_extension_action("ToggleTileWindows"),
            ActionType::Terminal => self.open_terminal(),
            ActionType::VolumeUp => {
                self.run_gnome_shortcut("volume-up", "XF86AudioRaiseVolume", uinput_handler)
            }
            ActionType::VolumeDown => {
                self.run_gnome_shortcut("volume-down", "XF86AudioLowerVolume", uinput_handler)
            }
            ActionType::VolumeMute => {
                self.run_gnome_shortcut("volume-mute", "XF86AudioMute", uinput_handler)
            }
            ActionType::MediaPlay => {
                self.run_gnome_shortcut("play", "XF86AudioPlay", uinput_handler)
            }
            ActionType::MediaNext => {
                self.run_gnome_shortcut("next", "XF86AudioNext", uinput_handler)
            }
            ActionType::MediaPrev => {
                self.run_gnome_shortcut("previous", "XF86AudioPrev", uinput_handler)
            }
            ActionType::Www => self.run_gnome_shortcut("www", "XF86WWW", uinput_handler),
            ActionType::Home => self.run_gnome_shortcut("home", "XF86Explorer", uinput_handler),
            ActionType::Email => self.run_gnome_shortcut("email", "XF86Mail", uinput_handler),
            ActionType::Search => self.run_gnome_shortcut("search", "XF86Search", uinput_handler),
            ActionType::Calculator => {
                self.run_gnome_shortcut("calculator", "XF86Calculator", uinput_handler)
            }
            ActionType::ControlCenter => self.open_control_center(),
            ActionType::Logout => {
                self.run_gnome_shortcut("logout", "Control_L+Alt_L+Delete", uinput_handler)
            }
            ActionType::Screenshot => {
                self.run_gnome_shortcut("screenshot", "Print", uinput_handler)
            }
            ActionType::ScreenshotWindow => {
                self.run_gnome_shortcut("window-screenshot", "Alt_L+Print", uinput_handler)
            }
            ActionType::ScreenshotArea => {
                self.run_gnome_shortcut("area-screenshot", "Shift_L+Print", uinput_handler)
            }
            ActionType::Gnome(gkey) => {
                self.run_gnome_shortcut(gkey, "", uinput_handler);
            }
            _ => {}
        }
    }

    fn execute_kde(&self, action: &ActionType, uinput_handler: &dyn Fn(&str)) {
        match action {
            ActionType::Iconify => uinput_handler("Alt_L+F9"),
            ActionType::Kill => uinput_handler("Alt_L+F4"),
            ActionType::Lower => uinput_handler("Alt_L+Escape"),
            ActionType::Maximize | ActionType::ToggleMaximized => uinput_handler("Super_L+Page_Up"),
            ActionType::Restore => uinput_handler("Super_L+Page_Down"),
            ActionType::WorkspaceLeft => uinput_handler("Control_L+F1"),
            ActionType::WorkspaceRight => uinput_handler("Control_L+F2"),
            ActionType::WorkspaceUp => uinput_handler("Control_L+Alt_L+Up"),
            ActionType::WorkspaceDown => uinput_handler("Control_L+Alt_L+Down"),
            ActionType::ShowOverview => uinput_handler("Super_L+w"),
            ActionType::ShowAppGrid => uinput_handler("Alt_L+F1"),
            ActionType::ToggleFullscreen => uinput_handler("F11"),
            ActionType::ShowDesktop => uinput_handler("Super_L+d"),
            ActionType::LockScreen => uinput_handler("Super_L+l"),
            ActionType::Terminal => self.open_terminal(),
            ActionType::VolumeUp => uinput_handler("XF86AudioRaiseVolume"),
            ActionType::VolumeDown => uinput_handler("XF86AudioLowerVolume"),
            ActionType::VolumeMute => uinput_handler("XF86AudioMute"),
            ActionType::MediaPlay => uinput_handler("XF86AudioPlay"),
            ActionType::MediaNext => uinput_handler("XF86AudioNext"),
            ActionType::MediaPrev => uinput_handler("XF86AudioPrev"),
            ActionType::Www => uinput_handler("XF86WWW"),
            ActionType::Home => uinput_handler("XF86Explorer"),
            ActionType::Email => uinput_handler("XF86Mail"),
            ActionType::Search => uinput_handler("XF86Search"),
            ActionType::Calculator => uinput_handler("XF86Calculator"),
            ActionType::ControlCenter => self.open_control_center(),
            ActionType::Logout => uinput_handler("Control_L+Alt_L+Delete"),
            ActionType::Screenshot => uinput_handler("Print"),
            ActionType::ScreenshotWindow => uinput_handler("Alt_L+Print"),
            ActionType::ScreenshotArea => uinput_handler("Shift_L+Print"),
            ActionType::Kde(comp, short) => {
                self.run_user_cmd(
                    "dbus-send",
                    &[
                        "--session",
                        "--type=method_call",
                        "--dest=org.kde.kglobalaccel",
                        &format!("/component/{comp}"),
                        "org.kde.kglobalaccel.Component.invokeShortcut",
                        &format!("string:{short}"),
                    ],
                );
            }
            _ => {}
        }
    }

    fn execute_xfce(&self, action: &ActionType, uinput_handler: &dyn Fn(&str)) {
        match action {
            ActionType::Iconify => uinput_handler("Alt_L+F9"),
            ActionType::Kill => uinput_handler("Alt_L+F4"),
            ActionType::Lower => uinput_handler("Alt_L+Escape"),
            ActionType::Maximize | ActionType::ToggleMaximized => uinput_handler("Alt_L+F10"),
            ActionType::Restore => uinput_handler("Alt_L+F5"),
            ActionType::WorkspaceLeft => uinput_handler("Control_L+Alt_L+Left"),
            ActionType::WorkspaceRight => uinput_handler("Control_L+Alt_L+Right"),
            ActionType::WorkspaceUp => uinput_handler("Control_L+Alt_L+Up"),
            ActionType::WorkspaceDown => uinput_handler("Control_L+Alt_L+Down"),
            ActionType::ShowOverview => uinput_handler("Super_L"),
            ActionType::ShowAppGrid => uinput_handler("Super_L"),
            ActionType::ToggleFullscreen => uinput_handler("Alt_L+F11"),
            ActionType::ShowDesktop => uinput_handler("Control_L+Alt_L+d"),
            ActionType::LockScreen => {
                let self_clone = self.clone();
                std::thread::spawn(move || {
                    self_clone.run_user_cmd("xflock4", &[]);
                });
            }
            ActionType::Terminal => self.open_terminal(),
            ActionType::VolumeUp => uinput_handler("XF86AudioRaiseVolume"),
            ActionType::VolumeDown => uinput_handler("XF86AudioLowerVolume"),
            ActionType::VolumeMute => uinput_handler("XF86AudioMute"),
            ActionType::MediaPlay => uinput_handler("XF86AudioPlay"),
            ActionType::MediaNext => uinput_handler("XF86AudioNext"),
            ActionType::MediaPrev => uinput_handler("XF86AudioPrev"),
            ActionType::Www => uinput_handler("XF86WWW"),
            ActionType::Home => uinput_handler("XF86Explorer"),
            ActionType::Email => uinput_handler("XF86Mail"),
            ActionType::Search => uinput_handler("XF86Search"),
            ActionType::Calculator => uinput_handler("XF86Calculator"),
            ActionType::ControlCenter => self.open_control_center(),
            ActionType::Logout => uinput_handler("Control_L+Alt_L+Delete"),
            ActionType::Screenshot => uinput_handler("Print"),
            ActionType::ScreenshotWindow => uinput_handler("Alt_L+Print"),
            ActionType::ScreenshotArea => uinput_handler("Shift_L+Print"),
            _ => {}
        }
    }

    /// On X11 desktops without a way of their own, the window manager does what it can as EWMH
    /// says, and the rest are the keys Cinnamon and MATE both have by default.
    fn execute_other_x11(&self, action: &ActionType, uinput_handler: &dyn Fn(&str)) {
        if let Some(request) = crate::x11_windows::Request::for_action(action) {
            match crate::x11_windows::send(request) {
                Ok(true) => {}
                Ok(false) if matches!(request, crate::x11_windows::Request::Workspace(_)) => {}
                Ok(false) => action_failed("No window is active".to_string()),
                Err(e) => action_failed(format!("Couldn't ask the window manager: {e}")),
            }
            return;
        }
        match action {
            ActionType::ShowOverview | ActionType::ShowAppGrid => uinput_handler("Super_L"),
            ActionType::LockScreen => uinput_handler("Control_L+Alt_L+l"),
            ActionType::Terminal => self.open_terminal(),
            ActionType::VolumeUp => uinput_handler("XF86AudioRaiseVolume"),
            ActionType::VolumeDown => uinput_handler("XF86AudioLowerVolume"),
            ActionType::VolumeMute => uinput_handler("XF86AudioMute"),
            ActionType::MediaPlay => uinput_handler("XF86AudioPlay"),
            ActionType::MediaNext => uinput_handler("XF86AudioNext"),
            ActionType::MediaPrev => uinput_handler("XF86AudioPrev"),
            ActionType::Www => uinput_handler("XF86WWW"),
            ActionType::Home => uinput_handler("XF86Explorer"),
            ActionType::Email => uinput_handler("XF86Mail"),
            ActionType::Search => uinput_handler("XF86Search"),
            ActionType::Calculator => uinput_handler("XF86Calculator"),
            ActionType::ControlCenter => self.open_control_center(),
            ActionType::Logout => uinput_handler("Control_L+Alt_L+Delete"),
            ActionType::Screenshot => uinput_handler("Print"),
            ActionType::ScreenshotWindow => uinput_handler("Alt_L+Print"),
            ActionType::ScreenshotArea => uinput_handler("Shift_L+Print"),
            _ => action_failed("This desktop can't run this action".to_string()),
        }
    }

    fn control_center_candidates(&self) -> &'static [&'static str] {
        // Sway and Hyprland have no settings app of their own, so use whichever is installed.
        if self.is_sway || self.is_hypr {
            &["gnome-control-center", "systemsettings", "xfce4-settings-manager"]
        } else if self.is_gnome {
            &["gnome-control-center"]
        } else if self.is_kde {
            &["systemsettings"]
        } else if self.is_other_x11 {
            &["cinnamon-settings", "mate-control-center", "xfce4-settings-manager"]
        } else {
            &["xfce4-settings-manager"]
        }
    }

    fn terminal_candidates(&self) -> Vec<&'static str> {
        // Distributions differ in which terminal they ship, and desktops have no reliable shortcut
        // for it. The first choice is the standard way to ask for the user's preferred one.
        let preferred: &[&str] = if self.is_kde {
            &["konsole"]
        } else if self.is_xfce {
            &["xfce4-terminal"]
        } else if self.is_sway || self.is_hypr {
            &["foot", "kitty", "alacritty"]
        } else if self.is_other_x11 {
            // Debian's choice of the user's terminal, then Cinnamon's and MATE's own.
            &["x-terminal-emulator", "gnome-terminal", "mate-terminal"]
        } else {
            // A new window, because Ptyxis otherwise only brings an open one forward.
            &["ptyxis --new-window", "kgx", "gnome-terminal"]
        };
        ["xdg-terminal-exec"]
            .iter()
            .chain(preferred)
            .chain(&["ptyxis --new-window", "kgx", "gnome-terminal", "konsole", "xfce4-terminal", "foot", "kitty", "alacritty", "xterm"])
            .copied()
            .collect()
    }

    fn run_first_installed(&self, commands: &[&str]) {
        if let Some(parts) = first_installed(commands, is_installed) {
            self.launch_user_program(parts[0], &parts[1..]);
        }
    }

    fn open_terminal(&self) {
        self.run_first_installed(&self.terminal_candidates());
    }

    fn open_control_center(&self) {
        self.run_first_installed(self.control_center_candidates());
    }

    fn run_swaymsg(&self, msg: &str) {
        self.run_user_cmd("swaymsg", &msg.split_whitespace().collect::<Vec<_>>());
    }

    fn run_hyprctl(&self, msg: &str) {
        self.run_user_cmd("hyprctl", &msg.split_whitespace().collect::<Vec<_>>());
    }

    /// Closes the focused window in the extension, as its close button does. A pressed shortcut
    /// is only the way when the extension isn't running.
    fn close_gnome_window(&self, uinput_handler: &dyn Fn(&str)) {
        let closed = crate::bus::session()
            .and_then(|conn| call_extension(&conn, GNOME_SHELL_NAME, "CloseWindow"));
        if closed.is_err() {
            self.run_gnome_shortcut("close", "Alt_L+F4", uinput_handler);
        }
    }

    fn run_gnome_shortcut(&self, key: &str, fallback_keys: &str, uinput_handler: &dyn Fn(&str)) {
        let schemas = GNOME_SHORTCUT_SCHEMAS;

        // An action can be unassigned and still have a fixed key, like www and www-static.
        let static_key = format!("{key}-static");
        for candidate in [key, static_key.as_str()] {
            for schema in &schemas {
                if let Some(shortcut) = self.get_gnome_shortcut(schema, candidate) {
                    uinput_handler(&shortcut);
                    return;
                }
            }
        }

        // GSettings lookup failed or returned disabled. Try temporary binding. One at a time:
        // two gestures' actions binding the same keys at once would run each other's.
        static TEMPORARY_BINDING: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _binding = TEMPORARY_BINDING.lock().unwrap_or_else(|e| e.into_inner());
        for schema in &schemas {
            if let Some(orig_val) = self.gsettings_get(schema, key) {
                self.gsettings_set(schema, key, "['<Super><Shift><Control><Alt>F12']");
                let setting = std::env::var("GESTOS_SHORTCUT_DELAY_MS").ok();
                std::thread::sleep(temporary_shortcut_pickup_delay(setting.as_deref()));

                uinput_handler("Super_L+Shift_L+Control_L+Alt_L+F12");
                std::thread::sleep(TEMPORARY_SHORTCUT_RESTORE_DELAY);

                self.gsettings_set(schema, key, &orig_val);
                return;
            }
        }

        if !fallback_keys.is_empty() {
            uinput_handler(fallback_keys);
        } else {
            action_failed(format!("GNOME has no shortcut for \u{201c}{key}\u{201d}"));
        }
    }

    fn get_gnome_shortcut(&self, schema: &str, key: &str) -> Option<String> {
        parse_gnome_shortcut(&self.gsettings_get(schema, key)?)
    }

    fn gsettings_get(&self, schema: &str, key: &str) -> Option<String> {
        read_gnome_setting(schema, key)
    }

    fn gsettings_set(&self, schema: &str, key: &str, value: &str) {
        if !write_gnome_setting(schema, key, value) {
            action_failed(format!("Couldn't change GNOME's shortcut \u{201c}{key}\u{201d}"));
        }
    }

    /// The app of the focused window on Sway or Hyprland, as `active_app` tells it. `None` when this
    /// is neither, or it couldn't be asked.
    pub fn compositor_active_app(&self) -> Option<Option<String>> {
        if self.is_sway {
            let tree = self.run_user_cmd_output("swaymsg", &["-t", "get_tree", "-r"])?;
            crate::active_app::sway_active_app(&tree)
        } else if self.is_hypr {
            let window = self.run_user_cmd_output("hyprctl", &["activewindow", "-j"])?;
            crate::active_app::hyprland_active_app(&window)
        } else {
            None
        }
    }

    /// The text selected in any app, its primary selection: through the extension on GNOME, and
    /// with the tools for it elsewhere. None if nothing is, or it can't be read.
    fn selected_text(&self) -> Option<String> {
        if self.is_gnome {
            let text = crate::bus::session()
                .and_then(|conn| ask_selected_text(&conn, GNOME_SHELL_NAME));
            return match text {
                Ok(text) => Some(text),
                Err(e) => {
                    log::warn!("Couldn't ask the extension for the selection: {e}");
                    action_failed("The \u{201c}Gestos\u{201d} GNOME extension didn't answer".to_string());
                    None
                }
            };
        }
        let readers: &[(&str, &[&str])] = if crate::active_app::is_x11_session() {
            &[("xclip", &["-o", "-selection", "primary"]), ("xsel", &["-o", "-p"])]
        } else {
            &[("wl-paste", &["--primary", "--no-newline"])]
        };
        for (program, args) in readers {
            // An app that holds the selection and never answers would keep the gesture waiting.
            let output = self
                .build_user_command("timeout", &[&[CLIPBOARD_READ_TIMEOUT, *program], *args].concat())
                .stdin(Stdio::null())
                .stderr(Stdio::null())
                .output();
            match output {
                Ok(output) if output.status.code() == Some(NOT_FOUND) => continue,
                Ok(output) if output.status.code() == Some(TIMED_OUT) => {
                    action_failed(format!("{program} didn't answer"));
                    return None;
                }
                Ok(output) => return Some(String::from_utf8_lossy(&output.stdout).into_owned()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(_) => return None,
            }
        }
        action_failed(format!("{} isn't installed", readers[0].0));
        None
    }

    /// Opens the text selected, works it out, or searches the web for it.
    fn look_up_selection(&self) {
        let Some(text) = self.selected_text() else { return };
        let home = std::env::var_os("HOME").map(PathBuf::from);
        match crate::lookup::lookup_for(&text, home.as_deref()) {
            None => action_failed("Nothing is selected".to_string()),
            Some(crate::lookup::Lookup::Sum(written, result)) => {
                action_result(format!("{written} = {result}"), "accessories-calculator-symbolic");
            }
            Some(crate::lookup::Lookup::Email(address)) => {
                self.run_user_cmd("xdg-open", &[&format!("mailto:{address}")]);
            }
            Some(crate::lookup::Lookup::File(path)) => {
                self.run_user_cmd("xdg-open", &[&path.to_string_lossy()]);
            }
            Some(crate::lookup::Lookup::Web(url) | crate::lookup::Lookup::Search(url)) => {
                self.run_user_cmd("xdg-open", &[&url]);
            }
        }
    }

    /// Runs a command as the user would type it in a shell, or a script with the program its first
    /// line names, as a script file runs. Gives the last lines it printed, or nothing if it
    /// failed. The one place a shell belongs: Run Command and an advanced action's commands take whatever the user
    /// would type in one. One given the variables doesn't run without what's copied, as it would
    /// run with nothing in its place. `after_copy` says what a copy made right before it copies,
    /// which it waits for.
    pub fn run_shell_cmd(
        &self,
        shell_command: &ShellCommand,
        context: &CommandContext,
        after_copy: crate::key_steps::CopyWait,
    ) -> Option<String> {
        use crate::command_variables::{file_paths, too_big, variables};
        let cmd = shell_command.text.as_str();
        let interpreter = shell_command.interpreter();
        // What's said when it fails: the program its first line names, or the command.
        let name = interpreter
            .as_ref()
            .map_or_else(|| crate::config::short_command(cmd), |interpreter| interpreter.name().to_string());
        // Kept open until it has started, as it's read from there.
        let mut script = None;
        let mut command = match &interpreter {
            Some(interpreter) => match script_command(interpreter, cmd) {
                Ok((command, file)) => {
                    script = Some(file);
                    command
                }
                Err(e) => {
                    action_failed(format!("{name} couldn't start: {e}"));
                    return None;
                }
            },
            None => {
                let mut command = Command::new("sh");
                command.arg("-c").arg(cmd);
                command
            }
        };
        if shell_command.variables {
            let copied = match self.copied_for_command(after_copy) {
                Ok(copied) => copied,
                Err(why) => {
                    action_failed(why);
                    return None;
                }
            };
            // The copied files are its arguments, after the name sh -c gives itself. A script
            // started from its file has the file as that name.
            if interpreter.is_none() {
                command.arg("gestos");
            }
            command.args(file_paths(&uris(&copied.uri_list)));
            for (variable, value) in variables(context, &copied) {
                if too_big(variable, &value) {
                    action_failed(format!("What's copied is too big to give to {name}"));
                    return None;
                }
                command.env(variable, value);
            }
        }
        // What it writes still reaches the journal, and the last of it is kept to show: why it
        // failed, or what it printed, for a step that shows it.
        command.stdout(Stdio::piped()).stderr(Stdio::piped());
        let spawned = command.spawn();
        drop(script);
        let mut child = match spawned {
            Ok(child) => child,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && interpreter.is_some() => {
                action_failed(format!("{name} isn't installed"));
                return None;
            }
            Err(e) => {
                action_failed(format!("{name} couldn't start: {e}"));
                return None;
            }
        };
        let printed = child.stdout.take().map(|pipe| KeptOutput::read(pipe, KEPT_OUTPUT_LINES, false));
        let errors = child.stderr.take().map(|pipe| KeptOutput::read(pipe, KEPT_ERROR_LINES, true));
        let status = child.wait();
        let printed = printed.map(KeptOutput::finish).unwrap_or_default();
        let errors = errors
            .map(KeptOutput::finish)
            .and_then(|lines| shown_lines(&lines, SHOWN_ERROR_LINES, SHOWN_ERROR_CHARS));
        // sh -c says 127 when it can't find the program. In a script, it's any program the script
        // runs, which its error names.
        let failure = match status {
            Ok(status) if status.code() == Some(127) && interpreter.is_none() => Some(format!("{name} isn't installed")),
            Ok(status) if !status.success() && errors.is_some() => errors,
            status => command_failure(&name, status),
        };
        if let Some(failure) = failure {
            action_failed(failure);
            return None;
        }
        // Without the empty lines it ends with, as a typed result would press Enter for each.
        Some(printed.join("\n").trim_end_matches(['\n', ' ', '\t']).to_string())
    }

    /// Text for a step to type, with its variables filled in: what's copied, read as a command
    /// reads it, if it uses that, and what the command before it printed. Nothing if what's copied
    /// can't be read, or the text is too long to type, which it says.
    pub fn typed_text(
        &self,
        typed: &crate::command_variables::TypedText,
        context: &CommandContext,
        after_copy: crate::key_steps::CopyWait,
        result: &str,
    ) -> Option<String> {
        let copied = if typed.reads_copied() {
            match self.copied_for_command(after_copy) {
                Ok(copied) => copied,
                Err(why) => {
                    action_failed(why);
                    return None;
                }
            }
        } else {
            Copied::default()
        };
        let filled = typed.filled(&crate::command_variables::typed_variables(context, &copied, result));
        if filled.chars().count() > crate::key_steps::MAX_TYPED_CHARS {
            action_failed("The text to type is too long".to_string());
            return None;
        }
        Some(filled)
    }

    /// Waits for what a copy just made copies, to paste it, and says so if there's nothing. After a
    /// shortcut, which can copy what isn't text or files, such as an image, it only waits.
    pub fn wait_for_copy(&self, after_copy: crate::key_steps::CopyWait) -> bool {
        use crate::key_steps::CopyWait;
        if after_copy == CopyWait::Nothing {
            return true;
        }
        match self.copied_for_command(after_copy) {
            Ok(_) => true,
            Err(_) if after_copy == CopyWait::Anything => true,
            Err(why) => {
                action_failed(why);
                false
            }
        }
    }

    /// What's copied, for a command that uses it, or why it can't be had. Right after a copy, it's
    /// what that copy put there, once it's there: what was copied before was cleared. A copy of
    /// the selected files only counts once there are files.
    fn copied_for_command(&self, after_copy: crate::key_steps::CopyWait) -> Result<Copied, String> {
        use crate::key_steps::{CopyKind, CopyWait};
        if let Some(package) = crate::command_variables::missing_clipboard_reader() {
            return Err(format!("{package} isn't installed, which commands need to get what's copied"));
        }
        let deadline = std::time::Instant::now() + COPY_TIMEOUT;
        loop {
            let copied = self.copied()?;
            let (arrived, missing) = match after_copy {
                CopyWait::Nothing => (true, ""),
                CopyWait::Anything => (!copied.clipboard.is_empty() || !uris(&copied.uri_list).is_empty(), "Nothing was copied"),
                CopyWait::Kind(CopyKind::Files) => (!uris(&copied.uri_list).is_empty(), "No files were selected"),
                CopyWait::Kind(CopyKind::Text) => (!copied.clipboard.is_empty(), "No text was selected"),
            };
            if arrived {
                return Ok(copied);
            }
            if std::time::Instant::now() >= deadline {
                return Err(missing.to_string());
            }
            std::thread::sleep(COPY_POLL);
        }
    }

    /// What's copied and selected, which a command can't read itself on GNOME.
    fn copied(&self) -> Result<Copied, String> {
        if self.is_gnome {
            let conn = crate::bus::session().map_err(|e| e.to_string())?;
            return ask_copied(&conn, GNOME_SHELL_NAME).map_err(|e| {
                log::warn!("Couldn't ask the extension what's copied: {e}");
                extension_failure(&conn)
            });
        }
        // Text only, as a command can't be given an image as a variable.
        let is_x11 = crate::active_app::is_x11_session();
        let (clipboard, selection): (&[&str], &[&str]) = if is_x11 {
            (
                &["xclip", "-o", "-selection", "clipboard", "-t", "UTF8_STRING"],
                &["xclip", "-o", "-selection", "primary", "-t", "UTF8_STRING"],
            )
        } else {
            (
                &["wl-paste", "--no-newline", "--type", "text"],
                &["wl-paste", "--no-newline", "--primary", "--type", "text"],
            )
        };
        let files_as = |kind: &'static str| -> Vec<&'static str> {
            if is_x11 {
                vec!["xclip", "-o", "-selection", "clipboard", "-t", kind]
            } else {
                vec!["wl-paste", "--no-newline", "--type", kind]
            }
        };
        // Nothing to read is an empty answer. One that never comes, as from a desktop that
        // doesn't let it read, is a failure, rather than the command waiting forever.
        let read = |command: &[&str]| -> Result<String, String> {
            let output = self
                .build_user_command("timeout", &[&[CLIPBOARD_READ_TIMEOUT], command].concat())
                .stdin(Stdio::null())
                .stderr(Stdio::null())
                .output();
            match output {
                Ok(output) if output.status.code() == Some(TIMED_OUT) => {
                    Err(format!("{} didn't answer", command[0]))
                }
                Ok(output) if output.status.success() => Ok(String::from_utf8_lossy(&output.stdout).into_owned()),
                _ => Ok(String::new()),
            }
        };
        // In the first form the file manager offers them in.
        let mut uri_list = String::new();
        for kind in crate::command_variables::COPIED_FILE_TYPES {
            uri_list = read(&files_as(kind))?;
            if !uris(&uri_list).is_empty() {
                break;
            }
        }
        Ok(Copied { clipboard: read(clipboard)?, selection: read(selection)?, uri_list })
    }

    /// Clears what's copied, before a copy made for a command, which can then tell when the copy
    /// is there. Says whether it could, as otherwise the command could get what was copied before.
    pub fn clear_copied(&self) -> bool {
        let cleared = if self.is_gnome {
            crate::bus::session().map_err(|e| e.to_string()).and_then(|conn| {
                call_extension(&conn, GNOME_SHELL_NAME, "ClearClipboard").map_err(|e| {
                    log::warn!("Couldn't ask the extension to clear what's copied: {e}");
                    extension_failure(&conn)
                })
            })
        } else {
            let is_x11 = crate::active_app::is_x11_session();
            let (program, package) = if is_x11 { ("xclip", "xclip") } else { ("wl-copy", "wl-clipboard") };
            let args: &[&str] = if is_x11 {
                &[CLIPBOARD_READ_TIMEOUT, "xclip", "-selection", "clipboard", "-i", "/dev/null"]
            } else {
                &[CLIPBOARD_READ_TIMEOUT, "wl-copy", "--clear"]
            };
            if !is_installed(program) {
                Err(format!("{package} isn't installed, which commands need to get what's copied"))
            } else {
                match self.build_user_command("timeout", args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status() {
                    Ok(status) if status.success() => Ok(()),
                    _ => Err(format!("{program} couldn't clear what's copied")),
                }
            }
        };
        if let Err(why) = &cleared {
            action_failed(why.clone());
        }
        cleared.is_ok()
    }

    // Runs a program in the user session's DBUS environment
    fn run_user_cmd(&self, program: &str, args: &[&str]) {
        let status = self
            .build_user_command(program, args)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .and_then(|mut child| child.wait());
        if let Some(failure) = command_failure(program, status) {
            action_failed(failure);
        }
    }

/// Starts an app that stays open, such as a terminal, without waiting for it to close: the
    /// gesture's next actions run now. It's waited for on a thread of its own, so it doesn't stay
    /// a zombie once it closes.
    fn launch_user_program(&self, program: &str, args: &[&str]) {
        let started = self
            .build_user_command(program, args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        match started {
            Ok(mut child) => {
                let program = program.to_string();
                let started_at = std::time::Instant::now();
                std::thread::spawn(move || {
                    let status = child.wait();
                    // Only a failure to open is one: later, it's the user closing the app.
                    if started_at.elapsed() < LAUNCH_FAILURE_WINDOW {
                        if let Some(failure) = command_failure(&program, status) {
                            action_failed(failure);
                        }
                    }
                });
            }
            Err(e) => {
                if let Some(failure) = command_failure(program, Err(e)) {
                    action_failed(failure);
                }
            }
        }
    }

    fn run_user_cmd_output(&self, program: &str, args: &[&str]) -> Option<String> {
        let output = self.build_user_command(program, args).output().ok()?;
        if output.status.success() {
            Some(String::from_utf8_lossy(&output.stdout).into_owned())
        } else {
            None
        }
    }

    /// Arguments stay separate all the way, so nothing in them can be read as shell syntax.
    fn build_user_command(&self, program: &str, args: &[&str]) -> Command {
        let mut command = Command::new(program);
        command.args(args);
        if Path::new(&format!("/run/user/{}/bus", self.uid)).exists()
            && std::env::var("DBUS_SESSION_BUS_ADDRESS").is_err()
        {
            command.env(
                "DBUS_SESSION_BUS_ADDRESS",
                format!("unix:path=/run/user/{}/bus", self.uid),
            );
        }
        // These may have been found by looking, rather than in the environment.
        if self.is_sway {
            command.env("SWAYSOCK", &self.sway_sock);
        } else if self.is_hypr {
            command.env("HYPRLAND_INSTANCE_SIGNATURE", &self.hypr_sig);
        }
        command
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_last_lines_a_command_wrote_are_kept_without_colors() {
        let mut child = Command::new("sh")
            .arg("-c")
            .arg(r#"printf 'one\n\ntwo\n\033[31mthree\033[0m\nfour' >&2"#)
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let kept = KeptOutput::read(child.stderr.take().unwrap(), 3, true);
        child.wait().unwrap();
        assert_eq!(kept.finish(), ["two", "three", "four"]);
    }

    /// A script run as Gestos runs it, given these files.
    fn run_script(script: &str, files: &[&str]) -> std::io::Result<std::process::Output> {
        let interpreter = crate::command_variables::ShellCommand::from(script).interpreter().unwrap();
        let (mut command, file) = script_command(&interpreter, script)?;
        let output = command.args(files).output();
        drop(file);
        output
    }

    #[test]
    fn a_script_is_run_by_the_program_its_first_line_names() {
        let printed = |output: std::process::Output| String::from_utf8_lossy(&output.stdout).into_owned();
        let script = "#!/bin/sh\nfor file in \"$@\"; do printf '%s\\n' \"$file\"; done";
        assert_eq!(printed(run_script(script, &["/a b/c.txt", "-n"]).unwrap()), "/a b/c.txt\n-n\n");
        // The line's argument is given to the program: -e stops sh at the first failure.
        let stopped = run_script("#!/bin/sh -e\nfalse\necho after", &[]).unwrap();
        assert!(!stopped.status.success());
        assert_eq!(printed(stopped), "");
        if is_installed("python3") {
            let script = "#!/usr/bin/env python3\nimport sys\nprint(sys.argv[1:])";
            assert_eq!(printed(run_script(script, &["a b"]).unwrap()), "['a b']\n");
        }
        let missing = run_script("#!/nowhere/gestos-test\n", &[]).unwrap_err();
        assert_eq!(missing.kind(), std::io::ErrorKind::NotFound);
    }

    #[test]
    fn an_app_left_running_doesnt_keep_its_command_waiting() {
        let mut child = Command::new("sh")
            .arg("-c")
            .arg("echo started; sleep 5 &")
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let kept = KeptOutput::read(child.stdout.take().unwrap(), 3, false);
        child.wait().unwrap();
        let started = std::time::Instant::now();
        assert_eq!(kept.finish(), ["started"]);
        assert!(started.elapsed() < std::time::Duration::from_secs(2));
    }

    #[test]
    fn long_output_is_cut_short() {
        let long = "x".repeat(SHOWN_ERROR_CHARS + 10);
        let shown = shown_lines(&[long], SHOWN_ERROR_LINES, SHOWN_ERROR_CHARS).unwrap();
        assert_eq!(shown.chars().count(), SHOWN_ERROR_CHARS + 1);
        assert!(shown.ends_with('…'));
        assert_eq!(shown_lines(&[], SHOWN_ERROR_LINES, SHOWN_ERROR_CHARS), None);
        assert_eq!(shown_lines(&[" ".to_string()], SHOWN_ERROR_LINES, SHOWN_ERROR_CHARS), None);
        // The last 24 lines a command printed are shown whole, without the empty ones.
        let printed: Vec<String> = (0..=SHOWN_OUTPUT_LINES).map(|n| format!("{n:>3}  {}", "x".repeat(70))).collect();
        let mut with_empty = printed.clone();
        with_empty.insert(5, String::new());
        assert_eq!(
            shown_lines(&with_empty, SHOWN_OUTPUT_LINES, SHOWN_OUTPUT_CHARS),
            Some(printed[1..].join("\n"))
        );
    }

    use super::*;
    use std::sync::atomic::{AtomicI32, AtomicUsize};
    use std::sync::{Arc, Mutex};

    #[derive(Clone, Default)]
    struct FakeShell {
        extension_active: Arc<AtomicBool>,
        tile_calls: Arc<AtomicUsize>,
        notifications: Arc<AtomicUsize>,
        choice: Arc<AtomicI32>,
        chooser_points: Arc<Mutex<Vec<Vec<f64>>>>,
        focused_app: Arc<Mutex<String>>,
        // The extension GNOME says it runs, if it runs one: its fingerprint, if it has one.
        running_fingerprint: Arc<Mutex<Option<Option<String>>>>,
    }

    struct FakeExtensions(FakeShell);
    #[zbus::interface(name = "org.gnome.Shell.Extensions")]
    impl FakeExtensions {
        fn get_extension_info(&self, _uuid: String) -> HashMap<String, zbus::zvariant::OwnedValue> {
            let owned = |value: zbus::zvariant::Value| value.try_to_owned().unwrap();
            let mut info = HashMap::new();
            if let Some(fingerprint) = self.0.running_fingerprint.lock().unwrap().clone() {
                info.insert("state".to_string(), owned(1.0f64.into()));
                let version = crate::gnome_extension::VERSION;
                info.insert("version-name".to_string(), owned(version.into()));
                if let Some(fingerprint) = fingerprint {
                    info.insert("gestos-fingerprint".to_string(), owned(fingerprint.into()));
                }
            }
            info
        }
    }

    struct FakeExtension(FakeShell);
    #[zbus::interface(name = "io.github.deters.Gestos.Extension")]
    impl FakeExtension {
        fn toggle_tile_windows(&self) -> zbus::fdo::Result<bool> {
            if !self.0.extension_active.load(Ordering::SeqCst) {
                return Err(zbus::fdo::Error::UnknownMethod("not loaded".to_string()));
            }
            self.0.tile_calls.fetch_add(1, Ordering::SeqCst);
            Ok(true)
        }

        fn focused_app(&self) -> String {
            self.0.focused_app.lock().unwrap().clone()
        }

        fn open_app(&self, app: String) -> bool {
            let known = app != "org.example.Missing";
            if known {
                *self.0.focused_app.lock().unwrap() = app;
            }
            known
        }

        fn choose_gesture(&self, gestures: Vec<(String, String, Vec<f64>)>) -> i32 {
            *self.0.chooser_points.lock().unwrap() =
                gestures.into_iter().map(|(_, _, points)| points).collect();
            self.0.choice.load(Ordering::SeqCst)
        }
    }

    struct FakeNotifications(FakeShell);
    #[zbus::interface(name = "org.freedesktop.Notifications")]
    impl FakeNotifications {
        #[allow(clippy::too_many_arguments)]
        fn notify(
            &self,
            _app: String,
            _replaces: u32,
            _icon: String,
            _summary: String,
            _body: String,
            _actions: Vec<String>,
            _hints: HashMap<String, zbus::zvariant::OwnedValue>,
            _timeout: i32,
        ) -> u32 {
            self.0.notifications.fetch_add(1, Ordering::SeqCst);
            1
        }
    }

    // The name is unique per test and process, so this can't reach the real Shell on the bus.
    fn tile_windows_with(shell: &FakeShell, test: &str) -> Option<()> {
        tile_windows_times(shell, test, 1)
    }

    fn tile_windows_times(shell: &FakeShell, test: &str, times: usize) -> Option<()> {
        let conn = zbus::blocking::Connection::session().ok()?;
        let name = format!("io.github.deters.GestosTestTile{}.P{}", test, std::process::id());
        let _service = zbus::blocking::connection::Builder::session()
            .and_then(|b| b.name(name.clone()))
            .and_then(|b| b.serve_at(GESTOS_EXTENSION_PATH, FakeExtension(shell.clone())))
            .and_then(|b| b.serve_at(NOTIFICATIONS_PATH, FakeNotifications(shell.clone())))
            .and_then(|b| b.serve_at("/org/gnome/Shell", FakeExtensions(shell.clone())))
            .and_then(|b| b.build())
            .unwrap();
        let told = AtomicBool::new(false);
        for _ in 0..times {
            run_extension_action_telling(&conn, &name, &name, "ToggleTileWindows", &told).unwrap();
        }
        Some(())
    }

    #[test]
    fn an_outdated_extension_is_mentioned_once() {
        let shell = FakeShell {
            extension_active: Arc::new(AtomicBool::new(true)),
            // Another extension's code, with the same version.
            running_fingerprint: Arc::new(Mutex::new(Some(Some("0123456789abcdef".to_string())))),
            ..Default::default()
        };
        if tile_windows_times(&shell, "Outdated", 2).is_none() {
            return;
        }
        assert_eq!(shell.tile_calls.load(Ordering::SeqCst), 2);
        assert_eq!(shell.notifications.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_current_extension_is_not_mentioned() {
        let fingerprint = crate::gnome_extension::FINGERPRINT.to_string();
        let shell = FakeShell {
            extension_active: Arc::new(AtomicBool::new(true)),
            running_fingerprint: Arc::new(Mutex::new(Some(Some(fingerprint)))),
            ..Default::default()
        };
        if tile_windows_with(&shell, "Current").is_none() {
            return;
        }
        assert_eq!(shell.notifications.load(Ordering::SeqCst), 0);
    }

    fn choose_with(shell: &FakeShell, test: &str) -> Option<zbus::Result<Option<usize>>> {
        let conn = zbus::blocking::Connection::session().ok()?;
        let name = format!("io.github.deters.GestosTestChoose{}.P{}", test, std::process::id());
        let _service = zbus::blocking::connection::Builder::session()
            .and_then(|b| b.name(name.clone()))
            .and_then(|b| b.serve_at(GESTOS_EXTENSION_PATH, FakeExtension(shell.clone())))
            .and_then(|b| b.build())
            .unwrap();
        let point = |x, y| crate::protractor::Point2D { x, y };
        let entries = ["Back", "Close"].map(|name| ChooserEntry {
            name: name.to_string(),
            description: String::new(),
            points: vec![point(0.0, 1.0), point(2.0, 3.0)],
        });
        Some(choose_in_extension(&conn, &name, &entries))
    }

    #[test]
    fn the_extension_says_which_app_has_focus() {
        let Ok(conn) = zbus::blocking::Connection::session() else { return };
        let shell = FakeShell::default();
        let name = format!("io.github.deters.GestosTestFocus.P{}", std::process::id());
        let _service = zbus::blocking::connection::Builder::session()
            .and_then(|b| b.name(name.clone()))
            .and_then(|b| b.serve_at(GESTOS_EXTENSION_PATH, FakeExtension(shell.clone())))
            .and_then(|b| b.build())
            .unwrap();
        assert_eq!(focused_app_from(&conn, &name), None);
        *shell.focused_app.lock().unwrap() = "org.mozilla.firefox".to_string();
        assert_eq!(focused_app_from(&conn, &name).as_deref(), Some("org.mozilla.firefox"));
    }

    #[test]
    fn an_app_opened_by_the_extension_is_ready_once_it_has_focus() {
        let Ok(conn) = zbus::blocking::Connection::session() else { return };
        let shell = FakeShell::default();
        let name = format!("io.github.deters.GestosTestOpen.P{}", std::process::id());
        let _service = zbus::blocking::connection::Builder::session()
            .and_then(|b| b.name(name.clone()))
            .and_then(|b| b.serve_at(GESTOS_EXTENSION_PATH, FakeExtension(shell.clone())))
            .and_then(|b| b.build())
            .unwrap();
        assert!(open_app_in(&conn, &name, "org.mozilla.firefox").unwrap());
        assert!(wait_for_focus(&conn, &name, &name, "org.mozilla.firefox"));
        assert!(!open_app_in(&conn, &name, "org.example.Missing").unwrap());
    }

    #[test]
    fn the_extension_says_which_gesture_was_chosen() {
        let shell = FakeShell::default();
        shell.choice.store(1, Ordering::SeqCst);
        let Some(choice) = choose_with(&shell, "Picked") else { return };
        assert_eq!(choice.unwrap(), Some(1));
        assert_eq!(*shell.chooser_points.lock().unwrap(), [[0.0, 1.0, 2.0, 3.0]; 2]);
    }

    #[test]
    fn a_cancelled_or_unknown_choice_is_none() {
        let shell = FakeShell::default();
        for choice in [-1, 2] {
            shell.choice.store(choice, Ordering::SeqCst);
            let Some(result) = choose_with(&shell, &format!("Cancelled{}", choice + 1)) else {
                return;
            };
            assert_eq!(result.unwrap(), None);
        }
    }

    #[test]
    fn tile_windows_uses_a_running_extension() {
        let shell = FakeShell {
            extension_active: Arc::new(AtomicBool::new(true)),
            ..Default::default()
        };
        if tile_windows_with(&shell, "Active").is_none() {
            return;
        }
        assert_eq!(shell.tile_calls.load(Ordering::SeqCst), 1);
        assert_eq!(shell.notifications.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn tile_windows_says_when_the_extension_isnt_running() {
        let shell = FakeShell::default();
        if tile_windows_with(&shell, "Missing").is_none() {
            return;
        }
        assert_eq!(shell.tile_calls.load(Ordering::SeqCst), 0);
        assert_eq!(shell.notifications.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn only_tiling_needs_the_extension() {
        assert!(ActionType::ToggleTileWindows.needs_gnome_extension());
        assert!(!ActionType::Maximize.needs_gnome_extension());
        assert!(!ActionType::Gnome("close".to_string()).needs_gnome_extension());
    }

    #[test]
    fn tile_windows_survives_saving() {
        let action = ActionType::ToggleTileWindows;
        assert_eq!(ActionType::from_string(&action.to_string()), Some(action));
    }

    #[test]
    fn arranging_windows_is_tiling_now() {
        assert_eq!(
            ActionType::from_string("toggle-arrange-windows"),
            Some(ActionType::ToggleTileWindows)
        );
    }

    #[test]
    fn a_missing_gnome_schema_or_key_is_not_a_problem() {
        assert_eq!(read_gnome_setting("org.example.gestos.missing", "close"), None);
        assert_eq!(read_gnome_setting("org.gnome.desktop.wm.keybindings", "not-a-key"), None);
    }

    /// Changes a real setting for a moment, so it only runs on request.
    #[test]
    #[ignore]
    fn gio_sees_a_shortcut_changed_after_the_schema_was_opened() {
        let (schema, key) = ("org.gnome.desktop.wm.keybindings", "set-spew-mark");
        let original = read_gnome_setting(schema, key).unwrap();

        assert!(write_gnome_setting(schema, key, "['<Super><Alt>F11']"));
        let changed = read_gnome_setting(schema, key);
        assert!(write_gnome_setting(schema, key, &original));

        assert_eq!(changed.as_deref(), Some("['<Super><Alt>F11']"));
        assert_eq!(read_gnome_setting(schema, key).unwrap(), original);
    }

    #[test]
    fn the_temporary_shortcut_wait_can_be_overridden() {
        let millis = std::time::Duration::from_millis;
        assert_eq!(temporary_shortcut_pickup_delay(None), millis(100));
        assert_eq!(temporary_shortcut_pickup_delay(Some("250")), millis(250));
        assert_eq!(temporary_shortcut_pickup_delay(Some("soon")), millis(100));
    }

    #[test]
    fn an_unassigned_gnome_shortcut_has_no_keys() {
        assert_eq!(parse_gnome_shortcut("['']"), None);
        assert_eq!(parse_gnome_shortcut("@as []"), None);
        assert_eq!(parse_gnome_shortcut("[]"), None);
        assert_eq!(parse_gnome_shortcut("['disabled']"), None);
    }

    #[test]
    fn gnome_shortcuts_become_keys_to_press() {
        assert_eq!(parse_gnome_shortcut("['<Super>l']").unwrap(), "Super_L+l");
        assert_eq!(
            parse_gnome_shortcut("['<Control><Alt>Delete']").unwrap(),
            "Control_L+Alt_L+Delete"
        );
        assert_eq!(parse_gnome_shortcut("['<Primary>q']").unwrap(), "Control_L+q");
        assert_eq!(parse_gnome_shortcut("['XF86WWW']").unwrap(), "XF86WWW");
        assert_eq!(
            parse_gnome_shortcut("['XF86AudioRaiseVolume', '<Ctrl>XF86AudioRaiseVolume']").unwrap(),
            "XF86AudioRaiseVolume"
        );
    }

    #[test]
    fn the_first_assigned_shortcut_is_used() {
        assert_eq!(parse_gnome_shortcut("['', 'F4']").unwrap(), "F4");
    }

    #[test]
    fn an_unknown_modifier_is_not_guessed_at() {
        assert_eq!(parse_gnome_shortcut("['<Hyper>x']"), None);
    }

    #[test]
    fn terminals_try_each_desktops_own_first() {
        let gnome = WaylandContext {
            is_gnome: true,
            ..Default::default()
        }
        .terminal_candidates();
        let position = |list: &[&str], text: &str| list.iter().position(|c| *c == text).unwrap();
        assert!(position(&gnome, "xdg-terminal-exec") < position(&gnome, "ptyxis --new-window"));
        assert!(position(&gnome, "ptyxis --new-window") < position(&gnome, "konsole"));

        let kde = WaylandContext {
            is_kde: true,
            ..Default::default()
        }
        .terminal_candidates();
        assert!(position(&kde, "konsole") < position(&kde, "ptyxis --new-window"));
    }

    #[test]
    fn the_first_installed_command_keeps_its_arguments() {
        let found = first_installed(&["missing", "ptyxis --new-window", "kgx"], |program| {
            program != "missing"
        });
        assert_eq!(found.unwrap(), ["ptyxis", "--new-window"]);
        assert_eq!(first_installed(&["missing"], |_| false), None);
    }

    #[test]
    fn programs_are_found_in_path() {
        assert!(is_installed("sh"));
        assert!(!is_installed("gestos-no-such-program"));
    }

    #[test]
    fn control_center_uses_the_desktops_own_settings_app() {
        let gnome = WaylandContext {
            is_gnome: true,
            ..Default::default()
        };
        assert_eq!(gnome.control_center_candidates(), ["gnome-control-center"]);
        let kde = WaylandContext {
            is_kde: true,
            ..Default::default()
        };
        assert_eq!(kde.control_center_candidates(), ["systemsettings"]);
        let other = WaylandContext {
            is_other_x11: true,
            ..Default::default()
        };
        assert_eq!(other.control_center_candidates()[..2], ["cinnamon-settings", "mate-control-center"]);
    }

    #[test]
    fn other_x11_desktops_try_their_own_terminals_first() {
        let other = WaylandContext {
            is_other_x11: true,
            ..Default::default()
        }
        .terminal_candidates();
        let position = |text: &str| other.iter().position(|c| *c == text).unwrap();
        assert!(position("x-terminal-emulator") < position("ptyxis --new-window"));
        assert!(position("mate-terminal") < position("xterm"));
    }

    #[test]
    fn shell_syntax_in_an_argument_stays_plain_text() {
        let ctx = WaylandContext::default();
        let marker = std::env::temp_dir().join(format!("gestos-noshell-{}", std::process::id()));
        let trap = format!("$(touch {})", marker.display());
        let output = ctx.run_user_cmd_output("echo", &[&trap]).unwrap();
        assert_eq!(output.trim(), trap);
        assert!(!marker.exists());
    }
}
