package com.mindpalace.m2;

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
 * The single JNI endpoint between {@code libm2_arcade.so} and the JVM.
 *
 * <p>Rust calls {@link #dispatch(int, byte[])} from the game thread only when
 * a command is queued; this class hops every command to the UI thread with
 * {@code runOnUiThread}/{@link Handler} because haptics, intents, toasts and
 * every monetization SDK require it. SDK and binder callbacks call
 * {@link #nativeOnEvent(int, byte[])}, which Rust registers via
 * {@code RegisterNatives} and pushes into a lock-free queue drained at tick
 * start — there is no polling loop.
 *
 * <p>This class never imports an SDK package directly: feature adapters are
 * injected by the Gradle-generated {@link FeatureRegistry}, so a disabled
 * feature cannot leak classes into the base APK.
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
    private volatile boolean activityResumed;
    private volatile boolean destroyed;

    /** Held as Object so API < 33 never links against the platform class. */
    private Object backCallback;

    private volatile AdBridge adBridge;
    private volatile BillingBridge billingBridge;
    private volatile GamesBridge gamesBridge;
    /** Null in base builds: the interface keeps the UMP SDK out of the APK. */
    private volatile ConsentBridge consentBridge;

    public EngineShim(Activity activity) {
        this.activity = activity;
        this.storage = new StorageCrypto(activity);
    }

    // ------------------------------------------------------------------
    // Native entry points
    // ------------------------------------------------------------------

    /** Registered from Rust via {@code RegisterNatives} in android_on_create. */
    static native void nativeOnEvent(int id, byte[] payload);

    /** Emit one event to the native queue. Called by adapters on SDK threads. */
    static void emitEvent(int id, String json) {
        nativeOnEvent(id, json.getBytes(StandardCharsets.UTF_8));
    }

    /** Called by Rust once the dispatch/nativeOnEvent handles are cached. */
    public void onNativeReady() {
        ui.post(() -> {
            if (destroyed || nativeReady) return;
            installBackHandler();
            FeatureRegistry.create(activity, this);
            installAudioFocusListener();
            nativeReady = true;
            requestAudioFocusIfIdle();
        });
    }

    // Package-visible setters used by the generated FeatureRegistry.
    void setAdBridge(AdBridge bridge) {
        this.adBridge = bridge;
        if (activityResumed && bridge != null) activity.runOnUiThread(bridge::onHostResume);
    }

    void setBillingBridge(BillingBridge bridge) {
        this.billingBridge = bridge;
    }

    void setGamesBridge(GamesBridge bridge) {
        this.gamesBridge = bridge;
    }

    void setConsentBridge(ConsentBridge bridge) {
        this.consentBridge = bridge;
    }

    // ------------------------------------------------------------------
    // Command dispatch (game thread -> UI thread)
    // ------------------------------------------------------------------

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
    public synchronized void onDestroy() {
        if (destroyed) return;
        destroyed = true;
        if (Build.VERSION.SDK_INT >= 33 && backCallback != null) {
            activity.getOnBackInvokedDispatcher()
                    .unregisterOnBackInvokedCallback((OnBackInvokedCallback) backCallback);
            backCallback = null;
        }
        // An ad view left in the decor tree keeps the Activity alive; the
        // feature adapter owns the view, so tear it down through the bridge.
        AdBridge bridge = adBridge;
        adBridge = null;
        if (bridge != null) {
            try {
                bridge.destroy();
            } catch (RuntimeException error) {
                android.util.Log.w("MindPalace", "ad cleanup failed", error);
            }
        }
        BillingBridge billing = billingBridge;
        billingBridge = null;
        if (billing != null) {
            try { billing.destroy(); }
            catch (RuntimeException error) { android.util.Log.w("MindPalace", "billing cleanup failed", error); }
        }
        GamesBridge games = gamesBridge;
        gamesBridge = null;
        if (games != null) {
            try { games.destroy(); }
            catch (RuntimeException error) { android.util.Log.w("MindPalace", "games cleanup failed", error); }
        }
        ConsentBridge consent = consentBridge;
        consentBridge = null;
        if (consent != null) {
            try { consent.destroy(); }
            catch (RuntimeException error) { android.util.Log.w("MindPalace", "consent cleanup failed", error); }
        }
        releaseAudioFocus();
        storageExecutor.shutdown();
    }

    /** Wire entry point invoked from Rust: {@code EngineShim.dispatch(I[B)V}. */
    public void dispatch(int id, byte[] payload) {
        if (destroyed) return;
        switch (id) {
            case EventIds.HAPTIC -> ui.post(() -> performHaptic(payload));
            case EventIds.HAPTIC_PRIMITIVE -> ui.post(() -> performHapticPrimitive(payload));
            case EventIds.OPEN_URL -> ui.post(() -> openUrl(payload));
            case EventIds.TOAST -> ui.post(() -> toast(payload));
            case EventIds.EXIT_TO_HOME -> ui.post(() -> activity.moveTaskToBack(true));
            case EventIds.FINISH_ACTIVITY -> ui.post(activity::finish);
            case EventIds.STORAGE_READ -> postStorage(false, payload, () -> storageRead(payloadObject(payload)));
            case EventIds.STORAGE_WRITE -> postStorage(false, payload, () -> storageWrite(payloadObject(payload)));
            case EventIds.STORAGE_DELETE -> postStorage(false, payload, () -> storageDelete(payloadObject(payload)));
            case EventIds.STORAGE_LIST -> postStorage(true, payload, this::storageList);
            case EventIds.STORAGE_FLUSH -> postStorage(false, payload, () ->
                    emitStorage("{\"flushed\":true}"));
            case EventIds.AD_LOAD_INTERSTITIAL -> postAd("interstitial", placement(payloadObject(payload)), true, () -> adBridge.loadInterstitial(placement(payloadObject(payload))));
            case EventIds.AD_SHOW_INTERSTITIAL -> postAd("interstitial", placement(payloadObject(payload)), false, () -> adBridge.showInterstitial(placement(payloadObject(payload))));
            case EventIds.AD_LOAD_REWARDED -> postAd("rewarded", placement(payloadObject(payload)), true, () -> adBridge.loadRewarded(placement(payloadObject(payload))));
            case EventIds.AD_SHOW_REWARDED -> postAd("rewarded", placement(payloadObject(payload)), false, () -> adBridge.showRewarded(placement(payloadObject(payload))));
            case EventIds.AD_LOAD_BANNER -> postAd("banner", placement(payloadObject(payload)), true, () -> adBridge.loadBanner(placement(payloadObject(payload))));
            case EventIds.AD_SHOW_BANNER -> postAd("banner", placement(payloadObject(payload)), false, () -> adBridge.showBanner(placement(payloadObject(payload))));
            case EventIds.AD_HIDE_BANNER -> postAd("banner", placement(payloadObject(payload)), false, () -> adBridge.hideBanner());
            case EventIds.AD_DESTROY_BANNER -> postAd("banner", placement(payloadObject(payload)), false, () -> adBridge.destroyBanner());
            case EventIds.AD_LOAD_APP_OPEN -> postAd("app_open", placement(payloadObject(payload)), true, () -> adBridge.loadAppOpen(placement(payloadObject(payload))));
            case EventIds.AD_SHOW_APP_OPEN -> postAd("app_open", placement(payloadObject(payload)), false, () -> adBridge.showAppOpen(placement(payloadObject(payload))));
            case EventIds.AD_LOAD_REWARDED_INTERSTITIAL -> postAd("rewarded_interstitial", placement(payloadObject(payload)), true, () -> adBridge.loadRewardedInterstitial(placement(payloadObject(payload))));
            case EventIds.AD_SHOW_REWARDED_INTERSTITIAL -> postAd("rewarded_interstitial", placement(payloadObject(payload)), false, () -> adBridge.showRewardedInterstitial(placement(payloadObject(payload))));
            case EventIds.AD_LOAD_NATIVE -> postAd("native", placement(payloadObject(payload)), true, () -> adBridge.loadNative(placement(payloadObject(payload))));
            case EventIds.AD_SHOW_NATIVE -> postAd("native", placement(payloadObject(payload)), false, () -> {
                JSONObject json = payloadObject(payload);
                org.json.JSONArray array = json == null ? null : json.optJSONArray("rect");
                int[] rect = new int[4];
                if (array != null && array.length() == 4) {
                    for (int i = 0; i < 4; i++) rect[i] = array.optInt(i, 0);
                }
                adBridge.showNative(placement(json), rect, optBool(json, "dark"));
            });
            case EventIds.AD_HIDE_NATIVE -> postAd("native", placement(payloadObject(payload)), false, () -> adBridge.hideNative());
            case EventIds.CONSENT_REQUEST -> postConsent(bridge -> bridge.request(this::emitConsent));
            case EventIds.CONSENT_STATUS -> postConsent(bridge -> bridge.status(this::emitConsent));
            case EventIds.CONSENT_PRIVACY_OPTIONS -> postConsent(bridge -> bridge.privacyOptions(this::emitConsent));
            case EventIds.BILLING_QUERY_PRODUCTS -> postBilling(() -> {
                JSONObject json = payloadObject(payload);
                billingBridge.queryProducts(optString(json, "type"), optStringArray(json, "ids"));
            });
            case EventIds.BILLING_PURCHASE -> postBilling(() -> {
                JSONObject json = payloadObject(payload);
                billingBridge.purchase(optString(json, "type"), optString(json, "id"));
            });
            case EventIds.BILLING_RESTORE -> postBilling(() -> billingBridge.restore());
            case EventIds.BILLING_ACKNOWLEDGE -> postBilling(() -> billingBridge.acknowledge(optString(payloadObject(payload), "token")));
            case EventIds.BILLING_CONSUME -> postBilling(() -> billingBridge.consume(optString(payloadObject(payload), "token")));
            case EventIds.GPGS_SIGN_IN -> postGames(() -> gamesBridge.signIn());
            case EventIds.GPGS_UNLOCK_ACHIEVEMENT -> postGames(() -> gamesBridge.unlockAchievement(optString(payloadObject(payload), "id")));
            case EventIds.GPGS_INCREMENT_ACHIEVEMENT -> postGames(() -> {
                JSONObject json = payloadObject(payload);
                gamesBridge.incrementAchievement(optString(json, "id"), optInt(json, "steps"));
            });
            case EventIds.GPGS_SHOW_ACHIEVEMENTS -> postGames(() -> gamesBridge.showAchievements());
            case EventIds.GPGS_SUBMIT_SCORE -> postGames(() -> {
                JSONObject json = payloadObject(payload);
                gamesBridge.submitScore(optString(json, "leaderboardId"), optLong(json, "score"));
            });
            case EventIds.GPGS_SHOW_LEADERBOARD -> postGames(() -> gamesBridge.showLeaderboard(optString(payloadObject(payload), "leaderboardId")));
            case EventIds.GPGS_SUBMIT_EVENT -> postGames(() -> {
                JSONObject json = payloadObject(payload);
                gamesBridge.submitEvent(optString(json, "eventId"), optLong(json, "amount"));
            });
            case EventIds.GPGS_SNAPSHOT_OPEN -> postGames(() -> {
                JSONObject json = payloadObject(payload);
                gamesBridge.snapshotOpen(optString(json, "name"), optBool(json, "create"));
            });
            case EventIds.GPGS_SNAPSHOT_READ -> postGames(() -> gamesBridge.snapshotRead(optString(payloadObject(payload), "name")));
            case EventIds.GPGS_SNAPSHOT_COMMIT -> postGames(() -> {
                JSONObject json = payloadObject(payload);
                gamesBridge.snapshotCommit(optString(json, "name"), fromHex(optString(json, "hex")),
                        optionalString(json, "policy"));
            });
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
        synchronized (this) {
            if (!destroyed) nativeOnEvent(EventIds.STORAGE_EVENT, bytes);
        }
    }

    private void postStorage(boolean list, byte[] payload, Runnable action) {
        try {
            storageExecutor.execute(action);
        } catch (RejectedExecutionException stopped) {
            emitStorage(list ? "{\"error\":\"list_failed\"}"
                    : StorageCrypto.jsonError(requiredString(payloadObject(payload), "key"), stopped));
        }
    }

    private void postAd(String kind, String placement, boolean loading, Runnable action) {
        ui.post(() -> {
            AdBridge bridge = adBridge;
            if (destroyed || bridge == null) return;
            try {
                action.run();
            } catch (RuntimeException error) {
                android.util.Log.e("MindPalace", "Ad command failed", error);
                if (loading && bridge.failLoad(kind)) return;
                emitEvent("banner".equals(kind) ? EventIds.BANNER_EVENT : EventIds.AD_EVENT,
                        "{\"event\":\"failed\",\"kind\":\"" + kind + "\",\"placement\":"
                                + JSONObject.quote(placement) + ",\"reason\":\"sdk_exception\",\"detail\":\"sdk_exception\"}");
            }
        });
    }

    /** One consent command; a base build logs and drops it. */
    private void postConsent(java.util.function.Consumer<ConsentBridge> command) {
        ui.post(() -> {
            ConsentBridge bridge = consentBridge;
            if (destroyed || bridge == null) return;
            try {
                command.accept(bridge);
            } catch (RuntimeException error) {
                android.util.Log.e("MindPalace", "Consent command failed", error);
                emitEvent(EventIds.CONSENT_EVENT, "{\"status\":\"unknown\",\"error\":\"sdk_exception\",\"canRequestAds\":false}");
            }
        });
    }

    private void emitConsent(String json) {
        emitEvent(EventIds.CONSENT_EVENT, json);
    }

    private void postBilling(Runnable action) {
        ui.post(() -> {
            BillingBridge bridge = billingBridge;
            if (destroyed || bridge == null) return;
            try {
                action.run();
            } catch (RuntimeException error) {
                android.util.Log.e("MindPalace", "Billing command failed", error);
                emitEvent(EventIds.BILLING_RESULT, "{\"event\":\"billing_error\",\"responseCode\":6,\"detail\":\"sdk_exception\"}");
            }
        });
    }

    private void postGames(Runnable action) {
        ui.post(() -> {
            GamesBridge bridge = gamesBridge;
            if (destroyed || bridge == null) return;
            try {
                action.run();
            } catch (RuntimeException error) {
                android.util.Log.e("MindPalace", "Games command failed", error);
                emitEvent(EventIds.GPGS_OP_RESULT, "{\"ok\":false,\"error\":\"sdk_exception\"}");
            }
        });
    }

    /** Called from {@code MainActivity.onBackPressed()}. */
    public void onBackPressed() {
        emitEvent(EventIds.BACK_PRESS, "");
    }

    // ------------------------------------------------------------------
    // Core commands
    // ------------------------------------------------------------------

    private void performHaptic(byte[] payload) {
        if (payload == null || payload.length == 0) {
            return;
        }
        int constant;
        switch (payload[0]) {
            case 0 -> constant = HapticFeedbackConstants.CLOCK_TICK;      // Light
            case 1 -> constant = HapticFeedbackConstants.KEYBOARD_TAP;    // Medium
            case 2 -> constant = HapticFeedbackConstants.LONG_PRESS;      // Heavy
            default -> constant = HapticFeedbackConstants.VIRTUAL_KEY;    // Selection
        }
        activity.getWindow().getDecorView().performHapticFeedback(constant);
        android.util.Log.w("MindPalace", "haptic kind=" + payload[0]);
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
        vibrator.vibrate(VibrationEffect.createOneShot(millis, amplitude));
    }

    private void openUrl(byte[] payload) {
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
            android.util.Log.w("MindPalace", "openUrl failed: " + url, error);
        }
    }

    private void toast(byte[] payload) {
        Toast.makeText(activity, new String(payload, StandardCharsets.UTF_8), Toast.LENGTH_SHORT).show();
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
        android.util.Log.i("MindPalace", "storage read key=" + key);
        JSONObject result = new JSONObject();
        try {
            byte[] value = storage.read(key);
            result.put("key", key);
            if (value == null) {
                result.put("missing", true);
                android.util.Log.i("MindPalace", "storage read key=" + key + " -> missing");
            } else if (!storageValueFits(key, value.length)) {
                result.put("error", "io").put("detail", "payload_too_large");
            } else {
                result.put("hex", toHex(value));
                android.util.Log.i("MindPalace",
                        "storage read key=" + key + " -> " + value.length + " bytes");
            }
        } catch (Exception error) {
            // Never fail silently: distinguish storage I/O from corrupt data.
            android.util.Log.e("MindPalace", "storage read failed key=" + key, error);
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
            android.util.Log.e("MindPalace", "storage write: malformed hex for key=" + key, error);
            emitBadPayload("write", key);
            return;
        }
        android.util.Log.i("MindPalace", "storage write key=" + key + " hexLen=" + hex.length());
        JSONObject result = new JSONObject();
        try {
            storage.write(key, value);
            result.put("key", key);
            result.put("ok", true);
            android.util.Log.i("MindPalace", "storage write key=" + key + " -> ok");
        } catch (Exception error) {
            android.util.Log.e("MindPalace", "storage write failed key=" + key, error);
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
        android.util.Log.i("MindPalace", "storage delete key=" + key);
        try {
            storage.delete(key);
            JSONObject result = new JSONObject();
            result.put("key", key);
            result.put("ok", true);
            result.put("deleted", true);
            emitStorage(result.toString());
        } catch (Exception error) {
            android.util.Log.e("MindPalace", "storage delete failed key=" + key, error);
            emitStorage(StorageCrypto.jsonError(key, error));
        }
    }

    /** A rejected storage command must never look like a successful write. */
    private void emitBadPayload(String operation, String key) {
        android.util.Log.e("MindPalace", "storage " + operation + ": bad payload"
                + (key == null ? "" : " (key=" + key + ")"));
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
        android.util.Log.i("MindPalace", "storage list");
        try {
            org.json.JSONArray keys = new org.json.JSONArray();
            for (String key : storage.list()) {
                keys.put(key);
            }
            JSONObject result = new JSONObject();
            result.put("keys", keys);
            emitStorage(result.toString());
        } catch (Exception error) {
            android.util.Log.e("MindPalace", "storage list failed", error);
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

    // ------------------------------------------------------------------
    // Audio focus
    // ------------------------------------------------------------------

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

    /**
     * Requests audio focus when native-ready and not already holding it.
     *
     * <p>Never steals focus from media that is currently playing: if
     * {@link AudioManager#isMusicActive()} is true (YouTube/Spotify owns the
     * output), this leaves {@code hasAudioFocus} false and emits LOSS so Rust
     * keeps AAudio paused. Runs on the UI thread via {@link #onNativeReady()},
     * {@link #onActivityResume()} and {@link #onWindowFocusChanged(boolean)}.
     */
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

    /** Called from {@code MainActivity.onResume()}. */
    public void onActivityResume() {
        activityResumed = true;
        requestAudioFocusIfIdle();
        AdBridge bridge = adBridge;
        if (bridge != null) activity.runOnUiThread(bridge::onHostResume);
    }

    /** Prevent foreground-only ads from showing while the host is paused. */
    public void onActivityPause() {
        activityResumed = false;
        hasAudioFocus = false;
        if (audioManager != null && focusRequest != null) audioManager.abandonAudioFocusRequest(focusRequest);
        if (nativeReady && !destroyed) emitFocus(EventIds.FOCUS_LOSS);
        AdBridge bridge = adBridge;
        if (bridge != null) activity.runOnUiThread(bridge::onHostPause);
    }

    /**
     * Called from {@code MainActivity.onWindowFocusChanged(boolean)}.
     *
     * <p>YouTube tears down its audio track asynchronously after the shade's
     * Pause tap, so a single 250 ms re-check catches the window where the game
     * has window focus again but media has not fully stopped yet. Focus is
     * never requested while {@link AudioManager#isMusicActive()} is still true.
     */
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

    /** Abandons the audio focus request; called from MainActivity.onDestroy. */
    public void releaseAudioFocus() {
        hasAudioFocus = false;
        nativeReady = false;
        if (audioManager != null && focusRequest != null) {
            audioManager.abandonAudioFocusRequest(focusRequest);
        }
        focusRequest = null;
    }

    // ------------------------------------------------------------------
    // Payload helpers (small JSON for infrequent SDK calls)
    // ------------------------------------------------------------------

    private static String placement(JSONObject json) {
        return optString(json, "placement");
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

    private static String optionalString(JSONObject json, String key) {
        return json == null || !json.has(key) || json.isNull(key) ? null : optString(json, key);
    }

    private static String[] optStringArray(JSONObject json, String key) {
        if (json == null) {
            return new String[0];
        }
        org.json.JSONArray array = json.optJSONArray(key);
        if (array == null) {
            return new String[0];
        }
        String[] out = new String[array.length()];
        for (int i = 0; i < array.length(); i++) {
            out[i] = array.optString(i, "");
        }
        return out;
    }

    private static int optInt(JSONObject json, String key) {
        return json == null ? 0 : json.optInt(key, 0);
    }

    private static boolean optBool(JSONObject json, String key) {
        return json != null && json.optBoolean(key, false);
    }

    private static long optLong(JSONObject json, String key) {
        return json == null ? 0L : json.optLong(key, 0L);
    }
}
