//! Gestos itself, under the Swift app's windows: the shortcut and gestures, on the main thread,
//! and tiling, on a thread of its own, as it waits for other apps, which may be slow to answer.

use crate::gestures::Gestures;
use crate::hotkey::{self, Hotkey};
use crate::mouse::Drawing;
use crate::trail::Trail;
use crate::layout::Rect;
use crate::settings;
use crate::tiling::{Change, Tiler};
use crate::windows::{self, cf_string_text, Element, Observer, Win, WindowId};
use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::{
    NSApplicationActivationPolicy, NSEvent, NSEventMask, NSScreen, NSWorkspace,
    NSWorkspaceActiveSpaceDidChangeNotification, NSWorkspaceDidLaunchApplicationNotification,
    NSWorkspaceDidTerminateApplicationNotification,
};
use objc2_foundation::{MainThreadMarker, NSNotification, NSString, NSTimer, NSURL};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::ptr::NonNull;

const ACCESSIBILITY_SETTINGS: &str = "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility";

struct State {
    /// Whether the screen is locked, or another user's session is in front, when gestures don't
    /// start: they can run commands and press keys, which nobody at a locked screen should be able
    /// to do with this user's rights.
    locked: bool,
    hotkey: Option<Hotkey>,
    trusted: bool,
    gestures: Gestures,
    trail: Trail,
    /// Where the gesture being drawn started, for the window under the pointer there.
    gesture_start: Option<(f64, f64)>,
    /// Whether the right button is caught, which needs the Accessibility permission.
    tapping: bool,
    /// When macOS switched the tap off lately, and until when it's left off, when macOS keeps
    /// switching it off.
    tap_offs: Vec<std::time::Instant>,
    tap_resting_until: Option<std::time::Instant>,
    /// Whether the shortcut is let go of while a new one is typed.
    shortcut_paused: bool,
    changed: Option<extern "C" fn()>,
    /// Where a drawing goes while the draw window is open, instead of running.
    drawn: Option<extern "C" fn(*const std::ffi::c_char)>,
    recording: bool,
    /// Whether the user turned mouse gestures off.
    stopped: bool,
    /// Shows a message at the bottom of the screen, given as JSON: what a gesture did, or that it
    /// wasn't recognized, as the GNOME extension's panel does.
    notice: Option<extern "C" fn(*const std::ffi::c_char)>,
    /// Shows the gestures a drawing is close to, given as JSON, to choose one.
    choose: Option<extern "C" fn(*const std::ffi::c_char)>,
    /// The gestures offered to choose from, and the app they'd run in.
    choosing: Option<(Vec<crate::config::Gesture>, Option<String>, Option<Win>)>,
    /// Shows an action wheel at the pointer, given as JSON.
    wheel_panel: Option<extern "C" fn(*const std::ffi::c_char)>,
    /// The wheel shown, and the app and window its action would run in.
    wheeling: Option<(crate::action_wheels::Wheel, Option<String>, Option<Win>)>,
    // Kept so they stay registered while the app runs.
    _keep: Vec<Retained<AnyObject>>,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

/// Tiling, on its own thread: every window it moves is another app's, which it waits for, so a slow
/// app holds up only tiling, and not gestures or Gestos's windows.
struct Tiles {
    tiler: Tiler,
    observers: HashMap<i32, Observer>,
    watched: HashSet<WindowId>,
    check_pending: bool,
    drag_pending: bool,
    /// The window four fingers move on the trackpad: it, where it was, and where the pointer was,
    /// all from the top left of the main screen.
    moving: Option<(Win, (f64, f64), (f64, f64))>,
    /// While the trackpad moves a window: its app, if Gestos turned its enhanced interface off for
    /// the move, to turn it on again; how many steps it took and how long they took altogether.
    moving_app: Option<windows::Element>,
    moving_steps: (u32, std::time::Duration),
    /// While four fingers resize the window they move, its frame when they landed, the room on
    /// its screen, and the side it's snapped to, if it is: `Some(true)` on the left.
    resizing: Option<(Rect, Rect, Option<bool>)>,
    /// How far four fingers moved the window they move, when it was last moved.
    moved_by: (f64, f64),
    /// While four fingers resize a window: whether they went up or down first, and resize it,
    /// or sideways, and snapped it, after which they do nothing more.
    resize_way: Option<ResizeWay>,
}

thread_local! {
    static TILES: RefCell<Option<Tiles>> = const { RefCell::new(None) };
}

/// The tiling thread's run loop, which work for it is put on.
static TILE_LOOP: std::sync::atomic::AtomicPtr<c_void> = std::sync::atomic::AtomicPtr::new(std::ptr::null_mut());
/// Whether Gestos may move windows, as the main thread last found.
static TRUSTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Whether the Space in front is tiled, as tiling last found, for the menu and Settings.
static TILED_HERE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Each screen's room for windows, read on the main thread, which AppKit asks for.
static AREAS: std::sync::Mutex<Vec<Rect>> = std::sync::Mutex::new(Vec::new());

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFRunLoopGetCurrent() -> *const c_void;
    fn CFRunLoopRun();
    fn CFRunLoopWakeUp(run_loop: *mut c_void);
    fn CFRunLoopPerformBlock(run_loop: *mut c_void, mode: *const c_void, block: &block2::Block<dyn Fn()>);
    static kCFRunLoopDefaultMode: *const c_void;
}

/// Runs something with tiling's state, on the tiling thread, then notes whether the Space in front
/// is tiled.
fn with_tiles(run: impl FnOnce(&mut Tiles)) {
    TILES.with(|tiles| match tiles.try_borrow_mut() {
        Ok(mut tiles) => {
            if let Some(tiles) = tiles.as_mut() {
                run(tiles);
                TILED_HERE.store(tiles.tiler.is_tiled_here(), std::sync::atomic::Ordering::Relaxed);
            }
        }
        Err(_) => eprintln!("gestos: Skipped a window change that came while another was handled."),
    });
}

/// Runs something on the tiling thread, from any other, once it's free.
fn on_tiles(work: impl FnOnce() + Send + 'static) {
    let run_loop = TILE_LOOP.load(std::sync::atomic::Ordering::Acquire);
    if run_loop.is_null() {
        return;
    }
    let work = std::cell::Cell::new(Some(work));
    let block = RcBlock::new(move || {
        if let Some(work) = work.take() {
            objc2::rc::autoreleasepool(|_| work());
        }
    });
    unsafe {
        CFRunLoopPerformBlock(run_loop, kCFRunLoopDefaultMode, &block);
        CFRunLoopWakeUp(run_loop);
    }
}

/// Starts the tiling thread, with its tiler, and waits until it takes work.
fn start_tiling_thread() -> Result<(), String> {
    let (ready, started) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("tiling".to_string())
        .spawn(move || {
            // Above the apps' own work, as windows follow the pointer while one is dragged.
            unsafe { libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_USER_INITIATED, 0) };
            let tiler = match Tiler::new() {
                Ok(tiler) => tiler,
                Err(e) => {
                    let _ = ready.send(Err(e));
                    return;
                }
            };
            TILES.with(|tiles| {
                *tiles.borrow_mut() = Some(Tiles {
                    tiler,
                    observers: HashMap::new(),
                    watched: HashSet::new(),
                    check_pending: false,
                    drag_pending: false,
                    moving: None,
                    moving_app: None,
                    moving_steps: (0, std::time::Duration::ZERO),
                    resizing: None,
                    moved_by: (0.0, 0.0),
                    resize_way: None,
                })
            });
            TILE_LOOP.store(unsafe { CFRunLoopGetCurrent() } as *mut c_void, std::sync::atomic::Ordering::Release);
            let _ = ready.send(Ok(()));
            unsafe { CFRunLoopRun() };
        })
        .map_err(|e| e.to_string())?;
    started.recv().map_err(|e| e.to_string())?
}

/// How long the main thread or tiling may take to answer before the watchdog says so.
const STALL: std::time::Duration = std::time::Duration::from_secs(3);

