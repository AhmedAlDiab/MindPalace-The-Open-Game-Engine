package com.mindpalace.m2;

import android.app.Activity;

import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.widget.FrameLayout;

import com.unity3d.mediation.LevelPlay;
import com.unity3d.mediation.LevelPlayAdError;
import com.unity3d.mediation.LevelPlayAdInfo;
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
    private final Activity activity;
    // SDK callbacks and Rust dispatches race on these caches, so they must be
    // concurrent maps (a HashMap can corrupt under concurrent put/remove).
    private final Map<String, LevelPlayInterstitialAd> interstitials = new ConcurrentHashMap<>();
    private final Map<String, LevelPlayRewardedAd> rewardedAds = new ConcurrentHashMap<>();
    private FrameLayout bannerContainer;
    private LevelPlayBannerAdView bannerView;
    private String bannerPlacement;
    private boolean initialized;
    private boolean initializing;
    private final Map<String, Runnable> pendingLoads = new LinkedHashMap<>();

    public LevelPlayAdapter(Activity activity) {
        this.activity = activity;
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
                        initializing = false;
                        initialized = true;
                        emit("initialized", "init", null, null);
                        Runnable[] loads = pendingLoads.values().toArray(new Runnable[0]);
                        pendingLoads.clear();
                        for (Runnable load : loads) load.run();
                    }

                    @Override
                    public void onInitFailed(LevelPlayInitError error) {
                        initializing = false;
                        pendingLoads.clear();
                        emit("init_error", "init", null, errorMessage(error == null ? null : error.getErrorMessage()));
                    }
                });
    }

    private void loadWhenInitialized(String key, String kind, String placement, Runnable load) {
        if (initialized) {
            load.run();
            return;
        }
        if (!pendingLoads.containsKey(key) && pendingLoads.size() >= 32) {
            emit("load_error", kind, placement, "initialization_queue_full");
            return;
        }
        pendingLoads.put(key, load);
        ensureInitialized();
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
                emit("loaded", "interstitial", placement, null);
            }

            @Override
            public void onAdLoadFailed(LevelPlayAdError error) {
                interstitials.remove(placement);
                emit("load_error", "interstitial", placement, errorMessage(error));
            }

            @Override
            public void onAdDisplayed(LevelPlayAdInfo adInfo) {
                emit("shown", "interstitial", placement, null);
            }

            @Override
            public void onAdDisplayFailed(LevelPlayAdError error, LevelPlayAdInfo adInfo) {
                emit("show_error", "interstitial", placement, errorMessage(error));
            }

            @Override
            public void onAdClosed(LevelPlayAdInfo adInfo) {
                interstitials.remove(placement);
                emit("dismissed", "interstitial", placement, null);
            }

            @Override
            public void onAdClicked(LevelPlayAdInfo adInfo) { }
        });
        interstitials.put(placement, ad);
        ad.loadAd();
    }

    @Override
    public void showInterstitial(String placement) {
        LevelPlayInterstitialAd ad = interstitials.get(placement);
        if (ad != null && ad.isAdReady()) {
            ad.showAd(activity);
        } else {
            emit("show_error", "interstitial", placement, "not loaded");
        }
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
                emit("loaded", "rewarded", placement, null);
            }

            @Override
            public void onAdLoadFailed(LevelPlayAdError error) {
                rewardedAds.remove(placement);
                emit("load_error", "rewarded", placement, errorMessage(error));
            }

            @Override
            public void onAdDisplayed(LevelPlayAdInfo adInfo) {
                emit("shown", "rewarded", placement, null);
            }

            @Override
            public void onAdRewarded(LevelPlayReward reward, LevelPlayAdInfo adInfo) {
                String name = reward == null ? "" : reward.getName();
                int amount = reward == null ? 0 : reward.getAmount();
                emitReward(placement, name, amount);
            }

            @Override
            public void onAdDisplayFailed(LevelPlayAdError error, LevelPlayAdInfo adInfo) {
                emit("show_error", "rewarded", placement, errorMessage(error));
            }

            @Override
            public void onAdClosed(LevelPlayAdInfo adInfo) {
                rewardedAds.remove(placement);
                emit("dismissed", "rewarded", placement, null);
            }

            @Override
            public void onAdClicked(LevelPlayAdInfo adInfo) { }
        });
        rewardedAds.put(placement, ad);
        ad.loadAd();
    }

    @Override
    public void showRewarded(String placement) {
        LevelPlayRewardedAd ad = rewardedAds.get(placement);
        if (ad != null && ad.isAdReady()) {
            ad.showAd(activity);
        } else {
            emit("show_error", "rewarded", placement, "not loaded");
        }
    }

    // ------------------------------------------------------------------
    // Banner (bottom overlay; height reported in physical px on load)
    // ------------------------------------------------------------------

    @Override
    public void loadBanner(String placement) {
        loadWhenInitialized("banner", "banner", placement, () -> loadBannerNow(placement));
    }

    private void loadBannerNow(String placement) {
        destroyBannerInternal();
        bannerPlacement = placement;
        bannerContainer = new FrameLayout(activity);
        bannerContainer.setLayoutParams(new FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));
        bannerContainer.setClickable(false);
        ViewGroup decor = (ViewGroup) activity.getWindow().getDecorView();
        if (bannerContainer.getParent() == null) {
            decor.addView(bannerContainer);
        }

        bannerView = new LevelPlayBannerAdView(activity, placement);
        bannerView.setBannerListener(new LevelPlayBannerAdViewListener() {
            @Override
            public void onAdLoaded(LevelPlayAdInfo adInfo) {
                LevelPlayBannerAdView loaded = bannerView;
                if (loaded == null) return;
                loaded.post(() -> {
                    if (bannerView == loaded) emitBanner("loaded", placement,
                            Math.max(loaded.getHeight(), loaded.getMeasuredHeight()), null);
                });
            }

            @Override
            public void onAdLoadFailed(LevelPlayAdError error) {
                emitBanner("load_error", placement, 0, errorMessage(error));
            }

            @Override
            public void onAdClicked(LevelPlayAdInfo adInfo) {
                if (bannerView != null) emitBanner("clicked", placement, bannerView.getHeight(), null);
            }

            @Override
            public void onAdDisplayed(LevelPlayAdInfo adInfo) {
                if (bannerView != null) emitBanner("shown", placement, bannerView.getHeight(), null);
            }

            @Override
            public void onAdDisplayFailed(LevelPlayAdInfo adInfo, LevelPlayAdError error) {
                // The banner loaded but could not be displayed: `show_error`,
                // matching the interstitial/rewarded failure vocabulary.
                emitBanner("show_error", placement, 0, errorMessage(error));
            }
        });
        FrameLayout.LayoutParams params = new FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        params.gravity = Gravity.BOTTOM | Gravity.CENTER_HORIZONTAL;
        bannerView.setLayoutParams(params);
        bannerView.setVisibility(View.GONE);
        bannerContainer.addView(bannerView);
        bannerView.loadAd();
    }

    @Override
    public void showBanner(String placement) {
        if (bannerView != null && placement.equals(bannerPlacement)) {
            bannerView.setVisibility(View.VISIBLE);
            emitBanner("shown", placement, bannerView.getHeight(), null);
        }
    }

    @Override
    public void hideBanner() {
        if (bannerView != null) {
            bannerView.setVisibility(View.GONE);
            emitBanner("hidden", bannerPlacement, 0, null);
        }
    }

    @Override
    public void destroyBanner() {
        pendingLoads.remove("banner");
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

    private static String errorMessage(LevelPlayAdError error) {
        return error == null ? "unknown" : error.getErrorMessage();
    }

    private static String errorMessage(String message) {
        return message == null ? "unknown" : message;
    }

    private static void emit(String event, String kind, String placement, String detail) {
        try {
            JSONObject json = new JSONObject()
                    .put("event", event)
                    .put("kind", kind);
            if (placement != null) {
                json.put("placement", placement);
            }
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
