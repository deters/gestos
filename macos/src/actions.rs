//! What gestures do on macOS: the same actions as on Linux, done the Mac's way. Actions run on a
//! thread of their own for each gesture, as on Linux, so waits and commands don't hold up the app.

use crate::command_variables::{CommandContext, Copied, ShellCommand, TypedText};
use crate::config::ActionType;
use crate::key_steps::{CopyKind, CopyWait, KeyStep};
use crate::keycodes;
use crate::windows;
use objc2::msg_send;
use objc2::rc::Retained;
use objc2_app_kit::{NSEvent, NSEventModifierFlags, NSEventType, NSWorkspace, NSWorkspaceOpenConfiguration};
use objc2_foundation::{NSPoint, NSString, NSURL};
use std::ffi::c_void;
use std::ptr;
use std::time::Duration;

type CGEventRef = *mut c_void;

#[repr(C)]
#[derive(Clone, Copy)]
struct CGPoint {
    x: f64,
    y: f64,
}

/// Keys and clicks go in where the hardware's do, so the system's own shortcuts, like those of
/// Mission Control, see them too.
const HID_TAP: u32 = 0;
const LEFT_DOWN: u32 = 1;
const LEFT_UP: u32 = 2;
const RIGHT_DOWN: u32 = 3;
const RIGHT_UP: u32 = 4;
const OTHER_DOWN: u32 = 25;
const OTHER_UP: u32 = 26;
const KEY_PAUSE: Duration = Duration::from_millis(8);

// The media keys' codes, as the keyboard's own keys send them.
const SOUND_UP: i64 = 0;
const SOUND_DOWN: i64 = 1;
const MUTE: i64 = 7;
const PLAY: i64 = 16;
const NEXT: i64 = 17;
const PREVIOUS: i64 = 18;

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGEventCreateKeyboardEvent(source: *const c_void, key: u16, down: bool) -> CGEventRef;
    fn CGEventCreateMouseEvent(source: *const c_void, kind: u32, at: CGPoint, button: u32) -> CGEventRef;
    fn CGEventCreate(source: *const c_void) -> CGEventRef;
    fn CGEventGetLocation(event: CGEventRef) -> CGPoint;
    fn CGEventSetFlags(event: CGEventRef, flags: u64);
    fn CGEventSetIntegerValueField(event: CGEventRef, field: u32, value: i64);
    fn CGEventKeyboardSetUnicodeString(event: CGEventRef, length: usize, text: *const u16);
    fn CGEventPost(tap: u32, event: CGEventRef);
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFRelease(cf: *const c_void);
}

fn post(event: CGEventRef) {
    if event.is_null() {
        return;
    }
    unsafe {
        CGEventPost(HID_TAP, event);
        CFRelease(event);
    }
    std::thread::sleep(KEY_PAUSE);
}

/// Presses keys together, like `Control+Shift+T`: the modifiers down, the key, then the
/// modifiers up, each with the flags of what's held, so apps see them as typed. Fn is only a flag
/// on the others: pressed on its own, it can show the emoji or start dictation.
pub fn press(combo_text: &str) -> Result<(), String> {
    let combo = keycodes::parse_combo(combo_text)?;
    let mut flags = 0;
    for modifier in &combo.modifiers {
        flags |= modifier.event_flag();
        if *modifier != keycodes::Modifier::Function {
            key_event(modifier.key_code(), true, flags);
        }
    }
    if let Some(key) = combo.key {
        let flags = flags | keycodes::key_flags(key);
        key_event(key, true, flags);
        key_event(key, false, flags);
    }
    for modifier in combo.modifiers.iter().rev() {
        flags &= !modifier.event_flag();
        if *modifier != keycodes::Modifier::Function {
            key_event(modifier.key_code(), false, flags);
        }
    }
    Ok(())
}

fn key_event(key: u16, down: bool, flags: u64) {
    unsafe {
        let event = CGEventCreateKeyboardEvent(ptr::null(), key, down);
        if !event.is_null() {
            CGEventSetFlags(event, flags);
        }
        post(event);
    }
}

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    /// Private, as macOS has no public way to show Mission Control and the like: what the Dock is
    /// told by the keys that show them.
    fn CoreDockSendNotification(notification: *const c_void, unknown: i32);
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFStringCreateWithCString(alloc: *const c_void, text: *const std::ffi::c_char, encoding: u32) -> *const c_void;
}