/// Asks the main thread and the tiling thread to answer every second, and says in the log when one
/// doesn't for a while, and when it does again. While the main thread doesn't, the mouse works as
/// without Gestos, as nothing would draw or run a gesture.
fn start_watchdog() {
    use std::sync::atomic::{AtomicU64, Ordering};
    static MAIN_SEEN: AtomicU64 = AtomicU64::new(0);
    static TILES_SEEN: AtomicU64 = AtomicU64::new(0);
    let started = std::time::Instant::now();
    let now = move || started.elapsed().as_millis() as u64;
    let result = std::thread::Builder::new().name("watchdog".to_string()).spawn(move || {
        let mut main_stalled = false;
        let mut tiles_stalled = false;
        loop {
            std::thread::sleep(std::time::Duration::from_secs(1));
            // As Gestos quits, the main thread waits for tiling on purpose, and says itself when
            // tiling takes too long.
            if windows::QUITTING.load(Ordering::Relaxed) {
                return;
            }
            on_main(Box::new(move || MAIN_SEEN.store(now(), Ordering::Relaxed)));
            on_tiles(move || TILES_SEEN.store(now(), Ordering::Relaxed));
            let stall = STALL.as_millis() as u64;
            let main_late = now().saturating_sub(MAIN_SEEN.load(Ordering::Relaxed));
            if main_late > stall && !main_stalled {
                main_stalled = true;
                crate::mouse::set_main_stalled(true);
                eprintln!("gestos: The main thread hasn't answered for {} seconds, so the mouse works as without Gestos until it does.", main_late / 1000);
            } else if main_late <= stall && main_stalled {
                main_stalled = false;
                crate::mouse::set_main_stalled(false);
                println!("gestos: The main thread answers again.");
            }
            // macOS can take Gestos's permission to send events away while it runs, as when its
            // app is replaced. Changing events then makes macOS refuse them, and a trackpad
            // gesture under way never ends, so the Mac takes no clicks until it gives up. The tap
            // is removed at once, here, as the main thread may be waiting on something.
            if crate::mouse::is_on() && !crate::mouse::may_send_events() {
                crate::mouse::stop();
                on_main(Box::new(|| {
                    with_state(|state| {
                        if state.tapping {
                            stop_tapping(state, "macOS no longer lets Gestos send clicks and keys");
                        }
                    })
                }));
            }
            let tiles_late = now().saturating_sub(TILES_SEEN.load(Ordering::Relaxed));
            if tiles_late > stall && !tiles_stalled {
                tiles_stalled = true;
                eprintln!("gestos: Tiling hasn't answered for {} seconds; an app may not be answering it.", tiles_late / 1000);
            } else if tiles_late <= stall && tiles_stalled {
                tiles_stalled = false;
                println!("gestos: Tiling answers again.");
            }
        }
    });
    if let Err(e) = result {
        eprintln!("gestos: The watchdog didn't start: {e}");
    }
}

/// Tells the windows something changed, from the tiling thread.
fn tell_changed() {
    on_main(Box::new(|| with_state(|state| notify(state))));
}

/// Runs something with the app's state, unless it's in use already, which only a mistake would
/// cause, as everything runs on the main thread one thing at a time.
fn with_state(run: impl FnOnce(&mut State)) {
    STATE.with(|state| match state.try_borrow_mut() {
        Ok(mut state) => {
            if let Some(state) = state.as_mut() {
                run(state);
            }
        }
        Err(_) => eprintln!("gestos: Skipped an event that came while another was handled."),
    });
}

fn mtm() -> MainThreadMarker {
    MainThreadMarker::new().expect("on the main thread")
}

/// Runs something on the main thread after a while.
fn after(seconds: f64, run: impl Fn() + 'static) {
    let block = RcBlock::new(move |_timer: NonNull<NSTimer>| run());
    unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(seconds, false, &block) };
}

fn every(seconds: f64, run: impl Fn() + 'static) {
    let block = RcBlock::new(move |_timer: NonNull<NSTimer>| run());
    unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(seconds, true, &block) };
}

/// Each screen's room for windows, without the menu bar and the Dock, from the top left of the
/// main screen.
pub(crate) fn screen_areas() -> Vec<Rect> {
    if objc2_foundation::MainThreadMarker::new().is_none() {
        return AREAS.lock().map(|areas| areas.clone()).unwrap_or_default();
    }
    let screens = NSScreen::screens(mtm());
    let Some(main) = screens.iter().next() else { return Vec::new() };
    let main_height = main.frame().size.height;
    screens
        .iter()
        .map(|screen| {
            let area = screen.visibleFrame();
            windows::flip(Rect::new(area.origin.x, area.origin.y, area.size.width, area.size.height), main_height)
        })
        .collect()
}

/// Reads the screens' room for windows again, on the main thread, for tiling to use.
fn refresh_areas() {
    let areas = screen_areas();
    let changed = match AREAS.lock() {
        Ok(mut kept) => {
            let changed = !kept.is_empty() && *kept != areas;
            *kept = areas;
            changed
        }
        Err(_) => false,
    };
    if changed {
        screens_changed();
    }
}

/// How long macOS gets to move windows to the screens there are now, before they're tiled again.
/// Longer than the extension's `MONITORS_SETTLE_MS`, as apps move their own windows here.
const SCREENS_SETTLE: f64 = 1.0;

/// Tiles again once the screens have stopped changing, as a display plugged in changes them
/// several times.
fn screens_changed() {
    use std::sync::atomic::{AtomicU64, Ordering};
    static CHANGES: AtomicU64 = AtomicU64::new(0);
    let change = CHANGES.fetch_add(1, Ordering::Relaxed) + 1;
    on_tiles(move || {
        after(SCREENS_SETTLE, move || {
            if CHANGES.load(Ordering::Relaxed) != change {
                return;
            }
            println!("gestos: The screens changed; tiling them again.");
            with_tiles(|tiles| {
                tiles.tiler.screens_changed(&screen_areas());
                after_arrange(tiles);
            });
        });
    });
}

fn open_file(path: &std::path::Path) {
    let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
    NSWorkspace::sharedWorkspace().openURL(&url);
}

/// Opens Privacy & Security at Accessibility, after asking macOS to list Gestos there.
pub fn open_accessibility_settings() {
    windows::is_trusted(true);
    if let Some(url) = NSURL::URLWithString(&NSString::from_str(ACCESSIBILITY_SETTINGS)) {
        NSWorkspace::sharedWorkspace().openURL(&url);
    }
}

/// Whether Gestos isn't given the Accessibility permission because macOS keeps it for an earlier
/// build, signed another way, which turning it off and on in Settings doesn't change.
pub fn permission_kept_for_another_build() -> bool {
    !is_trusted() && crate::permission::given_to_another_build()
}

/// Takes Gestos out of the Accessibility list, with the permission kept for another build, then
/// lists it again, off, and opens Settings there, so the user only has to turn it on.
pub fn reset_accessibility() {
    match crate::permission::reset() {
        Ok(()) => println!("gestos: Took Gestos out of the Accessibility list, so this build can be given the permission."),
        Err(e) => eprintln!("gestos: Couldn't reset the Accessibility permission: {e}"),
    }
    open_accessibility_settings();
    with_state(|state| notify(state));
}

pub fn open_gestures_file() {
    crate::gestures::make_file_if_missing();
    open_file(&crate::gestures::path());
}

pub fn open_log() {
    open_file(&crate::log_path());
}

/// Tells the app's windows that something they show changed, such as tiling being switched on
/// with the shortcut.
fn notify(state: &State) {
    if let Some(changed) = state.changed {
        changed();
    }
}

