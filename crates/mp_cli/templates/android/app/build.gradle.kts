import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.Properties
import java.util.zip.ZipFile
import javax.inject.Inject
import org.gradle.api.DefaultTask
import org.gradle.api.file.DirectoryProperty
import org.gradle.api.file.FileSystemOperations
import org.gradle.api.file.RegularFileProperty
import org.gradle.api.tasks.InputDirectory
import org.gradle.api.tasks.OutputDirectory
import org.gradle.api.tasks.PathSensitive
import org.gradle.api.tasks.PathSensitivity
import org.gradle.api.tasks.TaskAction

plugins {
    id("com.android.application")
}

// ---------------------------------------------------------------------------
// `mp build android` properties. Defaults are relative to this project so a
// direct Gradle build uses the same release checks as the CLI.
// ---------------------------------------------------------------------------

val mpProjectRoot = File((findProperty("mpProjectRoot") as String?)
    ?: rootProject.projectDir.resolve("..").canonicalPath).canonicalFile

val mpRepoRoot = (findProperty("mpRepoRoot") as String?)?.let { File(it).canonicalFile } ?: run {
    // Walk up to the Cargo *workspace* manifest, not merely the nearest
    // Cargo.toml: a `--template rust` project keeps its own manifest at the
    // project root, and building from there would ignore the workspace
    // `.cargo/config.toml` (and its 16 KB link flags).
    var dir: File? = mpProjectRoot
    while (dir != null && !(File(dir, "Cargo.toml").isFile &&
            File(dir, "Cargo.toml").readText().contains("[workspace]"))) {
        dir = dir.parentFile
    }
    dir ?: mpProjectRoot
}

// Cargo package to build. `mp` passes `mp_player` for data-only projects, or
// the project package for `--template rust` projects.
val mpCargoPackage = (findProperty("mpCargoPackage") as String?)
    ?: (findProperty("mpLibraryName") as String?)
    ?: "mp_player"

val mpLibraryName = (findProperty("mpLibraryName") as String?) ?: mpCargoPackage
val mpAppId = (findProperty("mpAppId") as String?) ?: "__APP_ID__"
val mpAppLabel = (findProperty("mpAppLabel") as String?) ?: "__APP_LABEL__"
val mpAppName = (findProperty("mpAppName") as String?) ?: mpAppLabel
val mpVersionCode = ((findProperty("mpVersionCode") as String?) ?: "1").toInt()
val mpVersionName = (findProperty("mpVersionName") as String?) ?: "0.1.0"
val mpMinSdk = ((findProperty("mpMinSdk") as String?) ?: "27").toInt()
val mpTargetSdk = ((findProperty("mpTargetSdk") as String?) ?: "36").toInt()
// API level passed to cargo-ndk. It is the manifest minSdk (mp enforces the
// API 27 floor), so the native code is built for the oldest device it runs on.
val mpNdkPlatform = (findProperty("mpNdkPlatform") as String?) ?: mpMinSdk.toString()
val mpOrientation = (findProperty("mpOrientation") as String?) ?: "portrait"
val mpRelease = (findProperty("mpRelease") as String?)?.toBoolean()
val mpAbiSelection = providers.gradleProperty("mpAbis").getOrElse("all")
require(mpAbiSelection in setOf("all", "arm64-v8a", "x86_64")) { "invalid mpAbis" }
val mpAbis = if (mpAbiSelection == "all") listOf("arm64-v8a", "x86_64") else listOf(mpAbiSelection)
val mpSplits = providers.gradleProperty("mpSplits").getOrElse("true").toBooleanStrict()
val mpVerifyVariant = providers.gradleProperty("mpVerifyVariant").getOrElse("debug")
require(mpVerifyVariant in setOf("debug", "release")) { "invalid mpVerifyVariant" }
val mpLevelplayAdapters = providers.gradleProperty("mpLevelplayAdapters").getOrElse("")
    .split(',').filter { it.isNotBlank() }.toSet()
