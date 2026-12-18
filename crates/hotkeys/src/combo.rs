//! Key combinations: parsing (`"Shift+F5"`), canonical formatting, validation
//! and conversion to Win32 virtual-key codes / `RegisterHotKey` modifier flags.
//!
//! This module is platform-independent (pure data), so configs can be parsed
//! and tested anywhere.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Modifier keys supported by `RegisterHotKey`. The Windows key is deliberately
/// not representable (RegisterHotKey reserves it for the OS).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Modifiers {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
}

impl Modifiers {
    pub const NONE: Self = Self { ctrl: false, alt: false, shift: false };

    pub fn is_empty(self) -> bool {
        !(self.ctrl || self.alt || self.shift)
    }

    /// `MOD_ALT | MOD_CONTROL | MOD_SHIFT` bits for `RegisterHotKey`
    /// (without `MOD_NOREPEAT`, which the manager adds itself).
    pub fn win32_flags(self) -> u32 {
        const MOD_ALT: u32 = 0x1;
        const MOD_CONTROL: u32 = 0x2;
        const MOD_SHIFT: u32 = 0x4;
        (if self.alt { MOD_ALT } else { 0 })
            | (if self.ctrl { MOD_CONTROL } else { 0 })
            | (if self.shift { MOD_SHIFT } else { 0 })
    }
}

/// The non-modifier ("main") key of a combination.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    /// F1..=F24
    F(u8),
    /// `b'A'..=b'Z'`
    Letter(u8),
    /// Top-row digit 0..=9
    Digit(u8),
    /// Numpad digit 0..=9
    Numpad(u8),
    NumpadAdd,
    NumpadSubtract,
    NumpadMultiply,
    NumpadDivide,
    NumpadDecimal,
    Space,
    Enter,
    Tab,
    Escape,
    Backspace,
    Insert,
    Delete,
    Home,
    End,
    PageUp,
    PageDown,
    Up,
    Down,
    Left,
    Right,
    Pause,
    PrintScreen,
    ScrollLock,
    /// `VK_OEM_MINUS`
    Minus,
    /// `VK_OEM_PLUS` (the `=`/`+` key, layout dependent)
    Plus,
    /// `VK_OEM_COMMA`
    Comma,
    /// `VK_OEM_PERIOD`
    Period,
    /// Any other virtual-key code (layout-specific OEM keys like `ä`, media keys, …).
    /// Formatted as `VK_DE`.
    Vk(u8),
}

/// Why a string / key event is not a usable hotkey.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ComboError {
    #[error("empty key combination")]
    Empty,
    #[error("unknown key `{0}`")]
    UnknownKey(String),
    #[error("the Windows key cannot be used for global hotkeys")]
    WinKeyNotSupported,
    #[error("modifier `{0}` given twice")]
    DuplicateModifier(String),
    #[error("`{0}` is not a modifier (only Ctrl, Alt, Shift are allowed before the key)")]
    NotAModifier(String),
    #[error("a key is missing (only modifiers given)")]
    MissingKey,
    #[error("key value out of range: {0}")]
    OutOfRange(String),
    #[error("`{0}` needs Ctrl or Alt, otherwise it would block normal typing")]
    ModifierRequired(String),
}

impl Key {
    /// Win32 virtual-key code.
    pub fn vk(self) -> u8 {
        match self {
            Key::F(n) => 0x70 + (n - 1),
            Key::Letter(c) => c,
            Key::Digit(d) => 0x30 + d,
            Key::Numpad(d) => 0x60 + d,
            Key::NumpadMultiply => 0x6A,
            Key::NumpadAdd => 0x6B,
            Key::NumpadSubtract => 0x6D,
            Key::NumpadDecimal => 0x6E,
            Key::NumpadDivide => 0x6F,
            Key::Space => 0x20,
            Key::Enter => 0x0D,
            Key::Tab => 0x09,
            Key::Escape => 0x1B,
            Key::Backspace => 0x08,
            Key::Insert => 0x2D,
            Key::Delete => 0x2E,
            Key::Home => 0x24,
            Key::End => 0x23,
            Key::PageUp => 0x21,
            Key::PageDown => 0x22,
            Key::Left => 0x25,
            Key::Up => 0x26,
            Key::Right => 0x27,
            Key::Down => 0x28,
            Key::Pause => 0x13,
            Key::PrintScreen => 0x2C,
            Key::ScrollLock => 0x91,
            Key::Minus => 0xBD,
            Key::Plus => 0xBB,
            Key::Comma => 0xBC,
            Key::Period => 0xBE,
            Key::Vk(v) => v,
        }
    }

