//! Debugging information: what the user's setup is, what state each part of Gestos is in, and
//! what it logged lately, as plain text to attach to a bug report. What gestures type and the
//! commands they run are left out, as they can hold passwords and other private things.

use crate::extension;
use adw::prelude::*;
use gestos::config::{ActionType, Configuration};
use gestos::key_steps::KeyStep;
use gtk4::glib;
use std::fmt::Write;
use std::path::Path;
use std::process::Command;

// How many of the latest log lines to include from each part.
const LOG_LINES: usize = 200;
// GNOME Shell logs a lot about other things, so more of its lines are read to find Gestos's.
const SHELL_LOG_LINES: usize = 5000;

pub fn report() -> String {
    let mut out = String::new();
    let now = glib::DateTime::now_local()
        .ok()
        .and_then(|now| now.format("%F %T").ok())
        .map(|now| now.to_string())
        .unwrap_or_default();
    let _ = writeln!(out, "Gestos debugging information, {now}");

    section(&mut out, "Gestos");
    line(&mut out, "Version", env!("GESTOS_SHOWN_VERSION"));
    line(
        &mut out,
        "App",
        &std::env::current_exe().map(|exe| exe.display().to_string()).unwrap_or_default(),
    );
    line(&mut out, "Gestures", &daemon_state());
    line(
        &mut out,
        "Start when logging in",
        yes_no(crate::system::get_autostart_file_path().is_some_and(|path| path.exists())),
    );

    // gestosd reads every mouse in one process. One from an earlier version may still run a
    // process for each mouse, so which is which is seen by their parents and devices.
    section(&mut out, "Processes");
    let processes = gestos_processes();
    let listening = listening(&processes);
    if processes.is_empty() {
        line(&mut out, "Running", "none");
    }
    for process in &processes {
        line(&mut out, &process.name, &describe_process(process));
        let _ = writeln!(out, "  {}", role(process, &processes, listening.as_ref()));
    }

    section(&mut out, "System");
    line(&mut out, "Distribution", &os_name());
    line(&mut out, "Kernel", read_trimmed("/proc/sys/kernel/osrelease").as_str());
    line(&mut out, "Desktop", &env("XDG_CURRENT_DESKTOP"));
    line(&mut out, "Session", &env("XDG_SESSION_TYPE"));
    let keyboard = match gestos::keymap::active_layout() {
        Some(name) => [name.layout, name.variant, name.options]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" "),
        None => "unknown".to_string(),
    };
    line(&mut out, "Keyboard", &keyboard);
    let app_in_use = if gestos::config::get_environment_suffix() == Some("gnome") {
        "from the GNOME extension"
    } else if gestos::active_app::is_kde() {
        "from KWin"
    } else if gestos::active_app::is_sway_or_hyprland() {
        "from the compositor"
    } else if gestos::active_app::is_x11_session() {
        "from X11"
    } else {
        "unknown here"
    };
    line(&mut out, "App in use", app_in_use);
    if gestos::config::get_environment_suffix() == Some("gnome") {
        line(&mut out, "GNOME Shell", &command_output("gnome-shell", &["--version"]));
    }

    section(&mut out, "Input");
    line(
        &mut out,
        "Input service",
        &if gestos::input_protocol::uses_systemd() {
            command_output("systemctl", &["is-active", "gestos-input.socket"])
        } else {
            command_output("rc-service", &["gestos-input", "status"])
        },
    );
    line(&mut out, "Groups", &command_output("id", &["-Gn"]));
    line(&mut out, "Access rules", &access_rules());
    line(&mut out, "/dev/uinput", &device_access("/dev/uinput"));
    line(
        &mut out,
        "Left-handed",
        &gestos::wayland::read_gnome_setting("org.gnome.desktop.peripherals.mouse", "left-handed")
            .unwrap_or_else(|| "not set".to_string()),
    );
    // Every pointing device and whether gestures are drawn with it, and if so, by which thread.
    let button = listening.as_ref().map_or_else(configured_button, |listening| listening.button);
    let code = gestos::uinput::trigger_button_code(button).unwrap_or_default();
    let choices = Configuration::load_from_file(&gestos::config::get_default_config_path())
        .map(|config| config.devices)
        .unwrap_or_default();
    for node in gestos::mice::survey_now(code, &choices) {
        if node.verdict == gestos::mice::Verdict::NotAPointer {
            continue;
        }
        let thread = listening
            .as_ref()
            .and_then(|listening| Some((listening.pid, listening.thread_for(&node.path())?)));
        let by = thread.map_or(String::new(), |(pid, thread)| format!(", by gestosd PID {pid}, thread \"{thread}\""));
        line(&mut out, "Device", &format!("{node}{by}"));
    }

    if gestos::config::get_environment_suffix() == Some("gnome") {
        section(&mut out, "GNOME extension");
        let conn = zbus::blocking::Connection::session().ok();
        line(&mut out, "Status", &extension::status(conn.as_ref()).description());
        for copy in extension::installed_copies() {
            let version = extension_version(&copy);
            let current = if extension::copy_is_current(&copy) { "current" } else { "not current" };
            line(&mut out, "Copy", &format!("{} ({version}, {current})", copy.display()));
        }
        if let Some(settings) = extension::settings() {
            if let Some(schema) = settings.settings_schema() {
                for key in schema.list_keys() {
                    // Only settings, not what the extension keeps track of by itself.
                    if matches!(key.as_str(), "tiled-workspaces" | "closed-sizes" | "given-sizes") {
                        continue;
                    }
                    line(&mut out, &key, &settings.value(&key).print(false));
                }
            }
        }
    }

    let config_path = gestos::config::get_default_config_path();
    section(&mut out, "Settings");
    line(&mut out, "File", &config_path.display().to_string());
    let loads = std::fs::read_to_string(&config_path)
        .ok()
        .and_then(|content| serde_yaml::from_str::<gestos::config::YamlConfig>(&content).ok())
        .is_some();
    line(&mut out, "Loads", yes_no(loads));
    let button = Configuration::load_from_file(&config_path).and_then(|config| config.button);
    line(&mut out, "Button", &button.map_or("3, the default".to_string(), |b| b.to_string()));
    // The button and sensitivity are given to the daemon when it starts.
    let start_command = crate::system::get_autostart_file_path()
        .and_then(|path| std::fs::read_to_string(path).ok())
        .and_then(|entry| {
            entry.lines().find_map(|line| line.strip_prefix("Exec=")).map(str::to_string)
        });
    line(&mut out, "Started at login with", &start_command.unwrap_or_default());

    let gestures: Vec<_> = Configuration::load_from_defaults()
        .gestures
        .into_iter()
        .filter(|gesture| !gesture.is_deleted)
        .collect();
    section(&mut out, &format!("Gestures ({})", gestures.len()));
    for gesture in &gestures {
        let actions: Vec<String> = gesture.actions.iter().map(action_summary).collect();
        let mut summary = format!("{}: {}", gesture.name, actions.join(", "));
        if !gesture.modifiers.is_empty() {
            let _ = write!(summary, "; hold {}", gesture.modifiers);
        }
        if !gesture.apps.is_empty() {
            let _ = write!(summary, "; in {}", gesture.apps.join(", "));
        }
        let _ = writeln!(out, "- {summary}");
    }

    section(&mut out, "Gestures log");
    // Started at login it's logged as itself; started by the app, under its name.
    log(&mut out, &["--user", "_COMM=gestosd", "+", "SYSLOG_IDENTIFIER=gestosd"], LOG_LINES, None);
    if let Some(path) = std::env::var_os("XDG_RUNTIME_DIR")
        .map(|dir| Path::new(&dir).join("gestosd-start.log"))
        .filter(|path| path.exists())
    {
        section(&mut out, "Last start from the app");
        let _ = writeln!(out, "{}", std::fs::read_to_string(path).unwrap_or_default().trim());
    }
    section(&mut out, "App log");
    log(&mut out, &["--user", "_COMM=gestos"], LOG_LINES, None);
    section(&mut out, "Input service log");
    log(&mut out, &["_COMM=gestos-input"], LOG_LINES, None);
    if gestos::config::get_environment_suffix() == Some("gnome") {
        section(&mut out, "GNOME Shell log, about Gestos");
        log(&mut out, &["--user", "_COMM=gnome-shell"], SHELL_LOG_LINES, Some("gestos"));
    }
    out
}

