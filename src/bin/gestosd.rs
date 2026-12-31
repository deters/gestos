use gestos::chooser::{encode_entries, parse_choice, ChooserEntry};
use gestos::command_variables::CommandContext;
use gestos::config::{ActionType, Configuration, Gesture};
#[cfg(target_os = "linux")]
use gestos::input_client::InputClient;
use gestos::modifiers::Modifiers;
use gestos::protractor::Template;
use gestos::ipc::DaemonIpc;
use gestos::wayland::WaylandContext;
use std::fs;
use std::io::{Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use zbus::interface;

/// Counts the reloads asked for, so that each mouse's listener reloads once for each.
static RELOADS: AtomicU64 = AtomicU64::new(0);
/// The mice listened to and the button they draw with, as they are now.
static CURRENT_DEVICES: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
static CURRENT_BUTTON: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);
/// The button picked in the app, before it's turned to the one a left hand uses.
static PICKED_BUTTON: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);
/// Whether the mice were found, rather than given on the command line, and so change.
static DEVICES_FOUND: AtomicBool = AtomicBool::new(false);
/// Where the mice to listen to, and the button they draw with, are sent once they change.
static NEW_MICE: OnceLock<std::sync::Mutex<std::sync::mpsc::Sender<ListenerEvent>>> = OnceLock::new();

static CONFIG_PATH: OnceLock<PathBuf> = OnceLock::new();
/// The app in use, where the desktop says when it changes, and the apps where gestures are
/// paused: in those, the input service is asked to stand aside, so the app gets the button that
/// draws.
static FOCUSED_APP: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
static GESTURES_PAUSED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
static STAND_ASIDE: AtomicBool = AtomicBool::new(false);
/// Experimental: what the wheel adjusts, as the gesture that turned it into a slider said.
static WHEEL_SLIDER_TARGET: std::sync::Mutex<gestos::slider::SliderTarget> =
    std::sync::Mutex::new(gestos::slider::SliderTarget::Volume);
/// How far the mouse moves, in its own units, for each step of a level it adjusts.
const KEY_SLIDER_STEP: f64 = 40.0;
// Written to by the D-Bus thread to wake each mouse's listener, which may be waiting for input.
static WAKERS: std::sync::Mutex<Vec<UnixStream>> = std::sync::Mutex::new(Vec::new());

// Exit status for errors that restarting can't fix, such as a device without the trigger button.
const EXIT_PERMANENT_ERROR: i32 = 2;

const DBUS_PATH: &str = "/io/github/deters/Gestos/Daemon";
const DBUS_INTERFACE: &str = "io.github.deters.Gestos.Daemon";
const LEGACY_DBUS_NAME: &str = "org.mygestures.Daemon";
const LEGACY_DBUS_PATH: &str = "/org/mygestures/Daemon";
#[cfg(target_os = "linux")]
const MODIFIER_RELEASE_TIMEOUT: Duration = Duration::from_millis(1500);
#[cfg(target_os = "linux")]
const MODIFIER_RELEASE_POLL: Duration = Duration::from_millis(20);
// How often to try the input service again after losing it, such as when switching users.
#[cfg(target_os = "linux")]
const INPUT_RECONNECT_INTERVAL: Duration = Duration::from_secs(2);
/// How long the input service may be missing at the start before that's an error. Updating
/// Gestos restarts it, and the daemon, which restarts itself once it's replaced, may come back
/// first. At login it may also start after the daemon.
const INPUT_SERVICE_GRACE: Duration = Duration::from_secs(60);

const CHOOSER_EXIT_CANCELLED: i32 = 1;
const CHOOSER_FOCUS_RETURN_DELAY_MILLIS: u64 = 400;
const LEGACY_STOP_TIMEOUT: Duration = Duration::from_secs(2);

const DBUS_NAME_ATTEMPTS: u32 = 15;
const DBUS_NAME_RETRY_INTERVAL: Duration = Duration::from_millis(200);


/// The devices the user turned on or off in Settings, as last read.
static DEVICE_CHOICES: std::sync::Mutex<gestos::mice::Choices> = std::sync::Mutex::new(gestos::mice::Choices::new());

fn valid_config() -> Option<Configuration> {
    Configuration::load_trusted(CONFIG_PATH.get()?).ok()
}

struct DaemonDbus;

#[interface(name = "io.github.deters.Gestos.Daemon")]
impl DaemonDbus {
    fn reload(&self) -> Result<(), zbus::fdo::Error> {
        let Some(config) = valid_config() else {
            return Err(zbus::fdo::Error::Failed(
                "Invalid configuration file format".to_string(),
            ));
        };
        RELOADS.fetch_add(1, Ordering::Relaxed);
        wake_listeners();
        let mut choices = DEVICE_CHOICES.lock().unwrap_or_else(|e| e.into_inner());
        let changed = *choices != config.devices;
        *choices = config.devices;
        drop(choices);
        if changed && DEVICES_FOUND.load(Ordering::Relaxed) {
            check_mice("Devices were turned on or off");
        }
        Ok(())
    }

    #[zbus(property)]
    fn version(&self) -> String {
        // As the app shows it, a beta's number included, so that the two can be told apart.
        env!("GESTOS_SHOWN_VERSION").to_string()
    }

    fn stop(&self) {
        gestos::process_log::exit("gestosd", 0, "asked to stop, by the app or \"gestos stop\"");
    }