/// Has the Dock show Mission Control, an app's windows, the desktop, or Launchpad.
fn dock(notification: &str) -> Result<(), String> {
    let name = std::ffi::CString::new(notification).map_err(|e| e.to_string())?;
    unsafe {
        let name = CFStringCreateWithCString(ptr::null(), name.as_ptr(), 0x0800_0100);
        if name.is_null() {
            return Err("The Dock couldn't be told".to_string());
        }
        CoreDockSendNotification(name, 0);
        CFRelease(name);
    }
    Ok(())
}

/// Types text, whatever the keyboard layout, as each character is sent as itself.
fn type_text(text: &str) {
    for c in text.chars() {
        let mut units = [0u16; 2];
        let units = c.encode_utf16(&mut units);
        for down in [true, false] {
            unsafe {
                let event = CGEventCreateKeyboardEvent(ptr::null(), 0, down);
                if !event.is_null() {
                    CGEventSetFlags(event, 0);
                    CGEventKeyboardSetUnicodeString(event, units.len(), units.as_ptr());
                }
                post(event);
            }
        }
    }
}

/// A media key, like the volume keys on a Mac's keyboard.
pub(crate) fn media_key(key: i64) {
    for down in [true, false] {
        let state: i64 = if down { 0xA } else { 0xB };
        let event = NSEvent::otherEventWithType_location_modifierFlags_timestamp_windowNumber_context_subtype_data1_data2(
            NSEventType::SystemDefined,
            NSPoint::new(0.0, 0.0),
            NSEventModifierFlags::from_bits_retain((state as usize) << 8),
            0.0,
            0,
            None,
            8,
            ((key << 16) | (state << 8)) as isize,
            -1,
        );
        let Some(event) = event else { continue };
        let cg_event: *mut c_void = unsafe { msg_send![&*event, CGEvent] };
        if !cg_event.is_null() {
            unsafe { CGEventPost(HID_TAP, cg_event) };
        }
        std::thread::sleep(KEY_PAUSE);
    }
}

/// Clicks where the pointer is: 1 is the left button, 2 the middle one, 3 the right one.
fn click(button: i32) {
    let at = unsafe {
        let here = CGEventCreate(ptr::null());
        let at = CGEventGetLocation(here);
        CFRelease(here);
        at
    };
    let (down, up, number) = match button {
        2 => (OTHER_DOWN, OTHER_UP, 2),
        3 => (RIGHT_DOWN, RIGHT_UP, 1),
        _ => (LEFT_DOWN, LEFT_UP, 0),
    };
    for kind in [down, up] {
        unsafe {
            let event = CGEventCreateMouseEvent(ptr::null(), kind, at, number);
            if !event.is_null() {
                // So the mouse tap lets a right click through.
                CGEventSetIntegerValueField(event, crate::mouse::SOURCE_USER_DATA, crate::mouse::OWN_EVENT);
            }
            post(event);
        }
    }
}

/// Opens an app, or brings it to the front, by its bundle ID, like `com.apple.Terminal`.
fn open_app(bundle_id: &str) -> Result<(), String> {
    let workspace = NSWorkspace::sharedWorkspace();
    let url = workspace
        .URLForApplicationWithBundleIdentifier(&NSString::from_str(bundle_id))
        .ok_or_else(|| format!("No app is installed with the ID {bundle_id}"))?;
    open_app_at(&url);
    Ok(())
}

fn open_app_at(url: &NSURL) {
    let configuration = NSWorkspaceOpenConfiguration::configuration();
    NSWorkspace::sharedWorkspace().openApplicationAtURL_configuration_completionHandler(url, &configuration, None);
}

/// Opens the app that opens addresses like this one, such as the browser for `https:`.
fn open_app_for(address: &str) -> Result<(), String> {
    let url = NSURL::URLWithString(&NSString::from_str(address)).ok_or("Not an address")?;
    let app = NSWorkspace::sharedWorkspace()
        .URLForApplicationToOpenURL(&url)
        .ok_or_else(|| format!("No app opens {address}"))?;
    open_app_at(&app);
    Ok(())
}

fn open_path(path: &str) {
    let url: Retained<NSURL> = NSURL::fileURLWithPath(&NSString::from_str(path));
    NSWorkspace::sharedWorkspace().openURL(&url);
}

/// Opens a folder in Finder. An app, or another package that Finder shows as one file, is a
/// folder too, but opening it would run the app, so it's refused: a gestures file from someone
/// else could name one, and only commands and scripts are shown before it's imported. A symlink
/// is followed first, so it can't point at one.
fn open_folder(location: &str) -> Result<(), String> {
    let folder = std::fs::canonicalize(location)
        .map_err(|_| format!("The folder \u{201c}{location}\u{201d} isn\u{2019}t there anymore"))?;
    let path = folder.to_string_lossy();
    if NSWorkspace::sharedWorkspace().isFilePackageAtPath(&NSString::from_str(&path)) {
        return Err(format!("\u{201c}{location}\u{201d} is an app or a package, not a folder"));
    }
    open_path(&path);
    Ok(())
}

