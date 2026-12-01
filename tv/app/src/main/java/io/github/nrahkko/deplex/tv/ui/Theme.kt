package io.github.nrahkko.deplex.tv.ui

import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import androidx.tv.material3.MaterialTheme
import androidx.tv.material3.darkColorScheme
import org.json.JSONObject

/** Television paletti: pohja (yo, yo1, yo2), tekstit (lumi, kuura) ja korostus (aurinko). */
private data class Paletti(val yo: Color, val yo1: Color, val yo2: Color, val lumi: Color, val kuura: Color, val aurinko: Color)

private fun c(hex: String) = Color(android.graphics.Color.parseColor(hex))

/** TV:n alkuperäinen paletti (beta.10–43): käytössä Yö-teemassa, kioskissa ja ennen profiilin valintaa. */
private val OLETUS = Paletti(Color(0xFF0C0F14), Color(0xFF151A22), Color(0xFF1E2530), Color(0xFFE9E4D8), Color(0xFFB7B0A2), Color(0xFFD9A441))

/**
 * TV beta.44: verkkosivun tummat teemat (`web/src/lib/styles/app.css`: night-0, night-1, night-2, snow, frost, sun).
 * Vaaleita teemoja (Valo, Porotie, Tundra, vaalea Oma) ei tuoda televisioon: ne häikäisevät pimeässä huoneessa, ja
 * niiden tummat korostusvärit eivät erotu tummalta pohjalta. Niissä televisio käyttää oletusta.
 */
private val TEEMAT: Map<String, Paletti> = mapOf(
    "kaamos" to Paletti(c("#0b0814"), c("#141024"), c("#1f1936"), c("#f3eff8"), c("#b8acd0"), c("#f2a7c3")),
    "ruska" to Paletti(c("#0f0c0a"), c("#1a1512"), c("#261e19"), c("#f6efe8"), c("#c8b6a5"), c("#f08a4b")),
    "pitkayo" to Paletti(c("#0a1424"), c("#0f1c33"), c("#162a47"), c("#eef3f9"), c("#a9bfd8"), c("#8fbbe6")),
    "lasisatama" to Paletti(c("#0d171e"), c("#13232b"), c("#1b313b"), c("#eaf4f4"), c("#a3c4c6"), c("#7cc3c4")),
    "juhannus" to Paletti(c("#1d1525"), c("#271d32"), c("#33263f"), c("#fbefe6"), c("#e0c3c9"), c("#ffb36b")),
    "kupari" to Paletti(c("#1c110d"), c("#261813"), c("#32201a"), c("#f8ece2"), c("#dcb79a"), c("#e0a15e")),
    "revontulet" to Paletti(c("#030a08"), c("#07130f"), c("#0d2119"), c("#e6f6ef"), c("#9fcfbd"), c("#5fe0b0")),
    "yojuna" to Paletti(c("#0a111d"), c("#101a2b"), c("#172640"), c("#edf2f8"), c("#a6b9d1"), c("#f3e0a8")),
)

/** Sama paletti kuin verkkosivun Yö-teemassa. TV beta.44: värit ovat tilaa, joten teeman vaihto päivittää näkymät. */
object Vari {
    private var p by mutableStateOf(OLETUS)
    val yo: Color get() = p.yo
    val yo1: Color get() = p.yo1
    val yo2: Color get() = p.yo2
    val lumi: Color get() = p.lumi
    val kuura: Color get() = p.kuura
    val aurinko: Color get() = p.aurinko
    val puolukka = Color(0xFFC4473A)

    /** Kioski, liittäminen ja profiilivalinta: alkuperäiset värit. */
    fun oletus() {
        p = OLETUS
    }

    /**
     * Profiilin teema (`profile.theme`) ja Oma-teeman ulkoasu (`profile.appearance`: accent, base). Oma teema
     * tummalla pohjalla = oletuspohja omalla korostusvärillä, jos väri erottuu tummalta pohjalta.
     */
    fun teema(nimi: String?, ilme: JSONObject?) {
        p = TEEMAT[nimi] ?: if (nimi == "oma" && ilme?.optString("base") != "light") {
            val k = ilme?.optString("accent")?.takeIf { Regex("#[0-9a-fA-F]{6}").matches(it) }?.let { c(it) }
            if (k != null && k.luminance() >= 0.25f) OLETUS.copy(aurinko = k) else OLETUS
        } else {
            OLETUS
        }
    }
}

@Composable
fun MediaTheme(content: @Composable () -> Unit) {
    MaterialTheme(
        colorScheme = darkColorScheme(
            primary = Vari.aurinko,
            onPrimary = Color(0xFF14110A),
            background = Vari.yo,
            onBackground = Vari.lumi,
            surface = Vari.yo1,
            onSurface = Vari.lumi,
            surfaceVariant = Vari.yo2,
            onSurfaceVariant = Vari.kuura,
            border = Vari.aurinko,
            error = Vari.puolukka,
        ),
        content = content,
    )
}
