//! Keys by the names Gestos gives them on Linux, which are X11's, as macOS's virtual key codes
//! on a US layout, which is where macOS places shortcuts.

/// A key's code, from its name in any case, like `T`, `Return` or `bracketleft`.
pub fn key_code(name: &str) -> Option<u16> {
    const LETTERS: [u16; 26] = [
        0x00, 0x0B, 0x08, 0x02, 0x0E, 0x03, 0x05, 0x04, 0x22, 0x26, 0x28, 0x25, 0x2E, 0x2D, 0x1F, 0x23,
        0x0C, 0x0F, 0x01, 0x11, 0x20, 0x09, 0x0D, 0x07, 0x10, 0x06,
    ];
    const DIGITS: [u16; 10] = [0x1D, 0x12, 0x13, 0x14, 0x15, 0x17, 0x16, 0x1A, 0x1C, 0x19];
    const FUNCTION: [u16; 20] = [
        0x7A, 0x78, 0x63, 0x76, 0x60, 0x61, 0x62, 0x64, 0x65, 0x6D, 0x67, 0x6F, 0x69, 0x6B, 0x71, 0x6A,
        0x40, 0x4F, 0x50, 0x5A,
    ];
    let name = name.trim().to_lowercase();
    let mut chars = name.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        if c.is_ascii_lowercase() {
            return Some(LETTERS[(c as u8 - b'a') as usize]);
        }
        if let Some(digit) = c.to_digit(10) {
            return Some(DIGITS[digit as usize]);
        }
    }
    if let Some(n) = name.strip_prefix('f').and_then(|n| n.parse::<usize>().ok()) {
        return (1..=FUNCTION.len()).contains(&n).then(|| FUNCTION[n - 1]);
    }
    let code = match name.as_str() {
        "return" | "enter" => 0x24,
        "tab" => 0x30,
        "space" => 0x31,
        "backspace" => 0x33,
        "escape" | "esc" => 0x35,
        "delete" => 0x75,
        "home" => 0x73,
        "end" => 0x77,
        "page_up" | "prior" => 0x74,
        "page_down" | "next" => 0x79,
        "left" => 0x7B,
        "right" => 0x7C,
        "down" => 0x7D,
        "up" => 0x7E,
        "minus" | "underscore" => 0x1B,
        "equal" | "plus" => 0x18,
        "bracketleft" | "braceleft" => 0x21,
        "bracketright" | "braceright" => 0x1E,
        "semicolon" | "colon" => 0x29,
        "apostrophe" | "quotedbl" => 0x27,
        "grave" | "asciitilde" => 0x32,
        "backslash" | "bar" => 0x2A,
        "comma" | "less" => 0x2B,
        "period" | "greater" => 0x2F,
        "slash" | "question" => 0x2C,
        _ => return None,
    };
    Some(code)
}

/// A key's name, as Gestos writes it, from its code: the opposite of `key_code`.
pub fn key_name(code: u16) -> Option<String> {
    let letters = (b'a'..=b'z').map(|c| (c as char).to_string());
    let digits = (0..10).map(|d| d.to_string());
    let function = (1..=20).map(|n| format!("F{n}"));
    let named = [
        "Return", "Tab", "space", "BackSpace", "Escape", "Delete", "Home", "End", "Page_Up", "Page_Down",
        "Left", "Right", "Down", "Up", "minus", "equal", "bracketleft", "bracketright", "semicolon",
        "apostrophe", "grave", "backslash", "comma", "period", "slash",
    ]
    .map(str::to_string);
    letters
        .map(|name| name.to_uppercase())
        .chain(digits)
        .chain(function)
        .chain(named)
        .find(|name| key_code(name) == Some(code))
}