    #[zbus(signal)]
    async fn gesture_started(&self, ctxt: &zbus::object_server::SignalContext<'_>, x: f64, y: f64) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn gesture_updated(&self, ctxt: &zbus::object_server::SignalContext<'_>, x: f64, y: f64) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn gesture_ended(&self, ctxt: &zbus::object_server::SignalContext<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn action_failed(&self, ctxt: &zbus::object_server::SignalContext<'_>, reason: String) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn action_executed(&self, ctxt: &zbus::object_server::SignalContext<'_>, gesture_name: String, action_desc: String, icon_name: String) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn command_output(&self, ctxt: &zbus::object_server::SignalContext<'_>, text: String, seconds: u32) -> zbus::Result<()>;
}

/// Listens to these mice with this button from now on, in place of the listeners there are. Before
/// the listeners start, it starts over instead.
fn listen_with(why: &str, devices: Vec<String>, button: i32) {
    let Some(new_mice) = NEW_MICE.get() else { restart(why) };
    println!("gestosd: {why}. Restarting the listeners...");
    *CURRENT_DEVICES.lock().unwrap() = devices.clone();
    CURRENT_BUTTON.store(button, Ordering::Relaxed);
    let _ = new_mice.lock().unwrap_or_else(|e| e.into_inner()).send(ListenerEvent::Mice(devices, button));
}

/// Wakes each mouse's listener, which may be waiting for input, to see what changed.
fn wake_listeners() {
    for mut wake in WAKERS.lock().unwrap_or_else(|e| e.into_inner()).iter() {
        let _ = wake.write(&[1]);
    }
}

fn current_trigger_code() -> u16 {
    gestos::uinput::trigger_button_code(CURRENT_BUTTON.load(Ordering::Relaxed)).unwrap_or_default()
}

/// The input devices as they were last looked at, so that what changes can be logged.
static LAST_SURVEY: std::sync::Mutex<Vec<gestos::mice::InputNode>> = std::sync::Mutex::new(Vec::new());

/// The devices to draw gestures with now. Logs each input device that came, went, or is now used
/// or left out for another reason, and why, so the log shows why a mouse is listened to or not.
/// The first time, every device is logged.
fn usable_pointer_devices(trigger_code: u16) -> Vec<String> {
    let choices = DEVICE_CHOICES.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let survey = gestos::mice::survey_now(trigger_code, &choices);
    let mut last = LAST_SURVEY.lock().unwrap_or_else(|e| e.into_inner());
    if last.is_empty() {
        for node in &survey {
            println!("gestosd: Device found: {node}");
        }
    } else {
        for line in gestos::mice::changes(&last, &survey) {
            println!("gestosd: {line}");
        }
    }
    let used = survey
        .iter()
        .filter(|node| node.verdict == gestos::mice::Verdict::Used)
        .map(|node| node.path())
        .collect();
    *last = survey;
    used
}

/// Listens to other mice, if the devices to draw gestures with aren't the ones in use.
fn check_mice(why: &str) {
    let found = usable_pointer_devices(current_trigger_code());
    if found != *CURRENT_DEVICES.lock().unwrap() {
        listen_with(why, found, CURRENT_BUTTON.load(Ordering::Relaxed));
    }
}

/// Listens to other mice once the devices to draw gestures with aren't the ones in use: a mouse
/// was plugged in or taken out, came back as another device, or a touchpad is the only one left.
/// Only once udev has set a new one up, so that it can be opened. Watched in a thread of its own.
fn restart_when_mice_change() {
    // A mouse that X11 disables or floats is let go of, and one it enables or attaches again is
    // listened to.
    #[cfg(target_os = "linux")]
    gestos::x11_inputs::watch_x11_inputs(|| check_mice("X11 enabled or disabled a mouse"));
    std::thread::spawn(move || {
        use gio::prelude::*;
        let context = gio::glib::MainContext::new();
        let _ = context.with_thread_default(|| {
            let devices = gio::File::for_path("/dev/input");
            let Ok(monitor) = devices.monitor_directory(gio::FileMonitorFlags::NONE, gio::Cancellable::NONE) else {
                return;
            };
            // One may have come or gone while it was starting.
            check_mice("The mice changed");
            monitor.connect_changed(move |_, _, _, event| {
                use gio::FileMonitorEvent::*;
                if matches!(event, Created | Deleted | AttributeChanged) {
                    check_mice("The mice changed");
                }
            });
            gio::glib::MainLoop::new(Some(&context), false).run();
            drop(monitor);
        });
    });
}

/// Everything that touches input devices happens in the gestos-input service. Its socket is
/// there whenever it's set up: systemd starts the service for each connection, OpenRC at boot.
fn input_socket_exists() -> bool {
    Path::new(gestos::input_protocol::SOCKET_PATH).exists()
}

/// Whether the input service is there, saying how to start it when it isn't.
fn input_service_is_set_up() -> bool {
    if input_socket_exists() {
        return true;
    }
    eprintln!("\n=========================================================================");
    eprintln!("ERROR: Missing permissions: the Gestos input service isn't running.");
    eprintln!(" - {} does not exist.", gestos::input_protocol::SOCKET_PATH);
    eprintln!("\nTo start it:\n");
    eprintln!("   {}\n", gestos::input_protocol::start_service_command());
    eprintln!("If that fails, reinstall Gestos. The uinput kernel module must also be loaded:\n");
    eprintln!("   {} modprobe uinput", gestos::input_protocol::as_root());
    eprintln!("=========================================================================\n");
    false
}

#[cfg(target_os = "linux")]
enum DaemonSignal {
    GestureStarted(f64, f64),
    GestureUpdated(f64, f64),
    GestureEnded,
    /// Dragging with the middle button held, which moves the window under the pointer, and
    /// scrolling, which resizes it, by the notches turned.
    MiddleDragStarted,
    MiddleDragMoved,
    MiddleScrolled(i32),
    MiddleDragEnded,
    ActionExecuted(String, String, String),
    /// What a command printed, to show as it printed it, for some seconds.
    CommandOutput(String, u32),
    /// The action that just ran couldn't, and why, in a few words.
    ActionFailed(String),
    /// The gesture drawn is none of the user's.
    GestureUnrecognized,
}

/// Whether gesture paths are drawn, where Gestos draws them itself, as the configuration says.
#[cfg(target_os = "linux")]
static SHOW_PATH: AtomicBool = AtomicBool::new(true);

/// Emits D-Bus signals on their own thread, because a stalled bus must never hold up pointer
/// forwarding. If the queue fills up, the event loop drops signals instead of waiting. On X11,
/// gestures' paths are drawn from here too, on a thread of their own.
#[cfg(target_os = "linux")]
fn spawn_signal_thread() -> std::sync::mpsc::SyncSender<DaemonSignal> {
    use gestos::trail::TrailEvent;
    let (sender, receiver) = std::sync::mpsc::sync_channel::<DaemonSignal>(1024);
    std::thread::spawn(move || {
        let trail = gestos::trail::spawn(|| SHOW_PATH.load(Ordering::Relaxed));
        let panel = gestos::panel::spawn();
        let conn = zbus::blocking::Connection::session().ok();
        let path = "/io/github/deters/Gestos/Daemon";
        let iface = "io.github.deters.Gestos.Daemon";
        let dest = None::<zbus::names::BusName>;
        // KDE shows what ran, or that it failed, in its own on-screen display. On GNOME the
        // extension shows it, from the signals, and on other X11 desktops Gestos's own panel.
        let on_kde = gestos::config::get_environment_suffix() == Some("kde");
        for signal in receiver {
            if let Some(trail) = &trail {
                match signal {
                    DaemonSignal::GestureStarted(..) => drop(trail.send(TrailEvent::Started)),
                    DaemonSignal::GestureEnded => drop(trail.send(TrailEvent::Ended)),
                    _ => {}
                }
            }
            if let Some(panel) = &panel {
                let message = |text: &str, failed| gestos::panel::Message { text: text.to_string(), failed, printed: None };
                let _ = match &signal {
                    DaemonSignal::ActionExecuted(name, _, _) => panel.send(message(name, false)),
                    DaemonSignal::CommandOutput(text, seconds) => panel.send(gestos::panel::Message {
                        text: text.clone(),
                        failed: false,
                        printed: Some(std::time::Duration::from_secs(u64::from(*seconds))),
                    }),
                    DaemonSignal::ActionFailed(reason) => panel.send(message(reason, true)),
                    DaemonSignal::GestureUnrecognized => panel.send(message(UNRECOGNIZED_MESSAGE, false)),
                    _ => Ok(()),
                };
            }
            let Some(conn) = &conn else { continue };
            if on_kde {
                match &signal {
                    DaemonSignal::ActionExecuted(name, _, icon) => show_kde_osd(conn, icon, name),
                    // Its on-screen display has one look for all it shows.
                    DaemonSignal::CommandOutput(text, _) => show_kde_osd(conn, "utilities-terminal-symbolic", text),
                    DaemonSignal::ActionFailed(reason) => show_kde_osd(conn, "dialog-warning", reason),
                    DaemonSignal::GestureUnrecognized => {
                        show_kde_osd(conn, "dialog-question", UNRECOGNIZED_MESSAGE)
                    }
                    _ => {}
                }
            }
            let _ = match signal {
                DaemonSignal::GestureStarted(x, y) => {
                    conn.emit_signal(dest.clone(), path, iface, "GestureStarted", &(x, y))
                }
                DaemonSignal::GestureUpdated(x, y) => {
                    conn.emit_signal(dest.clone(), path, iface, "GestureUpdated", &(x, y))
                }
                DaemonSignal::GestureEnded => {
                    conn.emit_signal(dest.clone(), path, iface, "GestureEnded", &())
                }
                DaemonSignal::MiddleDragStarted => {
                    conn.emit_signal(dest.clone(), path, iface, "MiddleDragStarted", &())
                }
                DaemonSignal::MiddleDragMoved => {
                    conn.emit_signal(dest.clone(), path, iface, "MiddleDragMoved", &())
                }
                DaemonSignal::MiddleScrolled(notches) => {
                    conn.emit_signal(dest.clone(), path, iface, "MiddleScrolled", &(notches,))
                }
                DaemonSignal::MiddleDragEnded => {
                    conn.emit_signal(dest.clone(), path, iface, "MiddleDragEnded", &())
                }
                DaemonSignal::ActionExecuted(name, desc, icon) => {
                    conn.emit_signal(dest.clone(), path, iface, "ActionExecuted", &(name, desc, icon))
                }
                DaemonSignal::CommandOutput(text, seconds) => {
                    conn.emit_signal(dest.clone(), path, iface, "CommandOutput", &(text, seconds))
                }
                DaemonSignal::ActionFailed(reason) => {
                    conn.emit_signal(dest.clone(), path, iface, "ActionFailed", &(reason,))
                }
                DaemonSignal::GestureUnrecognized => {
                    conn.emit_signal(dest.clone(), path, iface, "GestureUnrecognized", &())
                }
            };
        }
    });
    sender
}

/// What's shown when a gesture drawn is none of the user's.
#[cfg(target_os = "linux")]
const UNRECOGNIZED_MESSAGE: &str = "Gesture not recognized";

/// Shows text with an icon in KDE's on-screen display, as its volume and brightness keys do.
#[cfg(target_os = "linux")]
fn show_kde_osd(conn: &zbus::blocking::Connection, icon: &str, text: &str) {
    let shown = conn.call_method(
        Some("org.kde.plasmashell"),
        "/org/kde/osdService",
        Some("org.kde.osdService"),
        "showText",
        &(icon, text),
    );
    if let Err(e) = shown {
        log::warn!("KDE's on-screen display didn't show it: {e}");
    }
}

/// A shortcut sent while a modifier is still held would combine with it and mean something else.
#[cfg(target_os = "linux")]
fn wait_for_modifier_release(input: &InputClient) {
    let deadline = Instant::now() + MODIFIER_RELEASE_TIMEOUT;
    while !input.held().is_empty() && Instant::now() < deadline {
        std::thread::sleep(MODIFIER_RELEASE_POLL);
    }
}

/// Turns controlling windows with the middle button on or off, in the configuration, and has the
/// daemon read it again, so that every mouse's process does as it says.
#[cfg(target_os = "linux")]
fn toggle_middle_button_windows() {
    let Some(path) = CONFIG_PATH.get() else { return };
    let mut config = match Configuration::load_trusted(path) {
        Ok(config) => config,
        Err(problem) => {
            gestos::wayland::action_failed(format!("Couldn't read the configuration: {problem}"));
            return;
        }
    };
    if config.button.unwrap_or(DEFAULT_BUTTON) != DEFAULT_BUTTON {
        let why = "It only works while gestures are drawn with the right button";
        gestos::wayland::action_failed(why.to_string());
        return;
    }
    config.middle_button_windows = !config.middle_button_windows;
    if let Err(e) = config.save_to_file() {
        gestos::wayland::action_failed(format!("Couldn't save the configuration: {e}"));
        return;
    }
    // Said first, as reloading may restart this process, when there are several mice.
    let text = if config.middle_button_windows {
        "Middle button controls windows"
    } else {
        "Middle button doesn't control windows"
    };
    gestos::wayland::action_result(text.to_string(), "input-mouse-symbolic");
    let reloaded = gestos::bus::session().and_then(|conn| {
        let name = gestos::config::get_dbus_name();
        conn.call_method(Some(name), DBUS_PATH, Some(DBUS_INTERFACE), "Reload", &()).map(|_| ())
    });
    if let Err(e) = reloaded {
        gestos::wayland::action_failed(format!("Couldn't apply it: {e}"));
    }
}

/// Turns GNOME's pasting of the selected text with a middle click on or off, the setting that
/// Allow Middle Click Paste in Gestos's Settings changes.
#[cfg(target_os = "linux")]
fn toggle_middle_click_paste() {
    use gio::prelude::SettingsExt;
    const SCHEMA: &str = "org.gnome.desktop.interface";
    const KEY: &str = "gtk-enable-primary-paste";
    let installed = gio::SettingsSchemaSource::default()
        .and_then(|source| source.lookup(SCHEMA, true))
        .is_some_and(|schema| schema.has_key(KEY));
    if !installed {
        gestos::wayland::action_failed("This desktop has no middle click paste setting".to_string());
        return;
    }
    let settings = gio::Settings::new(SCHEMA);
    let paste = !settings.boolean(KEY);
    if let Err(e) = settings.set_boolean(KEY, paste) {
        gestos::wayland::action_failed(format!("Couldn't change it: {e}"));
        return;
    }
    gio::Settings::sync();
    let text = if paste { "Middle click pastes" } else { "Middle click doesn't paste" };
    gestos::wayland::action_result(text.to_string(), "edit-paste-symbolic");
}

/// Runs a gesture's actions in order on their own thread, because they can sleep or wait on a
/// child process (`swaylock` runs until the screen is unlocked).
#[cfg(target_os = "linux")]
fn spawn_gesture_actions(
    actions: Vec<ActionType>,
    mut context: CommandContext,
    wayland_ctx: WaylandContext,
    input: InputClient,
    wait_for_release: bool,
) {
    std::thread::spawn(move || {
        let actions: Vec<ActionType> = actions.into_iter().filter_map(template_steps).collect();
        // The app is only looked up for a gesture when some are only for some apps.
        if context.app.is_none() && actions.iter().any(runs_a_command) {
            context.app = ask_focused_app(&wayland_ctx).flatten();
        }
        if wait_for_release {
            wait_for_modifier_release(&input);
        }
        for action in &actions {
            run_action(action, &context, &wayland_ctx, &input, 0);
        }
    });
}

/// How deep steps can do actions that have steps of their own, which could do the first one again.
#[cfg(target_os = "linux")]
const MAX_NESTED_STEPS: u32 = 5;

/// Runs one action. `depth` is how many actions' steps it's inside.
#[cfg(target_os = "linux")]
fn run_action(action: &ActionType, context: &CommandContext, wayland_ctx: &WaylandContext, input: &InputClient, depth: u32) {
    if let ActionType::Click(btn) = action {
        input.click(btn.unwrap_or(1));
    } else if let ActionType::ToggleMiddleButtonWindows = action {
        toggle_middle_button_windows();
    } else if let ActionType::ToggleMiddleClickPaste = action {
        toggle_middle_click_paste();
    } else if let ActionType::WheelSlider(target) = action {
        *WHEEL_SLIDER_TARGET.lock().unwrap_or_else(|e| e.into_inner()) = *target;
        println!("gestosd: The wheel adjusts the {} until it rests or a button is clicked.", target.key());
        input.send(&gestos::input_protocol::Request::SetWheelSlider(true));
    } else if let ActionType::Keyboard(steps) = action {
        if depth >= MAX_NESTED_STEPS {
            gestos::wayland::action_failed("The steps of this action do the action itself".to_string());
            return;
        }
        // An app the steps opened is the one in use after that, whose keys can be others.
        let opened = std::cell::RefCell::new(None);
        let known = |keys: Option<String>, what: &str| {
            if keys.is_none() {
                gestos::wayland::action_failed(format!("Couldn't tell how to {what} in this window"));
            }
            keys
        };
        let app = || opened.borrow().clone().or_else(|| context.app.clone());
        input.run_steps(
            steps,
            &gestos::input_client::StepRunner {
                open_app: &|app| {
                    let has_focus = gestos::wayland::open_app_for_steps(app, wayland_ctx.is_gnome);
                    *opened.borrow_mut() = has_focus.then(|| app.to_string());
                    has_focus
                },
                run: &|command, after_copy| wayland_ctx.run_shell_cmd(command, context, after_copy),
                show: &gestos::wayland::command_output,
                fill: &|text, after_copy, result| wayland_ctx.typed_text(text, context, after_copy, result),
                clear_copied: &|| wayland_ctx.clear_copied(),
                copy_keys: &|| known(gestos::app_shortcuts::copy_keys(app().as_deref()), "copy"),
                paste_keys: &|| known(gestos::app_shortcuts::paste_keys(app().as_deref()), "paste"),
                wait_for_copy: &|after_copy| wayland_ctx.wait_for_copy(after_copy),
                do_action: &|written| match ActionType::from_string(written) {
                    // It says so itself if it can't be done.
                    Some(action) => template_steps(action)
                        .map(|action| run_action(&action, context, wayland_ctx, input, depth + 1))
                        .is_some(),
                    None => {
                        gestos::wayland::action_failed(format!("There's no action \"{written}\""));
                        false
                    }
                },
            },
        );
    } else {
        wayland_ctx.execute_action(action, context, &|keys_str| input.keypress_string(keys_str));
    }
}

/// An action template's steps as they are installed now, so that an updated template is followed.
/// One that's gone, or can't be read, does nothing and says so. Other actions are as they are.
fn template_steps(action: ActionType) -> Option<ActionType> {
    let ActionType::Template(id) = action else { return Some(action) };
    match gestos::action_templates::find(&id) {
        Some(template) => match template.missing_package() {
            // Rather than a failure the program's absence would cause later, which may not say so.
            Some(package) => {
                gestos::wayland::action_failed(format!("\"{}\" needs {package}, which isn't installed", template.name));
                None
            }
            None => Some(ActionType::Keyboard(template.steps)),
        },
        None => {
            gestos::wayland::action_failed(format!("The action template \"{id}\" isn't installed or can't be read"));
            None
        }
    }
}

/// Whether an action runs a command, which is told the app in use.
fn runs_a_command(action: &ActionType) -> bool {
    match action {
        ActionType::Execute(_) => true,
        // A copy needs it too, for the keys that copy in it, and text that types it.
        ActionType::Keyboard(steps) => steps.iter().any(|step| match step {
            gestos::key_steps::KeyStep::Run(_)
            | gestos::key_steps::KeyStep::Copy(_)
            | gestos::key_steps::KeyStep::Paste
            | gestos::key_steps::KeyStep::Action(_) => true,
            gestos::key_steps::KeyStep::Type(text) => text.variables,
            _ => false,
        }),
        _ => false,
    }
}

#[cfg(target_os = "linux")]
/// Each gesture's template, in the configuration's order, prepared once for every drawing that's
/// compared with it until the configuration is read again.
fn prepare_templates(config: &Configuration) -> Vec<Option<Template>> {
    config
        .gestures
        .iter()
        .map(|g| Template::new(g.name.clone(), &g.points))
        .collect()
}

/// The templates of the gestures that `keep` keeps.
fn templates_where<'a>(
    config: &'a Configuration,
    templates: &'a [Option<Template>],
    keep: impl Fn(&Gesture) -> bool + 'a,
) -> impl Iterator<Item = &'a Template> + 'a {
    config
        .gestures
        .iter()
        .zip(templates)
        .filter(move |(g, _)| !g.is_deleted && keep(g))
        .filter_map(|(_, template)| template.as_ref())
}

#[cfg(target_os = "linux")]
fn gesture_templates<'a>(
    config: &'a Configuration,
    templates: &'a [Option<Template>],
    modifiers: Modifiers,
    app: Option<&'a str>,
) -> impl Iterator<Item = &'a Template> + 'a {
    templates_where(config, templates, move |g| g.modifiers == modifiers && g.works_in(app))
}

