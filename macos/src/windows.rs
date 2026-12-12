//! Other apps' windows, through the Accessibility API: where they are, moving and resizing them,
//! and being told when they change. Also which windows are on screen now, which is the current
//! Space's, from the window server.

use crate::layout::{Rect, Size};
use std::ffi::{c_void, CString};
use std::ptr;

pub type CFTypeRef = *const c_void;
type CFStringRef = *const c_void;
type CFArrayRef = *const c_void;
type CFDictionaryRef = *const c_void;
type AXUIElementRef = *const c_void;
type AXObserverRef = *const c_void;
type AXValueRef = *const c_void;
type AXError = i32;
pub type WindowId = u32;

const AX_SUCCESS: AXError = 0;
const AX_VALUE_CGPOINT: u32 = 1;
const AX_VALUE_CGSIZE: u32 = 2;
const CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;
const CF_NUMBER_SINT64: i64 = 4;
const WINDOW_LIST_ON_SCREEN_ONLY: u32 = 1 << 0;
const WINDOW_LIST_EXCLUDE_DESKTOP: u32 = 1 << 4;

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct CGPoint {
    x: f64,
    y: f64,
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct CGSize {
    width: f64,
    height: f64,
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct CGRect {
    origin: CGPoint,
    size: CGSize,
}

pub type ObserverCallback = extern "C" fn(AXObserverRef, AXUIElementRef, CFStringRef, *mut c_void);

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFRetain(cf: CFTypeRef) -> CFTypeRef;
    fn CFRelease(cf: CFTypeRef);
    fn CFEqual(a: CFTypeRef, b: CFTypeRef) -> u8;
    fn CFGetTypeID(cf: CFTypeRef) -> usize;
    fn CFStringGetTypeID() -> usize;
    fn CFBooleanGetTypeID() -> usize;
    fn CFNumberGetTypeID() -> usize;
    fn CFBooleanGetValue(boolean: CFTypeRef) -> u8;
    fn CFStringCreateWithCString(alloc: *const c_void, text: *const i8, encoding: u32) -> CFStringRef;
    fn CFStringGetCString(string: CFStringRef, buffer: *mut i8, size: isize, encoding: u32) -> u8;
    fn CFArrayGetCount(array: CFArrayRef) -> isize;
    fn CFArrayGetValueAtIndex(array: CFArrayRef, index: isize) -> CFTypeRef;
    fn CFDictionaryGetValue(dict: CFDictionaryRef, key: CFTypeRef) -> CFTypeRef;
    fn CFDictionaryCreate(
        alloc: *const c_void,
        keys: *const CFTypeRef,
        values: *const CFTypeRef,
        count: isize,
        key_callbacks: *const c_void,
        value_callbacks: *const c_void,
    ) -> CFDictionaryRef;
    fn CFNumberGetValue(number: CFTypeRef, kind: i64, value: *mut c_void) -> u8;
    fn CFRunLoopGetCurrent() -> *const c_void;
    fn CFRunLoopAddSource(run_loop: *const c_void, source: *const c_void, mode: CFStringRef);
    fn CFRunLoopRemoveSource(run_loop: *const c_void, source: *const c_void, mode: CFStringRef);
    static kCFBooleanTrue: CFTypeRef;
    static kCFBooleanFalse: CFTypeRef;
    static kCFRunLoopDefaultMode: CFStringRef;
    static kCFTypeDictionaryKeyCallBacks: c_void;
    static kCFTypeDictionaryValueCallBacks: c_void;
}

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn AXIsProcessTrustedWithOptions(options: CFDictionaryRef) -> u8;
    static kAXTrustedCheckOptionPrompt: CFStringRef;
    fn AXUIElementCreateApplication(pid: i32) -> AXUIElementRef;
    fn AXUIElementCreateSystemWide() -> AXUIElementRef;
    fn AXUIElementPerformAction(element: AXUIElementRef, action: CFStringRef) -> AXError;
    fn AXUIElementGetTypeID() -> usize;
    fn AXUIElementCopyAttributeValue(element: AXUIElementRef, attribute: CFStringRef, value: *mut CFTypeRef) -> AXError;
    fn AXUIElementSetAttributeValue(element: AXUIElementRef, attribute: CFStringRef, value: CFTypeRef) -> AXError;
    fn AXUIElementIsAttributeSettable(element: AXUIElementRef, attribute: CFStringRef, settable: *mut u8) -> AXError;
    fn AXUIElementGetPid(element: AXUIElementRef, pid: *mut i32) -> AXError;
    fn AXUIElementSetMessagingTimeout(element: AXUIElementRef, seconds: f32) -> AXError;
    fn AXValueCreate(kind: u32, value: *const c_void) -> AXValueRef;
    fn AXValueGetValue(value: AXValueRef, kind: u32, out: *mut c_void) -> u8;
    fn AXObserverCreate(pid: i32, callback: ObserverCallback, observer: *mut AXObserverRef) -> AXError;
    fn AXObserverAddNotification(
        observer: AXObserverRef,
        element: AXUIElementRef,
        notification: CFStringRef,
        refcon: *mut c_void,
    ) -> AXError;
    fn AXObserverGetRunLoopSource(observer: AXObserverRef) -> *const c_void;
    // Private, but read-only and long-lived: the window server's number for a window, which is
    // how the on-screen list is matched to Accessibility windows. Rectangle and AeroSpace use it.
    fn _AXUIElementGetWindow(element: AXUIElementRef, window: *mut WindowId) -> AXError;
}

