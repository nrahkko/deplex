package io.github.nrahkko.deplex.mobile.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import coil.compose.AsyncImage
import org.json.JSONObject

/**
 * alpha.11 (ydin 1.5): lisämateriaalien rivi kohteen sivulla. Kirjaston video avautuu Median soittimeen, YouTube-video
 * YouTube-sovellukseen tai selaimeen (kuten traileri).
 */
@Composable
fun LisaRivi(lisat: List<JSONObject>, onClick: (JSONObject) -> Unit) {
    Column(Modifier.padding(vertical = 8.dp)) {
        Text(Teksti.lisamateriaalit, style = MaterialTheme.typography.titleMedium, color = Vari.lumi, modifier = Modifier.padding(start = 16.dp, bottom = 8.dp))
        LazyRow(contentPadding = PaddingValues(horizontal = 16.dp), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            items(lisat, key = { l -> l.str("youtubeId")?.let { "yt-$it" } ?: l.optString("id") }) { l -> LisaKortti(l) { onClick(l) } }
        }
    }
}

/**
 * Lisämateriaalin kortti (16:9): kuva, nimi ja "YouTube · Kausi 2 · Kulissien takaa · 12 min". Kirjaston videon kuva on
 * sen oma ruutukaappaus (juliste), YouTube-kuva tulee ytimen kautta.
 */
@Composable
private fun LisaKortti(lisa: JSONObject, onClick: () -> Unit) {
    val api = LocalApi.current
    val kuvat = LocalKuvat.current
    val youtube = lisa.str("youtubeId") != null
    val src = if (youtube) lisa.str("kuva") else koko(lisa.kuva("poster", "thumb", "still", "backdrop"), 480)
    val tiedot = listOfNotNull(
        if (youtube) Teksti.youtube else null,
        if (lisa.isNull("kausi")) null else Teksti.kausi(lisa.optInt("kausi")),
        Teksti.lisaLaji(lisa.str("laji")),
        // Alle minuutin kestoa ei näytetä (kuten verkossa).
        if (lisa.isNull("runtimeTicks") || lisa.optLong("runtimeTicks") < 600_000_000L) null else kesto(lisa.optLong("runtimeTicks")),
    ).joinToString(" · ")
    Column(Modifier.width(220.dp).clickable(onClick = onClick)) {
        Box(Modifier.fillMaxWidth().aspectRatio(16f / 9f).clip(RoundedCornerShape(8.dp)).background(Vari.yo2)) {
            if (src != null) {
                AsyncImage(
                    model = api.url(src),
                    imageLoader = kuvat,
                    contentDescription = lisa.optString("name"),
                    contentScale = ContentScale.Crop,
                    modifier = Modifier.fillMaxSize(),
                )
            } else {
                Text(lisa.optString("name"), Modifier.padding(8.dp), color = Vari.kuura, maxLines = 4)
            }
            lisa.katsottuOsuus()?.let { p ->
                Box(Modifier.align(Alignment.BottomStart).fillMaxWidth().height(4.dp).background(Color(0x66000000))) {
                    Box(Modifier.fillMaxWidth(p).height(4.dp).background(Vari.aurinko))
                }
            }
        }
        Spacer(Modifier.height(4.dp))
        Text(lisa.optString("name"), maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.bodySmall, color = Vari.lumi)
        Text(tiedot, maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.labelSmall, color = Vari.kuura)
    }
}
