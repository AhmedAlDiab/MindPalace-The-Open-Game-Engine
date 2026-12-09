# GameActivity is referenced from the manifest and from native JNI lookups.
-keep class com.google.androidgamesdk.** { *; }

# The JNI bridge calls these by name from Rust: MainActivity.getEngineShim()
# plus the EngineShim methods resolved with GetMethodID / RegisterNatives.
-keepclassmembers class *MainActivity {
    public java.lang.Object getEngineShim();
}
-keep class **.EngineShim {
    public void dispatch(int, byte[]);
    static native void nativeOnEvent(int, byte[]);
    public void onNativeReady();
    public void releaseAudioFocus();
    public void onBackPressed();
}

-keepclasseswithmembernames class * {
    native <methods>;
}