/// How macOS menus show a shortcut written like `Control+Alt+T`: `⌃⌥T`.
pub fn label(text: &str) -> Option<String> {
    let combo = parse_combo(text).ok()?;
    let mut label = String::new();
    // Fn first, as macOS's menus show it.
    for (modifier, symbol) in [(Modifier::Function, "fn "), (Modifier::Control, "⌃"), (Modifier::Option, "⌥"), (Modifier::Shift, "⇧"), (Modifier::Command, "⌘")] {
        if combo.modifiers.contains(&modifier) {
            label.push_str(symbol);
        }
    }
    if let Some(name) = combo.key.and_then(key_name) {
        let shown = match name.as_str() {
            "Return" => "↩".to_string(),
            "Tab" => "⇥".to_string(),
            "space" => "Space".to_string(),
            "BackSpace" => "⌫".to_string(),
            "Delete" => "⌦".to_string(),
            "Escape" => "⎋".to_string(),
            "Left" => "←".to_string(),
            "Right" => "→".to_string(),
            "Up" => "↑".to_string(),
            "Down" => "↓".to_string(),
            "Page_Up" => "⇞".to_string(),
            "Page_Down" => "⇟".to_string(),
            "Home" => "↖".to_string(),
            "End" => "↘".to_string(),
            "minus" => "-".to_string(),
            "equal" => "=".to_string(),
            "bracketleft" => "[".to_string(),
            "bracketright" => "]".to_string(),
            "semicolon" => ";".to_string(),
            "apostrophe" => "'".to_string(),
            "grave" => "`".to_string(),
            "backslash" => "\\".to_string(),
            "comma" => ",".to_string(),
            "period" => ".".to_string(),
            "slash" => "/".to_string(),
            other => other.to_string(),
        };
        label.push_str(&shown);
    }
    Some(label)
}

/// A shortcut typed on the keyboard, as Gestos writes it, like `Control+Alt+T`, from the key's
/// code and the modifier flags of its event.
pub fn shortcut_text(code: u16, flags: u64) -> Option<String> {
    // Fn counts only with keys that don't send its flag by themselves, as arrows and F1 do.
    let function = flags & Modifier::Function.event_flag() != 0 && key_flags(code) & Modifier::Function.event_flag() == 0;
    let mut parts: Vec<String> = [(Modifier::Control, "Control"), (Modifier::Option, "Alt"), (Modifier::Shift, "Shift"), (Modifier::Command, "Super")]
        .iter()
        .filter(|(modifier, _)| flags & modifier.event_flag() != 0)
        .map(|(_, name)| name.to_string())
        .collect();
    if function {
        parts.insert(0, "Fn".to_string());
    }
    parts.push(key_name(code)?);
    Some(parts.join("+"))
}

/// A modifier, by its Linux name. Super is Command, and Alt is Option.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Modifier {
    Control,
    Option,
    Shift,
    Command,
    /// The Fn key, which macOS's keyboards also mark with a globe, as in macOS 15's shortcuts that
    /// tile windows, like Fn+Control+F.
    Function,
}

pub fn modifier(name: &str) -> Option<Modifier> {
    match name.trim().to_lowercase().as_str() {
        "control" | "ctrl" | "control_l" | "control_r" | "primary" => Some(Modifier::Control),
        "alt" | "option" | "alt_l" | "alt_r" | "meta" => Some(Modifier::Option),
        "shift" | "shift_l" | "shift_r" => Some(Modifier::Shift),
        "super" | "command" | "cmd" | "super_l" | "super_r" | "win" | "logo" => Some(Modifier::Command),
        "fn" | "function" | "globe" => Some(Modifier::Function),
        _ => None,
    }
}

impl Modifier {
    /// The modifier key's own code.
    pub fn key_code(self) -> u16 {
        match self {
            Modifier::Command => 0x37,
            Modifier::Shift => 0x38,
            Modifier::Option => 0x3A,
            Modifier::Control => 0x3B,
            Modifier::Function => 0x3F,
        }
    }

    /// Its flag on a keyboard event.
    pub fn event_flag(self) -> u64 {
        match self {
            Modifier::Shift => 1 << 17,
            Modifier::Control => 1 << 18,
            Modifier::Option => 1 << 19,
            Modifier::Command => 1 << 20,
            Modifier::Function => 1 << 23,
        }
    }

    /// Its flag for Carbon's hotkeys.
    /// Its flag for a hotkey macOS watches for, which Fn has none of.
    pub fn carbon_flag(self) -> Option<u32> {
        match self {
            Modifier::Command => Some(0x100),
            Modifier::Shift => Some(0x200),
            Modifier::Option => Some(0x800),
            Modifier::Control => Some(0x1000),
            Modifier::Function => None,
        }
    }
}

