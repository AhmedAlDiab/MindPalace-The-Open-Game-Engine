import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.Properties
import java.util.zip.ZipFile
import javax.inject.Inject
import org.gradle.api.DefaultTask
import org.gradle.api.file.DirectoryProperty
import org.gradle.api.file.FileSystemOperations
import org.gradle.api.tasks.Input
import org.gradle.api.tasks.InputDirectory
import org.gradle.api.tasks.OutputDirectory
import org.gradle.api.tasks.PathSensitive
import org.gradle.api.tasks.PathSensitivity
import org.gradle.api.tasks.TaskAction

plugins {
    id("com.android.application")
}

// ---------------------------------------------------------------------------
// `mp build android` properties (all have defaults matching the in-repo
// example; direct Gradle builds use the same release checks as the CLI).
// ---------------------------------------------------------------------------

val mpProjectRoot = File((findProperty("mpProjectRoot") as String?)
    ?: rootProject.projectDir.resolve("..").canonicalPath).canonicalFile

val mpRepoRoot = (findProperty("mpRepoRoot") as String?)?.let { File(it).canonicalFile } ?: run {
    var dir: File? = mpProjectRoot
    while (dir != null && !(File(dir, "Cargo.toml").isFile &&
            File(dir, "Cargo.toml").readText().contains("[workspace]"))) {
        dir = dir.parentFile
    }
    dir ?: mpProjectRoot
}

val mpLibraryName = (findProperty("mpLibraryName") as String?) ?: "m4_hybrid_3d"
val mpAppId = (findProperty("mpAppId") as String?) ?: "com.mindpalace.m4"
val mpAppLabel = (findProperty("mpAppLabel") as String?) ?: "Hybrid 3D"
val mpAppName = (findProperty("mpAppName") as String?) ?: mpAppLabel
val mpVersionCode = ((findProperty("mpVersionCode") as String?) ?: "1").toInt()
val mpVersionName = (findProperty("mpVersionName") as String?) ?: "0.1.0"
val mpMinSdk = ((findProperty("mpMinSdk") as String?) ?: "27").toInt()
val mpTargetSdk = ((findProperty("mpTargetSdk") as String?) ?: "36").toInt()
// API level passed to cargo-ndk: the manifest minSdk (API 27 floor).
val mpNdkPlatform = (findProperty("mpNdkPlatform") as String?) ?: mpMinSdk.toString()
val mpOrientation = (findProperty("mpOrientation") as String?) ?: "portrait"
val mpRelease = (findProperty("mpRelease") as String?)?.toBoolean()
val mpAbiSelection = providers.gradleProperty("mpAbis").getOrElse("all")
require(mpAbiSelection in setOf("all", "arm64-v8a", "x86_64")) { "invalid mpAbis" }
val mpAbis = if (mpAbiSelection == "all") listOf("arm64-v8a", "x86_64") else listOf(mpAbiSelection)
val mpSplits = providers.gradleProperty("mpSplits").getOrElse("true").toBooleanStrict()
val mpVerifyVariant = providers.gradleProperty("mpVerifyVariant").getOrElse("debug")
require(mpVerifyVariant in setOf("debug", "release")) { "invalid mpVerifyVariant" }
val mpLocales = providers.gradleProperty("mpLocales").getOrElse("en")
    .split(',').map { it.trim() }.filter { it.isNotEmpty() }
require(mpAppId.split('.').let { parts -> parts.size >= 2 && parts.all {
    it.matches(Regex("[A-Za-z_][A-Za-z0-9_]*")) && !javax.lang.model.SourceVersion.isKeyword(it)
} }) { "invalid mpAppId package" }
require(mpLibraryName.matches(Regex("[A-Za-z_][A-Za-z0-9_]*"))) { "invalid mpLibraryName" }
require(listOf(mpAppLabel, mpAppName, mpVersionName).all { text ->
    text.codePoints().allMatch { it in 32..0xD7FF || it in 0xE000..0xFFFD || it in 0x10000..0x10FFFF }
}) { "invalid XML character in Android metadata" }
val mpFeatures = (findProperty("mpFeatures") as String?)
    .orEmpty()
    .split(',')
    .map { it.trim() }
    .filter { it.isNotEmpty() }
    .toSet()
if (mpFeatures.isNotEmpty()) {
    throw GradleException("m4_hybrid_3d does not support optional SDK features: ${mpFeatures.joinToString()}")
}

