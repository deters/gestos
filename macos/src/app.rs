//! The app around tiling: the menu bar icon, the shortcut, and telling tiling what happens to
//! windows, all on the main thread.

use crate::gestures::Gestures;
use crate::hotkey::{self, Hotkey};
use crate::mouse::Drawing;
use crate::trail::Trail;
use crate::layout::Rect;
use crate::settings;
use crate::tiling::{Change, Tiler};
use crate::windows::{self, cf_string_text, Element, Observer, WindowId};
use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::runtime::ProtocolObject;
use objc2::{define_class, msg_send, sel, MainThreadOnly};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSApplicationDelegate, NSControlStateValueOff, NSControlStateValueOn, NSEvent,
    NSEventMask, NSEventModifierFlags, NSImage, NSMenu, NSMenuItem, NSScreen, NSStatusBar, NSStatusItem,
    NSVariableStatusItemLength, NSWorkspace, NSWorkspaceActiveSpaceDidChangeNotification,
    NSWorkspaceDidLaunchApplicationNotification, NSWorkspaceDidTerminateApplicationNotification,
};
use objc2_foundation::{ns_string, MainThreadMarker, NSNotification, NSObject, NSObjectProtocol, NSString, NSTimer, NSURL};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::ptr::NonNull;

const ACCESSIBILITY_SETTINGS: &str = "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility";

struct State {
    tiler: Tiler,
    observers: HashMap<i32, Observer>,
    watched: HashSet<WindowId>,
    hotkey: Option<Hotkey>,
    trusted: bool,
    check_pending: bool,
    drag_pending: bool,
    gestures: Gestures,
    trail: Trail,
    /// Whether the right button is caught, which needs the Accessibility permission.
    tapping: bool,
    tile_item: Retained<NSMenuItem>,
    permission_item: Retained<NSMenuItem>,
    // Kept so they stay registered while the app runs.
    _status_item: Retained<NSStatusItem>,
    _target: Retained<MenuTarget>,
    _keep: Vec<Retained<AnyObject>>,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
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
fn screen_areas() -> Vec<Rect> {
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

define_class!(
    // SAFETY: NSObject has no subclassing requirements, and MenuTarget doesn't implement Drop.
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[name = "GestosMenuTarget"]
    struct MenuTarget;

    impl MenuTarget {
        #[unsafe(method(toggleTiling:))]
        fn toggle_tiling(&self, _sender: Option<&AnyObject>) {
            toggle();
        }

        #[unsafe(method(openGestures:))]
        fn open_gestures(&self, _sender: Option<&AnyObject>) {
            crate::gestures::make_starter_file();
            open_file(&crate::gestures::path());
        }

        #[unsafe(method(openSettings:))]
        fn open_settings(&self, _sender: Option<&AnyObject>) {
            settings::load();
            open_file(&settings::path());
        }

        #[unsafe(method(openLog:))]
        fn open_log(&self, _sender: Option<&AnyObject>) {
            open_file(&crate::log_path());
        }

        #[unsafe(method(openAccessibility:))]
        fn open_accessibility(&self, _sender: Option<&AnyObject>) {
            windows::is_trusted(true);
            if let Some(url) = NSURL::URLWithString(&NSString::from_str(ACCESSIBILITY_SETTINGS)) {
                NSWorkspace::sharedWorkspace().openURL(&url);
            }
        }

        #[unsafe(method(quit:))]
        fn quit(&self, _sender: Option<&AnyObject>) {
            NSApplication::sharedApplication(self.mtm()).terminate(None);
        }
    }

    unsafe impl NSObjectProtocol for MenuTarget {}

    unsafe impl NSApplicationDelegate for MenuTarget {
        /// However Gestos is quit, windows get their sizes back, as when tiling is switched off.
        #[unsafe(method(applicationWillTerminate:))]
        fn will_terminate(&self, _notification: &NSNotification) {
            with_state(|state| {
                if state.tiler.on {
                    state.tiler.stop(&screen_areas());
                }
            });
            println!("gestos: Quit.");
        }
    }
);

impl MenuTarget {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        unsafe { msg_send![super(this), init] }
    }
}

fn open_file(path: &std::path::Path) {
    let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
    NSWorkspace::sharedWorkspace().openURL(&url);
}

fn menu_item(title: &str, action: objc2::runtime::Sel, target: &MenuTarget) -> Retained<NSMenuItem> {
    let item = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(NSMenuItem::alloc(mtm()), &NSString::from_str(title), Some(action), ns_string!(""))
    };
    unsafe { item.setTarget(Some(target)) };
    item
}

