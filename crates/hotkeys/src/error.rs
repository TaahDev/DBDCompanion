use crate::combo::{ComboError, KeyCombo};

/// Errors of the hotkey manager.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum HotkeyError {
    /// The combination itself is not usable (parse/validation error).
    #[error("invalid key combination: {0}")]
    InvalidCombo(#[from] ComboError),
    /// Another program (or another manager) already owns this combination
    /// (`ERROR_HOTKEY_ALREADY_REGISTERED`, Win32 code 1409).
    #[error("{combo} is already in use by another program (Win32 error {code})")]
    AlreadyRegistered { combo: KeyCombo, code: u32 },
    /// `RegisterHotKey` failed for another reason.
    #[error("registering {combo} failed (Win32 error {code})")]
    RegistrationFailed { combo: KeyCombo, code: u32 },
    /// The combination is already bound to a different action in this manager.
    #[error("{combo} is already bound to another action")]
    DuplicateBinding { combo: KeyCombo },
    /// The hotkey thread is gone.
    #[error("hotkey thread is not running")]
    ManagerStopped,
    #[error("could not start hotkey thread: {0}")]
    Start(String),
    /// Global hotkeys are only implemented for Windows.
    #[error("global hotkeys are not supported on this platform")]
    Unsupported,
}

impl HotkeyError {
    /// Win32 error code, if the OS rejected the registration.
    pub fn win32_code(&self) -> Option<u32> {
        match self {
            HotkeyError::AlreadyRegistered { code, .. } | HotkeyError::RegistrationFailed { code, .. } => {
                Some(*code)
            }
            _ => None,
        }
    }

    /// "Combination taken / registration failed" (as opposed to an invalid combination).
    pub fn is_conflict(&self) -> bool {
        matches!(
            self,
            HotkeyError::AlreadyRegistered { .. }
                | HotkeyError::RegistrationFailed { .. }
                | HotkeyError::DuplicateBinding { .. }
        )
    }
}
