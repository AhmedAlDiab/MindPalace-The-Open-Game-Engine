use std::sync::{
    Arc, RwLock,
    atomic::{AtomicU64, Ordering},
};
pub(crate) const MAX_JNI_PAYLOAD: usize = 16 * 1024 * 1024;
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
static ACTIVE_SESSION: AtomicU64 = AtomicU64::new(0);
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) fn is_active() -> bool {
    active_generation() != 0
}
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) fn active_generation() -> u64 {
    ACTIVE_SESSION.load(Ordering::Acquire)
}
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) fn accepts_generation(generation: u64) -> bool {
    let active = active_generation();
    active != 0 && generation == active
}
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) fn set_active(session: u64) {
    ACTIVE_SESSION.store(session, Ordering::Release);
}
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) fn clear_active_if(session: u64) {
    if session != 0 {
        let _ = ACTIVE_SESSION.compare_exchange(session, 0, Ordering::AcqRel, Ordering::Acquire);
    }
}
pub(crate) fn accepts(len: Option<usize>) -> bool {
    len.is_some_and(|n| n <= MAX_JNI_PAYLOAD)
}
pub(crate) fn next_generation() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let mut generation = NEXT.load(Ordering::Relaxed);
    loop {
        let next = generation
            .checked_add(1)
            .expect("JNI session generation exhausted");
        match NEXT.compare_exchange_weak(generation, next, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => return generation,
            Err(actual) => generation = actual,
        }
    }
}
pub(crate) fn remove<T>(
    slot: &RwLock<Option<Arc<T>>>,
    session: u64,
    generation: impl Fn(&T) -> u64,
) {
    if session == 0 {
        return;
    }
    let old = {
        let mut slot = slot.write().unwrap_or_else(|e| e.into_inner());
        slot.take_if(|installed| generation(installed) == session)
    };
    drop(old);
}
#[test]
fn teardown_releases_only_its_own_bridge() {
    let old = next_generation();
    let next = Arc::new(next_generation());
    assert!(old > 0 && old < *next);
    let slot = RwLock::new(Some(next.clone()));
    for stale in [old, 0] {
        remove(&slot, stale, |v| *v);
        assert_eq!(Arc::strong_count(&next), 2);
    }
    for _ in 0..2 {
        remove(&slot, *next, |v| *v);
    }
    assert_eq!(Arc::strong_count(&next), 1);
}
#[test]
fn jni_payload_accepts_empty_and_exact_limit() {
    assert!(accepts(Some(0)) && accepts(Some(MAX_JNI_PAYLOAD)));
}
#[test]
fn jni_payload_rejects_null_and_limit_plus_one_before_copy() {
    assert!(!accepts(None) && !accepts(Some(MAX_JNI_PAYLOAD + 1)));
}
#[test]
fn session_generation_accepts_only_active_owner() {
    let first = next_generation();
    let second = next_generation();
    set_active(first);
    assert!(accepts_generation(first));
    assert!(!accepts_generation(0));
    assert!(!accepts_generation(second));
    set_active(second);
    assert!(!accepts_generation(first));
    assert!(accepts_generation(second));
    clear_active_if(first);
    assert!(accepts_generation(second));
    clear_active_if(second);
    assert!(!accepts_generation(second));
}
