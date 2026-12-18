//! Thin adapter: GPUI key events -> [`KeyCombo`] (basis for the "press a key…" recorder).

use crate::combo::{ComboError, Key, KeyCombo, Modifiers};

impl KeyCombo {
    /// Converts a GPUI `Keystroke` (e.g. from `KeyDownEvent::keystroke`).
    /// Call it synchronously inside the key-down handler: on Windows the live
    /// keyboard state is consulted to recover numpad keys, which GPUI reports
    /// like top-row keys (`"5"`, `"+"`).
    /// `modifiers.platform` (Windows key) is rejected, `modifiers.function` ignored.
    /// See [`KeyCombo::from_keystroke_parts`] for further caveats.
    pub fn from_gpui_keystroke(ks: &gpui::Keystroke) -> Result<Self, ComboError> {
        let m = &ks.modifiers;
        if !m.platform
            && let Some(vk) = pressed_numpad_vk()
            && let Some(key) = Key::from_vk(vk)
        {
            return KeyCombo::new(Modifiers { ctrl: m.control, alt: m.alt, shift: m.shift }, key);
        }
        Self::from_keystroke_parts(m.control, m.alt, m.shift, m.platform, &ks.key)
    }
}

/// Numpad virtual key (VK_NUMPAD0..9, multiply, add, subtract, decimal, divide)
/// that is down according to the current thread's keyboard state.
#[cfg(windows)]
fn pressed_numpad_vk() -> Option<u8> {
    use windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState;
    (0x60u8..=0x6F)
        .filter(|&vk| vk != 0x6C) // VK_SEPARATOR
        // SAFETY: plain Win32 call; high bit set = key down
        .find(|&vk| unsafe { GetKeyState(vk as i32) } < 0)
}

#[cfg(not(windows))]
fn pressed_numpad_vk() -> Option<u8> {
    None
}
