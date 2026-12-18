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
            default -> throw new IllegalArgumentException("unknown scenario: " + name);
        }
    }

    private static EngineShim readyShim(Activity activity) {
        TestSink.clear();
        FeatureRegistry.created = false;
        EngineShim shim = new EngineShim(activity);
        shim.emitEvent(EventIds.BACK_PRESS, "");
        check(TestSink.events.isEmpty(), "must not emit before onNativeReady");
        shim.onNativeReady();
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
        admob.destroy();
        LevelPlayAdapter lp = new LevelPlayAdapter(activity, shim);
        lp.hideNative();
        lp.destroy();
        int before = TestSink.events.size();
        lp.loadAppOpen("home");
        check(TestSink.events.size() == before, "destroyed LevelPlayAdapter must suppress unsupported events");

        ConsentAdapter consent = new ConsentAdapter(activity);
        consent.request(s -> shim.emitEvent(EventIds.CONSENT_EVENT, s));
        check(TestSink.events.stream().anyMatch(e -> e.id == EventIds.CONSENT_EVENT && e.text.contains("\"canRequestAds\":true")),
                "consent request must emit");
        consent.destroy();
    }
}
"#;
    let path = src_root.join("mp/harness/Drivers.java");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, content).unwrap();
}
