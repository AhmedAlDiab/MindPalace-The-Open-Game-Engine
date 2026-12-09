package com.mindpalace.m4;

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
    /** System back gesture/button, JVM to engine. */
    public static final int BACK_PRESS = 0x0006;
    /** Encrypted storage result, JVM to engine. */
    public static final int STORAGE_EVENT = 0x0007;
    /** Engine to JVM: move the activity to the background. */
    public static final int EXIT_TO_HOME = 0x0008;

    // Encrypted storage commands: 0x0009-0x000F
    public static final int STORAGE_READ = 0x0009;
    public static final int STORAGE_WRITE = 0x000A;
    public static final int STORAGE_DELETE = 0x000B;
    public static final int STORAGE_LIST = 0x000C;

    // AudioFocus payload codes (one byte), mirroring mp_platform::AudioFocus.
    public static final int FOCUS_GAIN = 0;
    public static final int FOCUS_LOSS = 1;
    public static final int FOCUS_LOSS_TRANSIENT = 2;
    public static final int FOCUS_LOSS_TRANSIENT_CAN_DUCK = 3;
    public static final int FOCUS_LOSS_PERMANENT = 4;
}