/// Starts the app: the menu bar icon, the shortcut, and watching windows.
pub fn run() {
    let mtm = mtm();
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);

    let tiler = match Tiler::new() {
        Ok(tiler) => tiler,
        Err(e) => {
            eprintln!("gestos: Can't tile: {e}");
            std::process::exit(1);
        }
    };

    let target = MenuTarget::new(mtm);
    app.setDelegate(Some(ProtocolObject::from_ref(&*target)));
    let menu = NSMenu::new(mtm);
    let permission_item = menu_item("Allow Gestos to Control Windows…", sel!(openAccessibility:), &target);
    let tile_item = menu_item("Tile Windows", sel!(toggleTiling:), &target);
    menu.addItem(&permission_item);
    menu.addItem(&tile_item);
    menu.addItem(&NSMenuItem::separatorItem(mtm));
    menu.addItem(&menu_item("Open Gestures File", sel!(openGestures:), &target));
    menu.addItem(&menu_item("Open Settings File", sel!(openSettings:), &target));
    menu.addItem(&menu_item("Open Log", sel!(openLog:), &target));
    menu.addItem(&NSMenuItem::separatorItem(mtm));
    menu.addItem(&menu_item("Quit Gestos", sel!(quit:), &target));

    let status_item = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
    if let Some(button) = status_item.button(mtm) {
        let image = NSImage::imageWithSystemSymbolName_accessibilityDescription(
            ns_string!("rectangle.split.3x1"),
            Some(ns_string!("Gestos")),
        );
        match image {
            Some(image) => {
                image.setTemplate(true);
                button.setImage(Some(&image));
            }
            None => button.setTitle(ns_string!("Gestos")),
        }
    }
    status_item.setMenu(Some(&menu));

    let trusted = windows::is_trusted(true);
    println!("gestos: Started. {}", if trusted { "Gestos may control windows." } else { "Waiting for the Accessibility permission." });

    let keep = watch_workspace().into_iter().chain(watch_mouse()).collect();
    STATE.with(|state| {
        *state.borrow_mut() = Some(State {
            tiler,
            observers: HashMap::new(),
            watched: HashSet::new(),
            hotkey: None,
            trusted,
            check_pending: false,
            gestures: Gestures::new(),
            trail: Trail::new(mtm),
            tapping: false,
            drag_pending: false,
            tile_item,
            permission_item,
            _status_item: status_item,
            _target: target,
            _keep: keep,
        })
    });

    hotkey::when_pressed(toggle);
    crate::gestures::make_starter_file();
    with_state(|state| {
        start_tapping(state);
        register_shortcut(state, &settings::load().tile_shortcut);
        update_menu(state);
        sync_observers(state);
    });
    // Apps that weren't ready to be watched yet are tried again, and the permission is checked
    // until it's given.
    every(2.0, || {
        with_state(|state| {
            let trusted = windows::is_trusted(false);
            if trusted != state.trusted {
                state.trusted = trusted;
                println!("gestos: {}", if trusted { "Gestos may control windows now." } else { "Gestos may no longer control windows." });
                update_menu(state);
            }
            start_tapping(state);
            sync_observers(state);
        })
    });

    app.run();
}

