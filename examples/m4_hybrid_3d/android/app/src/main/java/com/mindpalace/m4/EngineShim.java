package com.mindpalace.m4;

import android.app.Activity;
import android.content.Context;
import android.content.Intent;
import android.media.AudioAttributes;
import android.media.AudioFocusRequest;
import android.media.AudioManager;
import android.net.Uri;
import android.os.Build;
import android.os.Handler;
import android.os.Looper;
import android.os.VibrationEffect;
import android.os.Vibrator;
import android.window.OnBackInvokedCallback;
import android.window.OnBackInvokedDispatcher;
import android.view.HapticFeedbackConstants;
import android.widget.Toast;

import org.json.JSONException;
import org.json.JSONObject;

import java.nio.charset.StandardCharsets;
import java.security.GeneralSecurityException;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.RejectedExecutionException;

/**
 * The single JNI endpoint between {@code libm4_hybrid_3d.so} and the JVM.
 *
 * <p>Rust calls {@link #dispatch(int, byte[])} from the game thread only when a
 * command is queued; this class hops every command to the UI thread because
 * haptics, intents, toasts and audio focus require it. Java callbacks call
 * {@link #nativeOnEvent(int, byte[])}, which Rust registers via
 * {@code RegisterNatives} and drains at tick start.
 */
public final class EngineShim {
    private final Activity activity;
    private final Handler ui = new Handler(Looper.getMainLooper());

    private final ExecutorService storageExecutor = Executors.newSingleThreadExecutor();
    private final StorageCrypto storage;

    private final Object nativeLock = new Object();
    private AudioManager audioManager;
    private AudioFocusRequest focusRequest;
    private volatile boolean destroyed;
    private volatile boolean nativeReady = false;
    private volatile boolean hasAudioFocus = false;

    /** Held as Object so API < 33 never links against the platform class. */
    private Object backCallback;

    public EngineShim(Activity activity) {
        this.activity = activity;
        this.storage = new StorageCrypto(activity);
    }

    /** Registered from Rust via {@code RegisterNatives} in android_on_create. */
    static native void nativeOnEvent(int id, byte[] payload);

    /** Emit one raw event to the native queue under teardown/readiness guard. */
    void emitNative(int id, byte[] bytes) {
        if (bytes == null || bytes.length > MAX_JNI_PAYLOAD) {
            return;
        }
        synchronized (nativeLock) {
            if (!destroyed && nativeReady) {
                nativeOnEvent(id, bytes);
            }
        }
    }

    /** Emit one event to the native queue. */
    void emitEvent(int id, String json) {
        if (json == null) return;
        emitNative(id, json.getBytes(StandardCharsets.UTF_8));
    }

    /** Called by Rust once the dispatch/nativeOnEvent handles are cached. */
    public void onNativeReady() {
        ui.post(() -> {
            if (destroyed || nativeReady) return;
            installBackHandler();
            installAudioFocusListener();
            synchronized (nativeLock) {
                if (destroyed) return;
                nativeReady = true;
            }
            requestAudioFocusIfIdle();
        });
    }

    /** SDK 33+: the only Back path that runs on Android 16. */
    private void installBackHandler() {
        if (Build.VERSION.SDK_INT < 33 || backCallback != null) {
            return;
        }
        OnBackInvokedCallback callback = this::onBackPressed;
        backCallback = callback;
        activity.getOnBackInvokedDispatcher()
                .registerOnBackInvokedCallback(OnBackInvokedDispatcher.PRIORITY_DEFAULT, callback);
    }

    /** Releases the Back callback, the audio focus request and the executor. */
    public void onDestroy() {
        synchronized (nativeLock) {
            if (destroyed) return;
            destroyed = true;
            nativeReady = false;
        }
        ui.removeCallbacksAndMessages(null);
        if (Build.VERSION.SDK_INT >= 33 && backCallback != null) {
            try {
                activity.getOnBackInvokedDispatcher()
                        .unregisterOnBackInvokedCallback((OnBackInvokedCallback) backCallback);
            } catch (RuntimeException ignored) { }
            backCallback = null;
        }
        releaseAudioFocus();
        storageExecutor.shutdown();
    }

