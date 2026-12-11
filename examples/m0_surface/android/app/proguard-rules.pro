# GameActivity is referenced from the manifest and from native JNI lookups.
-keep class com.google.androidgamesdk.** { *; }
-keep class com.mindpalace.m0.MainActivity { *; }
-keep class androidx.appcompat.app.AppCompatActivity { *; }

# Native entry point expected by android-activity.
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
