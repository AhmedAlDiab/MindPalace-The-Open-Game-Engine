/// `android.app`, `android.content`, `android.view`, `android.widget`, `android.media`, and `android.graphics` stubs.
pub fn files() -> &'static [(&'static str, &'static str)] {
    &[
        (
            "android/net/Uri.java",
            r#"package android.net;
public final class Uri {
    private final String raw;
    private Uri(String raw) { this.raw = raw; }
    public static Uri parse(String s) { return new Uri(s == null ? "" : s); }
    public String getScheme() { int i = raw.indexOf(':'); return i > 0 ? raw.substring(0, i) : null; }
    @Override public String toString() { return raw; }
}
"#,
        ),
        (
            "android/content/Intent.java",
            r#"package android.content;
import android.net.Uri;
import java.util.*;
public class Intent {
    public static final String ACTION_VIEW = "android.intent.action.VIEW";
    public static final String ACTION_SEND = "android.intent.action.SEND";
    public static final String EXTRA_STREAM = "android.intent.extra.STREAM";
    public static final int FLAG_GRANT_READ_URI_PERMISSION = 1;
    public final String action;
    public final Uri data;
    public String type;
    public int flags;
    public final Map<String, Object> extras = new HashMap<>();
    public Intent() { this.action = ""; this.data = null; }
    public Intent(String action) { this.action = action; this.data = null; }
    public Intent(String action, Uri data) { this.action = action; this.data = data; }
    public Intent setType(String type) { this.type = type; return this; }
    public Intent putExtra(String key, Object val) { extras.put(key, val); return this; }
    public Intent addFlags(int flag) { this.flags |= flag; return this; }
    public static Intent createChooser(Intent target, CharSequence title) {
        Intent chooser = new Intent("android.intent.action.CHOOSER");
        chooser.extras.put("target", target);
        return chooser;
    }
}
"#,
        ),
        (
            "android/content/SharedPreferences.java",
            r#"package android.content;
import java.util.*;
public class SharedPreferences {
    public final Map<String, Object> data = new HashMap<>();
    public Map<String, ?> getAll() { return data; }
    public String getString(String k, String def) { Object v = data.get(k); return v instanceof String s ? s : def; }
    public Editor edit() { return new Editor(); }
    public final class Editor {
        public Editor putString(String k, String v) { data.put(k, v); return this; }
        public Editor remove(String k) { data.remove(k); return this; }
        public Editor clear() { data.clear(); return this; }
        public boolean commit() { return true; }
        public void apply() {}
    }
}
"#,
        ),
        (
            "android/content/Context.java",
            r#"package android.content;
import android.os.Vibrator;
public class Context {
    public static final String VIBRATOR_SERVICE = "vibrator", VIBRATOR_MANAGER_SERVICE = "vibrator_manager",
            AUDIO_SERVICE = "audio",
            CLIPBOARD_SERVICE = "clipboard", INPUT_METHOD_SERVICE = "input_method";
    private final ContentResolver resolver = new ContentResolver();
    private final ClipboardManager clipboard = new ClipboardManager();
    private final android.view.inputmethod.InputMethodManager imm = new android.view.inputmethod.InputMethodManager();
    public Object getSystemService(String name) {
        if (VIBRATOR_SERVICE.equals(name)) return new Vibrator();
        if (VIBRATOR_MANAGER_SERVICE.equals(name)) return new android.os.VibratorManager();
        if (CLIPBOARD_SERVICE.equals(name)) return clipboard;
        if (INPUT_METHOD_SERVICE.equals(name)) return imm;
        return null;
    }
    public Context getApplicationContext() { return this; }
    public ContentResolver getContentResolver() { return resolver; }
    public String getPackageName() { return "mp.harness"; }
    public java.io.File getFilesDir() {
        return new java.io.File(System.getProperty("java.io.tmpdir"), "mp-harness-files-" + ProcessHandle.current().pid());
    }
    public java.io.File getCacheDir() {
        return new java.io.File(System.getProperty("java.io.tmpdir"), "mp-harness-cache-" + ProcessHandle.current().pid());
    }
    public java.io.File getExternalFilesDir(String type) {
        return new java.io.File(getFilesDir(), type == null ? "ext" : type);
    }
    public boolean deleteSharedPreferences(String name) { return true; }
}
"#,
        ),
        (
            "android/content/res/ColorStateList.java",
            r#"package android.content.res;
public class ColorStateList { public static ColorStateList valueOf(int color) { return new ColorStateList(); } }
"#,
        ),
        (
            "android/content/res/Resources.java",
            r#"package android.content.res;
import android.util.DisplayMetrics;
public class Resources { public DisplayMetrics getDisplayMetrics() { return new DisplayMetrics(); } }
"#,
        ),
        (
            "android/text/TextUtils.java",
            r#"package android.text;
public final class TextUtils { public enum TruncateAt { END } }
"#,
        ),
        (
            "android/view/View.java",
            r#"package android.view;
public class View {
    public static final int VISIBLE = 0, GONE = 8;
    public interface OnApplyWindowInsetsListener { WindowInsets onApplyWindowInsets(View v, WindowInsets i); }
    public interface OnLayoutChangeListener { void onLayoutChange(View v, int l, int t, int r, int b, int ol, int ot, int or, int ob); }
    private int visibility = VISIBLE;
    public int getVisibility() { return visibility; }
    public void setVisibility(int v) { visibility = v; }
    public int getHeight() { return 100; }
    public int getWidth() { return 400; }
    public int getPaddingBottom() { return 0; }
    public void setPadding(int l, int t, int r, int b) {}
    public boolean isAttachedToWindow() { return true; }
    public ViewParent getParent() { return null; }
    public boolean isLayoutRequested() { return false; }
    public boolean post(Runnable r) { if (r != null) r.run(); return true; }
    public boolean postDelayed(Runnable r, long d) { return true; }
    public void performHapticFeedback(int c) {}
    public WindowInsets getRootWindowInsets() { return null; }
    public void setLayoutParams(ViewGroup.LayoutParams p) {}
    public void setMinimumWidth(int w) {}
    public void setMinimumHeight(int h) {}
    public void setBackground(android.graphics.drawable.GradientDrawable d) {}
    public void setBackgroundColor(int c) {}
    public void setClickable(boolean c) {}
    public void requestApplyInsets() {}
    public WindowInsets dispatchApplyWindowInsets(WindowInsets i) { return i; }
    public void setOnApplyWindowInsetsListener(OnApplyWindowInsetsListener l) {}
    public void addOnLayoutChangeListener(OnLayoutChangeListener l) {}
}
"#,
        ),
        (
            "android/view/ViewGroup.java",
            r#"package android.view;
public class ViewGroup extends View {
    public static class LayoutParams {
        public static final int MATCH_PARENT = -1, WRAP_CONTENT = -2;
        public LayoutParams(int w, int h) {}
    }
    public static class MarginLayoutParams extends LayoutParams {
        public int leftMargin, topMargin, rightMargin, bottomMargin;
        public MarginLayoutParams(int w, int h) { super(w, h); }
        public void setMargins(int l, int t, int r, int b) { leftMargin = l; topMargin = t; rightMargin = r; bottomMargin = b; }
    }
    public ViewParent getParent() { return null; }
    public void addView(View v) {}
    public void addView(View v, LayoutParams p) {}
    public void removeView(View v) {}
    public void removeAllViews() {}
}
"#,
        ),
        (
            "android/view/ViewParent.java",
            r#"package android.view;
public interface ViewParent { void removeView(View v); }
"#,
        ),
        (
            "android/view/Gravity.java",
            r#"package android.view;
public final class Gravity { public static final int TOP = 48, BOTTOM = 80, LEFT = 3, RIGHT = 5, START = 8388611, CENTER_HORIZONTAL = 1; }
"#,
        ),
        (
            "android/view/Window.java",
            r#"package android.view;
public class Window { private final View decor = new ViewGroup(); public View getDecorView() { return decor; } }
"#,
        ),
        (
            "android/view/WindowInsets.java",
            r#"package android.view;
public class WindowInsets {
    public static final class Type { public static int systemBars() { return 1; } public static int systemGestures() { return 2; } }
    public static final class Insets { public int bottom = 0; }
    public Insets getInsets(int mask) { return new Insets(); }
    public int getSystemWindowInsetBottom() { return 0; }
    public Insets getSystemGestureInsets() { return new Insets(); }
}
"#,
        ),
        (
            "android/view/HapticFeedbackConstants.java",
            r#"package android.view;
public final class HapticFeedbackConstants { public static final int CLOCK_TICK = 4, KEYBOARD_TAP = 3, LONG_PRESS = 0, VIRTUAL_KEY = 1; }
"#,
        ),
        (
            "android/window/OnBackInvokedCallback.java",
            r#"package android.window;
public interface OnBackInvokedCallback { void onBackInvoked(); }
"#,
        ),
        (
            "android/window/OnBackInvokedDispatcher.java",
            r#"package android.window;
public interface OnBackInvokedDispatcher {
    int PRIORITY_DEFAULT = 0;
    void registerOnBackInvokedCallback(int p, OnBackInvokedCallback c);
    void unregisterOnBackInvokedCallback(OnBackInvokedCallback c);
}
"#,
        ),
    ]
}
