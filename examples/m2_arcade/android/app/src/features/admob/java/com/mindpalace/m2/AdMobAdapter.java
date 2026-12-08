package com.mindpalace.m2;

import android.app.Activity;

import com.google.android.gms.ads.AdRequest;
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
    private InterstitialAd interstitial;
    private RewardedAd rewarded;

    public AdMobAdapter(Activity activity) {
        this.activity = activity;
        MobileAds.initialize(activity, initializationStatus -> { });
    }

    @Override
    public void loadInterstitial(String placement) {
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
        ad.show(activity, rewardItem -> emit("rewarded", "rewarded", placement, rewardItem.getType()));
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
}