/// A gesture made for the app in use is an exception to the ones that work everywhere, so when a
/// drawing matches both, only the app's own count.
fn prefer_app_gestures(candidates: Vec<Gesture>) -> Vec<Gesture> {
    if candidates.iter().any(|g| !g.apps.is_empty()) {
        candidates.into_iter().filter(|g| !g.apps.is_empty()).collect()
    } else {
        candidates
    }
}

/// The app of the focused window, which gestures limited to some apps need. It's only asked for
/// when there are some. On GNOME its extension says, and elsewhere the desktop, where it can. The
/// second part says that it couldn't be asked.
#[cfg(target_os = "linux")]
fn focused_app(config: &Configuration, wayland_ctx: &WaylandContext) -> (Option<String>, bool) {
    let limited = config.gestures.iter().any(|g| !g.is_deleted && !g.apps.is_empty())
        || !config.gestures_paused.is_empty();
    if !limited {
        return (None, false);
    }
    let asked = ask_focused_app(wayland_ctx);
    if asked.is_none() {
        println!(
            "Gestures limited to some apps can't run, as the app in use isn't known. That \
             takes GNOME with the \u{201c}Gestos\u{201d} extension turned on, KDE, Sway, \
             Hyprland or X11."
        );
    }
    let unknown = asked.is_none();
    (asked.flatten(), unknown)
}

/// How long the desktop gets to answer a question asked as a gesture ends, such as which app is in
/// use. Normally it takes milliseconds. One that's stuck must not keep a mouse from drawing.
const DESKTOP_ANSWER_TIMEOUT: Duration = Duration::from_secs(2);

/// The app in use, by its desktop file ID: None if the desktop can't say, or doesn't in time,
/// Some(None) if no app is.
fn ask_focused_app(wayland_ctx: &WaylandContext) -> Option<Option<String>> {
    let wayland_ctx = wayland_ctx.clone();
    gestos::bus::within(DESKTOP_ANSWER_TIMEOUT, move || ask_focused_app_now(&wayland_ctx)).unwrap_or_else(|| {
        println!("The desktop didn't say in time which app is in use.");
        None
    })
}

fn ask_focused_app_now(wayland_ctx: &WaylandContext) -> Option<Option<String>> {
    if wayland_ctx.is_gnome {
        // A window no installed app has is named by its class, which may be a program's.
        gestos::wayland::focused_app_in_gnome_extension().ok().map(|app| app.map(gestos::active_app::gnome_app))
    } else if wayland_ctx.is_kde {
        gestos::active_app::kde_active_app()
    } else if wayland_ctx.is_sway || wayland_ctx.is_hypr {
        wayland_ctx.compositor_active_app()
    } else if gestos::active_app::is_x11_session() {
        gestos::active_app::x11_active_app()
    } else {
        None
    }
}

/// Whether the drawing would match a gesture limited to some apps, if the app in use were known.
fn matches_app_gesture(
    points: &[gestos::protractor::Point2D],
    config: &Configuration,
    templates: &[Option<Template>],
    modifiers: Modifiers,
) -> bool {
    let templates = templates_where(config, templates, |g| g.modifiers == modifiers);
    gestos::protractor::match_candidates(points, templates)
        .iter()
        .any(|name| config.gestures.iter().any(|g| &g.name == name && !g.apps.is_empty()))
}

#[cfg(target_os = "linux")]
const LOGIND_NAME: &str = "org.freedesktop.login1";
#[cfg(target_os = "linux")]
const LOGIND_SESSION_PATH: &str = "/org/freedesktop/login1/session/auto";
#[cfg(target_os = "linux")]
const LOGIND_SESSION_INTERFACE: &str = "org.freedesktop.login1.Session";
#[cfg(target_os = "linux")]
const LOCK_CHECK_TIMEOUT: Duration = Duration::from_millis(300);

#[cfg(target_os = "linux")]
fn session_is_locked(conn: &zbus::blocking::Connection, service: &str) -> zbus::Result<bool> {
    let reply = conn.call_method(
        Some(service),
        LOGIND_SESSION_PATH,
        Some("org.freedesktop.DBus.Properties"),
        "Get",
        &(LOGIND_SESSION_INTERFACE, "LockedHint"),
    )?;
    let value: zbus::zvariant::OwnedValue = reply.body().deserialize()?;
    Ok(bool::try_from(value)?)
}

/// Whether the desktop has reported its screen as locked. Not every lock screen does, as with
/// some on Sway, and if there's no telling, gestures keep working rather than stop for good.
/// Whether the input service should stand aside, as the app in use is one where gestures are
/// paused. A change wakes the session, which asks it.
fn update_standing_aside() {
    let app = FOCUSED_APP.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let paused = app.is_some_and(|app| GESTURES_PAUSED.lock().unwrap_or_else(|e| e.into_inner()).contains(&app));
    if STAND_ASIDE.swap(paused, Ordering::Relaxed) != paused {
        wake_listeners();
    }
}

/// Connects to the system bus ahead of the first gesture, so that its check of the lock screen
/// doesn't wait for the connection.
#[cfg(target_os = "linux")]
fn connect_for_lock_checks() {
    std::thread::spawn(|| {
        let _ = gestos::bus::system();
    });
}

/// Bounded by a timeout, so a hung bus can't hold up the daemon. A desktop that can't say is
/// taken as unlocked, but no answer in time is taken as locked: the screen may be locked, and
/// running the gesture then would let someone at it run commands.
#[cfg(target_os = "linux")]
fn screen_is_locked() -> bool {
    ask_if_screen_is_locked()()
}

/// Asks whether the screen is locked, and gives what waits for the answer, so that other questions
/// can be asked meanwhile. No answer in time counts as locked, as in `screen_is_locked`.
#[cfg(target_os = "linux")]
fn ask_if_screen_is_locked() -> impl FnOnce() -> bool {
    let (done, finished) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let locked = gestos::bus::system()
            .is_ok_and(|conn| session_is_locked(&conn, LOGIND_NAME).unwrap_or(false));
        let _ = done.send(locked);
    });
    move || {
        finished.recv_timeout(LOCK_CHECK_TIMEOUT).unwrap_or_else(|_| {
            println!("Couldn't tell in time whether the screen is locked.");
            true
        })
    }
}

#[cfg(target_os = "linux")]
#[allow(clippy::too_many_arguments)]
fn dispatch_gesture(
    points: &[gestos::protractor::Point2D],
    config: &Configuration,
    templates: &[Option<Template>],
    modifiers: Modifiers,
    input: &InputClient,
    signals: &std::sync::mpsc::SyncSender<DaemonSignal>,
    wayland_ctx: &WaylandContext,
) {
    // A gesture can run commands and press keys, which nobody at a locked screen should be able
    // to do with this user's rights. The app in use is looked up while the answer comes, and
    // nothing is done with it before.
    let locked = ask_if_screen_is_locked();

    // With "Target App" set to "App Under Pointer", the gesture is for the app of the window under
    // the pointer where it started, as the GNOME extension saw it.
    let under_pointer = config.act_on_window_under_pointer && wayland_ctx.is_gnome;
    let asked_under_pointer = under_pointer
        .then(|| gestos::bus::within(DESKTOP_ANSWER_TIMEOUT, gestos::wayland::gesture_app_in_gnome_extension));
    let (app, app_unknown) = match asked_under_pointer {
        Some(Some(Ok(app))) => (app.map(gestos::active_app::gnome_app), false),
        _ => focused_app(config, wayland_ctx),
    };
    if locked() {
        println!("Ignoring a gesture because the screen is locked.");
        return;
    }
    if let Some(app) = &app {
        println!("App in use: {app}");
        // Where the desktop says when the app in use changes, the button doesn't draw there at all.
        if config.gestures_paused.contains(app) {
            println!("Not running the gesture, as gestures are paused in {app}.");
            return;
        }
    }
    // A gesture for an app that can't be told is one of the user's, and that's what's said.
    let needs_extension =
        app_unknown && wayland_ctx.is_gnome && matches_app_gesture(points, config, templates, modifiers);
    if needs_extension {
        gestos::wayland::tell_gesture_needs_extension();
    }
    let templates = gesture_templates(config, templates, modifiers, app.as_deref());
    let candidates: Vec<Gesture> = gestos::protractor::match_candidates(points, templates)
        .iter()
        .filter_map(|name| config.gestures.iter().find(|g| &g.name == name).cloned())
        .collect();
    let candidates = prefer_app_gestures(candidates);

    match candidates.len() {
        0 => {
            println!("Gesture failed: did not match any known template.");
            if !needs_extension {
                let _ = signals.try_send(DaemonSignal::GestureUnrecognized);
            }
        }
        1 => run_gesture(&candidates[0], app, under_pointer, input, signals, wayland_ctx),
        _ => {
            let signals = signals.clone();
            let wayland_ctx = wayland_ctx.clone();
            let input = input.clone();
            std::thread::spawn(move || {
                let chosen = choose_gesture(candidates, wayland_ctx.is_gnome);
                if let Some((gesture, took_focus)) = chosen {
                    // Actions like closing a window act on the focused one, which only gets
                    // focus back once the chooser's window has gone.
                    if took_focus {
                        let delay = chooser_focus_return_delay();
                        println!("Waiting {} ms for focus to return.", delay.as_millis());
                        std::thread::sleep(delay);
                    }
                    run_gesture(&gesture, app, under_pointer, &input, &signals, &wayland_ctx);
                } else {
                    println!("No gesture was chosen.");
                }
            });
        }
    }
}

/// Experimental: GESTOS_CHOOSER_DELAY_MS overrides the wait, to find what a desktop needs.
fn chooser_focus_return_delay() -> Duration {
    let millis = std::env::var("GESTOS_CHOOSER_DELAY_MS")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(CHOOSER_FOCUS_RETURN_DELAY_MILLIS);
    Duration::from_millis(millis)
}

/// Asks the user which of several similar gestures they meant, and whether a window took focus to
/// ask. Nothing means they cancelled. If the chooser can't run, gestures keep working by taking
/// the closest match.
#[cfg(target_os = "linux")]
fn choose_gesture(mut candidates: Vec<Gesture>, is_gnome: bool) -> Option<(Gesture, bool)> {
    let entries: Vec<ChooserEntry> = candidates
        .iter()
        .map(|gesture| ChooserEntry {
            name: gesture.name.clone(),
            description: gesture.action_description(),
            points: gesture.points.clone(),
        })
        .collect();

    // On GNOME the extension asks with a card the Shell draws, which takes no window's focus.
    // Without it, the app's own chooser asks instead.
    if is_gnome {
        match gestos::wayland::choose_in_gnome_extension(&entries) {
            Ok(choice) => return choice.map(|choice| (candidates.swap_remove(choice), false)),
            Err(error) => println!("Choosing in the app, as the extension can't: {error}"),
        }
    }

    let chooser = Command::new(app_program())
        .arg("--choose-gesture")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn();
    let output = chooser.and_then(|mut child| {
        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(encode_entries(&entries).as_bytes())?;
        }
        child.wait_with_output()
    });

    match output {
        Ok(output) if output.status.code() == Some(CHOOSER_EXIT_CANCELLED) => None,
        Ok(output) if output.status.success() => {
            let choice = parse_choice(&String::from_utf8_lossy(&output.stdout), entries.len())?;
            Some((candidates.swap_remove(choice), true))
        }
        _ => {
            eprintln!("gestosd: The gesture chooser failed. Using the closest match.");
            Some((candidates.swap_remove(0), true))
        }
    }
}

/// The app's own program, beside the daemon's, which shows what the Shell can't.
#[cfg(target_os = "linux")]
fn app_program() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join("gestos")))
        .filter(|path| path.exists())
        .unwrap_or_else(|| "gestos".into())
}

/// How many wheels in a row one gesture can open, each from a slot of the one before. It only
/// keeps a wheel that opens itself from going on without end.
const MOST_WHEELS_IN_A_ROW: usize = 16;

