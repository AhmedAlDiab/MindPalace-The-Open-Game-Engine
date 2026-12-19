package com.mindpalace.m2;

import android.app.Activity;
import java.util.concurrent.atomic.AtomicBoolean;
import android.os.Build;
import android.os.Looper;
import android.os.SystemClock;
import android.graphics.Color;

import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.view.WindowInsets;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.TextView;
import android.widget.ImageView;
import android.widget.Button;

import com.google.android.gms.ads.AdListener;
import com.google.android.gms.ads.AdLoader;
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
import com.google.android.gms.ads.appopen.AppOpenAd;
import com.google.android.gms.ads.rewardedinterstitial.RewardedInterstitialAd;
import com.google.android.gms.ads.rewardedinterstitial.RewardedInterstitialAdLoadCallback;
import com.google.android.gms.ads.nativead.NativeAd;
import com.google.android.gms.ads.nativead.NativeAdView;
import com.google.android.gms.ads.nativead.MediaView;
import com.google.android.gms.ads.nativead.AdChoicesView;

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
    @Override public boolean failLoad(String kind) {
        return lifecycle.cancelLoad(kind, "sdk_exception");
    }

    private final AdLifecycle lifecycle;
    private final EngineShim shim;
    private String interstitialPlacement;
    private String rewardedPlacement;

    private void load(String kind, String placement, Runnable action) {
        onUi(() -> {
            if (!lifecycle.beginLoad(kind, placement)) return;
            try {
                if (unavailable()) { emit("load_error", kind, placement, "activity_unavailable"); return; }
                action.run();
            } catch (RuntimeException error) { emit("load_error", kind, placement, error.getMessage()); }
        });
    }
    @Override public void loadInterstitial(String placement) { load("interstitial", placement, () -> loadInterstitialNow(placement)); }
    @Override public void loadRewarded(String placement) { load("rewarded", placement, () -> loadRewardedNow(placement)); }
    @Override public void loadBanner(String placement) { load("banner", placement, () -> loadBannerNow(placement)); }
    @Override public void loadAppOpen(String placement) { load("app_open", placement, () -> loadAppOpenNow(placement)); }
    @Override public void loadRewardedInterstitial(String placement) { load("rewarded_interstitial", placement, () -> loadRewardedInterstitialNow(placement)); }
    @Override public void loadNative(String placement) { load("native", placement, () -> loadNativeNow(placement)); }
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
    private volatile boolean destroyed;
    private boolean hostResumed;
    private boolean fullScreenShowing;
    private AppOpenAd appOpen;
    private String appOpenPlacement;
    private long appOpenLoadedAt;
    private int appOpenGeneration;
    private RewardedInterstitialAd rewardedInterstitial;
    private String rewardedInterstitialPlacement;
    private int rewardedInterstitialGeneration;
    private NativeAd nativeAd;
    private String nativePlacement;
    private NativeAdView nativeView;
    private FrameLayout nativeContainer;
    private int nativeGeneration;

    public AdMobAdapter(Activity activity, EngineShim shim) {
        this.activity = activity;
        this.shim = shim;
        this.lifecycle = new AdLifecycle(shim);
        refreshBottomInset();
    }

    /** Called only by an ad load, after the game has had a chance to request consent. */
    private void ensureInitialized() {
        if (initializationStarted) return;
        initializationStarted = true;
        MobileAds.initialize(activity, initializationStatus -> { });
    }

    private void loadInterstitialNow(String placement) {
        interstitial = null;
        interstitialPlacement = placement;
        ensureInitialized();
        InterstitialAd.load(activity, placement, new AdRequest.Builder().build(),
                new InterstitialAdLoadCallback() {
                    @Override
                    public void onAdLoaded(InterstitialAd ad) {
                        if (unavailable()) { emit("load_error", "interstitial", placement, "activity_unavailable"); return; }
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
        if (!lifecycle.beginShow("interstitial", placement, !unavailable() && hostResumed && interstitial != null && placement != null && placement.equals(interstitialPlacement))) return;
        InterstitialAd ad = interstitial;
        if (ad == null || unavailable() || fullScreenShowing) {
            emit("show_error", "interstitial", placement, "not loaded");
            return;
        }
        interstitial = null;
        fullScreenShowing = true;
        try {
            ad.show(activity);
        } catch (RuntimeException error) {
            fullScreenShowing = false;
            emit("show_error", "interstitial", placement, error.getMessage());
        }
    }

    private void loadRewardedNow(String placement) {
        rewarded = null;
        rewardedPlacement = placement;
        ensureInitialized();
        RewardedAd.load(activity, placement, new AdRequest.Builder().build(),
                new RewardedAdLoadCallback() {
                    @Override
                    public void onAdLoaded(RewardedAd ad) {
                        if (unavailable()) { emit("load_error", "rewarded", placement, "activity_unavailable"); return; }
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
        if (!lifecycle.beginShow("rewarded", placement, !unavailable() && hostResumed && rewarded != null && placement != null && placement.equals(rewardedPlacement))) return;
        RewardedAd ad = rewarded;
        if (ad == null || unavailable() || fullScreenShowing) {
            emit("show_error", "rewarded", placement, "not loaded");
            return;
        }
        rewarded = null;
        fullScreenShowing = true;
        final AtomicBoolean rewarded = new AtomicBoolean(false);
        try {
            ad.show(activity, reward -> onUi(() -> {
                if (!destroyed && rewarded.compareAndSet(false, true)) {
                    emitReward("rewarded", placement, reward == null ? "" : reward.getType(),
                            reward == null ? 0 : reward.getAmount());
                }
            }));
        } catch (RuntimeException error) {
            fullScreenShowing = false;
            emit("show_error", "rewarded", placement, error.getMessage());
        }
    }

    // ------------------------------------------------------------------
    // Banner height is total visible bottom occupancy, including navigation UI.
    // ------------------------------------------------------------------

    private void loadBannerNow(String placement) {
        ensureInitialized();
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
                if (bannerView == loaded) emitBanner("loaded", placement, 0, null);
            }

            @Override
            public void onAdFailedToLoad(LoadAdError error) {
                if (bannerView == loaded) {
                    clearBannerView();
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
        if (!unavailable() && bannerView != null && placement != null && placement.equals(bannerPlacement)) {
            bannerView.setVisibility(View.VISIBLE);
            bannerContainer.setVisibility(View.VISIBLE);
            bannerContainer.requestApplyInsets();
            bannerView.resume();
            reportBanner("shown");
        } else {
            emitBanner("show_error", placement, 0, "not_ready");
        }
    }

    private void clearBannerView() {
        if (bannerView != null) {
            bannerView.pause();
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

    // EngineShim dispatches on the UI thread; callbacks also hop explicitly so
    // SDK callback threading changes cannot mutate a view from a worker thread.
    private void onUi(Runnable action) {
        if (Looper.myLooper() == Looper.getMainLooper()) action.run();
        else activity.runOnUiThread(action);
    }

    private boolean unavailable() {
        return destroyed || activity.isFinishing() || activity.isDestroyed();
    }

    @Override public void onHostResume() {
        onUi(() -> {
            if (unavailable()) return;
            hostResumed = true;
            if (bannerVisible()) bannerView.resume();
            // App Open ads expire after four hours. Resume never auto-shows an
            // ad: the game controls consent and the foreground presentation.
            if (SystemClock.elapsedRealtime() - appOpenLoadedAt >= 4 * 60 * 60 * 1000L) {
                appOpen = null;
            }
        });
    }

    @Override public void onHostPause() {
        onUi(() -> {
            hostResumed = false;
            if (bannerVisible()) bannerView.pause();
        });
    }

    private boolean bannerVisible() {
        return bannerView != null && bannerContainer != null
                && bannerView.getVisibility() == View.VISIBLE
                && bannerContainer.getVisibility() == View.VISIBLE;
    }

    private void loadAppOpenNow(String placement) {
        onUi(() -> {
            if (unavailable()) { emit("load_error", "app_open", placement, "activity_unavailable"); return; }
            ensureInitialized();
            appOpen = null;
            appOpenPlacement = placement;
            int generation = ++appOpenGeneration;
            AppOpenAd.load(activity, placement, new AdRequest.Builder().build(),
                    new AppOpenAd.AppOpenAdLoadCallback() {
                @Override public void onAdLoaded(AppOpenAd ad) {
                    onUi(() -> {
                        if (generation != appOpenGeneration) return;
                        if (unavailable()) { emit("load_error", "app_open", placement, "activity_unavailable"); return; }
                        appOpen = ad;
                        appOpenLoadedAt = SystemClock.elapsedRealtime();
                        emit("loaded", "app_open", placement, null);
                    });
                }
                @Override public void onAdFailedToLoad(LoadAdError error) {
                    onUi(() -> {
                        if (generation == appOpenGeneration)
                            emit("load_error", "app_open", placement, error.getMessage());
                    });
                }
            });
        });
    }

    @Override public void showAppOpen(String placement) {
        onUi(() -> {
            if (!lifecycle.beginShow("app_open", placement, !unavailable() && hostResumed && appOpen != null && placement != null && placement.equals(appOpenPlacement)
                    && SystemClock.elapsedRealtime() - appOpenLoadedAt < 4 * 60 * 60 * 1000L)) return;
            if (unavailable() || !hostResumed || fullScreenShowing || appOpen == null
                    || !placement.equals(appOpenPlacement)
                    || SystemClock.elapsedRealtime() - appOpenLoadedAt >= 4 * 60 * 60 * 1000L) {
                emit("show_error", "app_open", placement, "not_ready"); return;
            }
            AppOpenAd ad = appOpen;
            appOpen = null; // SDK ads are single-use, even before show callbacks.
            fullScreenShowing = true;
            ad.setFullScreenContentCallback(extendedContent("app_open", placement));
            try {
                ad.show(activity);
            } catch (RuntimeException error) {
                fullScreenShowing = false;
                emit("show_error", "app_open", placement, error.getMessage());
            }
        });
    }

    private void loadRewardedInterstitialNow(String placement) {
        onUi(() -> {
            if (unavailable()) { emit("load_error", "rewarded_interstitial", placement, "activity_unavailable"); return; }
            ensureInitialized();
            rewardedInterstitial = null;
            rewardedInterstitialPlacement = placement;
            int generation = ++rewardedInterstitialGeneration;
            RewardedInterstitialAd.load(activity, placement, new AdRequest.Builder().build(),
                    new RewardedInterstitialAdLoadCallback() {
                @Override public void onAdLoaded(RewardedInterstitialAd ad) {
                    onUi(() -> {
                        if (generation != rewardedInterstitialGeneration) return;
                        if (unavailable()) { emit("load_error", "rewarded_interstitial", placement, "activity_unavailable"); return; }
                        rewardedInterstitial = ad;
                        emit("loaded", "rewarded_interstitial", placement, null);
                    });
                }
                @Override public void onAdFailedToLoad(LoadAdError error) {
                    onUi(() -> {
                        if (generation == rewardedInterstitialGeneration)
                            emit("load_error", "rewarded_interstitial", placement, error.getMessage());
                    });
                }
            });
        });
    }

    @Override public void showRewardedInterstitial(String placement) {
        onUi(() -> {
            if (!lifecycle.beginShow("rewarded_interstitial", placement, !unavailable() && hostResumed && rewardedInterstitial != null && placement != null && placement.equals(rewardedInterstitialPlacement))) return;
            if (unavailable() || fullScreenShowing || rewardedInterstitial == null
                    || !placement.equals(rewardedInterstitialPlacement)) {
                emit("show_error", "rewarded_interstitial", placement, "not_ready"); return;
            }
            RewardedInterstitialAd ad = rewardedInterstitial;
            rewardedInterstitial = null;
            fullScreenShowing = true;
            ad.setFullScreenContentCallback(extendedContent("rewarded_interstitial", placement));
            final AtomicBoolean rewarded = new AtomicBoolean(false);
            try {
                ad.show(activity, reward -> onUi(() -> {
                    if (!destroyed && rewarded.compareAndSet(false, true)) {
                        emitReward("rewarded_interstitial", placement, reward == null ? "" : reward.getType(),
                                reward == null ? 0 : reward.getAmount());
                    }
                }));
            } catch (RuntimeException error) {
                fullScreenShowing = false;
                emit("show_error", "rewarded_interstitial", placement, error.getMessage());
            }
        });
    }

    private FullScreenContentCallback extendedContent(String kind, String placement) {
        return new FullScreenContentCallback() {
            private boolean shown;
            private boolean finished;
            @Override public void onAdShowedFullScreenContent() {
                onUi(() -> {
                    if (!destroyed && !shown && !finished) {
                        shown = true;
                        emit("shown", kind, placement, null);
                    }
                });
            }
            @Override public void onAdDismissedFullScreenContent() {
                onUi(() -> {
                    if (finished) return;
                    finished = true;
                    fullScreenShowing = false;
                    if (!destroyed) emit("closed", kind, placement, null);
                });
            }
            @Override public void onAdFailedToShowFullScreenContent(com.google.android.gms.ads.AdError error) {
                onUi(() -> {
                    if (finished) return;
                    finished = true;
                    fullScreenShowing = false;
                    if (!destroyed) emit("show_error", kind, placement, error.getMessage());
                });
            }
        };
    }

    private void loadNativeNow(String placement) {
        onUi(() -> {
            if (unavailable()) { emit("load_error", "native", placement, "activity_unavailable"); return; }
            ensureInitialized();
            releaseNative();
            nativePlacement = placement;
            int generation = ++nativeGeneration;
            new AdLoader.Builder(activity, placement).forNativeAd(ad -> onUi(() -> {
                if (generation != nativeGeneration) { ad.destroy(); return; }
                if (unavailable()) { ad.destroy(); emit("load_error", "native", placement, "activity_unavailable"); return; }
                nativeAd = ad;
                emit("loaded", "native", placement, null);
            })).withAdListener(new AdListener() {
                @Override public void onAdFailedToLoad(LoadAdError error) {
                    onUi(() -> {
                        if (generation == nativeGeneration)
                            emit("load_error", "native", placement, error.getMessage());
                    });
                }
                @Override public void onAdClicked() {
                    onUi(() -> {
                        if (!unavailable() && generation == nativeGeneration)
                            emit("clicked", "native", placement, null);
                    });
                }
            }).build().loadAd(new AdRequest.Builder().build());
        });
    }

    @Override public void showNative(String placement, int[] rect, boolean dark) {
        onUi(() -> {
            try { showNativeNow(placement, rect, dark); }
            catch (RuntimeException error) { emit("failed", "native", placement, error.getMessage()); }
        });
    }

    private void showNativeNow(String placement, int[] rect, boolean dark) {
        onUi(() -> {
            if (unavailable() || nativeAd == null || placement == null || !placement.equals(nativePlacement)
                    || rect == null || rect.length != 4) {
                emit("failed", "native", placement, "not_ready"); return;
            }
            ViewGroup content = activity.findViewById(android.R.id.content);
            if (content == null) { emit("failed", "native", placement, "surface_unavailable"); return; }
            int screenWidth = content.getWidth();
            int screenHeight = content.getHeight();
            int x = Math.max(0, Math.min(screenWidth, rect[0]));
            int y = Math.max(0, Math.min(screenHeight, rect[1]));
            int right = (int) Math.max(0L, Math.min((long) screenWidth, (long) rect[0] + Math.max(0, rect[2])));
            int bottom = (int) Math.max(0L, Math.min((long) screenHeight, (long) rect[1] + Math.max(0, rect[3])));
            if (right <= x || bottom <= y) { emit("failed", "native", placement, "invalid_rect"); return; }
            float density = activity.getResources().getDisplayMetrics().density;
            float widthDp = (right - x) / density;
            float heightDp = (bottom - y) / density;
            if (widthDp < 120f || heightDp < 180f) {
                emit("failed", "native", placement, "native_rect_too_small"); return;
            }
            removeNativeView();
            nativeContainer = new FrameLayout(activity);
            FrameLayout.LayoutParams params = new FrameLayout.LayoutParams(right - x, bottom - y, Gravity.TOP | Gravity.LEFT);
            params.leftMargin = x;
            params.topMargin = y;
            nativeContainer.setLayoutParams(params);
            nativeView = nativeCard(nativeAd, dark, heightDp);
            nativeContainer.addView(nativeView, new FrameLayout.LayoutParams(-1, -1));
            FrameLayout container = nativeContainer;
            final boolean[] shown = {false};
            container.addOnLayoutChangeListener((view, l, t, r, b, ol, ot, or, ob) -> container.post(() -> {
                if (!unavailable() && nativeContainer == container && container.isAttachedToWindow()
                        && container.getVisibility() == View.VISIBLE
                        && container.getWidth() > 0 && container.getHeight() > 0 && !shown[0]) {
                    shown[0] = true;
                    emit("shown", "native", placement, null);
                }
            }));
            content.addView(container);
        });
    }

    private NativeAdView nativeCard(NativeAd ad, boolean dark, float heightDp) {
        NativeAdView card = new NativeAdView(activity);
        card.setBackgroundColor(dark ? Color.rgb(28, 28, 30) : Color.WHITE);
        int foreground = dark ? Color.WHITE : Color.rgb(24, 24, 24);
        LinearLayout body = new LinearLayout(activity);
        body.setOrientation(LinearLayout.VERTICAL);
        float density = activity.getResources().getDisplayMetrics().density;
        int pad = Math.round(6 * density);
        body.setPadding(0, pad, 0, pad);
        card.addView(body, new FrameLayout.LayoutParams(-1, -1));
        LinearLayout header = new LinearLayout(activity);
        header.setOrientation(LinearLayout.HORIZONTAL);
        body.addView(header, new LinearLayout.LayoutParams(-1, Math.round(40 * density)));
        ImageView icon = new ImageView(activity);
        if (ad.getIcon() != null) icon.setImageDrawable(ad.getIcon().getDrawable());
        else icon.setVisibility(View.GONE);
        LinearLayout.LayoutParams iconParams = new LinearLayout.LayoutParams(Math.round(40 * density), Math.round(40 * density));
        iconParams.rightMargin = Math.round(6 * density);
        header.addView(icon, iconParams);
        card.setIconView(icon);
        LinearLayout titleBlock = new LinearLayout(activity);
        titleBlock.setOrientation(LinearLayout.VERTICAL);
        header.addView(titleBlock, new LinearLayout.LayoutParams(0, -1, 1));
        // Always disclose advertising; never replace SDK-managed click handling.
        TextView badge = label("Ad", foreground);
        badge.setTextSize(10);
        titleBlock.addView(badge, new LinearLayout.LayoutParams(-1, 0, 1));
        TextView headline = label(ad.getHeadline(), foreground);
        headline.setSingleLine(true);
        headline.setEllipsize(android.text.TextUtils.TruncateAt.END);
        headline.setTextSize(14);
        titleBlock.addView(headline, new LinearLayout.LayoutParams(-1, 0, 1));
        card.setHeadlineView(headline);
        TextView description = label(ad.getBody(), foreground);
        description.setMaxLines(2);
        description.setEllipsize(android.text.TextUtils.TruncateAt.END);
        description.setVisibility(ad.getBody() == null || heightDp < 280f ? View.GONE : View.VISIBLE);
        body.addView(description, new LinearLayout.LayoutParams(-1, -2));
        card.setBodyView(description);
        TextView advertiser = label(ad.getAdvertiser(), foreground);
        advertiser.setVisibility(ad.getAdvertiser() == null || heightDp < 210f ? View.GONE : View.VISIBLE);
        titleBlock.addView(advertiser, new LinearLayout.LayoutParams(-1, 0, 1));
        card.setAdvertiserView(advertiser);
        MediaView media = new MediaView(activity);
        media.setMinimumWidth(Math.round(120 * density));
        media.setMinimumHeight(Math.round(120 * density));
        if (ad.getMediaContent() != null) media.setMediaContent(ad.getMediaContent());
        body.addView(media, new LinearLayout.LayoutParams(-1, 0, 1));
        card.setMediaView(media);
        Button cta = new Button(activity);
        cta.setText(ad.getCallToAction());
        cta.setTextColor(foreground);
        cta.setBackgroundTintList(android.content.res.ColorStateList.valueOf(
                dark ? Color.rgb(60, 60, 64) : Color.rgb(228, 232, 240)));
        cta.setVisibility(ad.getCallToAction() == null || heightDp < 240f ? View.GONE : View.VISIBLE);
        body.addView(cta);
        card.setCallToActionView(cta);
        AdChoicesView choices = new AdChoicesView(activity);
        FrameLayout.LayoutParams choicesParams = new FrameLayout.LayoutParams(-2, -2, Gravity.TOP | Gravity.RIGHT);
        card.addView(choices, choicesParams);
        card.setAdChoicesView(choices);
        card.setNativeAd(ad);
        return card;
    }

    private TextView label(String value, int color) {
        TextView label = new TextView(activity);
        label.setText(value);
        label.setTextColor(color);
        return label;
    }

    @Override public void hideNative() {
        onUi(() -> {
            lifecycle.cancelLoad("native", "hidden");
            ++nativeGeneration;
            if (nativeAd == null) return;
            String placement = nativePlacement;
            releaseNative();
            ++nativeGeneration;
            emit("hidden", "native", placement, null);
        });
    }

    private void removeNativeView() {
        if (nativeView != null) { nativeView.destroy(); nativeView = null; }
        if (nativeContainer != null) {
            if (nativeContainer.getParent() instanceof ViewGroup)
                ((ViewGroup) nativeContainer.getParent()).removeView(nativeContainer);
            nativeContainer.removeAllViews();
            nativeContainer = null;
        }
    }

    private void releaseNative() {
        removeNativeView();
        if (nativeAd != null) { nativeAd.destroy(); nativeAd = null; }
        nativePlacement = null;
    }

    @Override public void destroy() {
        destroyed = true;
        onUi(() -> {
            lifecycle.cancelLoads("destroyed");
            lifecycle.finishShow("destroyed");
            fullScreenShowing = false;
            ++appOpenGeneration;
            ++rewardedInterstitialGeneration;
            ++nativeGeneration;
            appOpen = null;
            rewardedInterstitial = null;
            interstitial = null;
            rewarded = null;
            releaseNative();
            destroyBannerInternal(false);
        });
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

    private FullScreenContentCallback contentCallback(String kind, String placement) {
        return extendedContent(kind, placement);
    }

    private void emit(String event, String kind, String placement, String detail) {
        if ("show_error".equals(event) || "closed".equals(event) || "dismissed".equals(event)) fullScreenShowing = false;
        lifecycle.event(event, kind, placement, detail, 0);
    }

    /**
     * Rewarded callbacks carry explicit {@code reward_type}/{@code amount}
     * fields; {@code detail} stays for readers of the pre-M8.6 wire shape.
     */
    private void emitReward(String kind, String placement, String rewardType, int amount) {
        try {
            JSONObject json = new JSONObject()
                    .put("event", "rewarded")
                    .put("kind", kind)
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
