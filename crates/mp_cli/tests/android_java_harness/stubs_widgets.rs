/// `android.widget`, `android.media`, `android.graphics`, and `android.app.Activity` stubs.
pub fn files() -> &'static [(&'static str, &'static str)] {
    &[
        (
            "android/widget/FrameLayout.java",
            r#"package android.widget;
import android.content.Context;
import android.view.ViewGroup;
public class FrameLayout extends ViewGroup {
    public FrameLayout(Context c) {}
    public static class LayoutParams extends ViewGroup.MarginLayoutParams {
        public int gravity;
        public LayoutParams(int w, int h) { super(w, h); }
        public LayoutParams(int w, int h, int g) { super(w, h); gravity = g; }
    }
}
"#,
        ),
        (
            "android/widget/TextView.java",
            r#"package android.widget;
import android.content.Context;
import android.view.View;
public class TextView extends View {
    public TextView(Context c) {}
    public void setText(CharSequence t) {}
    public CharSequence getText() { return ""; }
    public void setTextColor(int c) {}
    public void setTextSize(float s) {}
    public void setMaxLines(int m) {}
    public void setSingleLine(boolean s) {}
    public void setEllipsize(android.text.TextUtils.TruncateAt where) {}
}
"#,
        ),
        (
            "android/widget/Button.java",
            r#"package android.widget;
import android.content.Context;
public class Button extends TextView {
    public Button(Context c) { super(c); }
    public void setBackgroundTintList(android.content.res.ColorStateList l) {}
}
"#,
        ),
        (
            "android/widget/ImageView.java",
            r#"package android.widget;
import android.content.Context;
import android.view.View;
public class ImageView extends View { public ImageView(Context c) {} public void setImageDrawable(Object d) {} }
"#,
        ),
        (
            "android/widget/LinearLayout.java",
            r#"package android.widget;
import android.content.Context;
import android.view.ViewGroup;
public class LinearLayout extends ViewGroup {
    public static final int VERTICAL = 1, HORIZONTAL = 0;
    public LinearLayout(Context c) {}
    public void setOrientation(int o) {}
    public void setPadding(int l, int t, int r, int b) {}
    public static class LayoutParams extends ViewGroup.MarginLayoutParams {
        public LayoutParams(int w, int h) { super(w, h); }
        public LayoutParams(int w, int h, float weight) { super(w, h); }
    }
}
"#,
        ),
        (
            "android/widget/Toast.java",
            r#"package android.widget;
import android.content.Context;
public final class Toast {
    public static final int LENGTH_SHORT = 0;
    public static Toast makeText(Context c, CharSequence t, int d) { return new Toast(); }
    public void show() {}
}
"#,
        ),
        (
            "android/graphics/Color.java",
            r#"package android.graphics;
public final class Color {
    public static final int WHITE = 0xFFFFFFFF;
    public static int rgb(int r, int g, int b) { return (0xFF << 24) | (r << 16) | (g << 8) | b; }
    public static int argb(int a, int r, int g, int b) { return (a << 24) | (r << 16) | (g << 8) | b; }
}
"#,
        ),
        (
            "android/graphics/drawable/GradientDrawable.java",
            r#"package android.graphics.drawable;
public class GradientDrawable { public void setColor(int c) {} public void setCornerRadius(float r) {} public void setStroke(int w, int c) {} }
"#,
        ),
        (
            "android/media/AudioAttributes.java",
            r#"package android.media;
public final class AudioAttributes {
    public static final int USAGE_GAME = 14, CONTENT_TYPE_SONIFICATION = 4;
    public static final class Builder {
        public Builder setUsage(int u) { return this; }
        public Builder setContentType(int c) { return this; }
        public AudioAttributes build() { return new AudioAttributes(); }
    }
}
"#,
        ),
        (
            "android/media/AudioFocusRequest.java",
            r#"package android.media;
public final class AudioFocusRequest {
    public static final class Builder {
        public Builder(int g) {}
        public Builder setAudioAttributes(AudioAttributes a) { return this; }
        public Builder setOnAudioFocusChangeListener(AudioManager.OnAudioFocusChangeListener l) { return this; }
        public AudioFocusRequest build() { return new AudioFocusRequest(); }
    }
}
"#,
        ),
        (
            "android/media/AudioManager.java",
            r#"package android.media;
public class AudioManager {
    public static final int AUDIOFOCUS_GAIN = 1, AUDIOFOCUS_LOSS = -1, AUDIOFOCUS_LOSS_TRANSIENT = -2, AUDIOFOCUS_LOSS_TRANSIENT_CAN_DUCK = -3, AUDIOFOCUS_REQUEST_GRANTED = 1;
    public interface OnAudioFocusChangeListener { void onAudioFocusChange(int focusChange); }
    public boolean isMusicActive() { return false; }
    public int requestAudioFocus(AudioFocusRequest r) { return AUDIOFOCUS_REQUEST_GRANTED; }
    public int abandonAudioFocusRequest(AudioFocusRequest r) { return AUDIOFOCUS_REQUEST_GRANTED; }
}
"#,
        ),
        (
            "android/app/Activity.java",
            r#"package android.app;
import android.content.*;
import android.view.*;
import android.window.*;
public class Activity extends Context {
    public boolean finishing, destroyed, hasFocus = true;
    public final Window window = new Window();
    public final android.content.pm.PackageManager packageManager = new android.content.pm.PackageManager();
    public Intent lastStartedIntent;
    public android.content.pm.PackageManager getPackageManager() { return packageManager; }
    public boolean isFinishing() { return finishing; }
    public boolean isDestroyed() { return destroyed; }
    public boolean hasWindowFocus() { return hasFocus; }
    public Window getWindow() { return window; }
    public void runOnUiThread(Runnable r) { if (r != null) r.run(); }
    public void startActivity(Intent i) { lastStartedIntent = i; }
    public boolean moveTaskToBack(boolean nonRoot) { return true; }
    public void finish() { finishing = true; }
    public void addContentView(View v, ViewGroup.LayoutParams p) {}
    public ViewGroup findViewById(int id) { return new android.widget.FrameLayout(this); }
    public android.content.res.Resources getResources() { return new android.content.res.Resources(); }
    public String getString(int id) { return "test_app_key"; }
    public OnBackInvokedDispatcher getOnBackInvokedDispatcher() {
        return new OnBackInvokedDispatcher() {
            public void registerOnBackInvokedCallback(int p, OnBackInvokedCallback c) {}
            public void unregisterOnBackInvokedCallback(OnBackInvokedCallback c) {}
        };
    }
}
"#,
        ),
    ]
}
