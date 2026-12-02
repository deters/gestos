//! The right mouse button, caught with an event tap on a thread of its own: held and moved, it
//! draws a gesture; pressed and let go, it's a right click as before. Only mouse events are
//! tapped, so Gestos never sees what's typed, as `gestos-input` promises on Linux. The modifiers
//! held while drawing come with the mouse events.
//!
//! The tap has to answer at once, or macOS switches it off, so this thread only follows the path.
//! What it means is worked out on the main thread, which it's handed to.

use crate::gesture::GestureRecognizer;
use crate::modifiers::Modifiers;
use crate::protractor::Point2D;
use std::ffi::c_void;
use std::ptr;
use std::sync::atomic::{AtomicPtr, Ordering};
use std::sync::Mutex;

type CGEventRef = *mut c_void;
type CFMachPortRef = *mut c_void;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct CGPoint {
    x: f64,
    y: f64,
}

const SESSION_TAP: u32 = 1;
const HEAD_INSERT: u32 = 0;
const TAP_DEFAULT: u32 = 0;
const RIGHT_MOUSE_DOWN: u32 = 3;
const RIGHT_MOUSE_UP: u32 = 4;
const RIGHT_MOUSE_DRAGGED: u32 = 7;
const TAP_DISABLED_BY_TIMEOUT: u32 = 0xFFFF_FFFE;
const TAP_DISABLED_BY_USER_INPUT: u32 = 0xFFFF_FFFF;
const RIGHT_BUTTON: u32 = 1;
pub const SOURCE_USER_DATA: u32 = 42;
const CLICK_STATE: u32 = 1;
/// Marks the clicks Gestos sends on, so the tap lets them through.
pub const OWN_EVENT: i64 = 0x4753_5453;

const FLAG_SHIFT: u64 = 1 << 17;
const FLAG_CONTROL: u64 = 1 << 18;
const FLAG_OPTION: u64 = 1 << 19;
const FLAG_COMMAND: u64 = 1 << 20;

/// Points closer than this to the last one add nothing, as on Linux, in screen points.
const SAMPLE_DISTANCE: f64 = 3.0;
/// A path shorter than this is a click that moved a little.
const MIN_PATH_LENGTH: f64 = 20.0;

type TapCallback = extern "C" fn(*mut c_void, u32, CGEventRef, *mut c_void) -> CGEventRef;

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGEventTapCreate(
        tap: u32,
        place: u32,
        options: u32,
        events: u64,
        callback: TapCallback,
        user_info: *mut c_void,
    ) -> CFMachPortRef;
    fn CGEventTapEnable(tap: CFMachPortRef, enable: bool);
    fn CGEventGetLocation(event: CGEventRef) -> CGPoint;
    fn CGEventGetFlags(event: CGEventRef) -> u64;
    fn CGEventGetIntegerValueField(event: CGEventRef, field: u32) -> i64;
    fn CGEventSetIntegerValueField(event: CGEventRef, field: u32, value: i64);
    fn CGEventCreateMouseEvent(source: *const c_void, kind: u32, at: CGPoint, button: u32) -> CGEventRef;
    fn CGEventSetFlags(event: CGEventRef, flags: u64);
    fn CGEventPost(tap: u32, event: CGEventRef);
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFMachPortCreateRunLoopSource(alloc: *const c_void, port: CFMachPortRef, order: isize) -> *const c_void;
    fn CFRunLoopGetCurrent() -> *const c_void;
    fn CFRunLoopAddSource(run_loop: *const c_void, source: *const c_void, mode: *const c_void);
    fn CFRunLoopRun();
    fn CFRelease(cf: *const c_void);
    static kCFRunLoopCommonModes: *const c_void;
}

/// What the main thread is told.
#[derive(Debug)]
pub enum Drawing {
    Started(f64, f64),
    Moved(f64, f64),
    /// The path, and the modifiers held as it ended.
    Finished(Vec<Point2D>, Modifiers),
    /// It was a click, sent on to the app.
    Cancelled,
}

struct Tap {
    recognizer: GestureRecognizer,
    /// Where the button went down, for sending the click on.
    pressed_at: CGPoint,
    pressed_flags: u64,
}

static TAP: Mutex<Option<Tap>> = Mutex::new(None);
static PORT: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());

fn modifiers_of(flags: u64) -> Modifiers {
    Modifiers {
        ctrl: flags & FLAG_CONTROL != 0,
        alt: flags & FLAG_OPTION != 0,
        shift: flags & FLAG_SHIFT != 0,
        super_key: flags & FLAG_COMMAND != 0,
    }
}

