package com.mindpalace.m2;

import android.app.Activity;
import android.os.Build;
import android.util.Log;

import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.view.WindowInsets;
import android.widget.FrameLayout;

import com.unity3d.mediation.LevelPlay;
import com.unity3d.mediation.LevelPlayAdError;
import com.unity3d.mediation.LevelPlayAdInfo;
import com.unity3d.mediation.LevelPlayAdSize;
import com.unity3d.mediation.banner.LevelPlayBannerAdView;
import com.unity3d.mediation.banner.LevelPlayBannerAdViewListener;
import com.unity3d.mediation.LevelPlayConfiguration;
import com.unity3d.mediation.LevelPlayInitError;
import com.unity3d.mediation.LevelPlayInitListener;
import com.unity3d.mediation.LevelPlayInitRequest;
import com.unity3d.mediation.interstitial.LevelPlayInterstitialAd;
import com.unity3d.mediation.interstitial.LevelPlayInterstitialAdListener;
import com.unity3d.mediation.rewarded.LevelPlayReward;
import com.unity3d.mediation.rewarded.LevelPlayRewardedAd;
import com.unity3d.mediation.rewarded.LevelPlayRewardedAdListener;

import org.json.JSONException;
import org.json.JSONObject;

import java.util.Map;
import java.util.LinkedHashMap;
import java.util.concurrent.ConcurrentHashMap;

/**
 * Unity LevelPlay adapter on {@code com.unity3d.ads-mediation:mediation-sdk:9.6.0}
 * (Maven Central). Compiled only when the {@code monetization-levelplay} Cargo
 * feature is on. The two ad providers are mutually exclusive: enabling both
 * fails the Rust build and the CLI.
 *
 * <p>In the 9.x API the ad unit id is a constructor argument of
 * {@link LevelPlayInterstitialAd} / {@link LevelPlayRewardedAd}, so the
 * placement string sent from Rust is used as the ad unit id and each loaded
 * ad is cached per placement. The app key comes from the
 * {@code levelplay_app_key} string resource (Gradle placeholder) and is
 * passed to {@link LevelPlay#init} — no manifest meta-data is needed.
 * All SDK callbacks emit {@code EventIds.AD_EVENT} (0x001F) JSON events.
 */
public final class LevelPlayAdapter implements AdBridge {
    @Override public boolean failLoad(String kind) {
        pendingLoads.remove(kind);
        return lifecycle.cancelLoad(kind, "sdk_exception");
    }

    private final AdLifecycle lifecycle;
    private final EngineShim shim;
    private boolean hostResumed;
    private boolean fullScreenShowing;
    private volatile boolean destroyed;
    private void unsupported(String kind, String placement) {
        activity.runOnUiThread(() -> {
            if (destroyed) return;
            try {
                JSONObject json = new JSONObject().put("event", "failed").put("status", "failed")
                        .put("kind", kind).put("placement", AdLifecycle.text(placement, "default"))
                        .put("reason", "unsupported_format");
                shim.emitEvent(EventIds.AD_EVENT, json.toString());
            } catch (JSONException ignored) { }
        });
    }

    @Override public void loadAppOpen(String placement) { unsupported("app_open", placement); }
    @Override public void showAppOpen(String placement) { unsupported("app_open", placement); }
    @Override public void loadRewardedInterstitial(String placement) { unsupported("rewarded_interstitial", placement); }
    @Override public void showRewardedInterstitial(String placement) { unsupported("rewarded_interstitial", placement); }
    @Override public void loadNative(String placement) { unsupported("native", placement); }
    @Override public void showNative(String placement, int[] rect, boolean dark) { unsupported("native", placement); }
    @Override public void hideNative() { }
    @Override public void onHostResume() {
        activity.runOnUiThread(() -> {
            hostResumed = true;
            if (bannerVisible()) bannerView.resumeAutoRefresh();
        });
    }
    @Override public void onHostPause() {
        activity.runOnUiThread(() -> {
            hostResumed = false;
            if (bannerVisible()) bannerView.pauseAutoRefresh();
        });
    }
    private boolean bannerVisible() {
        return bannerView != null && bannerContainer != null
                && bannerView.getVisibility() == View.VISIBLE
                && bannerContainer.getVisibility() == View.VISIBLE;
    }
    @Override public void destroy() {
        destroyed = true;
        lifecycle.cancelLoads("destroyed");
        lifecycle.finishShow("destroyed");
        pendingLoads.clear();
        interstitials.clear();
        rewardedAds.clear();
        destroyBannerInternal(false);
    }
    private final Activity activity;
    // SDK callbacks and Rust dispatches race on these caches, so they must be
    // concurrent maps (a HashMap can corrupt under concurrent put/remove).
    private final Map<String, LevelPlayInterstitialAd> interstitials = new ConcurrentHashMap<>();
    private final Map<String, LevelPlayRewardedAd> rewardedAds = new ConcurrentHashMap<>();
    private FrameLayout bannerContainer;
    private LevelPlayBannerAdView bannerView;
    private String bannerPlacement;
    private int bannerAdHeightPx;
    private int reportedBannerHeightPx;
    private int lastBottomInsetPx;
    private boolean initialized;
    private boolean initializing;
    private final Map<String, Runnable> pendingLoads = new LinkedHashMap<>();