fn section(out: &mut String, title: &str) {
    let _ = writeln!(out, "\n== {title} ==");
}

fn line(out: &mut String, name: &str, value: &str) {
    let value = if value.is_empty() { "unknown" } else { value };
    let _ = writeln!(out, "{name}: {value}");
}

fn yes_no(yes: bool) -> &'static str {
    if yes {
        "yes"
    } else {
        "no"
    }
}

fn env(name: &str) -> String {
    std::env::var(name).unwrap_or_default()
}

fn read_trimmed(path: &str) -> String {
    std::fs::read_to_string(path).unwrap_or_default().trim().to_string()
}

/// What a command printed, or why it couldn't run.
fn command_output(program: &str, args: &[&str]) -> String {
    match Command::new(program).args(args).output() {
        Ok(output) => {
            let text = if output.stdout.is_empty() { output.stderr } else { output.stdout };
            String::from_utf8_lossy(&text).trim().to_string()
        }
        Err(e) => format!("could not run {program}: {e}"),
    }
}

fn os_name() -> String {
    read_trimmed("/etc/os-release")
        .lines()
        .find_map(|line| line.strip_prefix("PRETTY_NAME="))
        .map(|name| name.trim_matches('"').to_string())
        .unwrap_or_default()
}

fn daemon_state() -> String {
    let conn = zbus::blocking::Connection::session().ok();
    let stopped = if crate::system::is_stopped_by_user() { ", turned off by the user" } else { "" };
    if !crate::daemon::is_daemon_running(conn.as_ref()) {
        return format!("not running{stopped}");
    }
    let version = crate::daemon::running_version(conn.as_ref()).unwrap_or_default();
    let outdated = if crate::daemon::is_outdated(&version) { ", not this app's version" } else { "" };
    format!("running, version {version}{outdated}{stopped}")
}

