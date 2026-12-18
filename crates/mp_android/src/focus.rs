//! Non-droppable signal latch for the JNI event ring.
//!
//! A full 256-slot queue may drop ordinary SDK results, but back-press and
//! audio-focus transitions must survive because losing them changes behaviour
//! permanently: a dropped `Gain` leaves audio muted for the rest of the
//! process, and a dropped `Loss` keeps it playing over a phone call.
//!
//! Each signal owns one bit in a shared `AtomicU32`. Focus transitions are
//! **last-write-wins**: a `Gain` clears every loss bit before setting its own,
//! and any loss clears `Gain` before setting its bit. Without that rule a
//! `Gain` latched after a loss, then a later loss drained first, would
//! resurrect a stale state and mute the mixer forever.

use std::sync::atomic::{AtomicU32, Ordering};

use mp_platform::{AudioFocus, PlatformEvent};

/// The user pressed back.
pub const BACK_PRESS: u32 = 1 << 0;
/// Focus lost to another app (call, assistant).
pub const FOCUS_LOSS: u32 = 1 << 1;
/// Focus lost transiently (prompt, short-lived app).
pub const FOCUS_LOSS_TRANSIENT: u32 = 1 << 2;
/// Focus lost permanently (another media app took over).
pub const FOCUS_LOSS_PERMANENT: u32 = 1 << 3;
/// Focus regained: clears every loss bit when latched.
pub const FOCUS_GAIN: u32 = 1 << 4;

const DUCK: u32 = 1 << 5;
const FOCUS_LOSS_MASK: u32 = DUCK | FOCUS_LOSS | FOCUS_LOSS_TRANSIENT | FOCUS_LOSS_PERMANENT;

/// The bit an event latches, or `None` when it is safe to drop.
pub fn critical_bit(event: &PlatformEvent) -> Option<u32> {
    match event {
        PlatformEvent::BackPress => Some(BACK_PRESS),
        PlatformEvent::AudioFocus(AudioFocus::Gain) => Some(FOCUS_GAIN),
        PlatformEvent::AudioFocus(AudioFocus::Loss) => Some(FOCUS_LOSS),
        PlatformEvent::AudioFocus(AudioFocus::LossTransient) => Some(FOCUS_LOSS_TRANSIENT),
        PlatformEvent::AudioFocus(AudioFocus::LossTransientCanDuck) => Some(DUCK),
        PlatformEvent::AudioFocus(AudioFocus::LossPermanent) => Some(FOCUS_LOSS_PERMANENT),
        _ => None,
    }
}

/// Atomically replace `bits` with `update(current)`, retrying on contention.
///
/// Equivalent to the once-deprecated `fetch_update`, spelled with
/// `compare_exchange_weak` so it stays warning-free on the MSRV and on newer
/// toolchains without an `allow(deprecated)` escape hatch.
fn set_bits(bits: &AtomicU32, update: impl Fn(u32) -> u32) {
    let mut current = bits.load(Ordering::Acquire);
    loop {
        let next = update(current);
        match bits.compare_exchange_weak(current, next, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => return,
            Err(observed) => current = observed,
        }
    }
}

/// Latch `event` into `bits`, applying the focus last-write-wins rule.
///
/// A non-critical event is ignored: critical signals bypass the SDK queue.
pub fn latch(bits: &AtomicU32, event: &PlatformEvent) {
    let Some(bit) = critical_bit(event) else {
        return;
    };
    if bit == FOCUS_GAIN {
        set_bits(bits, |current| (current & !FOCUS_LOSS_MASK) | FOCUS_GAIN);
    } else if bit & FOCUS_LOSS_MASK != 0 {
        set_bits(bits, |current| {
            (current & !(FOCUS_GAIN | FOCUS_LOSS_MASK)) | bit
        });
    } else {
        bits.fetch_or(bit, Ordering::Release);
    }
}

/// Pop the highest-priority latched event.
///
/// `BackPress` is drained first (user intent), then `Gain` (unmute as soon as
/// possible), then the loss kinds. A latched `Gain` and a latched loss can never
/// coexist, so the order among focus kinds only affects which loss is reported.
pub fn drain(bits: &AtomicU32) -> Option<PlatformEvent> {
    for (bit, event) in [
        (BACK_PRESS, PlatformEvent::BackPress),
        (FOCUS_GAIN, PlatformEvent::AudioFocus(AudioFocus::Gain)),
        (
            DUCK,
            PlatformEvent::AudioFocus(AudioFocus::LossTransientCanDuck),
        ),
        (FOCUS_LOSS, PlatformEvent::AudioFocus(AudioFocus::Loss)),
        (
            FOCUS_LOSS_TRANSIENT,
            PlatformEvent::AudioFocus(AudioFocus::LossTransient),
        ),
        (
            FOCUS_LOSS_PERMANENT,
            PlatformEvent::AudioFocus(AudioFocus::LossPermanent),
        ),
    ] {
        if bits.fetch_and(!bit, Ordering::AcqRel) & bit != 0 {
            return Some(event);
        }
    }
    None
}