// ---------------------------------------------------------------------------
// Asset sync
// ---------------------------------------------------------------------------

abstract class SyncGameAssetsTask : DefaultTask() {
    @get:InputDirectory
    @get:PathSensitive(PathSensitivity.RELATIVE)
    abstract val assetsDir: DirectoryProperty

    @get:OutputDirectory
    abstract val outputDir: DirectoryProperty

    @get:Inject
    abstract val fs: FileSystemOperations

    @TaskAction
    fun syncAssets() {
        val out = outputDir.get().asFile
        fs.sync {
            into(out)
            from(assetsDir) {
                exclude("**/*.png", "**/*.ttf", "**/*.otf", "**/*.frames.json")
                into("assets")
            }
        }
    }
}

val syncGameAssets = tasks.register("syncGameAssets", SyncGameAssetsTask::class.java) {
    group = "rust"
    description = "Packages the baked MSDF HUD font for Android"

    assetsDir.set(mpProjectRoot.resolve("assets"))
    outputDir.set(layout.buildDirectory.dir("generated/mindpalaceAssets"))
}

// ---------------------------------------------------------------------------
// Android configuration
// ---------------------------------------------------------------------------

android {
    namespace = "com.mindpalace.m4"
    compileSdk = 36
    ndkVersion = "28.2.13676358"

    defaultConfig {
        applicationId = mpAppId
        minSdk = mpMinSdk
        targetSdk = mpTargetSdk
        versionCode = mpVersionCode
        versionName = mpVersionName
        manifestPlaceholders.putAll(
            mapOf(
                "mpAppLabel" to mpAppLabel,
                "mpAppName" to mpAppName,
                "mpOrientation" to mpOrientation,
            )
        )
    }

    // Release signing: android/keystore.properties (rootProject is the android/
    // directory, never android/app/) or MP_KEYSTORE_* environment variables.
    val keystorePropertiesFile = rootProject.file("keystore.properties")
    val keystoreProperties = Properties()
    val hasKeystoreFile = keystorePropertiesFile.isFile
    if (hasKeystoreFile) {
        keystorePropertiesFile.inputStream().use { keystoreProperties.load(it) }
    }
    fun keystoreValue(key: String): String? =
        keystoreProperties.getProperty(key)?.takeIf { it.isNotBlank() }

    val envStore = System.getenv("MP_KEYSTORE_PATH")?.takeIf { it.isNotBlank() }
    val envStorePassword = System.getenv("MP_KEYSTORE_PASSWORD")?.takeIf { it.isNotBlank() }
    val envKeyAlias = System.getenv("MP_KEY_ALIAS")?.takeIf { it.isNotBlank() }
    val envKeyPassword = System.getenv("MP_KEY_PASSWORD")?.takeIf { it.isNotBlank() }

    val fileSigning = hasKeystoreFile &&
        listOf("storeFile", "storePassword", "keyAlias", "keyPassword")
            .all { !keystoreValue(it).isNullOrBlank() }
    val envSigning = listOf(envStore, envStorePassword, envKeyAlias, envKeyPassword)
        .all { it != null }
    val hasReleaseSigning = fileSigning || envSigning
    val allowDebugSigning = (findProperty("mpAllowDebugSigning") as String?) == "true"

    fun checkReleaseInputs() {
        if (!hasReleaseSigning && !allowDebugSigning) {
            throw GradleException(
                "Release signing requires android/keystore.properties or the MP_KEYSTORE_* signing variables. " +
                    "Use -PmpAllowDebugSigning=true only for local, non-published builds.",
            )
        }
    }

    if (mpRelease == true) checkReleaseInputs()
    // Direct Gradle/Android Studio release builds may not pass -PmpRelease.
    tasks.matching { it.name == "preReleaseBuild" }.configureEach {
        doFirst { checkReleaseInputs() }
    }

    signingConfigs {
        if (hasReleaseSigning) {
            create("release") {
                storeFile = rootProject.file(
                    if (fileSigning) keystoreValue("storeFile")!! else envStore!!
                )
                storePassword = if (fileSigning) keystoreValue("storePassword")!! else envStorePassword!!
                keyAlias = if (fileSigning) keystoreValue("keyAlias")!! else envKeyAlias!!
                keyPassword = if (fileSigning) keystoreValue("keyPassword")!! else envKeyPassword!!
            }
        }
    }

    buildTypes {
        release {
            signingConfig = when {
                hasReleaseSigning -> signingConfigs.getByName("release")
                allowDebugSigning -> signingConfigs.getByName("debug")
                else -> null
            }
            isMinifyEnabled = true
            ndk {
                // Play Console native crash symbolication (release only).
                debugSymbolLevel = "SYMBOL_TABLE"
            }
            isShrinkResources = true
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro",
            )
        }
    }

    // ABI splits produce one APK per ABI; `mpSplits` is read above so the
    // release guard and this block agree. `mp build android --aab` passes
    // -PmpSplits=false because AGP forbids split APKs when building a bundle.
    if (mpSplits) {
        splits {
            abi {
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
        // No Prefab: android-activity compiles vendored GameActivity glue.
        prefab = false
    }

    packaging {
        resources {
            // Kotlin stdlib builtins are unused by this Java-only shell;
            // removing them plus stray version metadata trims the APK.
            excludes += setOf("kotlin/**", "DebugProbesKt.bin", "META-INF/*.version")
        }
        jniLibs {
            // Extracted/page-aligned .so packaging is required for 16 KB devices.
            useLegacyPackaging = false
        }
    }

    androidResources {
        // The example ships an English-only UI; localized appcompat strings
        // only inflate resources.arsc.
        localeFilters += mpLocales
    }

    sourceSets {
        // Do not let an ignored, stale legacy src/main/jniLibs tree satisfy an
        // APK build or the release alignment gate.
        getByName("main").jniLibs.setSrcDirs(emptyList<File>())
        getByName("debug").jniLibs.srcDir(layout.buildDirectory.dir("generated/mpJniLibs/debug").get().asFile)
        getByName("release").jniLibs.srcDir(layout.buildDirectory.dir("generated/mpJniLibs/release").get().asFile)
    }

    lint {
        abortOnError = false
    }
}

// ---------------------------------------------------------------------------
// Dependencies: SDKs are added only for their feature flag, so the base APK
// contains none of them.
// ---------------------------------------------------------------------------

dependencies {
    implementation("androidx.appcompat:appcompat:1.6.1")
    implementation("androidx.games:games-activity:4.4.0")
}

// ---------------------------------------------------------------------------
// Variant source wiring: only the baked font assets are generated.
// ---------------------------------------------------------------------------

androidComponents {
    onVariants { variant ->
        variant.sources.assets?.addGeneratedSourceDirectory(
            syncGameAssets,
            SyncGameAssetsTask::outputDir,
        )
    }
}

// ---------------------------------------------------------------------------
// Native build: a single cargo-ndk invocation is the only feature-passing
// path. 16 KB linker flags live in the workspace .cargo/config.toml.
// ---------------------------------------------------------------------------

fun registerCargoNdkBuild(taskName: String, variant: String, defaultRelease: Boolean) =
    tasks.register(taskName, Exec::class.java) {
    group = "rust"
    description = "Builds lib$mpLibraryName.so for $variant via cargo-ndk"

    workingDir = mpRepoRoot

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

    val jniLibsDir = layout.buildDirectory.dir("generated/mpJniLibs/$variant").get().asFile
    outputs.dir(jniLibsDir)
    // Gradle cannot model Cargo's selected features/profile and Rust source
    // graph as task inputs. Always invoke Cargo so changes never certify a
    // cached native output; Cargo itself still reuses its incremental cache.
    outputs.upToDateWhen { false }
    val command = mutableListOf(
        "cargo",
        "ndk",
    )
    mpAbis.forEach { command += listOf("-t", it) }
    command += listOf(
        "--platform", mpNdkPlatform,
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
    command += listOf("--lib", "-p", mpLibraryName)
    // cargo-ndk copies a `.so` only for a crate it actually compiled; a cached
    // build leaves the previous profile's library in place, so a debug build
    // followed by a release build would package (and 16 KB-check) the debug
    // library. Clear the output directory so every variant writes its own.
    doFirst { delete(jniLibsDir) }
    commandLine(command)
}

val cargoNdkBuildDebug = registerCargoNdkBuild("cargoNdkBuildDebug", "debug", false)
val cargoNdkBuildRelease = registerCargoNdkBuild("cargoNdkBuildRelease", "release", true)

tasks.matching { it.name == "preDebugBuild" }.configureEach {
    dependsOn(cargoNdkBuildDebug, syncGameAssets)
}
tasks.matching { it.name == "preReleaseBuild" }.configureEach {
    dependsOn(cargoNdkBuildRelease, syncGameAssets)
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
