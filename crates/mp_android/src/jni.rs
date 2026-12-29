//! Event-driven JNI bridge between the native game thread and the Java
//! `EngineShim`.
//!
//! The bridge is installed once per activity creation from
//! `android_on_create`, which runs on the Java UI thread before `android_main`
//! starts. It caches a `Global<JObject>` for the shim, the `dispatch(I[B)V`
//! method ID, and registers `nativeOnEvent(JI[B)V` with `RegisterNatives` so the
//! Java package name is never hardcoded in Rust. JVM callbacks enter a
//! process-static router: critical signals are latched, service completions share
//! a bounded FIFO, and ordinary SDK events use a fixed-capacity queue drained
//! by the game thread at tick start. There is no Choreographer polling and no
//! `FindClass` from the game thread.

use crate::router::Router;
use std::sync::atomic::{AtomicU32, Ordering};
static REJECTED: AtomicU32 = AtomicU32::new(0);
/// Count of JNI payloads rejected for invalid event ID or exceeding size limits.
pub fn rejected_payloads() -> u32 {
    REJECTED.load(Ordering::Relaxed)
}
/// Count of platform events dropped due to queue overflow in the current session.
pub fn dropped_events() -> u32 {
    router().dropped_events()
}
/// Storage replies (including local rejections) lost to completion FIFO overflow
/// in the current session. These also contribute to [`dropped_events`].
pub fn dropped_storage_events() -> u32 {
    router().dropped_storage_events()
}
pub(crate) struct Session(u64);
pub(crate) fn teardown(session: Session) {
    crate::session::clear_active_if(session.0);
    crate::session::remove(&BRIDGE, session.0, |bridge| bridge.generation);
    if !crate::session::is_active() {
        router().reset();
    }
}
use std::sync::{Arc, OnceLock, RwLock};

use android_activity::OnCreateState;

use jni::objects::{Global, JByteArray, JClass, JMethodID, JObject};
use jni::signature::{JavaType, Primitive};
use jni::sys::{jint, jlong, jobject};
use jni::{Env, JValue, JavaVM, NativeMethod, native_method};
use mp_platform::{MessageId, PlatformEvent};

fn router() -> &'static Router {
    static ROUTER: OnceLock<Router> = OnceLock::new();
    ROUTER.get_or_init(Router::new)
}

/// Cached JNI handles for one activity instance.
struct Bridge {
    generation: u64,
    vm: JavaVM,
    shim: Global<JObject<'static>>,
    dispatch: JMethodID,
}

static BRIDGE: RwLock<Option<Arc<Bridge>>> = RwLock::new(None);

// jni 0.22.4's macro expands AtomicBool::fetch_update, deprecated in Rust 1.99+.
#[allow(deprecated)]
const NATIVE_ON_EVENT: NativeMethod = native_method! {
    static fn native_on_event(generation: jlong, event_type: jint, payload: [jbyte]),
};

fn native_on_event<'local>(
    env: &mut Env<'local>,
    _class: JClass<'local>,
    generation: jlong,
    event_type: jint,
    payload: JByteArray<'local>,
) -> jni::errors::Result<()> {
    if !crate::session::accepts_generation(generation as u64) {
        return Ok(());
    }
    let len = if payload.is_null() {
        None
    } else {
        match payload.len(env) {
            Ok(len) => Some(len),
            Err(error) => {
                env.exception_clear();
                log::warn!("[jni] payload.len failed: {error:?}");
                return Ok(());
            }
        }
    };
    let Ok(event_id) = u16::try_from(event_type) else {
        REJECTED.fetch_add(1, Ordering::Relaxed);
        return Ok(());
    };
    if !crate::session::accepts(len) {
        REJECTED.fetch_add(1, Ordering::Relaxed);
        return Ok(());
    }
    let bytes = match env.convert_byte_array(&payload) {
        Ok(bytes) => bytes,
        Err(error) => {
            env.exception_clear();
            log::warn!("[jni] convert_byte_array failed: {error:?}");
            return Ok(());
        }
    };
    let event = PlatformEvent::from_wire(event_id, &bytes);
    router().push(event);
    Ok(())
}