/// A Space, as the window server numbers it.
pub type SpaceId = u64;

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    // Private, but read-only, as Amethyst and yabai use them: macOS says which Space is in front
    // no other way.
    fn CGSMainConnectionID() -> i32;
    fn CGSGetActiveSpace(connection: i32) -> SpaceId;
    fn CGWindowListCopyWindowInfo(option: u32, relative_to: WindowId) -> CFArrayRef;
    fn CGRectMakeWithDictionaryRepresentation(dict: CFDictionaryRef, rect: *mut CGRect) -> u8;
}

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGSessionCopyCurrentDictionary() -> CFDictionaryRef;
}

/// Whether the screen is locked, or another user's session is in front of this one's. When macOS
/// can't tell, it isn't, as on Linux: gestures keep working rather than stop for good.
pub fn screen_is_locked() -> bool {
    let session = unsafe { CGSessionCopyCurrentDictionary() };
    if session.is_null() {
        return false;
    }
    let session = Owned(session as CFTypeRef);
    let flag = |name: &str| {
        let key = CfString::new(name);
        let value = unsafe { CFDictionaryGetValue(session.0 as CFDictionaryRef, key.0 as CFTypeRef) };
        (!value.is_null() && unsafe { CFGetTypeID(value) == CFBooleanGetTypeID() })
            .then(|| unsafe { CFBooleanGetValue(value) != 0 })
    };
    flag("CGSSessionScreenIsLocked") == Some(true) || flag("kCGSSessionOnConsoleKey") == Some(false)
}

/// This login session's own ID, which a Space's number belongs to: macOS numbers them again in
/// the next one.
pub fn session_id() -> Option<String> {
    let session = unsafe { CGSessionCopyCurrentDictionary() };
    if session.is_null() {
        return None;
    }
    let session = Owned(session as CFTypeRef);
    let key = CfString::new("CGSSessionUniqueSessionUUID");
    let value = unsafe { CFDictionaryGetValue(session.0 as CFDictionaryRef, key.0 as CFTypeRef) };
    if value.is_null() || unsafe { CFGetTypeID(value) != CFStringGetTypeID() } {
        return None;
    }
    let id = cf_string_text(value);
    (!id.is_empty()).then_some(id)
}

/// A CoreFoundation string made from Rust's, released when dropped.
struct CfString(CFStringRef);

impl CfString {
    fn new(text: &str) -> Self {
        let text = CString::new(text).unwrap_or_default();
        CfString(unsafe { CFStringCreateWithCString(ptr::null(), text.as_ptr(), CF_STRING_ENCODING_UTF8) })
    }
}

impl Drop for CfString {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { CFRelease(self.0) };
        }
    }
}

/// A retained CoreFoundation object, released when dropped.
struct Owned(CFTypeRef);

impl Drop for Owned {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { CFRelease(self.0) };
        }
    }
}

/// Whether Gestos may control other apps' windows. With `ask`, macOS asks the user the first time.
pub fn is_trusted(ask: bool) -> bool {
    unsafe {
        let value = if ask { kCFBooleanTrue } else { kCFBooleanFalse };
        let key = kAXTrustedCheckOptionPrompt;
        let options = Owned(CFDictionaryCreate(
            ptr::null(),
            &key,
            &value,
            1,
            &kCFTypeDictionaryKeyCallBacks as *const c_void,
            &kCFTypeDictionaryValueCallBacks as *const c_void,
        ));
        AXIsProcessTrustedWithOptions(options.0) != 0
    }
}

pub fn cf_string_text(string: CFStringRef) -> String {
    if string.is_null() {
        return String::new();
    }
    let mut buffer = [0i8; 256];
    unsafe {
        if CFGetTypeID(string) != CFStringGetTypeID()
            || CFStringGetCString(string, buffer.as_mut_ptr(), buffer.len() as isize, CF_STRING_ENCODING_UTF8) == 0
        {
            return String::new();
        }
        std::ffi::CStr::from_ptr(buffer.as_ptr()).to_string_lossy().into_owned()
    }
}

/// A window, or an app, as Accessibility knows it.
pub struct Element(AXUIElementRef);

impl Clone for Element {
    fn clone(&self) -> Self {
        Element(unsafe { CFRetain(self.0) })
    }
}

impl Drop for Element {
    fn drop(&mut self) {
        unsafe { CFRelease(self.0) };
    }
}