/// Starts Gestos: the shortcut, the right button, and watching windows. The app's windows are
/// told through `changed` when what they show changes. With `ask`, macOS asks for the Accessibility
/// permission now; the welcome window asks for it later, once it has said why.
pub fn start(changed: Option<extern "C" fn()>, drawn: Option<extern "C" fn(*const std::ffi::c_char)>, ask: bool) {
    let mtm = mtm();
    windows::limit_waits();
    refresh_areas();
    if let Err(e) = start_tiling_thread() {
        eprintln!("gestos: Can't tile: {e}");
        return;
    }

    let trusted = windows::is_trusted(ask);
    TRUSTED.store(trusted, std::sync::atomic::Ordering::Relaxed);
    println!("gestos: Started. {}", if trusted { "Gestos may control windows." } else { "Waiting for the Accessibility permission." });
    if trusted {
        crate::permission::remember_given();
    } else {
        // Off the main thread, as codesign takes a moment.
        std::thread::spawn(|| {
            if crate::permission::given_to_another_build() {
                println!("gestos: macOS keeps the Accessibility permission for an earlier build of Gestos, signed another way, so turning it off and on doesn't help. Remove Gestos from the list and add it again, or reset the permission in Settings.");
                tell_changed();
            }
        });
    }

    let keep = watch_workspace().into_iter().chain(watch_mouse()).chain(watch_own_windows()).collect();
    STATE.with(|state| {
        *state.borrow_mut() = Some(State {
            hotkey: None,
            shortcut_paused: false,
            trusted,
            gestures: Gestures::new(),
            trail: Trail::new(mtm),
            gesture_start: None,
            tapping: false,
            tap_offs: Vec::new(),
            tap_resting_until: None,
            changed,
            drawn,
            recording: false,
            locked: windows::screen_is_locked(),
            stopped: false,
            notice: None,
            choose: None,
            choosing: None,
            wheel_panel: None,
            wheeling: None,
            _keep: keep,
        })
    });

    hotkey::when_pressed(toggle);
    crate::gestures::make_file_if_missing();
    with_state(|state| {
        // So the mouse draws with the button chosen from the start.
        state.gestures.load();
        start_tapping(state);
        let settings = settings::load();
        state.stopped = settings.gestures_stopped;
        if state.stopped {
            println!("gestos: Mouse gestures are off, as Settings has them.");
        }
        hold_back(state);
        register_shortcut(state, &settings.tile_shortcut);
        crate::trackpad::set_fingers(settings.trackpad_fingers);
        crate::trackpad::set_four_fingers(settings.four_fingers);
        let trackpads = crate::trackpad::start();
        println!("gestos: Trackpads that can draw gestures: {trackpads}.");
        crate::trackpad::watch_devices(|| read_trackpads_again("The trackpads changed", 1.0));
        if state.trusted {
            on_tiles(|| with_tiles(|tiles| {
                sync_observers(tiles);
                tiles.tiler.fix_reopened(&screen_areas());
            }));
        }
        set_automatic(state, &settings);
    });
    // The screens' room for windows, as screens and the Dock change, for tiling.
    keep_areas_fresh();
    watch_lock();
    start_watchdog();
    // Apps that weren't ready to be watched yet are tried again, and the permission is checked
    // until it's given.
    every(2.0, || {
        with_state(|state| {
            refresh_areas();
            let trusted = windows::is_trusted(false);
            if trusted != state.trusted {
                state.trusted = trusted;
                TRUSTED.store(trusted, std::sync::atomic::Ordering::Relaxed);
                println!("gestos: {}", if trusted { "Gestos may control windows now." } else { "Gestos may no longer control windows." });
                if trusted {
                    crate::permission::remember_given();
                    set_automatic(state, &settings::load());
                }
                notify(state);
            }
            // Without leave to send events, the tap holds up every event, so it's removed.
            if state.tapping && !crate::mouse::may_send_events() {
                stop_tapping(state, "macOS no longer lets Gestos send clicks and keys");
            }
            start_tapping(state);
        });
        on_tiles(|| with_tiles(sync_observers));
    });
}

/// Reads the screens' room again when they change, as tiling uses it.
fn keep_areas_fresh() {
    let block = RcBlock::new(|_note: NonNull<NSNotification>| refresh_areas());
    let token = unsafe {
        objc2_foundation::NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
            Some(objc2_app_kit::NSApplicationDidChangeScreenParametersNotification),
            None,
            None,
            &block,
        )
    };
    // Kept for as long as Gestos runs.
    std::mem::forget(token);
}

/// Ends tiling as Gestos quits, so windows get their sizes back.
pub fn stop() {
    refresh_areas();
    // Tiling leaves Gestos's own windows alone now, as the main thread waits here.
    windows::QUITTING.store(true, std::sync::atomic::Ordering::Relaxed);
    let (done, wait) = std::sync::mpsc::channel();
    on_tiles(move || {
        with_tiles(|tiles| tiles.tiler.stop(&screen_areas()));
        let _ = done.send(());
    });
    if wait.recv_timeout(std::time::Duration::from_secs(3)).is_err() {
        eprintln!("gestos: Tiling didn't finish putting windows back in time.");
    }
    println!("gestos: Quit.");
}

pub fn is_trusted() -> bool {
    let mut trusted = false;
    with_state(|state| trusted = state.trusted);
    trusted
}

pub fn is_tiling() -> bool {
    TILED_HERE.load(std::sync::atomic::Ordering::Relaxed)
}

/// The settings as the settings window shows them: the Mac's own, and whether the path is drawn,
/// which is in the gestures' file, as on Linux.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct SettingsView {
    pub window_gap: u32,
    pub tile_shortcut: String,
    #[serde(default)]
    pub tile_automatically: bool,
    #[serde(default)]
    pub never_minimized: Vec<String>,
    #[serde(default)]
    pub trackpad_fingers: u8,
    #[serde(default)]
    pub four_fingers: settings::FourFingers,
    #[serde(default)]
    pub shortcut_label: String,
    #[serde(flatten)]
    pub gestures: crate::gestures::GestureOptions,
}

pub fn settings_view() -> SettingsView {
    let settings = settings::load();
    let mut gestures = None;
    with_state(|state| gestures = Some(state.gestures.options()));
    SettingsView {
        shortcut_label: crate::keycodes::label(&settings.tile_shortcut).unwrap_or_default(),
        window_gap: settings.window_gap,
        tile_automatically: settings.tile_automatically,
        never_minimized: settings.never_minimized,
        trackpad_fingers: settings.trackpad_fingers,
        four_fingers: settings.four_fingers,
        tile_shortcut: settings.tile_shortcut,
        gestures: gestures.unwrap_or_else(|| crate::gestures::Gestures::new().options()),
    }
}

/// Saves what the settings window changed, and uses it at once: the shortcut is registered again,
/// and tiles get the new gap.
pub fn save_settings(view: &SettingsView) -> Result<(), String> {
    settings::parse_shortcut(&view.tile_shortcut)?;
    let saved = settings::Settings {
        window_gap: view.window_gap.min(100),
        tile_shortcut: view.tile_shortcut.clone(),
        tile_automatically: view.tile_automatically,
        never_minimized: view.never_minimized.clone(),
        trackpad_fingers: view.trackpad_fingers,
        four_fingers: view.four_fingers,
        // Not one of the window's settings; it's kept as it is.
        gestures_stopped: settings::load().gestures_stopped,
    };
    crate::trackpad::set_fingers(saved.trackpad_fingers);
    crate::trackpad::set_four_fingers(saved.four_fingers);
    settings::save(&saved).map_err(|e| format!("Couldn't save the settings: {e}"))?;
    let mut result = Ok(());
    with_state(|state| {
        if let Err(e) = state.gestures.set_options(&view.gestures) {
            result = Err(e);
        }
        state.hotkey = None;
        if !state.shortcut_paused {
            register_shortcut(state, &saved.tile_shortcut);
        }
        let gap = saved.window_gap as f64;
        on_tiles(move || {
            with_tiles(|tiles| {
                if tiles.tiler.any() && tiles.tiler.gap() != gap {
                    tiles.tiler.set_gap(gap);
                    arrange(tiles);
                }
            })
        });
        set_automatic(state, &saved);
        notify(state);
    });
    result
}

/// Saves the debugging report, and gives back where it is.
pub fn report() -> Result<String, String> {
    let mut report = None;
    with_state(|state| {
        let app = NSWorkspace::sharedWorkspace()
            .frontmostApplication()
            .and_then(|app| app.bundleIdentifier())
            .map(|id| id.to_string());
        report = Some(crate::housekeeping::ReportState { tapping: state.tapping, tiling: is_tiling(), trusted: state.trusted, app });
    });
    Ok(crate::housekeeping::report(&report.ok_or("Gestos hasn't started")?))
}

/// Tiles every Space, or only those chosen, as the setting says. Needs the permission, as
/// tiling moves other apps' windows.
fn set_automatic(state: &mut State, settings: &settings::Settings) {
    if !state.trusted {
        return;
    }
    let (automatic, gap) = (settings.tile_automatically, settings.window_gap as f64);
    let never_minimized = settings.never_minimized.clone();
    on_tiles(move || {
        with_tiles(|tiles| {
            sync_observers(tiles);
            tiles.tiler.never_minimized = never_minimized;
            tiles.tiler.set_automatic(automatic, gap, &screen_areas());
            // The Spaces tiled before Gestos started again, as after an update, once.
            tiles.tiler.restore(gap, &screen_areas());
            after_arrange(tiles);
        });
        tell_changed();
    });
}

/// Before Gestos closes a window, makes it full screen or zooms it, a tiled one gets its own size
/// back, and its app a moment to take it, so the app saves that size and not the tile's. Called
/// from the thread running a gesture's actions, which waits for it.
pub fn give_back_size(window: windows::WindowId, why: crate::tiling::Before) -> bool {
    let (done, wait) = std::sync::mpsc::channel();
    on_tiles(move || {
        let mut given = false;
        with_tiles(|tiles| {
            given = tiles.tiler.give_back_size(window, why, &screen_areas());
            if given {
                arrange(tiles);
            }
        });
        let _ = done.send(given);
    });
    wait.recv_timeout(std::time::Duration::from_secs(2)).unwrap_or(false)
}