require(mpLevelplayAdapters.all { it == "unityads" }) { "unknown LevelPlay adapter" }
val mpLocales = providers.gradleProperty("mpLocales").getOrElse("en")
    .split(',').map { it.trim() }.filter { it.isNotEmpty() }

// Cargo feature list, e.g. "monetization-admob,billing-googleplay".
// admob and levelplay are mutually exclusive (enforced again by a
// compile_error! in mp_android and by mp_cli).
require(mpAppId.split('.').let { parts -> parts.size >= 2 && parts.all {
    it.matches(Regex("[A-Za-z_][A-Za-z0-9_]*")) && !javax.lang.model.SourceVersion.isKeyword(it)
} }) { "invalid mpAppId package" }
require(mpLibraryName.matches(Regex("[A-Za-z_][A-Za-z0-9_]*"))) { "invalid mpLibraryName" }
require(listOf(mpAppLabel, mpAppName, mpVersionName).all { text ->
    text.codePoints().allMatch { it in 32..0xD7FF || it in 0xE000..0xFFFD || it in 0x10000..0x10FFFF }
}) { "invalid XML character in Android metadata" }
require(mpCargoPackage.matches(Regex("[A-Za-z_][A-Za-z0-9_-]*"))) { "invalid mpCargoPackage" }
val mpFeatures = (findProperty("mpFeatures") as String?)
    .orEmpty()
    .split(',')
    .map { it.trim() }
    .filter { it.isNotEmpty() }
    .toSet()

val mpPackage = "__PACKAGE__"
val sampleAdmobAppId = "ca-app-pub-3940256099942544~3347511713"
val sampleLevelplayAppKey = "85460dcd"
val samplePlayGamesAppId = "123456789012"
val admobAppId = (findProperty("admobAppId") as String?) ?: sampleAdmobAppId
val levelplayAppKey = (findProperty("levelplayAppKey") as String?) ?: sampleLevelplayAppKey
val playGamesAppId = (findProperty("playGamesAppId") as String?) ?: samplePlayGamesAppId
require(mpFeatures.all { it in setOf("monetization-admob", "monetization-levelplay", "billing-googleplay", "play-games", "scripting") }) { "unknown mpFeatures" }
require(!("monetization-admob" in mpFeatures && "monetization-levelplay" in mpFeatures)) { "choose one ad provider" }
if ("monetization-admob" in mpFeatures) require(admobAppId.matches(Regex("ca-app-pub-[0-9]+~[0-9]+"))) { "invalid admobAppId" }
if ("monetization-levelplay" in mpFeatures) require(levelplayAppKey.matches(Regex("[A-Za-z0-9]{6,}"))) { "invalid levelplayAppKey" }
if ("play-games" in mpFeatures) require(playGamesAppId.matches(Regex("[0-9]{6,20}"))) { "invalid playGamesAppId" }


// ---------------------------------------------------------------------------
// FeatureRegistry generation: the base build installs no adapters, so no SDK
// class is reachable from EngineShim and none enters the base APK.
// ---------------------------------------------------------------------------

abstract class GenerateFeatureRegistryTask : DefaultTask() {
    @get:Input
    abstract val features: org.gradle.api.provider.ListProperty<String>

    @get:Input
    abstract val packageName: org.gradle.api.provider.Property<String>

    @get:OutputDirectory
    abstract val outputDir: DirectoryProperty