impl PartialEq for Element {
    fn eq(&self, other: &Self) -> bool {
        unsafe { CFEqual(self.0, other.0) != 0 }
    }
}

impl std::fmt::Debug for Element {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Element({:?})", self.0)
    }
}

impl Element {
    /// Takes one more reference to an element given by Accessibility, such as to a callback.
    pub fn retained(element: CFTypeRef) -> Self {
        Element(unsafe { CFRetain(element) })
    }

    pub fn app(pid: i32) -> Self {
        let element = Element(unsafe { AXUIElementCreateApplication(pid) });
        // An app that hangs mustn't hang Gestos for the default 6 seconds.
        unsafe { AXUIElementSetMessagingTimeout(element.0, 1.0) };
        element
    }

    fn attribute(&self, name: &str) -> Option<Owned> {
        let name = CfString::new(name);
        let mut value: CFTypeRef = ptr::null();
        let error = unsafe { AXUIElementCopyAttributeValue(self.0, name.0, &mut value) };
        (error == AX_SUCCESS && !value.is_null()).then_some(Owned(value))
    }

    fn set_attribute(&self, name: &str, value: CFTypeRef) -> bool {
        let name = CfString::new(name);
        unsafe { AXUIElementSetAttributeValue(self.0, name.0, value) == AX_SUCCESS }
    }

    fn is_settable(&self, name: &str) -> bool {
        let name = CfString::new(name);
        let mut settable = 0u8;
        unsafe { AXUIElementIsAttributeSettable(self.0, name.0, &mut settable) == AX_SUCCESS && settable != 0 }
    }

    fn text(&self, name: &str) -> String {
        self.attribute(name).map(|value| cf_string_text(value.0)).unwrap_or_default()
    }

    fn flag(&self, name: &str) -> bool {
        self.attribute(name).is_some_and(|value| unsafe {
            CFGetTypeID(value.0) == CFBooleanGetTypeID() && CFBooleanGetValue(value.0) != 0
        })
    }

    pub fn pid(&self) -> i32 {
        let mut pid = 0;
        unsafe { AXUIElementGetPid(self.0, &mut pid) };
        pid
    }

    /// The window server's number for a window.
    pub fn window_id(&self) -> Option<WindowId> {
        let mut id = 0;
        (unsafe { _AXUIElementGetWindow(self.0, &mut id) } == AX_SUCCESS && id != 0).then_some(id)
    }

    /// An app's windows.
    pub fn windows(&self) -> Vec<Element> {
        self.elements("AXWindows")
    }

    /// The elements an attribute lists, like an element's children.
    pub fn elements(&self, name: &str) -> Vec<Element> {
        let Some(array) = self.attribute(name) else { return Vec::new() };
        let count = unsafe { CFArrayGetCount(array.0) };
        (0..count).map(|i| Element::retained(unsafe { CFArrayGetValueAtIndex(array.0, i) })).collect()
    }

    /// An attribute's text, or nothing.
    pub fn string(&self, name: &str) -> String {
        self.text(name)
    }

    /// An attribute's whole number, if it has one.
    pub fn integer(&self, name: &str) -> Option<i64> {
        let value = self.attribute(name)?;
        if unsafe { CFGetTypeID(value.0) } != unsafe { CFNumberGetTypeID() } {
            return None;
        }
        let mut number = 0i64;
        (unsafe { CFNumberGetValue(value.0, CF_NUMBER_SINT64, &mut number as *mut _ as *mut c_void) } != 0).then_some(number)
    }

    /// Where the window is, and its size, from the top left of the main screen.
    pub fn frame(&self) -> Option<Rect> {
        let mut origin = CGPoint::default();
        let mut size = CGSize::default();
        unsafe {
            let position = self.attribute("AXPosition")?;
            let extent = self.attribute("AXSize")?;
            if AXValueGetValue(position.0, AX_VALUE_CGPOINT, &mut origin as *mut _ as *mut c_void) == 0
                || AXValueGetValue(extent.0, AX_VALUE_CGSIZE, &mut size as *mut _ as *mut c_void) == 0
            {
                return None;
            }
        }
        Some(Rect::new(origin.x, origin.y, size.width, size.height))
    }

    /// Moves a window, keeping its size: its top left to a point from the top left of the main
    /// screen.
    pub fn move_to(&self, x: f64, y: f64) -> bool {
        self.set_position(x, y)
    }

    fn set_position(&self, x: f64, y: f64) -> bool {
        let point = CGPoint { x, y };
        let value = Owned(unsafe { AXValueCreate(AX_VALUE_CGPOINT, &point as *const _ as *const c_void) });
        self.set_attribute("AXPosition", value.0)
    }

    fn set_size(&self, size: Size) -> bool {
        let size = CGSize { width: size.width, height: size.height };
        let value = Owned(unsafe { AXValueCreate(AX_VALUE_CGSIZE, &size as *const _ as *const c_void) });
        self.set_attribute("AXSize", value.0)
    }