    public LevelPlayAdapter(Activity activity, EngineShim shim) {
        this.activity = activity;
        this.shim = shim;
        this.lifecycle = new AdLifecycle(shim);
        refreshBottomInset();
    }

    /** Initialization starts only after the first load, never during native startup. */
    private void ensureInitialized() {
        if (initialized || initializing) return;
        initializing = true;
        String appKey = activity.getString(R.string.levelplay_app_key);
        LevelPlay.init(activity, new LevelPlayInitRequest.Builder(appKey).build(),
                new LevelPlayInitListener() {
                    @Override
                    public void onInitSuccess(LevelPlayConfiguration configuration) {
                        activity.runOnUiThread(() -> {
                            if (destroyed) return;
                            initializing = false;
                            initialized = true;
                            emit("initialized", "init", null, null);
                            Runnable[] loads = pendingLoads.values().toArray(new Runnable[0]);
                            pendingLoads.clear();
                            for (Runnable load : loads) load.run();
                        });
                    }

                    @Override
                    public void onInitFailed(LevelPlayInitError error) {
                        activity.runOnUiThread(() -> {
                            if (destroyed) return;
                            initializing = false;
                            lifecycle.cancelLoads(errorMessage(error == null ? null : error.getErrorMessage()));
                            pendingLoads.clear();
                            emit("init_error", "init", null, errorMessage(error == null ? null : error.getErrorMessage()));
                        });
                    }
                });
    }

    private void loadWhenInitialized(String key, String kind, String placement, Runnable load) {
        if (!lifecycle.beginLoad(kind, placement)) return;
        if (destroyed || activity.isFinishing() || activity.isDestroyed()) {
            emit("load_error", kind, placement, "activity_unavailable"); return;
        }
        Runnable guarded = () -> {
            try { load.run(); }
            catch (RuntimeException error) { emit("load_error", kind, placement, error.getMessage()); }
        };
        if (initialized) {
            guarded.run();
            return;
        }
        if (!pendingLoads.containsKey(key) && pendingLoads.size() >= 32) {
            emit("load_error", kind, placement, "initialization_queue_full");
            return;
        }
        pendingLoads.put(key, guarded);
        try { ensureInitialized(); }
        catch (RuntimeException error) {
            initializing = false;
            pendingLoads.clear();
            lifecycle.cancelLoads(AdLifecycle.text(error.getMessage(), "initialization_failed"));
        }
    }

    @Override
    public void loadInterstitial(String placement) {
        loadWhenInitialized("interstitial:" + placement, "interstitial", placement,
                () -> loadInterstitialNow(placement));
    }

    private void loadInterstitialNow(String placement) {
        LevelPlayInterstitialAd ad = new LevelPlayInterstitialAd(placement);
        ad.setListener(new LevelPlayInterstitialAdListener() {
            @Override
            public void onAdLoaded(LevelPlayAdInfo adInfo) {
                activity.runOnUiThread(() -> {
                    if (destroyed) return;
                    emit("loaded", "interstitial", placement, null);
                });
            }

            @Override
            public void onAdLoadFailed(LevelPlayAdError error) {
                activity.runOnUiThread(() -> {
                    if (destroyed) return;
                    interstitials.remove(placement);
                    emit("load_error", "interstitial", placement, errorMessage(error));
                });
            }

            @Override
            public void onAdDisplayed(LevelPlayAdInfo adInfo) {
                activity.runOnUiThread(() -> {
                    if (destroyed) return;
                    emit("shown", "interstitial", placement, null);
                });
            }

            @Override
            public void onAdDisplayFailed(LevelPlayAdError error, LevelPlayAdInfo adInfo) {
                activity.runOnUiThread(() -> {
                    if (destroyed) return;
                    emit("show_error", "interstitial", placement, errorMessage(error));
                });
            }

            @Override
            public void onAdClosed(LevelPlayAdInfo adInfo) {
                activity.runOnUiThread(() -> {
                    if (destroyed) return;
                    interstitials.remove(placement);
                    emit("dismissed", "interstitial", placement, null);
                });
            }

            @Override
            public void onAdClicked(LevelPlayAdInfo adInfo) { }
        });
        interstitials.put(placement, ad);
        ad.loadAd();
    }

