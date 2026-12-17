//! Gestures drawn on the trackpad with three or four fingers, as they're drawn with the mouse
//! button held: the fingers' middle is followed from when they land until they lift, and the path
//! goes to the same recogniser. The fingers come from macOS's private MultitouchSupport framework,
//! which only reads, as BetterTouchTool and Jitouch use it. It's loaded as Gestos runs, so a macOS
//! without it only goes without this.
//!
//! macOS's own gestures for that many fingers still run, as nothing can stop them from here, so
//! Settings says which ones there are, for them to be moved to the other number of fingers.

use crate::gesture::GestureRecognizer;
use crate::mouse::Drawing;
use std::ffi::{c_char, c_void, CStr, CString};
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::sync::Mutex;

/// How many fingers draw: 3 or 4, or 0 when the trackpad doesn't.
static FINGERS: AtomicU8 = AtomicU8::new(0);

/// Whether fingers are drawing, from when they land until they've all lifted. macOS scrolls with
/// three or four fingers too, once it has no gesture of its own for them, so the scrolling they
/// make is held back meanwhile, and its slide after they lift.
static DRAWING: AtomicBool = AtomicBool::new(false);
/// When the fingers last lifted, in milliseconds since Gestos started.
static LIFTED_AT: AtomicU64 = AtomicU64::new(0);
/// How long the scrolling's slide after the fingers lift is held back.
const SLIDE_HELD: u64 = 1500;

fn now_millis() -> u64 {
    static STARTED: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    STARTED.get_or_init(std::time::Instant::now).elapsed().as_millis() as u64
}

/// Whether a scroll is the fingers' that draw: while they're on the trackpad, or its slide after
/// they lifted. Other scrolling, as with two fingers, isn't.
pub fn holds_scroll(sliding: bool) -> bool {
    if DRAWING.load(Ordering::Relaxed) {
        return true;
    }
    let lifted = LIFTED_AT.load(Ordering::Relaxed);
    sliding && lifted != 0 && now_millis().saturating_sub(lifted) < SLIDE_HELD
}

pub fn set_fingers(fingers: u8) {
    FINGERS.store(if matches!(fingers, 3 | 4) { fingers } else { 0 }, Ordering::Relaxed);
}

/// How far a path on the screen goes for the fingers crossing the whole trackpad, in points, so
/// the trail is drawn about as big as a gesture drawn with the mouse.
const SCREEN_SPAN: f64 = 800.0;
/// Points closer than this to the last one add nothing, and a path shorter than the other is a
/// tap, as with the mouse.
const SAMPLE_DISTANCE: f64 = 3.0;
const MIN_PATH_LENGTH: f64 = 20.0;

#[repr(C)]
#[derive(Clone, Copy)]
struct MtPoint {
    x: f32,
    y: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct MtVector {
    position: MtPoint,
    velocity: MtPoint,
}

/// A finger, as the framework reports it.
#[repr(C)]
#[derive(Clone, Copy)]
struct Finger {
    frame: i32,
    timestamp: f64,
    identifier: i32,
    state: i32,
    finger_id: i32,
    hand_id: i32,
    /// From 0 to 1 across the trackpad, from the bottom left.
    normalized: MtVector,
    size: f32,
    zero1: i32,
    angle: f32,
    major_axis: f32,
    minor_axis: f32,
    millimeters: MtVector,
    zero2: [i32; 2],
    unknown: f32,
}

// A finger touching: just landed, resting or moving, or just lifting.
const TOUCHING: std::ops::RangeInclusive<i32> = 3..=5;

type ContactCallback = extern "C" fn(*mut c_void, *const Finger, i32, f64, i32) -> i32;

struct Framework {
    create_list: extern "C" fn() -> *const c_void,
    register: extern "C" fn(*mut c_void, ContactCallback),
    start: extern "C" fn(*mut c_void, i32),
    stop: Option<extern "C" fn(*mut c_void)>,
    unregister: Option<extern "C" fn(*mut c_void, ContactCallback)>,
    dimensions: Option<extern "C" fn(*mut c_void, *mut i32, *mut i32) -> i32>,
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFArrayGetCount(array: *const c_void) -> isize;
    fn CFArrayGetValueAtIndex(array: *const c_void, index: isize) -> *const c_void;
}

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGEventCreate(source: *const c_void) -> *mut c_void;
    fn CGEventGetLocation(event: *mut c_void) -> ScreenPoint;
    fn CGEventSourceFlagsState(state: i32) -> u64;
    fn CFRelease(cf: *const c_void);
}

