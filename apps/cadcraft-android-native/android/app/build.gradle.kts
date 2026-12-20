plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.android)
}

android {
    namespace = "org.cadcraft.android"
    compileSdk = 36
    // Strips the Rust library; the same NDK builds it (build-android.sh).
    ndkVersion = "28.2.13676358"

    defaultConfig {
        applicationId = "org.cadcraft.android"
        // Installs beside the published WebView app until this one replaces it.
        applicationIdSuffix = ".native"
        minSdk = 26
        targetSdk = 36
        // build-android.sh passes the fork's commit count and <count>-<short sha>.
        versionCode = (project.findProperty("lambVersionCode") as String?)?.toInt() ?: 1
        versionName = (project.findProperty("lambVersionName") as String?) ?: "1.0"
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_11
        targetCompatibility = JavaVersion.VERSION_11
    }
    kotlinOptions {
        jvmTarget = "11"
    }
}

dependencies {
    implementation(libs.androidx.core.ktx)
    implementation(libs.androidx.appcompat)
    implementation(libs.androidx.games.activity)
}
