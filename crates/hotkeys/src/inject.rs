//! Synthesizes a key combination with `SendInput` (for automated tests and demos).
//! The keystrokes go to whatever window currently has the focus if the combo is
//! not registered as a hotkey - use unusual combinations in tests.

use crate::combo::KeyCombo;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY,
    KEYEVENTF_KEYUP, SendInput, VIRTUAL_KEY,
};

const VK_SHIFT: u16 = 0x10;
const VK_CONTROL: u16 = 0x11;
const VK_MENU: u16 = 0x12;

fn is_extended(vk: u16) -> bool {
    // navigation block, arrows, numpad divide, print screen
    matches!(vk, 0x21..=0x28 | 0x2C | 0x2D | 0x2E | 0x6F | 0x5D)
}

fn key(vk: u16, up: bool) -> INPUT {
    let mut flags = KEYBD_EVENT_FLAGS(0);
    if up {
        flags |= KEYEVENTF_KEYUP;
    }
    if is_extended(vk) {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: VIRTUAL_KEY(vk), wScan: 0, dwFlags: flags, time: 0, dwExtraInfo: 0 },
        },
    }
}

/// Presses and releases `combo` (modifiers down, key down/up, modifiers up).
/// Returns the number of injected events (0 = blocked, e.g. by UIPI).
pub fn send_combo(combo: &KeyCombo) -> u32 {
    let m = combo.modifiers();
    let mut mods = Vec::new();
    if m.ctrl {
        mods.push(VK_CONTROL);
    }
    if m.alt {
        mods.push(VK_MENU);
    }
    if m.shift {
        mods.push(VK_SHIFT);
    }
    let mut inputs: Vec<INPUT> = mods.iter().map(|&vk| key(vk, false)).collect();
    inputs.push(key(combo.vk() as u16, false));
    inputs.push(key(combo.vk() as u16, true));
    inputs.extend(mods.iter().rev().map(|&vk| key(vk, true)));
    // SAFETY: valid INPUT array, correct cbSize.
    unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) }
}
