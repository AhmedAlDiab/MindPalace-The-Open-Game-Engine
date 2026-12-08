# GameActivity is referenced from the manifest and from native JNI lookups.
-keep class com.google.androidgamesdk.** { *; }
-keep class com.mindpalace.m4.MainActivity { *; }
-keep class androidx.appcompat.app.AppCompatActivity { *; }

-keepclasseswithmembernames class * {
    native <methods>;
}