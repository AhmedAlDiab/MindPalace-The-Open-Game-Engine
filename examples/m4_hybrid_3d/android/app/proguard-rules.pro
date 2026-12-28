# GameActivity is referenced from the manifest and from native JNI lookups.
-keep class com.google.androidgamesdk.** { *; }
-keep class com.mindpalace.m4.MainActivity { *; }
-keep class androidx.appcompat.app.AppCompatActivity { *; }

# The JNI bridge calls these by name from Rust.
-keepclassmembers class com.mindpalace.m4.MainActivity {
    public java.lang.Object getEngineShim();
}
-keep class com.mindpalace.m4.EngineShim {
    public void dispatch(int, byte[]);
    static native void nativeOnEvent(long, int, byte[]);
    public void onNativeReady(long);
    public void releaseAudioFocus();
    public void onBackPressed();
}
# Encrypted storage runs on the EngineShim executor. Member keeps preserve
# the exact surface EngineShim calls while letting R8 inline/merge private
# helpers (measured 2026-12-10: whole-class keep cost ~1.2 KB DEX).
-keep class com.mindpalace.m4.StorageCrypto {
    <init>(android.content.Context);
    byte[] read(java.lang.String);
    void write(java.lang.String, byte[]);
    void delete(java.lang.String);
    java.lang.String[] list();
    static java.lang.String jsonError(java.lang.String, java.lang.Exception);
}

# Strip verbose, debug and info calls. Keep warnings and errors for field diagnostics.
-assumenosideeffects class android.util.Log {
    public static int v(...);
    public static int d(...);
    public static int i(...);
}
-keepclasseswithmembernames class * {
    native <methods>;
}