    @Override
    public void showInterstitial(String placement) {
        LevelPlayInterstitialAd ad = placement == null ? null : interstitials.get(placement);
        boolean ready = false;
        try {
            ready = hostResumed && !destroyed && !activity.isFinishing() && !activity.isDestroyed()
                    && ad != null && ad.isAdReady();
        } catch (RuntimeException error) {
            android.util.Log.w("MindPalace", "ad readiness failed", error);
        }
        if (!lifecycle.beginShow("interstitial", placement, ready)) return;
        fullScreenShowing = true;
        try { ad.showAd(activity); }
        catch (RuntimeException error) { emit("show_error", "interstitial", placement, error.getMessage()); }
    }

    @Override
    public void loadRewarded(String placement) {
        loadWhenInitialized("rewarded:" + placement, "rewarded", placement,
                () -> loadRewardedNow(placement));
    }

    private void loadRewardedNow(String placement) {
        LevelPlayRewardedAd ad = new LevelPlayRewardedAd(placement);
        ad.setListener(new LevelPlayRewardedAdListener() {
            @Override
            public void onAdLoaded(LevelPlayAdInfo adInfo) {
                activity.runOnUiThread(() -> {
                    if (destroyed) return;
                    emit("loaded", "rewarded", placement, null);
                });
            }

            @Override
            public void onAdLoadFailed(LevelPlayAdError error) {
                activity.runOnUiThread(() -> {
                    if (destroyed) return;
                    rewardedAds.remove(placement);
                    emit("load_error", "rewarded", placement, errorMessage(error));
                });
            }

            @Override
            public void onAdDisplayed(LevelPlayAdInfo adInfo) {
                activity.runOnUiThread(() -> {
                    if (destroyed) return;
                    emit("shown", "rewarded", placement, null);
                });
            }

            @Override
            public void onAdRewarded(LevelPlayReward reward, LevelPlayAdInfo adInfo) {
                activity.runOnUiThread(() -> {
                    if (destroyed) return;
                    String name = reward == null ? "" : reward.getName();
                    int amount = reward == null ? 0 : reward.getAmount();
                    emitReward(placement, name, amount);
                });
            }

            @Override
            public void onAdDisplayFailed(LevelPlayAdError error, LevelPlayAdInfo adInfo) {
                activity.runOnUiThread(() -> {
                    if (destroyed) return;
                    emit("show_error", "rewarded", placement, errorMessage(error));
                });
            }

            @Override
            public void onAdClosed(LevelPlayAdInfo adInfo) {
                activity.runOnUiThread(() -> {
                    if (destroyed) return;
                    rewardedAds.remove(placement);
                    emit("dismissed", "rewarded", placement, null);
                });
            }

            @Override
            public void onAdClicked(LevelPlayAdInfo adInfo) { }
        });
        rewardedAds.put(placement, ad);
        ad.loadAd();
    }

    @Override
    public void showRewarded(String placement) {
        LevelPlayRewardedAd ad = placement == null ? null : rewardedAds.get(placement);
        boolean ready = false;
        try {
            ready = hostResumed && !destroyed && !activity.isFinishing() && !activity.isDestroyed()
                    && ad != null && ad.isAdReady();
        } catch (RuntimeException error) {
            android.util.Log.w("MindPalace", "ad readiness failed", error);
        }
        if (!lifecycle.beginShow("rewarded", placement, ready)) return;
        fullScreenShowing = true;
        try { ad.showAd(activity); }
        catch (RuntimeException error) { emit("show_error", "rewarded", placement, error.getMessage()); }
    }

    // ------------------------------------------------------------------
    // Banner height is total visible bottom occupancy, including navigation UI.
    // ------------------------------------------------------------------

    @Override
    public void loadBanner(String placement) {
        loadWhenInitialized("banner", "banner", placement, () -> loadBannerNow(placement));
    }

