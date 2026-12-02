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

// Carbon's modifier flags for hotkeys.
const COMMAND: u32 = 0x100;
const SHIFT: u32 = 0x200;
const OPTION: u32 = 0x800;
const CONTROL: u32 = 0x1000;

/// A shortcut as Carbon takes it: the key's virtual key code, and the modifier flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shortcut {
    pub key_code: u32,
    pub modifiers: u32,
}

/// Reads a shortcut written like `Control+Alt+T`, as Gestos names keys on Linux.
pub fn parse_shortcut(text: &str) -> Result<Shortcut, String> {
    let mut modifiers = 0;
    let mut key_code = None;
    for part in text.split('+').map(str::trim).filter(|part| !part.is_empty()) {
        match part.to_lowercase().as_str() {
            "control" | "ctrl" => modifiers |= CONTROL,
            "alt" | "option" => modifiers |= OPTION,
            "shift" => modifiers |= SHIFT,
            "super" | "command" | "cmd" => modifiers |= COMMAND,
            key => {
                if key_code.is_some() {
                    return Err(format!("\"{text}\" has more than one key besides modifiers"));
                }
                key_code = Some(key_code_of(key).ok_or_else(|| format!("\"{part}\" isn't a key Gestos knows"))?);
            }
        }
    }
    let key_code = key_code.ok_or_else(|| format!("\"{text}\" has no key besides modifiers"))?;
    if modifiers == 0 {
        return Err(format!("\"{text}\" needs a modifier, or the key would stop typing"));
    }
    Ok(Shortcut { key_code, modifiers })
}

/// The virtual key code of a key on a US layout, which is where macOS places shortcuts.
fn key_code_of(key: &str) -> Option<u32> {
    const LETTERS: [(char, u32); 26] = [
        ('a', 0x00), ('b', 0x0B), ('c', 0x08), ('d', 0x02), ('e', 0x0E), ('f', 0x03), ('g', 0x05),
        ('h', 0x04), ('i', 0x22), ('j', 0x26), ('k', 0x28), ('l', 0x25), ('m', 0x2E), ('n', 0x2D),
        ('o', 0x1F), ('p', 0x23), ('q', 0x0C), ('r', 0x0F), ('s', 0x01), ('t', 0x11), ('u', 0x20),
        ('v', 0x09), ('w', 0x0D), ('x', 0x07), ('y', 0x10), ('z', 0x06),
    ];
    const DIGITS: [u32; 10] = [0x1D, 0x12, 0x13, 0x14, 0x15, 0x17, 0x16, 0x1A, 0x1C, 0x19];
    const FUNCTION: [u32; 12] = [0x7A, 0x78, 0x63, 0x76, 0x60, 0x61, 0x62, 0x64, 0x65, 0x6D, 0x67, 0x6F];
    let mut chars = key.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        if let Some(digit) = c.to_digit(10) {
            return Some(DIGITS[digit as usize]);
        }
        return LETTERS.iter().find(|(letter, _)| *letter == c).map(|(_, code)| *code);
    }
    if let Some(n) = key.strip_prefix('f').and_then(|n| n.parse::<usize>().ok()) {
        return (1..=12).contains(&n).then(|| FUNCTION[n - 1]);
    }
    match key {
        "left" => Some(0x7B),
        "right" => Some(0x7C),
        "down" => Some(0x7D),
        "up" => Some(0x7E),
        "space" => Some(0x31),
        "return" | "enter" => Some(0x24),
        "tab" => Some(0x30),
        _ => None,
    }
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
        assert_eq!(parse_shortcut("Control+Alt+T").unwrap(), Shortcut { key_code: 0x11, modifiers: CONTROL | OPTION });
        assert_eq!(parse_shortcut("Super+Shift+F5").unwrap(), Shortcut { key_code: 0x60, modifiers: COMMAND | SHIFT });
        assert_eq!(parse_shortcut("ctrl + option + 1").unwrap(), Shortcut { key_code: 0x12, modifiers: CONTROL | OPTION });
    }

    #[test]
    fn refuses_shortcuts_that_would_get_in_the_way() {
        assert!(parse_shortcut("T").is_err());
        assert!(parse_shortcut("Control+Alt").is_err());
        assert!(parse_shortcut("Control+Banana").is_err());
        assert!(parse_shortcut("Control+A+B").is_err());
    }
}
