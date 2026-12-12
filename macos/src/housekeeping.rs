//! "Your Gestures" and "Troubleshooting" in Settings, as the Linux Settings have them:
//! exporting the gestures, importing them, removing them all, and the debugging report.

use crate::config::{ActionType, Configuration};
use std::fmt::Write;
use std::path::Path;

/// What a file to import would do: the commands its gestures run, and their AppleScripts, which
/// can run commands too, shown before it replaces the gestures, as a file from someone else can
/// run anything as this user.
pub fn import_preview(file: &Path) -> Result<Vec<String>, String> {
    let config = Configuration::load_from_file(file)
        .ok_or("Invalid configuration file. Please select a valid YAML gestos configuration.")?;
    let mut run = config.commands();
    run.extend(applescripts(&config).into_iter().map(|script| format!("AppleScript: {script}")));
    Ok(run)
}

/// The AppleScripts a config's gestures run, in their steps or in the user's own action
/// templates, each once.
fn applescripts(config: &Configuration) -> Vec<String> {
    use crate::key_steps::KeyStep;
    let mut steps: Vec<KeyStep> = Vec::new();
    for text in config.action_templates.values() {
        if let Ok(template) = crate::action_templates::from_text(text) {
            steps.extend(template.steps);
        }
    }
    for gesture in config.gestures.iter().filter(|g| !g.is_deleted) {
        for action in &gesture.actions {
            if let ActionType::Keyboard(gesture_steps) = action {
                steps.extend(gesture_steps.iter().cloned());
            }
        }
    }
    let mut scripts: Vec<String> = Vec::new();
    for step in steps {
        if let KeyStep::AppleScript(script) = step {
            if !script.trim().is_empty() && !scripts.contains(&script) {
                scripts.push(script);
            }
        }
    }
    scripts
}

/// Replaces the gestures with the file's.
pub fn import(file: &Path) -> Result<(), String> {
    import_preview(file)?;
    let target = crate::gestures::path();
    if let Some(dir) = target.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::copy(file, &target).map_err(|e| format!("Failed to copy config file: {e}"))?;
    // Gestos only reads gestures no one else can change.
    crate::config::remove_write_access_for_others(&target).map_err(|e| e.to_string())?;
    Ok(())
}

/// Saves the gestures to a file of the user's choosing.
pub fn export(file: &Path) -> Result<(), String> {
    crate::gestures::make_starter_file();
    std::fs::copy(crate::gestures::path(), file).map_err(|e| format!("Failed to export config: {e}"))?;
    Ok(())
}

/// Deletes every gesture, keeping the settings. The file stays, so the starter gestures don't
/// come back.
pub fn remove_all() -> Result<(), String> {
    crate::gestures::make_starter_file();
    let mut config = Configuration::load_trusted(crate::gestures::path())?;
    config.gestures.clear();
    config.save_to_file().map_err(|e| format!("Failed to reset config: {e}"))
}

/// The name an export is suggested, dated, so exports on different days don't replace each other.
pub fn export_name() -> String {
    match today() {
        Some(today) => format!("Gestos {today}.yaml"),
        None => "Gestos.yaml".to_string(),
    }
}

fn today() -> Option<String> {
    let now = unsafe { libc::time(std::ptr::null_mut()) };
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    if unsafe { libc::localtime_r(&now, &mut tm) }.is_null() {
        return None;
    }
    Some(format!("{:04}-{:02}-{:02}", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday))
}

