//! Adapter Store -> `tokio::sync::watch` (feature `tokio-watch`).
//!
//! `server::start` / `BackgroundServer::start` want a `watch::Receiver<S: Serialize>`. This
//! module produces exactly that for the OBS overlays: a receiver of [`AppView`] (streak view
//! plus killer view) that is updated on every store change.
//!
//! ```ignore
//! let (rx, subscription) = dbd_core::watch::overlay_watch(&store);
//! let server = server::BackgroundServer::start(cfg, rx, handler)?;
//! // keep `subscription` alive as long as the server runs – dropping it drops the sender,
//! // which closes all WebSocket connections.
//! ```

use std::sync::{Arc, Mutex, PoisonError};

use tokio::sync::watch;

use crate::store::{Store, Subscription};
use crate::view::AppView;

/// Starts publishing `snapshot.app_view()` into a `watch` channel.
///
/// * The receiver holds the current view right away.
/// * Older snapshots (delivered out of order by concurrent changes) are ignored, and
///   changes that do not alter the view (e.g. changing a hotkey) are not re-sent.
/// * The returned [`Subscription`] owns the sender: keep it alive as long as the receiver
///   is in use.
pub fn overlay_watch(store: &Store) -> (watch::Receiver<AppView>, Subscription) {
    let initial = store.snapshot();
    let (tx, rx) = watch::channel(initial.app_view());
    let last_version = Arc::new(Mutex::new(initial.version));
    let sub = store.subscribe(move |snap, _| {
        // the lock spans the send so two threads cannot reorder their updates
        let mut last = last_version.lock().unwrap_or_else(PoisonError::into_inner);
        if snap.version <= *last {
            return;
        }
        *last = snap.version;
        let view = snap.app_view();
        tx.send_if_modified(|cur| {
            if *cur == view {
                false
            } else {
                *cur = view;
                true
            }
        });
    });
    (rx, sub)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::action::Action;

    #[tokio::test]
    async fn receiver_follows_the_store() {
        let store = Store::default();
        let (mut rx, _sub) = overlay_watch(&store);
        assert_eq!(rx.borrow().streak.total, 0);
        store.apply(Action::Escape);
        rx.changed().await.unwrap();
        assert_eq!((rx.borrow().streak.current, rx.borrow().streak.total, rx.borrow().streak.er), (1, 1, 100));
        store.apply(Action::Death);
        rx.changed().await.unwrap();
        assert_eq!((rx.borrow().streak.current, rx.borrow().streak.er), (0, 50));
    }

    #[tokio::test]
    async fn killer_changes_reach_the_receiver() {
        let store = Store::default();
        let (mut rx, _sub) = overlay_watch(&store);
        rx.borrow_and_update();
        store.apply(Action::Killer4K);
        rx.changed().await.unwrap();
        assert_eq!((rx.borrow().killer.current, rx.borrow().killer.total), (1, 1));
        assert_eq!(rx.borrow().streak.total, 0);
        store.select_killer("the-spirit");
        rx.changed().await.unwrap();
        assert_eq!((rx.borrow().killer.slug.clone(), rx.borrow().killer.total), ("the-spirit".to_string(), 0));
        store.update_settings(|s| s.killer_overlay.title = "SPIRIT".into());
        rx.changed().await.unwrap();
        assert_eq!(rx.borrow().killer.title, "SPIRIT");
    }

    #[tokio::test]
    async fn settings_that_change_the_view_are_forwarded_others_are_not() {
        let store = Store::default();
        let (mut rx, _sub) = overlay_watch(&store);
        rx.borrow_and_update();
        store.update_settings(|s| s.set_hotkey(Action::Escape, Some("F9".into())));
        assert!(!rx.has_changed().unwrap(), "hotkeys are not part of the view");
        store.update_settings(|s| s.overlay.title = "RUN".into());
        assert!(rx.has_changed().unwrap());
        assert_eq!(rx.borrow_and_update().streak.title, "RUN");
    }

    #[tokio::test]
    async fn dropping_the_subscription_closes_the_channel() {
        let store = Store::default();
        let (mut rx, sub) = overlay_watch(&store);
        drop(sub);
        assert!(rx.changed().await.is_err());
    }
}
