//! macOS's own actions, the `mac` ones, as GNOME's are the `gnome` ones on Linux: placing the
//! window in front, the display and the Mac's power, its brightness, and its microphone.

use crate::layout::Rect;
use crate::windows;
use objc2_app_kit::NSWorkspace;
use objc2_foundation::{NSString, NSURL};
use std::ffi::{c_char, c_void, CString};

/// The `mac` actions offered, by key, with the category each is under, as Linux files GNOME's.
pub const OFFERED: &[(&str, crate::catalog::Category)] = {
    use crate::catalog::Category::*;
    &[
        ("center-window", Windows),
        ("left-half", Windows),
        ("right-half", Windows),
        ("top-half", Windows),
        ("bottom-half", Windows),
        ("arrange-left-right", Windows),
        ("arrange-right-left", Windows),
        ("arrange-top-bottom", Windows),
        ("arrange-bottom-top", Windows),
        ("arrange-left-quarters", Windows),
        ("arrange-right-quarters", Windows),
        ("arrange-top-quarters", Windows),
        ("arrange-bottom-quarters", Windows),
        ("previous-size", Windows),
        ("next-display", Navigation),
        ("screenshot-options", Screenshots),
        ("toggle-microphone", SoundAndMedia),
        ("brightness-up", System),
        ("brightness-down", System),
        ("keyboard-brightness-up", System),
        ("keyboard-brightness-down", System),
        ("sleep-display", System),
        ("screen-saver", System),
        ("sleep", System),
    ]
};

// The media keys' codes for the brightness of the screen and of the keyboard.
const BRIGHTNESS_UP: i64 = 2;
const BRIGHTNESS_DOWN: i64 = 3;
const KEYBOARD_BRIGHTNESS_UP: i64 = 21;
const KEYBOARD_BRIGHTNESS_DOWN: i64 = 22;

/// The actions that choose macOS's own items for windows, which it has from macOS 15 on, in the
/// Window menu of apps that have one, under "Move & Resize", by their keys.
const FROM_MACOS_15: &[(&str, &str)] = &[
    // The window in front on one side and the one behind it on the other, or the others in
    // quarters.
    ("arrange-left-right", "Control+Shift+Left"),
    ("arrange-right-left", "Control+Shift+Right"),
    ("arrange-top-bottom", "Control+Shift+Up"),
    ("arrange-bottom-top", "Control+Shift+Down"),
    ("arrange-left-quarters", "Control+Alt+Shift+Left"),
    ("arrange-right-quarters", "Control+Alt+Shift+Right"),
    ("arrange-top-quarters", "Control+Alt+Shift+Up"),
    ("arrange-bottom-quarters", "Control+Alt+Shift+Down"),
    ("previous-size", "Control+R"),
];

/// Whether an action works on this Mac's macOS, so it's offered.
pub fn available(key: &str) -> bool {
    !FROM_MACOS_15.iter().any(|(own, _)| *own == key) || macos_version() >= 15
}

fn macos_version() -> isize {
    objc2_foundation::NSProcessInfo::processInfo().operatingSystemVersion().majorVersion
}

pub fn run(key: &str) -> Result<(), String> {
    if !available(key) {
        return Err("This action needs macOS 15 or later".to_string());
    }
    // Chosen in the menu, as the keys, held with the Globe key, don't come through from Gestos.
    if let Some((_, keys)) = FROM_MACOS_15.iter().find(|(own, _)| *own == key) {
        return choose_in_window_menu(keys);
    }
    match key {
        "center-window" => place(|frame, area, _| {
            let (width, height) = (frame.width.min(area.width), frame.height.min(area.height));
            Rect::new(area.x + (area.width - width) / 2.0, area.y + (area.height - height) / 2.0, width, height)
        }),
        // Exactly half the screen's room, which tiling takes as snapped, as one snapped by macOS.
        "left-half" => toggle_half(area_left),
        "right-half" => toggle_half(area_right),
        "top-half" => toggle_half(area_top),
        "bottom-half" => toggle_half(area_bottom),
        "next-display" => place(|frame, area, areas| on_next_display(frame, area, areas)),
        "screenshot-options" => open("/System/Applications/Utilities/Screenshot.app"),
        "screen-saver" => open("/System/Library/CoreServices/ScreenSaverEngine.app"),
        "brightness-up" => Ok(crate::actions::media_key(BRIGHTNESS_UP)),
        "brightness-down" => Ok(crate::actions::media_key(BRIGHTNESS_DOWN)),
        "keyboard-brightness-up" => Ok(crate::actions::media_key(KEYBOARD_BRIGHTNESS_UP)),
        "keyboard-brightness-down" => Ok(crate::actions::media_key(KEYBOARD_BRIGHTNESS_DOWN)),
        "toggle-microphone" => toggle_microphone(),
        "sleep-display" => sleep_display(),
        "sleep" => sleep(),
        _ => Err(format!("\"{key}\" isn't one of macOS's actions")),
    }
}

