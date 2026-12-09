# GameActivity is referenced from the manifest and from native JNI lookups.
-keep class com.google.androidgamesdk.** { *; }
-keep class com.mindpalace.m2.MainActivity { *; }
-keep class androidx.appcompat.app.AppCompatActivity { *; }

# The JNI bridge calls these by name from Rust: MainActivity.getEngineShim()
# plus the EngineShim methods resolved with GetMethodID / RegisterNatives.
-keepclassmembers class com.mindpalace.m2.MainActivity {
    public java.lang.Object getEngineShim();
}
-keep class com.mindpalace.m2.EngineShim {
    public void dispatch(int, byte[]);
    static native void nativeOnEvent(int, byte[]);
    public void onNativeReady();
    public void releaseAudioFocus();
    public void onBackPressed();
}
# Encrypted storage runs on the EngineShim executor; keep the crypto helper
# whole so R8 cannot merge/strip parts of the JNI-initiated storage path.
-keep class com.mindpalace.m2.StorageCrypto { *; }

# Feature adapters are only referenced from the generated FeatureRegistry;
# keep their bridge interfaces so R8 cannot strip the injected instances.
-keep class com.mindpalace.m2.AdBridge { *; }
-keep class com.mindpalace.m2.BillingBridge { *; }
-keep class com.mindpalace.m2.GamesBridge { *; }
-keep class com.mindpalace.m2.*Adapter { *; }

-keepclasseswithmembernames class * {
    native <methods>;
}