/// A window closed through Gestos that's still open a while later, as one asking whether to save
/// is, joins its tiles again, as GNOME's does.
pub fn rejoin_later() {
    on_tiles(|| {
        after(5.2, || {
            with_tiles(|tiles| {
                if tiles.tiler.app_opened_windows(&screen_areas()) {
                    after_arrange(tiles);
                }
            })
        })
    });
}

/// Hands the next drawing to the draw window, while it's open.
pub fn record_drawing(recording: bool) {
    with_state(|state| state.recording = recording);
}

/// Lets go of the shortcut while a new one is typed in the settings window, so typing the one in
/// use doesn't switch tiling.
pub fn pause_shortcut(paused: bool) {
    with_state(|state| {
        state.shortcut_paused = paused;
        if paused {
            state.hotkey = None;
        } else {
            register_shortcut(state, &settings::load().tile_shortcut);
        }
    });
}

/// Catches the right button, once Gestos may.
fn start_tapping(state: &mut State) {
    if state.tapping || !state.trusted || !crate::mouse::may_send_events() {
        return;
    }
    if state.tap_resting_until.is_some_and(|until| std::time::Instant::now() < until) {
        return;
    }
    match crate::mouse::start() {
        Ok(()) => {
            state.tapping = true;
            println!("gestos: Gestures are drawn with the right button.");
        }
        Err(e) => eprintln!("gestos: {e}"),
    }
}

/// Removes the tap, so the mouse works as without Gestos, and says why. It's started again once
/// Gestos may, by the check every two seconds.
fn stop_tapping(state: &mut State, why: &str) {
    crate::mouse::stop();
    state.tapping = false;
    state.trail.hide();
    println!("gestos: {why}, so the mouse works as without Gestos until it's fixed.");
    notify(state);
}

/// How many times macOS may switch the tap off in a while before it's left off for a moment, as
/// something keeps it from answering in time. A Mac that's busy for a while, as after waking,
/// switches it off every few seconds, and each time it's on again every click waits for it.
const TAP_OFFS: usize = 3;
const TAP_OFFS_WITHIN: std::time::Duration = std::time::Duration::from_secs(60);
const TAP_REST: std::time::Duration = std::time::Duration::from_secs(30);

/// macOS switched the tap off: it took too long to answer, or Gestos may no longer send events.
/// It's switched on again, unless Gestos may not, or it keeps happening, as switching it back on
/// each time holds up every event.
pub fn tap_switched_off() {
    with_state(|state| {
        if !state.tapping {
            return;
        }
        if !crate::mouse::may_send_events() {
            return stop_tapping(state, "macOS switched the mouse tap off, and no longer lets Gestos send clicks and keys");
        }
        let now = std::time::Instant::now();
        state.tap_offs.retain(|at| now.duration_since(*at) < TAP_OFFS_WITHIN);
        state.tap_offs.push(now);
        if state.tap_offs.len() >= TAP_OFFS {
            state.tap_offs.clear();
            state.tap_resting_until = Some(now + TAP_REST);
            return stop_tapping(state, "macOS keeps switching the mouse tap off; it's left off for 30 seconds");
        }
        eprintln!("gestos: macOS switched the mouse tap off; switching it on again.");
        crate::mouse::enable();
    });
}

type Work = Box<dyn FnOnce() + Send>;

#[link(name = "System")]
extern "C" {
    static _dispatch_main_q: c_void;
    fn dispatch_async_f(queue: *const c_void, context: *mut c_void, work: extern "C" fn(*mut c_void));
}

extern "C" fn run_work(context: *mut c_void) {
    let work = unsafe { Box::from_raw(context as *mut Work) };
    work();
}

/// Runs something on the main thread, from any other.
pub fn on_main(work: Work) {
    let context = Box::into_raw(Box::new(work)) as *mut c_void;
    unsafe { dispatch_async_f(&_dispatch_main_q as *const c_void, context, run_work) };
}

/// What the mouse tap saw, handed to the main thread, as it must answer at once.
pub fn hand_over(drawing: Drawing) {
    match drawing {
        // Moving a window goes straight to the tiling thread, which moves it, not by the main
        // thread, which may be busy: every step waits for the one before.
        Drawing::MoveStarted | Drawing::MovedBy(..) | Drawing::MoveEnded => on_moving(drawing),
        _ => on_main(Box::new(move || with_state(|state| on_drawing(state, drawing)))),
    }
}

fn on_moving(drawing: Drawing) {
    match drawing {
        Drawing::MoveStarted => {
            let pointer_x = crate::trackpad::pointer().0;
            on_tiles(move || with_tiles(|tiles| start_moving(tiles, pointer_x)));
        }
        Drawing::MovedBy(dx, dy) => on_tiles(move || {
            with_tiles(|tiles| {
                if let Some((window, (x, y), (px, py))) = &tiles.moving {
                    let started = std::time::Instant::now();
                    if let Some((frame, area, side)) = tiles.resizing {
                        let way = match tiles.resize_way {
                            Some(way) => way,
                            // Which way they went first, once they've gone far enough to tell.
                            None if dx.abs().max(dy.abs()) < RESIZE_WAY_DISTANCE => return,
                            None => *tiles.resize_way.insert(if dx.abs() > dy.abs() { ResizeWay::Width } else { ResizeWay::Size }),
                        };
                        // Up and right make it bigger, down and left smaller.
                        let by = match way {
                            ResizeWay::Size => -dy,
                            ResizeWay::Width => dx,
                        };
                        window.set_frame(match (side, way) {
                            (Some(left), _) => resized_snapped(frame, by, area, left),
                            (None, ResizeWay::Size) => resized(frame, by, area),
                            (None, ResizeWay::Width) => resized_width(frame, by, area),
                        });
                    } else {
                        // In steps, as each one waits for the app to move the window.
                        let (dx, dy) = ((dx / MOVE_STEP).round() * MOVE_STEP, (dy / MOVE_STEP).round() * MOVE_STEP);
                        if (dx, dy) == tiles.moved_by {
                            return;
                        }
                        tiles.moved_by = (dx, dy);
                        window.move_to(x + dx, y + dy);
                        // The pointer comes along, so the window is still under it when it's let go.
                        unsafe { CGWarpMouseCursorPosition(CGPointValue { x: px + dx, y: py + dy }) };
                    }
                    tiles.moving_steps.0 += 1;
                    tiles.moving_steps.1 += started.elapsed();
                }
            });
            crate::trackpad::moved();
        }),
        Drawing::MoveEnded => on_tiles(|| {
            with_tiles(|tiles| {
                if let Some((window, ..)) = tiles.moving.take() {
                    let (steps, took) = std::mem::take(&mut tiles.moving_steps);
                    let each = if steps > 0 { took.as_millis() / steps as u128 } else { 0 };
                    tiles.resize_way = None;
                    let how = if tiles.resizing.take().is_some() { "resized" } else { "moved" };
                    println!(
                        "gestos: Window {} was {how} with the trackpad, in {steps} steps of {each} ms.",
                        window.window_id().unwrap_or(0)
                    );
                }
                if let Some(app) = tiles.moving_app.take() {
                    app.set_enhanced_interface(true);
                }
                if tiles.tiler.mouse_released() {
                    arrange(tiles);
                }
            });
            crate::trackpad::moved();
        }),
        _ => {}
    }
}

