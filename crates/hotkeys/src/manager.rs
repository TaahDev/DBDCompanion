//! `HotkeyManager`: owns a dedicated thread with its own Win32 message loop and
//! registers hotkeys with `RegisterHotKey(NULL, …)` (thread hotkeys, no window).
//!
//! * Commands (register/unregister/suspend/…) go through an `std::sync::mpsc`
//!   channel; the thread is woken with `PostThreadMessageW(WM_APP)` and answers
//!   synchronously, so errors (incl. the Win32 code) come back from `register()`.
//! * Hotkey presses arrive as `WM_HOTKEY` and are forwarded into an
//!   `async_channel` → consumers can `recv().await` (GPUI `cx.spawn`, tokio, …)
//!   or `recv_blocking()`; no polling.

use std::sync::mpsc;
use std::thread::JoinHandle;

use crate::combo::KeyCombo;
use crate::error::HotkeyError;

/// A hotkey press for the action `A` that was bound to `combo`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HotkeyEvent<A> {
    pub action: A,
    pub combo: KeyCombo,
}

/// Action identifiers: any small, cloneable, comparable type (e.g. an enum from `core`).
pub trait ActionId: Clone + PartialEq + Send + 'static {}
impl<T: Clone + PartialEq + Send + 'static> ActionId for T {}

type Reply<T> = mpsc::Sender<T>;

enum Command<A> {
    Register(A, KeyCombo, Reply<Result<(), HotkeyError>>),
    Unregister(A, Reply<bool>),
    UnregisterAll(Reply<()>),
    Suspend(Reply<()>),
    Resume(Reply<Vec<(A, HotkeyError)>>),
    Bindings(Reply<Vec<(A, KeyCombo)>>),
    Shutdown,
}

/// Handle to the hotkey thread. Dropping it unregisters everything and joins the thread.
pub struct HotkeyManager<A: ActionId> {
    cmd_tx: mpsc::Sender<Command<A>>,
    thread_id: u32,
    thread: Option<JoinHandle<()>>,
    events: async_channel::Receiver<HotkeyEvent<A>>,
}

impl<A: ActionId> HotkeyManager<A> {
    /// Starts the hotkey thread (creates its message queue before returning).
    pub fn start() -> Result<Self, HotkeyError> {
        let (cmd_tx, cmd_rx) = mpsc::channel::<Command<A>>();
        let (ev_tx, ev_rx) = async_channel::unbounded();
        let (ready_tx, ready_rx) = mpsc::channel::<u32>();
        let thread = std::thread::Builder::new()
            .name("hotkeys".into())
            .spawn(move || imp::run(cmd_rx, ev_tx, ready_tx))
            .map_err(|e| HotkeyError::Start(e.to_string()))?;
        let thread_id = ready_rx
            .recv()
            .map_err(|_| HotkeyError::Start("hotkey thread exited during start".into()))?;
        Ok(Self { cmd_tx, thread_id, thread: Some(thread), events: ev_rx })
    }

    /// Receiver for hotkey presses. Can be cloned/called multiple times
    /// (multi-consumer: each event goes to exactly one receiver).
    pub fn events(&self) -> async_channel::Receiver<HotkeyEvent<A>> {
        self.events.clone()
    }

    /// Binds `combo` to `action`. An existing binding of the same action is
    /// replaced (only after the new combo was registered successfully).
    /// While suspended, availability is probed (register + unregister) and the
    /// binding becomes active on `resume()`.
    pub fn register(&self, action: A, combo: KeyCombo) -> Result<(), HotkeyError> {
        self.request(|r| Command::Register(action, combo, r))?
    }

    /// Removes the binding of `action`. Returns whether there was one.
    pub fn unregister(&self, action: A) -> Result<bool, HotkeyError> {
        self.request(|r| Command::Unregister(action, r))
    }

    /// Removes all bindings.
    pub fn unregister_all(&self) -> Result<(), HotkeyError> {
        self.request(Command::UnregisterAll)
    }

    /// Temporarily releases all hotkeys at OS level (e.g. while the GUI records a
    /// new combination), keeping the bindings. Presses are not reported meanwhile.
    pub fn suspend(&self) -> Result<(), HotkeyError> {
        self.request(Command::Suspend)
    }

