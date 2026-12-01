package io.github.nrahkko.deplex.mobile.ui

import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import coil.compose.AsyncImage
import io.github.nrahkko.deplex.mobile.data.Api
import kotlinx.coroutines.launch
import org.json.JSONObject

/**
 * alpha.6 (päätös 10.11.2026, vaihtoehto A): kodin muut palvelut linkkeinä. Puhelin ei kirjaudu niihin
 * Median tunnuksella: jokainen palvelu kirjautuu itse (Authentik), joten puhelimen laitetunnus ei avaa
 * kuvia tai pilveä. Jos palvelun oma sovellus on asennettu (Nextcloud, Immich), avataan se; muuten selain.
 */
private val OMAT_SOVELLUKSET = mapOf(
    "pilvi" to "com.nextcloud.client",
    "kuvat" to "app.alextran.immich",
)

private val KIRJAIN = mapOf("kuvat" to "▣", "pilvi" to "☁", "tekoaly" to "✦", "pelit" to "▶", "musiikki" to "♪")

fun avaaPalvelu(ctx: Context, p: Api.Palvelu) {
    val paketti = OMAT_SOVELLUKSET[p.id]
    val sovellus = paketti?.let { ctx.packageManager.getLaunchIntentForPackage(it) }
    if (sovellus != null) {
        runCatching { ctx.startActivity(sovellus.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }.onSuccess { return }
    }
    avaaSelaimessa(ctx, p.url)
}

/** Etusivun Palvelut-rivi (ydin kertoo rivin paikan, `kind: services`). */
@Composable
fun PalvelutRivi() {
    val api = LocalApi.current
    val ctx = LocalContext.current
    var palvelut by remember { mutableStateOf<List<Api.Palvelu>>(emptyList()) }
    LaunchedEffect(Unit) { palvelut = runCatching { api.palvelut() }.getOrDefault(emptyList()) }
    if (palvelut.isEmpty()) return
    Column(Modifier.padding(vertical = 8.dp)) {
        Text(Teksti.palvelut, style = MaterialTheme.typography.titleMedium, color = Vari.lumi, modifier = Modifier.padding(start = 16.dp, bottom = 8.dp))
        LazyRow(contentPadding = PaddingValues(horizontal = 16.dp), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            items(palvelut, key = { it.id }) { p ->
                Column(
                    Modifier.width(150.dp).clip(RoundedCornerShape(10.dp)).background(Vari.yo1)
                        .clickable(enabled = p.tavoitettavissa) { avaaPalvelu(ctx, p) }.padding(12.dp),
                    verticalArrangement = Arrangement.spacedBy(4.dp),
                ) {
                    Text(KIRJAIN[p.id] ?: "◆", color = if (p.tavoitettavissa) Vari.aurinko else Vari.kuura, style = MaterialTheme.typography.titleLarge)
                    Text(p.nimi, color = if (p.tavoitettavissa) Vari.lumi else Vari.kuura, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    Text(
                        if (p.tavoitettavissa) Uri.parse(p.url).host.orEmpty() else (p.poissaViesti ?: Teksti.vainKotona),
                        color = Vari.kuura, style = MaterialTheme.typography.bodySmall, maxLines = 2, overflow = TextOverflow.Ellipsis,
                    )
                }
            }
        }
    }
}

/** Etusivun pelirivi (RomM): kansikuva ja nimi; napautus avaa pelin RomM:ssä selaimessa. */
@Composable
fun PeliRivi(otsikko: String, pelit: List<JSONObject>, lisaa: String?) {
    val api = LocalApi.current
    val ctx = LocalContext.current
    val kuvat = LocalKuvat.current
    Column(Modifier.padding(vertical = 8.dp)) {
        Row(Modifier.fillMaxWidth().padding(start = 16.dp, end = 8.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(otsikko, style = MaterialTheme.typography.titleMedium, color = Vari.lumi, modifier = Modifier.weight(1f))
            if (lisaa != null) TextButton(onClick = { avaaSelaimessa(ctx, lisaa) }) { Text(Teksti.naytaKaikki) }
        }
        LazyRow(contentPadding = PaddingValues(horizontal = 16.dp), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            items(pelit, key = { it.optString("id") }) { g ->
                Column(Modifier.width(120.dp).clickable { g.str("url")?.let { avaaSelaimessa(ctx, it) } }) {
                    Box(Modifier.fillMaxWidth().aspectRatio(3f / 4f).clip(RoundedCornerShape(8.dp)).background(Vari.yo2), contentAlignment = Alignment.Center) {
                        val kuva = g.str("image")
                        if (kuva != null) {
                            AsyncImage(api.url(kuva), imageLoader = kuvat, contentDescription = g.optString("name"), contentScale = ContentScale.Crop, modifier = Modifier.fillMaxSize())
                        } else {
                            Text("▶", color = Vari.kuura, style = MaterialTheme.typography.headlineSmall)
                        }
                    }
                    Text(g.optString("name"), color = Vari.lumi, maxLines = 2, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.bodySmall, modifier = Modifier.padding(top = 4.dp))
                    g.str("platform")?.let { Text(it, color = Vari.kuura, maxLines = 1, style = MaterialTheme.typography.labelSmall) }
                }
            }
        }
    }
}

// ------------------------------------------------------------------ toiveet

private fun tilaTeksti(tila: String): String = when (tila) {
    "odottaa" -> Teksti.toiveOdottaa
    "hyvaksytty" -> Teksti.toiveHyvaksytty
    "hylatty" -> Teksti.toiveHylatty
    "kirjastossa" -> Teksti.toiveKirjastossa
    else -> tila
}

/** Seerrin hakutulos: juliste, nimi, vuosi ja Toivo-painike (tai tila). */
@Composable
fun ToiveKortti(w: JSONObject, onAvaa: (String) -> Unit) {
    val api = LocalApi.current
    val kuvat = LocalKuvat.current
    val scope = rememberCoroutineScope()
    var tila by remember(w.optInt("tmdbId")) { mutableStateOf(w.optString("status")) }
    var kiire by remember { mutableStateOf(false) }
    Row(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 6.dp), verticalAlignment = Alignment.CenterVertically) {
        Box(Modifier.width(56.dp).aspectRatio(2f / 3f).clip(RoundedCornerShape(6.dp)).background(Vari.yo2)) {
            w.str("poster")?.let { AsyncImage(api.url(it), imageLoader = kuvat, contentDescription = null, contentScale = ContentScale.Crop, modifier = Modifier.fillMaxSize()) }
        }
        Column(Modifier.weight(1f).padding(horizontal = 12.dp)) {
            Text(w.optString("title"), color = Vari.lumi, maxLines = 2, overflow = TextOverflow.Ellipsis)
            val ali = listOfNotNull(
                if (w.isNull("year")) null else w.optInt("year").toString(),
                if (w.optString("type") == "series") Teksti.sarja else Teksti.elokuva,
            ).joinToString(" · ")
            Text(ali, color = Vari.kuura, style = MaterialTheme.typography.bodySmall)
        }
        when (tila) {
            "none" -> OutlinedButton(enabled = !kiire, onClick = {
                kiire = true
                scope.launch {
                    tila = runCatching { api.toivo(w.optString("type"), w.optInt("tmdbId"), w.optString("title")) }
                        .map { "requested" }
                        .getOrElse { "virhe" }
                    kiire = false
                }
            }) { Text(Teksti.toivo) }
            "available" -> w.str("itemId")?.let { id -> TextButton(onClick = { onAvaa(id) }) { Text(Teksti.katso) } }
                ?: Text(Teksti.toiveKirjastossa, color = Vari.kuura, style = MaterialTheme.typography.bodySmall)
            "requested", "partial" -> Text(Teksti.toivottu, color = Vari.aurinko, style = MaterialTheme.typography.bodySmall)
            "blocked" -> Text(Teksti.eiToivottavissa, color = Vari.kuura, style = MaterialTheme.typography.bodySmall)
            "virhe" -> Text(Teksti.toiveEiOnnistunut, color = Vari.puolukka, style = MaterialTheme.typography.bodySmall)
        }
    }
}

/** Omat toiveet tiloineen (haku tyhjänä). */
@Composable
fun OmatToiveet(onAvaa: (String) -> Unit) {
    val api = LocalApi.current
    var omat by remember { mutableStateOf<List<JSONObject>?>(null) }
    LaunchedEffect(Unit) { omat = runCatching { api.omatToiveet().objects() }.getOrDefault(emptyList()) }
    val l = omat ?: return
    Column(Modifier.fillMaxWidth()) {
        Text(Teksti.toiveetOhje, color = Vari.kuura, style = MaterialTheme.typography.bodySmall, modifier = Modifier.padding(horizontal = 16.dp))
        if (l.isNotEmpty()) {
            Text(Teksti.omatToiveet, style = MaterialTheme.typography.titleMedium, color = Vari.lumi, modifier = Modifier.padding(16.dp, 16.dp, 16.dp, 4.dp))
            l.forEach { w ->
                Row(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 6.dp), verticalAlignment = Alignment.CenterVertically) {
                    Column(Modifier.weight(1f)) {
                        Text(w.optString("title"), color = Vari.lumi, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        val syy = w.str("reason")
                        Text(tilaTeksti(w.optString("status")) + (syy?.let { " · $it" } ?: ""), color = Vari.kuura, style = MaterialTheme.typography.bodySmall, maxLines = 2)
                    }
                    w.str("itemId")?.takeIf { w.optString("status") == "kirjastossa" }?.let { id -> TextButton(onClick = { onAvaa(id) }) { Text(Teksti.katso) } }
                }
            }
        }
    }
}

/** Etusivun yläosaan: toive tuli kirjastoon tai hylättiin. Kuitataan, kun käyttäjä sulkee. */
@Composable
fun ToiveIlmoitukset(onAvaa: (String) -> Unit) {
    val api = LocalApi.current
    val scope = rememberCoroutineScope()
    var ilmoitukset by remember { mutableStateOf<List<JSONObject>>(emptyList()) }
    LaunchedEffect(Unit) { ilmoitukset = runCatching { api.toiveIlmoitukset().objects() }.getOrDefault(emptyList()) }
    if (ilmoitukset.isEmpty()) return
    Column(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 4.dp).clip(RoundedCornerShape(10.dp)).background(Vari.yo1).padding(12.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
        ilmoitukset.forEach { w ->
            val tila = w.optString("status")
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(
                    if (tila == "kirjastossa") Teksti.toiveSaapui(w.optString("title")) else Teksti.toiveHylattiin(w.optString("title"), w.str("reason")),
                    color = Vari.lumi, modifier = Modifier.weight(1f), style = MaterialTheme.typography.bodyMedium,
                )
                w.str("itemId")?.takeIf { tila == "kirjastossa" }?.let { id -> TextButton(onClick = { onAvaa(id) }) { Text(Teksti.katso) } }
            }
        }
        TextButton(onClick = {
            val ids = ilmoitukset.map { it.optString("id") }
            ilmoitukset = emptyList()
            scope.launch { runCatching { api.kuittaaToiveet(ids) } }
        }, modifier = Modifier.align(Alignment.End)) { Text(Teksti.selva) }
    }
}

/** YouTube-traileri YouTube-sovellukseen tai selaimeen. */
fun avaaTraileri(ctx: Context, youtubeId: String) {
    runCatching {
        ctx.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse("https://www.youtube.com/watch?v=$youtubeId")).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
    }
}