fn access_rules() -> String {
    let rules: Vec<String> = ["/etc/udev/rules.d", "/usr/lib/udev/rules.d", "/lib/udev/rules.d"]
        .iter()
        .map(|dir| Path::new(dir).join("99-gestos.rules"))
        .filter(|path| path.exists())
        .map(|path| path.display().to_string())
        .collect();
    if rules.is_empty() {
        "not installed".to_string()
    } else {
        rules.join(", ")
    }
}

fn device_access(path: &str) -> String {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    match std::fs::metadata(path) {
        Ok(meta) => {
            let group = command_output("getent", &["group", &meta.gid().to_string()]);
            let group = group.split(':').next().unwrap_or_default().to_string();
            format!("mode {:o}, group {group}", meta.permissions().mode() & 0o777)
        }
        Err(e) => e.to_string(),
    }
}

/// Gestos's own processes, for every user, as the input service has a user of its own: the app,
/// the daemon and its listeners, and the input service. Oldest first.
fn gestos_processes() -> Vec<gestos::processes::Process> {
    let mut found: Vec<_> = gestos::processes::running()
        .into_iter()
        .filter(|process| matches!(process.name.as_str(), "gestos" | "gestosd" | "gestos-input"))
        .collect();
    found.sort_by_key(|process| process.pid);
    found
}

/// Its ID, its parent's, the user it runs as unless it's this one, and its command line.
fn describe_process(process: &gestos::processes::Process) -> String {
    let user = if process.is_own() {
        String::new()
    } else {
        let name = nix::unistd::User::from_uid(nix::unistd::Uid::from_raw(process.uid))
            .ok()
            .flatten()
            .map_or_else(|| process.uid.to_string(), |user| user.name);
        format!(", user {name}")
    };
    format!("pid {}, parent {}{user}: {}", process.pid, process.ppid, process.args.join(" "))
}

/// The button gestures are drawn with, as picked in Settings, when no gestosd says.
fn configured_button() -> i32 {
    Configuration::load_from_file(gestos::config::get_default_config_path())
        .and_then(|config| config.button)
        .unwrap_or(3)
}

/// Which mice the running gestosd listens to, by which of its threads, as it wrote them.
fn listening(processes: &[gestos::processes::Process]) -> Option<gestos::mice::Listening> {
    let text = std::fs::read_to_string(gestos::mice::Listening::path()?).ok()?;
    let listening = gestos::mice::Listening::decode(&text)?;
    // Left by one that has ended, it says nothing.
    processes
        .iter()
        .any(|process| process.name == "gestosd" && process.pid as u32 == listening.pid)
        .then_some(listening)
}

/// What a process is for, so that it's clear why there are as many as there are.
fn role(
    process: &gestos::processes::Process,
    processes: &[gestos::processes::Process],
    listening: Option<&gestos::mice::Listening>,
) -> String {
    let has = |arg: &str| process.args.iter().any(|a| a == arg);
    match process.name.as_str() {
        "gestosd" if processes.iter().any(|other| other.name == "gestosd" && other.pid == process.ppid) => {
            "An earlier version's process for one mouse, started by the gestosd above it.".to_string()
        }
        "gestosd" => match listening.filter(|listening| listening.pid == process.pid as u32) {
            Some(listening) if !listening.listeners.is_empty() => {
                let threads: Vec<String> = listening
                    .listeners
                    .iter()
                    .map(|(thread, device)| format!("\"{thread}\" {device}"))
                    .collect();
                format!(
                    "Recognizes gestures. One thread for each mouse it listens to: {}.",
                    threads.join(", ")
                )
            }
            Some(_) => "Recognizes gestures. It's waiting for a mouse.".to_string(),
            None => "Recognizes gestures, with one thread for each mouse it listens to.".to_string(),
        },
        "gestos-input" if has("--listen") => {
            "The input service: reads the mice for gestosd, with a thread for each.".to_string()
        }
        "gestos-input" => {
            "The input service for one mouse: systemd starts one for each mouse gestosd listens to.".to_string()
        }
        _ if has("--overlay") => "Shows the path of a gesture as it's drawn, and what it did.".to_string(),
        _ if has("--choose-gesture") => "Lists the gestures drawn the same, to choose one.".to_string(),
        _ if has("--debug-info") => "Writes this debugging information.".to_string(),
        _ => "The app, which edits gestures and settings.".to_string(),
    }
}

