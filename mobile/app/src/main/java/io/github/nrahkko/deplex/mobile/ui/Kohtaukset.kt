package io.github.nrahkko.deplex.mobile.ui

import android.graphics.BitmapFactory
import android.graphics.BitmapRegionDecoder
import android.graphics.Rect
import android.util.LruCache
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Close
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.addPathNodes
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import io.github.nrahkko.deplex.mobile.data.Api
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import org.json.JSONObject
import java.util.Locale

/** alpha.11 (ydin 1.5): kohtaus: alku sekunteina, luvun oma nimi ja rooli (alkutunnus, lopputekstit, kertaus). */
data class Kohtaus(val alku: Double, val nimi: String?, val rooli: String?)

fun kohtauksetJsonista(k: JSONObject): List<Kohtaus> =
    k.optJSONArray("kohtaukset")?.objects().orEmpty().mapNotNull { j ->
        val alku = j.optDouble("alku", Double.NaN)
        if (alku.isNaN() || alku < 0) null else Kohtaus(alku, j.str("nimi"), j.str("rooli"))
    }.sortedBy { it.alku }

/** Kohtauksen nimi kuten verkossa: luvun oma nimi, rooli tai "Kohtaus n". */
fun kohtauksenNimi(k: Kohtaus, n: Int): String = k.nimi ?: Teksti.kohtausRooli(k.rooli) ?: Teksti.kohtaus(n + 1)

/** Kohta videossa: 1:02:03 tai 2:03. */
fun kello(sekunnit: Double): String {
    val s = sekunnit.toLong().coerceAtLeast(0)
    return if (s >= 3600) String.format(Locale.ROOT, "%d:%02d:%02d", s / 3600, s / 60 % 60, s % 60)
    else String.format(Locale.ROOT, "%d:%02d", s / 60, s % 60)
}

/** Kohtausvalikon kuvake kuten verkon soittimessa: kaksi ruutua ja tekstirivit. */
val KohtausKuvake: ImageVector by lazy {
    ImageVector.Builder("kohtaukset", 24.dp, 24.dp, 24f, 24f).addPath(
        addPathNodes("M3.5,5h7v5h-7zM13.5,6h7M13.5,9h5M3.5,14h7v5h-7zM13.5,15h7M13.5,18h5"),
        stroke = SolidColor(Color.White),
        strokeLineWidth = 1.8f,
        strokeLineCap = StrokeCap.Round,
        strokeLineJoin = StrokeJoin.Round,
    ).build()
}

/**
 * alpha.11: kohtausvalikko soittimen alareunassa: vaakarivi kohtauksia (kuva, nimi, aika), nykyinen korostettuna.
 * Napautus siirtyy kohtaukseen ja toisto jatkuu; ruksi, napautus valikon ulkopuolelle tai Takaisin sulkee.
 */
@Composable
fun KohtausPaneeli(
    kohtaukset: List<Kohtaus>,
    automaattinen: Boolean,
    nyt: Double,
    kuvat: KohtausKuvat?,
    onValitse: (Double) -> Unit,
    onSulje: () -> Unit,
) {
    val nykyinen = remember(kohtaukset) { kohtaukset.indexOfLast { it.alku <= nyt + 0.5 }.coerceAtLeast(0) }
    val tila = rememberLazyListState(initialFirstVisibleItemIndex = (nykyinen - 1).coerceAtLeast(0))
    BackHandler { onSulje() }
    Box(
        Modifier
            .fillMaxSize()
            .background(Color(0x66000000))
            .clickable(interactionSource = remember { MutableInteractionSource() }, indication = null, onClick = onSulje),
        contentAlignment = Alignment.BottomStart,
    ) {
        Column(
            Modifier
                .fillMaxWidth()
                .background(Brush.verticalGradient(listOf(Color(0xCC060A14), Color(0xF2060A14))))
                // Paneelin oma napautus ei sulje valikkoa.
                .clickable(interactionSource = remember { MutableInteractionSource() }, indication = null) {}
                .padding(bottom = 16.dp),
        ) {
            Row(Modifier.fillMaxWidth().padding(start = 16.dp, end = 4.dp, top = 4.dp), verticalAlignment = Alignment.CenterVertically) {
                Text(Teksti.kohtaukset, style = MaterialTheme.typography.titleMedium, color = Vari.lumi)
                if (automaattinen) {
                    Text(Teksti.kohtauksetAuto, style = MaterialTheme.typography.bodySmall, color = Vari.kuura, modifier = Modifier.padding(start = 12.dp))
                }
                Spacer(Modifier.weight(1f))
                IconButton(onClick = onSulje) { Icon(Icons.Default.Close, Teksti.sulje, tint = Color.White) }
            }
            LazyRow(state = tila, contentPadding = PaddingValues(horizontal = 16.dp), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                itemsIndexed(kohtaukset, key = { _, k -> k.alku }) { i, k ->
                    KohtausKortti(k, i, i == nykyinen, kuvat) { onValitse(k.alku) }
                }
            }
        }
    }
}

