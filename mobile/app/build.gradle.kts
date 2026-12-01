import java.util.Properties

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("org.jetbrains.kotlin.plugin.compose")
}

// Allekirjoitus: sama avain kuin TV-sovelluksessa (<kehityskone>).
// Avain ei ole tässä hakemistossa eikä paketissa. Salasana Vaultwardenissa.
val signing = Properties().apply {
    val f = File(System.getProperty("user.home"), "ceavzil/media-tv-avain/allekirjoitus.properties")
    if (f.exists()) f.inputStream().use { load(it) }
}

android {
    namespace = "io.github.nrahkko.deplex.mobile"
    compileSdk = 35

    defaultConfig {
        applicationId = "io.github.nrahkko.deplex.mobile"
        minSdk = 26 // Android 8
        targetSdk = 35
        versionCode = 8
        versionName = "0.1.0-alpha.8"
        buildConfigField("String", "BASE_URL", "\"${project.findProperty("mediaUrl") ?: "https://media.example.org"}\"")
    }

    signingConfigs {
        if (signing.getProperty("storeFile") != null) {
            create("julkaisu") {
                storeFile = File(signing.getProperty("storeFile"))
                storePassword = signing.getProperty("storePassword")
                keyAlias = signing.getProperty("keyAlias")
                keyPassword = signing.getProperty("keyPassword")
            }
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = false
            signingConfig = signingConfigs.findByName("julkaisu")
        }
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    kotlinOptions {
        jvmTarget = "17"
        freeCompilerArgs += listOf("-opt-in=androidx.media3.common.util.UnstableApi", "-opt-in=androidx.compose.material3.ExperimentalMaterial3Api", "-opt-in=androidx.compose.foundation.layout.ExperimentalLayoutApi")
    }
    buildFeatures {
        compose = true
        buildConfig = true
    }
}

dependencies {
    val composeBom = platform("androidx.compose:compose-bom:2025.07.00")
    implementation(composeBom)
    implementation("androidx.compose.foundation:foundation")
    implementation("androidx.compose.ui:ui")
    implementation("androidx.compose.material3:material3")
    implementation("androidx.compose.material:material-icons-core")
    implementation("androidx.activity:activity-compose:1.9.3")
    implementation("androidx.lifecycle:lifecycle-runtime-compose:2.8.7")
    implementation("androidx.media3:media3-exoplayer:1.8.0")
    implementation("androidx.media3:media3-exoplayer-hls:1.8.0")
    implementation("androidx.media3:media3-ui:1.8.0")
    implementation("androidx.media3:media3-datasource-okhttp:1.8.0")
    // alpha.6: musiikki taustalla (MediaSessionService, ilmoituspalkin ja lukitusnäytön ohjaimet).
    implementation("androidx.media3:media3-session:1.8.0")
    implementation("com.squareup.okhttp3:okhttp:4.12.0")
    implementation("io.coil-kt:coil-compose:2.7.0")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.9.0")
}