    /// Maps a virtual-key code back to a [`Key`]. Returns `None` for modifier
    /// keys (Shift/Ctrl/Alt/Win, also left/right variants), mouse buttons and 0.
    pub fn from_vk(vk: u8) -> Option<Key> {
        Some(match vk {
            0x00..=0x07 => return None, // none + mouse buttons + cancel
            0x10..=0x12 | 0xA0..=0xA5 | 0x5B | 0x5C => return None, // modifiers, LWIN/RWIN
            0x70..=0x87 => Key::F(vk - 0x70 + 1),
            b'A'..=b'Z' => Key::Letter(vk),
            b'0'..=b'9' => Key::Digit(vk - 0x30),
            0x60..=0x69 => Key::Numpad(vk - 0x60),
            0x6A => Key::NumpadMultiply,
            0x6B => Key::NumpadAdd,
            0x6D => Key::NumpadSubtract,
            0x6E => Key::NumpadDecimal,
            0x6F => Key::NumpadDivide,
            0x20 => Key::Space,
            0x0D => Key::Enter,
            0x09 => Key::Tab,
            0x1B => Key::Escape,
            0x08 => Key::Backspace,
            0x2D => Key::Insert,
            0x2E => Key::Delete,
            0x24 => Key::Home,
            0x23 => Key::End,
            0x21 => Key::PageUp,
            0x22 => Key::PageDown,
            0x25 => Key::Left,
            0x26 => Key::Up,
            0x27 => Key::Right,
            0x28 => Key::Down,
            0x13 => Key::Pause,
            0x2C => Key::PrintScreen,
            0x91 => Key::ScrollLock,
            0xBD => Key::Minus,
            0xBB => Key::Plus,
            0xBC => Key::Comma,
            0xBE => Key::Period,
            other => Key::Vk(other),
        })
    }

    fn check_range(self) -> Result<(), ComboError> {
        let ok = match self {
            Key::F(n) => (1..=24).contains(&n),
            Key::Letter(c) => c.is_ascii_uppercase(),
            Key::Digit(d) | Key::Numpad(d) => d <= 9,
            Key::Vk(v) => Key::from_vk(v) == Some(Key::Vk(v)),
            _ => true,
        };
        if ok { Ok(()) } else { Err(ComboError::OutOfRange(format!("{self:?}"))) }
    }

    /// Keys that would break normal typing/navigation if registered globally
    /// without Ctrl or Alt (Shift alone is not enough: Shift+A = typing "A").
    pub fn needs_ctrl_or_alt(self) -> bool {
        !matches!(
            self,
            Key::F(_)
                | Key::Numpad(_)
                | Key::NumpadAdd
                | Key::NumpadSubtract
                | Key::NumpadMultiply
                | Key::NumpadDivide
                | Key::NumpadDecimal
                | Key::Insert
                | Key::Home
                | Key::End
                | Key::PageUp
                | Key::PageDown
                | Key::Pause
                | Key::PrintScreen
                | Key::ScrollLock
        )
    }

