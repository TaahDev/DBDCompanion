//! Global hotkeys for DBD Overlays.
//!
//! * [`KeyCombo`] – validated combination (`"Shift+F5"`, `"Ctrl+Alt+E"`), serde as string,
//!   conversion to VK code / `RegisterHotKey` flags, construction from GPUI key events.
//! * [`HotkeyManager`] – dedicated thread with its own Win32 message loop
//!   (`RegisterHotKey` without window); presses arrive on an `async_channel`.
//!
//! ```no_run
//! use hotkeys::{HotkeyManager, KeyCombo};
//! #[derive(Clone, PartialEq, Debug)]
//! enum Action { Escape, Death }
//!
//! let mgr = HotkeyManager::<Action>::start().unwrap();
//! mgr.register(Action::Escape, "Shift+F5".parse().unwrap()).unwrap();
//! let events = mgr.events();
//! while let Ok(ev) = events.recv_blocking() {
//!     println!("{:?} via {}", ev.action, ev.combo);
//! }
//! ```

mod combo;
mod error;
mod manager;

#[cfg(feature = "gpui")]
mod gpui_adapter;

#[cfg(windows)]
pub mod inject;

/// Re-export so consumers use the same channel version.
pub use async_channel;
pub use combo::{ComboError, Key, KeyCombo, Modifiers};
pub use error::HotkeyError;
pub use manager::{ActionId, HotkeyEvent, HotkeyManager};
