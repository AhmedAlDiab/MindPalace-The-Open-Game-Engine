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
    static native void nativeOnEvent(long, int, byte[]);
    public void onNativeReady(long);
    public void releaseAudioFocus();
    public void onBackPressed();
}
# Encrypted storage runs on the EngineShim executor. Member keeps preserve
# the exact surface EngineShim calls while letting R8 inline/merge private
# helpers (measured 2026-12-10: whole-class keep cost ~1.2 KB DEX).
-keep class **.StorageCrypto {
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