    /// Parses one key name (case-insensitive, a few aliases incl. German ones).
    pub fn parse(name: &str) -> Result<Key, ComboError> {
        let raw = name.trim();
        if raw.is_empty() {
            return Err(ComboError::MissingKey);
        }
        let lower = raw.to_ascii_lowercase();
        let s = lower.as_str();

        // single characters
        if s.chars().count() == 1 {
            let c = s.chars().next().unwrap_or_default();
            return match c {
                'a'..='z' => Ok(Key::Letter(c.to_ascii_uppercase() as u8)),
                '0'..='9' => Ok(Key::Digit(c as u8 - b'0')),
                '-' => Ok(Key::Minus),
                '+' | '=' => Ok(Key::Plus),
                ',' => Ok(Key::Comma),
                '.' => Ok(Key::Period),
                ' ' => Ok(Key::Space),
                _ => Err(ComboError::UnknownKey(raw.to_string())),
            };
        }
        // F1..F24
        if let Some(n) = s.strip_prefix('f')
            && let Ok(n) = n.parse::<u8>()
        {
            return if (1..=24).contains(&n) {
                Ok(Key::F(n))
            } else {
                Err(ComboError::OutOfRange(raw.to_string()))
            };
        }
        // Numpad digits: num0, numpad0, kp0
        for prefix in ["numpad", "num", "kp"] {
            if let Some(rest) = s.strip_prefix(prefix) {
                let k = match rest {
                    "add" | "plus" | "+" => Some(Key::NumpadAdd),
                    "subtract" | "sub" | "minus" | "-" => Some(Key::NumpadSubtract),
                    "multiply" | "mul" | "*" => Some(Key::NumpadMultiply),
                    "divide" | "div" | "/" => Some(Key::NumpadDivide),
                    "decimal" | "dot" | "." | "," => Some(Key::NumpadDecimal),
                    d if d.len() == 1 && d.as_bytes()[0].is_ascii_digit() => {
                        Some(Key::Numpad(d.as_bytes()[0] - b'0'))
                    }
                    _ => None,
                };
                if let Some(k) = k {
                    return Ok(k);
                }
            }
        }
        // VK_xx (hex)
        if let Some(hex) = s.strip_prefix("vk_").or_else(|| s.strip_prefix("vk")) {
            let hex = hex.trim_start_matches("0x");
            return match u8::from_str_radix(hex, 16) {
                Ok(v) => Key::from_vk(v).ok_or_else(|| ComboError::UnknownKey(raw.to_string())),
                Err(_) => Err(ComboError::UnknownKey(raw.to_string())),
            };
        }
        Ok(match s {
            "space" | "leertaste" => Key::Space,
            "enter" | "return" | "eingabe" => Key::Enter,
            "tab" => Key::Tab,
            "escape" | "esc" => Key::Escape,
            "backspace" | "back" => Key::Backspace,
            "insert" | "ins" | "einfg" => Key::Insert,
            "delete" | "del" | "entf" => Key::Delete,
            "home" | "pos1" => Key::Home,
            "end" | "ende" => Key::End,
            "pageup" | "pgup" | "prior" => Key::PageUp,
            "pagedown" | "pgdn" | "pgdown" | "next" => Key::PageDown,
            "up" | "arrowup" => Key::Up,
            "down" | "arrowdown" => Key::Down,
            "left" | "arrowleft" => Key::Left,
            "right" | "arrowright" => Key::Right,
            "pause" | "break" => Key::Pause,
            "printscreen" | "print" | "prtsc" | "druck" => Key::PrintScreen,
            "scrolllock" | "scroll" => Key::ScrollLock,
            "minus" => Key::Minus,
            "plus" | "equal" | "equals" => Key::Plus,
            "comma" => Key::Comma,
            "period" | "dot" => Key::Period,
            "win" | "windows" | "super" | "meta" | "cmd" | "lwin" | "rwin" => {
                return Err(ComboError::WinKeyNotSupported);
            }
            "ctrl" | "control" | "strg" | "alt" | "shift" | "umschalt" => {
                return Err(ComboError::MissingKey);
            }
            _ => return Err(ComboError::UnknownKey(raw.to_string())),
        })
    }
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Key::F(n) => write!(f, "F{n}"),
            Key::Letter(c) => write!(f, "{}", c as char),
            Key::Digit(d) => write!(f, "{d}"),
            Key::Numpad(d) => write!(f, "Num{d}"),
            Key::Vk(v) => write!(f, "VK_{v:02X}"),
            other => f.write_str(match other {
                Key::NumpadAdd => "NumAdd",
                Key::NumpadSubtract => "NumSubtract",
                Key::NumpadMultiply => "NumMultiply",
                Key::NumpadDivide => "NumDivide",
                Key::NumpadDecimal => "NumDecimal",
                Key::Space => "Space",
                Key::Enter => "Enter",
                Key::Tab => "Tab",
                Key::Escape => "Escape",
                Key::Backspace => "Backspace",
                Key::Insert => "Insert",
                Key::Delete => "Delete",
                Key::Home => "Home",
                Key::End => "End",
                Key::PageUp => "PageUp",
                Key::PageDown => "PageDown",
                Key::Up => "Up",
                Key::Down => "Down",
                Key::Left => "Left",
                Key::Right => "Right",
                Key::Pause => "Pause",
                Key::PrintScreen => "PrintScreen",
                Key::ScrollLock => "ScrollLock",
                Key::Minus => "Minus",
                Key::Plus => "Plus",
                Key::Comma => "Comma",
                Key::Period => "Period",
                _ => unreachable!(),
            }),
        }
    }
}