fn symbol(handle: *mut c_void, name: &str) -> *mut c_void {
    let name = CString::new(name).unwrap_or_default();
    unsafe { libc::dlsym(handle, name.as_ptr()) }
}

fn load() -> Option<Framework> {
    let path = CString::new("/System/Library/PrivateFrameworks/MultitouchSupport.framework/MultitouchSupport").ok()?;
    let handle = unsafe { libc::dlopen(path.as_ptr(), libc::RTLD_LAZY) };
    if handle.is_null() {
        let problem = unsafe { libc::dlerror() };
        if !problem.is_null() {
            eprintln!("gestos: The trackpad can't be read: {}", unsafe { CStr::from_ptr(problem as *const c_char) }.to_string_lossy());
        }
        return None;
    }
    let required = |name: &str| {
        let found = symbol(handle, name);
        (!found.is_null()).then_some(found)
    };
    unsafe {
        Some(Framework {
            create_list: std::mem::transmute(required("MTDeviceCreateList")?),
            register: std::mem::transmute(required("MTRegisterContactFrameCallback")?),
            start: std::mem::transmute(required("MTDeviceStart")?),
            stop: required("MTDeviceStop").map(|f| std::mem::transmute(f)),
            unregister: required("MTUnregisterContactFrameCallback").map(|f| std::mem::transmute(f)),
            dimensions: required("MTDeviceGetSensorSurfaceDimensions").map(|f| std::mem::transmute(f)),
        })
    }
}

/// A drawing under way, or fingers to wait to lift before one can start.
enum Fingers {
    Idle,
    /// `last` is where the fingers' middle was on the trackpad last.
    Drawing { recognizer: GestureRecognizer, start: (f64, f64), screen: (f64, f64), device: usize, last: (f64, f64) },
    /// Four fingers move the window under the pointer, by how far they've gone from `from` on the
    /// trackpad.
    Moving { from: (f64, f64), device: usize },
    /// Some lifted, or one more landed: nothing starts until they've all lifted.
    Lifting,
}

static STATE: Mutex<Fingers> = Mutex::new(Fingers::Idle);
/// Each trackpad's height for its width, so a circle drawn on it is a circle.
static ASPECTS: Mutex<Vec<(usize, f64)>> = Mutex::new(Vec::new());

fn aspect_of(device: usize) -> f64 {
    ASPECTS.lock().ok().and_then(|a| a.iter().find(|(d, _)| *d == device).map(|(_, a)| *a)).unwrap_or(0.66)
}

#[repr(C)]
struct ScreenPoint {
    x: f64,
    y: f64,
}

/// Where the pointer is, from the top left of the main screen.
pub fn pointer() -> (f64, f64) {
    unsafe {
        let event = CGEventCreate(ptr::null());
        if event.is_null() {
            return (0.0, 0.0);
        }
        let at = CGEventGetLocation(event);
        CFRelease(event);
        (at.x, at.y)
    }
}

/// Where the fingers' middle is on the screen, for the path and its trail: from the pointer
/// where they landed, moved as far as they did across the trackpad.
fn on_screen(middle: (f64, f64), start: (f64, f64), screen: (f64, f64), aspect: f64) -> (f64, f64) {
    (
        screen.0 + (middle.0 - start.0) * SCREEN_SPAN,
        // The trackpad counts up from the bottom; the screen counts down from the top.
        screen.1 - (middle.1 - start.1) * SCREEN_SPAN * aspect,
    )
}

