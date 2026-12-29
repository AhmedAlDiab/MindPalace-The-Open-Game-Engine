package com.mindpalace.m2;

import android.os.Build;
import android.os.Bundle;
import android.view.View;
import android.view.WindowInsets;

import com.google.androidgamesdk.GameActivity;

import java.nio.ByteBuffer;
import java.nio.ByteOrder;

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
    private boolean hasSeenAnyDispatch;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        engineShim = new EngineShim(this);
        super.onCreate(savedInstanceState);
        dispatchColdLaunchInsets();
    }

    /**
     * Query initial system bar + display cutout insets synchronously before
     * frame 0 when {@code rootWindowInsets} is non-null, emit them to Rust via
     * {@link EventIds#INSETS}, and suppress only the initial pre-layout zero
     * dispatch so later immersive-mode zero transitions still propagate.
     */
    private void dispatchColdLaunchInsets() {
        if (getWindow() == null) return;
        View decor = getWindow().getDecorView();
        if (decor == null) return;
        WindowInsets root = decor.getRootWindowInsets();
        if (root != null && hasNonZeroInsets(root)) {
            hasColdLaunchInsets = true;
            emitWindowInsets(root);
            decor.dispatchApplyWindowInsets(root);
        }
        decor.setOnApplyWindowInsetsListener((view, insets) -> {
            boolean nonZero = hasNonZeroInsets(insets);
            if (!hasSeenAnyDispatch && hasColdLaunchInsets && !nonZero) {
                hasSeenAnyDispatch = true;
                return insets;
            }
            hasSeenAnyDispatch = true;
            if (nonZero) {
                hasColdLaunchInsets = true;
            }
            emitWindowInsets(insets);
            return view.onApplyWindowInsets(insets);
        });
    }

    private void emitWindowInsets(WindowInsets insets) {
        if (engineShim == null || insets == null) return;
        int[] values = extractInsets(insets);
        engineShim.emitEvent(
                EventIds.INSETS,
                encodeInsetsPayload(values[0], values[1], values[2], values[3]));
    }

    static byte[] encodeInsetsPayload(int left, int top, int right, int bottom) {
        return ByteBuffer.allocate(16)
                .order(ByteOrder.LITTLE_ENDIAN)
                .putFloat(left)
                .putFloat(top)
                .putFloat(right)
                .putFloat(bottom)
                .array();
    }

    private static int[] extractInsets(WindowInsets insets) {
        if (Build.VERSION.SDK_INT >= 30) {
            android.graphics.Insets bars = insets.getInsets(
                    WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout());
            return new int[]{bars.left, bars.top, bars.right, bars.bottom};
        }
        return new int[]{
                insets.getSystemWindowInsetLeft(),
                insets.getSystemWindowInsetTop(),
                insets.getSystemWindowInsetRight(),
                insets.getSystemWindowInsetBottom()
        };
    }

    private static boolean hasNonZeroInsets(WindowInsets insets) {
        int[] values = extractInsets(insets);
        return values[0] != 0 || values[1] != 0 || values[2] != 0 || values[3] != 0;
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