// How long a copy made for a command is waited for, and how often it's looked at meanwhile, as on
// Linux.
const COPY_TIMEOUT: Duration = Duration::from_secs(1);
const COPY_POLL: Duration = Duration::from_millis(30);
// How many of the last lines a command printed, or wrote as errors, are kept and shown, as on
// Linux: as much of each printed line as fits a line of the message, and a few words of each error.
const KEPT_OUTPUT_LINES: usize = 1000;
const KEPT_ERROR_LINES: usize = 20;
const SHOWN_OUTPUT_LINES: usize = 24;
const SHOWN_OUTPUT_CHARS: usize = SHOWN_OUTPUT_LINES * 100;
const SHOWN_ERROR_LINES: usize = 3;
const SHOWN_ERROR_CHARS: usize = 300;
// How long the last of a command's output is waited for once it ended. An app it started can keep
// writing to it for as long as it runs.
const OUTPUT_WAIT: Duration = Duration::from_millis(200);

fn pasteboard() -> Retained<objc2_app_kit::NSPasteboard> {
    objc2_app_kit::NSPasteboard::generalPasteboard()
}

/// What's copied and selected: the text copied, the text selected where the keyboard is, and the
/// files copied, as a list of URIs.
fn copied() -> Copied {
    let board = pasteboard();
    let clipboard = unsafe { board.stringForType(objc2_app_kit::NSPasteboardTypeString) }.map(|text| text.to_string()).unwrap_or_default();
    let mut uri_list = String::new();
    if let Some(items) = board.pasteboardItems() {
        for item in items.iter() {
            if let Some(uri) = unsafe { item.stringForType(objc2_app_kit::NSPasteboardTypeFileURL) } {
                uri_list.push_str(&uri.to_string());
                uri_list.push('\n');
            }
        }
    }
    Copied { clipboard, selection: windows::selected_text(), uri_list }
}

/// Clears what's copied, before a copy made for a command, which can then tell when the copy is
/// there.
fn clear_copied() {
    pasteboard().clearContents();
}

/// How long an app gets to read what's copied once it's told to paste, before a step after that can
/// copy something else.
const PASTE_TIME: Duration = Duration::from_millis(200);

/// Pastes what's copied, whatever it is. Right after a copy, once something is there.
fn paste(after_copy: CopyWait) -> Result<(), String> {
    let missing = match after_copy {
        CopyWait::Nothing => None,
        CopyWait::Anything => Some("Nothing was copied"),
        CopyWait::Kind(CopyKind::Files) => Some("No files were selected"),
        CopyWait::Kind(CopyKind::Text) => Some("No text was selected"),
    };
    if let Some(missing) = missing {
        let deadline = std::time::Instant::now() + COPY_TIMEOUT;
        while pasteboard().pasteboardItems().map_or(true, |items| items.is_empty()) {
            if std::time::Instant::now() >= deadline {
                return Err(missing.to_string());
            }
            std::thread::sleep(COPY_POLL);
        }
    }
    press("Super+V")?;
    std::thread::sleep(PASTE_TIME);
    Ok(())
}

