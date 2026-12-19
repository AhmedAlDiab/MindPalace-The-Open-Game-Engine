/// AdMob (`com.google.android.gms.ads`) stubs.
pub fn files() -> &'static [(&'static str, &'static str)] {
    &[
        (
            "com/google/android/gms/ads/AdError.java",
            r#"package com.google.android.gms.ads;
public class AdError { public String getMessage() { return "ad_error"; } }
"#,
        ),
        (
            "com/google/android/gms/ads/LoadAdError.java",
            r#"package com.google.android.gms.ads;
public class LoadAdError extends AdError {}
"#,
        ),
        (
            "com/google/android/gms/ads/AdRequest.java",
            r#"package com.google.android.gms.ads;
public class AdRequest { public static final class Builder { public AdRequest build() { return new AdRequest(); } } }
"#,
        ),
        (
            "com/google/android/gms/ads/AdListener.java",
            r#"package com.google.android.gms.ads;
public class AdListener { public void onAdLoaded() {} public void onAdFailedToLoad(LoadAdError e) {} public void onAdClicked() {} public void onAdOpened() {} }
"#,
        ),
        (
            "com/google/android/gms/ads/AdSize.java",
            r#"package com.google.android.gms.ads;
import android.content.Context;
public class AdSize {
    public static AdSize getCurrentOrientationAnchoredAdaptiveBannerAdSize(Context c, int w) { return new AdSize(); }
    public int getHeightInPixels(Context c) { return 100; }
}
"#,
        ),
        (
            "com/google/android/gms/ads/AdView.java",
            r#"package com.google.android.gms.ads;
import android.content.Context;
import android.view.View;
public class AdView extends View {
    public static AdListener lastListener;
    public AdView(Context c) {}
    public void setAdUnitId(String u) {}
    public void setAdSize(AdSize s) {}
    public void setAdListener(AdListener l) { lastListener = l; }
    public void loadAd(AdRequest r) {}
    public void resume() {}
    public void pause() {}
    public void destroy() {}
}
"#,
        ),
        (
            "com/google/android/gms/ads/FullScreenContentCallback.java",
            r#"package com.google.android.gms.ads;
public class FullScreenContentCallback {
    public void onAdShowedFullScreenContent() {}
    public void onAdDismissedFullScreenContent() {}
    public void onAdFailedToShowFullScreenContent(AdError e) {}
}
"#,
        ),
        (
            "com/google/android/gms/ads/MobileAds.java",
            r#"package com.google.android.gms.ads;
import android.content.Context;
public final class MobileAds {
    public interface OnInitializationCompleteListener { void onInitializationComplete(Object status); }
    public static void initialize(Context c, OnInitializationCompleteListener l) {}
}
"#,
        ),
        (
            "com/google/android/gms/ads/AdLoader.java",
            r#"package com.google.android.gms.ads;
import android.content.Context;
import com.google.android.gms.ads.nativead.NativeAd;
public class AdLoader {
    public static final class Builder {
        public Builder(Context c, String u) {}
        public Builder forNativeAd(NativeAd.OnNativeAdLoadedListener l) { return this; }
        public Builder withAdListener(AdListener l) { return this; }
        public AdLoader build() { return new AdLoader(); }
    }
    public void loadAd(AdRequest r) {}
}
"#,
        ),
        (
            "com/google/android/gms/ads/interstitial/InterstitialAd.java",
            r#"package com.google.android.gms.ads.interstitial;
import android.app.Activity;
import com.google.android.gms.ads.*;
public class InterstitialAd {
    public static void load(Activity a, String u, AdRequest r, InterstitialAdLoadCallback c) {}
    public void setFullScreenContentCallback(FullScreenContentCallback c) {}
    public void show(Activity a) {}
}
"#,
        ),
        (
            "com/google/android/gms/ads/interstitial/InterstitialAdLoadCallback.java",
            r#"package com.google.android.gms.ads.interstitial;
import com.google.android.gms.ads.LoadAdError;
public class InterstitialAdLoadCallback { public void onAdLoaded(InterstitialAd ad) {} public void onAdFailedToLoad(LoadAdError e) {} }
"#,
        ),
        (
            "com/google/android/gms/ads/rewarded/RewardItem.java",
            r#"package com.google.android.gms.ads.rewarded;
public interface RewardItem { String getType(); int getAmount(); }
"#,
        ),
        (
            "com/google/android/gms/ads/OnUserEarnedRewardListener.java",
            r#"package com.google.android.gms.ads;
import com.google.android.gms.ads.rewarded.RewardItem;
public interface OnUserEarnedRewardListener { void onUserEarnedReward(RewardItem r); }
"#,
        ),
        (
            "com/google/android/gms/ads/rewarded/RewardedAd.java",
            r#"package com.google.android.gms.ads.rewarded;
import android.app.Activity;
import com.google.android.gms.ads.*;
public class RewardedAd {
    public static void load(Activity a, String u, AdRequest r, RewardedAdLoadCallback c) {}
    public void setFullScreenContentCallback(FullScreenContentCallback c) {}
    public void show(Activity a, OnUserEarnedRewardListener l) {}
}
"#,
        ),
        (
            "com/google/android/gms/ads/rewarded/RewardedAdLoadCallback.java",
            r#"package com.google.android.gms.ads.rewarded;
import com.google.android.gms.ads.LoadAdError;
public class RewardedAdLoadCallback { public void onAdLoaded(RewardedAd ad) {} public void onAdFailedToLoad(LoadAdError e) {} }
"#,
        ),
        (
            "com/google/android/gms/ads/appopen/AppOpenAd.java",
            r#"package com.google.android.gms.ads.appopen;
import android.app.Activity;
import com.google.android.gms.ads.*;
public class AppOpenAd {
    public static class AppOpenAdLoadCallback { public void onAdLoaded(AppOpenAd ad) {} public void onAdFailedToLoad(LoadAdError e) {} }
    public static void load(Activity a, String u, AdRequest r, AppOpenAdLoadCallback c) {}
    public void setFullScreenContentCallback(FullScreenContentCallback c) {}
    public void show(Activity a) {}
}
"#,
        ),
        (
            "com/google/android/gms/ads/rewardedinterstitial/RewardedInterstitialAd.java",
            r#"package com.google.android.gms.ads.rewardedinterstitial;
import android.app.Activity;
import com.google.android.gms.ads.*;
public class RewardedInterstitialAd {
    public static void load(Activity a, String u, AdRequest r, RewardedInterstitialAdLoadCallback c) {}
    public void setFullScreenContentCallback(FullScreenContentCallback c) {}
    public void show(Activity a, OnUserEarnedRewardListener l) {}
}
"#,
        ),
        (
            "com/google/android/gms/ads/rewardedinterstitial/RewardedInterstitialAdLoadCallback.java",
            r#"package com.google.android.gms.ads.rewardedinterstitial;
import com.google.android.gms.ads.LoadAdError;
public class RewardedInterstitialAdLoadCallback { public void onAdLoaded(RewardedInterstitialAd ad) {} public void onAdFailedToLoad(LoadAdError e) {} }
"#,
        ),
        (
            "com/google/android/gms/ads/nativead/MediaView.java",
            r#"package com.google.android.gms.ads.nativead;
import android.content.Context;
import android.view.View;
public class MediaView extends View { public MediaView(Context c) {} public void setMediaContent(Object mc) {} }
"#,
        ),
        (
            "com/google/android/gms/ads/nativead/AdChoicesView.java",
            r#"package com.google.android.gms.ads.nativead;
import android.content.Context;
import android.view.View;
public class AdChoicesView extends View { public AdChoicesView(Context c) {} }
"#,
        ),
        (
            "com/google/android/gms/ads/nativead/NativeAd.java",
            r#"package com.google.android.gms.ads.nativead;
public class NativeAd {
    public interface OnNativeAdLoadedListener { void onNativeAdLoaded(NativeAd ad); }
    public static final class Image { public Object getDrawable() { return new Object(); } }
    public String getHeadline() { return "Headline"; }
    public String getBody() { return "Body"; }
    public String getAdvertiser() { return "Advertiser"; }
    public String getCallToAction() { return "Install"; }
    public Image getIcon() { return new Image(); }
    public Object getMediaContent() { return new Object(); }
    public void destroy() {}
}
"#,
        ),
        (
            "com/google/android/gms/ads/nativead/NativeAdView.java",
            r#"package com.google.android.gms.ads.nativead;
import android.content.Context;
import android.view.View;
import android.widget.FrameLayout;
public class NativeAdView extends FrameLayout {
    public NativeAdView(Context c) { super(c); }
    public void setHeadlineView(View v) {}
    public void setBodyView(View v) {}
    public void setAdvertiserView(View v) {}
    public void setCallToActionView(View v) {}
    public void setIconView(View v) {}
    public void setAdChoicesView(AdChoicesView v) {}
    public void setMediaView(MediaView v) {}
    public void setNativeAd(NativeAd ad) {}
    public void destroy() {}
}
"#,
        ),
    ]
}
