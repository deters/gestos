//! The settings for testing on macOS, in `~/.config/gestos/macos.yaml`, beside the gestures.

use serde::Deserialize;
use std::path::PathBuf;

const DEFAULT_SETTINGS: &str = "\
# Gestos on macOS: settings for testing.
# Save this file, then switch tiling off and on again for them to apply.

# Space between tiled windows, and around them, in points. GNOME's default is 0.
window_gap: 8

# The shortcut that switches tiling on and off: modifiers and a key, joined by +.
# Modifiers: Control, Alt (Option), Shift, Super (Command).
# Keys: A to Z, 0 to 9, F1 to F12, Left, Right, Up, Down, Space, Return, Tab.
tile_shortcut: Control+Alt+T
";

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub window_gap: u32,
    pub tile_shortcut: String,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { window_gap: 8, tile_shortcut: "Control+Alt+T".to_string() }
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
        let made = path.parent().map(std::fs::create_dir_all).transpose().and_then(|_| std::fs::write(&path, DEFAULT_SETTINGS));
        if let Err(e) = made {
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
        assert_eq!(parse(DEFAULT_SETTINGS).unwrap(), Settings::default());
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