/// One frame from a trackpad: the fingers on it.
extern "C" fn on_frame(device: *mut c_void, fingers: *const Finger, count: i32, _time: f64, _frame: i32) -> i32 {
    let wanted = FINGERS.load(Ordering::Relaxed) as usize;
    if wanted == 0 || fingers.is_null() || count < 0 {
        return 0;
    }
    let fingers = unsafe { std::slice::from_raw_parts(fingers, count as usize) };
    // Counted and added up in one pass, with nothing allocated: frames come about a hundred times a
    // second while any finger is on the trackpad, as when it only moves the pointer.
    let (touching, x, y) = fingers
        .iter()
        .filter(|f| TOUCHING.contains(&f.state))
        .fold((0usize, 0.0, 0.0), |(n, x, y), f| (n + 1, x + f.normalized.position.x as f64, y + f.normalized.position.y as f64));
    let middle = (touching > 0).then(|| (x / touching as f64, y / touching as f64));
    let device = device as usize;
    let Ok(mut state) = STATE.lock() else { return 0 };
    match &mut *state {
        // Four fingers, one more than draw gestures, move the window under the pointer.
        Fingers::Idle if moves_windows(touching, wanted) => {
            start_moving(&mut state, middle.expect("touching"), device);
        }
        Fingers::Idle if touching == wanted && !crate::mouse::paused_here() => {
            let middle = middle.expect("touching");
            let screen = pointer();
            let mut recognizer = GestureRecognizer::new(SAMPLE_DISTANCE, MIN_PATH_LENGTH);
            recognizer.set_x(screen.0);
            recognizer.set_y(screen.1);
            recognizer.press();
            *state = Fingers::Drawing { recognizer, start: middle, screen, device, last: middle };
            DRAWING.store(true, Ordering::Relaxed);
            crate::app::hand_over(Drawing::Started(screen.0, screen.1, true));
        }
        Fingers::Moving { from, device: moved_on } if *moved_on == device => {
            if moves_windows(touching, wanted) {
                // Only once the main thread has placed the window where they were last.
                if !MOVE_PENDING.swap(true, Ordering::Relaxed) {
                    let (dx, dy) = on_screen(middle.expect("touching"), *from, (0.0, 0.0), aspect_of(device));
                    crate::app::hand_over(Drawing::MovedBy(dx, dy));
                }
            } else {
                // A finger lifted: the window stays where it got to, and nothing more starts
                // until they've all lifted.
                *state = if touching == 0 { Fingers::Idle } else { Fingers::Lifting };
                if touching == 0 {
                    DRAWING.store(false, Ordering::Relaxed);
                    LIFTED_AT.store(now_millis().max(1), Ordering::Relaxed);
                }
                crate::app::hand_over(Drawing::MoveEnded);
            }
        }
        Fingers::Drawing { recognizer, start, screen, device: drawn_on, last } if *drawn_on == device => {
            if let Some(middle) = middle {
                *last = middle;
            }
            if touching == wanted {
                let (x, y) = on_screen(middle.expect("touching"), *start, *screen, aspect_of(device));
                recognizer.set_x(x);
                recognizer.set_y(y);
                if recognizer.sync().is_some() {
                    crate::app::hand_over(Drawing::Moved(x, y));
                }
            } else if moves_windows(touching, wanted) {
                // A fourth finger landed: they move the window under the pointer instead.
                crate::app::hand_over(Drawing::Cancelled);
                start_moving(&mut state, middle.expect("touching"), device);
            } else if touching > wanted {
                // One more finger landed: it isn't this gesture.
                *state = Fingers::Lifting;
                crate::app::hand_over(Drawing::Cancelled);
            } else {
                // The fingers lifting, one after another, end it where they all still were.
                let finished = recognizer.release();
                *state = Fingers::Lifting;
                match finished {
                    Some(points) => {
                        let flags = unsafe { CGEventSourceFlagsState(0) };
                        crate::app::hand_over(Drawing::Finished(points, crate::mouse::modifiers_of(flags)));
                    }
                    // A tap, or fingers resting: nothing was drawn.
                    None => crate::app::hand_over(Drawing::Cancelled),
                }
            }
        }
        Fingers::Lifting if touching == 0 => {
            *state = Fingers::Idle;
            DRAWING.store(false, Ordering::Relaxed);
            LIFTED_AT.store(now_millis().max(1), Ordering::Relaxed);
        }
        _ => {}
    }
    0
}

/// How many fingers move windows: four, while three draw gestures. While four draw them, none do.
pub const MOVING_FINGERS: usize = 4;

/// What four fingers do with windows, as Settings has it: 0 nothing, 1 move them, 2 resize them.
static FOUR_FINGERS: AtomicU8 = AtomicU8::new(0);

pub fn set_four_fingers(what: crate::settings::FourFingers) {
    use crate::settings::FourFingers;
    let value = match what {
        FourFingers::Off => 0,
        FourFingers::Move => 1,
        FourFingers::Resize => 2,
    };
    FOUR_FINGERS.store(value, Ordering::Relaxed);
}

/// Whether four fingers resize the window under the pointer, rather than move it.
pub fn resizes_windows() -> bool {
    FOUR_FINGERS.load(Ordering::Relaxed) == 2
}

/// Whether this many fingers move or resize the window under the pointer: it's on in Settings,
/// gestures are drawn with three, and they aren't disabled in the app in front.
fn moves_windows(touching: usize, wanted: usize) -> bool {
    FOUR_FINGERS.load(Ordering::Relaxed) != 0 && wanted == 3 && touching == MOVING_FINGERS && !crate::mouse::paused_here()
}