    private void postUi(Runnable action) {
        ui.post(() -> {
            if (destroyed || activity.isFinishing() || activity.isDestroyed()) return;
            action.run();
        });
    }

    /** Wire entry point invoked from Rust: {@code EngineShim.dispatch(I[B)V}. */
    public void dispatch(int id, byte[] payload) {
        if (destroyed) return;
        switch (id) {
            case EventIds.HAPTIC -> postUi(() -> performHaptic(payload));
            case EventIds.HAPTIC_PRIMITIVE -> postUi(() -> performHapticPrimitive(payload));
            case EventIds.OPEN_URL -> postUi(() -> openUrl(payload));
            case EventIds.TOAST -> postUi(() -> toast(payload));
            case EventIds.EXIT_TO_HOME -> postUi(() -> activity.moveTaskToBack(true));
            case EventIds.FINISH_ACTIVITY -> postUi(activity::finish);
            case EventIds.STORAGE_READ -> {
                JSONObject json = payloadObject(payload);
                postStorage(false, json, () -> storageRead(json));
            }
            case EventIds.STORAGE_WRITE -> {
                JSONObject json = payloadObject(payload);
                postStorage(false, json, () -> storageWrite(json));
            }
            case EventIds.STORAGE_DELETE -> {
                JSONObject json = payloadObject(payload);
                postStorage(false, json, () -> storageDelete(json));
            }
            case EventIds.STORAGE_LIST -> {
                JSONObject json = payloadObject(payload);
                postStorage(true, json, this::storageList);
            }
            case EventIds.STORAGE_FLUSH -> postStorage(false, null, () ->
                    emitStorage("{\"flushed\":true}"));
            default -> android.util.Log.w("MindPalace", "dispatch: unknown id 0x" + Integer.toHexString(id));
        }
    }

    /** Storage work is serialized here; a shut-down executor reports a failure. */
    static final int MAX_JNI_PAYLOAD = 16 * 1024 * 1024;

    private void emitStorage(String json) {
        byte[] bytes = json.getBytes(StandardCharsets.UTF_8);
        if (bytes.length > MAX_JNI_PAYLOAD) {
            try {
                JSONObject failure = new JSONObject().put("error", "io").put("detail", "payload_too_large");
                JSONObject original = new JSONObject(json);
                if (!original.isNull("key")) failure.put("key", original.optString("key", null));
                bytes = failure.toString().getBytes(StandardCharsets.UTF_8);
            } catch (JSONException ignored) {
                bytes = "{\"error\":\"bad_payload\"}".getBytes(StandardCharsets.UTF_8);
            }
        }
        emitNative(EventIds.STORAGE_EVENT, bytes);
    }

    private void postStorage(boolean list, JSONObject json, Runnable action) {
        try {
            storageExecutor.execute(action);
        } catch (RejectedExecutionException stopped) {
            emitStorage(list ? "{\"error\":\"list_failed\"}"
                    : StorageCrypto.jsonError(requiredString(json, "key"), stopped));
        }
    }

    /** Called from {@code MainActivity.onBackPressed()}. */
    public void onBackPressed() {
        emitEvent(EventIds.BACK_PRESS, "");
    }

    private void performHaptic(byte[] payload) {
        if (payload == null || payload.length == 0) {
            return;
        }
        int constant;
        switch (payload[0]) {
            case 0 -> constant = HapticFeedbackConstants.CLOCK_TICK;
            case 1 -> constant = HapticFeedbackConstants.KEYBOARD_TAP;
            case 2 -> constant = HapticFeedbackConstants.LONG_PRESS;
            default -> constant = HapticFeedbackConstants.VIRTUAL_KEY;
        }
        android.view.Window window = activity.getWindow();
        if (window == null) {
            return;
        }
        window.getDecorView().performHapticFeedback(constant);
    }

