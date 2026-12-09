import java.util.Properties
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
// direct `gradlew assembleRelease` also works.
// ---------------------------------------------------------------------------

val mpProjectRoot = File((findProperty("mpProjectRoot") as String?)
    ?: rootProject.projectDir.resolve("..").canonicalPath).canonicalFile

val mpRepoRoot = (findProperty("mpRepoRoot") as String?)?.let { File(it).canonicalFile } ?: run {
    var dir: File? = mpProjectRoot
    while (dir != null && !File(dir, "Cargo.toml").isFile) {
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
val mpVersionCode = ((findProperty("mpVersionCode") as String?) ?: "1").toInt()
val mpVersionName = (findProperty("mpVersionName") as String?) ?: "0.1.0"
val mpMinSdk = ((findProperty("mpMinSdk") as String?) ?: "27").toInt()
val mpTargetSdk = ((findProperty("mpTargetSdk") as String?) ?: "36").toInt()
val mpOrientation = (findProperty("mpOrientation") as String?) ?: "portrait"
val mpRelease = ((findProperty("mpRelease") as String?) ?: "true").toBoolean()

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
                include("*.json")
                into("scenes")
            }
            if (assetsDir.isPresent) {
                from(assetsDir) {
                    exclude("*.png", "*.ttf", "*.otf")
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
        applicationId = mpAppId
        minSdk = mpMinSdk
        targetSdk = mpTargetSdk
        versionCode = mpVersionCode
        versionName = mpVersionName
        manifestPlaceholders.putAll(
            mapOf(
                "mpAppLabel" to mpAppLabel,
                "mpOrientation" to mpOrientation,
                "mpLibraryName" to mpLibraryName,
            )
        )
    }

    buildTypes {
        release {
            // Local builds stay directly installable. Add a real keystore
            // before publishing; see docs/ANDROID_AND_MONETIZATION.md.
            signingConfig = signingConfigs.getByName("debug")
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro",
            )
        }
    }

    val mpSplits = (findProperty("mpSplits") as String?)?.toBoolean() ?: true
    if (mpSplits) {
        splits {
            abi {
                isEnable = true
                reset()
                include("arm64-v8a", "x86_64")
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
        localeFilters += listOf("en")
    }

    lint {
        abortOnError = false
    }
}

dependencies {
    implementation("androidx.appcompat:appcompat:1.6.1")
    implementation("androidx.games:games-activity:4.4.0")
}

androidComponents {
    onVariants { variant ->
        variant.sources.assets?.addGeneratedSourceDirectory(
            syncGameAssets,
            SyncGameAssetsTask::outputDir,
        )
    }
}

// ---------------------------------------------------------------------------
// Native build: one cargo-ndk invocation. 16 KB linker flags live in the
// engine workspace `.cargo/config.toml` (copied for `--template rust`).
// ---------------------------------------------------------------------------

val cargoNdkBuild by tasks.registering(Exec::class) {
    group = "rust"
    description = "Builds lib$mpLibraryName.so for arm64-v8a and x86_64 via cargo-ndk"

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

    val command = mutableListOf(
        "cargo",
        "ndk",
        "-t", "arm64-v8a",
        "-t", "x86_64",
        "--platform", "27",
        "-o", rootProject.projectDir.resolve("app/src/main/jniLibs").absolutePath,
        "build",
    )
    if (mpRelease) {
        command += "--release"
    }
    command += listOf("--lib", "-p", mpCargoPackage)
    commandLine(command)
}

tasks.named("preBuild") {
    dependsOn(cargoNdkBuild, syncGameAssets)
}
