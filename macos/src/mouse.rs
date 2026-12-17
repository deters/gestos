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
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicPtr, Ordering};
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
const LEFT_MOUSE_DOWN: u32 = 1;
const LEFT_MOUSE_UP: u32 = 2;
const RIGHT_MOUSE_DOWN: u32 = 3;
const RIGHT_MOUSE_UP: u32 = 4;
const RIGHT_MOUSE_DRAGGED: u32 = 7;
const OTHER_MOUSE_DOWN: u32 = 25;
const OTHER_MOUSE_UP: u32 = 26;
const OTHER_MOUSE_DRAGGED: u32 = 27;
const SCROLL_WHEEL: u32 = 22;
/// A scroll's slide after the fingers lifted, which macOS adds on its own.
const SCROLL_MOMENTUM_PHASE: u32 = 123;
/// The field with an event's button: 0 left, 1 right, 2 middle, 3 back, 4 forward.
const BUTTON_NUMBER: u32 = 3;
const TAP_DISABLED_BY_TIMEOUT: u32 = 0xFFFF_FFFE;
const TAP_DISABLED_BY_USER_INPUT: u32 = 0xFFFF_FFFF;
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
    fn CGPreflightPostEventAccess() -> bool;
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFMachPortCreateRunLoopSource(alloc: *const c_void, port: CFMachPortRef, order: isize) -> *const c_void;
    fn CFRunLoopGetCurrent() -> *const c_void;
    fn CFRunLoopAddSource(run_loop: *const c_void, source: *const c_void, mode: *const c_void);
    fn CFRunLoopRun();
    fn CFRunLoopStop(run_loop: *const c_void);
    fn CFMachPortInvalidate(port: CFMachPortRef);
    fn CFRelease(cf: *const c_void);
    static kCFRunLoopCommonModes: *const c_void;
}

/// What the main thread is told.
#[derive(Debug)]
pub enum Drawing {
    /// Where it starts, and whether fingers on the trackpad draw it, rather than the mouse.
    Started(f64, f64, bool),
    Moved(f64, f64),
    /// The path, and the modifiers held as it ended.
    Finished(Vec<Point2D>, Modifiers),
    /// It was a click, sent on to the app.
    Cancelled,
    /// The left button was clicked while the right one drew, for the overview.
    Chord,
    /// Four fingers on the trackpad move the window under the pointer, by how far they've gone,
    /// until one lifts.
    MoveStarted,
    MovedBy(f64, f64),
    MoveEnded,
}

struct Tap {
    recognizer: GestureRecognizer,
    /// Where the button went down, for sending the click on.
    pressed_at: CGPoint,
    pressed_flags: u64,
}

static TAP: Mutex<Option<Tap>> = Mutex::new(None);
/// The button that draws, numbered as on Linux: 3 right, 2 middle, 8 back, 9 forward.
static DRAW_BUTTON: AtomicI32 = AtomicI32::new(3);
/// Whether clicking left while right is held shows the overview, instead of drawing.
static OVERVIEW_CLICK: AtomicBool = AtomicBool::new(false);
/// A left click taken for the overview, whose release is taken too, and the right button's.
static CHORD_TAKEN: AtomicBool = AtomicBool::new(false);
/// Whether the left button's release after both buttons were pressed still goes nowhere. It's
/// apart from the right one's, as either can come up first, and a release reaching the overview
/// would click in it, which closes it.
static CHORD_LEFT_UP_TAKEN: AtomicBool = AtomicBool::new(false);

/// Whether drawing with the mouse is held back: mouse gestures are off, or gestures are disabled in
/// the app in front. The button then does what it does without Gestos.
static HELD_BACK: AtomicBool = AtomicBool::new(false);

/// Whether gestures are disabled in the app in front, which holds the trackpad back too. Mouse
/// gestures turned off hold back only the mouse.
static PAUSED_HERE: AtomicBool = AtomicBool::new(false);

pub fn hold_back(mouse_held: bool, paused_here: bool) {
    HELD_BACK.store(mouse_held, Ordering::Relaxed);
    PAUSED_HERE.store(paused_here, Ordering::Relaxed);
}

pub fn paused_here() -> bool {
    PAUSED_HERE.load(Ordering::Relaxed)
}

pub fn held_back() -> bool {
    HELD_BACK.load(Ordering::Relaxed) || MAIN_STALLED.load(Ordering::Relaxed)
}

/// Whether the main thread, which draws the trail and runs gestures, stopped answering: then the
/// button works as without Gestos, rather than drawing what nothing would see.
static MAIN_STALLED: AtomicBool = AtomicBool::new(false);

pub fn set_main_stalled(stalled: bool) {
    MAIN_STALLED.store(stalled, Ordering::Relaxed);
}

/// What draws, from the gestures' settings: the button, and whether both buttons show the
/// overview.
pub fn set_options(button: i32, overview_click: bool) {
    DRAW_BUTTON.store(button, Ordering::Relaxed);
    OVERVIEW_CLICK.store(overview_click, Ordering::Relaxed);
}

