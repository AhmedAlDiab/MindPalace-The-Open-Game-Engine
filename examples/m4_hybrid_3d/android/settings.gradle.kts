pluginManagement {
    repositories {
        google()
        mavenCentral()
        gradlePluginPortal()
    }
}

dependencyResolutionManagement {
    repositoriesMode.set(RepositoriesMode.FAIL_ON_PROJECT_REPOS)
    repositories {
        google()
        // Unity LevelPlay publishes com.unity3d.ads-mediation:mediation-sdk
        // on Maven Central, so no extra repository is needed.
        mavenCentral()
    }
}

rootProject.name = "m4_hybrid_3d_android"
include(":app")