fn on_drawing(state: &mut State, drawing: Drawing) {
    match drawing {
        Drawing::Started(x, y, on_trackpad) => {
            state.gesture_start = Some((x, y));
            if state.gestures.show_path() {
                state.trail.start(mtm(), x, y, on_trackpad);
            }
        }
        Drawing::Moved(x, y) => state.trail.add(x, y),
        Drawing::Cancelled => state.trail.hide(),
        Drawing::MoveStarted | Drawing::MovedBy(..) | Drawing::MoveEnded => {}
        // Both buttons show the overview, which is Mission Control on the Mac.
        Drawing::Chord => {
            state.trail.hide();
            if windows::screen_is_locked() {
                println!("gestos: Ignoring a click because the screen is locked.");
                return;
            }
            println!("gestos: Both buttons were pressed: Mission Control.");
            let context = crate::actions::Context { gesture: "Show Overview".to_string(), app: None, activated: None };
            crate::actions::run(vec![crate::config::ActionType::ShowOverview], context);
        }
        Drawing::Finished(points, modifiers) => {
            state.trail.hide();
            // Asked now, as the screen may have locked while it was drawn.
            if windows::screen_is_locked() {
                println!("gestos: Ignoring a gesture because the screen is locked.");
                return;
            }
            // The draw window takes it, as the Linux editor does, rather than running it.
            if state.recording {
                state.recording = false;
                let drawing = serde_json::json!({
                    "points": points.iter().map(|p| [p.x, p.y]).collect::<Vec<_>>(),
                    "held": crate::editing::Held::from(modifiers),
                });
                println!("gestos: A gesture was drawn for the draw window.");
                if let (Some(drawn), Ok(json)) = (state.drawn, std::ffi::CString::new(drawing.to_string())) {
                    drawn(json.as_ptr());
                }
                return;
            }
            // With "Target App" set to "App Under Pointer", the gesture is for the app of the
            // window under the pointer where it started, which is made active before an action
            // that acts on the active app. Otherwise, or with no window there, it's for the app in
            // front.
            let start = state.gesture_start.take();
            let under = start
                .filter(|_| state.gestures.options().act_on_window_under_pointer)
                .and_then(|(x, y)| windows::window_under(x, y));
            let app = match &under {
                Some(window) => windows::bundle_id(window.pid()),
                None => front_app(),
            };
            // The app came to the front while it was drawn.
            if state.gestures.is_paused(app.as_deref()) {
                println!("gestos: Not running the gesture, as gestures are disabled in {}.", app.as_deref().unwrap_or(""));
                return;
            }
            let mut candidates = state.gestures.candidates(&points, modifiers, app.as_deref());
            match candidates.len() {
                0 => {
                    println!("gestos: The drawing ({} points) matches no gesture.", points.len());
                    show_notice(state, "questionmark.circle", "Gesture not recognized", false);
                }
                1 => run_gesture(state, candidates.remove(0), app, under),
                _ => {
                    let names: Vec<&str> = candidates.iter().map(|g| g.name.as_str()).collect();
                    println!("gestos: The drawing is close to {}; asking which.", names.join(", "));
                    offer_choice(state, candidates, app, under);
                }
            }
        }
    }
}

#[repr(C)]
struct CGPointValue {
    x: f64,
    y: f64,
}

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGWarpMouseCursorPosition(point: CGPointValue) -> i32;
}

/// How far four fingers move a window at a time.
const MOVE_STEP: f64 = 12.0;

/// What four fingers do with the window they resize, found by which way they go first: up or
/// down, its size, or left or right, its width.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ResizeWay {
    Size,
    Width,
}

/// How far four fingers go before which way they went tells what they do, in points on the screen.
const RESIZE_WAY_DISTANCE: f64 = 24.0;

/// The smallest four fingers make a window, unless it was smaller already.
const SMALLEST_RESIZED: f64 = 200.0;

/// A window four fingers resize: bigger on every side by how far they went up, or smaller by how
/// far they went down, around its middle. It stays on its screen, so it grows towards the room
/// there is once it reaches an edge, and gets no bigger than the screen.
fn resized(frame: Rect, by: f64, area: Rect) -> Rect {
    let size = |own: f64, most: f64| {
        let least = SMALLEST_RESIZED.min(own);
        (own + 2.0 * by).clamp(least, most.max(least))
    };
    let (width, height) = (size(frame.width, area.width), size(frame.height, area.height));
    let (cx, cy) = frame.center();
    let place = |middle: f64, size: f64, start: f64, span: f64| (middle - size / 2.0).min(start + span - size).max(start);
    Rect::new(place(cx, width, area.x, area.width), place(cy, height, area.y, area.height), width, height)
}

/// A window four fingers make wider by how far they went right, or narrower by how far they went
/// left, around its middle, as far as its screen holds it.
fn resized_width(frame: Rect, by: f64, area: Rect) -> Rect {
    let least = SMALLEST_RESIZED.min(frame.width);
    let width = (frame.width + 2.0 * by).clamp(least, area.width.max(least));
    let x = (frame.center().0 - width / 2.0).min(area.x + area.width - width).max(area.x);
    Rect::new(x, frame.y, width, frame.height)
}

/// A snapped window four fingers resize: only its edge away from the side it's snapped to moves,
/// so it stays snapped there, at its height.
fn resized_snapped(frame: Rect, by: f64, area: Rect, left: bool) -> Rect {
    let least = SMALLEST_RESIZED.min(frame.width);
    let width = (frame.width + 2.0 * by).clamp(least, area.width.max(least));
    let x = if left { frame.x } else { frame.x + frame.width - width };
    Rect::new(x, frame.y, width, frame.height)
}

/// Finds the window under the pointer as four fingers land, for them to move or resize, whether
/// it's active or not. One that's full screen, or that can't be moved, is left alone. Tiling takes
/// it as one moved with the mouse: the others make room for it as it goes.
fn start_moving(tiles: &mut Tiles, pointer_x: f64) {
    let (px, py) = crate::trackpad::pointer();
    let Some(window) = windows::window_under(px, py) else {
        println!("gestos: There's no window under the pointer to move.");
        return;
    };
    if window.is_full_screen() {
        println!("gestos: Window {} is full screen, so it isn't moved.", window.window_id().unwrap_or(0));
        return;
    }
    let Some(frame) = window.frame() else { return };
    // An app that animates every move would trail behind the fingers.
    if window.ax().is_some() {
        let app = windows::Element::app(window.pid());
        if app.enhanced_interface() && app.set_enhanced_interface(false) {
            tiles.moving_app = Some(app);
        }
    }
    tiles.moving_steps = (0, std::time::Duration::ZERO);
    tiles.moved_by = (0.0, 0.0);
    tiles.resize_way = None;
    tiles.resizing = crate::trackpad::resizes_windows()
        .then(|| {
            let areas = screen_areas();
            crate::tiling::area_of(frame, &areas).map(|area| (frame, area, crate::tiling::snapped_side(frame, &areas)))
        })
        .flatten();
    tiles.tiler.mouse_pressed(pointer_x);
    tiles.tiler.resizing = tiles.resizing.is_some();
    tiles.moving = Some((window, (frame.x, frame.y), (px, py)));
}

/// The app in front, by its bundle ID.
fn front_app() -> Option<String> {
    NSWorkspace::sharedWorkspace().frontmostApplication().and_then(|app| app.bundleIdentifier()).map(|id| id.to_string())
}

/// Holds the mouse back while mouse gestures are off, and the mouse and the trackpad while gestures
/// are disabled in the app in front, so they work as without Gestos.
fn hold_back(state: &mut State) {
    let app = front_app();
    let paused = state.gestures.is_paused(app.as_deref()) || state.locked;
    crate::mouse::hold_back(state.stopped || paused, paused);
}

/// Shows a message at the bottom of the screen the pointer is on, with an SF Symbol, as the GNOME
/// extension's panel does. A failure shows longer, and stands out.
fn show_notice(state: &State, symbol: &str, text: &str, failed: bool) {
    let Some(notice) = state.notice else { return };
    let json = serde_json::json!({ "symbol": symbol, "text": text, "failed": failed });
    if let Ok(json) = std::ffi::CString::new(json.to_string()) {
        notice(json.as_ptr());
    }
}

/// Runs a gesture, and says so. The window it's for, under the pointer, is made active first when
/// its actions act on the active app.
fn run_gesture(state: &mut State, gesture: crate::config::Gesture, app: Option<String>, target: Option<Win>) {
    println!("gestos: \"{}\" in {}.", gesture.name, app.as_deref().unwrap_or("an unknown app"));
    // The wheel's action is the one that's run and said, once it's picked.
    if let Some(crate::config::ActionType::OpenActionWheel(id)) = gesture.actions.first() {
        return open_wheel(state, id, app, target);
    }
    let mut activated = None;
    if let Some(window) = &target {
        if gesture.actions.iter().any(|action| action.acts_on_active_app()) {
            if window.activate() {
                activated = window.window_id();
            } else {
                println!("gestos: The window under the pointer couldn't be made active.");
            }
        }
    }
    let options = crate::catalog::options();
    // As its row shows it: its action's own symbol, or its category's.
    let symbol = match (crate::catalog::gesture_category(&gesture, &options), gesture.actions.first()) {
        (Some(category), Some(action)) => crate::catalog::action_symbol(action, category),
        (Some(category), None) => category.symbol(),
        (None, _) => "hand.draw",
    };
    show_notice(state, symbol, &gesture.name, false);
    let context = crate::actions::Context { gesture: gesture.name.clone(), app, activated };
    crate::actions::run(gesture.actions, context);
}

