package com.mindpalace.m2;

import android.app.Activity;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Context;
import android.text.Editable;
import android.text.InputFilter;
import android.text.TextWatcher;
import android.view.ViewGroup;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputMethodManager;
import android.widget.EditText;

import org.json.JSONException;
import org.json.JSONObject;

import java.nio.charset.StandardCharsets;

/**
 * Opt-in foreground-only clipboard read and single-line soft-keyboard IME bridge.
 * Requires zero Android permissions and never logs clipboard contents.
 */
final class InputBridgeHelper {
    static final int MAX_CLIPBOARD_BYTES = 4096;
    static final int MAX_IME_BYTES = 256;
    private static EditText activeInput;

    private InputBridgeHelper() {}

    static String readClipboard(Activity activity) {
        if (activity == null || activity.isFinishing() || activity.isDestroyed()) {
            return clipboardError("activity_unavailable");
        }
        // Android 10+ allows primary clip reads only while the activity has window focus.
        if (!activity.hasWindowFocus()) {
            return clipboardError("unfocused");
        }
        try {
            Object service = activity.getSystemService(Context.CLIPBOARD_SERVICE);
            if (!(service instanceof ClipboardManager cm)) {
                return clipboardError("clipboard_unavailable");
            }
            ClipData clip = cm.getPrimaryClip();
            if (clip == null || clip.getItemCount() <= 0) {
                return clipboardOk("");
            }
            CharSequence seq = clip.getItemAt(0).coerceToText(activity);
            String text = seq == null ? "" : truncateUtf8(seq.toString(), MAX_CLIPBOARD_BYTES);
            return clipboardOk(text);
        } catch (RuntimeException e) {
            return clipboardError("clipboard_failed");
        }
    }

    static void showIme(Activity activity, EngineShim shim, JSONObject json) {
        if (activity == null || activity.isFinishing() || activity.isDestroyed()) {
            return;
        }
        hide(activity);
        String initial = json == null ? "" : truncateUtf8(json.optString("initial", ""), MAX_IME_BYTES);
        String hint = json == null ? "" : truncateUtf8(json.optString("hint", ""), MAX_IME_BYTES);
        int requestedMax = json == null ? MAX_IME_BYTES : json.optInt("max_len", MAX_IME_BYTES);
        int maxLen = Math.max(1, Math.min(requestedMax, MAX_IME_BYTES));

        EditText edit = new EditText(activity);
        edit.setSingleLine(true);
        edit.setImeOptions(EditorInfo.IME_ACTION_DONE);
        edit.setHint(hint);
        edit.setFilters(new InputFilter[] { new InputFilter.LengthFilter(maxLen) });
        edit.setText(initial);
        edit.addTextChangedListener(new TextWatcher() {
            @Override public void beforeTextChanged(CharSequence s, int start, int count, int after) {}
            @Override public void onTextChanged(CharSequence s, int start, int before, int count) {}
            @Override public void afterTextChanged(Editable s) {
                String value = s == null ? "" : truncateUtf8(s.toString(), MAX_IME_BYTES);
                emitIme(shim, "text", value);
            }
        });
        edit.setOnEditorActionListener((v, actionId, event) -> {
            if (actionId == EditorInfo.IME_ACTION_DONE) {
                CharSequence s = v.getText();
                String value = s == null ? "" : truncateUtf8(s.toString(), MAX_IME_BYTES);
                emitIme(shim, "submit", value);
                hide(activity);
                return true;
            }
            return false;
        });

        ViewGroup root = activity.findViewById(android.R.id.content);
        if (root != null) {
            root.addView(edit, new ViewGroup.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.WRAP_CONTENT));
        }
        activeInput = edit;
        edit.requestFocus();
        Object immService = activity.getSystemService(Context.INPUT_METHOD_SERVICE);
        if (immService instanceof InputMethodManager imm) {
            imm.showSoftInput(edit, InputMethodManager.SHOW_IMPLICIT);
        }
    }

    static void hide(Activity activity) {
        EditText edit = activeInput;
        activeInput = null;
        if (edit == null) return;
        if (activity != null) {
            Object immService = activity.getSystemService(Context.INPUT_METHOD_SERVICE);
            if (immService instanceof InputMethodManager imm) {
                imm.hideSoftInputFromWindow(edit.getWindowToken(), 0);
            }
        }
        if (edit.getParent() instanceof ViewGroup parent) {
            parent.removeView(edit);
        }
    }

    static void emitCancel(EngineShim shim) {
        emitIme(shim, "cancel", "");
    }

    private static void emitIme(EngineShim shim, String kind, String text) {
        JSONObject obj = new JSONObject();
        try {
            obj.put("kind", kind);
            obj.put("text", text);
        } catch (JSONException ignored) {
            return;
        }
        shim.emitEvent(EventIds.IME_EVENT, obj.toString());
    }

    static String truncateUtf8(String input, int maxBytes) {
        byte[] bytes = input.getBytes(StandardCharsets.UTF_8);
        if (bytes.length <= maxBytes) return input;
        int end = maxBytes;
        while (end > 0 && (bytes[end] & 0xC0) == 0x80) end--;
        return new String(bytes, 0, end, StandardCharsets.UTF_8);
    }

    private static String clipboardOk(String text) {
        JSONObject obj = new JSONObject();
        try {
            obj.put("ok", true);
            obj.put("text", text);
        } catch (JSONException ignored) {
            return "{\"ok\":false,\"error\":\"json_error\"}";
        }
        return obj.toString();
    }

    private static String clipboardError(String error) {
        JSONObject obj = new JSONObject();
        try {
            obj.put("ok", false);
            obj.put("error", error);
        } catch (JSONException ignored) {
            return "{\"ok\":false,\"error\":\"json_error\"}";
        }
        return obj.toString();
    }
}