/// The macOS button number of a Linux one.
fn mac_button(linux: i32) -> i64 {
    match linux {
        2 => 2,
        8 => 3,
        9 => 4,
        _ => 1,
    }
}

/// The events of a button, by its macOS number: down, dragged and up.
fn events_of(button: i64) -> (u32, u32, u32) {
    match button {
        1 => (RIGHT_MOUSE_DOWN, RIGHT_MOUSE_DRAGGED, RIGHT_MOUSE_UP),
        _ => (OTHER_MOUSE_DOWN, OTHER_MOUSE_DRAGGED, OTHER_MOUSE_UP),
    }
}
static PORT: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());

pub fn modifiers_of(flags: u64) -> Modifiers {
    Modifiers {
        ctrl: flags & FLAG_CONTROL != 0,
        alt: flags & FLAG_OPTION != 0,
        shift: flags & FLAG_SHIFT != 0,
        super_key: flags & FLAG_COMMAND != 0,
    }
}

/// A scroll's fields for how far it goes, vertically and horizontally: in lines, in points, and
/// in lines as fixed-point numbers.
const SCROLL_DELTAS: [u32; 6] = [11, 12, 96, 97, 93, 94];

/// Makes a scroll go nowhere, keeping its phase, so apps still see it begin and end.
fn stand_still(event: CGEventRef) {
    for field in SCROLL_DELTAS {
        unsafe { CGEventSetIntegerValueField(event, field, 0) };
    }
}

/// Sends the click on, as the app under the pointer would have had it without Gestos.
fn send_click(button: i64, at: CGPoint, flags: u64) {
    let (down, _, up) = events_of(button);
    for kind in [down, up] {
        unsafe {
            let event = CGEventCreateMouseEvent(ptr::null(), kind, at, button as u32);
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
    // The main thread decides whether to switch it on again, as that takes asking macOS, which
    // the tap mustn't wait for.
    if kind == TAP_DISABLED_BY_TIMEOUT || kind == TAP_DISABLED_BY_USER_INPUT {
        // While it's off, the button's release can pass without the tap seeing it: a drawing
        // under way would stay on the screen, and a release waited for would swallow the next
        // gesture's.
        if let Ok(mut tap) = TAP.lock() {
            if tap.take().is_some() {
                crate::app::hand_over(Drawing::Cancelled);
            }
        }
        CHORD_TAKEN.store(false, Ordering::Relaxed);
        CHORD_LEFT_UP_TAKEN.store(false, Ordering::Relaxed);
        crate::app::on_main(Box::new(crate::app::tap_switched_off));
        return event;
    }
    if unsafe { CGEventGetIntegerValueField(event, SOURCE_USER_DATA) } == OWN_EVENT {
        return event;
    }
    // The scrolling fingers make while they draw on the trackpad goes nowhere: it's passed on
    // without moving anything, not dropped, as macOS waits for a scroll it saw begin to end, and
    // takes no clicks meanwhile.
    if kind == SCROLL_WHEEL {
        let sliding = unsafe { CGEventGetIntegerValueField(event, SCROLL_MOMENTUM_PHASE) } != 0;
        if crate::trackpad::holds_scroll(sliding) {
            stand_still(event);
        }
        return event;
    }
    let Ok(mut tap) = TAP.lock() else { return event };
    let at = unsafe { CGEventGetLocation(event) };
    let button = mac_button(DRAW_BUTTON.load(Ordering::Relaxed));
    // The left button, clicked while the right one draws, shows the overview, as on Linux. Both
    // buttons' releases go nowhere, whichever comes first.
    if kind == LEFT_MOUSE_DOWN || kind == LEFT_MOUSE_UP {
        if kind == LEFT_MOUSE_DOWN && tap.is_some() && button == 1 && OVERVIEW_CLICK.load(Ordering::Relaxed) {
            *tap = None;
            CHORD_TAKEN.store(true, Ordering::Relaxed);
            CHORD_LEFT_UP_TAKEN.store(true, Ordering::Relaxed);
            crate::app::hand_over(Drawing::Chord);
            return ptr::null_mut();
        }
        if kind == LEFT_MOUSE_UP && CHORD_LEFT_UP_TAKEN.swap(false, Ordering::Relaxed) {
            return ptr::null_mut();
        }
        return event;
    }
    let pressed = if kind == RIGHT_MOUSE_DOWN || kind == RIGHT_MOUSE_DRAGGED || kind == RIGHT_MOUSE_UP {
        1
    } else {
        unsafe { CGEventGetIntegerValueField(event, BUTTON_NUMBER) }
    };
    if pressed != button {
        return event;
    }
    let (down, dragged, up) = events_of(button);
    match kind {
        _ if kind == up && CHORD_TAKEN.swap(false, Ordering::Relaxed) => ptr::null_mut(),
        // The app gets the button, as it would without Gestos.
        _ if kind == down && held_back() => event,
        _ if kind == down => {
            let mut recognizer = GestureRecognizer::new(SAMPLE_DISTANCE, MIN_PATH_LENGTH);
            recognizer.set_x(at.x);
            recognizer.set_y(at.y);
            recognizer.press();
            *tap = Some(Tap { recognizer, pressed_at: at, pressed_flags: unsafe { CGEventGetFlags(event) } });
            crate::app::hand_over(Drawing::Started(at.x, at.y, false));
            ptr::null_mut()
        }
        _ if kind == dragged => {
            let Some(drawing) = tap.as_mut() else { return event };
            drawing.recognizer.set_x(at.x);
            drawing.recognizer.set_y(at.y);
            if drawing.recognizer.sync().is_some() {
                crate::app::hand_over(Drawing::Moved(at.x, at.y));
            }
            ptr::null_mut()
        }
        _ if kind == up => {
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
                    send_click(button, drawing.pressed_at, drawing.pressed_flags);
                }
            }
            ptr::null_mut()
        }
        _ => event,
    }
}

