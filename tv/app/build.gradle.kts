import java.util.Properties

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("org.jetbrains.kotlin.plugin.compose")
}

// Rakennusasetukset (valinnaiset, eivät kuulu repoon): -PdeplexConfig=/polku/deplex-tv.properties
// tai ympäristömuuttuja DEPLEX_TV_CONFIG. Avaimet:
//   appId    sovelluksen tunniste (oletus io.github.nrahkko.deplex.tv). Asennettu sovellus päivittyy vain
//            samalla tunnisteella ja samalla allekirjoitusavaimella, joten tunnistetta ei vaihdeta jälkikäteen.
//   url      kiinteä palvelinosoite (https://...). Puuttuu = televisio kysyy osoitteen ensimmäisellä käynnistyksellä.
//   appName  nimi käynnistimessä (oletus Deplex)
//   lang     oletuskieli: fi, en, se, sv, nb, de tai zh (oletus en)
//   signing  polku allekirjoitustiedostoon (storeFile, storePassword, keyAlias, keyPassword, valinnainen storeType). Salasanat vain siellä.
//   versionName  näkyvä versio (oletus alla; Deplexin julkaisussa sama kuin julkaisun tagi)
// Yksittäinen avain myös suoraan Gradlelle: -PdeplexAppId=…, -PdeplexUrl=…, -PdeplexAppName=…, -PdeplexLang=…
fun lueProps(f: File?): Properties = Properties().apply { if (f != null && f.isFile) f.inputStream().use { load(it) } }

val asetukset: Properties = lueProps(
    ((project.findProperty("deplexConfig") as String?) ?: System.getenv("DEPLEX_TV_CONFIG"))?.let { File(it) }
)

fun asetus(avain: String, oletus: String): String =
    (project.findProperty("deplex" + avain.replaceFirstChar { it.uppercase() }) as String?)
        ?: asetukset.getProperty(avain)?.trim()?.takeIf { it.isNotEmpty() } ?: oletus

val sovellusId = asetus("appId", "io.github.nrahkko.deplex.tv")
val palvelin = asetus("url", "").trimEnd('/')
val sovellusNimi = asetus("appName", "Deplex")
val oletuskieli = asetus("lang", "en")
val signing: Properties = lueProps(asetukset.getProperty("signing")?.trim()?.let { File(it) })

require(palvelin.isEmpty() || palvelin.startsWith("https://")) { "url: vain https-osoite (televisio ei salli salaamatonta liikennettä)" }
require(oletuskieli in setOf("fi", "en", "se", "sv", "nb", "de", "zh")) { "lang: tuntematon kieli $oletuskieli" }

android {
    namespace = "io.github.nrahkko.deplex.tv"
    compileSdk = 35

    defaultConfig {
        applicationId = sovellusId
        minSdk = 28 // Android 9
        targetSdk = 35
<<<<<<< HEAD
        versionCode = 28
        versionName = asetus("versionName", "0.1.0-beta.48")  // julkaisussa CI antaa Deplexin version (-PdeplexVersionName)
        buildConfigField("String", "BASE_URL", "\"$palvelin\"")
        buildConfigField("String", "APP_NAME", "\"$sovellusNimi\"")
        buildConfigField("String", "DEFAULT_LANG", "\"$oletuskieli\"")
        resValue("string", "app_name", sovellusNimi)
=======
        versionCode = 30
        versionName = "0.1.0-beta.52"
        buildConfigField("String", "BASE_URL", "\"${project.findProperty("mediaUrl") ?: "https://media.example.org"}\"")
>>>>>>> media-puhdas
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
    kotlinOptions {
        jvmTarget = "17"
        // FilterChip (kausivalinta) on tv-materialissa kokeellinen.
        freeCompilerArgs += listOf("-opt-in=androidx.tv.material3.ExperimentalTvMaterial3Api")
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
    implementation("androidx.compose.material:material-icons-core")
    implementation("androidx.tv:tv-material:1.0.0")
    implementation("androidx.activity:activity-compose:1.9.3")
    implementation("androidx.lifecycle:lifecycle-runtime-compose:2.8.7")
    implementation("androidx.media3:media3-exoplayer:1.8.0")
    implementation("androidx.media3:media3-exoplayer-hls:1.8.0")
    implementation("androidx.media3:media3-ui:1.8.0")
    implementation("androidx.media3:media3-datasource-okhttp:1.8.0")
    implementation("com.squareup.okhttp3:okhttp:4.12.0")
    implementation("io.coil-kt:coil-compose:2.7.0")
    implementation("com.google.zxing:core:3.5.3")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.9.0")
}
