/// Unity LevelPlay (`com.unity3d.mediation`) stubs.
pub fn files() -> &'static [(&'static str, &'static str)] {
    &[
        (
            "com/unity3d/mediation/LevelPlay.java",
            r#"package com.unity3d.mediation;
import android.content.Context;
public final class LevelPlay {
    public static void init(Context c, LevelPlayInitRequest r, LevelPlayInitListener l) { l.onInitSuccess(new LevelPlayConfiguration()); }
}
"#,
        ),
        (
            "com/unity3d/mediation/LevelPlayConfiguration.java",
            r#"package com.unity3d.mediation;
public class LevelPlayConfiguration {}
"#,
        ),
        (
            "com/unity3d/mediation/LevelPlayInitError.java",
            r#"package com.unity3d.mediation;
public class LevelPlayInitError { public String getErrorMessage() { return "init_err"; } }
"#,
        ),
        (
            "com/unity3d/mediation/LevelPlayInitListener.java",
            r#"package com.unity3d.mediation;
public interface LevelPlayInitListener { void onInitSuccess(LevelPlayConfiguration c); void onInitFailed(LevelPlayInitError e); }
"#,
        ),
        (
            "com/unity3d/mediation/LevelPlayInitRequest.java",
            r#"package com.unity3d.mediation;
public class LevelPlayInitRequest {
    public static final class Builder { public Builder(String k) {} public LevelPlayInitRequest build() { return new LevelPlayInitRequest(); } }
}
"#,
        ),
        (
            "com/unity3d/mediation/LevelPlayAdInfo.java",
            r#"package com.unity3d.mediation;
public class LevelPlayAdInfo {}
"#,
        ),
        (
            "com/unity3d/mediation/LevelPlayAdError.java",
            r#"package com.unity3d.mediation;
public class LevelPlayAdError { public String getErrorMessage() { return "ad_err"; } }
"#,
        ),
        (
            "com/unity3d/mediation/LevelPlayAdSize.java",
            r#"package com.unity3d.mediation;
import android.content.Context;
public class LevelPlayAdSize {
    public static final LevelPlayAdSize BANNER = new LevelPlayAdSize();
    public static LevelPlayAdSize createAdaptiveAdSize(Context c) { return new LevelPlayAdSize(); }
    public int getHeight() { return 50; }
}
"#,
        ),
        (
            "com/unity3d/mediation/rewarded/LevelPlayReward.java",
            r#"package com.unity3d.mediation.rewarded;
public class LevelPlayReward { public String getName() { return "gem"; } public int getAmount() { return 5; } }
"#,
        ),
        (
            "com/unity3d/mediation/banner/LevelPlayBannerAdViewListener.java",
            r#"package com.unity3d.mediation.banner;
import com.unity3d.mediation.*;
public interface LevelPlayBannerAdViewListener {
    void onAdLoaded(LevelPlayAdInfo i);
    void onAdLoadFailed(LevelPlayAdError e);
    void onAdDisplayed(LevelPlayAdInfo i);
    void onAdDisplayFailed(LevelPlayAdInfo i, LevelPlayAdError e);
    void onAdClicked(LevelPlayAdInfo i);
}
"#,
        ),
        (
            "com/unity3d/mediation/banner/LevelPlayBannerAdView.java",
            r#"package com.unity3d.mediation.banner;
import android.content.Context;
import android.view.View;
import com.unity3d.mediation.LevelPlayAdSize;
public class LevelPlayBannerAdView extends View {
    public static LevelPlayBannerAdViewListener lastListener;
    public static final class Config {
        public static final class Builder { public Builder setAdSize(LevelPlayAdSize s) { return this; } public Config build() { return new Config(); } }
    }
    public LevelPlayBannerAdView(Context c, String u) {}
    public LevelPlayBannerAdView(Context c, String u, Config cfg) {}
    public void setAdSize(LevelPlayAdSize s) {}
    public void setBannerListener(LevelPlayBannerAdViewListener l) { lastListener = l; }
    public void loadAd() {}
    public void pauseAutoRefresh() {}
    public void resumeAutoRefresh() {}
    public void destroy() {}
}
"#,
        ),
        (
            "com/unity3d/mediation/interstitial/LevelPlayInterstitialAdListener.java",
            r#"package com.unity3d.mediation.interstitial;
import com.unity3d.mediation.*;
public interface LevelPlayInterstitialAdListener {
    void onAdLoaded(LevelPlayAdInfo i);
    void onAdLoadFailed(LevelPlayAdError e);
    void onAdDisplayed(LevelPlayAdInfo i);
    void onAdDisplayFailed(LevelPlayAdError e, LevelPlayAdInfo i);
    void onAdClosed(LevelPlayAdInfo i);
    void onAdClicked(LevelPlayAdInfo i);
}
"#,
        ),
        (
            "com/unity3d/mediation/interstitial/LevelPlayInterstitialAd.java",
            r#"package com.unity3d.mediation.interstitial;
import android.app.Activity;
public class LevelPlayInterstitialAd {
    public LevelPlayInterstitialAd(String u) {}
    public void setListener(LevelPlayInterstitialAdListener l) {}
    public void loadAd() {}
    public boolean isAdReady() { return false; }
    public void showAd(Activity a) {}
    public void showAd(Activity a, String p) {}
}
"#,
        ),
        (
            "com/unity3d/mediation/rewarded/LevelPlayRewardedAdListener.java",
            r#"package com.unity3d.mediation.rewarded;
import com.unity3d.mediation.*;
public interface LevelPlayRewardedAdListener {
    void onAdLoaded(LevelPlayAdInfo i);
    void onAdLoadFailed(LevelPlayAdError e);
    void onAdDisplayed(LevelPlayAdInfo i);
    void onAdDisplayFailed(LevelPlayAdError e, LevelPlayAdInfo i);
    void onAdRewarded(LevelPlayReward r, LevelPlayAdInfo i);
    void onAdClosed(LevelPlayAdInfo i);
    void onAdClicked(LevelPlayAdInfo i);
}
"#,
        ),
        (
            "com/unity3d/mediation/rewarded/LevelPlayRewardedAd.java",
            r#"package com.unity3d.mediation.rewarded;
import android.app.Activity;
public class LevelPlayRewardedAd {
    public LevelPlayRewardedAd(String u) {}
    public void setListener(LevelPlayRewardedAdListener l) {}
    public void loadAd() {}
    public boolean isAdReady() { return false; }
    public void showAd(Activity a) {}
    public void showAd(Activity a, String p) {}
}
"#,
        ),
    ]
}