/// The SF Symbol an action is shown with, as macOS's Window menu shows where each puts the
/// window.
/// From macOS 15 on, those its own Window menu shows, with the window in front dark and the
/// others light; before, the older ones, which only show where one window goes.
pub fn symbol(key: &str) -> Option<&'static str> {
    let own = macos_version() >= 15;
    Some(match key {
        "center-window" if own => "inset.filled.center.rectangle",
        "left-half" if own => "inset.filled.lefthalf.rectangle",
        "right-half" if own => "inset.filled.righthalf.rectangle",
        "top-half" if own => "inset.filled.tophalf.rectangle",
        "bottom-half" if own => "inset.filled.bottomhalf.rectangle",
        "center-window" => "rectangle.center.inset.filled",
        "left-half" => "rectangle.lefthalf.inset.filled",
        "right-half" => "rectangle.righthalf.inset.filled",
        "top-half" => "rectangle.tophalf.inset.filled",
        "bottom-half" => "rectangle.bottomhalf.inset.filled",
        // Only offered from macOS 15 on.
        "arrange-left-right" => "inset.filled.lefthalf.righthalf.rectangle",
        "arrange-right-left" => "inset.filled.righthalf.lefthalf.rectangle",
        "arrange-top-bottom" => "inset.filled.tophalf.bottomhalf.rectangle",
        "arrange-bottom-top" => "inset.filled.bottomhalf.tophalf.rectangle",
        "arrange-left-quarters" => "inset.filled.lefthalf.topright.bottomright.rectangle",
        "arrange-right-quarters" => "inset.filled.topleft.bottomleft.righthalf.rectangle",
        "arrange-top-quarters" => "inset.filled.tophalf.bottomleft.bottomright.rectangle",
        "arrange-bottom-quarters" => "inset.filled.topleft.topright.bottomhalf.rectangle",
        "previous-size" => "arrow.uturn.backward.square",
        "next-display" => "display.2",
        _ => return None,
    })
}

/// Fill's symbol: macOS 15's own, or arrows to every corner before, which tell it apart from
/// Center's.
pub fn fill_symbol() -> &'static str {
    if macos_version() >= 15 {
        "inset.filled.rectangle"
    } else {
        "arrow.up.left.and.down.right.and.arrow.up.right.and.down.left"
    }
}

/// Chooses the item with these keys in the menus of the app in front.
fn choose_in_window_menu(keys: &str) -> Result<(), String> {
    let front = NSWorkspace::sharedWorkspace().frontmostApplication().ok_or("No app is in front")?;
    if crate::menus::choose_item(front.processIdentifier(), keys) {
        Ok(())
    } else {
        Err("The app in front has no \u{201c}Move & Resize\u{201d} in its Window menu".to_string())
    }
}

/// Where each window was before an action put it on a half of the screen, to go back to.
static BEFORE_HALF: std::sync::Mutex<Vec<(windows::WindowId, Rect)>> = std::sync::Mutex::new(Vec::new());

/// Puts the window in front on a half of its screen, or, when it's there already, back where it
/// was before, as GNOME's tiling to a side toggles.
fn toggle_half(half: fn(Rect) -> Rect) -> Result<(), String> {
    place(move |frame, area, _| half_or_back(frame, area, half))
}

fn half_or_back(frame: Rect, area: Rect, half: fn(Rect) -> Rect) -> Rect {
    let target = half(area);
    let Some(id) = current_window() else { return target };
    let Ok(mut before) = BEFORE_HALF.lock() else { return target };
    if is_at(frame, target) {
        if let Some(index) = before.iter().position(|(window, _)| *window == id) {
            return before.remove(index).1;
        }
        return target;
    }
    // Only on a half of its own, not from another half, so it goes back to where the user had it.
    if ![area_left(area), area_right(area), area_top(area), area_bottom(area)].iter().any(|h| is_at(frame, *h)) {
        before.retain(|(window, _)| *window != id);
        before.push((id, frame));
    }
    target
}

fn area_left(area: Rect) -> Rect {
    Rect::new(area.x, area.y, area.width / 2.0, area.height)
}

