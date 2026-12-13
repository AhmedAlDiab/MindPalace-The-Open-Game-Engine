package com.mindpalace.m2;

import android.app.Activity;
import android.os.Build;

import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.view.WindowInsets;
import android.widget.FrameLayout;

import com.google.android.gms.ads.AdListener;
import com.google.android.gms.ads.AdRequest;
import com.google.android.gms.ads.AdSize;
import com.google.android.gms.ads.AdView;
import com.google.android.gms.ads.FullScreenContentCallback;
import com.google.android.gms.ads.LoadAdError;
import com.google.android.gms.ads.MobileAds;
import com.google.android.gms.ads.interstitial.InterstitialAd;
import com.google.android.gms.ads.interstitial.InterstitialAdLoadCallback;
import com.google.android.gms.ads.rewarded.RewardedAd;
import com.google.android.gms.ads.rewarded.RewardedAdLoadCallback;

import org.json.JSONException;
import org.json.JSONObject;

/**
 * AdMob adapter. Compiled only when the {@code monetization-admob} Cargo
 * feature is on; Gradle adds {@code com.google.android.gms:play-services-ads}
 * and this source set together, so the base APK never contains AdMob classes.
 *
 * <p>The ad unit id is the placement string sent from Rust.
 */
public final class AdMobAdapter implements AdBridge {
    private final Activity activity;
    // SDK callbacks arrive on the UI thread, but Rust may dispatch a show on
    // the game thread before it hops; volatile keeps the read/write visible.
    private volatile InterstitialAd interstitial;
    private volatile RewardedAd rewarded;
    private FrameLayout bannerContainer;
    private AdView bannerView;
    private String bannerPlacement;
    private int bannerAdHeightPx;
    private int reportedBannerHeightPx;
    private int lastBottomInsetPx;
    private boolean initializationStarted;

    public AdMobAdapter(Activity activity) {
        this.activity = activity;
        refreshBottomInset();
    }

    /** Called only by an ad load, after the game has had a chance to request consent. */
    private void ensureInitialized() {
        if (initializationStarted) return;
        initializationStarted = true;
        MobileAds.initialize(activity, initializationStatus -> { });
    }

    @Override
    public void loadInterstitial(String placement) {
        ensureInitialized();
        InterstitialAd.load(activity, placement, new AdRequest.Builder().build(),
                new InterstitialAdLoadCallback() {
                    @Override
                    public void onAdLoaded(InterstitialAd ad) {
                        interstitial = ad;
                        ad.setFullScreenContentCallback(contentCallback("interstitial", placement));
                        emit("loaded", "interstitial", placement, null);
                    }

                    @Override
                    public void onAdFailedToLoad(LoadAdError error) {
                        emit("load_error", "interstitial", placement, error.getMessage());
                    }
                });
    }

    @Override
    public void showInterstitial(String placement) {
        InterstitialAd ad = interstitial;
        if (ad == null) {
            emit("show_error", "interstitial", placement, "not loaded");
            return;
        }
        ad.show(activity);
    }

    @Override
    public void loadRewarded(String placement) {
        ensureInitialized();
        RewardedAd.load(activity, placement, new AdRequest.Builder().build(),
                new RewardedAdLoadCallback() {
                    @Override
                    public void onAdLoaded(RewardedAd ad) {
                        rewarded = ad;
                        ad.setFullScreenContentCallback(contentCallback("rewarded", placement));
                        emit("loaded", "rewarded", placement, null);
                    }

                    @Override
                    public void onAdFailedToLoad(LoadAdError error) {
                        emit("load_error", "rewarded", placement, error.getMessage());
                    }
                });
    }

    @Override
    public void showRewarded(String placement) {
        RewardedAd ad = rewarded;
        if (ad == null) {
            emit("show_error", "rewarded", placement, "not loaded");
            return;
        }
        ad.show(activity, rewardItem -> emitReward(
                placement,
                rewardItem == null ? "" : rewardItem.getType(),
                rewardItem == null ? 0 : rewardItem.getAmount()));
    }

    // ------------------------------------------------------------------
    // Banner height is total visible bottom occupancy, including navigation UI.
    // ------------------------------------------------------------------

