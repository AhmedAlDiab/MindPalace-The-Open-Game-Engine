/// `ClipboardManager`, `ClipData`, `InputMethodManager`, `EditText`, and text/IME stubs.
pub fn files() -> &'static [(&'static str, &'static str)] {
    &[
        (
            "android/content/ClipData.java",
            r#"package android.content;
public class ClipData {
    public static final class Item {
        private final CharSequence text;
        public Item(CharSequence text) { this.text = text; }
        public CharSequence coerceToText(Context ctx) { return text; }
    }
    private final Item[] items;
    public ClipData(Item... items) { this.items = items; }
    public int getItemCount() { return items == null ? 0 : items.length; }
    public Item getItemAt(int index) { return items[index]; }
}
"#,
        ),
        (
            "android/content/ClipboardManager.java",
            r#"package android.content;
public class ClipboardManager {
    public static ClipData nextClip;
    public ClipData getPrimaryClip() { return nextClip; }
}
"#,
        ),
        (
            "android/text/Editable.java",
            r#"package android.text;
public interface Editable extends CharSequence {}
"#,
        ),
        (
            "android/text/InputFilter.java",
            r#"package android.text;
public interface InputFilter {
    final class LengthFilter implements InputFilter {
        public final int max;
        public LengthFilter(int max) { this.max = max; }
    }
}
"#,
        ),
        (
            "android/text/TextWatcher.java",
            r#"package android.text;
public interface TextWatcher {
    void beforeTextChanged(CharSequence s, int start, int count, int after);
    void onTextChanged(CharSequence s, int start, int before, int count);
    void afterTextChanged(Editable s);
}
"#,
        ),
        (
            "android/view/KeyEvent.java",
            r#"package android.view;
public class KeyEvent {}
"#,
        ),
        (
            "android/view/inputmethod/EditorInfo.java",
            r#"package android.view.inputmethod;
public final class EditorInfo {
    public static final int IME_ACTION_DONE = 6;
}
"#,
        ),
        (
            "android/view/inputmethod/InputMethodManager.java",
            r#"package android.view.inputmethod;
import android.view.View;
public class InputMethodManager {
    public static final int SHOW_IMPLICIT = 1;
    public static int showCalls;
    public static int hideCalls;
    public boolean showSoftInput(View view, int flags) { showCalls++; return true; }
    public boolean hideSoftInputFromWindow(Object token, int flags) { hideCalls++; return true; }
}
"#,
        ),
        (
            "android/widget/EditText.java",
            r#"package android.widget;
import android.content.Context;
import android.text.*;
import android.view.KeyEvent;
public class EditText extends TextView {
    public interface OnEditorActionListener { boolean onEditorAction(TextView v, int actionId, KeyEvent event); }
    public static EditText lastCreated;
    private String value = "";
    private TextWatcher watcher;
    private OnEditorActionListener editorListener;
    public boolean singleLine;
    public int imeOptions;
    public InputFilter[] filters;
    public EditText(Context c) { super(c); lastCreated = this; }
    public void setSingleLine(boolean s) { super.setSingleLine(s); singleLine = s; }
    public void setImeOptions(int opts) { imeOptions = opts; }
    public void setHint(CharSequence h) {}
    public void setFilters(InputFilter[] f) { filters = f; }
    public void setText(CharSequence t) { value = t == null ? "" : t.toString(); }
    public CharSequence getText() { return value; }
    public void addTextChangedListener(TextWatcher w) { watcher = w; }
    public void setOnEditorActionListener(OnEditorActionListener l) { editorListener = l; }
    public boolean requestFocus() { return true; }
    public Object getWindowToken() { return this; }
    public void simulateType(String next) {
        value = next;
        if (watcher != null) {
            String v = value;
            Editable ed = new Editable() {
                public int length() { return v.length(); }
                public char charAt(int i) { return v.charAt(i); }
                public CharSequence subSequence(int s, int e) { return v.subSequence(s, e); }
                public String toString() { return v; }
            };
            watcher.afterTextChanged(ed);
        }
    }
    public void simulateDone() {
        if (editorListener != null) {
            editorListener.onEditorAction(this, android.view.inputmethod.EditorInfo.IME_ACTION_DONE, null);
        }
    }
}
"#,
        ),
    ]
}
