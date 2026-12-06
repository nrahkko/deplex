package io.github.nrahkko.deplex.tv.ui

import androidx.compose.foundation.background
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
import androidx.compose.foundation.lazy.items
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.tv.material3.Button
import androidx.tv.material3.Card
import androidx.tv.material3.CardDefaults
import androidx.tv.material3.MaterialTheme
import androidx.tv.material3.OutlinedButton
import androidx.tv.material3.Text
import coil.compose.AsyncImage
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
    val prefix = listOfNotNull(s?.let { "K$it" }, e?.let { "J$it" }).joinToString(" ")
    return if (prefix.isEmpty()) name else "$prefix · $name"
}

// ------------------------------------------------------------------ osat

@Composable
fun Viesti(teksti: String, toiminto: Pair<String, () -> Unit>? = null, toinen: Pair<String, () -> Unit>? = null) {
    Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
        Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(20.dp)) {
            Text(teksti, style = MaterialTheme.typography.titleMedium, color = Vari.kuura)
            Row(horizontalArrangement = Arrangement.spacedBy(16.dp)) {
                if (toiminto != null) Button(onClick = toiminto.second) { Text(toiminto.first) }
                // Toinen toiminto (beta.13): esim. "Ilmoita bugi" toiston virhenäkymässä.
                if (toinen != null) OutlinedButton(onClick = toinen.second) { Text(toinen.first) }
            }
        }
    }
}

/** Kortti: julisteena (2:3) tai leveänä (16:9). */
@Composable
fun Kortti(item: JSONObject, leveä: Boolean = false, leveys: Dp = if (leveä) 300.dp else 150.dp, onClick: () -> Unit) {
    val api = LocalApi.current
    val kuvat = LocalKuvat.current
    val src = if (leveä) item.kuva("still", "thumb", "backdrop", "poster") else item.kuva("poster", "thumb")
    Column(Modifier.width(leveys)) {
        Card(
            onClick = onClick,
            modifier = Modifier.fillMaxWidth().aspectRatio(if (leveä) 16f / 9f else 2f / 3f),
            colors = CardDefaults.colors(containerColor = Vari.yo2),
            scale = CardDefaults.scale(focusedScale = 1.06f),
        ) {
            Box(Modifier.fillMaxSize()) {
                if (src != null) {
                    AsyncImage(
                        model = api.url(koko(src, if (leveä) 480 else 300)),
                        imageLoader = kuvat,
                        contentDescription = item.optString("name"),
                        contentScale = ContentScale.Crop,
                        modifier = Modifier.fillMaxSize(),
                    )
                } else {
                    Text(item.optString("name"), Modifier.padding(12.dp), color = Vari.kuura, maxLines = 4)
                }
                item.katsottuOsuus()?.let { p ->
                    Box(Modifier.align(Alignment.BottomStart).fillMaxWidth().height(4.dp).background(Color(0x66000000))) {
                        Box(Modifier.fillMaxWidth(p).height(4.dp).background(Vari.aurinko))
                    }
                }
            }
        }
        Spacer(Modifier.height(6.dp))
        Text(item.otsikko(), maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.bodySmall, color = Vari.lumi)
    }
}

@Composable
fun Rivi(otsikko: String, items: List<JSONObject>, leveä: Boolean = false, onClick: (JSONObject) -> Unit) {
    Column(Modifier.padding(vertical = 10.dp)) {
        Text(otsikko, style = MaterialTheme.typography.titleMedium, color = Vari.lumi, modifier = Modifier.padding(start = 48.dp, bottom = 10.dp))
        LazyRow(contentPadding = PaddingValues(horizontal = 48.dp), horizontalArrangement = Arrangement.spacedBy(16.dp)) {
            items(items, key = { it.optString("id") }) { item -> Kortti(item, leveä) { onClick(item) } }
        }
    }
}

/** Kohteen avaus: jakso ja elokuva omalle sivulleen, sarja sarjan sivulle. */
fun avaa(nav: Navigaattori, item: JSONObject) {
    val id = when (item.optString("type")) {
        "season" -> item.str("seriesId") ?: item.optString("id")
        else -> item.optString("id")
    }
    nav.mene(Ruutu.Kohde(id))
}