    /// Moves and resizes the window. It's sized both before and after moving, as a window can't
    /// grow past the screen's edge from where it is, nor move where it doesn't fit yet.
    pub fn set_frame(&self, rect: Rect) -> bool {
        self.set_size(rect.size());
        let moved = self.set_position(rect.x, rect.y);
        let sized = self.set_size(rect.size());
        moved && sized
    }

    /// An element another one points to, like an app's focused window, or a window's buttons.
    pub fn child(&self, name: &str) -> Option<Element> {
        let value = self.attribute(name)?;
        (unsafe { CFGetTypeID(value.0) == AXUIElementGetTypeID() }).then(|| Element::retained(value.0))
    }

    /// Does what the element does when clicked, like a window's close button.
    pub fn press(&self) -> bool {
        let action = CfString::new("AXPress");
        unsafe { AXUIElementPerformAction(self.0, action.0) == AX_SUCCESS }
    }

    pub fn raise(&self) -> bool {
        let action = CfString::new("AXRaise");
        unsafe { AXUIElementPerformAction(self.0, action.0) == AX_SUCCESS }
    }

    /// Makes a window the active one: its app comes to the front, with the window in front of
    /// its others, as clicking it would. Through Accessibility, as macOS lets an app in the
    /// background bring another to the front only that way.
    pub fn activate_window(&self) -> bool {
        let app = Element::app(self.pid());
        let front = app.set_attribute("AXFrontmost", unsafe { kCFBooleanTrue });
        let main = self.set_attribute("AXMain", unsafe { kCFBooleanTrue });
        self.raise() && (front || main)
    }

    pub fn set_full_screen(&self, full: bool) -> bool {
        self.set_attribute("AXFullScreen", unsafe { if full { kCFBooleanTrue } else { kCFBooleanFalse } })
    }

    pub fn is_minimized(&self) -> bool {
        self.flag("AXMinimized")
    }

    /// Whether an app animates and checks every change Accessibility makes to its windows, as
    /// Chrome and Electron apps do once they see an assistive app. It makes moving them slow.
    pub fn enhanced_interface(&self) -> bool {
        self.flag("AXEnhancedUserInterface")
    }

    pub fn set_enhanced_interface(&self, on: bool) -> bool {
        self.set_attribute("AXEnhancedUserInterface", unsafe { if on { kCFBooleanTrue } else { kCFBooleanFalse } })
    }

    pub fn set_minimized(&self, minimized: bool) -> bool {
        self.set_attribute("AXMinimized", unsafe { if minimized { kCFBooleanTrue } else { kCFBooleanFalse } })
    }

    pub fn is_full_screen(&self) -> bool {
        self.flag("AXFullScreen")
    }

    pub fn title(&self) -> String {
        self.text("AXTitle")
    }

    /// Whether it's an ordinary window that can be moved, rather than a dialog, a panel, or a
    /// window in full screen. One of a fixed size is tiled at its size, as on GNOME.
    pub fn is_tileable(&self) -> bool {
        self.text("AXRole") == "AXWindow"
            && self.text("AXSubrole") == "AXStandardWindow"
            && !self.is_minimized()
            && !self.is_full_screen()
            && self.is_settable("AXPosition")
    }

    /// Whether its app doesn't let it be resized.
    pub fn is_fixed_size(&self) -> bool {
        !self.is_settable("AXSize")
    }
}

/// The window with focus, in the app in front.
pub fn focused_window() -> Option<Element> {
    let system = Element(unsafe { AXUIElementCreateSystemWide() });
    unsafe { AXUIElementSetMessagingTimeout(system.0, 1.0) };
    system.child("AXFocusedApplication")?.child("AXFocusedWindow")
}

/// How long Gestos waits for an app to answer Accessibility, for every element: the time set for
/// an app's own element is for that element only, not for its windows, which macOS would wait 6
/// seconds for.
pub fn limit_waits() {
    let system = Element(unsafe { AXUIElementCreateSystemWide() });
    unsafe { AXUIElementSetMessagingTimeout(system.0, 1.0) };
}

/// Accessibility's error for an app that didn't answer in time.
const AX_CANNOT_COMPLETE: AXError = -25204;

/// The app in front, by its process ID, if it doesn't answer: asked for its focused window, it
/// didn't in time, as an app that hangs.
pub fn front_app_not_responding() -> Option<i32> {
    let system = Element(unsafe { AXUIElementCreateSystemWide() });
    unsafe { AXUIElementSetMessagingTimeout(system.0, 1.0) };
    let app = system.child("AXFocusedApplication")?;
    // Gestos answers, as it's the one asking, and its windows are only read on the main thread.
    if app.pid() == std::process::id() as i32 {
        return None;
    }
    unsafe { AXUIElementSetMessagingTimeout(app.0, 1.0) };
    let name = CfString::new("AXFocusedWindow");
    let mut value: CFTypeRef = ptr::null();
    let error = unsafe { AXUIElementCopyAttributeValue(app.0, name.0, &mut value) };
    if !value.is_null() {
        unsafe { CFRelease(value) };
    }
    (error == AX_CANNOT_COMPLETE).then(|| app.pid())
}