/// Sends a right click on, as the app under the pointer would have had it without Gestos.
fn send_click(at: CGPoint, flags: u64) {
    for kind in [RIGHT_MOUSE_DOWN, RIGHT_MOUSE_UP] {
        unsafe {
            let event = CGEventCreateMouseEvent(ptr::null(), kind, at, RIGHT_BUTTON);
            if event.is_null() {
                continue;
            }
            CGEventSetIntegerValueField(event, SOURCE_USER_DATA, OWN_EVENT);
            CGEventSetIntegerValueField(event, CLICK_STATE, 1);
            CGEventSetFlags(event, flags);
            CGEventPost(SESSION_TAP, event);
            CFRelease(event);
        }
    }
}

extern "C" fn on_event(_proxy: *mut c_void, kind: u32, event: CGEventRef, _: *mut c_void) -> CGEventRef {
    if kind == TAP_DISABLED_BY_TIMEOUT || kind == TAP_DISABLED_BY_USER_INPUT {
        let port = PORT.load(Ordering::Relaxed);
        if !port.is_null() {
            eprintln!("gestos: macOS switched the mouse tap off; switching it on again.");
            unsafe { CGEventTapEnable(port, true) };
        }
        return event;
    }
    if unsafe { CGEventGetIntegerValueField(event, SOURCE_USER_DATA) } == OWN_EVENT {
        return event;
    }
    let Ok(mut tap) = TAP.lock() else { return event };
    let at = unsafe { CGEventGetLocation(event) };
    match kind {
        RIGHT_MOUSE_DOWN => {
            let mut recognizer = GestureRecognizer::new(SAMPLE_DISTANCE, MIN_PATH_LENGTH);
            recognizer.set_x(at.x);
            recognizer.set_y(at.y);
            recognizer.press();
            *tap = Some(Tap { recognizer, pressed_at: at, pressed_flags: unsafe { CGEventGetFlags(event) } });
            crate::app::hand_over(Drawing::Started(at.x, at.y));
            ptr::null_mut()
        }
        RIGHT_MOUSE_DRAGGED => {
            let Some(drawing) = tap.as_mut() else { return event };
            drawing.recognizer.set_x(at.x);
            drawing.recognizer.set_y(at.y);
            if drawing.recognizer.sync().is_some() {
                crate::app::hand_over(Drawing::Moved(at.x, at.y));
            }
            ptr::null_mut()
        }
        RIGHT_MOUSE_UP => {
            let Some(mut drawing) = tap.take() else { return event };
            drawing.recognizer.set_x(at.x);
            drawing.recognizer.set_y(at.y);
            match drawing.recognizer.release() {
                Some(points) => {
                    let modifiers = modifiers_of(unsafe { CGEventGetFlags(event) });
                    crate::app::hand_over(Drawing::Finished(points, modifiers));
                }
                None => {
                    crate::app::hand_over(Drawing::Cancelled);
                    send_click(drawing.pressed_at, drawing.pressed_flags);
                }
            }
            ptr::null_mut()
        }
        _ => event,
    }
}

/// Starts the tap on a thread of its own. It fails without the Accessibility permission.
pub fn start() -> Result<(), String> {
    let (ready, started) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("mouse tap".to_string())
        .spawn(move || {
            let events = (1u64 << RIGHT_MOUSE_DOWN) | (1u64 << RIGHT_MOUSE_UP) | (1u64 << RIGHT_MOUSE_DRAGGED);
            let port = unsafe { CGEventTapCreate(SESSION_TAP, HEAD_INSERT, TAP_DEFAULT, events, on_event, ptr::null_mut()) };
            if port.is_null() {
                let _ = ready.send(Err("macOS refused the mouse tap; is the Accessibility permission given?".to_string()));
                return;
            }
            PORT.store(port, Ordering::Relaxed);
            unsafe {
                let source = CFMachPortCreateRunLoopSource(ptr::null(), port, 0);
                CFRunLoopAddSource(CFRunLoopGetCurrent(), source, kCFRunLoopCommonModes);
                CGEventTapEnable(port, true);
            }
            let _ = ready.send(Ok(()));
            unsafe { CFRunLoopRun() };
        })
        .map_err(|e| e.to_string())?;
    started.recv().map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_modifiers_held() {
        let held = modifiers_of(FLAG_SHIFT | FLAG_COMMAND);
        assert!(held.shift && held.super_key && !held.ctrl && !held.alt);
        assert!(modifiers_of(0).is_empty());
    }
}
