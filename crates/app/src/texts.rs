//! User-facing texts for technical errors (pure functions, unit-tested).

use hotkeys::{ComboError, HotkeyError};
use server::ServerError;

pub fn combo_error_message(e: &ComboError) -> String {
    match e {
        ComboError::Empty => "No key combination.".into(),
        ComboError::UnknownKey(k) => format!("Unknown key “{k}”."),
        ComboError::WinKeyNotSupported => "The Windows key cannot be used for global hotkeys.".into(),
        ComboError::DuplicateModifier(m) => format!("Modifier “{m}” was given twice."),
        ComboError::NotAModifier(m) => format!("“{m}” is not a modifier (allowed: Ctrl, Alt, Shift)."),
        ComboError::MissingKey => "A key is missing (only modifiers given).".into(),
        ComboError::OutOfRange(v) => format!("Key value out of range: {v}."),
        ComboError::ModifierRequired(k) => {
            format!("“{k}” needs Ctrl or Alt, otherwise normal typing would be blocked.")
        }
    }
}

pub fn hotkey_error_message(e: &HotkeyError) -> String {
    match e {
        HotkeyError::InvalidCombo(c) => combo_error_message(c),
        HotkeyError::AlreadyRegistered { combo, .. } => {
            format!("{combo} is already used by another program.")
        }
        HotkeyError::RegistrationFailed { combo, code } => {
            format!("{combo} could not be registered (Windows error {code}).")
        }
        HotkeyError::DuplicateBinding { combo } => format!("{combo} is already assigned to another action."),
        HotkeyError::ManagerStopped => "The hotkey service is not running.".into(),
        HotkeyError::Start(m) => format!("The hotkey service could not be started: {m}"),
        HotkeyError::Unsupported => "Global hotkeys are not supported on this system.".into(),
    }
}

pub fn server_error_message(e: &ServerError) -> String {
    match e {
        ServerError::PortInUse { port, last } => format!(
            "Port {port} is already in use (ports up to {last} are not free either). Another program – or a second instance – is using it. Choose a different port under “Settings”."
        ),
        ServerError::Bind { port, source } => format!("Port {port} could not be opened: {source}"),
        ServerError::Runtime(source) => format!("The server runtime could not be started: {source}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hotkeys::KeyCombo;

    #[test]
    fn messages_mention_the_combo() {
        let c: KeyCombo = "Shift+F5".parse().unwrap();
        let m = hotkey_error_message(&HotkeyError::AlreadyRegistered { combo: c, code: 1409 });
        assert!(m.contains("Shift+F5") && m.contains("another program"), "{m}");
        let m = hotkey_error_message(&HotkeyError::DuplicateBinding { combo: c });
        assert!(m.contains("another action"), "{m}");
    }

    #[test]
    fn invalid_combos_explain_themselves() {
        let e = "A".parse::<KeyCombo>().unwrap_err();
        assert!(combo_error_message(&e).contains("Ctrl or Alt"), "{}", combo_error_message(&e));
        let e = "Win+F5".parse::<KeyCombo>().unwrap_err();
        assert!(combo_error_message(&e).contains("Windows key"));
    }

    #[test]
    fn every_default_hotkey_is_a_valid_unique_combo() {
        let mut seen = std::collections::HashSet::new();
        for a in dbd_core::Action::ALL {
            let text = dbd_core::default_hotkey(a);
            let combo: KeyCombo = text.parse().unwrap_or_else(|e| panic!("{a}: {text}: {e:?}"));
            assert!(seen.insert(combo), "{text} is the default of two actions");
        }
    }

    #[test]
    fn port_in_use_mentions_port() {
        let m = server_error_message(&ServerError::PortInUse { port: 47823, last: 47833 });
        assert!(m.contains("47823") && m.contains("in use"));
    }
}
