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
    static native void nativeOnEvent(int, byte[]);
    public void onNativeReady();
    public void releaseAudioFocus();
    public void onBackPressed();
}
# Encrypted storage runs on the EngineShim executor; keep the crypto helper
# whole so R8 cannot merge/strip parts of the JNI-initiated storage path.
-keep class com.mindpalace.m4.StorageCrypto { *; }

-keepclasseswithmembernames class * {
    native <methods>;
}