package com.mindpalace.m2;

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

    /** Held as Object so API < 33 never links against the platform class. */
    private Object backCallback;

    private AdBridge adBridge;
    private BillingBridge billingBridge;
    private GamesBridge gamesBridge;
    /** Null in base builds: the interface keeps the UMP SDK out of the APK. */
    private ConsentBridge consentBridge;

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
        nativeReady = true;
        ui.post(this::installBackHandler);
        FeatureRegistry.create(activity, this);
        installAudioFocusListener();
        requestAudioFocusIfIdle();
    }

    // Package-visible setters used by the generated FeatureRegistry.
    void setAdBridge(AdBridge bridge) {
        this.adBridge = bridge;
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
            case EventIds.AD_LOAD_INTERSTITIAL -> postAd(() -> adBridge.loadInterstitial(placement(payload)));
            case EventIds.AD_SHOW_INTERSTITIAL -> postAd(() -> adBridge.showInterstitial(placement(payload)));
            case EventIds.AD_LOAD_REWARDED -> postAd(() -> adBridge.loadRewarded(placement(payload)));
            case EventIds.AD_SHOW_REWARDED -> postAd(() -> adBridge.showRewarded(placement(payload)));
            case EventIds.AD_LOAD_BANNER -> postAd(() -> adBridge.loadBanner(placement(payload)));
            case EventIds.AD_SHOW_BANNER -> postAd(() -> adBridge.showBanner(placement(payload)));
            case EventIds.AD_HIDE_BANNER -> postAd(() -> adBridge.hideBanner());
            case EventIds.AD_DESTROY_BANNER -> postAd(() -> adBridge.destroyBanner());
            case EventIds.CONSENT_REQUEST -> postConsent(bridge -> bridge.request(this::emitConsent));
            case EventIds.CONSENT_STATUS -> postConsent(bridge -> bridge.status(this::emitConsent));
            case EventIds.CONSENT_PRIVACY_OPTIONS -> postConsent(bridge -> bridge.privacyOptions(this::emitConsent));
            case EventIds.BILLING_QUERY_PRODUCTS -> postBilling(() -> billingBridge.queryProducts(
                    optString(payload, "type"), optStringArray(payload, "ids")));
            case EventIds.BILLING_PURCHASE -> postBilling(() -> billingBridge.purchase(
                    optString(payload, "type"), optString(payload, "id")));
            case EventIds.BILLING_RESTORE -> postBilling(() -> billingBridge.restore());
            case EventIds.BILLING_ACKNOWLEDGE -> postBilling(() -> billingBridge.acknowledge(optString(payload, "token")));
            case EventIds.BILLING_CONSUME -> postBilling(() -> billingBridge.consume(optString(payload, "token")));
            case EventIds.GPGS_SIGN_IN -> postGames(() -> gamesBridge.signIn());
            case EventIds.GPGS_UNLOCK_ACHIEVEMENT -> postGames(() -> gamesBridge.unlockAchievement(optString(payload, "id")));
            case EventIds.GPGS_INCREMENT_ACHIEVEMENT -> postGames(() -> gamesBridge.incrementAchievement(
                    optString(payload, "id"), optInt(payload, "steps")));
            case EventIds.GPGS_SHOW_ACHIEVEMENTS -> postGames(() -> gamesBridge.showAchievements());
            case EventIds.GPGS_SUBMIT_SCORE -> postGames(() -> gamesBridge.submitScore(
                    optString(payload, "leaderboardId"), optLong(payload, "score")));
            case EventIds.GPGS_SHOW_LEADERBOARD -> postGames(() -> gamesBridge.showLeaderboard(optString(payload, "leaderboardId")));
            case EventIds.GPGS_SUBMIT_EVENT -> postGames(() -> gamesBridge.submitEvent(
                    optString(payload, "eventId"), optLong(payload, "amount")));
            case EventIds.GPGS_SNAPSHOT_OPEN -> postGames(() -> gamesBridge.snapshotOpen(
                    optString(payload, "name"), optBool(payload, "create")));
            case EventIds.GPGS_SNAPSHOT_READ -> postGames(() -> gamesBridge.snapshotRead(optString(payload, "name")));
            case EventIds.GPGS_SNAPSHOT_COMMIT -> postGames(() -> gamesBridge.snapshotCommit(
                    optString(payload, "name"), fromHex(optString(payload, "hex")),
                    optString(payload, "policy")));
            default -> android.util.Log.w("MindPalace", "dispatch: unknown id 0x" + Integer.toHexString(id));
        }
    }

    private void postAd(Runnable action) {
        AdBridge bridge = adBridge;
        if (bridge == null) {
            android.util.Log.w("MindPalace", "ad command dropped: no ad feature compiled in");
            return;
        }
        ui.post(() -> action.run());
    }

    /** One consent command; a base build logs and drops it. */
    private void postConsent(java.util.function.Consumer<ConsentBridge> command) {
        ConsentBridge bridge = consentBridge;
        if (bridge == null) {
            android.util.Log.w("MindPalace", "consent command dropped: no ad feature compiled in");
            return;
        }
        command.accept(bridge);
    }

    private void emitConsent(String json) {
        emitEvent(EventIds.CONSENT_EVENT, json);
    }

    private void postBilling(Runnable action) {
        BillingBridge bridge = billingBridge;
        if (bridge == null) {
            android.util.Log.w("MindPalace", "billing command dropped: billing-googleplay disabled");
            return;
        }
        ui.post(() -> action.run());
    }

    private void postGames(Runnable action) {
        GamesBridge bridge = gamesBridge;
        if (bridge == null) {
            android.util.Log.w("MindPalace", "games command dropped: play-games disabled");
            return;
        }
        ui.post(() -> action.run());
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
        android.util.Log.i("MindPalace", "haptic kind=" + payload[0]);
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

    // ------------------------------------------------------------------
    // Audio focus
    // ------------------------------------------------------------------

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

    /** Called from {@code MainActivity.onResume()}. */
    public void onActivityResume() {
        requestAudioFocusIfIdle();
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

    private static String placement(byte[] payload) {
        return optString(payload, "placement");
    }

    private static String optString(byte[] payload, String key) {
        try {
            JSONObject json = new JSONObject(new String(payload, StandardCharsets.UTF_8));
            return json.optString(key, "");
        } catch (JSONException | NullPointerException error) {
            return "";
        }
    }

    private static String[] optStringArray(byte[] payload, String key) {
        try {
            JSONObject json = new JSONObject(new String(payload, StandardCharsets.UTF_8));
            org.json.JSONArray array = json.optJSONArray(key);
            if (array == null) {
                return new String[0];
            }
            String[] out = new String[array.length()];
            for (int i = 0; i < array.length(); i++) {
                out[i] = array.optString(i, "");
            }
            return out;
        } catch (JSONException | NullPointerException error) {
            return new String[0];
        }
    }

    private static int optInt(byte[] payload, String key) {
        try {
            return new JSONObject(new String(payload, StandardCharsets.UTF_8)).optInt(key, 0);
        } catch (JSONException | NullPointerException error) {
            return 0;
        }
    }

    private static boolean optBool(byte[] payload, String key) {
        try {
            return new JSONObject(new String(payload, StandardCharsets.UTF_8)).optBoolean(key, false);
        } catch (JSONException | NullPointerException error) {
            return false;
        }
    }

    private static long optLong(byte[] payload, String key) {
        try {
            return new JSONObject(new String(payload, StandardCharsets.UTF_8)).optLong(key, 0L);
        } catch (JSONException | NullPointerException error) {
            return 0L;
        }
    }
}
