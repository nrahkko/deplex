import java.util.Properties

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("org.jetbrains.kotlin.plugin.compose")
}

// Rakennusasetukset (valinnaiset, eivät kuulu repoon): -PdeplexConfig=/polku/deplex-mobile.properties
// tai ympäristömuuttuja DEPLEX_MOBILE_CONFIG. Avaimet:
//   appId    sovelluksen tunniste (oletus io.github.nrahkko.deplex.mobile). Asennettu sovellus päivittyy vain
//            samalla tunnisteella ja samalla allekirjoitusavaimella. Sama arvo palvelimelle: DEPLEX_ANDROID_APP_ID.
//   url      kiinteä palvelinosoite (https://...). Puuttuu = sovellus kysyy osoitteen ensimmäisellä käynnistyksellä.
//   linkHost palvelimen nimi App Links -linkeille (television QR-koodi avaa sovelluksen); oletus url:n nimi.
//            Puuttuu = QR-koodi avautuu selaimessa. Palvelimelle myös DEPLEX_ANDROID_CERT_SHA256.
//   appName  nimi käynnistimessä (oletus Deplex)
//   signing  polku allekirjoitustiedostoon (storeFile, storePassword, keyAlias, keyPassword, valinnainen storeType). Salasanat vain siellä.
//   versionName  näkyvä versio (oletus alla; Deplexin julkaisussa sama kuin julkaisun tagi)
// Yksittäinen avain myös suoraan Gradlelle: -PdeplexAppId=…, -PdeplexUrl=…, -PdeplexLinkHost=…, -PdeplexAppName=…
fun lueProps(f: File?): Properties = Properties().apply { if (f != null && f.isFile) f.inputStream().use { load(it) } }

val asetukset: Properties = lueProps(
    ((project.findProperty("deplexConfig") as String?) ?: System.getenv("DEPLEX_MOBILE_CONFIG"))?.let { File(it) }
)

fun asetus(avain: String, oletus: String): String =
    (project.findProperty("deplex" + avain.replaceFirstChar { it.uppercase() }) as String?)
        ?: asetukset.getProperty(avain)?.trim()?.takeIf { it.isNotEmpty() } ?: oletus

val sovellusId = asetus("appId", "io.github.nrahkko.deplex.mobile")
val palvelin = asetus("url", "").trimEnd('/')
val linkkiNimi = asetus("linkHost", palvelin.removePrefix("https://").substringBefore('/').substringBefore(':'))
val sovellusNimi = asetus("appName", "Deplex")
val signing: Properties = lueProps(asetukset.getProperty("signing")?.trim()?.let { File(it) })

require(palvelin.isEmpty() || palvelin.startsWith("https://")) { "url: vain https-osoite" }
require(linkkiNimi.matches(Regex("[A-Za-z0-9.-]*"))) { "linkHost: palvelimen nimi ilman skeemaa ja porttia" }

// 0.31.0: versionCode julkaisun versiosta (major * 1 000 000 + minor * 1 000 + patch). Päivitys GitHubista
// tarkistaa, että ladattu paketti on juuri palvelimen versio, ja Android estää vanhemman asennuksen päälle.
val versioNimi = asetus("versionName", "0.1.0-alpha.8")
val versioKoodi: Int = Regex("""^(\d{1,3})\.(\d{1,3})\.(\d{1,3})$""").matchEntire(versioNimi)?.destructured
    ?.let { (a, b, c) -> a.toInt() * 1_000_000 + b.toInt() * 1_000 + c.toInt() } ?: 14

android {
    namespace = "io.github.nrahkko.deplex.mobile"
    compileSdk = 36

    defaultConfig {
        applicationId = sovellusId
        minSdk = 26 // Android 8
        targetSdk = 35
        versionCode = versioKoodi
        versionName = versioNimi  // julkaisussa CI antaa Deplexin version (-PdeplexVersionName)
        buildConfigField("String", "BASE_URL", "\"$palvelin\"")
        resValue("string", "app_name", sovellusNimi)
        // Ilman nimeä App Links -suodatin osoittaa varattuun nimeen, jota Android ei koskaan vahvista.
        manifestPlaceholders["linkHost"] = linkkiNimi.ifEmpty { "app-links.invalid" }
    }

    signingConfigs {
        if (signing.getProperty("storeFile") != null) {
            create("julkaisu") {
                storeFile = File(signing.getProperty("storeFile"))
                storePassword = signing.getProperty("storePassword")
                keyAlias = signing.getProperty("keyAlias")
                keyPassword = signing.getProperty("keyPassword")
                signing.getProperty("storeType")?.let { storeType = it }  // pkcs12 (Deplexin julkaisuavain)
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
    buildFeatures {
        compose = true
        buildConfig = true
    }
}

kotlin {
    compilerOptions {
        jvmTarget.set(org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17)
        freeCompilerArgs.addAll(listOf("-opt-in=androidx.media3.common.util.UnstableApi", "-opt-in=androidx.compose.material3.ExperimentalMaterial3Api", "-opt-in=androidx.compose.foundation.layout.ExperimentalLayoutApi"))
    }
}

dependencies {
    val composeBom = platform("androidx.compose:compose-bom:2026.06.01")
    implementation(composeBom)
    implementation("androidx.compose.foundation:foundation")
    implementation("androidx.compose.ui:ui")
    implementation("androidx.compose.material3:material3")
    implementation("androidx.compose.material:material-icons-core:1.7.8")
    implementation("androidx.activity:activity-compose:1.13.0")
    implementation("androidx.lifecycle:lifecycle-runtime-compose:2.11.1")
    implementation("androidx.media3:media3-exoplayer:1.11.1")
    implementation("androidx.media3:media3-exoplayer-hls:1.11.1")
    implementation("androidx.media3:media3-ui:1.11.1")
    implementation("androidx.media3:media3-datasource-okhttp:1.11.1")
    // alpha.6: musiikki taustalla (MediaSessionService, ilmoituspalkin ja lukitusnäytön ohjaimet).
    implementation("androidx.media3:media3-session:1.11.1")
    implementation("com.squareup.okhttp3:okhttp:4.12.0")
    // 0.23.0: WebView-silta vain palvelimen alkuperälle (addWebMessageListener).
    implementation("androidx.webkit:webkit:1.18.0")
    implementation("io.coil-kt:coil-compose:2.7.0")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.11.0")
}