/// A validated global hotkey: modifiers + one main key.
///
/// Canonical text form: `Ctrl+Alt+Shift+Key` (modifier order fixed), e.g.
/// `"Shift+F5"`, `"Ctrl+Alt+E"`. Parsing is case-insensitive and accepts aliases
/// (`Control`, `Strg`, `Esc`, `Num5`, …). Serialized via serde as that string.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct KeyCombo {
    mods: Modifiers,
    key: Key,
}

impl KeyCombo {
    /// Validates and builds a combo.
    pub fn new(mods: Modifiers, key: Key) -> Result<Self, ComboError> {
        key.check_range()?;
        let combo = Self { mods, key };
        if key.needs_ctrl_or_alt() && !(mods.ctrl || mods.alt) {
            return Err(ComboError::ModifierRequired(combo.to_string()));
        }
        Ok(combo)
    }

    /// Builds a combo from a virtual-key code (e.g. from a low-level key event).
    pub fn from_vk(mods: Modifiers, vk: u8) -> Result<Self, ComboError> {
        let key = Key::from_vk(vk).ok_or(ComboError::MissingKey)?;
        Self::new(mods, key)
    }

    pub fn modifiers(&self) -> Modifiers {
        self.mods
    }

    pub fn key(&self) -> Key {
        self.key
    }

    /// Virtual-key code of the main key (`vk` argument of `RegisterHotKey`).
    pub fn vk(&self) -> u8 {
        self.key.vk()
    }

    /// Modifier flags for `RegisterHotKey` (without `MOD_NOREPEAT`).
    pub fn win32_modifiers(&self) -> u32 {
        self.mods.win32_flags()
    }

    /// Builds a combo from the parts of a GPUI `Keystroke` (`key` is GPUI's
    /// lower-case key name, e.g. `"f5"`, `"a"`, `"pageup"`, `"-"`).
    ///
    /// Kept free of any gpui dependency; see `from_gpui_keystroke` (feature `gpui`).
    ///
    /// Known GPUI quirks handled here (gpui_platform_windows 0.3.0):
    /// * With Shift held, digits and OEM keys arrive as the *shifted character*
    ///   (`Shift+1` -> key `"!"`, shift flag cleared). Such characters are mapped
    ///   back with `VkKeyScanW` (keyboard-layout aware) and Shift is re-added.
    /// * Numpad digits and top-row digits are indistinguishable in GPUI's
    ///   `Keystroke` (no VK code); they are mapped to the top-row variant.
    pub fn from_keystroke_parts(
        ctrl: bool,
        alt: bool,
        shift: bool,
        platform: bool,
        key: &str,
    ) -> Result<Self, ComboError> {
        if platform {
            return Err(ComboError::WinKeyNotSupported);
        }
        let mut mods = Modifiers { ctrl, alt, shift };
        let lower = key.to_ascii_lowercase();
        let named = match lower.as_str() {
            // gpui names that differ from ours / are ambiguous single chars
            "" => return Err(ComboError::MissingKey),
            "shift" | "control" | "alt" | "platform" | "function" | "capslock" => {
                return Err(ComboError::MissingKey);
            }
            "back" | "forward" | "menu" => None, // browser keys / context menu: use VK path below
            s if s.chars().count() == 1 => {
                let c = s.chars().next().unwrap_or_default();
                if c.is_ascii_alphanumeric() {
                    Some(Key::parse(s)?)
                } else {
                    let (vk, needs_shift) =
                        char_to_vk(c).ok_or_else(|| ComboError::UnknownKey(key.to_string()))?;
                    mods.shift |= needs_shift;
                    Some(Key::from_vk(vk).ok_or_else(|| ComboError::UnknownKey(key.to_string()))?)
                }
            }
            s => Some(Key::parse(s)?),
        };
        let key = match named {
            Some(k) => k,
            None => match lower.as_str() {
                "back" => Key::Vk(0xA6),
                "forward" => Key::Vk(0xA7),
                _ => Key::Vk(0x5D), // VK_APPS
            },
        };
        Self::new(mods, key)
    }
}