/// Offers the gestures a drawing is close to, at the pointer, to choose which runs. Without the
/// window to offer them in, the closest runs.
fn offer_choice(state: &mut State, candidates: Vec<crate::config::Gesture>, app: Option<String>, target: Option<Win>) {
    let Some(choose) = state.choose else {
        let closest = candidates.into_iter().next().expect("several");
        return run_gesture(state, closest, app, target);
    };
    let options = crate::catalog::options();
    let entries: Vec<serde_json::Value> = candidates
        .iter()
        .map(|g| {
            serde_json::json!({
                "name": g.name,
                "description": g.actions.first().map(|action| crate::editing::describe(action, &options)).unwrap_or_default(),
                "points": g.points.iter().map(|p| [p.x, p.y]).collect::<Vec<_>>(),
            })
        })
        .collect();
    state.choosing = Some((candidates, app, target));
    if let Ok(json) = std::ffi::CString::new(serde_json::Value::Array(entries).to_string()) {
        choose(json.as_ptr());
    }
}

/// Runs the gesture chosen from those offered, by its place among them, or none, if it's negative.
pub fn chosen(index: i32) {
    with_state(|state| {
        let Some((mut candidates, app, target)) = state.choosing.take() else { return };
        match usize::try_from(index).ok().filter(|index| *index < candidates.len()) {
            Some(index) => run_gesture(state, candidates.swap_remove(index), app, target),
            None => println!("gestos: No gesture was chosen."),
        }
    });
}

/// What a wheel's slot is called and shown with: as the gestures window names its action, but
/// shortcuts by what they do, as there's little room.
fn shown_slot(action: &crate::config::ActionType, options: &[crate::catalog::ActionOption]) -> serde_json::Value {
    use crate::config::ActionType;
    let option = crate::catalog::option_of(action, options);
    let category = option.as_ref().map_or(crate::catalog::Category::Other, |option| option.category);
    let label = match (action, &option) {
        (ActionType::Keypress(_) | ActionType::OpenActionWheel(_), _) | (_, None) => crate::action_wheels::slot_label(action),
        (_, Some(option)) => option.name.clone(),
    };
    serde_json::json!({
        "label": label,
        "symbol": crate::catalog::action_symbol(action, category),
        "opensWheel": matches!(action, ActionType::OpenActionWheel(_)),
    })
}

/// Opens an action wheel at the pointer, to run the action picked in it. Without the window to
/// show it in, nothing runs, and that's said.
fn open_wheel(state: &mut State, id: &str, app: Option<String>, target: Option<Win>) {
    let settings = crate::action_wheels::current();
    let Some(wheel) = settings.find(id) else {
        println!("gestos: There's no action wheel \"{id}\".");
        return show_notice(state, "exclamationmark.triangle", "This action wheel was removed", true);
    };
    if wheel.slots.iter().all(Option::is_none) {
        let problem = format!("The wheel \"{}\" has no actions yet", wheel.name);
        return show_notice(state, "exclamationmark.triangle", &problem, true);
    }
    let Some(show) = state.wheel_panel else {
        return show_notice(state, "exclamationmark.triangle", "The action wheel couldn't be shown", true);
    };
    println!("gestos: Opening the action wheel \"{}\".", wheel.name);
    let options = crate::catalog::options();
    let slots: Vec<serde_json::Value> = wheel
        .slots
        .iter()
        .map(|slot| slot.as_ref().map_or(serde_json::Value::Null, |action| shown_slot(action, &options)))
        .collect();
    let json = serde_json::json!({
        "name": wheel.name,
        "slots": slots,
        "swipe": settings.swipe,
        "closeAfterMs": settings.close_after_millis(),
    });
    state.wheeling = Some((wheel, app, target));
    if let Ok(json) = std::ffi::CString::new(json.to_string()) {
        show(json.as_ptr());
    }
}

/// Runs the action picked in the wheel shown, by its slot, or none, if it's negative. A slot that
/// opens another wheel opens it in its place.
pub fn wheel_chosen(slot: i32) {
    with_state(|state| {
        let Some((wheel, app, target)) = state.wheeling.take() else { return };
        let Some(action) = usize::try_from(slot).ok().and_then(|slot| wheel.slots.get(slot).cloned().flatten()) else {
            println!("gestos: The action wheel was closed without an action.");
            return;
        };
        if let crate::config::ActionType::OpenActionWheel(next) = &action {
            return open_wheel(state, next, app, target);
        }
        let chosen = crate::config::Gesture {
            id: String::new(),
            name: wheel.name.clone(),
            raw_movement: String::new(),
            points: Vec::new(),
            actions: vec![action],
            is_custom: false,
            is_modified: false,
            is_deleted: false,
            modifiers: Default::default(),
            apps: Vec::new(),
        };
        run_gesture(state, chosen, app, target);
    });
}

/// Where action wheels are shown.
pub fn set_wheel_panel(show: Option<extern "C" fn(*const std::ffi::c_char)>) {
    with_state(|state| state.wheel_panel = show);
}

/// Where messages and the gestures to choose from are shown.
pub fn set_panels(notice: Option<extern "C" fn(*const std::ffi::c_char)>, choose: Option<extern "C" fn(*const std::ffi::c_char)>) {
    with_state(|state| {
        state.notice = notice;
        state.choose = choose;
    });
}

/// Shows what a command printed, for a step that shows it, for its seconds, in a fixed-width
/// font, as the GNOME extension does.
pub fn show_printed(text: String, seconds: u32) {
    with_state(|state| {
        let Some(notice) = state.notice else { return };
        let json = serde_json::json!({ "symbol": "terminal", "text": text, "failed": false, "printed": seconds });
        if let Ok(json) = std::ffi::CString::new(json.to_string()) {
            notice(json.as_ptr());
        }
    });
}

/// Says that an action failed, and why.
pub fn action_failed(problem: String) {
    with_state(|state| show_notice(state, "exclamationmark.triangle", &problem, true));
}

/// Whether gestures run, as the user left them.
pub fn is_running() -> bool {
    let mut running = true;
    with_state(|state| running = !state.stopped);
    running
}

/// Turns mouse gestures on or off, as "Mouse Gestures" in Settings does, and remembers it.
pub fn set_running(running: bool) {
    with_state(|state| {
        state.stopped = !running;
        let mut settings = settings::load();
        settings.gestures_stopped = !running;
        if let Err(e) = settings::save(&settings) {
            eprintln!("gestos: Couldn't remember that mouse gestures are {}: {e}", if running { "on" } else { "off" });
        }
        println!("gestos: Mouse gestures {}.", if running { "on" } else { "off" });
        hold_back(state);
        notify(state);
    });
}

/// Follows the apps gestures are disabled in, after they change.
pub fn paused_changed() {
    with_state(hold_back);
}

fn register_shortcut(state: &mut State, text: &str) {
    let shortcut = match settings::parse_shortcut(text) {
        Ok(shortcut) => shortcut,
        Err(e) => {
            eprintln!("gestos: The tile shortcut isn't used: {e}");
            return;
        }
    };
    if state.hotkey.as_ref().is_some_and(|hotkey| hotkey.shortcut == shortcut) {
        return;
    }
    state.hotkey = None;
    match hotkey::register(shortcut) {
        Ok(hotkey) => {
            println!("gestos: {text} switches tiling on and off.");
            state.hotkey = Some(hotkey);
        }
        Err(e) => eprintln!("gestos: {text} can't be used: {e}"),
    }
}

/// Switches tiling on or off. The settings are read again each time it's switched on.
pub fn toggle() {
    with_state(|state| {
        if !state.trusted {
            state.trusted = windows::is_trusted(true);
            if !state.trusted {
                println!("gestos: Can't tile without the Accessibility permission.");
                notify(state);
                return;
            }
        }
        let settings = settings::load();
        register_shortcut(state, &settings.tile_shortcut);
        let gap = settings.window_gap as f64;
        on_tiles(move || {
            with_tiles(|tiles| {
                sync_observers(tiles);
                tiles.tiler.toggle_here(gap, &screen_areas());
                after_arrange(tiles);
            });
            tell_changed();
        });
    });
}

/// Arranges the tiles, then makes sure it's told when any tiled window closes.
fn arrange(tiles: &mut Tiles) {
    tiles.tiler.arrange(&screen_areas());
    after_arrange(tiles);
}