fn extension_version(copy: &Path) -> String {
    std::fs::read_to_string(copy.join("metadata.json"))
        .unwrap_or_default()
        .lines()
        .find(|line| line.contains("\"version-name\""))
        .and_then(|line| line.split('"').nth(3))
        .unwrap_or("no version")
        .to_string()
}

/// What an action does, without the text it types or the command it runs.
fn action_summary(action: &ActionType) -> String {
    match action {
        ActionType::Execute(_) => "run a command (left out)".to_string(),
        ActionType::Keyboard(steps) => {
            let steps: Vec<String> = steps
                .iter()
                .map(|step| match step {
                    KeyStep::Press(keys) => format!("press {keys}"),
                    KeyStep::Type(_) => "type (left out)".to_string(),
                    KeyStep::Wait(ms) => format!("wait {ms}"),
                    KeyStep::Open(app) => format!("open {app}"),
                    KeyStep::Run(_) => "run (left out)".to_string(),
                    KeyStep::Copy(kind) => format!("copy {kind:?}").to_lowercase(),
                    KeyStep::Paste => "paste".to_string(),
                    KeyStep::Show(seconds) => format!("show {seconds}"),
                    KeyStep::AppleScript(_) => "applescript (left out)".to_string(),
                    // Without its own text, which can be a folder's path.
                    KeyStep::Action(action) => {
                        format!("action {}", action.split_whitespace().next().unwrap_or_default())
                    }
                })
                .collect();
            format!("keyboard [{}]", steps.join("; "))
        }
        other => format!("{other:?}"),
    }
}

/// The latest lines of this boot's journal that match, without the computer's name, which every
/// line repeats. With a filter, only the lines that mention it.
fn log(out: &mut String, matches: &[&str], lines: usize, filter: Option<&str>) {
    let count = lines.to_string();
    let mut args = vec!["-b", "--no-pager", "-o", "short-iso", "-n", &count];
    args.extend_from_slice(matches);
    let output = match Command::new("journalctl").args(&args).output() {
        Ok(output) => output,
        Err(e) => {
            let _ = writeln!(out, "Could not read the log: {e}");
            return;
        }
    };
    let host = format!(" {} ", glib::host_name());
    let text = String::from_utf8_lossy(&output.stdout);
    // An entry can go on over several indented lines, like an error with its stack trace, and
    // is kept whole if any of them matches.
    let mut entries: Vec<Vec<&str>> = Vec::new();
    for text_line in text.lines() {
        match entries.last_mut() {
            Some(entry) if text_line.starts_with(char::is_whitespace) => entry.push(text_line),
            _ => entries.push(vec![text_line]),
        }
    }
    let mut shown = 0;
    for entry in entries {
        let matches = filter.is_none_or(|word| {
            entry.iter().any(|text_line| text_line.to_lowercase().contains(word))
        });
        if !matches {
            continue;
        }
        let _ = writeln!(out, "{}", entry[0].replacen(&host, " ", 1));
        for text_line in &entry[1..] {
            let _ = writeln!(out, "{text_line}");
        }
        shown += 1;
    }
    if shown == 0 {
        let error = String::from_utf8_lossy(&output.stderr);
        let _ = writeln!(out, "Nothing. {}", error.trim());
    }
}

/// Where problems are reported: a new issue in Gestos's repository.
pub const NEW_ISSUE: &str = "https://github.com/deters/gestos/issues/new";

/// What a new issue starts with, which says where the report copied in Settings goes, as it's too
/// long for the link.
const ISSUE_TEMPLATE: &str = "**What happened**\n\n\n**What you expected**\n\n\n**Debugging information**\n\n<details>\n\n```\nPaste the debugging information here: \"Copy\" in Gestos's Settings copies it.\n```\n\n</details>\n";

/// The link that opens a new issue with the template filled in.
pub fn new_issue_link() -> String {
    format!("{NEW_ISSUE}?body={}", glib::Uri::escape_string(ISSUE_TEMPLATE, None, false))
}

/// Copies the report, to paste in a new issue.
pub fn copy(widget: &impl IsA<gtk4::Widget>) {
    widget.clipboard().set_text(&report());
}