    /**
     * Plays a tactile hardware primitive: {@code [primitive, intensity]}.
     *
     * <p>Android 11+ composes a real {@code VibrationEffect.Composition}
     * primitive. Android 8.1-10 falls back to {@code createOneShot}, and a
     * device without a vibrator is a silent no-op, so a primitive never
     * throws on an older phone.
     */
    private void performHapticPrimitive(byte[] payload) {
        if (payload == null || payload.length < 2) {
            return;
        }
        int primitive = payload[0] & 0xFF;
        float scale = (payload[1] & 0xFF) / 255f;
        Vibrator vibrator = (Vibrator) activity.getSystemService(Context.VIBRATOR_SERVICE);
        if (vibrator == null || !vibrator.hasVibrator()) {
            return;
        }
        if (Build.VERSION.SDK_INT >= 30) {
            try {
                VibrationEffect.Composition composition = VibrationEffect.startComposition();
                switch (primitive) {
                    case 0 -> composition.addPrimitive(
                            VibrationEffect.Composition.PRIMITIVE_TICK, scale);
                    case 1 -> composition.addPrimitive(
                            VibrationEffect.Composition.PRIMITIVE_CLICK, scale);
                    case 2 -> composition.addPrimitive(
                            VibrationEffect.Composition.PRIMITIVE_LOW_TICK, scale);
                    case 3 -> composition.addPrimitive(
                            VibrationEffect.Composition.PRIMITIVE_THUD, scale);
                    // HeavyImpact is id 4. Composition rejects a zero scale,
                    // so a silent request still yields the shortest legal
                    // click instead of throwing.
                    default -> composition.addPrimitive(
                            VibrationEffect.Composition.PRIMITIVE_CLICK, Math.max(scale, 0.05f));
                }
                vibrator.vibrate(composition.compose());
                return;
            } catch (RuntimeException error) {
                // The device may reject this primitive or the whole effect.
                android.util.Log.w("MindPalace", "primitive haptic unavailable", error);
            }
        }
        // Android 8.1-10, or a rejected primitive: one short burst with the
        // same intensity. Amplitude 0 would mean "device default".
        long millis = switch (primitive) {
            case 0 -> 8L;
            case 1 -> 14L;
            case 2 -> 12L;
            case 3 -> 30L;
            default -> 45L;
        };
        int amplitude = Math.max(1, Math.round(scale * 255f));
        try {
            vibrator.vibrate(VibrationEffect.createOneShot(millis, amplitude));
        } catch (RuntimeException error) {
            android.util.Log.w("MindPalace", "oneshot haptic unavailable", error);
        }
    }

    private void openUrl(byte[] payload) {
        if (payload == null) return;
        String url = new String(payload, StandardCharsets.UTF_8);
        try {
            Uri uri = Uri.parse(url);
            String scheme = uri.getScheme();
            if (!("http".equalsIgnoreCase(scheme) || "https".equalsIgnoreCase(scheme)
                    || "mailto".equalsIgnoreCase(scheme))) return;
            activity.startActivity(new Intent(Intent.ACTION_VIEW, uri));
        } catch (RuntimeException error) {
            // No browser/handler installed, or the intent was blocked: log the
            // failure instead of crashing the UI thread.
            android.util.Log.w("MindPalace", "openUrl failed");
        }
    }

    private void toast(byte[] payload) {
        if (payload == null) return;
        try {
            Toast.makeText(activity, new String(payload, StandardCharsets.UTF_8), Toast.LENGTH_SHORT).show();
        } catch (RuntimeException error) {
            android.util.Log.w("MindPalace", "toast failed");
        }
    }

    // ------------------------------------------------------------------
    // Encrypted storage
    // ------------------------------------------------------------------

    private void storageRead(JSONObject json) {
        String key = requiredString(json, "key");
        if (key == null) {
            emitBadPayload("read", key);
            return;
        }
        JSONObject result = new JSONObject();
        try {
            byte[] value = storage.read(key);
            result.put("key", key);
            if (value == null) {
                result.put("missing", true);
                android.util.Log.i("MindPalace", "storage read missing");
            } else if (!storageValueFits(key, value.length)) {
                result.put("error", "io").put("detail", "payload_too_large");
            } else {
                result.put("hex", toHex(value));
                android.util.Log.i("MindPalace", "storage read ok");
            }
        } catch (Exception error) {
            // Never fail silently: distinguish storage I/O from corrupt data.
            android.util.Log.e("MindPalace", "storage read failed");
            emitStorage(StorageCrypto.jsonError(key, error));
            return;
        }
        emitStorage(result.toString());
    }