/// The fingers start moving the window under the pointer, from where their middle is.
fn start_moving(state: &mut Fingers, from: (f64, f64), device: usize) {
    *state = Fingers::Moving { from, device };
    DRAWING.store(true, Ordering::Relaxed);
    MOVE_PENDING.store(false, Ordering::Relaxed);
    crate::app::hand_over(Drawing::MoveStarted);
}

/// Whether a window's move waits for the main thread to place it, so moves don't pile up.
static MOVE_PENDING: AtomicBool = AtomicBool::new(false);

/// The window was placed where the fingers had moved it, so the next move can go.
pub fn moved() {
    MOVE_PENDING.store(false, Ordering::Relaxed);
}

#[link(name = "IOKit", kind = "framework")]
extern "C" {
    fn IONotificationPortCreate(main_port: u32) -> *mut c_void;
    fn IONotificationPortGetRunLoopSource(port: *mut c_void) -> *const c_void;
    fn IOServiceMatching(name: *const c_char) -> *mut c_void;
    fn IOServiceAddMatchingNotification(
        port: *mut c_void,
        kind: *const c_char,
        matching: *mut c_void,
        callback: extern "C" fn(*mut c_void, u32),
        context: *mut c_void,
        iterator: *mut u32,
    ) -> i32;
    fn IOIteratorNext(iterator: u32) -> u32;
    fn IOObjectRelease(object: u32) -> i32;
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFRunLoopGetMain() -> *const c_void;
    fn CFRunLoopAddSource(run_loop: *const c_void, source: *const c_void, mode: *const c_void);
    static kCFRunLoopDefaultMode: *const c_void;
}

/// What to call when a trackpad is connected or taken away.
static ON_CHANGE: std::sync::OnceLock<fn()> = std::sync::OnceLock::new();

extern "C" fn devices_changed(_context: *mut c_void, iterator: u32) {
    // Every device must be taken, or macOS doesn't say about the next ones.
    if drain(iterator) {
        if let Some(changed) = ON_CHANGE.get() {
            changed();
        }
    }
}

/// Takes the devices an iterator has. Returns whether there were any.
fn drain(iterator: u32) -> bool {
    let mut any = false;
    loop {
        let device = unsafe { IOIteratorNext(iterator) };
        if device == 0 {
            return any;
        }
        any = true;
        unsafe { IOObjectRelease(device) };
    }
}

/// Calls `changed` on the main thread whenever a trackpad is connected or taken away, as a
/// Bluetooth one is: only the ones there are as Gestos starts are read otherwise.
pub fn watch_devices(changed: fn()) {
    let _ = ON_CHANGE.set(changed);
    unsafe {
        let port = IONotificationPortCreate(0);
        if port.is_null() {
            eprintln!("gestos: Trackpads connected later can't be watched for.");
            return;
        }
        CFRunLoopAddSource(CFRunLoopGetMain(), IONotificationPortGetRunLoopSource(port), kCFRunLoopDefaultMode);
        for kind in ["IOServiceFirstMatch", "IOServiceTerminate"] {
            let kind = CString::new(kind).unwrap_or_default();
            let class = CString::new("AppleMultitouchDevice").unwrap_or_default();
            let mut iterator = 0u32;
            let result = IOServiceAddMatchingNotification(
                port,
                kind.as_ptr(),
                IOServiceMatching(class.as_ptr()),
                devices_changed,
                ptr::null_mut(),
                &mut iterator,
            );
            if result != 0 {
                eprintln!("gestos: Trackpads connected later can't be watched for ({result}).");
                continue;
            }
            // The ones there already are read: these only arm the notification.
            drain(iterator);
        }
        // The port is kept for as long as Gestos runs.
    }
}

/// The trackpads read now, as addresses, for them to be stopped when they're read again.
static DEVICES: Mutex<Vec<usize>> = Mutex::new(Vec::new());

fn framework() -> Option<&'static Framework> {
    static FRAMEWORK: std::sync::OnceLock<Option<Framework>> = std::sync::OnceLock::new();
    FRAMEWORK.get_or_init(load).as_ref()
}

