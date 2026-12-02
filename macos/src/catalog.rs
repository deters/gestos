//! The actions a gesture can do on macOS, as the Gestures window offers them: named as macOS
//! names things, in categories, with an SF Symbol each. They're saved as the same actions as on
//! Linux, so a gestures file works on both.

use crate::config::ActionType;
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Entry {
    /// As saved in `gestos.yaml`, like `workspace-right`.
    pub action: String,
    pub name: String,
    pub category: &'static str,
    pub symbol: &'static str,
}

pub const SPACES: &str = "Spaces & Windows";
pub const APPS: &str = "Apps";
pub const SYSTEM: &str = "System";
pub const MEDIA: &str = "Sound & Media";
pub const KEYS: &str = "Keyboard Shortcuts";
pub const COMMANDS: &str = "Commands";
pub const OTHER: &str = "Other";
/// For gestures made on Linux with actions macOS doesn't have.
pub const NOT_HERE: &str = "Not on macOS";

/// The categories, in the order they're shown.
pub const CATEGORIES: [&str; 8] = [SPACES, APPS, SYSTEM, MEDIA, KEYS, COMMANDS, OTHER, NOT_HERE];

const PRESETS: &[(&str, &str, &str, &str)] = &[
    ("workspace-left", "Previous Space", SPACES, "arrow.left.square"),
    ("workspace-right", "Next Space", SPACES, "arrow.right.square"),
    ("show-overview", "Mission Control", SPACES, "rectangle.3.group"),
    ("workspace-down", "Show the App's Windows", SPACES, "macwindow.on.rectangle"),
    ("show-desktop", "Show Desktop", SPACES, "menubar.dock.rectangle"),
    ("iconify", "Minimize Window", SPACES, "minus.square"),
    ("kill", "Close Window", SPACES, "xmark.square"),
    ("toggle-maximized", "Zoom Window", SPACES, "plus.square"),
    ("toggle-fullscreen", "Full Screen", SPACES, "arrow.up.left.and.arrow.down.right"),
    ("toggle-tile-windows", "Tile Windows", SPACES, "rectangle.split.3x1"),
    ("show-app-grid", "Launchpad", APPS, "square.grid.3x3"),
    ("search", "Spotlight", APPS, "magnifyingglass"),
    ("terminal", "Open Terminal", APPS, "terminal"),
    ("www", "Open Web Browser", APPS, "safari"),
    ("email", "Open Mail", APPS, "envelope"),
    ("home", "Open Home Folder", APPS, "house"),
    ("calculator", "Open Calculator", APPS, "plus.forwardslash.minus"),
    ("control-center", "Open System Settings", APPS, "gearshape"),
    ("lock-screen", "Lock Screen", SYSTEM, "lock"),
    ("logout", "Log Out", SYSTEM, "rectangle.portrait.and.arrow.right"),
    ("screenshot", "Take Screenshot", SYSTEM, "camera.viewfinder"),
    ("screenshot-area", "Take Screenshot of an Area", SYSTEM, "rectangle.dashed"),
    ("screenshot-window", "Screenshot Options", SYSTEM, "camera.aperture"),
    ("volume-up", "Volume Up", MEDIA, "speaker.wave.3"),
    ("volume-down", "Volume Down", MEDIA, "speaker.wave.1"),
    ("volume-mute", "Mute", MEDIA, "speaker.slash"),
    ("media-play", "Play or Pause", MEDIA, "playpause"),
    ("media-next", "Next Track", MEDIA, "forward"),
    ("media-prev", "Previous Track", MEDIA, "backward"),
    ("click 2", "Middle Click", OTHER, "computermouse"),
    ("abort", "Do Nothing", OTHER, "nosign"),
];

/// The actions offered for a new gesture, besides a shortcut and a command, which are typed.
pub fn presets() -> Vec<Entry> {
    PRESETS
        .iter()
        .map(|(action, name, category, symbol)| Entry { action: action.to_string(), name: name.to_string(), category, symbol })
        .collect()
}

/// How a gesture's action is shown, whatever it is, and whether it works on macOS.
pub fn describe(action: &ActionType) -> (Entry, bool) {
    let saved = action.to_string();
    if let Some(preset) = presets().into_iter().find(|entry| {
        ActionType::from_string(&entry.action).is_some_and(|preset| preset == *action)
    }) {
        return (Entry { action: saved, ..preset }, true);
    }
    let entry = |name: String, category, symbol| Entry { action: saved.clone(), name, category, symbol };
    match action {
        ActionType::Keypress(keys) => {
            let shown = crate::keycodes::label(keys).unwrap_or_else(|| keys.clone());
            let works = crate::keycodes::parse_combo(keys).is_ok();
            (entry(format!("Press {shown}"), KEYS, "keyboard"), works)
        }
        ActionType::Execute(command) => (entry(format!("Run {}", command.text), COMMANDS, "terminal"), true),
        ActionType::Keyboard(_) | ActionType::Template(_) => {
            (entry(action.get_description(), KEYS, "text.cursor"), true)
        }
        ActionType::Maximize | ActionType::Restore => (entry("Zoom Window".to_string(), SPACES, "plus.square"), true),
        ActionType::WorkspaceUp => (entry("Mission Control".to_string(), SPACES, "rectangle.3.group"), true),
        ActionType::Raise => (entry("Bring Window to Front".to_string(), SPACES, "square.stack"), true),
        ActionType::Click(button) => {
            let name = match button {
                Some(3) => "Right Click",
                Some(2) => "Middle Click",
                _ => "Click",
            };
            (entry(name.to_string(), OTHER, "computermouse"), true)
        }
        _ => (entry(action.get_description(), NOT_HERE, "exclamationmark.triangle"), false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_preset_is_an_action_gestos_reads() {
        for entry in presets() {
            let action = ActionType::from_string(&entry.action);
            assert!(action.is_some(), "{}", entry.action);
            assert!(CATEGORIES.contains(&entry.category));
        }
    }

    #[test]
    fn describes_actions_the_mac_way() {
        let (next, works) = describe(&ActionType::WorkspaceRight);
        assert_eq!((next.name.as_str(), next.category, works), ("Next Space", SPACES, true));
        let (keys, works) = describe(&ActionType::Keypress("Super+T".to_string()));
        assert_eq!((keys.name.as_str(), keys.action.as_str(), works), ("Press ⌘T", "keypress Super+T", true));
        let (gnome, works) = describe(&ActionType::Gnome("toggle-tiled-left".to_string()));
        assert_eq!((gnome.category, works), (NOT_HERE, false));
    }
}
