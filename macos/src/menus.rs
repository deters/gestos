//! An app's shortcuts, read from its menus through Accessibility, as the Linux app reads them
//! from an app's Keyboard Shortcuts window. Each menu is a section, like "File" or "Edit", with the
//! items in it, and in its submenus, that have a shortcut.
//!
//! Menus only exist while their app runs, so what was read last is kept for each app, in
//! `menu-shortcuts.json` beside the Mac's settings, and shown while the app isn't running. They're
//! read again, away from the main thread, when an app comes to the front or its page is shown.

use crate::windows::Element;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// How long after reading an app's menus they're read again, at the soonest.
const READ_AGAIN_AFTER: Duration = Duration::from_secs(60);
/// How deep submenus are read, and how many items at most, so a huge menu can't hold it up.
const MAX_DEPTH: usize = 3;
const MAX_ITEMS: usize = 2000;

/// One of an app's shortcuts: its menu item's title, and its keys as Gestos writes them, like
/// `Super+Shift+N`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Shortcut {
    pub title: String,
    pub keys: String,
}

/// A menu's shortcuts, under its title.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Section {
    pub title: String,
    pub shortcuts: Vec<Shortcut>,
}

fn path() -> PathBuf {
    crate::settings::path().with_file_name("menu-shortcuts.json")
}

fn load() -> BTreeMap<String, Vec<Section>> {
    // What was read before Fn was, whose keys with Fn are wrong, like Control+F for Fill: each
    // app's menus are read again instead.
    let _ = std::fs::remove_file(crate::settings::path().with_file_name("app-shortcuts.json"));
    std::fs::read_to_string(path()).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default()
}

/// The shortcuts read last from an app's menus, by its bundle ID, or None if they never were.
pub fn shortcuts_of(app: &str) -> Option<Vec<Section>> {
    load().remove(app)
}

/// What an app calls the shortcut with these keys in its menus, if it has one.
pub fn title_for(app: &str, keys: &str) -> Option<String> {
    shortcuts_of(app)?
        .into_iter()
        .flat_map(|section| section.shortcuts)
        .find(|shortcut| crate::catalog::same_keys(&shortcut.keys, keys))
        .map(|shortcut| shortcut.title)
}

/// The keys of a shortcut from its item's character, its key's code, or its glyph, with its
/// modifiers, as macOS's menus give them: no bit set is Command alone, and 16 is Fn.
fn keys(character: &str, code: Option<i64>, glyph: Option<i64>, modifiers: i64) -> Option<String> {
    let (key, shifted) = match character.chars().next() {
        Some(c) => key_of_char(c)?,
        None => match (code, glyph) {
            (Some(code), _) => (crate::keycodes::key_name(u16::try_from(code).ok()?)?, false),
            (None, Some(glyph)) => (key_of_glyph(glyph)?.to_string(), false),
            _ => return None,
        },
    };
    let mut parts = Vec::new();
    // Keys that send Fn's flag by themselves, like the arrows.
    let fn_flag = crate::keycodes::Modifier::Function.event_flag();
    let sends_fn = crate::keycodes::key_code(&key).is_some_and(|code| crate::keycodes::key_flags(code) & fn_flag != 0);
    if modifiers & 16 != 0 {
        // With those, Fn can't be told apart from the same keys without it, like Control+Left,
        // which switches Spaces where Fn+Control+Left tiles the window left. Left out.
        if sends_fn {
            return None;
        }
        parts.push("Fn");
    }
    if modifiers & 4 != 0 {
        parts.push("Control");
    }
    if modifiers & 2 != 0 {
        parts.push("Alt");
    }
    if modifiers & 1 != 0 || shifted {
        parts.push("Shift");
    }
    if modifiers & 8 == 0 {
        parts.push("Super");
    }
    let parts: Vec<String> = parts.into_iter().map(str::to_string).chain([key]).collect();
    Some(parts.join("+"))
}

/// A key equivalent's key, as Gestos names it, and whether Shift types it.
fn key_of_char(c: char) -> Option<(String, bool)> {
    if c.is_ascii_alphabetic() {
        return Some((c.to_ascii_uppercase().to_string(), false));
    }
    if c.is_ascii_digit() {
        return Some((c.to_string(), false));
    }
    let (name, shifted) = match c {
        '-' => ("minus", false),
        '_' => ("minus", true),
        '=' => ("equal", false),
        '+' => ("equal", true),
        '[' => ("bracketleft", false),
        '{' => ("bracketleft", true),
        ']' => ("bracketright", false),
        '}' => ("bracketright", true),
        ';' => ("semicolon", false),
        ':' => ("semicolon", true),
        '\'' => ("apostrophe", false),
        '"' => ("apostrophe", true),
        '`' => ("grave", false),
        '~' => ("grave", true),
        '\\' => ("backslash", false),
        '|' => ("backslash", true),
        ',' => ("comma", false),
        '<' => ("comma", true),
        '.' => ("period", false),
        '>' => ("period", true),
        '/' => ("slash", false),
        '?' => ("slash", true),
        '!' => ("1", true),
        '@' => ("2", true),
        '#' => ("3", true),
        '$' => ("4", true),
        '%' => ("5", true),
        '^' => ("6", true),
        '&' => ("7", true),
        '*' => ("8", true),
        '(' => ("9", true),
        ')' => ("0", true),
        ' ' => ("space", false),
        '\r' | '\n' | '\u{3}' => ("Return", false),
        '\t' => ("Tab", false),
        '\u{8}' | '\u{7f}' => ("BackSpace", false),
        '\u{1b}' => ("Escape", false),
        // AppKit's function keys, as key equivalents write them.
        '\u{F700}' => ("Up", false),
        '\u{F701}' => ("Down", false),
        '\u{F702}' => ("Left", false),
        '\u{F703}' => ("Right", false),
        '\u{F728}' => ("Delete", false),
        '\u{F729}' => ("Home", false),
        '\u{F72B}' => ("End", false),
        '\u{F72C}' => ("Page_Up", false),
        '\u{F72D}' => ("Page_Down", false),
        c if ('\u{F704}'..='\u{F717}').contains(&c) => {
            return Some((format!("F{}", c as u32 - 0xF704 + 1), false));
        }
        _ => return None,
    };
    Some((name.to_string(), shifted))
}

