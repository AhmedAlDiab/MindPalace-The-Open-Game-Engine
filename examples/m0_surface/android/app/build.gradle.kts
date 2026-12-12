import java.util.Properties

plugins {
    id("com.android.application")
}

val mpRelease = (findProperty("mpRelease") as String?)?.toBoolean()
val mpAbiSelection = providers.gradleProperty("mpAbis").getOrElse("all")
require(mpAbiSelection in setOf("all", "arm64-v8a", "x86_64")) { "invalid mpAbis" }
val mpAbis = if (mpAbiSelection == "all") listOf("arm64-v8a", "x86_64") else listOf(mpAbiSelection)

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
            include(*mpAbis.toTypedArray())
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

    sourceSets {
        getByName("main").jniLibs.setSrcDirs(emptyList<File>())
        getByName("debug").jniLibs.srcDir(layout.buildDirectory.dir("generated/mpJniLibs/debug").get().asFile)
        getByName("release").jniLibs.srcDir(layout.buildDirectory.dir("generated/mpJniLibs/release").get().asFile)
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
fun registerCargoNdkBuild(taskName: String, variant: String, defaultRelease: Boolean) =
    tasks.register(taskName, Exec::class.java) {
    group = "rust"
    description = "Builds libm0_surface.so for $variant via cargo-ndk"

    val repoRoot = rootProject.projectDir.resolve("../../..").canonicalFile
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
    val jniLibsDir = layout.buildDirectory.dir("generated/mpJniLibs/$variant").get().asFile
    outputs.dir(jniLibsDir)
    outputs.upToDateWhen { false }
    doFirst { delete(jniLibsDir) }
    val command = mutableListOf(
        "cargo",
        "ndk",
    )
    mpAbis.forEach { command += listOf("-t", it) }
    command += listOf(
        "--platform", "27",
        "-o", jniLibsDir.absolutePath,
        "build",
    )
    if (mpRelease ?: defaultRelease) {
        doFirst { require(mpAbiSelection == "all") { "release/AAB builds require mpAbis=all" } }
        command += "--release"
    }
    command += listOf("--lib", "-p", "m0_surface")
    commandLine(command)
}

val cargoNdkBuildDebug = registerCargoNdkBuild("cargoNdkBuildDebug", "debug", false)
val cargoNdkBuildRelease = registerCargoNdkBuild("cargoNdkBuildRelease", "release", true)

tasks.matching { it.name == "preDebugBuild" }.configureEach {
    dependsOn(cargoNdkBuildDebug)
}
tasks.matching { it.name == "preReleaseBuild" }.configureEach {
    dependsOn(cargoNdkBuildRelease)
}
