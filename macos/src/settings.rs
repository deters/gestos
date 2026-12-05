//! The settings for testing on macOS, in `~/.config/gestos/macos.yaml`, beside the gestures.

use serde::Deserialize;
use std::path::PathBuf;

/// The file, with comments, for the values given. Gestos's settings window writes it too.
fn file_text(settings: &Settings) -> String {
    format!(
        "# Gestos on macOS. These are also in Gestos's Settings window, which writes this file.\n\
         \n\
         # Space between tiled windows, and around them, in points. GNOME's default is 0.\n\
         window_gap: {}\n\
         \n\
         # The shortcut that switches tiling on and off: modifiers and a key, joined by +.\n\
         # Modifiers: Control, Alt (Option), Shift, Super (Command).\n\
         # Keys: A to Z, 0 to 9, F1 to F20, Left, Right, Up, Down, space, Return, Tab.\n\
         tile_shortcut: {}\n\
         \n\
         # Whether every Space is tiled as it's shown, without switching each on.\n\
         tile_automatically: {}\n\
         \n\
         # What happens to windows that don't fit on a tiled Space, even at their smallest sizes:\n\
         # minimize, the ones touched longest ago first, or overlap, staying open over the others.\n\
         windows_without_room: {}\n\
         \n\
         # How many fingers draw gestures on the trackpad: 3 or 4, or 0 for none.\n\
         trackpad_fingers: {}\n\
         \n\
         # Whether four fingers move the window under the pointer, while three draw gestures.\n\
         move_windows_with_four_fingers: {}\n\
         \n\
         # Whether mouse gestures are off, so the mouse works as without Gestos.\n\
         gestures_stopped: {}\n",
        settings.window_gap, settings.tile_shortcut, settings.tile_automatically,
        settings.windows_without_room.name(), settings.trackpad_fingers,
        settings.move_windows_with_four_fingers, settings.gestures_stopped
    )
}

/// Saves the settings, as the settings window changes them.
pub fn save(settings: &Settings) -> std::io::Result<()> {
    let path = path();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(&path, file_text(settings))
}

#[derive(Debug, Clone, PartialEq, Deserialize, serde::Serialize)]
#[serde(default)]
pub struct Settings {
    pub window_gap: u32,
    pub tile_shortcut: String,
    /// Whether every Space is tiled as it's shown, as GNOME's Tile Automatically tiles every
    /// workspace.
    pub tile_automatically: bool,
    /// What happens to windows that don't fit on a tiled Space, as GNOME's Windows Without Room.
    pub windows_without_room: WithoutRoom,
    /// How many fingers draw gestures on the trackpad: 3 or 4, or 0 for none.
    pub trackpad_fingers: u8,
    /// Whether four fingers move the window under the pointer, while three draw gestures.
    pub move_windows_with_four_fingers: bool,
    /// Whether the user turned mouse gestures off, with "Off" in "Mouse Gestures".
    pub gestures_stopped: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            window_gap: 8,
            tile_shortcut: "Control+Alt+T".to_string(),
            tile_automatically: false,
            windows_without_room: WithoutRoom::Minimize,
            trackpad_fingers: 0,
            move_windows_with_four_fingers: false,
            gestures_stopped: false,
        }
    }
}

/// What happens to windows that don't fit on a tiled Space, even at their smallest sizes. Either
/// way, they're tiled again once there's room.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum WithoutRoom {
    /// They're minimized, the ones touched longest ago first.
    #[default]
    Minimize,
    /// They stay open at their own sizes, over the tiled ones.
    Overlap,
}

impl WithoutRoom {
    /// The name in the settings file.
    pub fn name(self) -> &'static str {
        match self {
            WithoutRoom::Minimize => "minimize",
            WithoutRoom::Overlap => "overlap",
        }
    }
}

pub fn path() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_default();
    PathBuf::from(home).join(".config").join("gestos").join("macos.yaml")
}

/// The settings as saved. The file is made the first time, and never written after that, so it's
/// the user's. One that can't be read leaves the defaults, and says why.
pub fn load() -> Settings {
    let path = path();
    if !path.exists() {
        if let Err(e) = save(&Settings::default()) {
            eprintln!("gestos: Couldn't make {}: {e}", path.display());
        }
    }
    match std::fs::read_to_string(&path) {
        Ok(text) => parse(&text).unwrap_or_else(|e| {
            eprintln!("gestos: {} has a mistake, so the defaults are used: {e}", path.display());
            Settings::default()
        }),
        Err(e) => {
            eprintln!("gestos: Couldn't read {}: {e}", path.display());
            Settings::default()
        }
    }
}

fn parse(text: &str) -> Result<Settings, String> {
    if text.trim().is_empty() {
        return Ok(Settings::default());
    }
    serde_yaml::from_str(text).map_err(|e| e.to_string())
}

/// A shortcut as Carbon takes it: the key's virtual key code, and the modifier flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shortcut {
    pub key_code: u32,
    pub modifiers: u32,
}

/// Reads a shortcut written like `Control+Alt+T`, as Gestos names keys on Linux.
pub fn parse_shortcut(text: &str) -> Result<Shortcut, String> {
    let combo = crate::keycodes::parse_combo(text)?;
    let key_code = combo.key.ok_or_else(|| format!("\"{text}\" has no key besides modifiers"))?;
    if combo.modifiers.is_empty() {
        return Err(format!("\"{text}\" needs a modifier, or the key would stop typing"));
    }
    let modifiers = combo.modifiers.iter().fold(0, |flags, m| flags | m.carbon_flag());
    Ok(Shortcut { key_code: key_code as u32, modifiers })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_default_file() {
        assert_eq!(parse(&file_text(&Settings::default())).unwrap(), Settings::default());
        let changed = Settings {
            window_gap: 0,
            tile_shortcut: "Super+Shift+F5".to_string(),
            tile_automatically: true,
            windows_without_room: WithoutRoom::Overlap,
            trackpad_fingers: 3,
            move_windows_with_four_fingers: true,
            gestures_stopped: true,
        };
        assert_eq!(parse(&file_text(&changed)).unwrap(), changed);
    }

    #[test]
    fn keeps_defaults_for_what_is_left_out() {
        assert_eq!(parse("window_gap: 0\n").unwrap(), Settings { window_gap: 0, ..Settings::default() });
        assert_eq!(parse("").unwrap(), Settings::default());
    }

    #[test]
    fn reads_what_windows_without_room_do() {
        assert_eq!(parse("windows_without_room: overlap\n").unwrap().windows_without_room, WithoutRoom::Overlap);
        assert_eq!(parse("window_gap: 0\n").unwrap().windows_without_room, WithoutRoom::Minimize);
        assert!(parse("windows_without_room: hide\n").is_err());
    }

    #[test]
    fn reads_shortcuts_as_gestos_names_keys() {
        assert_eq!(parse_shortcut("Control+Alt+T").unwrap(), Shortcut { key_code: 0x11, modifiers: 0x1000 | 0x800 });
        assert_eq!(parse_shortcut("Super+Shift+F5").unwrap(), Shortcut { key_code: 0x60, modifiers: 0x100 | 0x200 });
        assert_eq!(parse_shortcut("ctrl + option + 1").unwrap(), Shortcut { key_code: 0x12, modifiers: 0x1000 | 0x800 });
    }

    #[test]
    fn refuses_shortcuts_that_would_get_in_the_way() {
        assert!(parse_shortcut("T").is_err());
        assert!(parse_shortcut("Control+Alt").is_err());
        assert!(parse_shortcut("Control+Banana").is_err());
        assert!(parse_shortcut("Control+A+B").is_err());
    }
}