/// Opens an action wheel at the pointer, on its own thread, and runs the action picked in it. A
/// slot that opens another wheel opens it in its place.
#[cfg(target_os = "linux")]
fn open_action_wheel(
    id: String,
    app: Option<String>,
    under_pointer: bool,
    input: InputClient,
    signals: std::sync::mpsc::SyncSender<DaemonSignal>,
    wayland_ctx: WaylandContext,
) {
    std::thread::spawn(move || {
        let mut id = id;
        for _ in 0..MOST_WHEELS_IN_A_ROW {
            let settings = gestos::action_wheels::current();
            let Some(wheel) = settings.find(&id) else {
                println!("There's no action wheel \"{id}\".");
                gestos::wayland::action_failed("This action wheel was removed".to_string());
                return;
            };
            if wheel.slots.iter().all(Option::is_none) {
                println!("The action wheel \"{}\" has no actions.", wheel.name);
                gestos::wayland::action_failed(format!("The wheel \"{}\" has no actions yet", wheel.name));
                return;
            }
            println!("Opening the action wheel \"{}\".", wheel.name);
            let Some((slot, took_focus)) = show_action_wheel(&gestos::action_wheels::ShownWheel::of(&wheel, &settings), wayland_ctx.is_gnome) else {
                println!("The action wheel was closed without an action.");
                return;
            };
            let Some(action) = wheel.slots[slot].clone() else { return };
            if let ActionType::OpenActionWheel(next) = action {
                id = next;
                continue;
            }
            // As after the chooser: actions like closing a window act on the focused one, which
            // only gets focus back once the wheel's window has gone.
            if took_focus {
                std::thread::sleep(chooser_focus_return_delay());
            }
            let chosen = Gesture {
                id: String::new(),
                name: wheel.name.clone(),
                raw_movement: String::new(),
                points: Vec::new(),
                actions: vec![action],
                is_custom: false,
                is_modified: false,
                is_deleted: false,
                modifiers: Modifiers::default(),
                apps: Vec::new(),
            };
            run_gesture(&chosen, app, under_pointer, &input, &signals, &wayland_ctx);
            return;
        }
        println!("Not opening more than {MOST_WHEELS_IN_A_ROW} wheels in a row.");
    });
}

/// Shows a wheel and gives the slot picked, if one was, and whether a window took focus to show
/// it. On GNOME the extension shows it, without a window. Without the extension, the app shows it
/// in a window of its own.
#[cfg(target_os = "linux")]
fn show_action_wheel(shown: &gestos::action_wheels::ShownWheel, is_gnome: bool) -> Option<(usize, bool)> {
    if is_gnome {
        match gestos::wayland::show_action_wheel_in_gnome_extension(shown) {
            Ok(slot) => return slot.map(|slot| (slot, false)),
            Err(error) => println!("Showing the wheel in the app, as the extension can't: {error}"),
        }
    }
    let shower = Command::new(app_program())
        .arg("--action-wheel")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn();
    let output = shower.and_then(|mut child| {
        if let Some(mut stdin) = child.stdin.take() {
            let text = serde_json::to_string(shown).map_err(std::io::Error::other)?;
            stdin.write_all(text.as_bytes())?;
        }
        child.wait_with_output()
    });
    match output {
        Ok(output) if output.status.success() => {
            gestos::action_wheels::parse_choice(&String::from_utf8_lossy(&output.stdout)).map(|slot| (slot, true))
        }
        Ok(_) => None,
        Err(error) => {
            eprintln!("gestosd: The action wheel couldn't be shown: {error}");
            gestos::wayland::action_failed("The action wheel couldn't be shown".to_string());
            None
        }
    }
}

/// Says which gesture ran, for whatever listens. Running a gesture isn't worth a notification:
/// those are for errors.
#[cfg(target_os = "linux")]
fn announce_gesture(gesture: &Gesture, signals: &std::sync::mpsc::SyncSender<DaemonSignal>) {
    let action_desc = gesture.action_description();
    let icon_name = gesture
        .actions
        .first()
        .map(|a| a.get_icon_name().to_string())
        .unwrap_or_else(|| "system-run-symbolic".to_string());
    let _ = signals.try_send(DaemonSignal::ActionExecuted(
        gesture.name.clone(),
        action_desc,
        icon_name,
    ));
}

#[cfg(target_os = "linux")]
/// Runs a gesture's actions. With `under_pointer`, the window under the pointer where it started
/// is made active first, when its actions act on the active app.
fn run_gesture(
    gesture: &Gesture,
    app: Option<String>,
    under_pointer: bool,
    input: &InputClient,
    signals: &std::sync::mpsc::SyncSender<DaemonSignal>,
    wayland_ctx: &WaylandContext,
) {
    println!("Matched gesture: {}", gesture.name);
    // The wheel's action is the one that's run and said, once it's picked.
    if let Some(ActionType::OpenActionWheel(id)) = gesture.actions.first() {
        open_action_wheel(id.clone(), app, under_pointer, input.clone(), signals.clone(), wayland_ctx.clone());
        return;
    }
    if under_pointer && gesture.actions.iter().any(ActionType::acts_on_active_app) {
        match gestos::bus::within(DESKTOP_ANSWER_TIMEOUT, gestos::wayland::activate_gesture_window_in_gnome_extension) {
            Some(Ok(true)) => println!("Made the window under the pointer active."),
            Some(Ok(false)) => println!("There was no window under the pointer to make active."),
            Some(Err(e)) => println!("Couldn't make the window under the pointer active: {e}"),
            None => println!("GNOME didn't make the window under the pointer active in time."),
        }
    }

    announce_gesture(gesture, signals);

    let context = CommandContext { gesture: gesture.name.clone(), app };
    spawn_gesture_actions(
        gesture.actions.clone(),
        context,
        wayland_ctx.clone(),
        input.clone(),
        !gesture.modifiers.is_empty(),
    );
}

/// Clicking left while right is held shows the overview, as Mission Control does on a Mac.
#[cfg(target_os = "linux")]
fn show_overview_on_click(input: &InputClient, wayland_ctx: &WaylandContext) {
    if screen_is_locked() {
        println!("Ignoring a click because the screen is locked.");
        return;
    }
    println!("Clicked left while holding right: Show Overview");
    spawn_gesture_actions(
        vec![ActionType::ShowOverview],
        CommandContext::default(),
        wayland_ctx.clone(),
        input.clone(),
        false,
    );
}

/// Why a connection to the input service ended.
#[cfg(target_os = "linux")]
enum SessionEnd {
    Refused { permanent: bool, message: String },
    Lost(String),
    /// Its listener was asked to stop, as the mice changed.
    Stopped,
}

/// How often a gesture's moves are passed on: a mouse can say where it is a thousand times a
/// second, and every one would be a message on the bus, while a screen shows 60 to 120 frames.
const UPDATE_INTERVAL: std::time::Duration = std::time::Duration::from_millis(8);

/// Passes on a gesture's moves at most once each interval, the latest one held back until then.
#[derive(Default)]
struct UpdateThrottle<T = (f64, f64)> {
    sent: Option<std::time::Instant>,
    held: Option<T>,
}

impl<T> UpdateThrottle<T> {
    /// The moves to pass on as the pointer moves to `to`: none, or the latest one.
    fn moved(&mut self, to: T, now: std::time::Instant) -> Option<T> {
        if self.sent.is_some_and(|sent| now.duration_since(sent) < UPDATE_INTERVAL) {
            self.held = Some(to);
            return None;
        }
        self.sent = Some(now);
        self.held = None;
        Some(to)
    }

    /// The move held back, if one is, to pass on as the gesture ends.
    fn last(&mut self) -> Option<T> {
        self.held.take()
    }
}

/// Whether the middle button moves and resizes windows. Only GNOME's extension does that, so
/// elsewhere the middle button is left to the apps.
fn uses_middle_button(config: &Configuration) -> bool {
    config.middle_button_windows && gestos::config::get_environment_suffix() == Some("gnome")
}

/// Whether the input service needs the keyboards open: to say which modifiers a gesture has, or
/// whether the slider keys are held.
fn needs_keyboards(config: &Configuration) -> bool {
    config.uses_modifiers() || config.key_slider.is_some()
}

/// The evdev codes of the keys held for the mouse to adjust a level, or none when that's off.
fn slider_key_codes(config: &Configuration) -> Vec<u16> {
    config.key_slider_keys().map_or_else(Vec::new, |keys| gestos::slider::linux_key_codes(&keys))
}

/// Experimental: runs the steps a slider asks for, in order, on a thread of its own, so the
/// pointer is never held up by them.
#[cfg(target_os = "linux")]
struct SliderSteps(std::sync::mpsc::Sender<(gestos::slider::SliderTarget, i32)>);

#[cfg(target_os = "linux")]
impl SliderSteps {
    fn spawn(input: InputClient, wayland_ctx: WaylandContext) -> Self {
        use gestos::slider::SliderTarget;
        let (sender, receiver) = std::sync::mpsc::channel::<(SliderTarget, i32)>();
        std::thread::spawn(move || {
            for (target, steps) in receiver {
                let up = steps > 0;
                let action = match (target, up) {
                    (SliderTarget::Volume, true) => ActionType::VolumeUp,
                    (SliderTarget::Volume, false) => ActionType::VolumeDown,
                    (SliderTarget::Brightness, true) => ActionType::Keypress("XF86MonBrightnessUp".to_string()),
                    (SliderTarget::Brightness, false) => ActionType::Keypress("XF86MonBrightnessDown".to_string()),
                };
                for _ in 0..steps.unsigned_abs().min(20) {
                    wayland_ctx.execute_action(&action, &CommandContext::default(), &|keys| input.keypress_string(keys));
                }
            }
        });
        SliderSteps(sender)
    }

    fn take(&self, target: gestos::slider::SliderTarget, steps: i32) {
        if steps != 0 {
            let _ = self.0.send((target, steps));
        }
    }
}

