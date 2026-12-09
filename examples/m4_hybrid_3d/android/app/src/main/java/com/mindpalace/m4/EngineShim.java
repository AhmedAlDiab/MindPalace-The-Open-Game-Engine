package com.mindpalace.m4;

import android.app.Activity;
import android.content.Intent;
import android.media.AudioAttributes;
import android.media.AudioFocusRequest;
import android.media.AudioManager;
import android.net.Uri;
import android.os.Build;
import android.os.Handler;
import android.os.Looper;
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

    private AudioManager audioManager;
    private AudioFocusRequest focusRequest;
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

    /** Emit one event to the native queue. */
    static void emitEvent(int id, String json) {
        nativeOnEvent(id, json.getBytes(StandardCharsets.UTF_8));
    }

    /** Called by Rust once the dispatch/nativeOnEvent handles are cached. */
    public void onNativeReady() {
        nativeReady = true;
        ui.post(this::installBackHandler);
        installAudioFocusListener();
        requestAudioFocusIfIdle();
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

    /** Releases the Back callback and the audio focus request. */
    public void onDestroy() {
        if (Build.VERSION.SDK_INT >= 33 && backCallback != null) {
            activity.getOnBackInvokedDispatcher()
                    .unregisterOnBackInvokedCallback((OnBackInvokedCallback) backCallback);
            backCallback = null;
        }
        releaseAudioFocus();
    }

    /** Wire entry point invoked from Rust: {@code EngineShim.dispatch(I[B)V}. */
    public void dispatch(int id, byte[] payload) {
        switch (id) {
            case EventIds.HAPTIC -> ui.post(() -> performHaptic(payload));
            case EventIds.OPEN_URL -> ui.post(() -> openUrl(payload));
            case EventIds.TOAST -> ui.post(() -> toast(payload));
            case EventIds.EXIT_TO_HOME -> ui.post(() -> activity.moveTaskToBack(true));
            case EventIds.FINISH_ACTIVITY -> ui.post(activity::finish);
            case EventIds.STORAGE_READ -> storageExecutor.execute(() -> storageRead(payload));
            case EventIds.STORAGE_WRITE -> storageExecutor.execute(() -> storageWrite(payload));
            case EventIds.STORAGE_DELETE -> storageExecutor.execute(() -> storageDelete(payload));
            case EventIds.STORAGE_LIST -> storageExecutor.execute(this::storageList);
            case EventIds.STORAGE_FLUSH -> storageExecutor.execute(() ->
                    emitEvent(EventIds.STORAGE_EVENT, "{\"flushed\":true}"));
            default -> android.util.Log.w("MindPalace", "dispatch: unknown id 0x" + Integer.toHexString(id));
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
        activity.getWindow().getDecorView().performHapticFeedback(constant);
    }

    private void openUrl(byte[] payload) {
        String url = new String(payload, StandardCharsets.UTF_8);
        activity.startActivity(new Intent(Intent.ACTION_VIEW, Uri.parse(url)));
    }

    private void toast(byte[] payload) {
        Toast.makeText(activity, new String(payload, StandardCharsets.UTF_8), Toast.LENGTH_SHORT).show();
    }

    // ------------------------------------------------------------------
    // Encrypted storage
    // ------------------------------------------------------------------

    private void storageRead(byte[] payload) {
        String key = optString(payload, "key");
        android.util.Log.i("MindPalace", "storage read key=" + key);
        JSONObject result = new JSONObject();
        try {
            byte[] value = storage.read(key);
            result.put("key", key);
            if (value == null) {
                result.put("missing", true);
                android.util.Log.i("MindPalace", "storage read key=" + key + " -> missing");
            } else {
                result.put("hex", toHex(value));
                android.util.Log.i("MindPalace",
                        "storage read key=" + key + " -> " + value.length + " bytes");
            }
        } catch (Exception error) {
            // Never fail silently: a caught crypto/JSON error must be visible
            // in logcat and still reported to Rust as a corrupted reply.
            android.util.Log.e("MindPalace", "storage read failed key=" + key, error);
            emitEvent(EventIds.STORAGE_EVENT, StorageCrypto.jsonError(key));
            return;
        }
        emitEvent(EventIds.STORAGE_EVENT, result.toString());
    }

    private void storageWrite(byte[] payload) {
        String key = optString(payload, "key");
        String hex = optString(payload, "hex");
        android.util.Log.i("MindPalace", "storage write key=" + key + " hexLen=" + hex.length());
        JSONObject result = new JSONObject();
        try {
            storage.write(key, fromHex(hex));
            result.put("key", key);
            result.put("ok", true);
            android.util.Log.i("MindPalace", "storage write key=" + key + " -> ok");
        } catch (Exception error) {
            android.util.Log.e("MindPalace", "storage write failed key=" + key, error);
            emitEvent(EventIds.STORAGE_EVENT, StorageCrypto.jsonError(key));
            return;
        }
        emitEvent(EventIds.STORAGE_EVENT, result.toString());
    }

    private void storageDelete(byte[] payload) {
        String key = optString(payload, "key");
        android.util.Log.i("MindPalace", "storage delete key=" + key);
        try {
            storage.delete(key);
            JSONObject result = new JSONObject();
            result.put("key", key);
            result.put("ok", true);
            result.put("deleted", true);
            emitEvent(EventIds.STORAGE_EVENT, result.toString());
        } catch (Exception error) {
            android.util.Log.e("MindPalace", "storage delete failed key=" + key, error);
            emitEvent(EventIds.STORAGE_EVENT, StorageCrypto.jsonError(key));
        }
    }

    private void storageList() {
        android.util.Log.i("MindPalace", "storage list");
        try {
            org.json.JSONArray keys = new org.json.JSONArray();
            for (String key : storage.list()) {
                keys.put(key);
            }
            JSONObject result = new JSONObject();
            result.put("keys", keys);
            emitEvent(EventIds.STORAGE_EVENT, result.toString());
        } catch (Exception error) {
            android.util.Log.e("MindPalace", "storage list failed", error);
            emitEvent(EventIds.STORAGE_EVENT, StorageCrypto.jsonError(""));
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
        if (!nativeReady || hasAudioFocus) {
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

    public void onActivityResume() {
        requestAudioFocusIfIdle();
    }

    public void onWindowFocusChanged(boolean hasFocus) {
        if (!hasFocus) {
            return;
        }
        requestAudioFocusIfIdle();
        if (!hasAudioFocus) {
            activity.getWindow().getDecorView().postDelayed(() -> {
                if (activity.hasWindowFocus() && !hasAudioFocus) {
                    requestAudioFocusIfIdle();
                }
            }, 250L);
        }
    }

    private static void emitFocus(int code) {
        nativeOnEvent(EventIds.AUDIO_FOCUS, new byte[]{(byte) code});
    }

    private static String optString(byte[] payload, String key) {
        try {
            JSONObject json = new JSONObject(new String(payload, StandardCharsets.UTF_8));
            return json.optString(key, "");
        } catch (JSONException | NullPointerException error) {
            return "";
        }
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
