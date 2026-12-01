package io.github.nrahkko.deplex.mobile.ui

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.core.graphics.drawable.toBitmap
import androidx.media3.exoplayer.ExoPlayer
import coil.request.ImageRequest
import io.github.nrahkko.deplex.mobile.data.Diagnostiikka
import kotlinx.coroutines.delay
import org.json.JSONObject

/** alpha.3 (kuten TV beta.44): ohitettava jakso sekunteina (`mainos`, `alkutunnus`, `lopputekstit`, `kertaus`). */
data class Segmentti(val laji: String, val alku: Double, val loppu: Double)

/** Esikatselukuvan kohta: aika ja aikajanan kohta näkymässä. */
data class Kurkistus(val ms: Long, val kohta: IntOffset)

/** Alkutunnuksen Ohita-painike näkyy 8 ensimmäistä sekuntia (kuten verkossa); mainoksen koko katkon ajan. */
private const val OHITUS_NAKYY_S = 8.0

fun segmentitJsonista(a: List<JSONObject>): List<Segmentti> = a.mapNotNull { j ->
    val alku = j.optDouble("start", Double.NaN)
    val loppu = j.optDouble("end", Double.NaN)
    if (alku.isNaN() || loppu.isNaN() || loppu - alku < 2.0) null else Segmentti(j.optString("kind"), alku, loppu)
}

/**
 * Ohitukset profiilin asetuksen mukaan (`skipAds` mainoksille, `skipIntros` muille): `ask` = Ohita-painike,
 * `skip` = ohitetaan itsestään kerran, `off` = ei mitään. Sama logiikka kuin verkon ja TV:n soittimessa.
 * Kutsuu `naytaPainike`-funktiota nykyisellä ohitettavalla jaksolla (tai null).
 */
@Composable
fun OhitusSeuranta(
    player: ExoPlayer,
    segmentit: List<Segmentti>,
    asetukset: JSONObject?,
    ohjaimet: Boolean,
    ohitetut: MutableSet<Segmentti>,
    naytaPainike: (Segmentti?) -> Unit,
    ilmoita: (String) -> Unit,
) {
    LaunchedEffect(player, segmentit, asetukset) {
        if (segmentit.isEmpty()) return@LaunchedEffect
        while (true) {
            delay(400)
            val kohta = player.currentPosition / 1000.0
            val s = segmentit.find { kohta >= it.alku && kohta < it.loppu - 1.0 }
            val tapa = if (s == null) "off" else asetukset?.optString(if (s.laji == "mainos") "skipAds" else "skipIntros")?.ifEmpty { null } ?: "ask"
            when {
                s == null || tapa == "off" -> naytaPainike(null)
                tapa == "skip" -> {
                    naytaPainike(null)
                    if (s !in ohitetut && player.isPlaying) {
                        ohitetut += s
                        player.seekTo((s.loppu * 1000).toLong())
                        Diagnostiikka.kirjaa("soitin", "${s.laji} ohitettu itsestään")
                        ilmoita(if (s.laji == "mainos") Teksti.ohitettuMainos else Teksti.ohitettuAlkutunnus)
                    }
                }
                else -> naytaPainike(s.takeIf { it.laji == "mainos" || kohta - it.alku < OHITUS_NAKYY_S || ohjaimet })
            }
        }
    }
}

/** "Ohita alkutunnus" oikeassa alakulmassa; napautus ohittaa. */
@Composable
fun OhitaPainike(s: Segmentti, onOhita: () -> Unit) {
    val teksti = when (s.laji) {
        "mainos" -> Teksti.ohitaMainos
        "alkutunnus" -> Teksti.ohitaAlkutunnus
        "lopputekstit" -> Teksti.ohitaLopputekstit
        else -> Teksti.ohitaKertaus
    }
    Box(Modifier.fillMaxSize().padding(end = 24.dp, bottom = 96.dp), contentAlignment = Alignment.BottomEnd) {
        Text(
            "$teksti  ›",
            color = Color(0xFF14110A),
            style = MaterialTheme.typography.titleMedium,
            modifier = Modifier
                .background(Vari.aurinko, RoundedCornerShape(10.dp))
                .clickable(onClick = onOhita)
                .padding(horizontal = 20.dp, vertical = 12.dp),
        )
    }
}

