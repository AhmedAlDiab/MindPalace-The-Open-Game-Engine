# GameActivity is referenced from the manifest and from native JNI lookups.
-keep class com.google.androidgamesdk.** { *; }

# The JNI bridge calls these by name from Rust: MainActivity.getEngineShim()
# plus the EngineShim methods resolved with GetMethodID / RegisterNatives.
# NOTE: `*MainActivity` (single star) does NOT match the fully-qualified
# scaffolded name (com.<group>.<name>.MainActivity), so R8 renamed/removed
# getEngineShim and the bridge failed with MethodNotFound. `**` crosses dots.
# Member keep (not whole-class): the manifest references the class, this rule
# only has to pin getEngineShim's name/signature for the JNI lookup.
-keepclassmembers class **.MainActivity {
    public java.lang.Object getEngineShim();
}
-keep class **.EngineShim {
    public void dispatch(int, byte[]);
    static native void nativeOnEvent(int, byte[]);
    public void onNativeReady();
    public void releaseAudioFocus();
    public void onBackPressed();
}
# Encrypted storage runs on the EngineShim executor. Member keeps preserve
# the exact surface EngineShim calls while letting R8 inline/merge private
# helpers (measured 2026-12-10: whole-class keep cost ~1.2 KB DEX).
-keep class **.StorageCrypto {
    public <init>(android.content.Context);
    byte[] read(java.lang.String);
    void write(java.lang.String, byte[]);
    void delete(java.lang.String);
    java.lang.String[] list();
    static java.lang.String jsonError(java.lang.String);
}

# Release builds strip Java-side logging: each android.util.Log call is dead
# weight in classes.dex (the storage bridge logs key names too). Declaring the
# methods side-effect free lets R8 delete the calls and their string constants.
# Rust `log` output is unaffected; Java logs are debug-only.
-assumenosideeffects class android.util.Log {
    public static int v(...);
    public static int d(...);
    public static int i(...);
    public static int w(...);
    public static int e(...);
    public static int wtf(...);
}

-keepclasseswithmembernames class * {
    native <methods>;
}
