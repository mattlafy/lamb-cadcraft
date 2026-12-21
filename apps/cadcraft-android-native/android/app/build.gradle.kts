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
        // The published app's id: with the same debug signing key, a build installs over it as an update.
        applicationId = "org.cadcraft.android"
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
    testImplementation(libs.junit)
    // Updater parses JSON with org.json, which the JVM unit tests do not get from android.jar.
    testImplementation("org.json:json:20240303")
}