    @TaskAction
    fun generate() {
        val packageName = packageName.get()
        val dir = outputDir.get().asFile.resolve(packageName.replace('.', '/'))
        dir.mkdirs()
        val enabled = features.get().toSet()
        val body = mutableListOf<String>()
        if ("monetization-admob" in enabled) {
            body += "        shim.setAdBridge(new AdMobAdapter(activity, shim));"
        }
        if ("monetization-levelplay" in enabled) {
            body += "        shim.setAdBridge(new LevelPlayAdapter(activity, shim));"
        }
        if ("billing-googleplay" in enabled) {
            body += "        shim.setBillingBridge(new BillingAdapter(activity, shim));"
        }
        if ("play-games" in enabled) {
            body += "        shim.setGamesBridge(new PlayGamesAdapter(activity, shim));"
        }
        if ("monetization-admob" in enabled || "monetization-levelplay" in enabled) {
            body += "        shim.setConsentBridge(new ConsentAdapter(activity));"
        }
        if (body.isEmpty()) {
            body += "        // base build: no feature adapters compiled in"
        }
        val source = buildString {
            appendLine("package $packageName;")
            appendLine()
            appendLine("import android.app.Activity;")
            appendLine()
            appendLine("/** Generated by app/build.gradle.kts from -PmpFeatures. Do not edit. */")
            appendLine("public final class FeatureRegistry {")
            appendLine("    private FeatureRegistry() {}")
            appendLine()
            appendLine("    public static void create(Activity activity, EngineShim shim) {")
            body.forEach { appendLine(it) }
            appendLine("    }")
            appendLine("}")
            appendLine()
        }
        File(dir, "FeatureRegistry.java").writeText(source)
    }
}

val generateFeatureRegistry = tasks.register("generateFeatureRegistry", GenerateFeatureRegistryTask::class.java) {
    group = "rust"
    description = "Generates FeatureRegistry.java for the enabled -PmpFeatures"
    features.set(mpFeatures.toList())
    packageName.set(mpPackage)
    outputDir.set(layout.buildDirectory.dir("generated/mindpalaceFeatures"))
}

// ---------------------------------------------------------------------------
// Asset sync: the whole project data set goes into the APK, so the scene and
// every baked asset keep their relative paths on the device.
// ---------------------------------------------------------------------------

abstract class SyncGameAssetsTask : DefaultTask() {
    // The project root itself must never be an input directory: Gradle would
    // hash `android/.gradle` and `.git` while the build writes them. Only the
    // scene, asset and host files are inputs.
    @get:InputDirectory
    @get:PathSensitive(PathSensitivity.RELATIVE)
    abstract val scenesDir: DirectoryProperty

    @get:Optional
    @get:InputDirectory
    @get:PathSensitive(PathSensitivity.RELATIVE)
    abstract val assetsDir: DirectoryProperty

    @get:Optional
    @get:InputDirectory
    @get:PathSensitive(PathSensitivity.RELATIVE)
    abstract val scriptsDir: DirectoryProperty

    @get:Optional
    @get:InputFile
    @get:PathSensitive(PathSensitivity.RELATIVE)
    abstract val hostFile: RegularFileProperty

    @get:OutputDirectory
    abstract val outputDir: DirectoryProperty

    @get:Inject
    abstract val fs: FileSystemOperations

    @TaskAction
    fun syncAssets() {
        val out = outputDir.get().asFile
        fs.sync {
            into(out)
            from(scenesDir) {
                // Recursive: a scaffold may keep scenes in sub-directories
                // (`scenes/ui/…`), and a single-segment glob silently dropped
                // them from the APK.
                include("**/*.json")
                into("scenes")
            }
            if (assetsDir.isPresent) {
                from(assetsDir) {
                    // Raw image/font sources are baked into atlases and MSDF
                    // data; the baked companions must still ship, so the
                    // recursive exclude never swallows `*.atlas.rgba`.
                    exclude("**/*.png", "**/*.ttf", "**/*.otf", "**/*.frames.json")
                    into("assets")
                }
            }
            if (scriptsDir.isPresent) {
                from(scriptsDir) {
                    include("**/*.luau")
                    into("scripts")
                }
            }
            if (hostFile.isPresent) {
                from(hostFile) {
                    include("mp_host.json")
                }
            }
        }
    }
}