    @Override
    public void loadBanner(String placement) {
        ensureInitialized();
        destroyBannerInternal();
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

        bannerView = new AdView(activity);
        int widthDp = Math.round(activity.getResources().getDisplayMetrics().widthPixels
                / activity.getResources().getDisplayMetrics().density);
        AdSize adSize = AdSize.getCurrentOrientationAnchoredAdaptiveBannerAdSize(activity, widthDp);
        bannerView.setAdSize(adSize);
        bannerAdHeightPx = adSize.getHeightInPixels(activity);
        bannerView.setAdUnitId(placement);
        final AdView loaded = bannerView;
        bannerView.setAdListener(new AdListener() {
            @Override
            public void onAdLoaded() {
                if (bannerView == loaded) reportBanner("loaded");
            }

            @Override
            public void onAdFailedToLoad(LoadAdError error) {
                if (bannerView == loaded) {
                    hideBanner();
                    emitBanner("load_error", placement, 0, error.getMessage());
                }
            }

            @Override
            public void onAdClicked() {
                if (bannerView == loaded) reportBanner("clicked");
            }

            @Override
            public void onAdOpened() {
                // Unified vocabulary: opening the overlay is the banner being
                // "shown". `onAdClosed` intentionally emits nothing - LevelPlay
                // has no matching callback, so a `closed` event would be
                // provider-specific.
                if (bannerView == loaded) reportBanner("shown");
            }
        });
        FrameLayout.LayoutParams params = new FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        params.gravity = Gravity.BOTTOM | Gravity.CENTER_HORIZONTAL;
        bannerView.setLayoutParams(params);
        bannerView.setVisibility(View.GONE);
        bannerContainer.addView(bannerView);
        bannerContainer.requestApplyInsets();
        bannerView.loadAd(new AdRequest.Builder().build());
    }

    @Override
    public void showBanner(String placement) {
        refreshBottomInset();
        // Placement is bound at load time; show is a no-op for other units.
        if (bannerView != null && placement.equals(bannerPlacement)) {
            bannerView.setVisibility(View.VISIBLE);
            bannerContainer.setVisibility(View.VISIBLE);
            bannerContainer.requestApplyInsets();
            bannerView.resume();
            reportBanner("shown");
        }
    }

    @Override
    public void hideBanner() {
        if (bannerView != null) {
            bannerView.pause();
            bannerView.setVisibility(View.GONE);
            bannerContainer.setVisibility(View.GONE);
            reportedBannerHeightPx = 0;
            emitBanner("hidden", bannerPlacement, 0, null);
        }
    }

    @Override
    public void destroyBanner() {
        String placement = bannerPlacement;
        destroyBannerInternal();
        if (placement != null) {
            emitBanner("destroyed", placement, 0, null);
        }
    }

    private void destroyBannerInternal() {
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

    private static void emitBanner(String event, String placement, int heightPx, String detail) {
        try {
            JSONObject json = new JSONObject()
                    .put("event", event)
                    .put("placement", placement == null ? "" : placement)
                    .put("height_px", heightPx);
            if (detail != null) {
                json.put("detail", detail);
            }
            EngineShim.emitEvent(EventIds.BANNER_EVENT, json.toString());
        } catch (JSONException ignored) {
            // Never let a logging failure kill the SDK callback thread.
        }
    }

    private FullScreenContentCallback contentCallback(String kind, String placement) {
        return new FullScreenContentCallback() {
            @Override
            public void onAdShowedFullScreenContent() {
                emit("shown", kind, placement, null);
            }

            @Override
            public void onAdDismissedFullScreenContent() {
                emit("dismissed", kind, placement, null);
                if ("interstitial".equals(kind)) {
                    interstitial = null;
                } else {
                    rewarded = null;
                }
            }

            @Override
            public void onAdFailedToShowFullScreenContent(com.google.android.gms.ads.AdError error) {
                if ("interstitial".equals(kind)) {
                    interstitial = null;
                } else {
                    rewarded = null;
                }
                emit("show_error", kind, placement, error.getMessage());
            }
        };
    }

    private static void emit(String event, String kind, String placement, String detail) {
        try {
            JSONObject json = new JSONObject()
                    .put("event", event)
                    .put("kind", kind)
                    .put("placement", placement);
            if (detail != null) {
                json.put("detail", detail);
            }
            EngineShim.emitEvent(EventIds.AD_EVENT, json.toString());
        } catch (JSONException ignored) {
            // Never let a logging failure kill the SDK callback thread.
        }
    }

    /**
     * Rewarded callbacks carry explicit {@code reward_type}/{@code amount}
     * fields; {@code detail} stays for readers of the pre-M8.6 wire shape.
     */
    private static void emitReward(String placement, String rewardType, int amount) {
        try {
            JSONObject json = new JSONObject()
                    .put("event", "rewarded")
                    .put("kind", "rewarded")
                    .put("placement", placement)
                    .put("reward_type", rewardType == null ? "" : rewardType)
                    .put("amount", amount);
            json.put("detail", (rewardType == null ? "" : rewardType) + " x" + amount);
            EngineShim.emitEvent(EventIds.AD_EVENT, json.toString());
        } catch (JSONException ignored) {
            // Never let a logging failure kill the SDK callback thread.
        }
    }
}