/// The tap thread's run loop, which stopping the tap ends.
static RUN_LOOP: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());

/// Whether macOS lets Gestos send events, which the tap needs: it holds the button back and sends
/// clicks on. Without it, every event waits on macOS asking, and the mouse and the keyboard stop
/// answering. macOS can refuse it while Accessibility still says yes, as after Gestos is moved.
pub fn may_send_events() -> bool {
    unsafe { CGPreflightPostEventAccess() }
}

/// Whether the tap is there, if maybe switched off for a moment by macOS.
pub fn is_on() -> bool {
    !PORT.load(Ordering::Relaxed).is_null()
}

/// Switches the tap on again, after macOS switched it off.
pub fn enable() {
    let port = PORT.load(Ordering::Relaxed);
    if !port.is_null() {
        unsafe { CGEventTapEnable(port, true) };
    }
}

/// Removes the tap, so the mouse works as without Gestos.
pub fn stop() {
    let port = PORT.swap(ptr::null_mut(), Ordering::Relaxed);
    if !port.is_null() {
        unsafe {
            CGEventTapEnable(port, false);
            CFMachPortInvalidate(port);
        }
    }
    let run_loop = RUN_LOOP.swap(ptr::null_mut(), Ordering::Relaxed);
    if !run_loop.is_null() {
        unsafe { CFRunLoopStop(run_loop) };
    }
    if let Ok(mut tap) = TAP.lock() {
        *tap = None;
    }
}

/// Starts the tap on a thread of its own. It fails without the Accessibility permission.
pub fn start() -> Result<(), String> {
    let (ready, started) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("mouse tap".to_string())
        .spawn(move || {
            // At the priority of work the user is waiting for, as every click and move waits for
            // the tap: at the normal one, a busy Mac, as after waking, starves it until macOS
            // switches it off.
            unsafe { libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_USER_INTERACTIVE, 0) };
            // Every button that can draw, the left one, for the overview, and scrolling, for the
            // fingers drawing on the trackpad. Mouse events only.
            let events = [LEFT_MOUSE_DOWN, LEFT_MOUSE_UP, RIGHT_MOUSE_DOWN, RIGHT_MOUSE_UP, RIGHT_MOUSE_DRAGGED,
                OTHER_MOUSE_DOWN, OTHER_MOUSE_UP, OTHER_MOUSE_DRAGGED, SCROLL_WHEEL]
                .iter()
                .fold(0u64, |mask, kind| mask | (1u64 << kind));
            let port = unsafe { CGEventTapCreate(SESSION_TAP, HEAD_INSERT, TAP_DEFAULT, events, on_event, ptr::null_mut()) };
            if port.is_null() {
                let _ = ready.send(Err("macOS refused the mouse tap; is the Accessibility permission given?".to_string()));
                return;
            }
            PORT.store(port, Ordering::Relaxed);
            unsafe {
                let source = CFMachPortCreateRunLoopSource(ptr::null(), port, 0);
                RUN_LOOP.store(CFRunLoopGetCurrent() as *mut c_void, Ordering::Relaxed);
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
    fn draws_with_the_buttons_linux_names() {
        assert_eq!([3, 2, 8, 9].map(mac_button), [1, 2, 3, 4]);
        assert_eq!(events_of(1), (RIGHT_MOUSE_DOWN, RIGHT_MOUSE_DRAGGED, RIGHT_MOUSE_UP));
        assert_eq!(events_of(3), (OTHER_MOUSE_DOWN, OTHER_MOUSE_DRAGGED, OTHER_MOUSE_UP));
    }

    #[test]
    fn reads_the_modifiers_held() {
        let held = modifiers_of(FLAG_SHIFT | FLAG_COMMAND);
        assert!(held.shift && held.super_key && !held.ctrl && !held.alt);
        assert!(modifiers_of(0).is_empty());
    }
}