/// Starts reading every trackpad there is, again if they were read already: after the Mac wakes,
/// or a trackpad is connected, the ones read before don't report fingers anymore. Returns how
/// many there are.
pub fn start() -> usize {
    let Some(framework) = framework() else { return 0 };
    let Ok(mut devices) = DEVICES.lock() else { return 0 };
    for &device in devices.iter() {
        let device = device as *mut c_void;
        if let Some(unregister) = framework.unregister {
            unregister(device, on_frame);
        }
        if let Some(stop) = framework.stop {
            stop(device);
        }
    }
    devices.clear();
    if let Ok(mut aspects) = ASPECTS.lock() {
        aspects.clear();
    }
    // A drawing the fingers were making isn't finished by the trackpads read before. It's ended
    // here, or its path would stay on the screen, the pointer hidden, and a window being moved
    // would stay held.
    if let Ok(mut state) = STATE.lock() {
        match std::mem::replace(&mut *state, Fingers::Idle) {
            Fingers::Drawing { .. } => crate::app::hand_over(Drawing::Cancelled),
            Fingers::Moving { .. } => crate::app::hand_over(Drawing::MoveEnded),
            Fingers::Idle | Fingers::Lifting => {}
        }
    }
    DRAWING.store(false, Ordering::Relaxed);
    let list = (framework.create_list)();
    if list.is_null() {
        return 0;
    }
    let count = unsafe { CFArrayGetCount(list) };
    for i in 0..count {
        let device = unsafe { CFArrayGetValueAtIndex(list, i) } as *mut c_void;
        if let Some(dimensions) = framework.dimensions {
            let (mut width, mut height) = (0, 0);
            dimensions(device, &mut width, &mut height);
            if width > 0 && height > 0 {
                if let Ok(mut aspects) = ASPECTS.lock() {
                    aspects.push((device as usize, height as f64 / width as f64));
                }
            }
        }
        (framework.register)(device, on_frame);
        (framework.start)(device, 0);
        devices.push(device as usize);
    }
    // The list and its devices are kept, as the framework reads them; a stopped one is left, as
    // releasing it can crash the framework's own thread.
    count as usize
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFPreferencesCopyAppValue(key: *const c_void, app: *const c_void) -> *const c_void;
    fn CFPreferencesAppSynchronize(app: *const c_void) -> u8;
    fn CFStringCreateWithCString(alloc: *const c_void, text: *const c_char, encoding: u32) -> *const c_void;
    fn CFNumberGetValue(number: *const c_void, kind: i64, value: *mut c_void) -> u8;
    fn CFGetTypeID(cf: *const c_void) -> usize;
    fn CFNumberGetTypeID() -> usize;
    fn CFBooleanGetTypeID() -> usize;
    fn CFBooleanGetValue(boolean: *const c_void) -> u8;
}

fn cf_string(text: &str) -> *const c_void {
    let text = CString::new(text).unwrap_or_default();
    unsafe { CFStringCreateWithCString(ptr::null(), text.as_ptr(), 0x0800_0100) }
}

/// A number or a yes or no in another app's preferences, as macOS keeps the trackpad's settings,
/// read through CoreFoundation's preferences, as System Settings writes them.
fn preference(app: &str, key: &str) -> Option<i64> {
    let (app, key) = (cf_string(app), cf_string(key));
    let mut number = 0i64;
    let found = unsafe {
        CFPreferencesAppSynchronize(app);
        let value = CFPreferencesCopyAppValue(key, app);
        let found = if value.is_null() {
            None
        } else if CFGetTypeID(value) == CFNumberGetTypeID() {
            (CFNumberGetValue(value, 4, &mut number as *mut i64 as *mut c_void) != 0).then_some(number)
        } else if CFGetTypeID(value) == CFBooleanGetTypeID() {
            Some(CFBooleanGetValue(value) as i64)
        } else {
            None
        };
        if !value.is_null() {
            CFRelease(value);
        }
        found
    };
    unsafe {
        CFRelease(app);
        CFRelease(key);
    }
    found
}

/// The built-in trackpad's settings, and a Magic Trackpad's.
const TRACKPADS: [&str; 2] = ["com.apple.AppleMultitouchTrackpad", "com.apple.driver.AppleBluetoothMultitouch.trackpad"];

/// A trackpad setting, as either trackpad has it: the highest, as one in use for a gesture wins.
fn trackpad(key: &str) -> i64 {
    TRACKPADS.iter().filter_map(|app| preference(app, key)).max().unwrap_or(0)
}

/// What macOS does itself with that many fingers, which runs as well as a gesture drawn with them,
/// by what System Settings calls it, and where it's changed.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Conflict {
    pub what: &'static str,
    /// "trackpad" for Trackpad settings, "accessibility" for three-finger drag.
    pub settings: &'static str,
}