/// A key a menu shows by a glyph, as its `kMenu…Glyph` numbers it.
fn key_of_glyph(glyph: i64) -> Option<&'static str> {
    const FUNCTION: [&str; 12] = ["F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12"];
    Some(match glyph {
        0x02 | 0x03 => "Tab",
        0x04 | 0x0B | 0x0D => "Return",
        0x09 => "space",
        0x0A => "Delete",
        0x17 => "BackSpace",
        0x1B => "Escape",
        0x62 => "Page_Up",
        0x6B => "Page_Down",
        0x64 => "Left",
        0x65 => "Right",
        0x68 => "Up",
        0x6A => "Down",
        0x66 => "Home",
        0x69 => "End",
        0x6F..=0x7A => FUNCTION[(glyph - 0x6F) as usize],
        _ => return None,
    })
}

/// Reads the shortcuts in a menu's items, and in its submenus', into `found`.
fn read_menu(menu: &Element, depth: usize, found: &mut Vec<Shortcut>, seen: &mut HashSet<String>, count: &mut usize) {
    for item in menu.elements("AXChildren") {
        *count += 1;
        if *count > MAX_ITEMS {
            return;
        }
        let title = item.string("AXTitle");
        let character = item.string("AXMenuItemCmdChar");
        let code = item.integer("AXMenuItemCmdVirtualKey");
        let glyph = item.integer("AXMenuItemCmdGlyph").filter(|glyph| *glyph != 0);
        if !title.trim().is_empty() && (!character.is_empty() || code.is_some() || glyph.is_some()) {
            let modifiers = item.integer("AXMenuItemCmdModifiers").unwrap_or(0);
            if let Some(keys) = keys(&character, code, glyph, modifiers) {
                // The first item with them is the one they press.
                if seen.insert(keys.to_lowercase()) {
                    found.push(Shortcut { title: title.trim().to_string(), keys });
                }
            }
        }
        if depth < MAX_DEPTH {
            for submenu in item.elements("AXChildren") {
                read_menu(&submenu, depth + 1, found, seen, count);
            }
        }
    }
}

/// Reads the shortcuts in the menus of an app running as `pid`, each menu a section. The Apple
/// menu is the system's, and left out.
pub fn read(pid: i32) -> Vec<Section> {
    let app = Element::app(pid);
    let Some(bar) = app.child("AXMenuBar") else { return Vec::new() };
    let mut sections = Vec::new();
    let mut seen = HashSet::new();
    let mut count = 0;
    for menu in bar.elements("AXChildren").into_iter().skip(1) {
        let title = menu.string("AXTitle");
        let mut found = Vec::new();
        for list in menu.elements("AXChildren") {
            read_menu(&list, 1, &mut found, &mut seen, &mut count);
        }
        if !found.is_empty() {
            sections.push(Section { title, shortcuts: found });
        }
    }
    sections
}

/// Chooses the menu item of the app running as `pid` that has these keys, as clicking it would,
/// as some of macOS's shortcuts, like those of its Window menu, don't come through as keys sent
/// by another app. The menus are looked through from the last, where the Window menu is, so it's
/// found soon. Whether there was one.
pub fn choose_item(pid: i32, wanted: &str) -> bool {
    fn find(menu: &Element, wanted: &str, depth: usize, count: &mut usize) -> Option<Element> {
        for item in menu.elements("AXChildren") {
            *count += 1;
            if *count > MAX_ITEMS {
                return None;
            }
            let character = item.string("AXMenuItemCmdChar");
            let code = item.integer("AXMenuItemCmdVirtualKey");
            let glyph = item.integer("AXMenuItemCmdGlyph").filter(|glyph| *glyph != 0);
            let modifiers = item.integer("AXMenuItemCmdModifiers").unwrap_or(0);
            if keys(&character, code, glyph, modifiers).is_some_and(|keys| crate::catalog::same_keys(&keys, wanted)) {
                return Some(item);
            }
            if depth < MAX_DEPTH {
                for submenu in item.elements("AXChildren") {
                    if let Some(found) = find(&submenu, wanted, depth + 1, count) {
                        return Some(found);
                    }
                }
            }
        }
        None
    }
    let app = Element::app(pid);
    let Some(bar) = app.child("AXMenuBar") else { return false };
    let mut count = 0;
    for menu in bar.elements("AXChildren").into_iter().skip(1).rev() {
        for list in menu.elements("AXChildren") {
            if let Some(item) = find(&list, wanted, 1, &mut count) {
                return item.press();
            }
        }
    }
    false
}