    private static boolean storageValueFits(String key, int valueLength) {
        return 17L + JSONObject.quote(key).getBytes(StandardCharsets.UTF_8).length
                + 2L * valueLength <= MAX_JNI_PAYLOAD;
    }

    private void storageWrite(JSONObject json) {
        String key = requiredString(json, "key");
        if (key == null || json == null || !json.has("hex")) {
            emitBadPayload("write", key);
            return;
        }
        String hex = optString(json, "hex");
        byte[] value;
        try {
            value = fromHex(hex);
        } catch (IllegalArgumentException error) {
            emitBadPayload("write", key);
            return;
        }
        JSONObject result = new JSONObject();
        try {
            storage.write(key, value);
            result.put("key", key);
            result.put("ok", true);
            android.util.Log.i("MindPalace", "storage write ok");
        } catch (Exception error) {
            android.util.Log.e("MindPalace", "storage write failed");
            emitStorage(StorageCrypto.jsonError(key, error));
            return;
        }
        emitStorage(result.toString());
    }

    private void storageDelete(JSONObject json) {
        String key = requiredString(json, "key");
        if (key == null) {
            emitBadPayload("delete", key);
            return;
        }
        try {
            storage.delete(key);
            JSONObject result = new JSONObject();
            result.put("key", key);
            result.put("ok", true);
            result.put("deleted", true);
            android.util.Log.i("MindPalace", "storage delete ok");
            emitStorage(result.toString());
        } catch (Exception error) {
            android.util.Log.e("MindPalace", "storage delete failed");
            emitStorage(StorageCrypto.jsonError(key, error));
        }
    }

    /** A rejected storage command must never look like a successful write. */
    private void emitBadPayload(String operation, String key) {
        android.util.Log.e("MindPalace", "storage " + operation + ": bad payload");
        try {
            JSONObject json = new JSONObject().put("error", "bad_payload");
            if (key != null) {
                json.put("key", key);
            }
            emitStorage(json.toString());
        } catch (JSONException ignored) {
            emitStorage("{\"error\":\"bad_payload\"}");
        }
    }

    private void storageList() {
        try {
            org.json.JSONArray keys = new org.json.JSONArray();
            for (String key : storage.list()) {
                keys.put(key);
            }
            JSONObject result = new JSONObject();
            result.put("keys", keys);
            android.util.Log.i("MindPalace", "storage list ok");
            emitStorage(result.toString());
        } catch (Exception error) {
            android.util.Log.e("MindPalace", "storage list failed");
            // A distinct reply: an unreadable directory is not a corrupted key.
            emitStorage("{\"error\":\"list_failed\"}");
        }
    }

    private static String toHex(byte[] bytes) {
        StringBuilder out = new StringBuilder(bytes.length * 2);
        for (byte value : bytes) {
            out.append(Character.forDigit((value >> 4) & 0xF, 16));
            out.append(Character.forDigit(value & 0xF, 16));
        }
        return out.toString();
    }

    private static byte[] fromHex(String hex) {
        if (hex.length() % 2 != 0) {
            throw new IllegalArgumentException("odd hex length");
        }
        byte[] out = new byte[hex.length() / 2];
        for (int i = 0; i < out.length; i++) {
            int high = Character.digit(hex.charAt(i * 2), 16);
            int low = Character.digit(hex.charAt(i * 2 + 1), 16);
            if (high < 0 || low < 0) {
                throw new IllegalArgumentException("bad hex");
            }
            out[i] = (byte) ((high << 4) | low);
        }
        return out;
    }