pub fn conflicts(fingers: u8) -> Vec<Conflict> {
    let settings = Settings {
        three_horizontal: trackpad("TrackpadThreeFingerHorizSwipeGesture"),
        three_vertical: trackpad("TrackpadThreeFingerVertSwipeGesture"),
        three_drag: trackpad("TrackpadThreeFingerDrag") != 0,
        four_horizontal: trackpad("TrackpadFourFingerHorizSwipeGesture"),
        four_vertical: trackpad("TrackpadFourFingerVertSwipeGesture"),
        four_pinch: trackpad("TrackpadFourFingerPinchGesture"),
        mission_control: preference("com.apple.dock", "showMissionControlGestureEnabled").unwrap_or(1) != 0,
        app_expose: preference("com.apple.dock", "showAppExposeGestureEnabled").unwrap_or(0) != 0,
    };
    settings.conflicts(fingers)
}

/// macOS's trackpad settings, as its preferences keep them: 2 for a swipe that's macOS's own, 1
/// for one that turns pages, and 0 for none.
struct Settings {
    three_horizontal: i64,
    three_vertical: i64,
    three_drag: bool,
    four_horizontal: i64,
    four_vertical: i64,
    four_pinch: i64,
    mission_control: bool,
    app_expose: bool,
}

impl Settings {
    fn conflicts(&self, fingers: u8) -> Vec<Conflict> {
        let trackpad = |what| Conflict { what, settings: "trackpad" };
        let (horizontal, vertical) = match fingers {
            3 => (self.three_horizontal, self.three_vertical),
            4 => (self.four_horizontal, self.four_vertical),
            _ => return Vec::new(),
        };
        let mut found = Vec::new();
        match horizontal {
            2 => found.push(trackpad("Swipe between full-screen apps")),
            1 => found.push(trackpad("Swipe between pages")),
            _ => {}
        }
        if vertical == 2 && self.mission_control {
            found.push(trackpad("Mission Control"));
        }
        if vertical == 2 && self.app_expose {
            found.push(trackpad("App Exposé"));
        }
        if fingers == 4 && self.four_pinch == 2 {
            found.push(trackpad("Launchpad and Show Desktop"));
        }
        if fingers == 3 && self.three_drag {
            found.push(Conflict { what: "Three-finger drag", settings: "accessibility" });
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_finger_is_as_the_framework_lays_it_out() {
        assert_eq!(std::mem::size_of::<Finger>(), 96);
    }

    #[test]
    fn moving_across_the_trackpad_moves_down_the_screen_as_on_it() {
        // Up on the trackpad is up on the screen, which counts down.
        assert_eq!(on_screen((0.5, 0.6), (0.5, 0.5), (100.0, 500.0), 0.5), (100.0, 460.0));
        assert_eq!(on_screen((0.6, 0.5), (0.5, 0.5), (100.0, 500.0), 0.5), (180.0, 500.0));
    }

    fn settings() -> Settings {
        Settings {
            three_horizontal: 1,
            three_vertical: 2,
            three_drag: false,
            four_horizontal: 0,
            four_vertical: 0,
            four_pinch: 2,
            mission_control: true,
            app_expose: false,
        }
    }

    #[test]
    fn says_what_macos_does_with_the_same_fingers() {
        let names = |fingers| settings().conflicts(fingers).iter().map(|c| c.what).collect::<Vec<_>>();
        assert_eq!(names(3), ["Swipe between pages", "Mission Control"]);
        assert_eq!(names(4), ["Launchpad and Show Desktop"]);
        let moved = Settings { three_horizontal: 0, three_vertical: 0, four_pinch: 0, ..settings() };
        assert!(moved.conflicts(3).is_empty() && moved.conflicts(4).is_empty());
    }

    #[test]
    fn three_finger_drag_is_said_to_be_in_accessibility() {
        let dragging = Settings { three_drag: true, ..settings() };
        assert!(dragging.conflicts(3).iter().any(|c| c.settings == "accessibility"));
        assert!(!dragging.conflicts(4).iter().any(|c| c.settings == "accessibility"));
    }

    #[test]
    fn reads_this_macs_settings_without_failing() {
        let _ = conflicts(3);
    }

    #[test]
    fn only_three_or_four_fingers_draw() {
        set_fingers(5);
        assert_eq!(FINGERS.load(Ordering::Relaxed), 0);
        set_fingers(4);
        assert_eq!(FINGERS.load(Ordering::Relaxed), 4);
        set_fingers(0);
    }
}
