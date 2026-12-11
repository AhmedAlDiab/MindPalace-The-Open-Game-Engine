import java.util.Properties

plugins {
    id("com.android.application")
}

android {
    namespace = "com.mindpalace.m0"
    compileSdk = 36
    ndkVersion = "28.2.13676358"

    defaultConfig {
        applicationId = "com.mindpalace.m0"
        minSdk = 27
        targetSdk = 36
        versionCode = 1
        versionName = "0.1.0"
    }

    buildTypes {
        release {
            // M0 ships local-only builds. The debug keystore makes the APK
            // installable; M3 replaces this with a real upload key.
            signingConfig = signingConfigs.getByName("debug")
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro",
            )
        }
    }

    splits {
        abi {
            // A universal APK would carry both native libraries (~6.7 MB).
            // Play delivers per-ABI splits anyway, so M0 measures the artifact
            // a device actually installs and keeps every APK under 5 MB.
            isEnable = true
            reset()
            include("arm64-v8a", "x86_64")
            isUniversalApk = false
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    buildFeatures {
        buildConfig = false
    }

    packaging {
        jniLibs {
            useLegacyPackaging = false
        }
    }

    lint {
        abortOnError = false
    }
}

dependencies {
    // GameActivity itself lives in `com.google.androidgamesdk` and extends
    // `androidx.appcompat.app.AppCompatActivity`, so appcompat is required even
    // though the AAR POM does not declare it.
    implementation("androidx.appcompat:appcompat:1.6.1")
    implementation("androidx.games:games-activity:4.4.0")
}

// Build the Rust .so files before Gradle packages jniLibs. Keeping this in
// Gradle means `./gradlew assembleRelease` is the single command.
val cargoNdkBuild by tasks.registering(Exec::class) {
    group = "rust"
    description = "Builds libm0_surface.so for arm64-v8a and x86_64 via cargo-ndk"

    val repoRoot = rootProject.projectDir.resolve("../..").canonicalFile
    workingDir = repoRoot

    // Resolve the NDK deterministically: env first, then local.properties.
    // (AGP 9 no longer exposes `android.ndkDirectory` to the Kotlin DSL.)
    val localProperties = Properties().apply {
        val file = rootProject.projectDir.resolve("local.properties")
        if (file.exists()) {
            file.inputStream().use { load(it) }
        }
    }
    val ndkHome = System.getenv("ANDROID_NDK_HOME")
        ?: System.getenv("ANDROID_NDK_ROOT")
        ?: localProperties.getProperty("sdk.dir")?.let { "$it/ndk/28.2.13676358" }
    if (ndkHome != null) {
        environment("ANDROID_NDK_HOME", ndkHome)
    }

    // cargo-ndk copies a `.so` only for a crate it actually compiled; a cached
    // build leaves the previous profile's library in place, so a debug build
    // followed by a release build would package (and 16 KB-check) the debug
    // library. Clear the output directory so every variant writes its own.
    val jniLibsDir = rootProject.projectDir.resolve("app/src/main/jniLibs")
    doFirst { delete(jniLibsDir) }
    commandLine(
        "cargo",
        "ndk",
        "-t", "arm64-v8a",
        "-t", "x86_64",
        "-o", rootProject.projectDir.resolve("app/src/main/jniLibs").absolutePath,
        "build",
        "--release",
        "-p", "m0_surface",
    )
}

tasks.named("preBuild") {
    dependsOn(cargoNdkBuild)
}