/// Handles one connection to the input service. Sets `opened` once the device is in use.
#[cfg(target_os = "linux")]
#[allow(clippy::too_many_arguments)]
fn run_session(
    socket_path: &str,
    device_path: &str,
    trigger_button: i32,
    sensitivity: i32,
    config: &mut Configuration,
    wayland_ctx: &WaylandContext,
    signals: &std::sync::mpsc::SyncSender<DaemonSignal>,
    wake_reader: &mut UnixStream,
    listener: &mut ListenerState,
) -> SessionEnd {
    use gestos::input_protocol::{Event, LineBuffer, Request};

    let (input, mut reader) = match InputClient::connect(socket_path) {
        Ok(connection) => connection,
        Err(e) => {
            return SessionEnd::Lost(format!("Cannot connect to the input service: {e}"));
        }
    };
    input.send(&Request::Open {
        button: trigger_button,
        sensitivity,
        keyboards: needs_keyboards(config),
        device: device_path.to_string(),
    });
    // Experimental, and only asked for when it's on, so an input service from before it existed
    // still serves.
    let mut slider_keys = slider_key_codes(config);
    if !slider_keys.is_empty() {
        input.send(&Request::SetSliderKeys(slider_keys.clone()));
    }
    let slider = SliderSteps::spawn(input.clone(), wayland_ctx.clone());
    let mut key_slider_steps = gestos::slider::SliderSteps::new(KEY_SLIDER_STEP);
    // Only asked for when it's on, so an input service from before it existed still serves.
    if config.overview_click {
        input.send(&Request::SetChord(true));
    }
    if uses_middle_button(config) {
        input.send(&Request::SetWheelDrag(true));
    }

    let mut lines = LineBuffer::default();
    let mut points = Vec::new();
    // A virtual machine's pointer counts as many units across the screen as down it, so what's
    // drawn is as wide as the screen's shape makes it. The screen may change between gestures.
    let squeezed = gestos::mice::squeezes_the_screen(&device_name(device_path));
    let mut stretch = 1.0;
    let mut unfinished = Unfinished { signals, drawing: false, dragging: false };
    let mut templates = prepare_templates(config);
    let mut updates = UpdateThrottle::default();
    let mut drags = UpdateThrottle::<()>::default();
    // Only asked for once it's on, so an input service from before it existed still serves.
    let mut standing_aside = false;
    loop {
        if listener.stop.load(Ordering::Relaxed) {
            return SessionEnd::Stopped;
        }
        let reloads = RELOADS.load(Ordering::Relaxed);
        if std::mem::replace(&mut listener.reloads, reloads) != reloads {
            println!("gestosd: Reloading configuration dynamically...");
            match Configuration::load_trusted(&config.user_config_path) {
                Ok(new_config) => {
                    if new_config.overview_click != config.overview_click {
                        input.send(&Request::SetChord(new_config.overview_click));
                    }
                    if uses_middle_button(&new_config) != uses_middle_button(config) {
                        input.send(&Request::SetWheelDrag(uses_middle_button(&new_config)));
                    }
                    *config = new_config;
                    templates = prepare_templates(config);
                    SHOW_PATH.store(config.show_path, Ordering::Relaxed);
                    *GESTURES_PAUSED.lock().unwrap_or_else(|e| e.into_inner()) = config.gestures_paused.clone();
                    update_standing_aside();
                    input.send(&Request::SetKeyboards(needs_keyboards(config)));
                    let keys = slider_key_codes(config);
                    if keys != slider_keys {
                        input.send(&Request::SetSliderKeys(keys.clone()));
                        slider_keys = keys;
                    }
                    println!("gestosd: Configuration reloaded successfully.");
                }
                Err(problem) => eprintln!("gestosd: Failed to reload configuration: {problem}"),
            }
        }
        let stand_aside = STAND_ASIDE.load(Ordering::Relaxed);
        if stand_aside != standing_aside {
            input.send(&Request::SetPaused(stand_aside));
            standing_aside = stand_aside;
            println!("gestosd: {}", if stand_aside { "Standing aside in this app." } else { "Drawing again." });
        }

        let mut poll_fds = [
            libc::pollfd {
                fd: reader.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            },
            libc::pollfd {
                fd: wake_reader.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            },
        ];
        if unsafe { libc::poll(poll_fds.as_mut_ptr(), poll_fds.len() as libc::nfds_t, -1) } < 0 {
            let err = std::io::Error::last_os_error();
            if err.kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            return SessionEnd::Lost(err.to_string());
        }
        if poll_fds[1].revents != 0 {
            let mut drained = [0u8; 64];
            let _ = wake_reader.read(&mut drained);
        }
        if poll_fds[0].revents == 0 {
            continue;
        }

        let mut bytes = [0u8; 4096];
        match reader.read(&mut bytes) {
            Ok(0) => return SessionEnd::Lost("The input service closed the connection.".to_string()),
            Ok(length) => lines.push(&bytes[..length]),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return SessionEnd::Lost(e.to_string()),
        }
        if lines.overflowed() {
            return SessionEnd::Lost("The input service sent something unexpected.".to_string());
        }

        while let Some(line) = lines.next_line() {
            match Event::decode(&line) {
                Some(Event::Ready) => {
                    listener.opened = true;
                    println!(
                        "gestosd: Listening to {} \"{}\" (button {}) in PID {}, thread \"{}\".",
                        device_path,
                        device_name(device_path),
                        trigger_button,
                        std::process::id(),
                        std::thread::current().name().unwrap_or("main"),
                    );
                }
                Some(Event::Started(x, y)) => {
                    points.clear();
                    updates = UpdateThrottle::default();
                    unfinished.drawing = true;
                    if squeezed {
                        stretch = gestos::screen::width_to_height().unwrap_or(1.0);
                    }
                    let _ = signals.try_send(DaemonSignal::GestureStarted(x * stretch, y));
                }
                Some(Event::Updated(x, y)) => {
                    let x = x * stretch;
                    if let Some((x, y)) = updates.moved((x, y), std::time::Instant::now()) {
                        let _ = signals.try_send(DaemonSignal::GestureUpdated(x, y));
                    }
                }
                Some(Event::Ended) => {
                    // Where it ended, so what's drawn from the signals ends there too.
                    if let Some((x, y)) = updates.last() {
                        let _ = signals.try_send(DaemonSignal::GestureUpdated(x, y));
                    }
                    unfinished.drawing = false;
                    let _ = signals.try_send(DaemonSignal::GestureEnded);
                }
                Some(Event::Point(x, y)) => points.push(gestos::protractor::Point2D { x: x * stretch, y }),
                Some(Event::Finished(held)) => {
                    println!("Gesture drawing finished. Path points: {}", points.len());
                    // The editor records it instead, from the signals of it being drawn.
                    if gestos::ipc::editor_is_open() {
                        println!("Not running the gesture, as the editor is recording it.");
                        points.clear();
                        continue;
                    }
                    let modifiers = gestos::keymap::held_modifiers(&held);
                    dispatch_gesture(&points, config, &templates, modifiers, &input, signals, wayland_ctx);
                    points.clear();
                }
                Some(Event::Chord) => show_overview_on_click(&input, wayland_ctx),
                Some(Event::DragStarted) => {
                    drags = UpdateThrottle::default();
                    unfinished.dragging = true;
                    let _ = signals.try_send(DaemonSignal::MiddleDragStarted);
                }
                Some(Event::DragMoved) => {
                    if drags.moved((), std::time::Instant::now()).is_some() {
                        let _ = signals.try_send(DaemonSignal::MiddleDragMoved);
                    }
                }
                Some(Event::DragScrolled(notches)) => {
                    let _ = signals.try_send(DaemonSignal::MiddleScrolled(notches));
                }
                Some(Event::DragEnded) => {
                    // So the window ends where the pointer was.
                    if drags.last().is_some() {
                        let _ = signals.try_send(DaemonSignal::MiddleDragMoved);
                    }
                    unfinished.dragging = false;
                    let _ = signals.try_send(DaemonSignal::MiddleDragEnded);
                }
                Some(Event::Held(held)) => input.answer_held(held),
                Some(Event::Slid(dx, dy)) => {
                    if let Some(target) = config.key_slider {
                        slider.take(target, key_slider_steps.move_by(dx as f64, dy as f64));
                    }
                }
                Some(Event::SlideEnded) => key_slider_steps.reset(),
                Some(Event::WheelSlid(notches)) => {
                    let target = *WHEEL_SLIDER_TARGET.lock().unwrap_or_else(|e| e.into_inner());
                    slider.take(target, notches);
                }
                Some(Event::WheelSliderEnded) => println!("gestosd: The wheel scrolls again."),
                Some(Event::Refused { permanent, message }) => {
                    return SessionEnd::Refused { permanent, message };
                }
                None => eprintln!("gestosd: Ignoring an unknown message from the input service."),
            }
        }
    }
}

/// A gesture or a middle-button drag that has started and not ended. If the connection ends
/// first, as when the mouse is unplugged while it's drawn, it's ended there, so that its path
/// doesn't stay on the screen.
#[cfg(target_os = "linux")]
struct Unfinished<'a> {
    signals: &'a std::sync::mpsc::SyncSender<DaemonSignal>,
    drawing: bool,
    dragging: bool,
}

#[cfg(target_os = "linux")]
impl Drop for Unfinished<'_> {
    fn drop(&mut self) {
        if self.drawing {
            let _ = self.signals.try_send(DaemonSignal::GestureEnded);
        }
        if self.dragging {
            let _ = self.signals.try_send(DaemonSignal::MiddleDragEnded);
        }
    }
}

/// What the end of a connection means: the reason to try again, or the error to stop with.
/// A temporary refusal is tried again even before anything was opened, as after a suspend, when
/// the seat isn't the user's again yet. A lost connection is tried again once one has worked,
/// and before that for as long as the input service may still be starting, `waited` being how
/// long since the first try. Only then is one that isn't running reported.
#[cfg(target_os = "linux")]
fn after_session(end: SessionEnd, opened: bool, waited: Duration) -> Result<String, std::io::Error> {
    match end {
        SessionEnd::Refused { permanent: true, message } => {
            Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, message))
        }
        SessionEnd::Refused { permanent: false, message } => Ok(message),
        SessionEnd::Lost(message) if opened || waited < INPUT_SERVICE_GRACE => Ok(message),
        SessionEnd::Lost(message) => {
            // Says how to start it, if it's not there at all.
            input_service_is_set_up();
            Err(std::io::Error::other(message))
        }
        SessionEnd::Stopped => Ok("Its listener was stopped.".to_string()),
    }
}

/// A mouse's listener as it goes: whether it was asked to stop, how many reloads it has made, and
/// whether the input service has opened its mouse yet.
#[cfg(target_os = "linux")]
struct ListenerState {
    stop: std::sync::Arc<AtomicBool>,
    reloads: u64,
    opened: bool,
}

/// What the thread that starts the listeners is told.
enum ListenerEvent {
    /// Listen to these mice, with this button, in place of the ones listened to now.
    Mice(Vec<String>, i32),
    /// The listener with this number ended for good, and why.
    Ended(u64, std::io::Error),
}

/// One mouse's listener, which runs in a thread of its own.
#[cfg(target_os = "linux")]
struct Listener {
    number: u64,
    device: String,
    stop: std::sync::Arc<AtomicBool>,
    wake: UnixStream,
    thread: std::thread::JoinHandle<()>,
}

/// Starts what every mouse's listener shares: the thread that sends the signals and draws the
/// path, and what the desktop is watched for.
#[cfg(target_os = "linux")]
fn prepare_listeners(config: &Configuration) -> std::sync::mpsc::SyncSender<DaemonSignal> {
    SHOW_PATH.store(config.show_path, Ordering::Relaxed);
    connect_for_lock_checks();
    let signals = spawn_signal_thread();
    let failures = std::sync::Mutex::new(signals.clone());
    gestos::wayland::report_failures_to(move |reason| {
        let _ = failures.lock().unwrap().try_send(DaemonSignal::ActionFailed(reason));
    });
    let results = std::sync::Mutex::new(signals.clone());
    gestos::wayland::report_results_to(move |result| {
        let signal = match result {
            gestos::wayland::ActionResult::Message(text, icon) => {
                DaemonSignal::ActionExecuted(text, String::new(), icon.to_string())
            }
            gestos::wayland::ActionResult::CommandOutput(text, seconds) => DaemonSignal::CommandOutput(text, seconds),
        };
        let _ = results.lock().unwrap().try_send(signal);
    });

    *GESTURES_PAUSED.lock().unwrap_or_else(|e| e.into_inner()) = config.gestures_paused.clone();
    // On X11, the app in use is known as it changes, so the button can be left to it before it's
    // pressed.
    if gestos::active_app::is_x11_session() {
        gestos::active_app::watch_x11_active_app(|app| {
            *FOCUSED_APP.lock().unwrap_or_else(|e| e.into_inner()) = app;
            update_standing_aside();
        });
    }
    signals
}

/// Waits until it's woken, or for `timeout`.
#[cfg(target_os = "linux")]
fn wait_for_wake(wake_reader: &mut UnixStream, timeout: Duration) {
    let mut poll_fd = libc::pollfd { fd: wake_reader.as_raw_fd(), events: libc::POLLIN, revents: 0 };
    let millis = timeout.as_millis().min(i32::MAX as u128) as i32;
    if unsafe { libc::poll(&mut poll_fd, 1, millis) } > 0 {
        let mut drained = [0u8; 64];
        let _ = wake_reader.read(&mut drained);
    }
}

/// Stays connected to the input service for one mouse, until it's asked to stop. Once a
/// connection has worked, losing it is temporary, as when another user takes the seat or the
/// mouse is unplugged, so it tries again until it can. A temporary refusal is tried again from
/// the start.
#[cfg(target_os = "linux")]
#[allow(clippy::too_many_arguments)]
fn listen(
    device_path: &str,
    trigger_button: i32,
    sensitivity: i32,
    mut config: Configuration,
    wayland_ctx: &WaylandContext,
    signals: &std::sync::mpsc::SyncSender<DaemonSignal>,
    mut wake_reader: UnixStream,
    stop: std::sync::Arc<AtomicBool>,
    reloads_seen: u64,
) -> Result<(), std::io::Error> {
    // Takes the mouse from a Gestos of an older version still listening to it, which knows
    // nothing of this one.
    let _device_lock = DaemonIpc::acquire(device_path)
        .map_err(|e| std::io::Error::other(format!("Failed to acquire the lock for {device_path}: {e}")))?;
    // Counted from when its settings were read, so a reload asked for since isn't missed.
    let mut listener = ListenerState { stop, reloads: reloads_seen, opened: false };
    let started = Instant::now();
    loop {
        let end = run_session(
            gestos::input_protocol::SOCKET_PATH,
            device_path,
            trigger_button,
            sensitivity,
            &mut config,
            wayland_ctx,
            signals,
            &mut wake_reader,
            &mut listener,
        );
        if matches!(end, SessionEnd::Stopped) {
            return Ok(());
        }
        eprintln!("gestosd: {} Trying again.", after_session(end, listener.opened, started.elapsed())?);
        wait_for_wake(&mut wake_reader, INPUT_RECONNECT_INTERVAL);
        if listener.stop.load(Ordering::Relaxed) {
            return Ok(());
        }
    }
}

/// A device's name, as the kernel has it, from its node, or "unknown".
fn device_name(device_path: &str) -> String {
    let resolved = fs::canonicalize(device_path).unwrap_or_else(|_| PathBuf::from(device_path));
    resolved
        .file_name()
        .and_then(|node| fs::read_to_string(Path::new("/sys/class/input").join(node).join("device/name")).ok())
        .map(|name| name.trim().to_string())
        .unwrap_or_else(|| "unknown".to_string())
}

/// Writes which thread listens to which mouse, for the debugging information.
#[cfg(target_os = "linux")]
fn write_listeners(listeners: &[Listener]) {
    let Some(path) = gestos::mice::Listening::path() else { return };
    let listening = gestos::mice::Listening {
        pid: std::process::id(),
        button: CURRENT_BUTTON.load(Ordering::Relaxed),
        listeners: listeners
            .iter()
            .map(|listener| (format!("listener {}", listener.number), listener.device.clone()))
            .collect(),
    };
    let temporary = path.with_extension("new");
    if fs::write(&temporary, listening.encode()).is_ok() {
        let _ = fs::rename(&temporary, &path);
    }
}

/// The mice to listen to, each once, however many paths lead to it.
fn distinct_devices(devices: &[String]) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    devices
        .iter()
        .filter(|device| seen.insert(fs::canonicalize(device).unwrap_or_else(|_| PathBuf::from(device))))
        .cloned()
        .collect()
}