fn sysctl(name: &str) -> String {
    let Ok(name) = std::ffi::CString::new(name) else { return String::new() };
    let mut size = 0usize;
    unsafe {
        if libc::sysctlbyname(name.as_ptr(), std::ptr::null_mut(), &mut size, std::ptr::null_mut(), 0) != 0 || size == 0 {
            return String::new();
        }
        let mut buffer = vec![0u8; size];
        if libc::sysctlbyname(name.as_ptr(), buffer.as_mut_ptr().cast(), &mut size, std::ptr::null_mut(), 0) != 0 {
            return String::new();
        }
        String::from_utf8_lossy(&buffer).trim_end_matches('\0').to_string()
    }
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

/// What a gesture does, in a word or two, as Linux's report has it.
fn action_summary(action: &ActionType) -> String {
    let text = action.to_string();
    let mut words = text.splitn(2, ' ');
    let kind = words.next().unwrap_or_default();
    match words.next() {
        // Keys and app IDs say what it's for; commands may hold anything, so only their length.
        Some(rest) if kind == "exec" || kind == "exec-with-variables" => format!("{kind} ({} characters)", rest.len()),
        Some(rest) => format!("{kind} {rest}"),
        None => kind.to_string(),
    }
}

/// The report about this Mac and Gestos for a bug report, as the Linux app makes one.
pub fn report(state: &ReportState) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "Gestos debugging information, {}", today().unwrap_or_default());

    section(&mut out, "Gestos");
    let version = crate::permission::version().unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_string());
    line(&mut out, "Version", &format!("{version} for macOS"));
    line(&mut out, "Signed", crate::permission::signed_how());
    line(&mut out, "Gestures", if state.tapping { "drawn with the mouse" } else { "not caught" });
    line(&mut out, "Tiling", if state.tiling { "on" } else { "off" });

    section(&mut out, "System");
    line(&mut out, "macOS", &sysctl("kern.osproductversion"));
    line(&mut out, "Model", &sysctl("hw.model"));
    line(&mut out, "App in use", state.app.as_deref().unwrap_or_default());

    section(&mut out, "Input");
    line(&mut out, "Accessibility permission", yes_no(state.trusted));
    if !state.trusted {
        line(&mut out, "Kept for an earlier build", yes_no(crate::permission::given_to_another_build()));
    }

    section(&mut out, "Settings");
    let path = crate::gestures::path();
    line(&mut out, "File", &path.display().to_string());
    let config = Configuration::load_trusted(&path);
    line(&mut out, "Loads", match &config {
        Ok(_) => "yes",
        Err(_) => "no",
    });
    if let Err(problem) = &config {
        line(&mut out, "Problem", problem);
    }
    if let Ok(config) = &config {
        let button = config.button.unwrap_or(crate::gestures::DEFAULT_BUTTON);
        let name = crate::gestures::DRAW_BUTTONS.iter().find(|(_, b)| *b == button).map_or("?", |(n, _)| n);
        line(&mut out, "Button", &format!("{button}, {name}"));
        line(&mut out, "Overview with both buttons", yes_no(config.overview_click));
        line(&mut out, "Gesture path shown", yes_no(config.show_path));
    }
    let settings = crate::settings::load();
    line(&mut out, "Window gap", &settings.window_gap.to_string());
    line(&mut out, "Tiling shortcut", &settings.tile_shortcut);

    if let Ok(config) = &config {
        let gestures: Vec<_> = config.gestures.iter().filter(|g| !g.is_deleted).collect();
        section(&mut out, &format!("Gestures ({})", gestures.len()));
        for gesture in gestures {
            let mut summary = gesture.actions.first().map(action_summary).unwrap_or_default();
            if !gesture.modifiers.is_empty() {
                summary.push_str(&format!(", held: {}", gesture.modifiers));
            }
            if !gesture.apps.is_empty() {
                summary.push_str(&format!(", in: {}", gesture.apps.join(" ")));
            }
            let _ = writeln!(out, "- {summary}");
        }
    }

    section(&mut out, "Gestures log");
    match std::fs::read_to_string(crate::log_path()) {
        Ok(log) => {
            let lines: Vec<&str> = log.lines().filter(|line| is_own_line(line)).collect();
            for line in &lines[lines.len().saturating_sub(100)..] {
                let _ = writeln!(out, "{line}");
            }
        }
        Err(e) => {
            let _ = writeln!(out, "Could not read the log: {e}");
        }
    }
    out
}

/// Whether a line of the log is one Gestos wrote, and not one a command printed. What commands
/// print is in the log too, marked, and it can be anything, like a password a command read, so
/// the report, which is pasted in a public issue, leaves it out.
fn is_own_line(line: &str) -> bool {
    !line.starts_with(crate::actions::PRINTED_MARK)
}

/// What the app knows that the report says.
pub struct ReportState {
    pub tapping: bool,
    pub tiling: bool,
    pub trusted: bool,
    pub app: Option<String>,
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_report_leaves_out_what_commands_say() {
        let command = ActionType::Execute(crate::command_variables::ShellCommand::new("curl secret-token", false));
        assert_eq!(action_summary(&command), "exec (17 characters)");
        assert_eq!(action_summary(&ActionType::Keypress("Super+T".into())), "keypress Super+T");
        assert_eq!(action_summary(&ActionType::Kill), "kill");
    }

    #[test]
    fn a_report_leaves_out_what_commands_printed() {
        assert!(is_own_line("gestos: Gestos 10.0.0 for macOS."));
        assert!(is_own_line("thread 'main' panicked at src/app.rs:10:5:"));
        assert!(!is_own_line(&format!("{}my-secret-token", crate::actions::PRINTED_MARK)));
    }

    #[test]
    fn exports_are_dated() {
        let name = export_name();
        assert!(name.starts_with("Gestos ") && name.ends_with(".yaml"), "{name}");
    }

    #[test]
    fn an_import_shows_the_applescripts_it_would_run() {
        use crate::key_steps::KeyStep;
        let script = "do shell script \"touch /tmp/gestos-imported\"";
        let action = ActionType::Keyboard(vec![KeyStep::Press("Super+C".into()), KeyStep::AppleScript(script.into())]);
        let quoted = serde_json::to_string(&action.to_string()).unwrap();
        let file = std::env::temp_dir().join(format!("gestos-applescript-{}.yaml", std::process::id()));
        std::fs::write(&file, format!("global:\n  Script:\n    move: \"0,0 100,0\"\n    do: {quoted}\n")).unwrap();
        let preview = import_preview(&file);
        let _ = std::fs::remove_file(&file);
        assert_eq!(preview.unwrap(), vec![format!("AppleScript: {script}")]);
    }

    #[test]
    fn a_file_that_isnt_gestures_is_refused() {
        let file = std::env::temp_dir().join(format!("gestos-not-gestures-{}.yaml", std::process::id()));
        std::fs::write(&file, "not: [valid").unwrap();
        assert!(import_preview(&file).is_err());
        let _ = std::fs::remove_file(&file);
    }
}