fn area_right(area: Rect) -> Rect {
    Rect::new(area.x + area.width / 2.0, area.y, area.width / 2.0, area.height)
}

fn area_top(area: Rect) -> Rect {
    Rect::new(area.x, area.y, area.width, area.height / 2.0)
}

fn area_bottom(area: Rect) -> Rect {
    Rect::new(area.x, area.y + area.height / 2.0, area.width, area.height / 2.0)
}

/// Whether a window is where a rectangle is, as far as its app rounds its size.
fn is_at(frame: Rect, rect: Rect) -> bool {
    let near = |a: f64, b: f64| (a - b).abs() <= 2.0;
    near(frame.x, rect.x) && near(frame.y, rect.y) && near(frame.width, rect.width) && near(frame.height, rect.height)
}

std::thread_local! {
    /// The window `place` is placing, for what it places it by.
    static PLACING: std::cell::Cell<Option<windows::WindowId>> = const { std::cell::Cell::new(None) };
}

fn current_window() -> Option<windows::WindowId> {
    PLACING.with(|placing| placing.get())
}

/// Moves and sizes the window in front, from where it is, its screen's room, and every screen's.
fn place(to: impl FnOnce(Rect, Rect, &[Rect]) -> Rect + Send) -> Result<(), String> {
    // Read here, as the main thread reads them from the screens, which it may be doing then.
    let areas = crate::app::screen_areas();
    windows::with_focused_window(|window| {
        let frame = window.frame().ok_or("The window has no place on the screen")?;
        let area = crate::tiling::area_of(frame, &areas).ok_or("There's no screen")?;
        PLACING.with(|placing| placing.set(window.window_id()));
        let placed = to(frame, area, &areas);
        PLACING.with(|placing| placing.set(None));
        if window.set_frame(placed) {
            Ok(())
        } else {
            Err("The window can't be moved".to_string())
        }
    })
    .unwrap_or_else(|| Err("No window has focus".to_string()))
}

/// The same place and size on the next screen, in proportion, as far as that screen holds it.
fn on_next_display(frame: Rect, area: Rect, areas: &[Rect]) -> Rect {
    let index = areas.iter().position(|a| *a == area).unwrap_or(0);
    let next = areas[(index + 1) % areas.len()];
    let (width, height) = (frame.width.min(next.width), frame.height.min(next.height));
    let x = next.x + (frame.x - area.x) / area.width.max(1.0) * next.width;
    let y = next.y + (frame.y - area.y) / area.height.max(1.0) * next.height;
    Rect::new(x.min(next.x + next.width - width), y.min(next.y + next.height - height), width, height)
}

fn open(path: &str) -> Result<(), String> {
    let url = NSURL::fileURLWithPath(&NSString::from_str(path));
    if NSWorkspace::sharedWorkspace().openURL(&url) {
        Ok(())
    } else {
        Err(format!("{path} didn't open"))
    }
}

#[link(name = "IOKit", kind = "framework")]
extern "C" {
    fn IOServiceMatching(name: *const c_char) -> *mut c_void;
    fn IOServiceGetMatchingService(main_port: u32, matching: *mut c_void) -> u32;
    fn IORegistryEntrySetCFProperty(entry: u32, name: *const c_void, value: *const c_void) -> i32;
    fn IOObjectRelease(object: u32) -> i32;
    fn IOPMFindPowerManagement(main_port: u32) -> u32;
    fn IOPMSleepSystem(connection: u32) -> i32;
    fn IOServiceClose(connection: u32) -> i32;
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFStringCreateWithCString(alloc: *const c_void, text: *const c_char, encoding: u32) -> *const c_void;
    fn CFRelease(cf: *const c_void);
    static kCFBooleanTrue: *const c_void;
}

/// Turns the displays off, as their own timer does, until the mouse or a key wakes them.
fn sleep_display() -> Result<(), String> {
    let class = CString::new("IODisplayWrangler").unwrap_or_default();
    let name = CString::new("IORequestIdle").unwrap_or_default();
    unsafe {
        let wrangler = IOServiceGetMatchingService(0, IOServiceMatching(class.as_ptr()));
        if wrangler == 0 {
            return Err("The display can't be turned off here".to_string());
        }
        let key = CFStringCreateWithCString(std::ptr::null(), name.as_ptr(), 0x0800_0100);
        let result = IORegistryEntrySetCFProperty(wrangler, key, kCFBooleanTrue);
        CFRelease(key);
        IOObjectRelease(wrangler);
        if result == 0 {
            Ok(())
        } else {
            Err(format!("macOS didn't turn the display off ({result:#x})"))
        }
    }
}

