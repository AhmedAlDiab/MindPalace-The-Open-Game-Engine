//! Event-driven JNI bridge between the native game thread and the Java
//! `EngineShim`.
//!
//! The bridge is installed once per activity creation from
//! `android_on_create`, which runs on the Java UI thread before `android_main`
//! starts. It caches a `Global<JObject>` for the shim, the `dispatch(I[B)V`
//! method ID, and registers `nativeOnEvent(I[B)V` with `RegisterNatives` so the
//! Java package name is never hardcoded in Rust. JVM callbacks push into a
//! process-static fixed-capacity queue that the game thread drains at tick
//! start; there is no Choreographer polling and no `FindClass` from the game
//! thread.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, OnceLock, RwLock};

use android_activity::OnCreateState;
use crossbeam_queue::ArrayQueue;
use jni::objects::{Global, JByteArray, JClass, JMethodID, JObject};
use jni::signature::{JavaType, Primitive};
use jni::sys::{jint, jobject};
use jni::{Env, JValue, JavaVM, NativeMethod, native_method};
use mp_platform::{MessageId, PlatformEvent};

/// Maximum events buffered from JVM/SDK callback threads.
pub const EVENT_QUEUE_CAPACITY: usize = 256;

static EVENT_QUEUE: OnceLock<ArrayQueue<PlatformEvent>> = OnceLock::new();
static DROPPED_EVENTS: AtomicU32 = AtomicU32::new(0);

/// Non-droppable signals that arrive on the JNI ring. A full 256-slot queue
/// may drop ordinary SDK results, but never these: each kind is latched in a
/// dedicated bitmask (`AtomicU32`) and drained alongside the queue.
///
/// `Pause`, `Resume` and `TerminateWindow` are delivered by
/// `android_activity`'s unbounded `poll_events` (see `android::run`) and never
/// enter this bounded ring, so the lifecycle pump cannot lose them either.
static CRITICAL_EVENTS: AtomicU32 = AtomicU32::new(0);

fn event_queue() -> &'static ArrayQueue<PlatformEvent> {
    EVENT_QUEUE.get_or_init(|| ArrayQueue::new(EVENT_QUEUE_CAPACITY))
}

fn reset_session_events() {
    let queue = event_queue();
    while queue.pop().is_some() {}
    CRITICAL_EVENTS.store(0, Ordering::Release);
    DROPPED_EVENTS.store(0, Ordering::Relaxed);
}

/// Cached JNI handles for one activity instance.
struct Bridge {
    vm: JavaVM,
    shim: Global<JObject<'static>>,
    dispatch: JMethodID,
}

static BRIDGE: RwLock<Option<Arc<Bridge>>> = RwLock::new(None);

// jni 0.22.4's macro expands AtomicBool::fetch_update, deprecated in Rust 1.99+.
#[allow(deprecated)]
const NATIVE_ON_EVENT: NativeMethod = native_method! {
    static fn native_on_event(event_type: jint, payload: [jbyte]),
};

fn native_on_event<'local>(
    env: &mut Env<'local>,
    _class: JClass<'local>,
    event_type: jint,
    payload: JByteArray<'local>,
) -> jni::errors::Result<()> {
    let bytes = env.convert_byte_array(&payload)?;
    let event = PlatformEvent::from_wire(event_type as u16, &bytes);
    if let Err(event) = event_queue().push(event) {
        if crate::focus::critical_bit(&event).is_some() {
            crate::focus::latch(&CRITICAL_EVENTS, &event);
        } else {
            let dropped = DROPPED_EVENTS.fetch_add(1, Ordering::Relaxed) + 1;
            if dropped == 1 || dropped.is_multiple_of(64) {
                log::warn!("[jni] event queue full; dropped {dropped} event(s)");
            }
        }
    }
    Ok(())
}

/// Install or replace the bridge. Called from `android_on_create` on the Java
/// UI thread, possibly more than once across activity recreation.
pub fn on_create(state: &OnCreateState) {
    // SAFETY: `OnCreateState::vm_as_ptr` returns the process `JavaVM*`; the
    // `jni::JavaVM` wrapper only borrows it for calls made while the VM is
    // alive.
    let vm = unsafe { JavaVM::from_raw(state.vm_as_ptr().cast()) };
    if let Err(error) = vm.attach_current_thread(|env| install(env, state, &vm)) {
        log::error!("[jni] failed to install EngineShim bridge: {error:?}");
    }
}