@Composable
private fun KohtausKortti(k: Kohtaus, n: Int, nykyinen: Boolean, kuvat: KohtausKuvat?, onClick: () -> Unit) {
    val kuva by produceState(initialValue = kuvat?.valmis(k.alku), k.alku, kuvat) {
        if (value == null && kuvat != null) value = kuvat.kuva(k.alku)
    }
    Column(Modifier.width(168.dp).clickable(onClick = onClick)) {
        Box(Modifier.fillMaxWidth().aspectRatio(16f / 9f).clip(RoundedCornerShape(8.dp)).background(Vari.yo2)) {
            kuva?.let { Image(it, contentDescription = null, contentScale = ContentScale.Crop, modifier = Modifier.fillMaxSize()) }
            Text(
                kello(k.alku),
                color = Vari.lumi,
                style = MaterialTheme.typography.labelSmall,
                modifier = Modifier
                    .align(Alignment.BottomEnd)
                    .padding(4.dp)
                    .background(Color(0xCC000000), RoundedCornerShape(4.dp))
                    .padding(horizontal = 5.dp, vertical = 1.dp),
            )
            if (nykyinen) Box(Modifier.align(Alignment.BottomStart).fillMaxWidth().height(3.dp).background(Vari.aurinko))
        }
        Spacer(Modifier.height(4.dp))
        Text(
            kohtauksenNimi(k, n),
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            style = MaterialTheme.typography.bodySmall,
            color = if (nykyinen) Vari.aurinko else Vari.lumi,
        )
    }
}

/**
 * alpha.11: kohtausten kuvat esikatselukuvien arkeista. Arkki (JPEG, esim. 10 × 10 ruutua, 3200 × 1800) haetaan
 * kerran tavuina, ja siitä puretaan vain kohtauksen ruutu (BitmapRegionDecoder): koko arkkia ei pureta muistiin.
 * Kuva otetaan 2 s alun jälkeen (luvun ensimmäinen ruutu on usein musta), kuten verkossa.
 */
class KohtausKuvat(private val api: Api, tp: JSONObject) {
    private val sarakkeet = tp.optInt("columns")
    private val rivit = tp.optInt("rows")
    private val maara = tp.optInt("count")
    private val vali = tp.optLong("intervalMs")
    private val pohja = tp.str("url")
    val kaytossa: Boolean = tp.optInt("width") > 0 && tp.optInt("height") > 0 && sarakkeet > 0 && rivit > 0 && maara > 0 && vali > 0 && pohja != null

    private val arkit = HashMap<Int, ByteArray?>()
    private val lukot = HashMap<Int, Mutex>()
    private val ruudut = LruCache<Double, ImageBitmap>(60)

    fun valmis(sekunnit: Double): ImageBitmap? = ruudut.get(sekunnit)

    suspend fun kuva(sekunnit: Double): ImageBitmap? {
        if (!kaytossa) return null
        ruudut.get(sekunnit)?.let { return it }
        val n = (((sekunnit + 2.0) * 1000.0) / vali).toInt().coerceIn(0, maara - 1)
        val kpl = sarakkeet * rivit
        val tavut = arkki(n / kpl) ?: return null
        val solu = n % kpl
        val kuva = withContext(Dispatchers.Default) {
            runCatching {
                @Suppress("DEPRECATION")
                val dec = BitmapRegionDecoder.newInstance(tavut, 0, tavut.size, false) ?: return@runCatching null
                try {
                    // Ruudun koko arkin todellisesta koosta (kuten aikajanan esikatselussa).
                    val sw = dec.width / sarakkeet
                    val sh = dec.height / rivit
                    if (sw <= 0 || sh <= 0) return@runCatching null
                    val x = (solu % sarakkeet) * sw
                    val y = (solu / sarakkeet) * sh
                    dec.decodeRegion(Rect(x, y, x + sw, y + sh), BitmapFactory.Options())?.asImageBitmap()
                } finally {
                    dec.recycle()
                }
            }.getOrNull()
        }
        kuva?.let { ruudut.put(sekunnit, it) }
        return kuva
    }

    /** Arkin tavut kerran (sama arkki usealle kohtaukselle samanaikaisesti); epäonnistunut haku muistetaan. */
    private suspend fun arkki(i: Int): ByteArray? {
        val lukko = synchronized(lukot) { lukot.getOrPut(i) { Mutex() } }
        return lukko.withLock {
            synchronized(arkit) { if (arkit.containsKey(i)) return@withLock arkit[i] }
            val osoite = api.url(pohja?.replace("{arkki}", i.toString()))
            val b = osoite?.let { api.tavut(it) }
            synchronized(arkit) { arkit[i] = b }
            b
        }
    }
}