/// Does something with the window that has focus. When it's one of Gestos's own, all of it is done
/// on the main thread: AppKit answers Accessibility's requests to Gestos's own windows on the
/// thread asking, and stops Gestos when that isn't the main thread. Another app's are asked from
/// here, so one that doesn't answer doesn't hold up the main thread.
pub fn with_focused_window<R: Send>(act: impl FnOnce(&Element) -> R + Send) -> Option<R> {
    let front = objc2_app_kit::NSWorkspace::sharedWorkspace().frontmostApplication();
    let own = front.is_some_and(|app| app.processIdentifier() == std::process::id() as i32);
    if own {
        on_main_sync(|| focused_window().map(|window| act(&window))).flatten()
    } else {
        focused_window().map(|window| act(&window))
    }
}

/// The text selected where the keyboard is, in any app, as Accessibility knows it, or nothing.
pub fn selected_text() -> String {
    let system = Element(unsafe { AXUIElementCreateSystemWide() });
    unsafe { AXUIElementSetMessagingTimeout(system.0, 1.0) };
    system.child("AXFocusedUIElement").map(|element| element.string("AXSelectedText")).unwrap_or_default()
}

/// An app's bundle ID, from one of its processes, which the sizes given to its windows are kept
/// under.
pub fn bundle_id(pid: i32) -> Option<String> {
    objc2_app_kit::NSRunningApplication::runningApplicationWithProcessIdentifier(pid)?
        .bundleIdentifier()
        .map(|id| id.to_string())
}

/// The Space in front, on the screen with the menu bar.
pub fn active_space() -> SpaceId {
    unsafe { CGSGetActiveSpace(CGSMainConnectionID()) }
}

/// A window on screen, as the window server lists it.
#[derive(Debug, Clone)]
pub struct OnScreen {
    pub id: WindowId,
    pub pid: i32,
    /// Where it is, from the top left of the main screen, as the pointer's place is given.
    pub bounds: Rect,
}

fn number(dict: CFDictionaryRef, key: &str) -> Option<i64> {
    let key = CfString::new(key);
    let value = unsafe { CFDictionaryGetValue(dict, key.0) };
    if value.is_null() {
        return None;
    }
    let mut number = 0i64;
    (unsafe { CFNumberGetValue(value, CF_NUMBER_SINT64, &mut number as *mut _ as *mut c_void) } != 0).then_some(number)
}

/// The ordinary windows on screen, front to back. Those are the current Space's, and those
/// shown on every Space.
pub fn on_screen() -> Vec<OnScreen> {
    let list = unsafe { CGWindowListCopyWindowInfo(WINDOW_LIST_ON_SCREEN_ONLY | WINDOW_LIST_EXCLUDE_DESKTOP, 0) };
    if list.is_null() {
        return Vec::new();
    }
    let list = Owned(list);
    let bounds_key = CfString::new("kCGWindowBounds");
    let count = unsafe { CFArrayGetCount(list.0) };
    (0..count)
        .filter_map(|i| {
            let info = unsafe { CFArrayGetValueAtIndex(list.0, i) };
            // Layer 0 has the ordinary windows; menus, the Dock and the menu bar are above it.
            if number(info, "kCGWindowLayer")? != 0 {
                return None;
            }
            // One with no size is drawn nowhere, like some apps' hidden helper windows.
            let mut rect = CGRect::default();
            let bounds = unsafe { CFDictionaryGetValue(info, bounds_key.0) };
            if bounds.is_null()
                || unsafe { CGRectMakeWithDictionaryRepresentation(bounds, &mut rect) } == 0
                || rect.size.width < 1.0
                || rect.size.height < 1.0
            {
                return None;
            }
            Some(OnScreen {
                id: number(info, "kCGWindowNumber")? as WindowId,
                pid: number(info, "kCGWindowOwnerPID")? as i32,
                bounds: Rect::new(rect.origin.x, rect.origin.y, rect.size.width, rect.size.height),
            })
        })
        .collect()
}

/// The window under a place on screen, given as the pointer's is: the one in front there. One of
/// Gestos's own only if it takes clicks, unlike the gesture's path drawn over everything.
pub fn window_under(x: f64, y: f64) -> Option<Win> {
    let own = std::process::id() as i32;
    on_screen()
        .into_iter()
        .filter(|window| {
            let b = window.bounds;
            x >= b.x && x < b.x + b.width && y >= b.y && y < b.y + b.height
        })
        .find_map(|window| {
            if window.pid == own {
                return own_clickable_window(window.id);
            }
            Element::app(window.pid).windows().into_iter().find(|element| element.window_id() == Some(window.id)).map(Win::Ax)
        })
}