/// Install or replace the bridge. Called from `android_on_create` on the Java
/// UI thread, possibly more than once across activity recreation.
pub fn on_create(state: &OnCreateState) {
    // SAFETY: `OnCreateState::vm_as_ptr` returns the process `JavaVM*`; the
    // `jni::JavaVM` wrapper only borrows it for calls made while the VM is
    // alive.
    let vm = unsafe { JavaVM::from_raw(state.vm_as_ptr().cast()) };
    if let Err(error) = vm.attach_current_thread(|env| {
        let res = install(env, state, &vm);
        if res.is_err() {
            env.exception_clear();
        }
        res
    }) {
        log::error!("[jni] failed to install EngineShim bridge: {error:?}");
    }
}

fn install(env: &mut Env<'_>, state: &OnCreateState, vm: &JavaVM) -> jni::errors::Result<()> {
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

    // SAFETY: `native_on_event` is a static method matching `(JI[B)V`; the
    // generated `NativeMethod` wrapper performs the static/instance ABI check.
    unsafe {
        env.register_native_methods(&class, &[NATIVE_ON_EVENT])?;
    }

    router().reset();
    REJECTED.store(0, Ordering::Relaxed);
    let generation = crate::session::next_generation();
    let bridge = Arc::new(Bridge {
        generation,
        vm: vm.clone(),
        shim,
        dispatch,
    });
    let old = BRIDGE
        .write()
        .unwrap_or_else(|e| e.into_inner())
        .replace(Arc::clone(&bridge));
    drop(old);
    crate::session::set_active(generation);

    // Let Java finish one-time setup now that `nativeOnEvent` is registered.
    if let Err(error) = env.call_method(
        &*bridge.shim,
        jni::jni_str!("onNativeReady"),
        jni::jni_sig!("(J)V"),
        &[JValue::Long(generation as jlong)],
    ) {
        crate::session::clear_active_if(generation);
        crate::session::remove(&BRIDGE, generation, |b| b.generation);
        env.exception_clear();
        return Err(error);
    }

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
pub(crate) fn attach_game_thread() -> Session {
    // Poison-tolerant: a panicking thread elsewhere must not abort the game
    // (`panic = "abort"` makes a second panic fatal), and the bridge payload
    // itself is immutable once installed.
    let Some(bridge) = BRIDGE.read().unwrap_or_else(|e| e.into_inner()).clone() else {
        return Session(0);
    };
    let vm = bridge.vm.clone();
    if let Err(error) = vm.attach_current_thread(|_env| Ok::<(), jni::errors::Error>(())) {
        log::warn!("[jni] game thread attach failed: {error:?}");
    }
    Session(bridge.generation)
}

/// Send one command to the Java `EngineShim.dispatch(int, byte[])` method.
/// Called only when a command is actually queued.
pub fn dispatch(id: MessageId, payload: &[u8]) {
    let Some(bridge) = BRIDGE.read().unwrap_or_else(|e| e.into_inner()).clone() else {
        log::warn!("[jni] dispatch {:?} dropped: bridge not installed", id);
        if let Some(reply) = crate::services::bridge_unavailable_reply(id, payload)
            && !router().push(reply)
        {
            log::warn!(
                "[jni] bridge_unavailable reply for {:?} dropped: queue full",
                id
            );
        }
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
        let call = unsafe {
            env.call_method_unchecked(
                &*bridge.shim,
                bridge.dispatch,
                JavaType::Primitive(Primitive::Void),
                &args,
            )
        };
        if let Err(error) = call {
            env.exception_clear();
            return Err(error);
        }
        Ok(())
    });
    if let Err(error) = result {
        log::error!("[jni] dispatch {:?} failed: {error:?}", id);
        if let Some(reply) = crate::services::bridge_unavailable_reply(id, payload)
            && !router().push(reply)
        {
            log::warn!(
                "[jni] bridge_unavailable reply for {:?} dropped: queue full",
                id
            );
        }
    }
}

/// Poll the next queued [`PlatformEvent`] from the session router.
pub fn poll_event() -> Option<PlatformEvent> {
    router().poll()
}
/// Push a [`PlatformEvent`] into the session router; returns `false` if dropped.
pub fn push_event(event: PlatformEvent) -> bool {
    router().push(event)
}
