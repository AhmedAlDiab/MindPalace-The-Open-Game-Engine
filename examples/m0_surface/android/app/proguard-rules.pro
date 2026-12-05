# GameActivity is referenced from the manifest and from native JNI lookups.
-keep class com.google.androidgamesdk.** { *; }
-keep class com.mindpalace.m0.MainActivity { *; }
-keep class androidx.appcompat.app.AppCompatActivity { *; }

# Native entry point expected by android-activity.
-keepclasseswithmembernames class * {
    native <methods>;
}
