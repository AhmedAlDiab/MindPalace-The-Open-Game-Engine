/// `org.json` and `com.google.android.ump` stubs.
pub fn files() -> &'static [(&'static str, &'static str)] {
    &[
        (
            "org/json/JSONException.java",
            r#"package org.json;
public class JSONException extends Exception { public JSONException(String m) { super(m); } }
"#,
        ),
        (
            "org/json/JSONArray.java",
            r#"package org.json;
import java.util.*;
public class JSONArray {
    final List<Object> list = new ArrayList<>();
    public JSONArray put(Object v) { list.add(v); return this; }
    public int length() { return list.size(); }
    public String optString(int i, String def) { Object v = i >= 0 && i < list.size() ? list.get(i) : null; return v == null ? def : String.valueOf(v); }
    public int optInt(int i, int def) { Object v = i >= 0 && i < list.size() ? list.get(i) : null; return v instanceof Number n ? n.intValue() : def; }
    @Override public String toString() {
        StringBuilder sb = new StringBuilder("[");
        for (int i = 0; i < list.size(); i++) {
            if (i > 0) sb.append(',');
            sb.append(JSONObject.serializeValue(list.get(i)));
        }
        return sb.append(']').toString();
    }
}
"#,
        ),
        (
            "org/json/JSONObject.java",
            r#"package org.json;
import java.util.*;
public class JSONObject {
    private final Map<String, Object> map = new LinkedHashMap<>();
    public JSONObject() {}
    public JSONObject(String raw) throws JSONException {
        if (raw == null || raw.trim().isEmpty() || !raw.trim().startsWith("{")) throw new JSONException("bad json");
        String s = raw.trim();
        if (s.equals("{}")) return;
        String inner = s.substring(1, s.length() - 1).trim();
        for (String part : inner.split(",(?=(?:[^\"]*\"[^\"]*\")*[^\"]*$)")) {
            int colon = part.indexOf(':');
            if (colon < 0) continue;
            String k = unquote(part.substring(0, colon).trim());
            String v = part.substring(colon + 1).trim();
            if (v.equals("null")) map.put(k, null);
            else if (v.equals("true")) map.put(k, Boolean.TRUE);
            else if (v.equals("false")) map.put(k, Boolean.FALSE);
            else if (v.startsWith("\"")) map.put(k, unquote(v));
            else try { map.put(k, Long.parseLong(v)); } catch (NumberFormatException e) { map.put(k, v); }
        }
    }
    private static String unquote(String s) {
        return s.startsWith("\"") && s.endsWith("\"") && s.length() >= 2
                ? s.substring(1, s.length() - 1).replace("\\\"", "\"") : s;
    }
    public JSONObject put(String k, Object v) throws JSONException { map.put(k, v); return this; }
    public JSONObject put(String k, int v) throws JSONException { map.put(k, v); return this; }
    public JSONObject put(String k, long v) throws JSONException { map.put(k, v); return this; }
    public JSONObject put(String k, boolean v) throws JSONException { map.put(k, v); return this; }
    public Object remove(String k) { return map.remove(k); }
    public boolean has(String k) { return map.containsKey(k); }
    public boolean isNull(String k) { return map.get(k) == null; }
    public String optString(String k, String def) { Object v = map.get(k); return v == null ? def : String.valueOf(v); }
    public int optInt(String k, int def) { Object v = map.get(k); return v instanceof Number n ? n.intValue() : def; }
    public long optLong(String k, long def) { Object v = map.get(k); return v instanceof Number n ? n.longValue() : def; }
    public boolean optBoolean(String k, boolean def) { Object v = map.get(k); return v instanceof Boolean b ? b : def; }
    public JSONArray optJSONArray(String k) { Object v = map.get(k); return v instanceof JSONArray a ? a : null; }
    public static String quote(String s) { return s == null ? "\"\"" : "\"" + s.replace("\\", "\\\\").replace("\"", "\\\"") + "\""; }
    static String serializeValue(Object v) {
        if (v == null) return "null";
        if (v instanceof String s) return quote(s);
        if (v instanceof Number || v instanceof Boolean || v instanceof JSONObject || v instanceof JSONArray) return v.toString();
        return quote(v.toString());
    }
    @Override public String toString() {
        StringBuilder sb = new StringBuilder("{");
        boolean first = true;
        for (Map.Entry<String, Object> e : map.entrySet()) {
            if (!first) sb.append(',');
            first = false;
            sb.append(quote(e.getKey())).append(':').append(serializeValue(e.getValue()));
        }
        return sb.append('}').toString();
    }
}
"#,
        ),
        (
            "com/google/android/ump/FormError.java",
            r#"package com.google.android.ump;
public class FormError { public String getMessage() { return "err"; } public int getErrorCode() { return 1; } }
"#,
        ),
        (
            "com/google/android/ump/ConsentRequestParameters.java",
            r#"package com.google.android.ump;
public class ConsentRequestParameters {
    public static final class Builder { public ConsentRequestParameters build() { return new ConsentRequestParameters(); } }
}
"#,
        ),
        (
            "com/google/android/ump/ConsentInformation.java",
            r#"package com.google.android.ump;
import android.app.Activity;
public class ConsentInformation {
    public enum PrivacyOptionsRequirementStatus { NOT_REQUIRED, REQUIRED }
    public interface OnConsentInfoUpdateSuccessListener { void onConsentInfoUpdateSuccess(); }
    public interface OnConsentInfoUpdateFailureListener { void onConsentInfoUpdateFailure(FormError e); }
    public boolean canRequestAds() { return true; }
    public PrivacyOptionsRequirementStatus getPrivacyOptionsRequirementStatus() { return PrivacyOptionsRequirementStatus.NOT_REQUIRED; }
    public void requestConsentInfoUpdate(Activity a, ConsentRequestParameters p, OnConsentInfoUpdateSuccessListener ok, OnConsentInfoUpdateFailureListener fail) {
        ok.onConsentInfoUpdateSuccess();
    }
}
"#,
        ),
        (
            "com/google/android/ump/UserMessagingPlatform.java",
            r#"package com.google.android.ump;
import android.app.Activity;
public final class UserMessagingPlatform {
    public interface OnConsentFormDismissedListener { void onConsentFormDismissed(FormError e); }
    public static ConsentInformation getConsentInformation(Activity a) { return new ConsentInformation(); }
    public static void loadAndShowConsentFormIfRequired(Activity a, OnConsentFormDismissedListener l) { l.onConsentFormDismissed(null); }
    public static void showPrivacyOptionsForm(Activity a, OnConsentFormDismissedListener l) { l.onConsentFormDismissed(null); }
}
"#,
        ),
    ]
}