fn install(env: &mut Env<'_>, state: &OnCreateState, vm: &JavaVM) -> jni::errors::Result<()> {
    reset_session_events();
    // SAFETY: `activity_as_ptr` returns the activity global reference valid at
    // least until `android_on_create` returns; `JObject::from_raw` only wraps
    // the raw pointer for the duration of this call.
    let activity_raw = state.activity_as_ptr() as jobject;
    let activity = unsafe { JObject::from_raw(env, activity_raw) };

    // `MainActivity.getEngineShim()` is deliberately typed as `Object` so this
    // code never needs the game package or a hardcoded class descriptor.
    let shim_value = env.call_method(
        &activity,
        jni::jni_str!("getEngineShim"),
        jni::jni_sig!("()Ljava/lang/Object;"),
        &[],
    )?;
    let shim_obj = shim_value.into_object()?;
    if shim_obj.as_raw().is_null() {
        return Err(jni::errors::Error::NullPtr(
            "MainActivity.getEngineShim() returned null",
        ));
    }

    let shim: Global<JObject<'static>> = env.new_global_ref(&shim_obj)?;
    let class = env.get_object_class(&*shim)?;
    let dispatch = env.get_method_id(&class, jni::jni_str!("dispatch"), jni::jni_sig!("(I[B)V"))?;

    // SAFETY: `native_on_event` is a static method matching `(I[B)V`; the
    // generated `NativeMethod` wrapper performs the static/instance ABI check.
    unsafe {
        env.register_native_methods(&class, &[NATIVE_ON_EVENT])?;
    }

    // Let Java finish one-time setup now that `nativeOnEvent` is registered.
    env.call_method(
        &*shim,
        jni::jni_str!("onNativeReady"),
        jni::jni_sig!("()V"),
        &[],
    )?;

    let bridge = Arc::new(Bridge {
        vm: vm.clone(),
        shim,
        dispatch,
    });
    *BRIDGE.write().unwrap_or_else(|e| e.into_inner()) = Some(bridge);
    log::info!("[jni] EngineShim bridge installed (dispatch + nativeOnEvent cached)");
    Ok(())
}

/// Request a permanent attachment for the current native thread. Safe to call
/// once per `android_main` thread; later `attach_current_thread` calls are
/// cheap because the thread stays attached.
///
/// The pinned `jni` 0.22.4 crate has no `attach_current_thread_permanently`
/// method: its `attach_current_thread` already requests a permanent attachment
/// (only a pre-existing scoped attachment takes precedence), so this remains
/// the correct call.
pub fn attach_game_thread() {
    // Poison-tolerant: a panicking thread elsewhere must not abort the game
    // (`panic = "abort"` makes a second panic fatal), and the bridge payload
    // itself is immutable once installed.
    let Some(bridge) = BRIDGE.read().unwrap_or_else(|e| e.into_inner()).clone() else {
        return;
    };
    let vm = bridge.vm.clone();
    if let Err(error) = vm.attach_current_thread(|_env| Ok::<(), jni::errors::Error>(())) {
        log::warn!("[jni] game thread attach failed: {error:?}");
    }
}

/// Send one command to the Java `EngineShim.dispatch(int, byte[])` method.
/// Called only when a command is actually queued.
pub fn dispatch(id: MessageId, payload: &[u8]) {
    let Some(bridge) = BRIDGE.read().unwrap_or_else(|e| e.into_inner()).clone() else {
        log::warn!("[jni] dispatch {:?} dropped: bridge not installed", id);
        return;
    };
    let vm = bridge.vm.clone();
    let result = vm.attach_current_thread(|env| -> jni::errors::Result<()> {
        let array = env.byte_array_from_slice(payload)?;
        let args = [
            JValue::Int(id.raw() as jint).as_jni(),
            JValue::Object(&array).as_jni(),
        ];
        // SAFETY: `dispatch` was resolved from the shim class with signature
        // `(I[B)V`, so the cached method ID, void return, and two args match.
        unsafe {
            env.call_method_unchecked(
                &*bridge.shim,
                bridge.dispatch,
                JavaType::Primitive(Primitive::Void),
                &args,
            )?;
        }
        Ok(())
    });
    if let Err(error) = result {
        log::error!("[jni] dispatch {:?} failed: {error:?}", id);
    }
}

/// Drain one JVM-delivered event. Critical signals latched while the queue was
/// full are returned first so `Pause`/`BackPress`-class events are never lost.
///
/// Draining before the pop matters even when the queue is *not* full: a busy
/// ring would otherwise delay a latched `BackPress` or audio-focus loss by up
/// to [`EVENT_QUEUE_CAPACITY`] polls, keeping audio audible over a phone call.
pub fn poll_event() -> Option<PlatformEvent> {
    crate::focus::poll_priority(&CRITICAL_EVENTS, || event_queue().pop())
}

/// Push a native-originated event into the same queue the JVM fills, so a
/// command rejected locally still produces the reply its caller awaits.
pub fn push_event(event: PlatformEvent) -> bool {
    event_queue().push(event).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn install_reset_drains_queued_and_latched_events_and_counters() {
        reset_session_events();
        event_queue().push(PlatformEvent::BackPress).unwrap();
        crate::focus::latch(&CRITICAL_EVENTS, &PlatformEvent::BackPress);
        DROPPED_EVENTS.store(9, Ordering::Relaxed);

        reset_session_events();

        assert!(event_queue().is_empty());
        assert_eq!(CRITICAL_EVENTS.load(Ordering::Acquire), 0);
        assert_eq!(DROPPED_EVENTS.load(Ordering::Relaxed), 0);
        assert_eq!(poll_event(), None);
    }
}
