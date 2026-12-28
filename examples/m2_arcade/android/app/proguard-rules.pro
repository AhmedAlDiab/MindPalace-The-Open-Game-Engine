# GameActivity is referenced from the manifest and from native JNI lookups.
-keep class com.google.androidgamesdk.** { *; }

# AdMob's WorkManager persistence and App Startup use reflection.
# Gate every keep on WorkManager, including App Startup (also used by base).
-if class androidx.work.impl.WorkDatabase
-keep class androidx.room.RoomDatabase { *; }
-if class androidx.work.impl.WorkDatabase
-keep class androidx.work.impl.WorkDatabase { *; }
-if class androidx.work.impl.WorkDatabase
-keep class androidx.work.impl.WorkDatabase_Impl { *; }
-if class androidx.work.impl.WorkDatabase
-keep class * extends androidx.work.ListenableWorker {
    public <init>(android.content.Context, androidx.work.WorkerParameters);
}
-if class androidx.work.impl.WorkDatabase
-keep class * implements androidx.startup.Initializer {
    public <init>();
}
-keep class com.mindpalace.m2.MainActivity { *; }
-keep class androidx.appcompat.app.AppCompatActivity { *; }

# The JNI bridge calls these by name from Rust: MainActivity.getEngineShim()
# plus the EngineShim methods resolved with GetMethodID / RegisterNatives.
-keepclassmembers class com.mindpalace.m2.MainActivity {
    public java.lang.Object getEngineShim();
}
-keep class com.mindpalace.m2.EngineShim {
    public void dispatch(int, byte[]);
    static native void nativeOnEvent(long, int, byte[]);
    public void onNativeReady(long);
    public void releaseAudioFocus();
    public void onBackPressed();
}
# Encrypted storage runs on the EngineShim executor. Member keeps preserve
# the exact surface EngineShim calls while letting R8 inline/merge private
# helpers (measured 2026-12-10: whole-class keep cost ~1.2 KB DEX).
-keep class com.mindpalace.m2.StorageCrypto {
    <init>(android.content.Context);
    byte[] read(java.lang.String);
    void write(java.lang.String, byte[]);
    void delete(java.lang.String);
    java.lang.String[] list();
    static java.lang.String jsonError(java.lang.String, java.lang.Exception);
}

# Feature adapters are only referenced from the generated FeatureRegistry;
# keep their bridge interfaces so R8 cannot strip the injected instances.
-keep class com.mindpalace.m2.AdBridge { *; }
-keep class com.mindpalace.m2.BillingBridge { *; }
-keep class com.mindpalace.m2.GamesBridge { *; }
-keep class com.mindpalace.m2.*Adapter { *; }

# Strip verbose, debug and info calls. Keep warnings and errors for field diagnostics.
-assumenosideeffects class android.util.Log {
    public static int v(...);
    public static int d(...);
    public static int i(...);
}
-keepclasseswithmembernames class * {
    native <methods>;
}