    private void installAudioFocusListener() {
        if (focusRequest != null) return;
        audioManager = (AudioManager) activity.getSystemService(Activity.AUDIO_SERVICE);
        if (audioManager == null) {
            return;
        }
        focusRequest = new AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
                .setAudioAttributes(new AudioAttributes.Builder()
                        .setUsage(AudioAttributes.USAGE_GAME)
                        .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
                        .build())
                .setOnAudioFocusChangeListener(focusChange -> {
                    if (destroyed || !activityResumed || !nativeReady) return;
                    int code;
                    switch (focusChange) {
                        case AudioManager.AUDIOFOCUS_GAIN -> {
                            hasAudioFocus = true;
                            code = EventIds.FOCUS_GAIN;
                        }
                        case AudioManager.AUDIOFOCUS_LOSS -> {
                            hasAudioFocus = false;
                            code = EventIds.FOCUS_LOSS_PERMANENT;
                        }
                        case AudioManager.AUDIOFOCUS_LOSS_TRANSIENT -> {
                            hasAudioFocus = false;
                            code = EventIds.FOCUS_LOSS_TRANSIENT;
                        }
                        case AudioManager.AUDIOFOCUS_LOSS_TRANSIENT_CAN_DUCK -> {
                            hasAudioFocus = true;
                            code = EventIds.FOCUS_LOSS_TRANSIENT_CAN_DUCK;
                        }
                        default -> {
                            hasAudioFocus = false;
                            code = EventIds.FOCUS_LOSS_PERMANENT;
                        }
                    }
                    emitFocus(code);
                })
                .build();
    }

    private void requestAudioFocusIfIdle() {
        if (!activityResumed || !nativeReady || hasAudioFocus) {
            return;
        }
        if (audioManager == null || focusRequest == null) {
            hasAudioFocus = false;
            emitFocus(EventIds.FOCUS_LOSS);
            return;
        }
        if (audioManager.isMusicActive()) {
            hasAudioFocus = false;
            emitFocus(EventIds.FOCUS_LOSS);
            return;
        }
        if (audioManager.requestAudioFocus(focusRequest) == AudioManager.AUDIOFOCUS_REQUEST_GRANTED) {
            hasAudioFocus = true;
            emitFocus(EventIds.FOCUS_GAIN);
        } else {
            hasAudioFocus = false;
            emitFocus(EventIds.FOCUS_LOSS);
        }
    }

    private volatile boolean activityResumed;

    public void onActivityPause() {
        activityResumed = false;
        hasAudioFocus = false;
        if (audioManager != null && focusRequest != null) audioManager.abandonAudioFocusRequest(focusRequest);
        if (nativeReady && !destroyed) emitFocus(EventIds.FOCUS_LOSS);
    }

    public void onActivityResume() {
        activityResumed = true;
        requestAudioFocusIfIdle();
    }

    public void onWindowFocusChanged(boolean hasFocus) {
        if (!hasFocus) {
            return;
        }
        requestAudioFocusIfIdle();
        if (!hasAudioFocus) {
            ui.postDelayed(() -> {
                if (!destroyed && !activity.isDestroyed() && activity.hasWindowFocus() && !hasAudioFocus) {
                    requestAudioFocusIfIdle();
                }
            }, 250L);
        }
    }

    private void emitFocus(int code) {
        emitNative(EventIds.AUDIO_FOCUS, new byte[]{(byte) code});
    }

    /** Parse the payload once per dispatch; null when it is not valid JSON. */
    private static JSONObject payloadObject(byte[] payload) {
        if (payload == null || payload.length == 0) {
            return new JSONObject();
        }
        try {
            return new JSONObject(new String(payload, StandardCharsets.UTF_8));
        } catch (JSONException | NullPointerException error) {
            android.util.Log.w("MindPalace", "dispatch: malformed JSON payload");
            return null;
        }
    }

    private static String requiredString(JSONObject json, String key) {
        if (json == null) {
            return null;
        }
        String value = json.optString(key, "");
        return value.isEmpty() ? null : value;
    }

    private static String optString(JSONObject json, String key) {
        return json == null ? "" : json.optString(key, "");
    }

    public void releaseAudioFocus() {
        hasAudioFocus = false;
        nativeReady = false;
        if (audioManager != null && focusRequest != null) {
            audioManager.abandonAudioFocusRequest(focusRequest);
        }
        focusRequest = null;
    }
}