/// When each app's menus were read last, so they aren't read again too soon, and the apps being
/// read, so one isn't read twice at once.
static READ_AT: Mutex<Option<HashMap<String, Instant>>> = Mutex::new(None);
static READING: Mutex<Option<HashSet<String>>> = Mutex::new(None);
/// Keeps two readings from writing the file at once.
static SAVING: Mutex<()> = Mutex::new(());

/// Reads an app's menus again, away from the main thread, unless they were read a moment ago,
/// and keeps them. `changed` runs, on the main thread, if they're not what was kept. Asked for,
/// they're read whenever, and `changed` runs once they're read, whatever they are.
pub fn refresh(pid: i32, app: String, asked: bool, changed: fn()) {
    if pid == std::process::id() as i32 || !crate::windows::is_trusted(false) {
        return;
    }
    if !asked && READ_AT.lock().is_ok_and(|read_at| {
        read_at.as_ref().and_then(|read_at| read_at.get(&app)).is_some_and(|at| at.elapsed() < READ_AGAIN_AFTER)
    }) {
        return;
    }
    let Ok(mut reading) = READING.lock() else { return };
    if !reading.get_or_insert_with(HashSet::new).insert(app.clone()) {
        return;
    }
    drop(reading);
    std::thread::spawn(move || {
        let sections = read(pid);
        if let Ok(mut reading) = READING.lock() {
            reading.get_or_insert_with(HashSet::new).remove(&app);
        }
        // An app just opened may not have made its menus yet, so it can be read again at once.
        if sections.is_empty() {
            if asked {
                crate::app::on_main(Box::new(changed));
            }
            return;
        }
        if let Ok(mut read_at) = READ_AT.lock() {
            read_at.get_or_insert_with(HashMap::new).insert(app.clone(), Instant::now());
        }
        let Ok(_saving) = SAVING.lock() else { return };
        let mut kept = load();
        if kept.get(&app) == Some(&sections) {
            if asked {
                crate::app::on_main(Box::new(changed));
            }
            return;
        }
        kept.insert(app, sections);
        if let Ok(text) = serde_json::to_string(&kept) {
            let path = path();
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            if let Err(e) = std::fs::write(&path, text) {
                eprintln!("gestos: Couldn't keep the shortcuts read from an app's menus: {e}");
                return;
            }
        }
        crate::app::on_main(Box::new(changed));
    });
}

/// Reads an app's menus again if it's running, as its page is shown, or as asked.
pub fn refresh_app(app: &str, asked: bool, changed: fn()) {
    let id = objc2_foundation::NSString::from_str(app);
    let running = objc2_app_kit::NSRunningApplication::runningApplicationsWithBundleIdentifier(&id);
    if let Some(first) = running.iter().next() {
        refresh(first.processIdentifier(), app.to_string(), asked, changed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_written_as_gestos_writes_them() {
        assert_eq!(keys("N", None, None, 0).as_deref(), Some("Super+N"));
        assert_eq!(keys("N", None, None, 1).as_deref(), Some("Shift+Super+N"));
        assert_eq!(keys("F", None, None, 4 | 2).as_deref(), Some("Control+Alt+Super+F"));
        assert_eq!(keys("+", None, None, 0).as_deref(), Some("Shift+Super+equal"));
        assert_eq!(keys("?", None, None, 0).as_deref(), Some("Shift+Super+slash"));
        assert_eq!(keys("\u{F702}", None, None, 2).as_deref(), Some("Alt+Super+Left"));
        assert_eq!(keys("", None, Some(0x17), 0).as_deref(), Some("Super+BackSpace"));
        assert_eq!(keys("", Some(0x7A), None, 8).as_deref(), Some("F1"));
        assert_eq!(keys("", None, None, 0), None);
        // Fn, as macOS 15's Fill and Enter Full Screen have it.
        assert_eq!(keys("F", None, None, 16 | 8 | 4).as_deref(), Some("Fn+Control+F"));
        assert_eq!(keys("F", None, None, 16 | 8).as_deref(), Some("Fn+F"));
        assert_eq!(keys("\u{F702}", None, None, 16 | 8 | 4), None);
    }

    #[test]
    fn every_key_written_is_one_gestos_can_press() {
        for keys in ["Super+N", "Shift+Super+equal", "Alt+Super+Left", "Super+BackSpace", "F1", "Control+Super+space", "Fn+Control+F"] {
            assert!(crate::keycodes::parse_combo(keys).is_ok(), "{keys}");
        }
    }
}