/// What's copied, for a command that uses it, or why it can't be had. Right after a copy, it's
/// what that copy put there, once it's there.
fn copied_for(after_copy: CopyWait) -> Result<Copied, String> {
    let deadline = std::time::Instant::now() + COPY_TIMEOUT;
    loop {
        let copied = copied();
        let has_files = !crate::command_variables::uris(&copied.uri_list).is_empty();
        let (arrived, missing) = match after_copy {
            CopyWait::Nothing => (true, ""),
            CopyWait::Anything => (!copied.clipboard.is_empty() || has_files, "Nothing was copied"),
            CopyWait::Kind(CopyKind::Files) => (has_files, "No files were selected"),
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

fn command_context(context: &Context) -> CommandContext {
    CommandContext { gesture: context.gesture.clone(), app: context.app.clone() }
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

/// The last `count` lines that aren't empty, together, cut short at the end past `max_chars`.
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

/// What starts each line a command printed, in the log, so the debugging report can leave them
/// out.
pub const PRINTED_MARK: &str = "  | ";

/// The last lines read from a command's output, as it writes them, each passed on to the log,
/// marked.
struct KeptOutput {
    lines: std::sync::Arc<std::sync::Mutex<std::collections::VecDeque<String>>>,
    ended: std::sync::mpsc::Receiver<()>,
}

impl KeptOutput {
    fn read(pipe: impl std::io::Read + Send + 'static, keep: usize) -> Self {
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
                println!("{PRINTED_MARK}{line}");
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

/// Runs a command, as the Linux app does: in sh, or with the program its first line names, which
/// reads it as a script, given here on its input. With the variables, it's given what's copied,
/// once a copy made right before it is there, and the copied files as its arguments. Gives what it
/// printed, without the empty lines it ends with, or why it failed.
fn run_command(shell_command: &ShellCommand, context: &Context, after_copy: CopyWait) -> Result<String, String> {
    use std::process::{Command, Stdio};
    let cmd = shell_command.text.as_str();
    let interpreter = shell_command.interpreter();
    let name = interpreter.as_ref().map_or_else(|| crate::config::short_command(cmd), |i| i.name().to_string());
    let mut command = match &interpreter {
        Some(interpreter) => {
            let mut command = Command::new(&interpreter.program);
            command.args(&interpreter.argument).arg("/dev/stdin");
            command
        }
        None => {
            let mut command = Command::new("/bin/sh");
            command.arg("-c").arg(cmd);
            command
        }
    };
    command
        .env("GESTOS_APP", context.app.clone().unwrap_or_default())
        .env("GESTOS_GESTURE", &context.gesture);
    if shell_command.variables {
        let copied = copied_for(after_copy)?;
        // The copied files are its arguments, after the name sh -c gives itself.
        if interpreter.is_none() {
            command.arg("gestos");
        }
        command.args(crate::command_variables::file_paths(&crate::command_variables::uris(&copied.uri_list)));
        for (variable, value) in crate::command_variables::variables(&command_context(context), &copied) {
            if crate::command_variables::too_big(variable, &value) {
                return Err(format!("What's copied is too big to give to {name}"));
            }
            command.env(variable, value);
        }
    }
    command
        .stdin(if interpreter.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => format!("{name} isn't installed"),
        _ => format!("{name} couldn't start: {e}"),
    })?;
    if let Some(mut input) = child.stdin.take() {
        use std::io::Write;
        let script = cmd.to_string();
        std::thread::spawn(move || {
            let _ = input.write_all(script.as_bytes());
        });
    }
    let printed = child.stdout.take().map(|pipe| KeptOutput::read(pipe, KEPT_OUTPUT_LINES));
    let errors = child.stderr.take().map(|pipe| KeptOutput::read(pipe, KEPT_ERROR_LINES));
    let status = child.wait();
    let printed = printed.map(KeptOutput::finish).unwrap_or_default();
    let errors = errors.map(KeptOutput::finish).and_then(|lines| shown_lines(&lines, SHOWN_ERROR_LINES, SHOWN_ERROR_CHARS));
    match status {
        Ok(status) if status.success() => Ok(printed.join("\n").trim_end_matches(['\n', ' ', '\t']).to_string()),
        // sh -c says 127 when it can't find the program.
        Ok(status) if status.code() == Some(127) && interpreter.is_none() => Err(format!("{name} isn't installed")),
        Ok(_) if errors.is_some() => Err(errors.unwrap_or_default()),
        Ok(status) => Err(match status.code() {
            Some(code) => format!("{name} failed with code {code}"),
            None => format!("{name} was stopped"),
        }),
        Err(e) => Err(format!("{name} couldn't start: {e}")),
    }
}

/// Text for a step to type, with its variables filled in: what's copied, if it uses that, and what
/// the command before it printed.
fn filled_text(typed: &TypedText, context: &Context, after_copy: CopyWait, result: &str) -> Result<String, String> {
    let copied = if typed.reads_copied() { copied_for(after_copy)? } else { Copied::default() };
    let filled = typed.filled(&crate::command_variables::typed_variables(&command_context(context), &copied, result));
    if filled.chars().count() > crate::key_steps::MAX_TYPED_CHARS {
        return Err("The text to type is too long".to_string());
    }
    Ok(filled)
}

/// What a gesture's actions are given.
#[derive(Debug, Clone)]
pub struct Context {
    pub gesture: String,
    pub app: Option<String>,
    /// The window under the pointer just made active for the gesture, by its number, which its
    /// actions wait for to have the keyboard.
    pub activated: Option<windows::WindowId>,
}

/// How long actions wait for the window made active for them to have the keyboard.
const ACTIVATE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(1);

fn with_focused_window(what: &str, act: impl FnOnce(&windows::Element) -> bool + Send) -> Result<(), String> {
    match windows::with_focused_window(act) {
        None => Err("No window has focus".to_string()),
        Some(true) => Ok(()),
        Some(false) => Err(format!("The window can't {what}")),
    }
}

fn press_window_button(button: &str, what: &str) -> Result<(), String> {
    with_focused_window(what, |window| window.child(button).is_some_and(|button| button.press()))
}

/// How long a window gets to take its own size back before it's closed, made full screen or
/// zoomed anyway, as the extension's `RESIZE_TIMEOUT_MS`.
const RESIZE_TIMEOUT: Duration = Duration::from_millis(500);

/// A tiled window gets its own size back first, and its app a moment to take it, so the app
/// saves that size and not the tile's, as GNOME does before closing or maximizing a window.
fn give_back_size(why: crate::tiling::Before) {
    let Some(id) = windows::with_focused_window(|window| window.window_id()).flatten() else { return };
    if crate::app::give_back_size(id, why) {
        std::thread::sleep(RESIZE_TIMEOUT);
    }
}

/// Runs a gesture's actions, in order, on a thread of their own.
pub fn run(actions: Vec<ActionType>, context: Context) {
    std::thread::spawn(move || {
        // macOS gives an app the keyboard a moment after it's asked to, and after its window is
        // raised in front: keys pressed before would go to the app that had it. So the actions
        // wait for the window to be the focused one, as Accessibility says, which keys follow.
        if let Some(id) = context.activated {
            let asked = std::time::Instant::now();
            loop {
                if windows::focused_window().and_then(|window| window.window_id()) == Some(id) {
                    break;
                }
                if asked.elapsed() > ACTIVATE_TIMEOUT {
                    println!("gestos: The window under the pointer didn't get the keyboard in time; the actions run anyway.");
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        }
        for action in &actions {
            if let Err(problem) = run_action(action, &context) {
                eprintln!("gestos: \"{}\": {problem}.", context.gesture);
                crate::app::on_main(Box::new(move || crate::app::action_failed(problem)));
                return;
            }
        }
    });
}

/// Experimental: runs the steps of a level the mouse adjusts, in order, on a thread of its own,
/// as the mouse tap that asks must answer at once.
pub fn slider_steps(target: crate::slider::SliderTarget, steps: i32) {
    use crate::slider::SliderTarget;
    use std::sync::mpsc::Sender;
    static STEPS: std::sync::Mutex<Option<Sender<(SliderTarget, i32)>>> = std::sync::Mutex::new(None);
    if steps == 0 {
        return;
    }
    let Ok(mut sender) = STEPS.lock() else { return };
    let sender = sender.get_or_insert_with(|| {
        let (sender, receiver) = std::sync::mpsc::channel::<(SliderTarget, i32)>();
        std::thread::spawn(move || {
            for (target, steps) in receiver {
                let action = match (target, steps > 0) {
                    (SliderTarget::Volume, true) => ActionType::VolumeUp,
                    (SliderTarget::Volume, false) => ActionType::VolumeDown,
                    (SliderTarget::Brightness, true) => ActionType::Mac("brightness-up".to_string()),
                    (SliderTarget::Brightness, false) => ActionType::Mac("brightness-down".to_string()),
                };
                let context = Context { gesture: target.name().to_string(), app: None, activated: None };
                for _ in 0..steps.unsigned_abs().min(20) {
                    if let Err(problem) = run_action(&action, &context) {
                        eprintln!("gestos: Couldn't adjust the {}: {problem}.", target.key());
                        break;
                    }
                }
            }
        });
        sender
    });
    let _ = sender.send((target, steps));
}

fn run_action(action: &ActionType, context: &Context) -> Result<(), String> {
    match action {
        // The gesture opens the wheel itself, and runs the action picked in it. A wheel's slot that
        // opens another wheel opens it in its place.
        ActionType::OpenActionWheel(_) => Err("An action wheel opens only from a gesture".to_string()),
        ActionType::WheelSlider(target) => {
            println!("gestos: The wheel adjusts the {} until it rests or a button is clicked.", target.key());
            crate::mouse::start_wheel_slider(*target);
            Ok(())
        }
        ActionType::Keypress(keys) => press(keys),
        ActionType::Keyboard(steps) => run_steps(steps, context),
        ActionType::Template(id) => {
            let template = crate::action_templates::find(id).ok_or_else(|| format!("No action template is called {id}"))?;
            run_steps(&template.steps, context)
        }
        // On a thread of its own, as a command can run for as long as it likes, like an app it
        // opens, while what it says when it fails is still shown.
        ActionType::Execute(command) => {
            let (command, context) = (command.clone(), context.clone());
            std::thread::spawn(move || {
                if let Err(problem) = run_command(&command, &context, CopyWait::Nothing) {
                    crate::app::on_main(Box::new(move || crate::app::action_failed(problem)));
                }
            });
            Ok(())
        }
        ActionType::Click(button) => {
            click(button.unwrap_or(1));
            Ok(())
        }
        ActionType::Iconify => with_focused_window("be minimized", |w| w.set_minimized(true)),
        ActionType::Kill => {
            // An app that doesn't answer can't close its window, so it's offered to force it to
            // quit, as GNOME does.
            if let Some(pid) = windows::front_app_not_responding() {
                println!("gestos: The app in front isn't responding; offering to force it to quit.");
                crate::app::on_main(Box::new(move || crate::app::offer_force_quit(pid)));
                return Ok(());
            }
            give_back_size(crate::tiling::Before::Close);
            let closed = press_window_button("AXCloseButton", "be closed");
            crate::app::rejoin_later();
            closed
        }
        ActionType::Maximize | ActionType::Restore | ActionType::ToggleMaximized => {
            give_back_size(crate::tiling::Before::Zoom);
            press_window_button("AXZoomButton", "be zoomed")
        }
        ActionType::ToggleFullscreen => {
            give_back_size(crate::tiling::Before::FullScreen);
            with_focused_window("go full screen", |w| w.set_full_screen(!w.is_full_screen()))
        }
        ActionType::Raise => with_focused_window("be raised", |w| w.raise()),
        // Mission Control's own shortcuts, as macOS sets them.
        ActionType::WorkspaceLeft => press("Control+Left"),
        ActionType::WorkspaceRight => press("Control+Right"),
        // Asked of the Dock, which shows them, as their shortcuts can be changed or turned off.
        ActionType::WorkspaceUp | ActionType::ShowOverview => dock("com.apple.expose.awake"),
        ActionType::WorkspaceDown => dock("com.apple.expose.front.awake"),
        ActionType::ShowDesktop => dock("com.apple.showdesktop.awake"),
        ActionType::ShowAppGrid => dock("com.apple.launchpad.toggle"),
        ActionType::LockScreen => press("Control+Super+Q"),
        ActionType::Logout => press("Shift+Super+Q"),
        ActionType::Search => press("Super+Space"),
        // macOS's own "Look up & data detectors" shortcut, which shows the dictionary and more for
        // the word selected or under the pointer.
        ActionType::Lookup => press("Control+Super+D"),
        ActionType::Screenshot => press("Shift+Super+3"),
        ActionType::ScreenshotArea => press("Shift+Super+4"),
        ActionType::ScreenshotWindow => press("Shift+Super+5"),
        ActionType::Terminal => open_app("com.apple.Terminal"),
        ActionType::Calculator => open_app("com.apple.calculator"),
        ActionType::ControlCenter => open_app("com.apple.systempreferences"),
        ActionType::Www => open_app_for("https://example.com"),
        ActionType::Email => open_app_for("mailto:"),
        ActionType::Home => {
            open_path(&std::env::var("HOME").unwrap_or_default());
            Ok(())
        }
        ActionType::OpenFolder(location) if location.is_empty() => Err("No folder was chosen for this gesture".to_string()),
        ActionType::OpenFolder(location) if !std::path::Path::new(location).is_dir() => {
            Err(format!("The folder \u{201c}{location}\u{201d} isn\u{2019}t there anymore"))
        }
        ActionType::OpenFolder(location) => open_folder(location),
        ActionType::VolumeUp => Ok(media_key(SOUND_UP)),
        ActionType::VolumeDown => Ok(media_key(SOUND_DOWN)),
        ActionType::VolumeMute => Ok(media_key(MUTE)),
        ActionType::MediaPlay => Ok(media_key(PLAY)),
        ActionType::MediaNext => Ok(media_key(NEXT)),
        ActionType::MediaPrev => Ok(media_key(PREVIOUS)),
        ActionType::ToggleTileWindows => {
            crate::app::on_main(Box::new(crate::app::toggle));
            Ok(())
        }
        ActionType::Abort => Ok(()),
        ActionType::Mac(key) => crate::mac_actions::run(key),
        ActionType::Lower
        | ActionType::Gnome(_)
        | ActionType::Kde(_, _)
        | ActionType::ToggleMiddleButtonWindows
        | ActionType::ToggleMiddleClickPaste => Err(format!("\"{}\" doesn't work on macOS yet", action.get_description())),
    }
}

/// A custom action's steps, in order, as the Linux app runs them. Opening an app takes a moment
/// before the next step. A shortcut that copies for a step after it, and a copy step, clear what
/// was copied first, so the step after gets what they copy. What a command prints is kept for a
/// step that shows it or types it. A step that fails stops the rest, which may count on it.
fn run_steps(steps: &[KeyStep], context: &Context) -> Result<(), String> {
    // A step can do an action that has steps of its own, which could do the first one again.
    thread_local!(static DEPTH: std::cell::Cell<u32> = const { std::cell::Cell::new(0) });
    if DEPTH.get() >= MAX_NESTED_STEPS {
        return Err("The steps of this action do the action itself".to_string());
    }
    DEPTH.set(DEPTH.get() + 1);
    let done = run_each_step(steps, context);
    DEPTH.set(DEPTH.get() - 1);
    done
}

/// How deep steps can do actions that have steps of their own.
const MAX_NESTED_STEPS: u32 = 5;

fn run_each_step(steps: &[KeyStep], context: &Context) -> Result<(), String> {
    let copies = crate::key_steps::copies_for_commands(steps);
    let mut just_copied = CopyWait::Nothing;
    let mut printed: Option<String> = None;
    for (i, step) in steps.iter().enumerate() {
        match step {
            KeyStep::Press(keys) if copies.contains(&i) => {
                clear_copied();
                press(keys)?;
                just_copied = CopyWait::Anything;
            }
            KeyStep::Press(keys) => press(keys)?,
            // Command-C copies everywhere on macOS.
            KeyStep::Copy(kind) => {
                clear_copied();
                press("Super+C")?;
                just_copied = CopyWait::Kind(*kind);
            }
            KeyStep::Paste => paste(std::mem::replace(&mut just_copied, CopyWait::Nothing))?,
            KeyStep::Type(text) if text.variables => {
                let after_copy = std::mem::replace(&mut just_copied, CopyWait::Nothing);
                type_text(&filled_text(text, context, after_copy, printed.as_deref().unwrap_or_default())?);
            }
            KeyStep::Type(text) => type_text(&text.text),
            KeyStep::Wait(millis) => std::thread::sleep(Duration::from_millis(u64::from(*millis))),
            KeyStep::Open(app) => {
                open_app(app)?;
                std::thread::sleep(Duration::from_millis(500));
            }
            KeyStep::Run(command) => {
                let after_copy = std::mem::replace(&mut just_copied, CopyWait::Nothing);
                printed = Some(run_command(command, context, after_copy)?);
            }
            // Its result is kept as what a command prints, for a step that shows it or types it.
            KeyStep::AppleScript(script) => printed = Some(run_applescript(script)?),
            KeyStep::Action(text) => match crate::key_steps::step_for_action(text) {
                Some(KeyStep::Action(text)) => {
                    let action = ActionType::from_string(&text).ok_or_else(|| format!("\"{text}\" isn't an action"))?;
                    run_action(&action, context)?;
                }
                _ => return Err(format!("\"{text}\" can't be a step")),
            },
            // A command that printed nothing has nothing to show.
            KeyStep::Show(seconds) => {
                if let Some(text) = printed.as_deref().and_then(|text| {
                    let lines: Vec<String> = text.lines().map(str::to_string).collect();
                    shown_lines(&lines, SHOWN_OUTPUT_LINES, SHOWN_OUTPUT_CHARS)
                }) {
                    let seconds = *seconds;
                    crate::app::on_main(Box::new(move || crate::app::show_printed(text, seconds)));
                }
            }
        }
    }
    Ok(())
}

/// Runs an AppleScript with the system's own AppleScript, on the main thread, where it must run,
/// and waits for it. Gives its result as text, or what went wrong. The first time a script tells
/// an app what to do, macOS asks whether Gestos may control that app.
fn run_applescript(script: &str) -> Result<String, String> {
    let (sender, receiver) = std::sync::mpsc::channel();
    let script = script.to_string();
    crate::app::on_main(Box::new(move || {
        let _ = sender.send(applescript_now(&script));
    }));
    receiver.recv().map_err(|_| "The AppleScript didn't run".to_string())?
}

fn applescript_now(script: &str) -> Result<String, String> {
    use objc2::runtime::AnyObject;
    use objc2::AllocAnyThread;
    use objc2_foundation::{NSAppleEventDescriptor, NSAppleScript, NSAppleScriptErrorMessage, NSDictionary};
    let source = NSString::from_str(script);
    let compiled = NSAppleScript::initWithSource(NSAppleScript::alloc(), &source)
        .ok_or_else(|| "The AppleScript couldn't be read".to_string())?;
    let mut error: *mut NSDictionary<NSString, AnyObject> = ptr::null_mut();
    // Sent directly, as the binding takes a result for granted, which a script that fails lacks.
    let result: Option<Retained<NSAppleEventDescriptor>> =
        unsafe { msg_send![&*compiled, executeAndReturnError: &mut error] };
    if let Some(result) = result {
        return Ok(result.stringValue().map(|text| text.to_string()).unwrap_or_default());
    }
    let message = unsafe { error.as_ref() }
        .and_then(|error| error.objectForKey(unsafe { NSAppleScriptErrorMessage }))
        .and_then(|message| message.downcast::<NSString>().ok())
        .map(|message| message.to_string());
    Err(message.unwrap_or_else(|| "The AppleScript failed".to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_applescript_gives_its_result_or_what_went_wrong() {
        assert_eq!(applescript_now("return \"Hi\" & \" there\"").unwrap(), "Hi there");
        assert!(!applescript_now("error \"It broke\"").unwrap_err().is_empty());
        assert!(applescript_now("this is not applescript").is_err());
    }

    #[test]
    fn leaves_out_only_actions_macos_lacks() {
        let context = Context { gesture: "Test".to_string(), app: None, activated: None };
        assert!(run_action(&ActionType::Gnome("x".to_string()), &context).is_err());
        assert!(run_action(&ActionType::Abort, &context).is_ok());
    }

    fn context() -> Context {
        Context { gesture: "Test".to_string(), app: Some("com.apple.Safari".to_string()), activated: None }
    }

    #[test]
    fn a_command_gives_what_it_printed_without_the_empty_lines_it_ends_with() {
        let printed = run_command(&ShellCommand::new("echo one; echo; echo two; echo", false), &context(), CopyWait::Nothing);
        assert_eq!(printed.unwrap(), "one\n\ntwo");
    }

    #[test]
    fn a_command_is_told_its_gesture_and_app() {
        let printed = run_command(&ShellCommand::new("echo \"$GESTOS_GESTURE in $GESTOS_APP\"", false), &context(), CopyWait::Nothing);
        assert_eq!(printed.unwrap(), "Test in com.apple.Safari");
    }

    #[test]
    fn a_command_that_fails_says_why() {
        let missing = run_command(&ShellCommand::new("no-such-program-gestos", false), &context(), CopyWait::Nothing);
        assert_eq!(missing.unwrap_err(), "no-such-program-gestos isn't installed");
        let said = run_command(&ShellCommand::new("echo 'It broke' >&2; exit 3", false), &context(), CopyWait::Nothing);
        assert_eq!(said.unwrap_err(), "It broke");
        let silent = run_command(&ShellCommand::new("exit 4", false), &context(), CopyWait::Nothing);
        assert!(silent.unwrap_err().ends_with("failed with code 4"));
    }

    #[test]
    fn a_script_runs_with_the_program_its_first_line_names() {
        let script = ShellCommand::new("#!/bin/zsh\nprint -r -- ${ZSH_VERSION:+zsh}", false);
        assert_eq!(run_command(&script, &context(), CopyWait::Nothing).unwrap(), "zsh");
    }

    #[test]
    fn colors_are_left_out_and_long_output_is_cut_short() {
        assert_eq!(without_colors("\u{1b}[31mred\u{1b}[0m"), "red");
        let lines: Vec<String> = (0..30).map(|n| n.to_string()).collect();
        assert_eq!(shown_lines(&lines, 2, 100).unwrap(), "28\n29");
        assert!(shown_lines(&[" ".to_string()], 2, 100).is_none());
    }

    #[test]
    fn command_c_copies_on_macos_as_control_c_does_on_linux() {
        assert!(crate::key_steps::is_copy_shortcut("Super+C"));
        assert!(crate::key_steps::is_copy_shortcut("Control+C"));
    }

    #[test]
    fn refuses_keys_it_doesnt_know_before_pressing_any() {
        assert!(press("Control+Banana").is_err());
    }

    #[test]
    fn every_mac_shortcut_it_uses_is_known() {
        for keys in ["Control+Left", "Control+Right", "Control+Up", "Control+Down", "F11", "Control+Super+Q", "Shift+Super+Q", "Super+Space", "Shift+Super+3", "Shift+Super+4", "Shift+Super+5"] {
            assert!(keycodes::parse_combo(keys).is_ok(), "{keys}");
        }
    }
}