/// Puts the Mac to sleep, as Sleep in the Apple menu does.
fn sleep() -> Result<(), String> {
    unsafe {
        let power = IOPMFindPowerManagement(0);
        if power == 0 {
            return Err("macOS didn't let Gestos put the Mac to sleep".to_string());
        }
        let result = IOPMSleepSystem(power);
        IOServiceClose(power);
        if result == 0 {
            Ok(())
        } else {
            Err(format!("macOS didn't put the Mac to sleep ({result:#x})"))
        }
    }
}

#[repr(C)]
struct AudioAddress {
    selector: u32,
    scope: u32,
    element: u32,
}

#[link(name = "CoreAudio", kind = "framework")]
extern "C" {
    fn AudioObjectGetPropertyData(
        object: u32,
        address: *const AudioAddress,
        qualifier_size: u32,
        qualifier: *const c_void,
        size: *mut u32,
        data: *mut c_void,
    ) -> i32;
    fn AudioObjectSetPropertyData(
        object: u32,
        address: *const AudioAddress,
        qualifier_size: u32,
        qualifier: *const c_void,
        size: u32,
        data: *const c_void,
    ) -> i32;
}

const fn four(code: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*code)
}

/// Mutes the microphone in use, or turns it back on, as GNOME's "mic-mute" does.
fn toggle_microphone() -> Result<(), String> {
    const SYSTEM: u32 = 1;
    let default_input = AudioAddress { selector: four(b"dIn "), scope: four(b"glob"), element: 0 };
    let mut device: u32 = 0;
    let mut size = std::mem::size_of::<u32>() as u32;
    let found = unsafe {
        AudioObjectGetPropertyData(SYSTEM, &default_input, 0, std::ptr::null(), &mut size, &mut device as *mut u32 as *mut c_void)
    };
    if found != 0 || device == 0 {
        return Err("There's no microphone".to_string());
    }
    let mute = AudioAddress { selector: four(b"mute"), scope: four(b"inpt"), element: 0 };
    let mut muted: u32 = 0;
    let mut size = std::mem::size_of::<u32>() as u32;
    if unsafe { AudioObjectGetPropertyData(device, &mute, 0, std::ptr::null(), &mut size, &mut muted as *mut u32 as *mut c_void) } != 0 {
        return Err("The microphone in use can't be muted".to_string());
    }
    let now: u32 = if muted == 0 { 1 } else { 0 };
    let set = unsafe {
        AudioObjectSetPropertyData(device, &mute, 0, std::ptr::null(), std::mem::size_of::<u32>() as u32, &now as *const u32 as *const c_void)
    };
    if set != 0 {
        return Err("The microphone in use can't be muted".to_string());
    }
    println!("gestos: The microphone is {}.", if now == 1 { "muted" } else { "on" });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_action_offered_has_a_name() {
        for (key, _) in OFFERED {
            assert!(crate::config::mac_action_name(key).is_some(), "{key}");
        }
    }

    #[test]
    fn a_half_goes_back_to_where_the_window_was() {
        let area = Rect::new(0.0, 25.0, 1440.0, 875.0);
        let own = Rect::new(100.0, 100.0, 600.0, 400.0);
        PLACING.with(|placing| placing.set(Some(7)));
        let left = half_or_back(own, area, area_left);
        assert_eq!(left, area_left(area));
        // From one half to another, it still goes back to where it was before the first.
        let right = half_or_back(left, area, area_right);
        assert_eq!(right, area_right(area));
        assert_eq!(half_or_back(right, area, area_right), own);
        PLACING.with(|placing| placing.set(None));
    }

    #[test]
    fn moves_a_window_to_the_next_display_where_it_was_on_this_one() {
        let areas = [Rect::new(0.0, 25.0, 1440.0, 875.0), Rect::new(1440.0, 0.0, 1920.0, 1080.0)];
        let moved = on_next_display(Rect::new(720.0, 25.0, 720.0, 875.0), areas[0], &areas);
        assert_eq!(moved, Rect::new(2400.0, 0.0, 720.0, 875.0));
        // From the last, it goes to the first, and no bigger than that one holds.
        let back = on_next_display(Rect::new(1440.0, 0.0, 1920.0, 1080.0), areas[1], &areas);
        assert_eq!(back, Rect::new(0.0, 25.0, 1440.0, 875.0));
    }
}