fn after_arrange(tiles: &mut Tiles) {
    for (id, element) in tiles.tiler.tiled_windows() {
        let Some(element) = element.ax() else { continue };
        // Only once its app is watched, or it would never be.
        if !tiles.watched.contains(&id) {
            if let Some(observer) = tiles.observers.get(&element.pid()) {
                observer.watch_window(element);
                tiles.watched.insert(id);
            }
        }
    }
    schedule_check(tiles);
}

fn schedule_check(tiles: &mut Tiles) {
    if tiles.check_pending {
        return;
    }
    tiles.check_pending = true;
    after(0.3, || {
        with_tiles(|tiles| {
            tiles.check_pending = false;
            if tiles.tiler.check(&screen_areas()) {
                arrange(tiles);
            }
        })
    });
}

fn schedule_drag_layout(tiles: &mut Tiles) {
    if tiles.drag_pending {
        return;
    }
    tiles.drag_pending = true;
    after(1.0 / 30.0, || {
        with_tiles(|tiles| {
            tiles.drag_pending = false;
            if tiles.tiler.is_dragging() {
                tiles.tiler.arrange(&screen_areas());
            }
        })
    });
}

/// Watches the windows of every app with windows, and stops watching apps that quit. On the
/// tiling thread, as asking each app what it is waits for macOS.
fn sync_observers(tiles: &mut Tiles) {
    if !TRUSTED.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let mut running: HashSet<i32> = NSWorkspace::sharedWorkspace()
        .runningApplications()
        .iter()
        .filter(|app| app.activationPolicy() == NSApplicationActivationPolicy::Regular)
        .map(|app| app.processIdentifier())
        .filter(|pid| *pid != std::process::id() as i32)
        .collect();
    // Windows of processes that aren't apps of their own, as About This Mac's, are tiled too, so
    // they're watched as well, or closing one wouldn't give its room back.
    running.extend(tiles.tiler.watched_pids().filter(|pid| *pid != std::process::id() as i32));
    tiles.observers.retain(|pid, _| running.contains(pid));
    let mut started = false;
    for pid in running {
        if !tiles.observers.contains_key(&pid) {
            if let Some(observer) = Observer::new(pid, on_window_event) {
                tiles.observers.insert(pid, observer);
                started = true;
            }
        }
    }
    // An app is only watched once it's ready, which is often after it opened its first window,
    // so the windows it has then join too.
    if started {
        adopt_soon();
    }
}

/// Reads the menus of the app in front, a moment after it comes to the front, for the shortcuts
/// its page lists.
fn read_front_menus() {
    after(1.0, || {
        let Some(front) = NSWorkspace::sharedWorkspace().frontmostApplication() else { return };
        if let Some(app) = front.bundleIdentifier() {
            crate::menus::refresh(front.processIdentifier(), app.to_string(), false, shortcuts_read);
        }
    });
}

/// Tells the windows an app's shortcuts were read, as its page lists them.
pub fn shortcuts_read() {
    with_state(|state| notify(state));
}

/// Tiles the windows on screen that aren't yet, in a moment, and again a little later, for apps
/// that are slow to place theirs. A window its app opened at a size tiling gave one gets its own
/// back, as a window opening does. On the tiling thread.
fn adopt_soon() {
    for delay in [0.3, 1.5] {
        after(delay, || {
            with_tiles(|tiles| {
                if tiles.tiler.app_opened_windows(&screen_areas()) {
                    arrange(tiles);
                }
            })
        });
    }
}

/// Accessibility telling about another app's window, on the tiling thread, whose run loop the
/// observers are on.
extern "C" fn on_window_event(observer: *const c_void, element: *const c_void, notification: *const c_void, _: *mut c_void) {
    let name = cf_string_text(notification);
    let element = Win::Ax(Element::retained(element));
    with_tiles(|tiles| {
        if !tiles.observers.values().any(|o| o.is(observer)) {
            return;
        }
        on_window_change(tiles, &name, &element);
    });
}

/// A window opened, closed, was minimized or shown again, or moved or resized: another app's, as
/// Accessibility tells, or Gestos's own, as AppKit does.
fn on_window_change(tiles: &mut Tiles, name: &str, element: &Win) {
    // The left button may have been let go of where Gestos didn't see it, as after dragging one
    // of its own windows by its title bar.
    // Four fingers moving a window press no button, so macOS doesn't see one held.
    if tiles.moving.is_none()
        && tiles.tiler.mouse_down
        && NSEvent::pressedMouseButtons() & 1 == 0
        && tiles.tiler.mouse_released()
    {
        arrange(tiles);
    }
    // A window opening matters everywhere, as its app may have saved a size tiling gave it.
    // The rest only where something is tiled.
    if name != "AXWindowCreated" && !tiles.tiler.any() {
        return;
    }
    match name {
        // Apps place new windows after making them, which would undo their tile.
        "AXWindowCreated" => after(0.3, || {
            with_tiles(|tiles| {
                if tiles.tiler.app_opened_windows(&screen_areas()) {
                    arrange(tiles);
                }
            })
        }),
        "AXUIElementDestroyed" => {
            if tiles.tiler.window_closed(element) {
                arrange(tiles);
            }
        }
        "AXWindowMiniaturized" => {
            if tiles.tiler.window_minimized(element) {
                arrange(tiles);
            }
        }
        "AXWindowDeminiaturized" => {
            if tiles.tiler.window_shown(element) {
                arrange(tiles);
            }
        }
        "AXWindowMoved" | "AXWindowResized" => match tiles.tiler.window_changed(element, &screen_areas()) {
            Change::Nothing => {}
            Change::Check => schedule_check(tiles),
            Change::Drag => schedule_drag_layout(tiles),
            Change::Arrange => arrange(tiles),
        },
        _ => {}
    }
}

/// Gestures stop while the screen is locked, and start again once it's unlocked, as macOS says.
fn watch_lock() {
    let center = objc2_foundation::NSDistributedNotificationCenter::defaultCenter();
    for (name, locked) in [("com.apple.screenIsLocked", true), ("com.apple.screenIsUnlocked", false)] {
        let block = RcBlock::new(move |_note: NonNull<NSNotification>| set_locked(locked));
        let name = NSString::from_str(name);
        let token = unsafe { center.addObserverForName_object_queue_usingBlock(Some(&name), None, None, &block) };
        // Kept for as long as Gestos runs.
        std::mem::forget(token);
    }
}

fn set_locked(locked: bool) {
    with_state(|state| {
        if state.locked == locked {
            return;
        }
        state.locked = locked;
        println!("gestos: {}", if locked { "The screen is locked; gestures wait until it's unlocked." } else { "The screen is unlocked; gestures work again." });
        if locked {
            state.trail.hide();
        }
        hold_back(state);
    });
}

/// Reads the trackpads again after a while, once they're ready: after the Mac wakes, as the ones
/// read before don't report fingers anymore, or once one is connected or taken away. Only the last
/// of several asked close together.
fn read_trackpads_again(why: &'static str, wait: f64) {
    use std::sync::atomic::{AtomicU64, Ordering};
    static ASKED: AtomicU64 = AtomicU64::new(0);
    let asked = ASKED.fetch_add(1, Ordering::Relaxed) + 1;
    after(wait, move || {
        if ASKED.load(Ordering::Relaxed) == asked {
            let trackpads = crate::trackpad::start();
            println!("gestos: {why}; trackpads that can draw gestures: {trackpads}.");
        }
    });
}

/// Asks whether to force an app that doesn't answer to quit, as GNOME does when a window it was
/// asked to close doesn't. Waiting is the default, as forcing it loses what isn't saved.
pub fn offer_force_quit(pid: i32) {
    let Some(app) = objc2_app_kit::NSRunningApplication::runningApplicationWithProcessIdentifier(pid) else { return };
    let name = app.localizedName().map(|name| name.to_string()).unwrap_or_else(|| "The app".to_string());
    let mtm = mtm();
    let alert = objc2_app_kit::NSAlert::new(mtm);
    alert.setMessageText(&NSString::from_str(&format!("\u{201c}{name}\u{201d} isn't responding")));
    alert.setInformativeText(&NSString::from_str(
        "Its window can't be closed until it responds. You can wait for it, or force it to quit and lose any changes that aren't saved.",
    ));
    alert.addButtonWithTitle(&NSString::from_str("Wait"));
    alert.addButtonWithTitle(&NSString::from_str("Force Quit")).setHasDestructiveAction(true);
    objc2_app_kit::NSApplication::sharedApplication(mtm).activate();
    if alert.runModal() == objc2_app_kit::NSAlertSecondButtonReturn {
        println!("gestos: Forcing {name} to quit.");
        app.forceTerminate();
    }
}

