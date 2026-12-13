package com.mindpalace.m2;

/**
 * Advertisement adapter contract. Implemented only by feature source sets
 * (`AdMobAdapter` or `LevelPlayAdapter`); the base build has no
 * implementation and {@link EngineShim} never references an SDK class.
 */
public interface AdBridge {
    default boolean failLoad(String kind) { return false; }

    void loadInterstitial(String placement);

    void showInterstitial(String placement);

    void loadRewarded(String placement);

    void showRewarded(String placement);

    void loadAppOpen(String placement);
    void showAppOpen(String placement);
    void loadRewardedInterstitial(String placement);
    void showRewardedInterstitial(String placement);
    void loadNative(String placement);
    void showNative(String placement, int[] rect, boolean dark);
    void hideNative();
    default void onHostResume() { }
    default void onHostPause() { }
    default void destroy() { destroyBanner(); }

    /** Banner lifecycle (default no-ops; adapters override in C3). */
    default void loadBanner(String placement) { }

    default void showBanner(String placement) { }

    default void hideBanner() { }

    default void destroyBanner() { }
}