/// Listens to each mouse in a thread of its own, all in this one process, and to other mice once
/// they change. Each process would have one more copy of what they share, like the signals and
/// the path drawn on X11, and there would be one `gestosd` for each mouse to tell apart, with
/// keyboards that also say they're mice counted too. Returns the error that ended the last
/// listener, once there's none left, and runs for as long as one is still listening.
#[cfg(target_os = "linux")]
fn run_listeners(
    devices: Vec<String>,
    mut button: i32,
    sensitivity: i32,
    mut config: Configuration,
    wayland_ctx: WaylandContext,
) -> Result<(), std::io::Error> {
    let signals = prepare_listeners(&config);
    let wayland_ctx = std::sync::Arc::new(wayland_ctx);
    let (events, received) = std::sync::mpsc::channel();
    let _ = NEW_MICE.set(std::sync::Mutex::new(events.clone()));
    let mut numbers = 0u64;
    // The settings given were read before the D-Bus service started, so before any reload.
    let mut reloads_seen = 0;
    let mut start = |devices: &[String], button: i32, config: &Configuration, reloads_seen: u64| -> Vec<Listener> {
        let devices = distinct_devices(devices);
        if devices.is_empty() {
            println!("gestosd: Waiting for a mouse with button {button}.");
        }
        let listeners: Vec<Listener> = devices
            .into_iter()
            .filter_map(|device| {
                numbers += 1;
                let number = numbers;
                let (wake_reader, wake) = UnixStream::pair().ok()?;
                wake.set_nonblocking(true).ok()?;
                let stop = std::sync::Arc::new(AtomicBool::new(false));
                let (config, wayland_ctx, signals, events) =
                    (config.clone(), std::sync::Arc::clone(&wayland_ctx), signals.clone(), events.clone());
                let (path, stopped) = (device.clone(), std::sync::Arc::clone(&stop));
                let thread = std::thread::Builder::new()
                    .name(format!("listener {number}"))
                    .spawn(move || {
                        let result =
                            listen(&path, button, sensitivity, config, &wayland_ctx, &signals, wake_reader, stopped, reloads_seen);
                        if let Err(error) = result {
                            let _ = events.send(ListenerEvent::Ended(number, error));
                        }
                    })
                    .ok()?;
                Some(Listener { number, device, stop, wake, thread })
            })
            .collect();
        *WAKERS.lock().unwrap_or_else(|e| e.into_inner()) =
            listeners.iter().filter_map(|listener| listener.wake.try_clone().ok()).collect();
        write_listeners(&listeners);
        listeners
    };
    let mut listeners = start(&devices, button, &config, reloads_seen);

    for event in received {
        match event {
            ListenerEvent::Mice(devices, new_button) => {
                // The listeners there were let go of their mice before others listen, as the
                // same mouse may be one of them.
                for listener in &listeners {
                    listener.stop.store(true, Ordering::Relaxed);
                    let _ = (&listener.wake).write(&[1]);
                }
                for listener in listeners.drain(..) {
                    let _ = listener.thread.join();
                }
                button = new_button;
                // Counted before reading, so a reload asked for while reading is made again.
                let reloads = RELOADS.load(Ordering::Relaxed);
                if let Some(newer) = CONFIG_PATH.get().and_then(|path| Configuration::load_trusted(path).ok()) {
                    config = newer;
                    reloads_seen = reloads;
                    SHOW_PATH.store(config.show_path, Ordering::Relaxed);
                    *GESTURES_PAUSED.lock().unwrap_or_else(|e| e.into_inner()) = config.gestures_paused.clone();
                    update_standing_aside();
                }
                listeners = start(&devices, button, &config, reloads_seen);
            }
            ListenerEvent::Ended(number, error) => {
                let Some(index) = listeners.iter().position(|listener| listener.number == number) else {
                    continue;
                };
                let listener = listeners.remove(index);
                let _ = listener.thread.join();
                eprintln!("gestosd: Stopped listening to {}: {error}", listener.device);
                *WAKERS.lock().unwrap_or_else(|e| e.into_inner()) =
                    listeners.iter().filter_map(|listener| listener.wake.try_clone().ok()).collect();
                write_listeners(&listeners);
                if listeners.is_empty() {
                    return Err(error);
                }
            }
        }
    }
    Ok(())
}

#[cfg(not(target_os = "linux"))]
fn run_listeners(
    _devices: Vec<String>,
    _button: i32,
    _sensitivity: i32,
    _config: Configuration,
    _wayland_ctx: WaylandContext,
) -> Result<(), std::io::Error> {
    println!("evdev grabbing is only supported on Linux. Mock daemon sleeping...");
    loop {
        std::thread::sleep(std::time::Duration::from_secs(60));
    }
}

fn name_has_owner(conn: &zbus::blocking::Connection, name: &str) -> zbus::Result<bool> {
    let bus = zbus::blocking::fdo::DBusProxy::new(conn)?;
    Ok(bus.name_has_owner(zbus::names::BusName::try_from(name.to_string())?)?)
}

/// Asks a MyGestures daemon owning `name` to stop, returning whether there was one. It knows
/// nothing of this release's lock and would keep its device grabbed.
fn request_legacy_stop(conn: &zbus::blocking::Connection, name: &str) -> zbus::Result<bool> {
    // The old name may still be D-Bus activatable, so calling it without an owner could start
    // the old daemon.
    if !name_has_owner(conn, name)? {
        return Ok(false);
    }
    // The owner exits without replying, so an error here is the expected result.
    let _ = conn.call_method(
        Some(name),
        LEGACY_DBUS_PATH,
        Some(LEGACY_DBUS_NAME),
        "Stop",
        &(),
    );
    Ok(true)
}

/// Stops a MyGestures daemon left running in this session, typically across a package upgrade.
/// Bounded by a timeout, so a hung bus or daemon can't prevent startup.
fn stop_legacy_instance() {
    let (done, finished) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let stopped = (|| -> zbus::Result<bool> {
            let conn = zbus::blocking::Connection::session()?;
            if !request_legacy_stop(&conn, LEGACY_DBUS_NAME)? {
                return Ok(false);
            }
            while name_has_owner(&conn, LEGACY_DBUS_NAME)? {
                std::thread::sleep(Duration::from_millis(20));
            }
            Ok(true)
        })();
        let _ = done.send(stopped);
    });
    match finished.recv_timeout(LEGACY_STOP_TIMEOUT) {
        Ok(Ok(true)) => println!("gestosd: Stopped a running MyGestures daemon."),
        Ok(Ok(false)) => {}
        Ok(Err(e)) => eprintln!("gestosd: Could not check for a MyGestures daemon: {}", e),
        Err(_) => eprintln!("gestosd: Timed out stopping a running MyGestures daemon."),
    }
}

fn start_dbus_service() {
    std::thread::spawn(|| {
        // The bus doesn't queue this request, and an instance being replaced may still own
        // the name for a moment.
        let mut result = None;
        for attempt in 0..DBUS_NAME_ATTEMPTS {
            if attempt > 0 {
                std::thread::sleep(DBUS_NAME_RETRY_INTERVAL);
            }
            let built = zbus::blocking::connection::Builder::session()
                .and_then(|b| b.name(gestos::config::get_dbus_name()))
                .and_then(|b| b.serve_at(DBUS_PATH, DaemonDbus))
                .and_then(|b| b.build());
            let done = built.is_ok();
            result = Some(built);
            if done {
                break;
            }
        }
        match result {
            Some(Ok(_conn)) => {
                println!("gestosd: Registered D-Bus service.");
                loop {
                    std::thread::sleep(Duration::from_secs(3600));
                }
            }
            Some(Err(e)) => eprintln!("gestosd: D-Bus initialization error: {}", e),
            None => {}
        }
    });
}

fn migrate_legacy_files() {
    gestos::config::migrate_legacy_user_files(
        &gestos::config::config_home(),
        gestos::config::autostart_dir().as_deref(),
    );
}

/// The right button, which draws gestures unless another is picked.
const DEFAULT_BUTTON: i32 = 3;
const MOUSE_SCHEMA: &str = "org.gnome.desktop.peripherals.mouse";

/// The mouse's settings, if the desktop has them. Opening a schema that isn't installed would
/// abort the whole program.
fn mouse_settings() -> Option<gio::Settings> {
    let source = gio::SettingsSchemaSource::default()?;
    source.lookup(MOUSE_SCHEMA, true)?;
    Some(gio::Settings::new(MOUSE_SCHEMA))
}

/// Whether the desktop swaps the left and right buttons, if it says. Only the desktop swaps them:
/// devices still report each button where it is.
fn left_handed() -> Option<bool> {
    use gio::prelude::SettingsExt;
    Some(mouse_settings()?.boolean("left-handed"))
}

/// The button a device reports for one picked as the user sees it, so that "right" is always
/// the button that isn't the main one.
fn physical_button(button: i32, left_handed: bool) -> i32 {
    match (left_handed, button) {
        (true, 1) => 3,
        (true, 3) => 1,
        _ => button,
    }
}

/// Starts over when the buttons are swapped or put back, as the button to listen to and the
/// mice that have it are only found at the start. Watched here, rather than by a program of its
/// own, which would be one more process running for as long as Gestos does.
fn restart_when_hand_changes(started_left_handed: bool) {
    when_hand_changes(started_left_handed, |left_handed| {
        let button = physical_button(PICKED_BUTTON.load(Ordering::Relaxed), left_handed);
        // The mice with that button, if they're found rather than given.
        let devices = if DEVICES_FOUND.load(Ordering::Relaxed) {
            usable_pointer_devices(gestos::uinput::trigger_button_code(button).unwrap_or_default())
        } else {
            CURRENT_DEVICES.lock().unwrap().clone()
        };
        listen_with("The mouse buttons were swapped", devices, button);
    });
}

/// Starts over as it was started the first time, in place of this process, so whatever started
/// it still has it.
fn restart(why: &str) -> ! {
    println!("gestosd: {why}. Restarting in place, keeping PID {}...", std::process::id());
    let mut args = std::env::args_os();
    let program = args.next().unwrap_or_else(|| "gestosd".into());
    let error = std::os::unix::process::CommandExt::exec(Command::new(program).args(args));
    eprintln!("gestosd: Could not restart: {error}");
    gestos::process_log::exit("gestosd", 1, "it couldn't restart");
}

/// How long the program file must stay unchanged before the new one is run, as an update replaces
/// many files, and this one may be written in parts.
const UPDATE_SETTLE: Duration = Duration::from_secs(3);

/// Starts over once this program's file is replaced, as updating Gestos does, whether by a
/// package or a build. The version that was running would otherwise run until the user logs out,
/// ignoring what it doesn't know, like steps added since.
fn restart_when_updated() {
    let Ok(exe) = std::env::current_exe() else { return };
    when_replaced(exe, UPDATE_SETTLE, || restart("Gestos was updated"));
}

/// Calls `replaced` once a file has been written or replaced and then left alone for `settle`,
/// and is a program that can be run. Watched in a thread of its own.
fn when_replaced(path: std::path::PathBuf, settle: Duration, replaced: impl Fn() + Send + Sync + 'static) {
    // A mouse that X11 disables or floats is let go of, and one it enables or attaches again is
    // listened to.
    #[cfg(target_os = "linux")]
    gestos::x11_inputs::watch_x11_inputs(|| check_mice("X11 enabled or disabled a mouse"));
    std::thread::spawn(move || {
        use gio::prelude::*;
        let context = gio::glib::MainContext::new();
        let _ = context.with_thread_default(|| {
            let file = gio::File::for_path(&path);
            let Ok(monitor) = file.monitor_file(gio::FileMonitorFlags::WATCH_MOVES, gio::Cancellable::NONE) else {
                return;
            };
            let replaced = std::sync::Arc::new(replaced);
            // Each change puts off the call, until the file has settled.
            let pending: std::rc::Rc<std::cell::RefCell<Option<gio::glib::Source>>> = Default::default();
            monitor.connect_changed(move |_, _, _, event| {
                use gio::FileMonitorEvent::*;
                if !matches!(event, Created | ChangesDoneHint | Changed | MovedIn | Renamed | Deleted) {
                    return;
                }
                if let Some(source) = pending.borrow_mut().take() {
                    source.destroy();
                }
                let path = path.clone();
                let replaced = std::sync::Arc::clone(&replaced);
                let source = gio::glib::timeout_source_new(settle, None, gio::glib::Priority::DEFAULT, move || {
                    // Only once there's a whole program there again to run.
                    if is_executable(&path) {
                        replaced();
                    }
                    gio::glib::ControlFlow::Break
                });
                source.attach(Some(&gio::glib::MainContext::ref_thread_default()));
                *pending.borrow_mut() = Some(source);
            });
            gio::glib::MainLoop::new(Some(&context), false).run();
            drop(monitor);
        });
    });
}

fn is_executable(path: &std::path::Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
}

