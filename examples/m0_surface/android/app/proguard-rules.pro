# GameActivity is referenced from the manifest and from native JNI lookups.
-keep class com.google.androidgamesdk.** { *; }
-keep class com.mindpalace.m0.MainActivity { *; }
-keep class androidx.appcompat.app.AppCompatActivity { *; }

# Strip verbose, debug and info calls. Keep warnings and errors for field diagnostics.
-assumenosideeffects class android.util.Log {
    public static int v(...);
    public static int d(...);
    public static int i(...);
}
# Native entry point expected by android-activity.
-keepclasseswithmembernames class * {
    native <methods>;
}
