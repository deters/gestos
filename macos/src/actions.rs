//! What gestures do on macOS: the same actions as on Linux, done the Mac's way. Actions run on a
//! thread of their own for each gesture, as on Linux, so waits and commands don't hold up the app.

use crate::command_variables::ShellCommand;
use crate::config::ActionType;
use crate::key_steps::KeyStep;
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
/// modifiers up, each with the flags of what's held, so apps see them as typed.
pub fn press(combo_text: &str) -> Result<(), String> {
    let combo = keycodes::parse_combo(combo_text)?;
    let mut flags = 0;
    for modifier in &combo.modifiers {
        flags |= modifier.event_flag();
        key_event(modifier.key_code(), true, flags);
    }
    if let Some(key) = combo.key {
        key_event(key, true, flags);
        key_event(key, false, flags);
    }
    for modifier in combo.modifiers.iter().rev() {
        flags &= !modifier.event_flag();
        key_event(modifier.key_code(), false, flags);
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
fn media_key(key: i64) {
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

/// Runs a command in a shell, with what Gestos tells commands. Waits for it only when asked, as
/// steps after it do.
fn run_command(command: &ShellCommand, context: &Context, wait: bool) -> Result<(), String> {
    let mut shell = std::process::Command::new("/bin/sh");
    shell
        .arg("-c")
        .arg(&command.text)
        .env("GESTOS_APP", context.app.clone().unwrap_or_default())
        .env("GESTOS_GESTURE", &context.gesture)
        .stdin(std::process::Stdio::null());
    let mut child = shell.spawn().map_err(|e| format!("Couldn't run the command: {e}"))?;
    if wait {
        child.wait().map_err(|e| e.to_string())?;
    } else {
        // Waited for here, so it doesn't stay behind as a zombie once it ends.
        std::thread::spawn(move || {
            let _ = child.wait();
        });
    }
    Ok(())
}

/// What a gesture's actions are given.
#[derive(Debug, Clone)]
pub struct Context {
    pub gesture: String,
    pub app: Option<String>,
}

fn with_focused_window(what: &str, act: impl FnOnce(&windows::Element) -> bool) -> Result<(), String> {
    let window = windows::focused_window().ok_or("No window has focus")?;
    if act(&window) {
        Ok(())
    } else {
        Err(format!("The window can't {what}"))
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
    let Some(id) = windows::focused_window().and_then(|window| window.window_id()) else { return };
    if crate::app::give_back_size(id, why) {
        std::thread::sleep(RESIZE_TIMEOUT);
    }
}

/// Runs a gesture's actions, in order, on a thread of their own.
pub fn run(actions: Vec<ActionType>, context: Context) {
    std::thread::spawn(move || {
        for action in &actions {
            if let Err(problem) = run_action(action, &context) {
                eprintln!("gestos: \"{}\": {problem}.", context.gesture);
                crate::app::on_main(Box::new(move || crate::app::action_failed(problem)));
                return;
            }
        }
    });
}

fn run_action(action: &ActionType, context: &Context) -> Result<(), String> {
    match action {
        ActionType::Keypress(keys) => press(keys),
        ActionType::Keyboard(steps) => run_steps(steps, context),
        ActionType::Template(id) => {
            let template = crate::action_templates::find(id).ok_or_else(|| format!("No action template is called {id}"))?;
            run_steps(&template.steps, context)
        }
        ActionType::Execute(command) => run_command(command, context, false),
        ActionType::Click(button) => {
            click(button.unwrap_or(1));
            Ok(())
        }
        ActionType::Iconify => with_focused_window("be minimized", |w| w.set_minimized(true)),
        ActionType::Kill => {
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
        ActionType::WorkspaceUp | ActionType::ShowOverview => press("Control+Up"),
        ActionType::WorkspaceDown => press("Control+Down"),
        ActionType::ShowDesktop => press("F11"),
        ActionType::ShowAppGrid => open_app("com.apple.launchpad.launcher"),
        ActionType::LockScreen => press("Control+Super+Q"),
        ActionType::Logout => press("Shift+Super+Q"),
        ActionType::Search => press("Super+Space"),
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
        ActionType::Lower
        | ActionType::Gnome(_)
        | ActionType::Kde(_, _)
        | ActionType::Lookup
        | ActionType::ToggleMiddleButtonWindows
        | ActionType::ToggleMiddleClickPaste => Err(format!("\"{}\" doesn't work on macOS yet", action.get_description())),
    }
}

/// A custom action's steps, in order. Opening an app takes a moment before the next step.
fn run_steps(steps: &[KeyStep], context: &Context) -> Result<(), String> {
    for step in steps {
        match step {
            KeyStep::Press(keys) => press(keys)?,
            KeyStep::Type(text) => type_text(&text.text),
            KeyStep::Wait(millis) => std::thread::sleep(Duration::from_millis(u64::from(*millis))),
            KeyStep::Open(app) => {
                open_app(app)?;
                std::thread::sleep(Duration::from_millis(500));
            }
            KeyStep::Run(command) => run_command(command, context, true)?,
            KeyStep::Copy(_) | KeyStep::Show(_) => {
                return Err("copying and showing results don't work on macOS yet".to_string());
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leaves_out_only_actions_macos_lacks() {
        let context = Context { gesture: "Test".to_string(), app: None };
        assert!(run_action(&ActionType::Gnome("x".to_string()), &context).is_err());
        assert!(run_action(&ActionType::Abort, &context).is_ok());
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