/// Calls `changed` with the hand the buttons are for whenever they're swapped.
fn when_hand_changes(started_left_handed: bool, changed: impl Fn(bool) + Send + 'static) {
    std::thread::spawn(move || {
        use gio::prelude::SettingsExt;
        let context = gio::glib::MainContext::new();
        // Changes come to the context the settings were opened in.
        let _ = context.with_thread_default(|| {
            let Some(settings) = mouse_settings() else { return };
            let current = std::cell::Cell::new(started_left_handed);
            settings.connect_changed(Some("left-handed"), move |settings, key| {
                let left_handed = settings.boolean(key);
                if left_handed != current.replace(left_handed) {
                    changed(left_handed);
                }
            });
            gio::glib::MainLoop::new(Some(&context), false).run();
        });
    });
}

fn parse_number_arg(flag: &str, value: &str) -> i32 {
    value.parse().unwrap_or_else(|_| {
        eprintln!("Error: {} needs a number, got '{}'.", flag, value);
        std::process::exit(EXIT_PERMANENT_ERROR);
    })
}

fn main() {
    let mut args = std::env::args().skip(1);
    let mut devices = Vec::new();
    let mut button = None;
    let mut sensitivity = 30;
    let mut help = false;
    let mut custom_config = None;

    while let Some(arg) = args.next() {
        if arg == "-h" || arg == "--help" {
            help = true;
        } else if arg == "-b" || arg == "--button" {
            if let Some(val) = args.next() {
                button = Some(parse_number_arg("--button", &val));
            }
        } else if arg == "-s" || arg == "--sensitivity" {
            if let Some(val) = args.next() {
                sensitivity = parse_number_arg("--sensitivity", &val);
            }
        } else if arg == "-d" || arg == "--device" {
            if let Some(val) = args.next() {
                devices.push(val);
            }
        } else if arg.starts_with("--device=") {
            devices.push(arg.trim_start_matches("--device=").to_string());
        } else if arg.starts_with("--button=") {
            button = Some(parse_number_arg("--button", arg.trim_start_matches("--button=")));
        } else if arg.starts_with("--sensitivity=") {
            sensitivity =
                parse_number_arg("--sensitivity", arg.trim_start_matches("--sensitivity="));
        } else if !arg.starts_with('-') {
            custom_config = Some(arg);
        }
    }

    if help {
        println!("Usage: gestosd [OPTIONS] [CONFIG_FILE]");
        println!();
        println!("CONFIG_FILE:");
        println!(
            "  Default: {}",
            gestos::config::get_default_config_path().display()
        );
        println!();
        println!("OPTIONS:");
        println!("  -d, --device <DEVICENAME>  : Device to grab (can specify multiple times)");
        println!("  -b, --button <BUTTON>      : Button used to draw the gesture");
        println!("                              Default: the one in the config file, or");
        println!("                              '3' (Right Click)");
        println!("  -s, --sensitivity <VAL>    : Distance between recorded points, in tenths");
        println!("                              of a pixel. Default: '30' (3 pixels)");
        println!("  -h, --help                 : Help");
        return;
    }

    // Turned off in Settings, gestures stay off when they're started at login. Picking a
    // button there takes the mark away and starts them. A mouse named on the command line is
    // listened to all the same.
    gestos::process_log::started("gestosd", "the gestures daemon, which listens to every mouse in a thread of its own");
    gestos::process_log::log_signals("gestosd");
    if devices.is_empty() && gestos::config::turned_off_path().exists() {
        println!("Gestures are turned off in Settings, under \"Mouse Gestures\".");
        gestos::process_log::exiting("gestosd", "gestures are turned off in Settings");
        return;
    }

    let config_path = custom_config
        .as_ref()
        .map(PathBuf::from)
        .unwrap_or_else(gestos::config::get_default_config_path);
    // The button given on the command line comes first, as the device numbers it. The one picked
    // in the app, or the right one, follows the desktop's hand.
    let left_handed = if button.is_some() { None } else { left_handed() };
    let saved = Configuration::load_from_file(&config_path);
    if let Some(config) = &saved {
        *DEVICE_CHOICES.lock().unwrap_or_else(|e| e.into_inner()) = config.devices.clone();
    }
    let button = button.unwrap_or_else(|| {
        let picked = saved
            .and_then(|config| config.button)
            .unwrap_or(DEFAULT_BUTTON);
        PICKED_BUTTON.store(picked, Ordering::Relaxed);
        physical_button(picked, left_handed == Some(true))
    });
    CURRENT_BUTTON.store(button, Ordering::Relaxed);

    if gestos::uinput::trigger_button_code(button).is_none() {
        eprintln!("Error: trigger {} is not a mouse button.", button);
        gestos::process_log::exit("gestosd", EXIT_PERMANENT_ERROR, "the button to draw with isn't a mouse button");
    }

    // It would run gestures' commands as root, and read root's settings instead of the user's.
    if nix::unistd::getuid().is_root() {
        eprintln!("ERROR: gestosd must run as your own user, not as root.");
        gestos::process_log::exit("gestosd", EXIT_PERMANENT_ERROR, "it was started as root");
    }

    migrate_legacy_files();

    if let Some(left_handed) = left_handed {
        restart_when_hand_changes(left_handed);
    }
    restart_when_updated();

    let _ = CONFIG_PATH.set(config_path.clone());

    // The devices found, unless they were given, change as mice come and go, which is watched.
    if devices.is_empty() {
        let trigger_code = gestos::uinput::trigger_button_code(button).unwrap_or_default();
        devices = usable_pointer_devices(trigger_code);
        DEVICES_FOUND.store(true, Ordering::Relaxed);
    }
    *CURRENT_DEVICES.lock().unwrap() = devices.clone();

    // Waited for once there's a mouse to open, rather than given up on, as it may be on its way.
    if !input_socket_exists() {
        println!("gestosd: Waiting for the input service.");
    }

    // Load configuration
    if !config_path.exists() {
        eprintln!(
            "Error: Configuration file not found at {}.",
            config_path.display()
        );
        if custom_config.is_none() {
            eprintln!("Please run gestos first to initialize the configuration.");
        }
        gestos::process_log::exit("gestosd", 1, "there are no settings to read");
    }
    let config = Configuration::load_trusted(&config_path).unwrap_or_else(|problem| {
        eprintln!("ERROR: {problem}");
        gestos::process_log::exit("gestosd", 1, "its settings couldn't be read");
    });

    // Only now, so that a daemon that can't start doesn't take a working one down with it
    stop_legacy_instance();

    // One gestosd at a time listens to every mouse: one running already, as when it's started at
    // login and again from the app, exits. The lock is held until this one exits.
    let _instance_lock = match DaemonIpc::acquire_instance() {
        Ok(lock) => lock,
        Err(e) => {
            eprintln!("Failed to acquire the gestosd instance lock: {}", e);
            gestos::process_log::exit("gestosd", 1, "it couldn't tell whether another gestosd is running");
        }
    };

    // Registered only now, because the instance just replaced owned the bus name until it exited
    start_dbus_service();

    // Only once the mice can be listened to again from here as they change.
    if DEVICES_FOUND.load(Ordering::Relaxed) {
        restart_when_mice_change();
    }

    let wayland_ctx = WaylandContext::discover();

    println!("Trigger button: {}", button);
    println!("Capture method: gestos-input service");
    println!("Starting grabber...");

    if let Err(e) = run_listeners(devices, button, sensitivity, config, wayland_ctx) {
        eprintln!("gestosd: Daemon error: {}", e);
        let permanent = e.kind() == std::io::ErrorKind::InvalidInput;
        gestos::process_log::exit("gestosd", if permanent { EXIT_PERMANENT_ERROR } else { 1 }, "no mouse is listened to any more");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_replaced_as_an_update_does_is_noticed_once_it_settles() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("gestosd-replaced-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let program = dir.join("gestosd");
        fs::write(&program, "old").unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
        let (sender, noticed) = std::sync::mpsc::channel();
        when_replaced(program.clone(), Duration::from_millis(300), move || {
            let _ = sender.send(());
        });
        std::thread::sleep(Duration::from_millis(300));
        // As a package manager does: written beside it, then moved over it.
        let new = dir.join("gestosd.new");
        fs::write(&new, "new").unwrap();
        fs::set_permissions(&new, fs::Permissions::from_mode(0o755)).unwrap();
        fs::rename(&new, &program).unwrap();
        assert!(noticed.recv_timeout(Duration::from_secs(5)).is_ok());
        // Once for the whole update, not for each change it made.
        assert!(noticed.recv_timeout(Duration::from_millis(800)).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn moves_are_passed_on_at_most_once_an_interval_and_the_last_one_at_the_end() {
        let start = std::time::Instant::now();
        let at = |ms| start + std::time::Duration::from_millis(ms);
        let mut updates = UpdateThrottle::default();
        assert_eq!(updates.moved((1.0, 1.0), at(0)), Some((1.0, 1.0)));
        assert_eq!(updates.moved((2.0, 2.0), at(1)), None);
        assert_eq!(updates.moved((3.0, 3.0), at(4)), None);
        assert_eq!(updates.moved((4.0, 4.0), at(9)), Some((4.0, 4.0)));
        assert_eq!(updates.last(), None);
        assert_eq!(updates.moved((5.0, 5.0), at(10)), None);
        assert_eq!(updates.last(), Some((5.0, 5.0)));
        assert_eq!(updates.last(), None);
    }

    struct FakeLegacyDaemon {
        stop_calls: std::sync::Arc<std::sync::atomic::AtomicU32>,
    }

    #[interface(name = "org.mygestures.Daemon")]
    impl FakeLegacyDaemon {
        fn stop(&self) {
            self.stop_calls.fetch_add(1, Ordering::SeqCst);
        }
    }

    fn session_bus() -> Option<zbus::blocking::Connection> {
        let conn = zbus::blocking::Connection::session().ok();
        if conn.is_none() {
            eprintln!("skipped: no D-Bus session bus");
        }
        conn
    }

    // Names are unique per test and process, so this can't reach a real daemon on the bus.
    fn test_name(suffix: &str) -> String {
        format!("io.github.deters.GestosTest{}.P{}", suffix, std::process::id())
    }

    #[test]
    fn a_legacy_daemon_is_stopped() {
        let Some(client) = session_bus() else { return };
        let name = test_name("Legacy");
        let stop_calls = std::sync::Arc::default();
        let daemon = FakeLegacyDaemon {
            stop_calls: std::sync::Arc::clone(&stop_calls),
        };
        let _service = zbus::blocking::connection::Builder::session()
            .and_then(|b| b.name(name.clone()))
            .and_then(|b| b.serve_at(LEGACY_DBUS_PATH, daemon))
            .and_then(|b| b.build())
            .unwrap();

        assert!(request_legacy_stop(&client, &name).unwrap());
        assert_eq!(stop_calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_name_without_an_owner_is_not_called() {
        let Some(client) = session_bus() else { return };
        assert!(!request_legacy_stop(&client, &test_name("Absent")).unwrap());
    }

    #[test]
    fn this_release_exposes_the_version_property() {
        let Some(client) = session_bus() else { return };
        let name = test_name("Real");
        // Only the property is read here: the real Stop method would exit the test process.
        let _service = zbus::blocking::connection::Builder::session()
            .and_then(|b| b.name(name.clone()))
            .and_then(|b| b.serve_at(DBUS_PATH, DaemonDbus))
            .and_then(|b| b.build())
            .unwrap();

        let reply = client
            .call_method(
                Some(name.as_str()),
                DBUS_PATH,
                Some("org.freedesktop.DBus.Properties"),
                "Get",
                &("io.github.deters.Gestos.Daemon", "Version"),
            )
            .unwrap();
        let body = reply.body();
        let version: zbus::zvariant::Value = body.deserialize().unwrap();
        assert_eq!(version, zbus::zvariant::Value::from(env!("CARGO_PKG_VERSION")));
    }

    /// Gives every gesture a path, as only gestures with one can be compared with a drawing.
    fn with_paths(mut config: Configuration) -> Configuration {
        for gesture in &mut config.gestures {
            gesture.points = (0..2)
                .map(|i| gestos::protractor::Point2D { x: f64::from(i) * 100.0, y: 0.0 })
                .collect();
        }
        config
    }

    fn sample_gesture(name: &str, modifiers: &str) -> Gesture {
        Gesture {
            id: name.to_string(),
            name: name.to_string(),
            raw_movement: String::new(),
            points: Vec::new(),
            actions: Vec::new(),
            is_custom: true,
            is_modified: false,
            is_deleted: false,
            modifiers: Modifiers::parse(modifiers),
            apps: Vec::new(),
        }
    }

    // Changes the setting in memory only, never the user's own.
    #[test]
    fn swapping_the_buttons_is_noticed() {
        use gio::prelude::SettingsExt;
        std::env::set_var("GSETTINGS_BACKEND", "memory");
        if mouse_settings().is_none() {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let tx = std::sync::Mutex::new(tx);
        when_hand_changes(false, move |_| {
            let _ = tx.lock().unwrap().send(());
        });
        // Until the watch is set, a change wouldn't be seen.
        let settings = mouse_settings().unwrap();
        for _ in 0..50 {
            settings.set_boolean("left-handed", true).unwrap();
            gio::Settings::sync();
            if rx.recv_timeout(Duration::from_millis(100)).is_ok() {
                return;
            }
            settings.set_boolean("left-handed", false).unwrap();
        }
        panic!("Swapping the buttons wasn't noticed");
    }

    #[test]
    fn left_handed_mice_draw_with_the_other_side() {
        assert_eq!(physical_button(3, false), 3);
        assert_eq!(physical_button(3, true), 1);
        assert_eq!(physical_button(1, true), 3);
        assert_eq!(physical_button(2, true), 2);
        assert_eq!(physical_button(8, true), 8);
    }

    #[test]
    fn running_a_gesture_announces_it() {
        let (sender, receiver) = std::sync::mpsc::sync_channel(1);
        let gesture = sample_gesture("plain", "");

        announce_gesture(&gesture, &sender);
        assert!(matches!(
            receiver.try_recv(),
            Ok(DaemonSignal::ActionExecuted(name, _, _)) if name == "plain"
        ));
    }

    struct FakeSession {
        locked: bool,
    }

    #[interface(name = "org.freedesktop.login1.Session")]
    impl FakeSession {
        #[zbus(property)]
        fn locked_hint(&self) -> bool {
            self.locked
        }
    }

    #[test]
    fn the_lock_state_comes_from_the_session() {
        let Some(client) = session_bus() else { return };
        for (suffix, locked) in [("Locked", true), ("Unlocked", false)] {
            let name = test_name(suffix);
            let _service = zbus::blocking::connection::Builder::session()
                .and_then(|b| b.name(name.clone()))
                .and_then(|b| b.serve_at(LOGIND_SESSION_PATH, FakeSession { locked }))
                .and_then(|b| b.build())
                .unwrap();
            assert_eq!(session_is_locked(&client, &name).unwrap(), locked);
        }
    }

    #[test]
    fn a_session_that_cannot_be_asked_is_an_error() {
        let Some(client) = session_bus() else { return };
        assert!(session_is_locked(&client, &test_name("NoSession")).is_err());
    }

    /// Runs a session against a stand-in for the service, which says these lines and hangs up.
    fn session_against(
        name: &str,
        lines: &'static str,
    ) -> (SessionEnd, bool, Vec<DaemonSignal>, String) {
        session_stopped_or_not(name, lines, false)
    }

    fn session_stopped_or_not(
        name: &str,
        lines: &'static str,
        stopped: bool,
    ) -> (SessionEnd, bool, Vec<DaemonSignal>, String) {
        use std::os::unix::net::UnixListener;
        let socket = std::env::temp_dir().join(format!("gestos-{name}-{}.sock", std::process::id()));
        let _ = fs::remove_file(&socket);
        let listener = UnixListener::bind(&socket).unwrap();
        let service = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0u8; 256];
            let length = stream.read(&mut request).unwrap();
            // A listener told to stop may hang up before hearing these.
            let _ = stream.write_all(lines.as_bytes());
            String::from_utf8_lossy(&request[..length]).into_owned()
        });
        let mut config = Configuration {
            gestures: vec![sample_gesture("held", "ctrl")],
            user_config_path: PathBuf::new(),
            button: None,
            overview_click: false,
            middle_button_windows: false,
            act_on_window_under_pointer: false,
            show_path: true,
            disabled_templates: Vec::new(),
            action_templates: Default::default(),
            programs_on: Vec::new(),
            own_actions: Vec::new(),
            own_programs: Default::default(),
            gestures_paused: Vec::new(),
            devices: Default::default(),
            key_slider: None,
            key_slider_key: None,
            action_wheels: Default::default(),
        };
        let (signals, received) = std::sync::mpsc::sync_channel(16);
        let (mut wake_reader, _wake_writer) = UnixStream::pair().unwrap();
        let mut listener = ListenerState {
            stop: std::sync::Arc::new(AtomicBool::new(stopped)),
            reloads: RELOADS.load(Ordering::Relaxed),
            opened: false,
        };
        let end = run_session(
            socket.to_str().unwrap(),
            "/dev/input/event1",
            3,
            30,
            &mut config,
            &WaylandContext::default(),
            &signals,
            &mut wake_reader,
            &mut listener,
        );
        let request = service.join().unwrap();
        let _ = fs::remove_file(&socket);
        (end, listener.opened, received.try_iter().collect(), request)
    }

    #[test]
    fn a_session_asks_for_keyboards_only_if_a_gesture_needs_them() {
        let (_, _, _, request) = session_against("request", "ready\n");
        assert_eq!(request, "open 3 30 1 /dev/input/event1\n");
    }

    #[test]
    fn a_session_passes_the_drawing_on_as_signals() {
        let (end, opened, signals, _) =
            session_against("draw", "ready\nstarted 1 2\nupdated 3 4\nended\n");
        assert!(opened);
        assert!(matches!(end, SessionEnd::Lost(_)));
        assert!(matches!(signals[0], DaemonSignal::GestureStarted(x, y) if x == 1.0 && y == 2.0));
        assert!(matches!(signals[1], DaemonSignal::GestureUpdated(x, y) if x == 3.0 && y == 4.0));
        assert!(matches!(signals[2], DaemonSignal::GestureEnded));
    }

    #[test]
    fn a_gesture_or_drag_cut_off_by_a_lost_mouse_is_ended() {
        let (end, _, signals, _) =
            session_against("unplugged", "ready\nstarted 1 2\ndragstarted\nrefused 0 Lost device\n");
        assert!(matches!(end, SessionEnd::Refused { permanent: false, .. }));
        assert!(matches!(signals[..], [
            DaemonSignal::GestureStarted(..),
            DaemonSignal::MiddleDragStarted,
            DaemonSignal::GestureEnded,
            DaemonSignal::MiddleDragEnded,
        ]));
    }

    #[test]
    fn a_refusal_ends_the_session_with_its_reason() {
        let (end, opened, _, _) = session_against("refuse", "refused 1 no such button\n");
        assert!(!opened);
        assert!(matches!(
            end,
            SessionEnd::Refused { permanent: true, message } if message == "no such button"
        ));
    }

    #[test]
    fn a_temporary_refusal_before_anything_opened_is_tried_again() {
        let (end, opened, _, _) = session_against(
            "seat",
            "refused 0 Only the user active on this seat can use gestures.\n",
        );
        assert!(!opened);
        assert!(after_session(end, opened, Duration::ZERO).is_ok());
    }

    #[test]
    fn a_permanent_refusal_stops_for_good() {
        let (end, opened, _, _) = session_against("permanent", "refused 1 no such button\n");
        let error = after_session(end, opened, Duration::ZERO).unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput);
    }

    #[test]
    fn an_input_service_that_isnt_there_yet_is_waited_for_a_while() {
        let lost = || SessionEnd::Lost("gone".to_string());
        // As when Gestos is being updated, or the daemon starts first at login.
        assert!(after_session(lost(), false, Duration::ZERO).is_ok());
        assert!(after_session(lost(), false, Duration::from_secs(30)).is_ok());
        // Not there at all.
        assert!(after_session(lost(), false, INPUT_SERVICE_GRACE).is_err());
        // Once one has worked, it's always waited for.
        assert!(after_session(lost(), true, INPUT_SERVICE_GRACE * 10).is_ok());
    }

    #[test]
    fn a_listener_asked_to_stop_ends_its_session_and_is_not_tried_again() {
        let (end, opened, _, _) = session_stopped_or_not("stop", "ready\nstarted 1 2\n", true);
        assert!(matches!(end, SessionEnd::Stopped));
        assert!(!opened);
    }

    #[test]
    fn each_mouse_is_listened_to_once_however_it_is_named() {
        let dir = std::env::temp_dir().join(format!("gestosd-distinct-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let event = dir.join("event5");
        fs::write(&event, "").unwrap();
        let link = dir.join("by-path-mouse");
        std::os::unix::fs::symlink(&event, &link).unwrap();
        let name = |path: &Path| path.to_string_lossy().into_owned();
        let devices = vec![name(&event), name(&link), name(&event), "/dev/input/event9".to_string()];
        assert_eq!(distinct_devices(&devices), vec![name(&event), "/dev/input/event9".to_string()]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_session_survives_a_gesture_that_matches_nothing() {
        let (end, opened, _, _) =
            session_against("nomatch", "ready\npoint 0 0\npoint 9 9\nfinished none\n");
        assert!(opened);
        assert!(matches!(end, SessionEnd::Lost(_)));
    }

    #[test]
    fn only_gestures_with_exactly_the_held_modifiers_can_match() {
        let config = Configuration {
            gestures: vec![
                sample_gesture("plain", ""),
                sample_gesture("ctrl", "ctrl"),
                sample_gesture("ctrl-alt", "ctrl+alt"),
            ],
            user_config_path: PathBuf::new(),
            button: None,
            overview_click: false,
            middle_button_windows: false,
            act_on_window_under_pointer: false,
            show_path: true,
            disabled_templates: Vec::new(),
            action_templates: Default::default(),
            programs_on: Vec::new(),
            own_actions: Vec::new(),
            own_programs: Default::default(),
            gestures_paused: Vec::new(),
            devices: Default::default(),
            key_slider: None,
            key_slider_key: None,
            action_wheels: Default::default(),
        };
        let config = with_paths(config);
        let names = |modifiers: &str| -> Vec<String> {
            gesture_templates(&config, &prepare_templates(&config), Modifiers::parse(modifiers), None)
                .map(|template| template.name.clone())
                .collect()
        };
        assert_eq!(names(""), ["plain"]);
        assert_eq!(names("ctrl"), ["ctrl"]);
        assert_eq!(names("ctrl+alt"), ["ctrl-alt"]);
        assert!(names("shift").is_empty());
    }

    #[test]
    fn gestures_limited_to_apps_only_match_in_them() {
        let mut close_tab = sample_gesture("close-tab", "");
        close_tab.apps = vec!["org.mozilla.firefox".to_string()];
        let config = Configuration {
            gestures: vec![sample_gesture("close", ""), close_tab],
            user_config_path: PathBuf::new(),
            button: None,
            overview_click: false,
            middle_button_windows: false,
            act_on_window_under_pointer: false,
            show_path: true,
            disabled_templates: Vec::new(),
            action_templates: Default::default(),
            programs_on: Vec::new(),
            own_actions: Vec::new(),
            own_programs: Default::default(),
            gestures_paused: Vec::new(),
            devices: Default::default(),
            key_slider: None,
            key_slider_key: None,
            action_wheels: Default::default(),
        };
        let config = with_paths(config);
        let names = |app: Option<&str>| -> Vec<String> {
            gesture_templates(&config, &prepare_templates(&config), Modifiers::default(), app)
                .map(|template| template.name.clone())
                .collect()
        };
        assert_eq!(names(Some("org.mozilla.firefox")), ["close", "close-tab"]);
        assert_eq!(names(Some("org.gnome.TextEditor")), ["close"]);
        assert_eq!(names(None), ["close"]);
    }

    #[test]
    fn a_drawing_for_an_apps_gesture_is_noticed_without_the_app() {
        let line = |to: f64| -> Vec<gestos::protractor::Point2D> {
            (0..20)
                .map(|i| gestos::protractor::Point2D { x: f64::from(i) * to, y: f64::from(i) * 10.0 })
                .collect()
        };
        let mut down_right = sample_gesture("down-right", "");
        down_right.points = line(10.0);
        down_right.apps = vec!["org.gnome.Ptyxis".to_string()];
        let mut down = sample_gesture("down", "");
        down.points = line(0.0);
        let config = Configuration {
            gestures: vec![down_right, down],
            user_config_path: PathBuf::new(),
            button: None,
            overview_click: false,
            middle_button_windows: false,
            act_on_window_under_pointer: false,
            show_path: true,
            disabled_templates: Vec::new(),
            action_templates: Default::default(),
            programs_on: Vec::new(),
            own_actions: Vec::new(),
            own_programs: Default::default(),
            gestures_paused: Vec::new(),
            devices: Default::default(),
            key_slider: None,
            key_slider_key: None,
            action_wheels: Default::default(),
        };
        let templates = prepare_templates(&config);
        assert!(matches_app_gesture(&line(10.0), &config, &templates, Modifiers::default()));
        assert!(!matches_app_gesture(&line(0.0), &config, &templates, Modifiers::default()));
    }

    #[test]
    fn an_apps_own_gesture_wins_over_one_for_every_app() {
        let mut close_tab = sample_gesture("close-tab", "");
        close_tab.apps = vec!["org.mozilla.firefox".to_string()];
        let names = |candidates: Vec<Gesture>| -> Vec<String> {
            prefer_app_gestures(candidates).into_iter().map(|g| g.name).collect()
        };
        assert_eq!(names(vec![sample_gesture("close", ""), close_tab]), ["close-tab"]);
        let both = vec![sample_gesture("close", ""), sample_gesture("back", "")];
        assert_eq!(names(both), ["close", "back"]);
    }
}