    private void loadBannerNow(String placement) {
        destroyBannerInternal(false);
        bannerPlacement = placement;
        bannerContainer = new FrameLayout(activity);
        bannerContainer.setLayoutParams(new FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT,
                Gravity.BOTTOM | Gravity.CENTER_HORIZONTAL));
        bannerContainer.setClickable(false);
        bannerContainer.setVisibility(View.GONE);
        installBannerInsets();
        ViewGroup decor = (ViewGroup) activity.getWindow().getDecorView();
        if (bannerContainer.getParent() == null) {
            decor.addView(bannerContainer);
        }

        LevelPlayAdSize adaptiveSize = LevelPlayAdSize.createAdaptiveAdSize(activity);
        if (adaptiveSize == null) {
            Log.w("MindPalace", "LevelPlay adaptive banner size unavailable; using BANNER");
        }
        LevelPlayAdSize adSize = adaptiveSize != null ? adaptiveSize : LevelPlayAdSize.BANNER;
        bannerAdHeightPx = Math.round(adSize.getHeight()
                * activity.getResources().getDisplayMetrics().density);
        LevelPlayBannerAdView.Config config = new LevelPlayBannerAdView.Config.Builder()
                .setAdSize(adSize).build();
        bannerView = new LevelPlayBannerAdView(activity, placement, config);
        final LevelPlayBannerAdView loaded = bannerView;
        bannerView.setBannerListener(new LevelPlayBannerAdViewListener() {
            @Override
            public void onAdLoaded(LevelPlayAdInfo adInfo) {
                activity.runOnUiThread(() -> {
                    if (destroyed) return;
                    if (bannerView == loaded) emitBanner("loaded", placement, 0, null);
                });
            }

            @Override
            public void onAdLoadFailed(LevelPlayAdError error) {
                activity.runOnUiThread(() -> {
                    if (destroyed) return;
                    if (bannerView == loaded) {
                        clearBannerView();
                        emitBanner("load_error", placement, 0, errorMessage(error));
                    }
                });
            }

            @Override
            public void onAdClicked(LevelPlayAdInfo adInfo) {
                activity.runOnUiThread(() -> {
                    if (destroyed) return;
                    if (bannerView == loaded) reportBanner("clicked");
                });
            }

            @Override
            public void onAdDisplayed(LevelPlayAdInfo adInfo) {
                activity.runOnUiThread(() -> {
                    if (destroyed) return;
                    if (bannerView == loaded) reportBanner("shown");
                });
            }

            @Override
            public void onAdDisplayFailed(LevelPlayAdInfo adInfo, LevelPlayAdError error) {
                activity.runOnUiThread(() -> {
                    if (destroyed) return;
                    // The banner loaded but could not be displayed: `show_error`,
                    // matching the interstitial/rewarded failure vocabulary.
                    if (bannerView == loaded) {
                        bannerView.setVisibility(View.GONE);
                        bannerContainer.setVisibility(View.GONE);
                        reportedBannerHeightPx = 0;
                        emitBanner("show_error", placement, 0, errorMessage(error));
                    }
                });
            }
        });
        FrameLayout.LayoutParams params = new FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        params.gravity = Gravity.BOTTOM | Gravity.CENTER_HORIZONTAL;
        bannerView.setLayoutParams(params);
        bannerView.setVisibility(View.GONE);
        bannerContainer.addView(bannerView);
        bannerContainer.requestApplyInsets();
        bannerView.loadAd();
    }

    @Override
    public void showBanner(String placement) {
        refreshBottomInset();
        if (!destroyed && !activity.isFinishing() && !activity.isDestroyed() && bannerView != null && placement != null && placement.equals(bannerPlacement)) {
            bannerView.resumeAutoRefresh();
            bannerView.setVisibility(View.VISIBLE);
            bannerContainer.setVisibility(View.VISIBLE);
            bannerContainer.requestApplyInsets();
            reportBanner("shown");
        } else {
            emitBanner("show_error", placement, 0, "not_ready");
        }
    }

    private void clearBannerView() {
        if (bannerView != null) {
            bannerView.pauseAutoRefresh();
            bannerView.setVisibility(View.GONE);
            bannerContainer.setVisibility(View.GONE);
            reportedBannerHeightPx = 0;
        }
    }

    @Override
    public void hideBanner() {
        if (bannerView != null) {
            clearBannerView();
            emitBanner("hidden", bannerPlacement, 0, null);
        }
    }

    @Override
    public void destroyBanner() {
        lifecycle.cancelLoad("banner", "destroyed");
        pendingLoads.remove("banner");
        destroyBannerInternal(true);
    }

    private void destroyBannerInternal(boolean explicit) {
        String placement = bannerPlacement;
        if (!destroyed && placement != null && (explicit || bannerVisible())) {
            emitBanner("destroyed", placement, 0, null);
        }
        if (bannerView != null) {
            bannerView.destroy();
            bannerView = null;
        }
        if (bannerContainer != null) {
            ViewGroup decor = (ViewGroup) activity.getWindow().getDecorView();
            decor.removeView(bannerContainer);
            bannerContainer = null;
        }
        bannerPlacement = null;
        reportedBannerHeightPx = 0;
    }

    private void installBannerInsets() {
        refreshBottomInset();
        FrameLayout container = bannerContainer;
        container.setOnApplyWindowInsetsListener((view, insets) -> {
            int bottom = bottomInset(insets);
            lastBottomInsetPx = bottom;
            if (view.getPaddingBottom() != bottom) {
                view.setPadding(0, 0, 0, bottom);
                reportBanner("shown");
            }
            return insets; // The game surface must receive the same system insets.
        });
        container.addOnLayoutChangeListener((view, l, t, r, b, ol, ot, or, ob) -> {
            if (bannerContainer == container) reportBanner("shown");
        });
        WindowInsets insets = activity.getWindow().getDecorView().getRootWindowInsets();
        if (insets != null) container.dispatchApplyWindowInsets(insets);
    }

    private void reportBanner(String event) {
        FrameLayout container = bannerContainer;
        if (container == null) return;
        container.post(() -> {
            if (bannerContainer != container || bannerView == null) return;
            boolean visible = container.getVisibility() == View.VISIBLE
                    && bannerView.getVisibility() == View.VISIBLE;
            if ("shown".equals(event) && !visible) return;
            int height = 0;
            if (visible && !"loaded".equals(event)) {
                height = container.getHeight();
                if (height == 0 || container.isLayoutRequested()) {
                    height = bannerAdHeightPx + lastBottomInsetPx;
                }
            }
            if ("shown".equals(event) && height == reportedBannerHeightPx) return;
            if ("shown".equals(event)) reportedBannerHeightPx = height;
            emitBanner(event, bannerPlacement, height, null);
        });
    }

    private void refreshBottomInset() {
        WindowInsets insets = activity.getWindow().getDecorView().getRootWindowInsets();
        if (insets != null) lastBottomInsetPx = bottomInset(insets);
    }

    private static int bottomInset(WindowInsets insets) {
        if (Build.VERSION.SDK_INT >= 30) {
            return insets.getInsets(WindowInsets.Type.systemBars()
                    | WindowInsets.Type.systemGestures()).bottom;
        }
        int bottom = insets.getSystemWindowInsetBottom();
        return Build.VERSION.SDK_INT >= 29
                ? Math.max(bottom, insets.getSystemGestureInsets().bottom) : bottom;
    }

    private void emitBanner(String event, String placement, int heightPx, String detail) {
        lifecycle.event(event, "banner", placement, detail, heightPx);
    }

    private static String errorMessage(LevelPlayAdError error) {
        return error == null ? "unknown" : error.getErrorMessage();
    }

    private static String errorMessage(String message) {
        return message == null ? "unknown" : message;
    }

    private void emit(String event, String kind, String placement, String detail) {
        if ("show_error".equals(event) || "dismissed".equals(event) || "closed".equals(event)) fullScreenShowing = false;
        lifecycle.event(event, kind, placement, detail, 0);
    }

    /**
     * Rewarded callbacks carry explicit {@code reward_type}/{@code amount}
     * fields; {@code detail} stays for readers of the pre-M8.6 wire shape.
     */
    private void emitReward(String placement, String rewardType, int amount) {
        if (!lifecycle.reward("rewarded", placement)) return;
        try {
            JSONObject json = new JSONObject()
                    .put("event", "rewarded")
                    .put("kind", "rewarded")
                    .put("placement", AdLifecycle.text(placement, "default"))
                    .put("reward_type", rewardType == null ? "" : rewardType)
                    .put("amount", amount);
            json.put("detail", (rewardType == null ? "" : rewardType) + " x" + amount);
            shim.emitEvent(EventIds.AD_EVENT, json.toString());
        } catch (JSONException ignored) {
            // Never let a logging failure kill the SDK callback thread.
        }
    }
}
