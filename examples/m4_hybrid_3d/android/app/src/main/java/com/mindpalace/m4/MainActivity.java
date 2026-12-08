package com.mindpalace.m4;

import com.google.androidgamesdk.GameActivity;

/**
 * Loads libm4_hybrid_3d.so and delegates the surface lifecycle to the Rust
 * host. No JNI bridge or feature adapters: M4 is 3D-only.
 */
public final class MainActivity extends GameActivity {
    static {
        System.loadLibrary("m4_hybrid_3d");
    }
}