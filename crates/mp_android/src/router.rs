//! Session event routing. Only the cold storage producer may grow its FIFO.
use crate::focus;
use crossbeam_queue::ArrayQueue;
use mp_platform::PlatformEvent;
use std::{
    collections::VecDeque,
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
};
const EVENT_QUEUE_CAPACITY: usize = 256;
const MAX_STORAGE_EVENTS: usize = 1024;
pub(crate) struct Router {
    signals: AtomicU32,
    storage: Mutex<VecDeque<PlatformEvent>>,
    sdk: ArrayQueue<PlatformEvent>,
    sdk_first: AtomicBool,
    dropped: AtomicU32,
}
impl Router {
    pub fn new() -> Self {
        Self {
            signals: AtomicU32::new(0),
            storage: Mutex::new(VecDeque::with_capacity(32)),
            sdk: ArrayQueue::new(EVENT_QUEUE_CAPACITY),
            sdk_first: AtomicBool::new(false),
            dropped: AtomicU32::new(0),
        }
    }
    pub fn dropped_events(&self) -> u32 {
        self.dropped.load(Ordering::Relaxed)
    }
    pub fn reset(&self) {
        while self.sdk.pop().is_some() {}
        self.storage
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        self.signals.store(0, Ordering::Release);
        self.sdk_first.store(false, Ordering::Relaxed);
        self.dropped.store(0, Ordering::Relaxed);
    }
    pub fn push(&self, event: PlatformEvent) -> bool {
        if focus::critical_bit(&event).is_some() {
            focus::latch(&self.signals, &event);
        } else if matches!(
            event,
            PlatformEvent::StorageEvent(_)
                | PlatformEvent::PurchaseResult(_)
                | PlatformEvent::AuthResult(_)
                | PlatformEvent::OpResult(_)
                | PlatformEvent::ScreenshotResult(_)
                | PlatformEvent::ClipboardResult(_)
                | PlatformEvent::ImeEvent(_)
        ) {
            let mut storage = self.storage.lock().unwrap_or_else(|e| e.into_inner());
            if storage.len() >= MAX_STORAGE_EVENTS {
                let n = self.dropped.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
                if n == 1 || n.is_multiple_of(64) {
                    log::warn!("[jni] dropped {n} storage events (queue full)");
                }
                return false;
            }
            storage.push_back(event);
        } else if self.sdk.push(event).is_err() {
            let n = self.dropped.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
            if n == 1 || n.is_multiple_of(64) {
                log::warn!("[jni] dropped {n} SDK events");
            }
            return false;
        }
        true
    }
    pub fn poll(&self) -> Option<PlatformEvent> {
        focus::poll_priority(&self.signals, || {
            let storage = || {
                self.storage
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .pop_front()
            };
            if self.sdk_first.fetch_xor(true, Ordering::Relaxed) {
                self.sdk.pop().or_else(storage)
            } else {
                storage().or_else(|| self.sdk.pop())
            }
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use mp_platform::AudioFocus;
    fn full() -> Router {
        let r = Router::new();
        for _ in 0..256 {
            assert!(r.push(PlatformEvent::Insets([0.; 4])));
        }
        assert!(!r.push(PlatformEvent::Insets([1.; 4])));
        r
    }
    #[test]
    fn focus_overflow_preserves_duck_and_latest_state() {
        let r = full();
        for f in [
            AudioFocus::Loss,
            AudioFocus::Gain,
            AudioFocus::LossTransientCanDuck,
        ] {
            r.push(PlatformEvent::AudioFocus(f));
        }
        r.push(PlatformEvent::BackPress);
        assert_eq!(r.poll(), Some(PlatformEvent::BackPress));
        assert_eq!(
            r.poll(),
            Some(PlatformEvent::AudioFocus(AudioFocus::LossTransientCanDuck))
        );
        assert!(matches!(r.poll(), Some(PlatformEvent::Insets(_))));
    }
    #[test]
    fn storage_completions_survive_sdk_queue_saturation() {
        let r = full();
        for i in 0..=255 {
            assert!(r.push(PlatformEvent::StorageEvent(vec![i])));
        }
        for i in 0..=255 {
            assert_eq!(r.poll(), Some(PlatformEvent::StorageEvent(vec![i])));
            assert!(matches!(r.poll(), Some(PlatformEvent::Insets(_))));
        }
    }
    #[test]
    fn storage_bad_payload_uses_completion_channel() {
        let r = full();
        let e = PlatformEvent::StorageEvent(br#"{"error":"bad_payload"}"#.to_vec());
        assert!(r.push(e.clone()));
        assert_eq!(r.poll(), Some(e));
    }
    #[test]
    fn install_reset_drains_queued_and_latched_events_and_counters() {
        let r = full();
        r.push(PlatformEvent::BackPress);
        r.reset();
        assert_eq!(r.poll(), None);
        assert_eq!(r.dropped.load(Ordering::Relaxed), 0);
    }
    #[test]
    fn router_drop_count_is_observable_and_reset_per_session() {
        let r = full();
        assert_eq!(r.dropped_events(), 1);
        r.reset();
        assert_eq!(r.dropped_events(), 0);
    }
    #[test]
    fn session_reset_clears_all_four_channels() {
        let r = full();
        r.push(PlatformEvent::AudioFocus(AudioFocus::Gain));
        r.push(PlatformEvent::BackPress);
        r.push(PlatformEvent::StorageEvent(vec![]));
        r.reset();
        assert_eq!(r.poll(), None);
    }

    #[test]
    fn billing_and_gpgs_completions_survive_sdk_queue_saturation() {
        let r = full();
        let purchase = PlatformEvent::PurchaseResult(
            br#"{"event":"billing_setup","responseCode":0}"#.to_vec(),
        );
        let auth = PlatformEvent::AuthResult(br#"{"signedIn":true}"#.to_vec());
        let op = PlatformEvent::OpResult(br#"{"op":"snapshot_open","ok":true}"#.to_vec());
        assert!(r.push(purchase.clone()));
        assert!(r.push(auth.clone()));
        assert!(r.push(op.clone()));
        let mut seen = Vec::new();
        while let Some(ev) = r.poll() {
            seen.push(ev);
        }
        assert!(seen.contains(&purchase));
        assert!(seen.contains(&auth));
        assert!(seen.contains(&op));
    }

    #[test]
    fn screenshot_result_survives_sdk_queue_saturation() {
        let r = full();
        let ev = PlatformEvent::ScreenshotResult(br#"{"ok":true,"label":"shot1"}"#.to_vec());
        assert!(r.push(ev.clone()));
        assert_eq!(r.poll(), Some(ev));
    }

    #[test]
    fn clipboard_and_ime_events_survive_sdk_queue_saturation() {
        let r = full();
        let clip = PlatformEvent::ClipboardResult(br#"{"ok":false,"error":"unfocused"}"#.to_vec());
        let ime = PlatformEvent::ImeEvent(br#"{"kind":"submit","text":"ok"}"#.to_vec());
        assert!(r.push(clip.clone()));
        assert!(r.push(ime.clone()));
        assert_eq!(r.poll(), Some(clip));
        assert!(matches!(r.poll(), Some(PlatformEvent::Insets(_))));
        assert_eq!(r.poll(), Some(ime));
    }
}
