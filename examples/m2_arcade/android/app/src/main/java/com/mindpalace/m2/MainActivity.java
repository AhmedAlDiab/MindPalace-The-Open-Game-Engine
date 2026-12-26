package com.mindpalace.m2;

import android.os.Build;
import android.os.Bundle;
import android.view.View;
import android.view.WindowInsets;

import com.google.androidgamesdk.GameActivity;

/**
 * Loads the native library and delegates the surface lifecycle to the Rust
 * host.
 *
 * <p>The {@link EngineShim} is created <em>before</em> {@code super.onCreate}
 * because GameActivity can invoke the Rust {@code android_on_create} entry
 * point during it, and that entry point calls {@link #getEngineShim()}.
 */
public final class MainActivity extends GameActivity {
    private EngineShim engineShim;
    private boolean hasColdLaunchInsets;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        engineShim = new EngineShim(this);
        super.onCreate(savedInstanceState);
        dispatchColdLaunchInsets();
    }

    /**
     * Query initial system bar + display cutout insets synchronously before
     * frame 0 when {@code rootWindowInsets} is non-null, and avoid letting a
     * pre-layout zero dispatch clobber already-fetched cold-launch insets.
     */
    private void dispatchColdLaunchInsets() {
        if (getWindow() == null) return;
        View decor = getWindow().getDecorView();
        if (decor == null) return;
        WindowInsets root = decor.getRootWindowInsets();
        if (root != null && hasNonZeroInsets(root)) {
            hasColdLaunchInsets = true;
            decor.dispatchApplyWindowInsets(root);
        }
        decor.setOnApplyWindowInsetsListener((view, insets) -> {
            if (hasColdLaunchInsets && !hasNonZeroInsets(insets)) {
                return insets;
            }
            if (hasNonZeroInsets(insets)) {
                hasColdLaunchInsets = true;
            }
            return view.onApplyWindowInsets(insets);
        });
    }

    private static boolean hasNonZeroInsets(WindowInsets insets) {
        if (Build.VERSION.SDK_INT >= 30) {
            android.graphics.Insets bars = insets.getInsets(
                    WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout());
            return bars.left != 0 || bars.top != 0 || bars.right != 0 || bars.bottom != 0;
        }
        return insets.getSystemWindowInsetLeft() != 0
                || insets.getSystemWindowInsetTop() != 0
                || insets.getSystemWindowInsetRight() != 0
                || insets.getSystemWindowInsetBottom() != 0;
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