    /// Re-registers all bindings after `suspend()`. Returns bindings that could
    /// not be registered again (e.g. another app grabbed the combo meanwhile);
    /// those stay in the list and are retried on the next `resume()`.
    pub fn resume(&self) -> Result<Vec<(A, HotkeyError)>, HotkeyError> {
        self.request(Command::Resume)
    }

    /// Current bindings (action, combo).
    pub fn bindings(&self) -> Result<Vec<(A, KeyCombo)>, HotkeyError> {
        self.request(Command::Bindings)
    }

    fn request<T>(&self, make: impl FnOnce(Reply<T>) -> Command<A>) -> Result<T, HotkeyError> {
        let (tx, rx) = mpsc::channel();
        self.cmd_tx.send(make(tx)).map_err(|_| HotkeyError::ManagerStopped)?;
        imp::wake(self.thread_id);
        rx.recv().map_err(|_| HotkeyError::ManagerStopped)
    }
}

impl<A: ActionId> Drop for HotkeyManager<A> {
    fn drop(&mut self) {
        let _ = self.cmd_tx.send(Command::Shutdown);
        imp::wake(self.thread_id);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

struct Binding<A> {
    action: A,
    combo: KeyCombo,
    /// id passed to RegisterHotKey (0x0001..=0xBFFF)
    hid: i32,
    /// currently registered at OS level
    active: bool,
}

#[cfg(windows)]
mod imp {
    use super::*;
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        HOT_KEY_MODIFIERS, MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetMessageW, MSG, PM_NOREMOVE, PeekMessageW, PostThreadMessageW, WM_APP, WM_HOTKEY,
    };

    const WM_WAKE: u32 = WM_APP + 0x41;
    const ERROR_HOTKEY_ALREADY_REGISTERED: u32 = 1409;

    pub(super) fn wake(thread_id: u32) {
        // SAFETY: posting a message without pointers to a thread with a queue.
        let _ = unsafe { PostThreadMessageW(thread_id, WM_WAKE, WPARAM(0), LPARAM(0)) };
    }

    fn os_register(hid: i32, combo: &KeyCombo) -> Result<(), HotkeyError> {
        let mods = HOT_KEY_MODIFIERS(combo.win32_modifiers()) | MOD_NOREPEAT;
        // SAFETY: thread hotkey (hwnd = None) on the current thread.
        unsafe { RegisterHotKey(None, hid, mods, combo.vk() as u32) }.map_err(|e| {
            let code = (e.code().0 as u32) & 0xFFFF;
            if code == ERROR_HOTKEY_ALREADY_REGISTERED {
                HotkeyError::AlreadyRegistered { combo: *combo, code }
            } else {
                HotkeyError::RegistrationFailed { combo: *combo, code }
            }
        })
    }

    fn os_unregister(hid: i32) {
        // SAFETY: see os_register
        let _ = unsafe { UnregisterHotKey(None, hid) };
    }

    struct State<A> {
        bindings: Vec<Binding<A>>,
        suspended: bool,
        next_hid: i32,
    }

    impl<A: ActionId> State<A> {
        fn alloc_hid(&mut self) -> i32 {
            // ids 1..=0xBFFF are valid for applications; skip ids still in use
            loop {
                let id = self.next_hid;
                self.next_hid = if id >= 0xBFFF { 1 } else { id + 1 };
                if !self.bindings.iter().any(|b| b.hid == id) {
                    return id;
                }
            }
        }

        fn register(&mut self, action: A, combo: KeyCombo) -> Result<(), HotkeyError> {
            if let Some(other) = self.bindings.iter().find(|b| b.combo == combo) {
                return if other.action == action {
                    Ok(()) // idempotent
                } else {
                    Err(HotkeyError::DuplicateBinding { combo })
                };
            }
            let hid = self.alloc_hid();
            os_register(hid, &combo)?;
            if self.suspended {
                // probe only; becomes active on resume
                os_unregister(hid);
            }
            if let Some(pos) = self.bindings.iter().position(|b| b.action == action) {
                let old = self.bindings.remove(pos);
                if old.active {
                    os_unregister(old.hid);
                }
            }
            self.bindings.push(Binding { action, combo, hid, active: !self.suspended });
            Ok(())
        }

        fn unregister(&mut self, action: &A) -> bool {
            match self.bindings.iter().position(|b| &b.action == action) {
                Some(pos) => {
                    let b = self.bindings.remove(pos);
                    if b.active {
                        os_unregister(b.hid);
                    }
                    true
                }
                None => false,
            }
        }

        fn unregister_all(&mut self) {
            for b in self.bindings.drain(..) {
                if b.active {
                    os_unregister(b.hid);
                }
            }
        }

        fn suspend(&mut self) {
            self.suspended = true;
            for b in &mut self.bindings {
                if b.active {
                    os_unregister(b.hid);
                    b.active = false;
                }
            }
        }

        fn resume(&mut self) -> Vec<(A, HotkeyError)> {
            self.suspended = false;
            let mut failed = Vec::new();
            for b in &mut self.bindings {
                if !b.active {
                    match os_register(b.hid, &b.combo) {
                        Ok(()) => b.active = true,
                        Err(e) => failed.push((b.action.clone(), e)),
                    }
                }
            }
            failed
        }
    }

    pub(super) fn run<A: ActionId>(
        cmd_rx: mpsc::Receiver<Command<A>>,
        ev_tx: async_channel::Sender<HotkeyEvent<A>>,
        ready_tx: mpsc::Sender<u32>,
    ) {
        let mut msg = MSG::default();
        // SAFETY: creates the thread's message queue so PostThreadMessageW works.
        unsafe {
            let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
        }
        // SAFETY: trivial
        let _ = ready_tx.send(unsafe { GetCurrentThreadId() });

        let mut st = State::<A> { bindings: Vec::new(), suspended: false, next_hid: 1 };
        loop {
            // SAFETY: standard message loop on this thread; hwnd None = all messages.
            let r = unsafe { GetMessageW(&mut msg, None, 0, 0) };
            if r.0 == 0 || r.0 == -1 {
                break;
            }
            match msg.message {
                WM_HOTKEY => {
                    let hid = msg.wParam.0 as i32;
                    if !st.suspended
                        && let Some(b) = st.bindings.iter().find(|b| b.hid == hid && b.active)
                    {
                        let _ = ev_tx.try_send(HotkeyEvent { action: b.action.clone(), combo: b.combo });
                    }
                }
                WM_WAKE => {
                    while let Ok(cmd) = cmd_rx.try_recv() {
                        match cmd {
                            Command::Register(a, c, r) => {
                                let _ = r.send(st.register(a, c));
                            }
                            Command::Unregister(a, r) => {
                                let _ = r.send(st.unregister(&a));
                            }
                            Command::UnregisterAll(r) => {
                                st.unregister_all();
                                let _ = r.send(());
                            }
                            Command::Suspend(r) => {
                                st.suspend();
                                let _ = r.send(());
                            }
                            Command::Resume(r) => {
                                let _ = r.send(st.resume());
                            }
                            Command::Bindings(r) => {
                                let _ = r.send(
                                    st.bindings.iter().map(|b| (b.action.clone(), b.combo)).collect(),
                                );
                            }
                            Command::Shutdown => {
                                st.unregister_all();
                                ev_tx.close();
                                return;
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        st.unregister_all();
        ev_tx.close();
    }
}

#[cfg(not(windows))]
mod imp {
    use super::*;

    pub(super) fn wake(_thread_id: u32) {}

    pub(super) fn run<A: ActionId>(
        cmd_rx: mpsc::Receiver<Command<A>>,
        _ev_tx: async_channel::Sender<HotkeyEvent<A>>,
        ready_tx: mpsc::Sender<u32>,
    ) {
        let _ = ready_tx.send(0);
        let _keep: Option<Binding<A>> = None;
        while let Ok(cmd) = cmd_rx.recv() {
            match cmd {
                Command::Register(_, _, r) => {
                    let _ = r.send(Err(HotkeyError::Unsupported));
                }
                Command::Unregister(_, r) => {
                    let _ = r.send(false);
                }
                Command::UnregisterAll(r) | Command::Suspend(r) => {
                    let _ = r.send(());
                }
                Command::Resume(r) => {
                    let _ = r.send(Vec::new());
                }
                Command::Bindings(r) => {
                    let _ = r.send(Vec::new());
                }
                Command::Shutdown => return,
            }
        }
    }
}
