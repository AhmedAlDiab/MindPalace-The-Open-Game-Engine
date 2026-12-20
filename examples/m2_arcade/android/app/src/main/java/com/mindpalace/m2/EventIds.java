package com.mindpalace.m2;

/**
 * JNI message IDs shared with the Rust side (`mp_platform::MessageId`). The
 * numeric values are the wire contract: never renumber them.
 */
public final class EventIds {
    private EventIds() {}

    // Core: 0x0001-0x000F
    public static final int HAPTIC = 0x0001;
    public static final int AUDIO_FOCUS = 0x0002;
    public static final int INSETS = 0x0003;
    public static final int OPEN_URL = 0x0004;
    public static final int TOAST = 0x0005;
    public static final int BACK_PRESS = 0x0006;
    public static final int STORAGE_EVENT = 0x0007;
    public static final int EXIT_TO_HOME = 0x0008;

    // Encrypted storage commands: 0x0009-0x000F
    public static final int STORAGE_READ = 0x0009;
    public static final int STORAGE_WRITE = 0x000A;
    public static final int STORAGE_DELETE = 0x000B;
    public static final int STORAGE_LIST = 0x000C;
    /** Engine to JVM: close the activity. */
    public static final int FINISH_ACTIVITY = 0x000D;
    /** Engine to JVM: flush every pending storage write. */
    public static final int STORAGE_FLUSH = 0x000E;
    /** Engine to JVM: tactile primitive, payload [primitive, intensity]. */
    public static final int HAPTIC_PRIMITIVE = 0x000F;

    // Ads: 0x0010-0x001F
    public static final int AD_LOAD_INTERSTITIAL = 0x0010;
    public static final int AD_SHOW_INTERSTITIAL = 0x0011;
    public static final int AD_SHOW_REWARDED = 0x0012;
    public static final int AD_LOAD_REWARDED = 0x0013;
    // UMP consent commands and their single result event.
    public static final int CONSENT_REQUEST = 0x0014;
    public static final int CONSENT_STATUS = 0x0015;
    public static final int CONSENT_PRIVACY_OPTIONS = 0x0016;
    public static final int CONSENT_EVENT = 0x0017;
    // Banner commands (engine to JVM) and their result event.
    public static final int AD_LOAD_BANNER = 0x0018;
    public static final int AD_SHOW_BANNER = 0x0019;
    public static final int AD_HIDE_BANNER = 0x001A;
    public static final int AD_DESTROY_BANNER = 0x001B;
    public static final int BANNER_EVENT = 0x001C;
    public static final int AD_EVENT = 0x001F;

    // Extended ad commands. Existing IDs remain stable.
    public static final int AD_LOAD_APP_OPEN = 0x0040;
    public static final int AD_SHOW_APP_OPEN = 0x0041;
    public static final int AD_LOAD_REWARDED_INTERSTITIAL = 0x0042;
    public static final int AD_SHOW_REWARDED_INTERSTITIAL = 0x0043;
    public static final int AD_LOAD_NATIVE = 0x0044;
    public static final int AD_SHOW_NATIVE = 0x0045;
    public static final int AD_HIDE_NATIVE = 0x0046;
    /** Engine to JVM: encode, save, and/or share a captured RGBA screenshot. */
    public static final int SCREENSHOT_HANDLE = 0x0048;
    /** JVM to engine: UTF-8 JSON screenshot save/share result. */
    public static final int SCREENSHOT_RESULT = 0x0049;
    /** Engine to JVM: opt-in foreground clipboard read. */
    public static final int CLIPBOARD_READ = 0x004A;
    /** JVM to engine: UTF-8 JSON clipboard read reply. */
    public static final int CLIPBOARD_RESULT = 0x004B;
    /** Engine to JVM: show single-line soft keyboard input. */
    public static final int IME_SHOW = 0x004C;
    /** Engine to JVM: hide single-line soft keyboard input. */
    public static final int IME_HIDE = 0x004D;
    /** JVM to engine: UTF-8 JSON single-line IME event. */
    public static final int IME_EVENT = 0x004E;

    // Billing: 0x0020-0x002F
    public static final int BILLING_QUERY_PRODUCTS = 0x0020;
    public static final int BILLING_PURCHASE = 0x0021;
    public static final int BILLING_RESTORE = 0x0022;
    public static final int BILLING_ACKNOWLEDGE = 0x0023;
    public static final int BILLING_CONSUME = 0x0024;
    public static final int BILLING_RESULT = 0x002F;

    // Play Games Services v2: 0x0030-0x003F
    public static final int GPGS_SIGN_IN = 0x0030;
    public static final int GPGS_AUTH_RESULT = 0x0031;
    public static final int GPGS_UNLOCK_ACHIEVEMENT = 0x0032;
    public static final int GPGS_INCREMENT_ACHIEVEMENT = 0x0033;
    public static final int GPGS_SHOW_ACHIEVEMENTS = 0x0034;
    public static final int GPGS_SUBMIT_SCORE = 0x0035;
    public static final int GPGS_SHOW_LEADERBOARD = 0x0036;
    public static final int GPGS_SUBMIT_EVENT = 0x0037;
    // Saved-game snapshots. Every result returns on GPGS_OP_RESULT.
    public static final int GPGS_SNAPSHOT_OPEN = 0x0038;
    public static final int GPGS_SNAPSHOT_READ = 0x0039;
    public static final int GPGS_SNAPSHOT_COMMIT = 0x003A;
    public static final int GPGS_OP_RESULT = 0x003F;

    // AudioFocus payload codes (one byte), mirroring mp_platform::AudioFocus.
    public static final int FOCUS_GAIN = 0;
    public static final int FOCUS_LOSS = 1;
    public static final int FOCUS_LOSS_TRANSIENT = 2;
    public static final int FOCUS_LOSS_TRANSIENT_CAN_DUCK = 3;
    public static final int FOCUS_LOSS_PERMANENT = 4;
}