/// One of Gestos's own windows, by its window number, if it takes clicks.
fn own_clickable_window(id: WindowId) -> Option<Win> {
    on_main_sync(|| {
        let mtm = objc2_foundation::MainThreadMarker::new().expect("on the main thread");
        objc2_app_kit::NSApplication::sharedApplication(mtm)
            .windows()
            .iter()
            .find(|window| window.windowNumber() as WindowId == id && !window.ignoresMouseEvents())
            .map(OwnWindow)
    })?
    .map(Win::Own)
}

/// Tells about changes to an app's windows, on the main run loop, until dropped.
pub struct Observer {
    observer: AXObserverRef,
    /// The run loop it tells on: that of the thread that made it, which tiling runs on.
    run_loop: *const c_void,
}

/// What an observer is told about.
pub const WINDOW_NOTIFICATIONS: [&str; 6] = [
    "AXWindowCreated",
    "AXUIElementDestroyed",
    "AXWindowMoved",
    "AXWindowResized",
    "AXWindowMiniaturized",
    "AXWindowDeminiaturized",
];

impl Observer {
    pub fn new(pid: i32, callback: ObserverCallback) -> Option<Self> {
        let mut observer: AXObserverRef = ptr::null();
        if unsafe { AXObserverCreate(pid, callback, &mut observer) } != AX_SUCCESS || observer.is_null() {
            return None;
        }
        let observer = Observer { observer, run_loop: unsafe { CFRunLoopGetCurrent() } };
        let app = Element::app(pid);
        let watched = WINDOW_NOTIFICATIONS
            .iter()
            .filter(|name| observer.watch(&app, name))
            .count();
        // Apps that aren't ready yet, or have no windows to tell about, can't be watched.
        if watched == 0 {
            return None;
        }
        unsafe {
            CFRunLoopAddSource(observer.run_loop, AXObserverGetRunLoopSource(observer.observer), kCFRunLoopDefaultMode);
        }
        Some(observer)
    }

    /// Whether this is the observer Accessibility called back.
    pub fn is(&self, observer: *const c_void) -> bool {
        self.observer == observer
    }

    fn watch(&self, element: &Element, notification: &str) -> bool {
        let name = CfString::new(notification);
        unsafe { AXObserverAddNotification(self.observer, element.0, name.0, ptr::null_mut()) == AX_SUCCESS }
    }

    /// Also tells when this window closes, which app-wide watching doesn't always.
    pub fn watch_window(&self, window: &Element) {
        self.watch(window, "AXUIElementDestroyed");
    }
}

impl Drop for Observer {
    fn drop(&mut self) {
        unsafe {
            CFRunLoopRemoveSource(self.run_loop, AXObserverGetRunLoopSource(self.observer), kCFRunLoopDefaultMode);
            CFRelease(self.observer);
        }
    }
}

/// The screens' areas for windows, from the top left of the main screen, as windows are placed.
/// AppKit counts from the bottom left, so each is flipped against the main screen's height.
pub fn flip(frame: Rect, main_height: f64) -> Rect {
    Rect::new(frame.x, main_height - frame.y - frame.height, frame.width, frame.height)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flips_a_screen_from_the_bottom_left_to_the_top_left() {
        // A main screen 1000 high with the menu bar's 25 taken, and the Dock's 70 at the bottom.
        assert_eq!(flip(Rect::new(0.0, 70.0, 1600.0, 905.0), 1000.0), Rect::new(0.0, 25.0, 1600.0, 905.0));
        // A second screen above the main one.
        assert_eq!(flip(Rect::new(0.0, 1000.0, 1920.0, 1080.0), 1000.0), Rect::new(0.0, -1080.0, 1920.0, 1080.0));
    }

    #[test]
    fn knows_the_space_in_front() {
        assert_ne!(active_space(), 0);
    }

    #[test]
    fn lists_windows_on_screen_without_failing() {
        // Whatever is open; this only checks reading the list doesn't fail.
        let _ = on_screen();
    }
}

/// A window tiling moves: another app's, through Accessibility, or one of Gestos's own, through
/// AppKit. Gestos can't ask Accessibility about its own windows: the question would wait for the
/// main thread, which may be busy.
#[derive(Clone)]
pub enum Win {
    Ax(Element),
    Own(OwnWindow),
}

impl PartialEq for Win {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Win::Ax(a), Win::Ax(b)) => a == b,
            (Win::Own(a), Win::Own(b)) => a.number() == b.number(),
            _ => false,
        }
    }
}

/// One of Gestos's own windows, which tiling, on a thread of its own, moves too. AppKit lets only
/// the main thread touch a window, so each use goes there, and waits for it.
#[derive(Clone)]
pub struct OwnWindow(objc2::rc::Retained<objc2_app_kit::NSWindow>);

// Only used on the main thread, through `with`.
unsafe impl Send for OwnWindow {}
unsafe impl Sync for OwnWindow {}