val syncGameAssets = tasks.register("syncGameAssets", SyncGameAssetsTask::class.java) {
    group = "rust"
    description = "Packages the project scenes, assets and mp_host.json"
    scenesDir.set(mpProjectRoot.resolve("scenes"))
    val assets = mpProjectRoot.resolve("assets")
    if (assets.isDirectory) {
        assetsDir.set(assets)
    }
    val scripts = mpProjectRoot.resolve("scripts")
    if (scripts.isDirectory) {
        scriptsDir.set(scripts)
    }
    val host = mpProjectRoot.resolve("mp_host.json")
    if (host.isFile) {
        hostFile.set(host)
    }
    outputDir.set(layout.buildDirectory.dir("generated/mindpalaceAssets"))
}

// ---------------------------------------------------------------------------
// Android configuration
// ---------------------------------------------------------------------------

android {
    namespace = "__PACKAGE__"
    compileSdk = 36
    ndkVersion = "28.2.13676358"

    defaultConfig {
        if ("monetization-levelplay" in mpFeatures) {
            resValue("string", "levelplay_app_key", levelplayAppKey)
        }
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
                "mpLibraryName" to mpLibraryName,
                "admobAppId" to admobAppId,
                "levelplayAppKey" to levelplayAppKey,
                "playGamesAppId" to playGamesAppId,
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
        for ((feature, property, value) in listOf(
            Triple("monetization-admob", "admobAppId", sampleAdmobAppId),
            Triple("monetization-levelplay", "levelplayAppKey", sampleLevelplayAppKey),
            Triple("play-games", "playGamesAppId", samplePlayGamesAppId),
        )) {
            val id = (findProperty(property) as String?)?.trim()
            val localGoogleSample = allowDebugSigning && feature in setOf("monetization-admob", "monetization-levelplay", "play-games")
            if (!localGoogleSample && feature in mpFeatures && (id.isNullOrEmpty() || id.equals(value, ignoreCase = true))) {
                throw GradleException("$feature requires a non-sample -P$property value for release builds.")
            }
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
        resValues = true
        buildConfig = false
        prefab = false
    }

    packaging {
        resources {
            excludes += setOf("kotlin/**", "DebugProbesKt.bin", "META-INF/*.version")
        }
        jniLibs {
            useLegacyPackaging = false
        }
    }

    androidResources {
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

dependencies {
    implementation("androidx.appcompat:appcompat:1.6.1")
    implementation("androidx.games:games-activity:4.4.0")
    if ("monetization-admob" in mpFeatures) {
        implementation("com.google.android.gms:play-services-ads:25.5.0")
    }
    if ("monetization-levelplay" in mpFeatures) {
        implementation("com.unity3d.ads-mediation:mediation-sdk:9.6.0")
        if ("unityads" in mpLevelplayAdapters) {
            implementation("com.unity3d.ads-mediation:unityads-adapter:5.17.0")
        }
    }
    if ("monetization-admob" in mpFeatures || "monetization-levelplay" in mpFeatures) {
        implementation("com.google.android.ump:user-messaging-platform:4.0.0")
    }
    if ("billing-googleplay" in mpFeatures) {
        implementation("com.android.billingclient:billing:9.1.0")
    }
    if ("play-games" in mpFeatures) {
        implementation("com.google.android.gms:play-services-games-v2:22.1.0")
    }
}

androidComponents {
    onVariants { variant ->
        variant.sources.assets?.addGeneratedSourceDirectory(
            syncGameAssets,
            SyncGameAssetsTask::outputDir,
        )
        variant.sources.java?.addGeneratedSourceDirectory(
            generateFeatureRegistry,
            GenerateFeatureRegistryTask::outputDir,
        )
        if ("monetization-admob" in mpFeatures) {
            variant.sources.java?.addStaticSourceDirectory("src/features/admob/java")
            variant.sources.manifests?.addStaticManifestFile("src/features/admob/AndroidManifest.xml")
        }
        if ("monetization-levelplay" in mpFeatures) {
            variant.sources.java?.addStaticSourceDirectory("src/features/levelplay/java")
            variant.sources.manifests?.addStaticManifestFile("src/features/levelplay/AndroidManifest.xml")
            variant.sources.res?.addStaticSourceDirectory("src/features/levelplay/res")
        }
        if ("monetization-admob" in mpFeatures || "monetization-levelplay" in mpFeatures) {
            variant.sources.java?.addStaticSourceDirectory("src/features/ads-common/java")
        }
        if ("billing-googleplay" in mpFeatures) {
            variant.sources.java?.addStaticSourceDirectory("src/features/billing/java")
            variant.sources.manifests?.addStaticManifestFile("src/features/billing/AndroidManifest.xml")
        }
        if ("play-games" in mpFeatures) {
            variant.sources.java?.addStaticSourceDirectory("src/features/playgames/java")
            variant.sources.manifests?.addStaticManifestFile("src/features/playgames/AndroidManifest.xml")
        }
    }
}

// ---------------------------------------------------------------------------
// Native build: one cargo-ndk invocation. 16 KB linker flags live in the
// engine workspace `.cargo/config.toml` (copied for `--template rust`).
// ---------------------------------------------------------------------------

fun registerCargoNdkBuild(taskName: String, variant: String, defaultRelease: Boolean) =
    tasks.register(taskName, Exec::class.java) {
    group = "rust"
    description = "Builds lib$mpCargoPackage.so for $variant via cargo-ndk"

    workingDir = mpRepoRoot

    val localProperties = Properties().apply {
        val file = rootProject.projectDir.resolve("local.properties")
        if (file.exists()) {
            file.inputStream().use { load(it) }
        }
    }
    fun resolveNdkFromSdk(sdkPath: String?): String? {
        if (sdkPath.isNullOrBlank()) return null
        val preferred = File(sdkPath, "ndk/28.2.13676358")
        if (preferred.isDirectory) return preferred.absolutePath
        val ndkRoot = File(sdkPath, "ndk")
        val candidates = ndkRoot.listFiles { f -> f.isDirectory } ?: return null
        return candidates
            .sortedByDescending { dir ->
                dir.name.split('.').map { it.toIntOrNull() ?: -1 }.let { parts ->
                    parts.fold(0L) { acc, part -> acc * 10000L + part.coerceAtLeast(0) }
                }
            }
            .firstOrNull()
            ?.absolutePath
    }
    val ndkHome = System.getenv("ANDROID_NDK_HOME")?.takeIf { it.isNotBlank() }
        ?: System.getenv("ANDROID_NDK_ROOT")?.takeIf { it.isNotBlank() }
        ?: resolveNdkFromSdk(localProperties.getProperty("sdk.dir"))
        ?: resolveNdkFromSdk(System.getenv("ANDROID_HOME"))
        ?: resolveNdkFromSdk(System.getenv("ANDROID_SDK_ROOT"))
    if (ndkHome != null) {
        environment("ANDROID_NDK_HOME", ndkHome)
        environment("ANDROID_NDK_ROOT", ndkHome)
    }
    doFirst {
        if (ndkHome == null || !File(ndkHome, "toolchains/llvm/prebuilt").isDirectory) {
            throw GradleException(
                "mp-verify: toolchain: Android NDK not found (ANDROID_NDK_HOME is unset or invalid); " +
                    "install NDK 28.2.13676358 (or NDK 27+) and export ANDROID_NDK_HOME=<sdk>/ndk/<version>."
            )
        }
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
    command += listOf("--lib", "-p", mpCargoPackage)
    // An enabled SDK is linked only when its Cargo feature reaches the
    // cdylib. Without this the APK compiles the base engine and every adapter
    // class falls back to the "no feature adapters" registry.
    if (mpFeatures.isNotEmpty()) {
        command += listOf("--features", mpFeatures.joinToString(","))
    }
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
        if (size % 1_048_576L == 0L && e_shnum > 0L &&
            (e_shoff < 0L || e_shoff > size || e_shnum * e_shentsize > size - e_shoff)
        ) {
            fail(apk, entry, "exact 1 MiB truncation")
        }
        if (e_shnum > 0L && e_shentsize < 64L) {
            fail(apk, entry, "corrupt ELF (e_shentsize < 64)")
        }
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
