import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.Properties
import java.util.zip.ZipFile
import org.gradle.api.DefaultTask
import org.gradle.api.file.DirectoryProperty
import org.gradle.api.tasks.InputDirectory
import org.gradle.api.tasks.PathSensitive
import org.gradle.api.tasks.PathSensitivity
import org.gradle.api.tasks.TaskAction

plugins {
    id("com.android.application")
}

val mpRelease = (findProperty("mpRelease") as String?)?.toBoolean()
val mpAbiSelection = providers.gradleProperty("mpAbis").getOrElse("all")
require(mpAbiSelection in setOf("all", "arm64-v8a", "x86_64")) { "invalid mpAbis" }
val mpAbis = if (mpAbiSelection == "all") listOf("arm64-v8a", "x86_64") else listOf(mpAbiSelection)
val mpSplits = providers.gradleProperty("mpSplits").getOrElse("true").toBooleanStrict()
val mpVerifyVariant = providers.gradleProperty("mpVerifyVariant").getOrElse("debug")
require(mpVerifyVariant in setOf("debug", "release")) { "invalid mpVerifyVariant" }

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

    if (mpSplits) {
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
        val mpBundleRequested = gradle.startParameter.taskNames.any { it.contains("bundle", ignoreCase = true) }
        doFirst {
            require(!mpBundleRequested || mpAbiSelection == "all") {
                "AAB builds require mpAbis=all"
            }
        }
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

// ---------------------------------------------------------------------------
// APK ELF completeness gate: rejects truncated section headers, out-of-bounds
// PT_LOAD segments, exact 1 MiB truncations, and missing/corrupt .so files.
// ---------------------------------------------------------------------------

abstract class VerifyApkTask : DefaultTask() {
    @get:InputDirectory
    @get:PathSensitive(PathSensitivity.RELATIVE)
    abstract val apkDir: DirectoryProperty

    private fun fail(apk: String, entry: String, reason: String): Nothing =
        throw GradleException("mp-verify: structural: $apk: $entry: $reason")

    private fun verifyElf(apk: String, entry: String, bytes: ByteArray) {
        val size = bytes.size.toLong()
        if (size < 64L) fail(apk, entry, "corrupt ELF")
        val buf = ByteBuffer.wrap(bytes).order(ByteOrder.LITTLE_ENDIAN)
        if (buf.get(0) != 0x7F.toByte() || buf.get(1) != 0x45.toByte() ||
            buf.get(2) != 0x4C.toByte() || buf.get(3) != 0x46.toByte() ||
            buf.get(4) != 2.toByte() || buf.get(5) != 1.toByte()
        ) {
            fail(apk, entry, "corrupt ELF")
        }
        val e_phoff = buf.getLong(0x20)
        val e_shoff = buf.getLong(0x28)
        val e_phentsize = buf.getShort(0x36).toLong() and 0xFFFFL
        val e_phnum = buf.getShort(0x38).toLong() and 0xFFFFL
        val e_shentsize = buf.getShort(0x3A).toLong() and 0xFFFFL
        val e_shnum = buf.getShort(0x3C).toLong() and 0xFFFFL
        if (e_shoff < 0L || e_shoff > size || e_shnum * e_shentsize > size - e_shoff) {
            fail(apk, entry, "truncated section headers")
        }
        if (e_phentsize < 56L || e_phoff < 0L || e_phoff > size ||
            e_phnum * e_phentsize > size - e_phoff
        ) {
            fail(apk, entry, "corrupt ELF")
        }
        var loadCount = 0
        for (index in 0L until e_phnum) {
            val base = (e_phoff + index * e_phentsize).toInt()
            // p_type == PT_LOAD (1)
            if (buf.getInt(base) == 1) {
                loadCount++
                val pOffset = buf.getLong(base + 8)
                val pFilesz = buf.getLong(base + 32)
                if (pOffset < 0L || pFilesz < 0L || pOffset > size || pFilesz > size - pOffset) {
                    fail(apk, entry, "PT_LOAD segment out of bounds")
                }
            }
        }
        if (loadCount == 0) fail(apk, entry, "no PT_LOAD segments")
        if (size % 1_048_576L == 0L) fail(apk, entry, "exact 1 MiB truncation")
    }

    @TaskAction
    fun verify() {
        val dir = apkDir.get().asFile
        val apks = (dir.listFiles { file -> file.isFile && file.extension == "apk" } ?: emptyArray())
            .sortedBy { it.name }
        if (apks.isEmpty()) throw GradleException("mp-verify: structural: verifyApk: no APK files in $dir")
        for (apk in apks) {
            ZipFile(apk).use { zip ->
                val libs = zip.entries().toList()
                    .filter { it.name.startsWith("lib/") && it.name.endsWith(".so") }
                    .sortedBy { it.name }
                if (libs.isEmpty()) throw GradleException("mp-verify: structural: ${apk.name}: no .so entries under lib/")
                for (lib in libs) {
                    verifyElf(apk.name, lib.name, zip.getInputStream(lib).use { it.readBytes() })
                }
            }
        }
    }
}

val verifyDebugApk = tasks.register<VerifyApkTask>("verifyDebugApk") {
    group = "verification"
    description = "Rejects truncated or incomplete ELF .so files in debug APKs"
    apkDir.set(layout.buildDirectory.dir("outputs/apk/debug"))
    outputs.upToDateWhen { false }
    onlyIf { project.tasks.findByName("assembleDebug")?.state?.failure == null }
}
val verifyReleaseApk = tasks.register<VerifyApkTask>("verifyReleaseApk") {
    group = "verification"
    description = "Rejects truncated or incomplete ELF .so files in release APKs"
    apkDir.set(layout.buildDirectory.dir("outputs/apk/release"))
    outputs.upToDateWhen { false }
    onlyIf { project.tasks.findByName("assembleRelease")?.state?.failure == null }
}
tasks.register("verifyApk") {
    group = "verification"
    description = "Builds and verifies the selected variant APK ELF completeness ($mpVerifyVariant)"
    val packagingTask = if (mpVerifyVariant == "release") "assembleRelease" else "assembleDebug"
    dependsOn(packagingTask)
    dependsOn(if (mpVerifyVariant == "release") verifyReleaseApk else verifyDebugApk)
}
tasks.matching { it.name == "assembleDebug" }.configureEach { finalizedBy(verifyDebugApk) }
tasks.matching { it.name == "assembleRelease" }.configureEach { finalizedBy(verifyReleaseApk) }