/// Keys pressed together, like `Control+Shift+T`: the modifiers, and the key, if there's one
/// besides them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Combo {
    pub modifiers: Vec<Modifier>,
    pub key: Option<u16>,
}

pub fn parse_combo(text: &str) -> Result<Combo, String> {
    let mut combo = Combo { modifiers: Vec::new(), key: None };
    for part in text.split('+').map(str::trim).filter(|part| !part.is_empty()) {
        if let Some(modifier) = modifier(part) {
            if !combo.modifiers.contains(&modifier) {
                combo.modifiers.push(modifier);
            }
        } else if combo.key.is_some() {
            return Err(format!("\"{text}\" has more than one key besides modifiers"));
        } else {
            combo.key = Some(key_code(part).ok_or_else(|| format!("\"{part}\" isn't a key Gestos knows on macOS"))?);
        }
    }
    if combo.modifiers.is_empty() && combo.key.is_none() {
        return Err("no keys are given".to_string());
    }
    Ok(combo)
}

/// The flags a Mac keyboard sends with a key besides the modifiers held: the arrow keys come as
/// the keypad's and the function key's, and the function keys, Home, End, Page Up, Page Down and
/// forward delete as the function key's. macOS's own shortcuts, as Mission Control's Control+arrow,
/// only answer keys sent so.
pub fn key_flags(key: u16) -> u64 {
    const NUMERIC_PAD: u64 = 0x20_0000;
    const SECONDARY_FN: u64 = 0x80_0000;
    match key {
        0x7B..=0x7E => NUMERIC_PAD | SECONDARY_FN,
        0x7A | 0x78 | 0x63 | 0x76 | 0x60 | 0x61 | 0x62 | 0x64 | 0x65 | 0x6D | 0x67 | 0x6F => SECONDARY_FN,
        0x73 | 0x77 | 0x74 | 0x79 | 0x75 | 0x72 => SECONDARY_FN,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_keys_by_their_linux_names() {
        assert_eq!(key_code("T"), Some(0x11));
        assert_eq!(key_code("1"), Some(0x12));
        assert_eq!(key_code("Return"), Some(0x24));
        assert_eq!(key_code("F12"), Some(0x6F));
        assert_eq!(key_flags(key_code("Left").unwrap()), 0xA0_0000);
        assert_eq!(key_flags(key_code("F11").unwrap()), 0x80_0000);
        assert_eq!(key_flags(key_code("Page_Up").unwrap()), 0x80_0000);
        assert_eq!(key_flags(key_code("A").unwrap()), 0);
        assert_eq!(key_code("bracketleft"), Some(0x21));
        assert_eq!(key_code("Banana"), None);
        assert_eq!(key_code("F21"), None);
    }

    #[test]
    fn names_keys_back_from_their_codes() {
        assert_eq!(key_name(0x11).as_deref(), Some("T"));
        assert_eq!(key_name(0x12).as_deref(), Some("1"));
        assert_eq!(key_name(0x7B).as_deref(), Some("Left"));
        assert_eq!(key_name(0x60).as_deref(), Some("F5"));
        assert_eq!(key_name(0x37), None);
    }

    #[test]
    fn writes_and_shows_shortcuts_as_typed() {
        let typed = shortcut_text(0x11, (1 << 18) | (1 << 19)).unwrap();
        assert_eq!(typed, "Control+Alt+T");
        assert_eq!(label(&typed).as_deref(), Some("⌃⌥T"));
        assert_eq!(label("Super+Shift+Left").as_deref(), Some("⇧⌘←"));
        assert_eq!(label("Control+Alt+space").as_deref(), Some("⌃⌥Space"));
        assert_eq!(label("Fn+Control+F").as_deref(), Some("fn ⌃F"));
    }

    #[test]
    fn reads_combos_with_super_as_command() {
        assert_eq!(
            parse_combo("Control+Shift+T").unwrap(),
            Combo { modifiers: vec![Modifier::Control, Modifier::Shift], key: Some(0x11) }
        );
        assert_eq!(parse_combo("Super").unwrap(), Combo { modifiers: vec![Modifier::Command], key: None });
        assert_eq!(parse_combo("Alt+Left").unwrap(), Combo { modifiers: vec![Modifier::Option], key: Some(0x7B) });
        assert!(parse_combo("Control+A+B").is_err());
        assert!(parse_combo("").is_err());
    }
}