impl OwnWindow {
    fn with<R: Send>(&self, use_it: impl FnOnce(&objc2_app_kit::NSWindow, objc2_foundation::MainThreadMarker) -> R + Send) -> Option<R> {
        on_main_sync(|| use_it(&self.0, objc2_foundation::MainThreadMarker::new().expect("on the main thread")))
    }

    fn number(&self) -> Option<WindowId> {
        self.with(|window, _| window.windowNumber() as WindowId)
    }
}

/// Set as Gestos quits, when the main thread waits for tiling to put windows back: then tiling
/// leaves Gestos's own windows alone, as asking the main thread would wait forever. A thread
/// already waiting for the main thread stops waiting, unless the main thread has started its work.
pub static QUITTING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

extern "C" {
    static _dispatch_main_q: c_void;
    fn dispatch_async_f(queue: *const c_void, context: *mut c_void, work: extern "C" fn(*mut c_void));
}

/// Work handed to the main thread by `on_main_sync`, shared by the thread that waits for it and
/// the main thread, which may get to it after that thread stopped waiting.
struct MainJob {
    /// Taken by the main thread as it starts the work, or by the waiting thread as it gives up.
    run: std::sync::Mutex<Option<Box<dyn FnOnce() + Send + 'static>>>,
    done: std::sync::Mutex<bool>,
    finished: std::sync::Condvar,
}

extern "C" fn run_main_job(context: *mut c_void) {
    let job = unsafe { std::sync::Arc::from_raw(context as *const MainJob) };
    let run = job.run.lock().unwrap_or_else(|e| e.into_inner()).take();
    if let Some(run) = run {
        run();
    }
    *job.done.lock().unwrap_or_else(|e| e.into_inner()) = true;
    job.finished.notify_all();
}

/// Where the main thread puts the result, on the stack of the thread waiting for it.
struct ResultSlot<R>(*mut Option<R>);
// Written only by the main thread while the thread that owns it waits.
unsafe impl<R: Send> Send for ResultSlot<R> {}

/// How often a thread waiting for the main thread checks whether Gestos quits.
const QUIT_CHECK: std::time::Duration = std::time::Duration::from_millis(10);

/// Runs something on the main thread and waits for it, or at once on the main thread. Nothing,
/// as Gestos quits: the main thread then waits for tiling, so tiling waiting for the main thread
/// would hold both until Gestos gives up on putting windows back.
pub fn on_main_sync<R: Send>(run: impl FnOnce() -> R + Send) -> Option<R> {
    use std::sync::atomic::Ordering;
    if objc2_foundation::MainThreadMarker::new().is_some() {
        return Some(run());
    }
    if QUITTING.load(Ordering::Relaxed) {
        return None;
    }
    let mut result: Option<R> = None;
    let slot = ResultSlot(&mut result as *mut Option<R>);
    let work: Box<dyn FnOnce() + Send + '_> = Box::new(move || {
        let slot = slot;
        unsafe { *slot.0 = Some(run()) };
    });
    // The work borrows from this thread, so it must not run once this function returns. It
    // doesn't: this function returns only once the work finished, or after taking the work back,
    // which the main thread then finds gone.
    let work: Box<dyn FnOnce() + Send + 'static> = unsafe { std::mem::transmute(work) };
    let job = std::sync::Arc::new(MainJob {
        run: std::sync::Mutex::new(Some(work)),
        done: std::sync::Mutex::new(false),
        finished: std::sync::Condvar::new(),
    });
    let context = std::sync::Arc::into_raw(job.clone()) as *mut c_void;
    unsafe { dispatch_async_f(&_dispatch_main_q as *const c_void, context, run_main_job) };
    let mut done = job.done.lock().unwrap_or_else(|e| e.into_inner());
    while !*done {
        if QUITTING.load(Ordering::Relaxed) {
            drop(done);
            let not_started = job.run.lock().unwrap_or_else(|e| e.into_inner()).take();
            if not_started.is_some() {
                return None;
            }
            // The main thread is doing it now, so it ends soon.
            done = job.done.lock().unwrap_or_else(|e| e.into_inner());
            while !*done {
                done = job.finished.wait(done).unwrap_or_else(|e| e.into_inner());
            }
            break;
        }
        done = job.finished.wait_timeout(done, QUIT_CHECK).unwrap_or_else(|e| e.into_inner()).0;
    }
    drop(done);
    result
}

/// The main screen's height, which turns AppKit's frames, from the bottom left, into the top-left
/// ones windows are placed by.
fn main_height(mtm: objc2_foundation::MainThreadMarker) -> f64 {
    objc2_app_kit::NSScreen::screens(mtm).iter().next().map_or(0.0, |screen| screen.frame().size.height)
}

