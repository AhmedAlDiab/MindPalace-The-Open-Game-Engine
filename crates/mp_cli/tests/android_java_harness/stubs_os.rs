/// Core OS, `androidx.security.crypto`, `TestSink`, and `FeatureRegistry` stubs.
pub fn files() -> &'static [(&'static str, &'static str)] {
    &[
        (
            "mp/harness/TestSink.java",
            r#"package mp.harness;
import java.nio.charset.StandardCharsets;
import java.util.*;
public final class TestSink {
    public static final class Event {
        public final int id;
        public final String text;
        public final byte[] raw;
        Event(int id, byte[] raw) {
            this.id = id;
            this.raw = raw == null ? new byte[0] : raw.clone();
            this.text = new String(this.raw, StandardCharsets.UTF_8);
        }
    }
    public static final List<Event> events = Collections.synchronizedList(new ArrayList<>());
    public static final List<String> logs = Collections.synchronizedList(new ArrayList<>());
    public static void record(int id, byte[] payload) { events.add(new Event(id, payload)); }
    public static void log(String level, String tag, String msg) { logs.add(level + ":" + tag + ":" + msg); }
    public static void clear() { events.clear(); logs.clear(); }
}
"#,
        ),
        (
            "mp/harness/FeatureRegistry.java",
            r#"package mp.harness;
import android.app.Activity;
public final class FeatureRegistry {
    public static boolean created;
    public static void create(Activity activity, EngineShim shim) { created = true; }
}
"#,
        ),
        (
            "mp/harness/R.java",
            r#"package mp.harness;
public final class R {
    public static final class string { public static final int levelplay_app_key = 1; }
}
"#,
        ),
        (
            "android/R.java",
            r#"package android;
public final class R { public static final class id { public static final int content = 1; } }
"#,
        ),
        (
            "android/os/Build.java",
            r#"package android.os;
public final class Build { public static final class VERSION { public static int SDK_INT = 35; } }
"#,
        ),
        (
            "android/os/SystemClock.java",
            r#"package android.os;
public final class SystemClock { public static long elapsedRealtime() { return 1000L; } }
"#,
        ),
        (
            "android/os/Looper.java",
            r#"package android.os;
public final class Looper {
    private static final Looper MAIN = new Looper();
    public static Looper getMainLooper() { return MAIN; }
    public static Looper myLooper() { return MAIN; }
}
"#,
        ),
        (
            "android/os/Handler.java",
            r#"package android.os;
public class Handler {
    public Handler(Looper looper) {}
    public boolean post(Runnable r) { if (r != null) r.run(); return true; }
    public boolean postDelayed(Runnable r, long delay) { return true; }
    public void removeCallbacks(Runnable r) {}
    public void removeCallbacksAndMessages(Object token) {}
}
"#,
        ),
        (
            "android/os/VibrationEffect.java",
            r#"package android.os;
public final class VibrationEffect {
    public static int oneShotCalls;
    public static int compositionCalls;
    public static void resetCounters() { oneShotCalls = 0; compositionCalls = 0; }
    public static VibrationEffect createOneShot(long ms, int amp) { oneShotCalls++; return new VibrationEffect(); }
    public static Composition startComposition() { return new Composition(); }
    public static final class Composition {
        public static final int PRIMITIVE_TICK = 0;
        public static final int PRIMITIVE_CLICK = 1;
        public static final int PRIMITIVE_LOW_TICK = 2;
        public static final int PRIMITIVE_THUD = 3;
        public Composition addPrimitive(int id, float scale) { return this; }
        public VibrationEffect compose() { compositionCalls++; return new VibrationEffect(); }
    }
}
"#,
        ),
        (
            "android/os/Vibrator.java",
            r#"package android.os;
public class Vibrator {
    public static boolean primitivesSupported = true;
    public static int areAllPrimitivesSupportedCalls;
    public boolean hasVibrator() { return true; }
    public boolean areAllPrimitivesSupported(int... primitiveIds) {
        areAllPrimitivesSupportedCalls++;
        return primitivesSupported;
    }
    public void vibrate(VibrationEffect effect) {}
}
"#,
        ),
        (
            "android/os/VibratorManager.java",
            r#"package android.os;
public class VibratorManager {
    private final Vibrator vibrator = new Vibrator();
    public Vibrator getDefaultVibrator() { return vibrator; }
}
"#,
        ),
        (
            "android/os/Bundle.java",
            r#"package android.os;
import java.util.HashMap;
import java.util.Map;
public class Bundle {
    private final Map<String, String> strings = new HashMap<>();
    public void putString(String key, String value) { strings.put(key, value); }
    public String getString(String key) { return strings.get(key); }
}
"#,
        ),
        (
            "android/content/pm/ApplicationInfo.java",
            r#"package android.content.pm;
import android.os.Bundle;
public class ApplicationInfo {
    public Bundle metaData = new Bundle();
}
"#,
        ),
        (
            "android/content/pm/PackageManager.java",
            r#"package android.content.pm;
public class PackageManager {
    public static final int GET_META_DATA = 128;
    public static class NameNotFoundException extends Exception {}
    public ApplicationInfo applicationInfo = new ApplicationInfo();
    public ApplicationInfo getApplicationInfo(String packageName, int flags) throws NameNotFoundException {
        return applicationInfo;
    }
}
"#,
        ),
        (
            "android/util/Log.java",
            r#"package android.util;
import mp.harness.TestSink;
public final class Log {
    public static int v(String t, String m) { TestSink.log("V", t, m); return 0; }
    public static int i(String t, String m) { TestSink.log("I", t, m); return 0; }
    public static int w(String t, String m) { TestSink.log("W", t, m); return 0; }
    public static int w(String t, String m, Throwable e) { TestSink.log("W", t, m); return 0; }
    public static int e(String t, String m) { TestSink.log("E", t, m); return 0; }
    public static int e(String t, String m, Throwable e) { TestSink.log("E", t, m); return 0; }
}
"#,
        ),
        (
            "android/util/Base64.java",
            r#"package android.util;
public final class Base64 {
    public static final int NO_WRAP = 2, URL_SAFE = 8, NO_PADDING = 1;
    public static String encodeToString(byte[] in, int flags) {
        return java.util.Base64.getUrlEncoder().withoutPadding().encodeToString(in);
    }
    public static byte[] decode(String in, int flags) { return java.util.Base64.getUrlDecoder().decode(in); }
}
"#,
        ),
        (
            "android/util/AtomicFile.java",
            r#"package android.util;
import java.io.*;
public class AtomicFile {
    private final File file;
    public AtomicFile(File file) { this.file = file; }
    public FileOutputStream startWrite() throws IOException {
        if (file.getParentFile() != null) file.getParentFile().mkdirs();
        return new FileOutputStream(file);
    }
    public void finishWrite(FileOutputStream s) { try { s.close(); } catch (IOException ignored) {} }
    public void failWrite(FileOutputStream s) { try { s.close(); } catch (IOException ignored) {} }
    public byte[] readFully() throws IOException { return java.nio.file.Files.readAllBytes(file.toPath()); }
    public void delete() { file.delete(); }
}
"#,
        ),
        (
            "android/util/DisplayMetrics.java",
            r#"package android.util;
public class DisplayMetrics { public float density = 1.0f; public int widthPixels = 1080; }
"#,
        ),
        (
            "android/security/keystore/KeyProperties.java",
            r#"package android.security.keystore;
public final class KeyProperties {
    public static final String KEY_ALGORITHM_AES = "AES", BLOCK_MODE_GCM = "GCM", ENCRYPTION_PADDING_NONE = "NoPadding";
    public static final int PURPOSE_ENCRYPT = 1, PURPOSE_DECRYPT = 2;
}
"#,
        ),
        (
            "android/security/keystore/KeyGenParameterSpec.java",
            r#"package android.security.keystore;
public final class KeyGenParameterSpec implements java.security.spec.AlgorithmParameterSpec {
    public static final class Builder {
        public Builder(String alias, int purposes) {}
        public Builder setBlockModes(String... modes) { return this; }
        public Builder setEncryptionPaddings(String... pads) { return this; }
        public Builder setKeySize(int size) { return this; }
        public Builder setRandomizedEncryptionRequired(boolean b) { return this; }
        public KeyGenParameterSpec build() { return new KeyGenParameterSpec(); }
    }
}
"#,
        ),
        (
            "androidx/security/crypto/MasterKey.java",
            r#"package androidx.security.crypto;
import android.content.Context;
public final class MasterKey {
    public enum KeyScheme { AES256_GCM }
    public static final class Builder {
        public Builder(Context c) {}
        public Builder setKeyScheme(KeyScheme s) { return this; }
        public MasterKey build() { return new MasterKey(); }
    }
}
"#,
        ),
        (
            "androidx/security/crypto/EncryptedSharedPreferences.java",
            r#"package androidx.security.crypto;
import android.content.*;
public final class EncryptedSharedPreferences {
    public enum PrefKeyEncryptionScheme { AES256_SIV }
    public enum PrefValueEncryptionScheme { AES256_GCM }
    public static SharedPreferences create(Context c, String n, MasterKey k, PrefKeyEncryptionScheme ks, PrefValueEncryptionScheme vs) {
        return new SharedPreferences();
    }
}
"#,
        ),
    ]
}