/// Catches the right button, once Gestos may.
fn start_tapping(state: &mut State) {
    if state.tapping || !state.trusted {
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
    on_main(Box::new(move || with_state(|state| on_drawing(state, drawing))));
}

fn on_drawing(state: &mut State, drawing: Drawing) {
    match drawing {
        Drawing::Started(x, y) => {
            if state.gestures.show_path() {
                state.trail.start(mtm(), x, y);
            }
        }
        Drawing::Moved(x, y) => state.trail.add(x, y),
        Drawing::Cancelled => state.trail.hide(),
        Drawing::Finished(points, modifiers) => {
            state.trail.hide();
            let app = NSWorkspace::sharedWorkspace()
                .frontmostApplication()
                .and_then(|app| app.bundleIdentifier())
                .map(|id| id.to_string());
            match state.gestures.find(&points, modifiers, app.as_deref()) {
                Some(gesture) => {
                    println!("gestos: \"{}\" in {}.", gesture.name, app.as_deref().unwrap_or("an unknown app"));
                    let context = crate::actions::Context { gesture: gesture.name.clone(), app };
                    crate::actions::run(gesture.actions.clone(), context);
                }
                None => println!("gestos: The drawing ({} points) matches no gesture.", points.len()),
            }
        }
    }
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

fn update_menu(state: &State) {
    state.permission_item.setHidden(state.trusted);
    state.tile_item.setEnabled(state.trusted);
    state.tile_item.setState(if state.tiler.on { NSControlStateValueOn } else { NSControlStateValueOff });
    if let Some(hotkey) = &state.hotkey {
        // Shown beside the item, as menus show shortcuts.
        if let Some(key) = key_label(hotkey.shortcut.key_code) {
            state.tile_item.setKeyEquivalent(&NSString::from_str(&key));
            let mods = hotkey.shortcut.modifiers;
            let mut flags = NSEventModifierFlags::empty();
            for (carbon, flag) in [
                (0x100, NSEventModifierFlags::Command),
                (0x200, NSEventModifierFlags::Shift),
                (0x800, NSEventModifierFlags::Option),
                (0x1000, NSEventModifierFlags::Control),
            ] {
                if mods & carbon != 0 {
                    flags |= flag;
                }
            }
            state.tile_item.setKeyEquivalentModifierMask(flags);
        }
    }
}

/// The letter or digit a key code is for, to show the shortcut in the menu.
fn key_label(key_code: u32) -> Option<String> {
    let letters = "asdfhgzxcv?bqweryt123465=97-80]ou[ip?lj'k;\\,/nm.";
    letters.chars().nth(key_code as usize).filter(|c| c.is_ascii_alphanumeric()).map(|c| c.to_string())
}

/// Switches tiling on or off. The settings are read again each time it's switched on.
pub fn toggle() {
    with_state(|state| {
        if !state.trusted {
            state.trusted = windows::is_trusted(true);
            if !state.trusted {
                println!("gestos: Can't tile without the Accessibility permission.");
                update_menu(state);
                return;
            }
        }
        let areas = screen_areas();
        if state.tiler.on {
            state.tiler.stop(&areas);
            state.watched.clear();
        } else {
            let settings = settings::load();
            register_shortcut(state, &settings.tile_shortcut);
            sync_observers(state);
            state.tiler.start(settings.window_gap as f64, &areas);
            after_arrange(state);
        }
        update_menu(state);
    });
}

/// Arranges the tiles, then makes sure it's told when any tiled window closes.
fn arrange(state: &mut State) {
    state.tiler.arrange(&screen_areas());
    after_arrange(state);
}

fn after_arrange(state: &mut State) {
    for (id, element) in state.tiler.tiled_windows() {
        if state.watched.insert(id) {
            if let Some(observer) = state.observers.get(&element.pid()) {
                observer.watch_window(element);
            }
        }
    }
    schedule_check(state);
}

fn schedule_check(state: &mut State) {
    if state.check_pending {
        return;
    }
    state.check_pending = true;
    after(0.3, || {
        with_state(|state| {
            state.check_pending = false;
            if state.tiler.check() {
                arrange(state);
            }
        })
    });
}

fn schedule_drag_layout(state: &mut State) {
    if state.drag_pending {
        return;
    }
    state.drag_pending = true;
    after(1.0 / 30.0, || {
        with_state(|state| {
            state.drag_pending = false;
            if state.tiler.is_dragging() {
                state.tiler.arrange(&screen_areas());
            }
        })
    });
}

/// Watches the windows of every app with windows, and stops watching apps that quit.
fn sync_observers(state: &mut State) {
    if !state.trusted {
        return;
    }
    let running: HashSet<i32> = NSWorkspace::sharedWorkspace()
        .runningApplications()
        .iter()
        .filter(|app| app.activationPolicy() == NSApplicationActivationPolicy::Regular)
        .map(|app| app.processIdentifier())
        .filter(|pid| *pid != std::process::id() as i32)
        .collect();
    state.observers.retain(|pid, _| running.contains(pid));
    for pid in running {
        if !state.observers.contains_key(&pid) {
            if let Some(observer) = Observer::new(pid, on_window_event) {
                state.observers.insert(pid, observer);
            }
        }
    }
}

extern "C" fn on_window_event(observer: *const c_void, element: *const c_void, notification: *const c_void, _: *mut c_void) {
    let name = cf_string_text(notification);
    let element = Element::retained(element);
    with_state(|state| {
        if !state.tiler.on || !state.observers.values().any(|o| o.is(observer)) {
            return;
        }
        match name.as_str() {
            // Apps place new windows after making them, which would undo their tile.
            "AXWindowCreated" => after(0.3, || {
                with_state(|state| {
                    if state.tiler.app_opened_windows() {
                        arrange(state);
                    }
                })
            }),
            "AXUIElementDestroyed" => {
                if state.tiler.window_closed(&element) {
                    arrange(state);
                }
            }
            "AXWindowMiniaturized" => {
                if state.tiler.window_minimized(&element) {
                    arrange(state);
                }
            }
            "AXWindowDeminiaturized" => {
                if state.tiler.window_shown(&element) {
                    arrange(state);
                }
            }
            "AXWindowMoved" | "AXWindowResized" => match state.tiler.window_changed(&element) {
                Change::Nothing => {}
                Change::Check => schedule_check(state),
                Change::Drag => schedule_drag_layout(state),
                Change::Arrange => arrange(state),
            },
            _ => {}
        }
    });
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
            after(1.0, || with_state(sync_observers));
        });
        observe(NSWorkspaceDidTerminateApplicationNotification, || with_state(sync_observers));
        observe(NSWorkspaceActiveSpaceDidChangeNotification, || {
            // While tiling is on, the windows on a Space are tiled once it's shown.
            after(0.3, || {
                with_state(|state| {
                    if state.tiler.on {
                        state.tiler.adopt_on_screen();
                        arrange(state);
                    }
                })
            });
        });
    }
    keep
}

/// The left mouse button, to tell when the user drags or resizes a window.
fn watch_mouse() -> Option<Retained<AnyObject>> {
    let block = RcBlock::new(|event: NonNull<NSEvent>| {
        let event = unsafe { event.as_ref() };
        let pressed = event.r#type() == objc2_app_kit::NSEventType::LeftMouseDown;
        with_state(|state| {
            if pressed {
                state.tiler.mouse_pressed(NSEvent::mouseLocation().x);
            } else if state.tiler.mouse_released() {
                arrange(state);
            }
        });
    });
    NSEvent::addGlobalMonitorForEventsMatchingMask_handler(NSEventMask::LeftMouseDown | NSEventMask::LeftMouseUp, &block)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_the_keys_of_shortcuts() {
        assert_eq!(key_label(0x11).as_deref(), Some("t"));
        assert_eq!(key_label(0x00).as_deref(), Some("a"));
        assert_eq!(key_label(0x12).as_deref(), Some("1"));
        assert_eq!(key_label(0x7A), None);
    }
}
