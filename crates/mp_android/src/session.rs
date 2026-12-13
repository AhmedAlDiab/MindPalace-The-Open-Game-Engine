use std::sync::{Arc, RwLock, Weak};
pub(crate) const MAX_JNI_PAYLOAD: usize = 16 * 1024 * 1024;
pub(crate) fn accepts(len: Option<usize>) -> bool {
    len.is_some_and(|n| n <= MAX_JNI_PAYLOAD)
}
pub(crate) fn remove<T>(slot: &RwLock<Option<Arc<T>>>, session: &Weak<T>) {
    let old = {
        let mut slot = slot.write().unwrap_or_else(|e| e.into_inner());
        slot.take_if(|installed| Weak::ptr_eq(&Arc::downgrade(installed), session))
    };
    drop(old);
}
#[test]
fn teardown_releases_only_its_own_bridge() {
    let old = Arc::new(1);
    let next = Arc::new(2);
    let slot = RwLock::new(Some(next.clone()));
    remove(&slot, &Arc::downgrade(&old));
    assert_eq!(Arc::strong_count(&next), 2);
    for _ in 0..2 {
        remove(&slot, &Arc::downgrade(&next));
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