/// Character -> (virtual key, needs shift) for the current keyboard layout.
#[cfg(windows)]
fn char_to_vk(c: char) -> Option<(u8, bool)> {
    use windows::Win32::UI::Input::KeyboardAndMouse::VkKeyScanW;
    let mut buf = [0u16; 2];
    let units = c.encode_utf16(&mut buf);
    if units.len() != 1 {
        return None;
    }
    // SAFETY: plain Win32 call without pointers.
    let r = unsafe { VkKeyScanW(units[0]) };
    if r == -1 {
        return None;
    }
    let vk = (r & 0xFF) as u8;
    let shift_state = ((r >> 8) & 0xFF) as u8;
    // bit 1 = shift; ignore chars that need Ctrl/Alt (AltGr) - not reproducible as hotkey
    if shift_state & !0x1 != 0 {
        return None;
    }
    Some((vk, shift_state & 0x1 != 0))
}

/// Fallback without Win32: US layout.
#[cfg(not(windows))]
fn char_to_vk(c: char) -> Option<(u8, bool)> {
    let shifted_digits = ")!@#$%^&*(";
    if let Some(i) = shifted_digits.find(c) {
        return Some((0x30 + i as u8, true));
    }
    Some(match c {
        '-' => (0xBD, false),
        '_' => (0xBD, true),
        '=' => (0xBB, false),
        '+' => (0xBB, true),
        ',' => (0xBC, false),
        '<' => (0xBC, true),
        '.' => (0xBE, false),
        '>' => (0xBE, true),
        _ => return None,
    })
}

impl fmt::Display for KeyCombo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.mods.ctrl {
            f.write_str("Ctrl+")?;
        }
        if self.mods.alt {
            f.write_str("Alt+")?;
        }
        if self.mods.shift {
            f.write_str("Shift+")?;
        }
        write!(f, "{}", self.key)
    }
}

impl FromStr for KeyCombo {
    type Err = ComboError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let s = s.trim();
        if s.is_empty() {
            return Err(ComboError::Empty);
        }
        // "Ctrl++" -> key "+" ; "+" alone -> key "+"
        let (mods_part, key_part) = if s == "+" {
            ("", "+")
        } else if let Some(prefix) = s.strip_suffix("++") {
            (prefix, "+")
        } else {
            match s.rfind('+') {
                Some(i) => (&s[..i], &s[i + 1..]),
                None => ("", s),
            }
        };

        let mut mods = Modifiers::NONE;
        if !mods_part.trim().is_empty() {
            for token in mods_part.split('+') {
                let t = token.trim();
                let slot = match t.to_ascii_lowercase().as_str() {
                    "ctrl" | "control" | "strg" | "ctl" => &mut mods.ctrl,
                    "alt" | "menu" => &mut mods.alt,
                    "shift" | "umschalt" => &mut mods.shift,
                    "win" | "windows" | "super" | "meta" | "cmd" | "lwin" | "rwin" => {
                        return Err(ComboError::WinKeyNotSupported);
                    }
                    "" => return Err(ComboError::UnknownKey(s.to_string())),
                    _ => return Err(ComboError::NotAModifier(t.to_string())),
                };
                if *slot {
                    return Err(ComboError::DuplicateModifier(t.to_string()));
                }
                *slot = true;
            }
        }
        let key = Key::parse(key_part)?;
        KeyCombo::new(mods, key)
    }
}

