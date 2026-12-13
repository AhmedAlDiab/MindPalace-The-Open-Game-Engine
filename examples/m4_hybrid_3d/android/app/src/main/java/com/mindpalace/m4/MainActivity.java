package com.mindpalace.m4;

import android.os.Bundle;

import com.google.androidgamesdk.GameActivity;

/**
 * Loads libm4_hybrid_3d.so and delegates the surface lifecycle to the Rust
 * host.
 *
 * <p>The {@link EngineShim} is created <em>before</em> {@code super.onCreate}
 * because GameActivity can invoke the Rust {@code android_on_create} entry
 * point during it, and that entry point calls {@link #getEngineShim()}.
 */
public final class MainActivity extends GameActivity {
    private EngineShim engineShim;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        engineShim = new EngineShim(this);
        super.onCreate(savedInstanceState);
    }

    /**
     * Called from Rust via JNI. Deliberately returns {@code Object} so the
     * native bridge never hardcodes this class descriptor.
     */
    public Object getEngineShim() {
        return engineShim;
    }

    @Override
    protected void onResume() {
        super.onResume();
        if (engineShim != null) {
            engineShim.onActivityResume();
        }
    }

    @Override
    protected void onPause() {
        if (engineShim != null) engineShim.onActivityPause();
        super.onPause();
    }

    @Override
    public void onWindowFocusChanged(boolean hasFocus) {
        super.onWindowFocusChanged(hasFocus);
        if (engineShim != null) {
            engineShim.onWindowFocusChanged(hasFocus);
        }
    }

    @Override
    public void onBackPressed() {
        // API 27-32 fallback for OnBackInvokedCallback (API 33+ registers it).
        if (engineShim != null) {
            engineShim.onBackPressed();
            return;
        }
        super.onBackPressed();
    }

    @Override
    protected void onDestroy() {
        if (engineShim != null) {
            engineShim.onDestroy();
        }
        super.onDestroy();
    }
}
