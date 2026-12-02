//! A global keyboard shortcut, through Carbon's hotkeys, which need no permission: macOS tells
//! the app when the shortcut is pressed, and nothing else that's typed.

use crate::settings::Shortcut;
use std::ffi::c_void;
use std::ptr;

type OSStatus = i32;
type EventTargetRef = *mut c_void;
type EventHotKeyRef = *mut c_void;
type EventHandlerUPP = extern "C" fn(*mut c_void, *mut c_void, *mut c_void) -> OSStatus;

#[repr(C)]
struct EventTypeSpec {
    event_class: u32,
    event_kind: u32,
}

#[repr(C)]
struct EventHotKeyID {
    signature: u32,
    id: u32,
}

const KEYBOARD_EVENTS: u32 = u32::from_be_bytes(*b"keyb");
const HOTKEY_PRESSED: u32 = 5;
const SIGNATURE: u32 = u32::from_be_bytes(*b"GSTS");

#[link(name = "Carbon", kind = "framework")]
extern "C" {
    fn GetApplicationEventTarget() -> EventTargetRef;
    fn InstallEventHandler(
        target: EventTargetRef,
        handler: EventHandlerUPP,
        count: u32,
        types: *const EventTypeSpec,
        user_data: *mut c_void,
        handler_ref: *mut *mut c_void,
    ) -> OSStatus;
    fn RegisterEventHotKey(
        key_code: u32,
        modifiers: u32,
        id: EventHotKeyID,
        target: EventTargetRef,
        options: u32,
        hotkey: *mut EventHotKeyRef,
    ) -> OSStatus;
    fn UnregisterEventHotKey(hotkey: EventHotKeyRef) -> OSStatus;
}

thread_local! {
    static PRESSED: std::cell::RefCell<Option<Box<dyn Fn()>>> = const { std::cell::RefCell::new(None) };
}

extern "C" fn on_hotkey(_call: *mut c_void, _event: *mut c_void, _data: *mut c_void) -> OSStatus {
    PRESSED.with(|pressed| {
        if let Some(pressed) = pressed.borrow().as_ref() {
            pressed();
        }
    });
    0
}

/// The shortcut while it's registered.
pub struct Hotkey {
    hotkey: EventHotKeyRef,
    pub shortcut: Shortcut,
}

impl Drop for Hotkey {
    fn drop(&mut self) {
        unsafe { UnregisterEventHotKey(self.hotkey) };
    }
}

/// Says what to do when a shortcut is pressed. Done once, on the main thread.
pub fn when_pressed(pressed: impl Fn() + 'static) {
    PRESSED.with(|slot| *slot.borrow_mut() = Some(Box::new(pressed)));
    let spec = EventTypeSpec { event_class: KEYBOARD_EVENTS, event_kind: HOTKEY_PRESSED };
    unsafe {
        InstallEventHandler(GetApplicationEventTarget(), on_hotkey, 1, &spec, ptr::null_mut(), ptr::null_mut());
    }
}

/// Registers the shortcut. Another app may have it already, which is why it can fail.
pub fn register(shortcut: Shortcut) -> Result<Hotkey, String> {
    let mut hotkey: EventHotKeyRef = ptr::null_mut();
    let id = EventHotKeyID { signature: SIGNATURE, id: 1 };
    let status = unsafe {
        RegisterEventHotKey(shortcut.key_code, shortcut.modifiers, id, GetApplicationEventTarget(), 0, &mut hotkey)
    };
    if status != 0 || hotkey.is_null() {
        return Err(format!("macOS refused the shortcut (error {status}); another app may use it"));
    }
    Ok(Hotkey { hotkey, shortcut })
}