impl Serialize for KeyCombo {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for KeyCombo {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        s.parse().map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> Result<KeyCombo, ComboError> {
        s.parse()
    }

    #[test]
    fn parses_examples() {
        let c = p("Shift+F5").unwrap();
        assert_eq!(c.modifiers(), Modifiers { shift: true, ..Modifiers::NONE });
        assert_eq!(c.key(), Key::F(5));
        assert_eq!(c.vk(), 0x74);
        assert_eq!(c.win32_modifiers(), 0x4);

        let c = p("Ctrl+Alt+E").unwrap();
        assert_eq!(c.key(), Key::Letter(b'E'));
        assert_eq!(c.vk(), b'E');
        assert_eq!(c.win32_modifiers(), 0x1 | 0x2);
    }

    #[test]
    fn case_whitespace_and_aliases() {
        assert_eq!(p("ctrl+alt+e").unwrap(), p("Ctrl+Alt+E").unwrap());
        assert_eq!(p("  STRG + alt + e ").unwrap(), p("Ctrl+Alt+E").unwrap());
        assert_eq!(p("Control+Shift+f9").unwrap().to_string(), "Ctrl+Shift+F9");
        assert_eq!(p("ctrl+esc").unwrap().key(), Key::Escape);
        assert_eq!(p("ctrl+pgup").unwrap().key(), Key::PageUp);
        assert_eq!(p("numpad5").unwrap().key(), Key::Numpad(5));
        assert_eq!(p("numadd").unwrap().key(), Key::NumpadAdd);
        assert_eq!(p("Ctrl+Num*").unwrap().key(), Key::NumpadMultiply);
        assert_eq!(p("Ctrl++").unwrap().key(), Key::Plus);
        assert_eq!(p("Ctrl+=").unwrap().key(), Key::Plus);
        assert_eq!(p("ctrl+vk_de").unwrap().key(), Key::Vk(0xDE));
    }

    #[test]
    fn modifier_order_is_canonical() {
        assert_eq!(p("Shift+Alt+Ctrl+F1").unwrap().to_string(), "Ctrl+Alt+Shift+F1");
    }

    #[test]
    fn round_trip_all_keys() {
        let mut keys: Vec<Key> = (1..=24).map(Key::F).collect();
        keys.extend((b'A'..=b'Z').map(Key::Letter));
        keys.extend((0..=9).map(Key::Digit));
        keys.extend((0..=9).map(Key::Numpad));
        keys.extend([
            Key::NumpadAdd,
            Key::NumpadSubtract,
            Key::NumpadMultiply,
            Key::NumpadDivide,
            Key::NumpadDecimal,
            Key::Space,
            Key::Enter,
            Key::Tab,
            Key::Escape,
            Key::Backspace,
            Key::Insert,
            Key::Delete,
            Key::Home,
            Key::End,
            Key::PageUp,
            Key::PageDown,
            Key::Up,
            Key::Down,
            Key::Left,
            Key::Right,
            Key::Pause,
            Key::PrintScreen,
            Key::ScrollLock,
            Key::Minus,
            Key::Plus,
            Key::Comma,
            Key::Period,
            Key::Vk(0xDE),
            Key::Vk(0xB3),
        ]);
        for key in keys {
            // vk round trip
            assert_eq!(Key::from_vk(key.vk()), Some(key), "vk round trip {key:?}");
            for mods in [
                Modifiers { ctrl: true, ..Modifiers::NONE },
                Modifiers { ctrl: true, alt: true, shift: true },
                Modifiers { alt: true, shift: true, ..Modifiers::NONE },
            ] {
                let c = KeyCombo::new(mods, key).unwrap();
                let text = c.to_string();
                assert_eq!(p(&text).unwrap(), c, "string round trip {text}");
                assert_eq!(p(&text.to_lowercase()).unwrap(), c, "lowercase {text}");
                assert_eq!(p(&text.to_uppercase()).unwrap(), c, "uppercase {text}");
            }
        }
    }