/// Drain one JVM-delivered event, latched signals first.
///
/// A latched `BackPress` or focus transition always wins over a queued event:
/// with a busy 256-slot ring, popping the queue first would delay the signal by
/// up to 256 polls and keep audio audible over a phone call. The queue is only
/// touched when nothing is latched, so the steady state costs one atomic loop.
pub fn poll_priority(
    bits: &AtomicU32,
    pop_queued: impl FnOnce() -> Option<PlatformEvent>,
) -> Option<PlatformEvent> {
    drain(bits).or_else(pop_queued)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn focus(kind: AudioFocus) -> PlatformEvent {
        PlatformEvent::AudioFocus(kind)
    }

    fn drain_all(bits: &AtomicU32) -> Vec<PlatformEvent> {
        let mut out = Vec::new();
        while let Some(event) = drain(bits) {
            out.push(event);
        }
        out
    }

    #[test]
    fn every_audio_focus_variant_is_critical() {
        for kind in [
            AudioFocus::Gain,
            AudioFocus::Loss,
            AudioFocus::LossTransient,
            AudioFocus::LossTransientCanDuck,
            AudioFocus::LossPermanent,
        ] {
            assert!(
                critical_bit(&focus(kind)).is_some(),
                "{kind:?} must never be dropped"
            );
        }
        assert_eq!(critical_bit(&PlatformEvent::BackPress), Some(BACK_PRESS));
    }

    #[test]
    fn focus_bits_are_distinct() {
        let bits = [
            BACK_PRESS,
            FOCUS_LOSS,
            FOCUS_LOSS_TRANSIENT,
            FOCUS_LOSS_PERMANENT,
            FOCUS_GAIN,
            DUCK,
        ];
        for (index, bit) in bits.iter().enumerate() {
            assert_eq!(bit.count_ones(), 1, "bit {index} is not a single flag");
            for other in &bits[index + 1..] {
                assert_eq!(bit & other, 0, "bits {bit:#b} and {other:#b} overlap");
            }
        }
    }

    #[test]
    fn gain_after_loss_leaves_only_gain() {
        let bits = AtomicU32::new(0);
        latch(&bits, &focus(AudioFocus::Loss));
        latch(&bits, &focus(AudioFocus::LossTransient));
        latch(&bits, &focus(AudioFocus::Gain));
        assert_eq!(bits.load(Ordering::Acquire) & FOCUS_LOSS_MASK, 0);
        assert_eq!(
            drain_all(&bits),
            vec![focus(AudioFocus::Gain)],
            "a gain must supersede every loss"
        );
    }

    #[test]
    fn loss_after_gain_leaves_only_loss() {
        let bits = AtomicU32::new(0);
        latch(&bits, &focus(AudioFocus::Gain));
        latch(&bits, &focus(AudioFocus::LossPermanent));
        assert_eq!(bits.load(Ordering::Acquire) & FOCUS_GAIN, 0);
        assert_eq!(
            drain_all(&bits),
            vec![focus(AudioFocus::LossPermanent)],
            "a loss must clear a stale gain"
        );
    }

    #[test]
    fn latch_and_drain_are_idempotent_pairs() {
        let bits = AtomicU32::new(0);
        latch(&bits, &focus(AudioFocus::LossTransientCanDuck));
        assert_eq!(drain(&bits), Some(focus(AudioFocus::LossTransientCanDuck)));
        assert_eq!(drain(&bits), None, "a drained bit must not repeat");
        assert_eq!(bits.load(Ordering::Acquire), 0);
    }

    #[test]
    fn back_press_survives_a_focus_transition() {
        let bits = AtomicU32::new(0);
        latch(&bits, &PlatformEvent::BackPress);
        latch(&bits, &focus(AudioFocus::Loss));
        latch(&bits, &focus(AudioFocus::Gain));
        let drained = drain_all(&bits);
        assert!(drained.contains(&PlatformEvent::BackPress));
        assert!(drained.contains(&focus(AudioFocus::Gain)));
        assert!(!drained.contains(&focus(AudioFocus::Loss)));
    }

    #[test]
    fn ordinary_events_are_not_latched() {
        let bits = AtomicU32::new(0);
        latch(&bits, &PlatformEvent::Insets([0.0; 4]));
        assert_eq!(bits.load(Ordering::Acquire), 0);
        assert_eq!(drain(&bits), None);
    }

    #[test]
    fn latched_signal_jumps_a_busy_queue() {
        let bits = AtomicU32::new(0);
        latch(&bits, &focus(AudioFocus::Loss));
        // The queue is non-empty, so priority (not emptiness) decides the order.
        let mut queued = 0;
        let first = poll_priority(&bits, || {
            queued += 1;
            Some(PlatformEvent::Insets([1.0; 4]))
        });
        assert_eq!(
            first,
            Some(focus(AudioFocus::Loss)),
            "a latched audio-focus loss must precede queued events"
        );
        assert_eq!(queued, 0, "the queue must not be touched while latched");
        // Nothing latched now, so the queue is consumed.
        let second = poll_priority(&bits, || {
            queued += 1;
            Some(PlatformEvent::Insets([1.0; 4]))
        });
        assert_eq!(second, Some(PlatformEvent::Insets([1.0; 4])));
        assert_eq!(queued, 1);
        assert_eq!(poll_priority(&bits, || None), None);
    }
}
