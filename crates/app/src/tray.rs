//! Tray icon (Windows notification area) with a small menu. The icon lives on the GPUI main
//! thread (which pumps Win32 messages); its events are forwarded through an async channel into
//! the model, no polling.

use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayCommand {
    ShowWindow,
    ToggleLock,
    ToggleKillerLock,
    ToggleDuelLock,
    ToggleRandomizerLock,
    Quit,
}

pub struct Tray {
    _icon: TrayIcon,
    lock_item: MenuItem,
    killer_lock_item: MenuItem,
    duel_lock_item: MenuItem,
    randomizer_lock_item: MenuItem,
}

fn lock_text(locked: bool) -> &'static str {
    if locked { "Unlock overlay (movable)" } else { "Lock overlay (click-through)" }
}

fn killer_lock_text(locked: bool) -> &'static str {
    if locked { "Unlock killer overlay (movable)" } else { "Lock killer overlay (click-through)" }
}

fn duel_lock_text(locked: bool) -> &'static str {
    if locked { "Unlock 1v1 timer overlay (movable)" } else { "Lock 1v1 timer overlay (click-through)" }
}

fn randomizer_lock_text(locked: bool) -> &'static str {
    if locked { "Unlock killer randomizer overlay (movable)" } else { "Lock killer randomizer overlay (click-through)" }
}

fn load_icon() -> Result<Icon, String> {
    let bytes = include_bytes!("../assets/app-icon.ico");
    let img = image::load_from_memory_with_format(bytes, image::ImageFormat::Ico).map_err(|e| e.to_string())?;
    let img = image::imageops::resize(&img.to_rgba8(), 32, 32, image::imageops::FilterType::Lanczos3);
    let (w, h) = img.dimensions();
    Icon::from_rgba(img.into_raw(), w, h).map_err(|e| e.to_string())
}

impl Tray {
    /// `locked`: lock state of the streak, killer streak, 1v1 timer and killer randomizer overlay.
    pub fn new(tx: async_channel::Sender<TrayCommand>, locked: [bool; 4]) -> Result<Self, String> {
        let [locked, killer_locked, duel_locked, randomizer_locked] = locked;
        let icon = load_icon()?;
        let show = MenuItem::new("Show window", true, None);
        let lock_item = MenuItem::new(lock_text(locked), true, None);
        let killer_lock_item = MenuItem::new(killer_lock_text(killer_locked), true, None);
        let duel_lock_item = MenuItem::new(duel_lock_text(duel_locked), true, None);
        let randomizer_lock_item = MenuItem::new(randomizer_lock_text(randomizer_locked), true, None);
        let quit = MenuItem::new("Quit", true, None);
        let menu = Menu::new();
        menu.append_items(&[
            &show,
            &lock_item,
            &killer_lock_item,
            &duel_lock_item,
            &randomizer_lock_item,
            &PredefinedMenuItem::separator(),
            &quit,
        ])
            .map_err(|e| e.to_string())?;

        let commands: [(MenuId, TrayCommand); 6] = [
            (show.id().clone(), TrayCommand::ShowWindow),
            (lock_item.id().clone(), TrayCommand::ToggleLock),
            (killer_lock_item.id().clone(), TrayCommand::ToggleKillerLock),
            (duel_lock_item.id().clone(), TrayCommand::ToggleDuelLock),
            (randomizer_lock_item.id().clone(), TrayCommand::ToggleRandomizerLock),
            (quit.id().clone(), TrayCommand::Quit),
        ];
        let tx_menu = tx.clone();
        MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e: MenuEvent| {
            if let Some((_, cmd)) = commands.iter().find(|(id, _)| *id == e.id) {
                let _ = tx_menu.try_send(*cmd);
            }
        })));
        TrayIconEvent::set_event_handler(Some(move |e: TrayIconEvent| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. }
            | TrayIconEvent::DoubleClick { button: MouseButton::Left, .. } = e
            {
                let _ = tx.try_send(TrayCommand::ShowWindow);
            }
        }));

        let icon = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .with_tooltip(dbd_core::app_info::APP_NAME)
            .with_icon(icon)
            .build()
            .map_err(|e| e.to_string())?;
        Ok(Self { _icon: icon, lock_item, killer_lock_item, duel_lock_item, randomizer_lock_item })
    }

    pub fn set_locked(&self, locked: bool) {
        self.lock_item.set_text(lock_text(locked));
    }

    pub fn set_killer_locked(&self, locked: bool) {
        self.killer_lock_item.set_text(killer_lock_text(locked));
    }

    pub fn set_duel_locked(&self, locked: bool) {
        self.duel_lock_item.set_text(duel_lock_text(locked));
    }

    pub fn set_randomizer_locked(&self, locked: bool) {
        self.randomizer_lock_item.set_text(randomizer_lock_text(locked));
    }
}