/// One of Gestos's own windows, by its window number.
pub fn own_window(id: WindowId) -> Option<Win> {
    on_main_sync(|| {
        let mtm = objc2_foundation::MainThreadMarker::new().expect("on the main thread");
        objc2_app_kit::NSApplication::sharedApplication(mtm)
            .windows()
            .iter()
            .find(|window| window.windowNumber() as WindowId == id)
            .map(OwnWindow)
    })?
    .map(Win::Own)
}

impl Win {
    /// Makes it the active window, as clicking it would: another app's through Accessibility, and
    /// one of Gestos's own as an app makes its own window active.
    pub fn activate(&self) -> bool {
        match self {
            Win::Ax(element) => element.activate_window(),
            Win::Own(own) => own
                .with(|window, mtm| {
                    objc2_app_kit::NSApplication::sharedApplication(mtm).activate();
                    window.makeKeyAndOrderFront(None);
                    true
                })
                .unwrap_or(false),
        }
    }

    /// Another app's, the one Accessibility tells about.
    pub fn ax(&self) -> Option<&Element> {
        match self {
            Win::Ax(element) => Some(element),
            Win::Own(_) => None,
        }
    }

    pub fn pid(&self) -> i32 {
        match self {
            Win::Ax(element) => element.pid(),
            Win::Own(_) => std::process::id() as i32,
        }
    }

    pub fn window_id(&self) -> Option<WindowId> {
        match self {
            Win::Ax(element) => element.window_id(),
            Win::Own(window) => window.number(),
        }
    }

    pub fn title(&self) -> String {
        match self {
            Win::Ax(element) => element.title(),
            Win::Own(window) => window.with(|window, _| window.title().to_string()).unwrap_or_default(),
        }
    }

    /// Where the window is, and its size, from the top left of the main screen.
    pub fn frame(&self) -> Option<Rect> {
        match self {
            Win::Ax(element) => element.frame(),
            Win::Own(window) => window.with(|window, mtm| {
                let frame = window.frame();
                flip(Rect::new(frame.origin.x, frame.origin.y, frame.size.width, frame.size.height), main_height(mtm))
            }),
        }
    }

    pub fn set_frame(&self, rect: Rect) -> bool {
        match self {
            Win::Ax(element) => element.set_frame(rect),
            Win::Own(window) => window
                .with(move |window, mtm| {
                    // Flipping is its own opposite.
                    let frame = flip(rect, main_height(mtm));
                    let frame = objc2_foundation::NSRect::new(
                        objc2_foundation::NSPoint::new(frame.x, frame.y),
                        objc2_foundation::NSSize::new(frame.width, frame.height),
                    );
                    window.setFrame_display(frame, true);
                })
                .is_some(),
        }
    }

    /// Moves it, keeping its size: its top left to a point from the top left of the main screen.
    pub fn move_to(&self, x: f64, y: f64) -> bool {
        match self {
            Win::Ax(element) => element.move_to(x, y),
            Win::Own(_) => self.frame().is_some_and(|f| self.set_frame(Rect::new(x, y, f.width, f.height))),
        }
    }

    pub fn is_minimized(&self) -> bool {
        match self {
            Win::Ax(element) => element.is_minimized(),
            Win::Own(window) => window.with(|window, _| window.isMiniaturized()).unwrap_or(false),
        }
    }

    pub fn set_minimized(&self, minimized: bool) -> bool {
        match self {
            Win::Ax(element) => element.set_minimized(minimized),
            Win::Own(window) => window
                .with(move |window, _| {
                    if minimized {
                        window.miniaturize(None);
                    } else {
                        window.deminiaturize(None);
                    }
                })
                .is_some(),
        }
    }

    pub fn is_full_screen(&self) -> bool {
        match self {
            Win::Ax(element) => element.is_full_screen(),
            Win::Own(window) => window
                .with(|window, _| window.styleMask().contains(objc2_app_kit::NSWindowStyleMask::FullScreen))
                .unwrap_or(false),
        }
    }

    /// Whether its app doesn't let it be resized. Gestos's own aren't tiled if so.
    pub fn is_fixed_size(&self) -> bool {
        match self {
            Win::Ax(element) => element.is_fixed_size(),
            Win::Own(_) => false,
        }
    }

    /// Whether it's an ordinary window that can be moved and resized. Of Gestos's own, that's a
    /// resizable window with a title bar, as the Gestures window is, and not a sheet, a panel, the
    /// trail, or a window of a fixed size, as Settings is.
    pub fn is_tileable(&self) -> bool {
        match self {
            Win::Ax(element) => element.is_tileable(),
            Win::Own(window) => window
                .with(|window, _| {
                    use objc2_app_kit::NSWindowStyleMask as Style;
                    let style = window.styleMask();
                    window.isVisible()
                        && !window.isMiniaturized()
                        && !window.isSheet()
                        && window.level() == objc2_app_kit::NSNormalWindowLevel
                        && style.contains(Style::Titled)
                        && style.contains(Style::Resizable)
                        && !style.contains(Style::FullScreen)
                })
                .unwrap_or(false),
        }
    }
}
