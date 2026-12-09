# GameActivity is referenced from the manifest and from native JNI lookups.
-keep class com.google.androidgamesdk.** { *; }

# The JNI bridge calls these by name from Rust: MainActivity.getEngineShim()
# plus the EngineShim methods resolved with GetMethodID / RegisterNatives.
# NOTE: `*MainActivity` (single star) does NOT match the fully-qualified
# scaffolded name (com.<group>.<name>.MainActivity), so R8 renamed/removed
# getEngineShim and the bridge failed with MethodNotFound. `**` crosses dots.
-keep class **.MainActivity { *; }
-keep class **.EngineShim {
    public void dispatch(int, byte[]);
    static native void nativeOnEvent(int, byte[]);
    public void onNativeReady();
    public void releaseAudioFocus();
    public void onBackPressed();
}
# Encrypted storage runs on the EngineShim executor; keep the crypto helper
# whole so R8 cannot merge/strip parts of the JNI-initiated storage path.
-keep class **.StorageCrypto { *; }

-keepclasseswithmembernames class * {
    native <methods>;
}
