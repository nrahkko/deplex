package io.github.nrahkko.deplex.mobile.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import coil.ImageLoader
import io.github.nrahkko.deplex.mobile.data.Api
import org.json.JSONArray
import org.json.JSONObject

// ------------------------------------------------------------------ JSON-apurit

fun JSONArray.objects(): List<JSONObject> = (0 until length()).mapNotNull { optJSONObject(it) }

fun JSONObject.str(key: String): String? = if (isNull(key)) null else optString(key).ifEmpty { null }

fun JSONObject.kuva(vararg keys: String): String? {
    val img = optJSONObject("images") ?: return null
    return keys.firstNotNullOfOrNull { img.str(it) }
}

/** Kuvaosoite pyydetyllä leveydellä (ydin skaalaa). */
fun koko(url: String?, w: Int): String? = url?.let { "$it${if ('?' in it) '&' else '?'}w=$w" }

fun JSONObject.katsottuOsuus(): Float? {
    val u = optJSONObject("userData") ?: return null
    if (u.isNull("progress")) return null
    // 1.5.1: ydin antaa osuuden 0–1 (ei prosentteja); jako sadalla piirsi palkin sadasosan levyisenä.
    return u.optDouble("progress").toFloat().takeIf { it > 0f && it < 1f }
}

fun JSONObject.alkukohta(): Long = optJSONObject("userData")?.optLong("positionTicks", 0) ?: 0

/** Jakson otsikko: "K2 J5 · Nimi". */
fun JSONObject.otsikko(): String {
    val name = optString("name")
    if (optString("type") != "episode") return name
    val s = if (isNull("seasonNumber")) null else optInt("seasonNumber")
    val e = if (isNull("indexNumber")) null else optInt("indexNumber")
    val prefix = listOfNotNull(s?.let { "${Teksti.kausiLyh}$it" }, e?.let { "${Teksti.jaksoLyh}$it" }).joinToString(" ")
    return if (prefix.isEmpty()) name else "$prefix · $name"
}

fun kesto(ticks: Long): String {
    val min = (ticks / 600_000_000L).toInt()
    return if (min >= 60) Teksti.tunnitMin(min / 60, min % 60) else Teksti.min(min)
}

fun koonTeksti(tavua: Long): String = when {
    tavua >= 1L shl 30 -> Teksti.gt(tavua / (1L shl 30).toDouble())
    else -> Teksti.mt(tavua / (1L shl 20))
}

// ------------------------------------------------------------------ navigointi

sealed interface Ruutu {
    data object Kaynnistys : Ruutu
    data object Palvelin : Ruutu
    data object Pariliitos : Ruutu
    data object Profiilit : Ruutu
    data object Koti : Ruutu
    data object Kirjastot : Ruutu
    data object Haku : Ruutu
    data object SuoraTv : Ruutu
    data object Lataukset : Ruutu
    data object Asetukset : Ruutu
    data class Kohde(val id: String) : Ruutu
    data class Toisto(val id: String, val alku: Long, val offline: Boolean = false, val aani: Int? = null, val teksti: Int? = null) : Ruutu
    data class Kanava(val id: String, val nimi: String) : Ruutu
    /** alpha.5: Kirjaudu televisioon (koodi kirjoitetaan tai tulee QR-linkistä). */
    data class TvKoodi(val koodi: String?) : Ruutu
    /** alpha.6: musiikki. */
    data class Albumi(val id: String) : Ruutu
    data class Esittaja(val id: String) : Ruutu
    /** 0.23.0: palvelimen käyttöliittymä (Android-hybridi); `polku` avataan sivulla. */
    data class Verkko(val polku: String = "/") : Ruutu
}

/** Pino: ylin on näkyvä ruutu. Päävalikon kohteet korvaavat pinon, muut lisätään sen päälle. */
class Navigaattori {
    val pino = mutableStateListOf<Ruutu>(Ruutu.Kaynnistys)
    val nyt: Ruutu get() = pino.last()

    fun mene(r: Ruutu) {
        pino.add(r)
    }

    fun vain(r: Ruutu) {
        pino.clear()
        pino.add(r)
    }

    fun korvaa(r: Ruutu) {
        pino[pino.lastIndex] = r
    }

    fun takaisin(): Boolean {
        if (pino.size <= 1) return false
        pino.removeAt(pino.lastIndex)
        return true
    }
}

val LocalApi = staticCompositionLocalOf<Api> { error("Api puuttuu") }
val LocalNav = staticCompositionLocalOf<Navigaattori> { error("Navigaattori puuttuu") }
val LocalKuvat = staticCompositionLocalOf<ImageLoader> { error("ImageLoader puuttuu") }

/** Keskitetty viesti ja valinnaiset painikkeet. */
@Composable
fun Viesti(
    teksti: String,
    toiminto: Pair<String, () -> Unit>? = null,
    toinen: Pair<String, () -> Unit>? = null,
    kolmas: Pair<String, () -> Unit>? = null,
) {
    Column(
        Modifier.fillMaxSize().padding(24.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(16.dp, Alignment.CenterVertically),
    ) {
        Text(teksti, style = MaterialTheme.typography.titleMedium, color = Vari.kuura, textAlign = TextAlign.Center)
        if (toiminto != null) Button(onClick = toiminto.second) { Text(toiminto.first) }
        if (toinen != null) OutlinedButton(onClick = toinen.second) { Text(toinen.first) }
        if (kolmas != null) androidx.compose.material3.TextButton(onClick = kolmas.second) { Text(kolmas.first) }
    }
}