/// Apps starting and quitting, and Spaces changing.
fn watch_workspace() -> Vec<Retained<AnyObject>> {
    let center = NSWorkspace::sharedWorkspace().notificationCenter();
    let mut keep = Vec::new();
    let mut observe = |name: &objc2_foundation::NSNotificationName, run: fn()| {
        let block = RcBlock::new(move |_note: NonNull<NSNotification>| run());
        let token = unsafe { center.addObserverForName_object_queue_usingBlock(Some(name), None, None, &block) };
        let token: Retained<AnyObject> = token.into();
        keep.push(token);
    };
    unsafe {
        observe(NSWorkspaceDidLaunchApplicationNotification, || {
            // A new app can't be watched until it's ready.
            on_tiles(|| after(1.0, || with_tiles(sync_observers)));
        });
        observe(NSWorkspaceDidTerminateApplicationNotification, || on_tiles(|| with_tiles(sync_observers)));
        // An app in front may have windows Gestos wasn't told about, as its first. Its menus
        // are read again, for the shortcuts its page lists.
        observe(objc2_app_kit::NSWorkspaceDidActivateApplicationNotification, || {
            on_tiles(adopt_soon);
            read_front_menus();
            // Gestures may be disabled in the app now in front.
            with_state(hold_back);
        });
        // The trackpads stop reporting fingers as the Mac sleeps, so they're read again once it
        // woke, when they're ready.
        observe(objc2_app_kit::NSWorkspaceDidWakeNotification, || read_trackpads_again("The Mac woke", 2.0));
        // Another user's session coming to the front, and back.
        observe(objc2_app_kit::NSWorkspaceSessionDidResignActiveNotification, || set_locked(true));
        observe(objc2_app_kit::NSWorkspaceSessionDidBecomeActiveNotification, || {
            set_locked(windows::screen_is_locked())
        });
        observe(NSWorkspaceActiveSpaceDidChangeNotification, || {
            // A tiled Space gets the windows that came meanwhile, and one shown for the first time
            // is tiled, while tiling is automatic. The menu's tick follows the Space in front.
            on_tiles(|| {
                after(0.3, || {
                    let gap = settings::load().window_gap as f64;
                    with_tiles(|tiles| {
                        if tiles.tiler.space_shown(gap, &screen_areas()) {
                            after_arrange(tiles);
                        }
                    });
                    tell_changed();
                })
            });
        });
    }
    keep
}

/// The left mouse button, to tell when the user drags or resizes a window.
fn watch_mouse() -> Vec<Retained<AnyObject>> {
    fn on_button(pressed: bool) {
        let pointer_x = NSEvent::mouseLocation().x;
        on_tiles(move || {
            with_tiles(|tiles| {
                if pressed {
                    tiles.tiler.mouse_pressed(pointer_x);
                } else if tiles.tiler.mouse_released() {
                    arrange(tiles);
                }
            })
        });
    }
    let mask = NSEventMask::LeftMouseDown | NSEventMask::LeftMouseUp;
    // Other apps' windows, and Gestos's own, which a global monitor doesn't see.
    let global = RcBlock::new(|event: NonNull<NSEvent>| {
        on_button(unsafe { event.as_ref() }.r#type() == objc2_app_kit::NSEventType::LeftMouseDown);
    });
    let local = RcBlock::new(|event: NonNull<NSEvent>| -> *mut NSEvent {
        on_button(unsafe { event.as_ref() }.r#type() == objc2_app_kit::NSEventType::LeftMouseDown);
        event.as_ptr()
    });
    let mut keep: Vec<Retained<AnyObject>> = NSEvent::addGlobalMonitorForEventsMatchingMask_handler(mask, &global).into_iter().collect();
    keep.extend(unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(mask, &local) });
    keep
}

/// Gestos's own windows, which Accessibility can't tell about: AppKit's notifications, handed on
/// as the ones Accessibility gives for other apps' windows. They're handled once the change is
/// done, as Gestos moving its own window tells about it at once, while tiling is still at work.
fn watch_own_windows() -> Vec<Retained<AnyObject>> {
    use objc2_app_kit::{
        NSWindow, NSWindowDidBecomeKeyNotification, NSWindowDidDeminiaturizeNotification,
        NSWindowDidEnterFullScreenNotification, NSWindowDidExitFullScreenNotification,
        NSWindowDidMiniaturizeNotification, NSWindowDidMoveNotification, NSWindowDidResizeNotification,
        NSWindowWillCloseNotification,
    };
    let center = objc2_foundation::NSNotificationCenter::defaultCenter();
    let mut keep = Vec::new();
    let mut observe = |name: &objc2_foundation::NSNotificationName, change: &'static str| {
        let block = RcBlock::new(move |note: NonNull<NSNotification>| {
            let note = unsafe { note.as_ref() };
            let Some(window) = note.object().and_then(|object| object.downcast::<NSWindow>().ok()) else { return };
            let id = window.windowNumber() as WindowId;
            on_tiles(move || {
                // Found on the main thread, which AppKit's windows belong to.
                if let Some(element) = windows::own_window(id) {
                    with_tiles(|tiles| on_window_change(tiles, change, &element));
                }
            });
        });
        let token = unsafe { center.addObserverForName_object_queue_usingBlock(Some(name), None, None, &block) };
        let token: Retained<AnyObject> = token.into();
        keep.push(token);
    };
    unsafe {
        observe(NSWindowDidBecomeKeyNotification, "AXWindowCreated");
        observe(NSWindowDidMoveNotification, "AXWindowMoved");
        observe(NSWindowDidResizeNotification, "AXWindowResized");
        observe(NSWindowDidEnterFullScreenNotification, "AXWindowResized");
        observe(NSWindowDidExitFullScreenNotification, "AXWindowResized");
        observe(NSWindowDidMiniaturizeNotification, "AXWindowMiniaturized");
        observe(NSWindowDidDeminiaturizeNotification, "AXWindowDeminiaturized");
        observe(NSWindowWillCloseNotification, "AXUIElementDestroyed");
    }
    keep
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::Size;

    #[test]
    fn four_fingers_resize_a_window_around_its_middle_and_on_its_screen() {
        let area = Rect::new(0.0, 25.0, 1440.0, 875.0);
        let frame = Rect::new(400.0, 300.0, 600.0, 400.0);
        // Up makes it bigger on every side, and down smaller.
        assert_eq!(resized(frame, 50.0, area), Rect::new(350.0, 250.0, 700.0, 500.0));
        assert_eq!(resized(frame, -50.0, area), Rect::new(450.0, 350.0, 500.0, 300.0));
        // No smaller than 200, and no bigger than the screen.
        assert_eq!(resized(frame, -500.0, area).size(), Size { width: 200.0, height: 200.0 });
        assert_eq!(resized(frame, 2000.0, area), area);
        // At an edge, it grows towards the room there is.
        let left = Rect::new(0.0, 25.0, 600.0, 400.0);
        assert_eq!(resized(left, 50.0, area), Rect::new(0.0, 25.0, 700.0, 500.0));
    }

    #[test]
    fn four_fingers_resize_a_snapped_window_at_its_free_edge() {
        let area = Rect::new(0.0, 25.0, 1440.0, 875.0);
        let left = Rect::new(0.0, 25.0, 720.0, 875.0);
        assert_eq!(resized_snapped(left, -50.0, area, true), Rect::new(0.0, 25.0, 620.0, 875.0));
        let right = Rect::new(720.0, 25.0, 720.0, 875.0);
        assert_eq!(resized_snapped(right, -50.0, area, false), Rect::new(820.0, 25.0, 620.0, 875.0));
        assert_eq!(resized_snapped(right, 50.0, area, false), Rect::new(620.0, 25.0, 820.0, 875.0));
    }

    #[test]
    fn four_fingers_change_a_windows_width_left_and_right() {
        let area = Rect::new(0.0, 25.0, 1440.0, 875.0);
        let frame = Rect::new(400.0, 300.0, 600.0, 400.0);
        assert_eq!(resized_width(frame, 50.0, area), Rect::new(350.0, 300.0, 700.0, 400.0));
        assert_eq!(resized_width(frame, -50.0, area), Rect::new(450.0, 300.0, 500.0, 400.0));
        assert_eq!(resized_width(frame, 2000.0, area), Rect::new(0.0, 300.0, 1440.0, 400.0));
    }
}
