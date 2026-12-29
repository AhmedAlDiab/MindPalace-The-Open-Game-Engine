/// Compiled Java driver scenarios executed against the real template `.java` files.
pub fn write_drivers(src_root: &std::path::Path) {
    let content = r#"package mp.harness;
import android.app.Activity;
import com.android.billingclient.api.*;
import com.google.android.gms.games.*;
import com.google.android.gms.games.snapshot.Snapshot;
import com.google.android.gms.tasks.Task;
import java.nio.charset.StandardCharsets;
import java.util.List;

public final class Drivers {
    private static void check(boolean cond, String msg) {
        if (!cond) throw new AssertionError(msg);
    }

    public static void main(String[] args) throws Exception {
        String name = args.length > 0 ? args[0] : "";
        switch (name) {
            case "shim_teardown_and_ready" -> shimTeardownAndReady();
            case "billing_lifecycle_and_redaction" -> billingLifecycleAndRedaction();
            case "playgames_responses_and_limits" -> playGamesResponsesAndLimits();
            case "ads_teardown_and_rewards" -> adsTeardownAndRewards();
            case "screenshot_save_and_share" -> screenshotSaveAndShare();
            case "clipboard_and_ime_bridge" -> clipboardAndImeBridge();
            case "ad_mismatch_and_billing_concurrency" -> adMismatchAndBillingConcurrency();
            case "cold_launch_insets" -> coldLaunchInsets();
            case "storage_crypto_null_key_recovery" -> storageCryptoNullKeyRecovery();
            default -> throw new IllegalArgumentException("unknown scenario: " + name);
        }
    }

    private static EngineShim readyShim(Activity activity) {
        TestSink.clear();
        FeatureRegistry.created = false;
        EngineShim shim = new EngineShim(activity);
        shim.emitEvent(EventIds.BACK_PRESS, "");
        check(TestSink.events.isEmpty(), "must not emit before onNativeReady");
        shim.onNativeReady(1L);
        check(FeatureRegistry.created, "FeatureRegistry.create must run onNativeReady");
        TestSink.events.clear();
        return shim;
    }

    private static void shimTeardownAndReady() throws Exception {
        Activity activity = new Activity();
        EngineShim shim = readyShim(activity);
        shim.emitEvent(EventIds.BACK_PRESS, "");
        check(TestSink.events.size() == 1, "emitEvent must work while ready");

        shim.dispatch(EventIds.STORAGE_FLUSH, "{}".getBytes(StandardCharsets.UTF_8));
        Thread.sleep(50);
        check(TestSink.events.stream().anyMatch(e -> e.id == EventIds.STORAGE_EVENT && e.text.contains("flushed")),
                "storage flush must emit");

        shim.onDestroy();
        int countAfterDestroy = TestSink.events.size();
        shim.emitEvent(EventIds.BACK_PRESS, "");
        shim.onActivityPause();
        shim.dispatch(EventIds.STORAGE_READ, "{\"key\":\"k1\"}".getBytes(StandardCharsets.UTF_8));
        shim.dispatch(EventIds.TOAST, "hi".getBytes(StandardCharsets.UTF_8));
        shim.dispatch(EventIds.OPEN_URL, "https://example.com".getBytes(StandardCharsets.UTF_8));
        check(TestSink.events.size() == countAfterDestroy, "post-destroy emits must be suppressed");
    }

    private static void billingLifecycleAndRedaction() {
        Activity activity = new Activity();
        EngineShim shim = readyShim(activity);
        BillingClient.endCalled = false;
        BillingClient.nextQueryCode = 0;
        BillingClient.nextProducts = List.of(new ProductDetails());
        BillingAdapter billing = new BillingAdapter(activity, shim);
        check(TestSink.events.stream().anyMatch(e -> e.id == EventIds.BILLING_RESULT && e.text.contains("billing_setup")),
                "billing setup must emit");

        billing.queryProducts("inapp", new String[]{"coins"});
        BillingClient.nextQueryCode = BillingClient.BillingResponseCode.ERROR;
        BillingClient.nextProducts = List.of();
        billing.queryProducts("inapp", new String[]{"coins"});
        TestSink.events.clear();
        billing.purchase("inapp", "coins");
        check(TestSink.events.stream().noneMatch(e -> e.text.contains("not queried")),
                "failed re-query must preserve cached ProductOffer");

        TestSink.events.clear();
        billing.queryProducts("inapp", new String[0]);
        billing.purchase("inapp", "");
        billing.acknowledge("");
        billing.consume("  ");
        check(TestSink.events.size() == 4, "empty args must emit 4 DEVELOPER_ERROR replies");
        for (TestSink.Event ev : TestSink.events) {
            check(ev.text.contains("\"responseCode\":5"), "expected DEVELOPER_ERROR: " + ev.text);
        }

        TestSink.events.clear();
        BillingResult ok = new BillingResult();
        ok.code = 0; ok.debug = "purchased_ok";
        BillingClient.lastPurchasesListener.onPurchasesUpdated(ok, List.of(new Purchase()));
        check(TestSink.events.stream().anyMatch(e -> e.text.contains("purchased_ok")),
                "purchases_updated must include detail");
        for (String logLine : TestSink.logs) {
            check(!logLine.contains("tok_secret_123"), "purchaseToken leaked to Log: " + logLine);
        }

        billing.destroy();
        check(BillingClient.endCalled, "destroy must call endConnection");
        int before = TestSink.events.size();
        BillingClient.lastPurchasesListener.onPurchasesUpdated(ok, List.of(new Purchase()));
        check(TestSink.events.size() == before, "destroyed billing adapter must suppress callbacks");
    }

    private static void playGamesResponsesAndLimits() {
        Activity activity = new Activity();
        EngineShim shim = readyShim(activity);
        PlayGamesAdapter gpgs = new PlayGamesAdapter(activity, shim);

        GamesSignInClient.nextSignIn = null;
        gpgs.signIn();
        check(TestSink.events.stream().anyMatch(e -> e.id == EventIds.GPGS_AUTH_RESULT && e.text.contains("\"signedIn\":true")),
                "signIn success must emit");

        Task<AuthenticationResult> canceled = new Task<>();
        canceled.successful = false;
        canceled.canceled = true;
        GamesSignInClient.nextSignIn = canceled;
        TestSink.events.clear();
        gpgs.signIn();
        check(TestSink.events.stream().anyMatch(e -> e.text.contains("\"error\":\"canceled\"")),
                "canceled signIn must report canceled, never null");
        GamesSignInClient.nextSignIn = null;

        TestSink.events.clear();
        gpgs.incrementAchievement("ach", 0);
        gpgs.snapshotCommit("save1", null, null);
        gpgs.snapshotCommit("save1", new byte[]{1}, "manual");
        check(TestSink.events.size() == 3, "invalid inputs must emit 3 errors");
        check(TestSink.events.get(0).text.contains("invalid_steps"), "steps<=0");
        check(TestSink.events.get(1).text.contains("invalid_value"), "null value");
        check(TestSink.events.get(2).text.contains("manual_conflict_resolution_unsupported"), "manual policy");
        check(SnapshotsClient.lastPolicy == -999, "manual policy must reject before open");

        SnapshotsClient.lastPolicy = -999;
        gpgs.snapshotCommit("save1", new byte[]{1}, "longest_playtime");
        check(SnapshotsClient.lastPolicy == SnapshotsClient.RESOLUTION_POLICY_LONGEST_PLAYTIME, "longest_playtime policy");

        Task<SnapshotsClient.DataOrConflict<Snapshot>> conflictTask = new Task<>();
        SnapshotsClient.DataOrConflict<Snapshot> dc = new SnapshotsClient.DataOrConflict<>();
        dc.conflict = true;
        dc.conflictObj = new SnapshotsClient.Conflict<>();
        conflictTask.result = dc;
        SnapshotsClient.nextOpen = conflictTask;
        TestSink.events.clear();
        gpgs.snapshotRead("save1");
        SnapshotsClient.nextOpen = null;
        check(dc.conflictObj.snapshot.closed && dc.conflictObj.conflicting.closed,
                "conflict must close both snapshot handles");
        check(TestSink.events.stream().anyMatch(e -> e.text.contains("\"conflict\":true")), "conflict json");

        activity.finishing = true;
        TestSink.events.clear();
        gpgs.showAchievements();
        check(TestSink.events.stream().anyMatch(e -> e.text.contains("activity_unavailable")),
                "finishing activity must reject launchIntent");
    }

    private static void adsTeardownAndRewards() {
        Activity activity = new Activity();
        EngineShim shim = readyShim(activity);
        AdLifecycle lifecycle = new AdLifecycle(shim);
        check(lifecycle.beginLoad("rewarded", "home"), "first load accepted");
        check(!lifecycle.beginLoad("rewarded", "home"), "duplicate load rejected");
        check(lifecycle.cancelLoad("rewarded", "sdk_exception"), "cancelLoad releases pending");
        check(lifecycle.beginLoad("rewarded", "home"), "load accepted after cancel");

        AdMobAdapter admob = new AdMobAdapter(activity, shim);
        TestSink.events.clear();
        admob.loadBanner("banner_unit");
        com.google.android.gms.ads.AdView.lastListener.onAdFailedToLoad(new com.google.android.gms.ads.LoadAdError());
        check(TestSink.events.stream().anyMatch(e -> e.id == EventIds.BANNER_EVENT && e.text.contains("\"load_error\"")),
                "AdMob banner failure must emit load_error");
        check(TestSink.events.stream().noneMatch(e -> e.id == EventIds.BANNER_EVENT && e.text.contains("\"hidden\"")),
                "AdMob banner failure must not emit hidden");
        admob.destroy();
        LevelPlayAdapter lp = new LevelPlayAdapter(activity, shim);
        TestSink.events.clear();
        lp.loadBanner("banner_unit");
        com.unity3d.mediation.banner.LevelPlayBannerAdView.lastListener.onAdLoadFailed(new com.unity3d.mediation.LevelPlayAdError());
        check(TestSink.events.stream().anyMatch(e -> e.id == EventIds.BANNER_EVENT && e.text.contains("\"load_error\"")),
                "LevelPlay banner failure must emit load_error");
        check(TestSink.events.stream().noneMatch(e -> e.id == EventIds.BANNER_EVENT && e.text.contains("\"hidden\"")),
                "LevelPlay banner failure must not emit hidden");
        lp.hideNative();
        lp.destroy();
        int before = TestSink.events.size();
        lp.loadAppOpen("home");
        check(TestSink.events.size() == before, "destroyed LevelPlayAdapter must suppress unsupported events");

        // EG-06: missing AdMob APPLICATION_ID skips UMP cleanly without emitting error/status.
        int beforeConsentSkip = TestSink.events.size();
        ConsentAdapter consent = new ConsentAdapter(activity);
        consent.request(s -> shim.emitEvent(EventIds.CONSENT_EVENT, s));
        check(TestSink.events.size() == beforeConsentSkip,
                "consent request without APPLICATION_ID must skip cleanly");
        activity.packageManager.applicationInfo.metaData.putString(
                "com.google.android.gms.ads.APPLICATION_ID", "ca-app-pub-1234~5678");
        consent.request(s -> shim.emitEvent(EventIds.CONSENT_EVENT, s));
        check(TestSink.events.stream().anyMatch(e -> e.id == EventIds.CONSENT_EVENT && e.text.contains("\"canRequestAds\":true")),
                "consent request must emit");
        consent.destroy();

        // EG-08: ERM fallback when areAllPrimitivesSupported returns false on API >= 30.
        android.os.VibrationEffect.resetCounters();
        android.os.Vibrator.primitivesSupported = false;
        android.os.Vibrator.areAllPrimitivesSupportedCalls = 0;
        shim.dispatch(EventIds.HAPTIC_PRIMITIVE, new byte[]{1, (byte) 180});
        check(android.os.Vibrator.areAllPrimitivesSupportedCalls > 0,
                "must check areAllPrimitivesSupported on API >= 30");
        check(android.os.VibrationEffect.oneShotCalls > 0,
                "must fall back to createOneShot when primitive unsupported");
        android.os.Vibrator.primitivesSupported = true;
    }

    private static void screenshotSaveAndShare() throws Exception {
        Activity activity = new Activity();
        EngineShim shim = readyShim(activity);
        android.content.ContentResolver.clear();
        android.graphics.Bitmap.lastPixels = null;
        android.graphics.Bitmap.lastRecycled = false;
        androidx.core.content.FileProvider.lastAuthority = null;
        activity.lastStartedIntent = null;

        java.io.File dir = new java.io.File(activity.getCacheDir(), "screenshots");
        dir.mkdirs();
        java.io.File raw = new java.io.File(dir, "frame.rgba");
        // Asymmetric red pixel [R=255, G=0, B=0, A=255] verifies RGBA byte order without R/B swap.
        byte[] red = new byte[] { (byte) 0xFF, 0x00, 0x00, (byte) 0xFF };
        java.nio.file.Files.write(raw.toPath(), red);

        String req = "{\"file\":\"" + raw.getAbsolutePath().replace("\\", "\\\\")
                + "\",\"width\":1,\"height\":1,\"label\":\"Boss/../Win!\",\"action\":\"save_and_share\"}";
        shim.dispatch(EventIds.SCREENSHOT_HANDLE, req.getBytes(StandardCharsets.UTF_8));
        Thread.sleep(100);

        check(!raw.exists(), "raw .rgba temp file must be deleted");
        check(android.graphics.Bitmap.lastPixels != null
                        && (android.graphics.Bitmap.lastPixels[0] & 0xFF) == 255
                        && (android.graphics.Bitmap.lastPixels[1] & 0xFF) == 0
                        && (android.graphics.Bitmap.lastPixels[2] & 0xFF) == 0
                        && (android.graphics.Bitmap.lastPixels[3] & 0xFF) == 255,
                "Bitmap.copyPixelsFromBuffer must preserve RGBA channel order [255,0,0,255]");
        check(android.graphics.Bitmap.lastRecycled, "Bitmap must be recycled");
        check(android.content.ContentResolver.inserts.size() == 1, "MediaStore insert expected");
        check(android.content.ContentResolver.updates.size() == 1, "MediaStore IS_PENDING=0 update expected");
        check("mp.harness.fileprovider".equals(androidx.core.content.FileProvider.lastAuthority),
                "FileProvider authority mismatch: " + androidx.core.content.FileProvider.lastAuthority);
        check(activity.lastStartedIntent != null, "share chooser must be launched");
        android.content.Intent target = (android.content.Intent) activity.lastStartedIntent.extras.get("target");
        check(target != null && android.content.Intent.ACTION_SEND.equals(target.action)
                        && "image/png".equals(target.type)
                        && (target.flags & android.content.Intent.FLAG_GRANT_READ_URI_PERMISSION) != 0,
                "share target intent missing ACTION_SEND / image/png / read grant");
        check(TestSink.events.stream().anyMatch(e -> e.id == EventIds.SCREENSHOT_RESULT
                        && e.text.contains("\"ok\":true") && e.text.contains("\"label\":\"Boss_Win\"")),
                "expected ok SCREENSHOT_RESULT with sanitized label: " + TestSink.events);

        // Path traversal outside app storage must be rejected without deleting the file.
        java.io.File outside = new java.io.File(System.getProperty("java.io.tmpdir"), "mp-evil-escape.rgba");
        java.nio.file.Files.write(outside.toPath(), red);
        TestSink.events.clear();
        String badReq = "{\"file\":\"" + outside.getAbsolutePath().replace("\\", "\\\\")
                + "\",\"width\":1,\"height\":1,\"label\":\"evil\",\"action\":\"save\"}";
        shim.dispatch(EventIds.SCREENSHOT_HANDLE, badReq.getBytes(StandardCharsets.UTF_8));
        Thread.sleep(100);
        check(TestSink.events.stream().anyMatch(e -> e.id == EventIds.SCREENSHOT_RESULT
                        && e.text.contains("path_outside_app_storage")),
                "path traversal must emit path_outside_app_storage");
        check(outside.exists(), "rejected path outside app storage must NOT be deleted");
        outside.delete();

        // Oversized frame exceeding 48 MiB must fail closed with invalid_dimensions.
        java.io.File big = new java.io.File(dir, "big.rgba");
        java.nio.file.Files.write(big.toPath(), red);
        TestSink.events.clear();
        String bigReq = "{\"file\":\"" + big.getAbsolutePath().replace("\\", "\\\\")
                + "\",\"width\":4096,\"height\":4096,\"label\":\"big\",\"action\":\"save\"}";
        shim.dispatch(EventIds.SCREENSHOT_HANDLE, bigReq.getBytes(StandardCharsets.UTF_8));
        Thread.sleep(100);
        check(TestSink.events.stream().anyMatch(e -> e.id == EventIds.SCREENSHOT_RESULT
                        && e.text.contains("invalid_dimensions")),
                "frame exceeding 48 MiB must emit invalid_dimensions: " + TestSink.events);
        check(!big.exists(), "owned oversized capture temp file should be cleaned up");
        if (androidx.core.content.FileProvider.lastFile != null) {
            androidx.core.content.FileProvider.lastFile.delete();
        }
        shim.onDestroy();
    }

    private static void clipboardAndImeBridge() {
        Activity activity = new Activity();
        EngineShim shim = readyShim(activity);
        String secret = "TOP_SECRET_CLIP_TOKEN_9876";
        android.content.ClipboardManager.nextClip =
                new android.content.ClipData(new android.content.ClipData.Item(secret));
        android.view.inputmethod.InputMethodManager.showCalls = 0;
        android.view.inputmethod.InputMethodManager.hideCalls = 0;

        // Unfocused activity must fail closed on Android 10+.
        activity.hasFocus = false;
        TestSink.clear();
        shim.dispatch(EventIds.CLIPBOARD_READ, new byte[0]);
        check(TestSink.events.stream().anyMatch(e -> e.id == EventIds.CLIPBOARD_RESULT
                        && e.text.contains("\"ok\":false") && e.text.contains("\"error\":\"unfocused\"")),
                "unfocused clipboard read must fail closed");

        // Focused read returns clipboard text and never writes it to Log.*.
        activity.hasFocus = true;
        TestSink.clear();
        shim.dispatch(EventIds.CLIPBOARD_READ, new byte[0]);
        check(TestSink.events.stream().anyMatch(e -> e.id == EventIds.CLIPBOARD_RESULT
                        && e.text.contains("\"ok\":true") && e.text.contains(secret)),
                "focused clipboard read must return primary clip");
        for (String line : TestSink.logs) {
            check(!line.contains(secret), "clipboard text leaked to Log: " + line);
        }

        // Single-line IME show -> text -> submit -> hide.
        TestSink.clear();
        shim.dispatch(EventIds.IME_SHOW,
                "{\"initial\":\"\",\"hint\":\"Name\",\"max_len\":16}".getBytes(StandardCharsets.UTF_8));
        android.widget.EditText edit = android.widget.EditText.lastCreated;
        check(edit != null && edit.singleLine, "IME EditText must be single-line");
        check(android.view.inputmethod.InputMethodManager.showCalls == 1, "IMM showSoftInput expected");
        edit.simulateType("Ada");
        edit.simulateDone();
        check(TestSink.events.stream().anyMatch(e -> e.id == EventIds.IME_EVENT
                        && e.text.contains("\"kind\":\"text\"") && e.text.contains("\"text\":\"Ada\"")),
                "IME text event missing");
        check(TestSink.events.stream().anyMatch(e -> e.id == EventIds.IME_EVENT
                        && e.text.contains("\"kind\":\"submit\"") && e.text.contains("\"text\":\"Ada\"")),
                "IME submit event missing");
        check(android.view.inputmethod.InputMethodManager.hideCalls >= 1, "IMM hideSoftInput expected");

        TestSink.clear();
        shim.dispatch(EventIds.IME_HIDE, new byte[0]);
        check(TestSink.events.stream().anyMatch(e -> e.id == EventIds.IME_EVENT
                        && e.text.contains("\"kind\":\"cancel\"")),
                "IME_HIDE must emit cancel");
        shim.onDestroy();
    }

    private static void adMismatchAndBillingConcurrency() throws Exception {
        Activity activity = new Activity();
        EngineShim shim = readyShim(activity);
        AdLifecycle lifecycle = new AdLifecycle(shim);

        // AND-23: mismatched-placement completion must log and clear the pending load.
        TestSink.clear();
        check(lifecycle.beginLoad("rewarded", "home"), "initial load accepted");
        lifecycle.event("loaded", "rewarded", "wrong_unit", null, 0);
        check(TestSink.events.stream().anyMatch(e -> e.id == EventIds.AD_EVENT
                        && e.text.contains("\"load_error\"") && e.text.contains("placement_mismatch")),
                "mismatched placement must emit load_error/placement_mismatch");
        check(TestSink.logs.stream().anyMatch(line -> line.contains("placement mismatch")),
                "mismatched placement must log warning");
        check(lifecycle.beginLoad("rewarded", "home"), "subsequent load must not wedge after mismatch");

        // AND-30: productCache must be ConcurrentHashMap and tolerate concurrent access.
        BillingClient.nextQueryCode = 0;
        BillingClient.nextProducts = List.of(new ProductDetails());
        BillingAdapter billing = new BillingAdapter(activity, shim);
        java.lang.reflect.Field cacheField = BillingAdapter.class.getDeclaredField("productCache");
        cacheField.setAccessible(true);
        Object cache = cacheField.get(billing);
        check(cache instanceof java.util.concurrent.ConcurrentHashMap<?, ?>,
                "productCache must be a ConcurrentHashMap");
        java.util.concurrent.atomic.AtomicReference<Throwable> failure = new java.util.concurrent.atomic.AtomicReference<>();
        Thread t1 = new Thread(() -> {
            try {
                for (int i = 0; i < 64; i++) billing.queryProducts("inapp", new String[]{"coins"});
            } catch (Throwable t) {
                failure.compareAndSet(null, t);
            }
        });
        Thread t2 = new Thread(() -> {
            try {
                for (int i = 0; i < 64; i++) billing.purchase("inapp", "coins");
            } catch (Throwable t) {
                failure.compareAndSet(null, t);
            }
        });
        t1.start();
        t2.start();
        t1.join();
        t2.join();
        check(failure.get() == null, "concurrent billing access failed: " + failure.get());
        billing.destroy();
        shim.onDestroy();
    }

    private static float[] decodeInsets(byte[] payload) {
        java.nio.ByteBuffer buf = java.nio.ByteBuffer.wrap(payload).order(java.nio.ByteOrder.LITTLE_ENDIAN);
        return new float[]{buf.getFloat(), buf.getFloat(), buf.getFloat(), buf.getFloat()};
    }

    private static void coldLaunchInsets() {
        TestSink.clear();
        MainActivity activity = new MainActivity();
        android.view.View decor = activity.getWindow().getDecorView();
        android.view.WindowInsets cold = new android.view.WindowInsets(0, 84, 0, 48);
        decor.rootWindowInsets = cold;

        activity.onCreate(null);
        check(decor.dispatchApplyCount == 1 && decor.lastDispatchedInsets == cold,
                "MainActivity must synchronously dispatch non-zero cold-launch insets before frame 0");
        check(decor.insetsListener != null, "MainActivity must install OnApplyWindowInsetsListener");

        // Flush stashed cold-launch INSETS once native is ready.
        EngineShim shim = (EngineShim) activity.getEngineShim();
        shim.onNativeReady(1L);
        check(TestSink.events.stream().anyMatch(e -> {
            if (e.id != EventIds.INSETS || e.raw.length != 16) return false;
            float[] v = decodeInsets(e.raw);
            return v[0] == 0f && v[1] == 84f && v[2] == 0f && v[3] == 48f;
        }), "cold-launch INSETS [0,84,0,48] must be emitted to Rust once ready");

        // Pre-layout (0,0,0,0) dispatch must not clobber valid cold-launch insets.
        TestSink.events.clear();
        android.view.WindowInsets zero = new android.view.WindowInsets(0, 0, 0, 0);
        decor.insetsListener.onApplyWindowInsets(decor, zero);
        check(decor.onApplyCount == 0,
                "pre-layout zero insets must not clobber valid cold-launch insets");
        check(TestSink.events.stream().noneMatch(e -> e.id == EventIds.INSETS),
                "suppressed pre-layout zero must not emit INSETS");

        // Subsequent non-zero insets update must be forwarded and emitted.
        android.view.WindowInsets updated = new android.view.WindowInsets(0, 96, 0, 60);
        decor.insetsListener.onApplyWindowInsets(decor, updated);
        check(decor.onApplyCount == 1 && decor.lastAppliedInsets == updated,
                "non-zero insets update must be forwarded to decor.onApplyWindowInsets");
        check(TestSink.events.stream().anyMatch(e -> {
            if (e.id != EventIds.INSETS || e.raw.length != 16) return false;
            float[] v = decodeInsets(e.raw);
            return v[0] == 0f && v[1] == 96f && v[2] == 0f && v[3] == 60f;
        }), "updated INSETS [0,96,0,60] must be emitted");

        // A later all-zero dispatch (immersive mode / rotation) must propagate normally.
        TestSink.events.clear();
        decor.insetsListener.onApplyWindowInsets(decor, zero);
        check(decor.onApplyCount == 2 && decor.lastAppliedInsets == zero,
                "later immersive-mode zero insets must propagate to decor.onApplyWindowInsets");
        check(TestSink.events.stream().anyMatch(e -> {
            if (e.id != EventIds.INSETS || e.raw.length != 16) return false;
            float[] v = decodeInsets(e.raw);
            return v[0] == 0f && v[1] == 0f && v[2] == 0f && v[3] == 0f;
        }), "later immersive-mode zero INSETS must be emitted");
        activity.onDestroy();
    }

    public static final class NullKeyProvider extends java.security.Provider {
        static boolean deleted;
        static javax.crypto.SecretKey generated;
        public static final class NullKeyStore extends java.security.KeyStoreSpi {
            public NullKeyStore() {}
            @Override public java.security.Key engineGetKey(String alias, char[] pw) {
                return deleted ? generated : null;
            }
            @Override public java.security.cert.Certificate[] engineGetCertificateChain(String a) { return null; }
            @Override public java.security.cert.Certificate engineGetCertificate(String a) { return null; }
            @Override public java.util.Date engineGetCreationDate(String a) { return null; }
            @Override public void engineSetKeyEntry(String a, java.security.Key k, char[] p, java.security.cert.Certificate[] c) {}
            @Override public void engineSetKeyEntry(String a, byte[] k, java.security.cert.Certificate[] c) {}
            @Override public void engineSetCertificateEntry(String a, java.security.cert.Certificate c) {}
            @Override public void engineDeleteEntry(String alias) { deleted = true; }
            @Override public java.util.Enumeration<String> engineAliases() { return java.util.Collections.emptyEnumeration(); }
            @Override public boolean engineContainsAlias(String alias) { return true; }
            @Override public int engineSize() { return 1; }
            @Override public boolean engineIsKeyEntry(String alias) { return true; }
            @Override public boolean engineIsCertificateEntry(String alias) { return false; }
            @Override public String engineGetCertificateAlias(java.security.cert.Certificate c) { return null; }
            @Override public void engineStore(java.io.OutputStream s, char[] p) {}
            @Override public void engineLoad(java.io.InputStream s, char[] p) {}
        }
        public static final class FakeKeyGen extends javax.crypto.KeyGeneratorSpi {
            public FakeKeyGen() {}
            @Override protected void engineInit(java.security.SecureRandom r) {}
            @Override protected void engineInit(java.security.spec.AlgorithmParameterSpec p, java.security.SecureRandom r) {}
            @Override protected void engineInit(int keysize, java.security.SecureRandom r) {}
            @Override protected javax.crypto.SecretKey engineGenerateKey() {
                byte[] bytes = new byte[32];
                for (int i = 0; i < bytes.length; i++) bytes[i] = (byte) (i + 1);
                generated = new javax.crypto.spec.SecretKeySpec(bytes, "AES");
                return generated;
            }
        }
        public NullKeyProvider() {
            super("AndroidKeyStore", "1.0", "test");
            put("KeyStore.AndroidKeyStore", NullKeyStore.class.getName());
            put("KeyGenerator.AES", FakeKeyGen.class.getName());
        }
    }

    private static void storageCryptoNullKeyRecovery() throws Exception {
        NullKeyProvider.deleted = false;
        NullKeyProvider.generated = null;
        java.security.Security.insertProviderAt(new NullKeyProvider(), 1);
        try {
            android.content.Context ctx = new Activity();
            StorageCrypto crypto = new StorageCrypto(ctx);
            byte[] payload = "secret-data".getBytes(StandardCharsets.UTF_8);
            crypto.write("slot1", payload);
            check(NullKeyProvider.deleted, "null keystore key must trigger deleteEntry before regeneration");
            byte[] roundtrip = crypto.read("slot1");
            check(java.util.Arrays.equals(payload, roundtrip), "round-trip after key regeneration must match");
        } finally {
            java.security.Security.removeProvider("AndroidKeyStore");
        }
    }
}
"#;
    let path = src_root.join("mp/harness/Drivers.java");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, content).unwrap();
}
