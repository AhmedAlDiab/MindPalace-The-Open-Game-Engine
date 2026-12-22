//! Preview scheduling and host replies independent of surface availability.
use mp_runtime::GameApp;
use mp_runtime::host_requests::{ImeEvent, ImeEventKind, MAX_IME_REQUESTS};
use std::time::{Duration, Instant};

pub(super) struct PreviewCadence {
    next: Instant,
}

impl PreviewCadence {
    pub(super) fn new(now: Instant) -> Self {
        Self {
            next: now + Duration::from_secs_f64(mp_core::FIXED_TIMESTEP_SECS),
        }
    }

    pub(super) fn deadline(&self) -> Instant {
        self.next
    }

    /// A proxy/input redraw is independent of the periodic wake. Keep the
    /// deadline on early wakes, and discard missed frames after a long stall.
    pub(super) fn take_due(&mut self, now: Instant) -> bool {
        if now < self.next {
            return false;
        }
        let interval = Duration::from_secs_f64(mp_core::FIXED_TIMESTEP_SECS);
        self.next += interval;
        if self.next <= now {
            self.next = now + interval;
        }
        true
    }
}

/// Both Show and Hide receive exactly one cancellation, in request order.
/// Leave commands queued while the game has no room to receive their replies.
pub(super) fn pump_ime(app: &mut GameApp) {
    for _ in 0..app.ime_event_slots_remaining().min(MAX_IME_REQUESTS) {
        if app.take_ime_request().is_none() {
            break;
        }
        app.push_ime_event(ImeEvent {
            kind: ImeEventKind::Cancel,
            text: "ime_unavailable".into(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mp_runtime::host_requests::{ImeRequest, MAX_IME_EVENTS};

    fn app() -> GameApp {
        let scene = mp_schema::validate_scene(
            "ime.json",
            r#"{"name":"ime","canvas":{"width":100,"height":100}}"#,
        )
        .unwrap();
        GameApp::from_scene(scene, 1).unwrap()
    }

    #[test]
    fn ime_burst_cancels_once_without_ticks_or_rendering() {
        let mut app = app();
        pump_ime(&mut app);
        assert_eq!(app.ime_events().count(), 0);
        for i in 0..MAX_IME_REQUESTS {
            assert!(if i % 2 == 0 {
                app.request_ime_show("initial", "hint", 12)
            } else {
                app.request_ime_hide()
            });
        }
        assert!(!app.request_ime_hide());
        pump_ime(&mut app);
        pump_ime(&mut app);
        let replies: Vec<_> = app.ime_events().collect();
        assert_eq!(replies.len(), MAX_IME_REQUESTS);
        for reply in replies {
            assert_eq!(reply.kind, ImeEventKind::Cancel);
            assert_eq!(reply.text, "ime_unavailable");
        }
        assert!(app.take_ime_request().is_none());
        assert_eq!(app.tick(), 0);
    }

    #[test]
    fn redraw_never_drains_ime_outside_the_backpressure_aware_pump() {
        let source = include_str!("lib.rs");
        let redraw = source.split_once("fn redraw(").unwrap().1;
        let redraw = redraw.split_once("fn reconcile_format(").unwrap().0;
        assert!(redraw.contains("pump_ime("));
        assert!(!redraw.contains("take_ime_request("));
    }

    #[test]
    fn full_ime_events_defer_requests_in_fifo_order() {
        let mut app = app();
        for i in 0..MAX_IME_EVENTS {
            app.push_ime_event(ImeEvent {
                kind: ImeEventKind::Text,
                text: i.to_string(),
            });
        }
        assert!(app.request_ime_show("", "", 10));
        assert!(app.request_ime_hide());
        pump_ime(&mut app);
        assert_eq!(app.ime_events().next().unwrap().text, "0");
        pump_ime(&mut app);
        assert_eq!(app.take_ime_request(), Some(ImeRequest::Hide));
        let mut replies = app.ime_events();
        for i in 1..MAX_IME_EVENTS {
            assert_eq!(replies.next().unwrap().text, i.to_string());
        }
        assert_eq!(replies.next().unwrap().text, "ime_unavailable");
        assert_eq!(replies.next(), None);
    }

    #[test]
    fn cadence_skips_early_wakes_and_coalesces_overshoot() {
        let now = Instant::now();
        let mut cadence = PreviewCadence::new(now);
        let first = cadence.deadline();
        assert!(!cadence.take_due(now));
        assert_eq!(cadence.deadline(), first);
        assert!(cadence.take_due(first));
        assert!(!cadence.take_due(first));
        let late = now + Duration::from_secs(30);
        assert!(cadence.take_due(late));
        assert!(cadence.deadline() > late);
        assert!(!cadence.take_due(late));
    }

    #[test]
    fn proxy_wake_keeps_periodic_redraws_past_reload_debounce() {
        let start = Instant::now();
        let mut cadence = PreviewCadence::new(start);
        let proxy = start + Duration::from_millis(5);
        assert!(!cadence.take_due(proxy));
        // The immediate proxy redraw starts HotReload's 75 ms quiet period.
        // No more filesystem events are required to reach the follow-up poll.
        let mut poll = proxy;
        for _ in 0..5 {
            poll = cadence.deadline();
            assert!(cadence.take_due(poll));
            assert!(!cadence.take_due(poll));
        }
        assert!(poll.duration_since(proxy) >= Duration::from_millis(75));
        assert!(poll.duration_since(proxy) < Duration::from_millis(100));
    }
}