    #[test]
    fn invalid_inputs() {
        assert_eq!(p(""), Err(ComboError::Empty));
        assert_eq!(p("   "), Err(ComboError::Empty));
        assert_eq!(p("Ctrl+Shift"), Err(ComboError::MissingKey));
        assert_eq!(p("Ctrl+"), Err(ComboError::MissingKey));
        assert_eq!(p("Win+F5"), Err(ComboError::WinKeyNotSupported));
        assert_eq!(p("Ctrl+Super+A"), Err(ComboError::WinKeyNotSupported));
        assert_eq!(p("Ctrl+Win"), Err(ComboError::WinKeyNotSupported));
        assert_eq!(p("Ctrl+Ctrl+A"), Err(ComboError::DuplicateModifier("Ctrl".into())));
        assert!(matches!(p("Ctrl+Foo"), Err(ComboError::UnknownKey(_))));
        assert!(matches!(p("A+B"), Err(ComboError::NotAModifier(_))));
        assert!(matches!(p("F25"), Err(ComboError::OutOfRange(_))));
        assert!(matches!(p("F0"), Err(ComboError::OutOfRange(_))));
        assert!(matches!(p("Ctrl+VK_10"), Err(ComboError::UnknownKey(_)))); // VK_SHIFT
        assert!(matches!(p("Ctrl++A"), Err(ComboError::UnknownKey(_))));
        // keys that would block typing without Ctrl/Alt
        assert!(matches!(p("A"), Err(ComboError::ModifierRequired(_))));
        assert!(matches!(p("Shift+A"), Err(ComboError::ModifierRequired(_))));
        assert!(matches!(p("Space"), Err(ComboError::ModifierRequired(_))));
        assert!(matches!(p("Shift+Up"), Err(ComboError::ModifierRequired(_))));
        // ...but bare F-keys / numpad are fine
        assert!(p("F8").is_ok());
        assert!(p("Shift+F5").is_ok());
        assert!(p("Num7").is_ok());
        assert!(KeyCombo::new(Modifiers::NONE, Key::F(30)).is_err());
        assert!(KeyCombo::new(Modifiers { ctrl: true, ..Modifiers::NONE }, Key::Letter(b'a')).is_err());
    }

    #[test]
    fn serde_as_string() {
        #[derive(Serialize, Deserialize, PartialEq, Debug)]
        struct Cfg {
            escape: KeyCombo,
        }
        let cfg = Cfg { escape: p("shift+f5").unwrap() };
        let json = serde_json::to_string(&cfg).unwrap();
        assert_eq!(json, r#"{"escape":"Shift+F5"}"#);
        assert_eq!(serde_json::from_str::<Cfg>(&json).unwrap(), cfg);
        assert!(serde_json::from_str::<Cfg>(r#"{"escape":"Win+F5"}"#).is_err());
    }

    #[test]
    fn from_keystroke_parts_basic() {
        let k = KeyCombo::from_keystroke_parts;
        assert_eq!(k(false, false, true, false, "f5").unwrap(), p("Shift+F5").unwrap());
        assert_eq!(k(true, true, false, false, "e").unwrap(), p("Ctrl+Alt+E").unwrap());
        assert_eq!(k(true, false, false, false, "pageup").unwrap(), p("Ctrl+PageUp").unwrap());
        assert_eq!(k(true, false, false, false, "escape").unwrap(), p("Ctrl+Escape").unwrap());
        assert_eq!(k(false, false, false, true, "a"), Err(ComboError::WinKeyNotSupported));
        assert_eq!(k(false, false, false, false, "a"), Err(ComboError::ModifierRequired("A".into())));
        assert_eq!(k(true, false, false, false, ""), Err(ComboError::MissingKey));
    }

    /// GPUI reports `Shift+1` as key "!" with shift cleared. US and German layouts
    /// both put "!" on Shift+1, so this holds on the usual dev machines.
    #[test]
    fn from_keystroke_parts_shifted_digit() {
        let c = KeyCombo::from_keystroke_parts(true, false, false, false, "!").unwrap();
        assert_eq!(c, p("Ctrl+Shift+1").unwrap());
    }
}
