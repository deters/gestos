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
         # The apps whose windows tiling never minimizes when there's no room, by bundle ID.\n\
         never_minimized: {}\n\
         \n\
         # How many fingers draw gestures on the trackpad: 3 or 4, or 0 for none.\n\
         trackpad_fingers: {}\n\
         \n\
         # What four fingers do with the window under the pointer while three draw gestures: off,\n\
         # move it, or resize it, bigger as they go up and smaller as they go down, wider as they\n\
         # go right and narrower as they go left.\n\
         four_fingers: {}\n\
         \n\
         # Whether mouse gestures are off, so the mouse works as without Gestos.\n\
         gestures_stopped: {}\n",
        settings.window_gap, settings.tile_shortcut, settings.tile_automatically,
        serde_json::to_string(&settings.never_minimized).unwrap_or_else(|_| "[]".to_string()),
        settings.trackpad_fingers,
        settings.four_fingers.name(), settings.gestures_stopped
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
    /// The apps whose windows tiling never minimizes for lack of room, by bundle ID, as GNOME's
    /// "Never Minimize" keeps them.
    pub never_minimized: Vec<String>,
    /// How many fingers draw gestures on the trackpad: 3 or 4, or 0 for none.
    pub trackpad_fingers: u8,
    /// What four fingers do with the window under the pointer, while three draw gestures.
    pub four_fingers: FourFingers,
    /// Whether the user turned mouse gestures off, with "Off" in "Mouse Gestures".
    pub gestures_stopped: bool,
}

/// What four fingers do with the window under the pointer, while three draw gestures.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum FourFingers {
    #[default]
    Off,
    /// They move it.
    Move,
    /// They make it bigger on every side as they go up, and smaller as they go down.
    Resize,
}

impl FourFingers {
    fn name(self) -> &'static str {
        match self {
            FourFingers::Off => "off",
            FourFingers::Move => "move",
            FourFingers::Resize => "resize",
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            window_gap: 8,
            tile_shortcut: "Control+Alt+T".to_string(),
            tile_automatically: false,
            never_minimized: Vec::new(),
            trackpad_fingers: 0,
            four_fingers: FourFingers::Off,
            gestures_stopped: false,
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
    let mut value: serde_yaml::Value = serde_yaml::from_str(text).map_err(|e| e.to_string())?;
    // Before four fingers could resize windows, they could only move them, or not.
    if let Some(map) = value.as_mapping_mut() {
        let old = map.remove("move_windows_with_four_fingers");
        if let (Some(serde_yaml::Value::Bool(moving)), false) = (old, map.contains_key("four_fingers")) {
            map.insert("four_fingers".into(), (if moving { "move" } else { "off" }).into());
        }
    }
    serde_yaml::from_value(value).map_err(|e| e.to_string())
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
    let mut modifiers = 0;
    for modifier in &combo.modifiers {
        modifiers |= modifier.carbon_flag().ok_or_else(|| format!("\"{text}\" uses Fn, which a tiling shortcut can't use"))?;
    }
    Ok(Shortcut { key_code: key_code as u32, modifiers })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_whether_four_fingers_moved_windows() {
        assert_eq!(parse("move_windows_with_four_fingers: true\n").unwrap().four_fingers, FourFingers::Move);
        assert_eq!(parse("move_windows_with_four_fingers: false\n").unwrap().four_fingers, FourFingers::Off);
        assert_eq!(parse("four_fingers: resize\n").unwrap().four_fingers, FourFingers::Resize);
    }

    #[test]
    fn reads_the_default_file() {
        assert_eq!(parse(&file_text(&Settings::default())).unwrap(), Settings::default());
        let changed = Settings {
            window_gap: 0,
            tile_shortcut: "Super+Shift+F5".to_string(),
            tile_automatically: true,
            never_minimized: vec!["com.apple.Safari".to_string(), "org.blender.Blender".to_string()],
            trackpad_fingers: 3,
            four_fingers: FourFingers::Resize,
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
