package com.mindpalace.m0;

import com.google.androidgamesdk.GameActivity;

/**
 * A Java-only Activity. GameActivity's onCreate loads libm0_surface.so via the
 * android.app.lib_name manifest meta-data and hands control to android_main().
 *
 * Keeping this class empty avoids depending on the AGP built-in Kotlin plugin
 * while still proving the exact Java surface the production app will use.
 */
public final class MainActivity extends GameActivity {
}