/** Lyhyt ilmoitus soittimen yläreunassa (esim. "Mainos ohitettu"). */
@Composable
fun SoitinIlmoitus(teksti: String) {
    Box(Modifier.fillMaxSize().padding(top = 24.dp), contentAlignment = Alignment.TopCenter) {
        Text(teksti, color = Vari.lumi, modifier = Modifier.background(Color(0xE6101418), RoundedCornerShape(8.dp)).padding(horizontal = 16.dp, vertical = 8.dp))
    }
}

/**
 * Esikatselukuva aikajanan yläpuolella kelattaessa (ydin beta.49). Arkit (ruudukko `columns` × `rows`, kuva joka
 * `intervalMs`) haetaan ytimen kautta ja pidetään muistissa toiston ajan.
 */
@Composable
fun Esikatselukuva(tp: JSONObject, k: Kurkistus) {
    val api = LocalApi.current
    val kuvat = LocalKuvat.current
    val context = LocalContext.current
    val w = tp.optInt("width")
    val h = tp.optInt("height")
    val sarakkeet = tp.optInt("columns")
    val rivit = tp.optInt("rows")
    val maara = tp.optInt("count")
    val vali = tp.optLong("intervalMs")
    val pohja = tp.str("url")
    if (w <= 0 || h <= 0 || sarakkeet <= 0 || rivit <= 0 || maara <= 0 || vali <= 0 || pohja == null) return
    val i = (k.ms / vali).toInt().coerceIn(0, maara - 1)
    val arkki = i / (sarakkeet * rivit)
    val solu = i % (sarakkeet * rivit)
    val osoite = api.url(pohja.replace("{arkki}", arkki.toString())) ?: return
    val muisti = remember(tp) { HashMap<String, ImageBitmap>() }
    val kuva by produceState(initialValue = muisti[osoite], osoite) {
        if (value != null) return@produceState
        value = runCatching {
            val req = ImageRequest.Builder(context).data(osoite).size(coil.size.Size.ORIGINAL).allowHardware(false).build()
            kuvat.execute(req).drawable?.toBitmap()?.asImageBitmap()
        }.getOrNull()?.also { muisti[osoite] = it }
    }
    val img = kuva ?: return
    val sw = img.width / sarakkeet
    val sh = img.height / rivit
    if (sw <= 0 || sh <= 0) return
    Layout(
        content = {
            Box(
                Modifier
                    .width(176.dp)
                    .aspectRatio(sw.toFloat() / sh)
                    .background(Color.Black, RoundedCornerShape(6.dp))
                    .border(2.dp, Vari.lumi, RoundedCornerShape(6.dp))
                    .padding(2.dp),
            ) {
                Canvas(Modifier.fillMaxSize()) {
                    drawImage(
                        img,
                        srcOffset = IntOffset((solu % sarakkeet) * sw, (solu / sarakkeet) * sh),
                        srcSize = IntSize(sw, sh),
                        dstSize = IntSize(size.width.toInt(), size.height.toInt()),
                    )
                }
            }
        },
        modifier = Modifier.fillMaxSize(),
    ) { mitattavat, rajat ->
        val p = mitattavat.first().measure(Constraints())
        val vali2 = 16.dp.roundToPx()
        layout(rajat.maxWidth, rajat.maxHeight) {
            p.place(
                (k.kohta.x - p.width / 2).coerceIn(0, maxOf(0, rajat.maxWidth - p.width)),
                (k.kohta.y - p.height - vali2).coerceAtLeast(0),
            )
        }
    }
}
