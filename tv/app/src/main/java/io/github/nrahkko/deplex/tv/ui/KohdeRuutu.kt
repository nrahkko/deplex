package io.github.nrahkko.deplex.tv.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.tv.material3.Button
import androidx.tv.material3.FilterChip
import androidx.tv.material3.MaterialTheme
import androidx.tv.material3.OutlinedButton
import androidx.tv.material3.Text
import coil.compose.AsyncImage
import kotlinx.coroutines.launch
import org.json.JSONObject
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.net.Uri

/** Versiovalinnan nimi kuten verkossa: kieli · laatu (HDR) · osa · näyte. */
private fun versionNimi(v: JSONObject): String {
    val osat = mutableListOf<String>()
    v.str("language")?.let { osat += Teksti.kieli(it, v.optBoolean("dub")) }
    osat += v.str("quality")?.let { if (v.optBoolean("hdr")) "$it HDR" else it } ?: Teksti.laatuTuntematon
    if (!v.isNull("part")) osat += Teksti.osa(v.optInt("part"))
    if (v.optBoolean("sample")) osat += Teksti.nayte
    return osat.joinToString(" · ")
}

private fun kesto(ticks: Long): String {
    val min = (ticks / 600_000_000L).toInt()
    return if (min >= 60) "${min / 60} t ${min % 60} min" else "$min min"
}

/** beta.18: traileri avautuu television YouTube-sovelluksessa (selainosoite varalla). */
private fun avaaTraileri(ctx: Context, youtubeId: String): Boolean {
    val yritykset = listOf(
        Intent(Intent.ACTION_VIEW, Uri.parse("vnd.youtube:$youtubeId")),
        Intent(Intent.ACTION_VIEW, Uri.parse("https://www.youtube.com/watch?v=$youtubeId")),
    )
    for (i in yritykset) {
        try {
            ctx.startActivity(i.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
            return true
        } catch (_: ActivityNotFoundException) {
        }
    }
    return false
}

@Composable
fun KohdeRuutu(id: String) {
    val api = LocalApi.current
    val nav = LocalNav.current
    val kuvat = LocalKuvat.current
    var kohde by remember(id) { mutableStateOf<JSONObject?>(null) }
    var kaudet by remember(id) { mutableStateOf<List<JSONObject>>(emptyList()) }
    var kausi by remember(id) { mutableStateOf<String?>(null) }
    var jaksot by remember(id) { mutableStateOf<List<JSONObject>>(emptyList()) }
    var virhe by remember(id) { mutableStateOf<String?>(null) }
    var suosikki by remember(id) { mutableStateOf(false) }
    var traileri by remember(id) { mutableStateOf<String?>(null) }
    var traileriVirhe by remember(id) { mutableStateOf(false) }
    // TV beta.49 (ydin 1.4): oma arvio. Kenttä puuttuu vanhalta ytimeltä ja jaksoilta: ei painikkeita.
    var arvioKaytossa by remember(id) { mutableStateOf(false) }
    var arvio by remember(id) { mutableStateOf<Int?>(null) }
    var arvioVirhe by remember(id) { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    val ctx = LocalContext.current

    LaunchedEffect(id) {
        try {
            val k = api.item(id)
            kohde = k
            suosikki = k.optJSONObject("userData")?.optBoolean("favorite") ?: false
            arvioKaytossa = k.has("omaArvio")
            arvio = if (k.isNull("omaArvio")) null else k.optInt("omaArvio")
            if (k.optString("type") == "movie" || k.optString("type") == "series") {
                scope.launch { traileri = runCatching { api.trailer(id) }.getOrNull() }
            }
            if (k.optString("type") == "series") {
                kaudet = api.seasons(id).objects()
                // Ensimmäinen kesken oleva tai katsomaton kausi.
                kausi = kaudet.firstOrNull { (it.optJSONObject("userData")?.optInt("unplayed", 0) ?: 0) > 0 }?.optString("id")
                    ?: kaudet.firstOrNull()?.optString("id")
            }
        } catch (e: Exception) {
            virhe = Teksti.virhe
        }
    }
    LaunchedEffect(kausi) {
        val s = kausi ?: return@LaunchedEffect
        jaksot = runCatching { api.episodes(id, s).objects() }.getOrDefault(emptyList())
    }

    val k = kohde
    if (k == null) {
        Viesti(virhe ?: Teksti.ladataan)
        return
    }
    val toista = remember { FocusRequester() }
    val sarja = k.optString("type") == "series"
    val tausta = k.kuva("backdrop", "still", "thumb")

    Box(Modifier.fillMaxSize()) {
        if (tausta != null) {
            AsyncImage(api.url(koko(tausta, 1280)), imageLoader = kuvat, contentDescription = null, contentScale = ContentScale.Crop, modifier = Modifier.fillMaxSize())
            Box(Modifier.fillMaxSize().background(Brush.horizontalGradient(listOf(Vari.yo, Vari.yo.copy(alpha = 0.85f), Color.Transparent))))
            Box(Modifier.fillMaxSize().background(Brush.verticalGradient(listOf(Color.Transparent, Vari.yo), startY = 300f)))
        }
        // beta.17: vaakareunus kohteittain, jotta Rivi-osat (omalla 48 dp:n reunuksellaan) asettuvat samaan linjaan.
        LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(top = 64.dp, bottom = 32.dp)) {
            item {
                Column(Modifier.padding(horizontal = 48.dp).fillMaxWidth(0.55f), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    k.str("seriesName")?.let { Text(it, color = Vari.kuura, style = MaterialTheme.typography.titleMedium) }
                    Text(k.otsikko(), style = MaterialTheme.typography.displaySmall, color = Vari.lumi)
                    val tiedot = listOfNotNull(
                        if (k.isNull("year")) null else k.optInt("year").toString(),
                        k.str("officialRating"),
                        if (k.isNull("runtimeTicks")) null else kesto(k.optLong("runtimeTicks")),
                        k.optJSONArray("genres")?.let { g -> (0 until minOf(g.length(), 3)).joinToString(", ") { g.optString(it) } }?.ifEmpty { null },
                    )
                    Text(tiedot.joinToString("  ·  "), color = Vari.kuura)
                    k.str("overview")?.let { Text(it, color = Vari.lumi, maxLines = 6, overflow = TextOverflow.Ellipsis) }
                    val versiot = k.optJSONArray("versions")?.objects().orEmpty()
                    if (!sarja && versiot.size > 1) {
                        Text(Teksti.versio, color = Vari.kuura, style = MaterialTheme.typography.labelLarge, modifier = Modifier.padding(top = 4.dp))
                        LazyRow(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                            items(versiot, key = { it.optString("id") }) { v ->
                                val tama = v.optBoolean("current")
                                FilterChip(
                                    selected = tama,
                                    onClick = { if (!tama) nav.korvaa(Ruutu.Kohde(v.getString("id"))) },
                                ) {
                                    Column {
                                        Text(versionNimi(v))
                                        v.str("hint")?.let { Text(it, maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.labelSmall) }
                                    }
                                }
                            }
                        }
                    }
                    // beta.17: Oma lista (profiilin Jellyfin-suosikki).
                    val listaNappi: @Composable () -> Unit = {
                        OutlinedButton(onClick = {
                            scope.launch { suosikki = runCatching { api.favorite(id, !suosikki) }.getOrDefault(suosikki) }
                        }) { Text(if (suosikki) Teksti.omallaListalla else Teksti.omalleListalle) }
                    }
                    // beta.18: traileri (YouTube-sovellus).
                    val traileriNappi: @Composable () -> Unit = {
                        traileri?.let { t ->
                            OutlinedButton(onClick = { traileriVirhe = !avaaTraileri(ctx, t) }) { Text(Teksti.traileri) }
                        }
                    }
                    if (!sarja) {
                        val alku = k.alkukohta()
                        Row(horizontalArrangement = Arrangement.spacedBy(12.dp), modifier = Modifier.padding(top = 8.dp)) {
                            if (alku > 0) {
                                Button(onClick = { nav.mene(Ruutu.Toisto(id, alku)) }, modifier = Modifier.focusRequester(toista)) { Text(Teksti.jatka) }
                                Button(onClick = { nav.mene(Ruutu.Toisto(id, 0)) }) { Text(Teksti.alusta) }
                            } else {
                                Button(onClick = { nav.mene(Ruutu.Toisto(id, 0)) }, modifier = Modifier.focusRequester(toista)) { Text(Teksti.toista) }
                            }
                            listaNappi()
                            traileriNappi()
                        }
                    } else {
                        Row(horizontalArrangement = Arrangement.spacedBy(12.dp), modifier = Modifier.padding(top = 8.dp)) {
                            listaNappi()
                            traileriNappi()
                        }
                    }
                    if (arvioKaytossa) {
                        // Sama painike koko ajan (ei vaihdeta Button/OutlinedButton), jotta kohdistus pysyy painalluksessa.
                        Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                            listOf(-1 to Teksti.arvioAlas, 1 to Teksti.arvioYlos, 2 to Teksti.arvioRakastin).forEach { (a, nimi) ->
                                OutlinedButton(onClick = {
                                    val vanha = arvio
                                    val uusi = if (vanha == a) null else a
                                    arvio = uusi
                                    arvioVirhe = false
                                    scope.launch {
                                        if (runCatching { api.arvio(id, uusi) }.isFailure) {
                                            arvio = vanha
                                            arvioVirhe = true
                                        }
                                    }
                                }) { Text(if (arvio == a) "✓  $nimi" else nimi) }
                            }
                        }
                        if (arvioVirhe) Text(Teksti.arvioVirhe, color = Vari.kuura)
                    }
                    if (traileriVirhe) Text(Teksti.eiYoutubea, color = Vari.kuura)
                }
            }
            if (sarja && kaudet.isNotEmpty()) {
                item {
                    LazyRow(
                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                        contentPadding = PaddingValues(horizontal = 48.dp),
                        modifier = Modifier.padding(top = 24.dp),
                    ) {
                        items(kaudet, key = { it.optString("id") }) { s ->
                            FilterChip(
                                selected = s.optString("id") == kausi,
                                onClick = { kausi = s.optString("id") },
                                modifier = if (s.optString("id") == kausi) Modifier.focusRequester(toista) else Modifier,
                            ) { Text(s.optString("name")) }
                        }
                    }
                }
                item {
                    LazyRow(
                        horizontalArrangement = Arrangement.spacedBy(16.dp),
                        contentPadding = PaddingValues(horizontal = 48.dp),
                        modifier = Modifier.padding(top = 16.dp),
                    ) {
                        items(jaksot, key = { it.optString("id") }) { e ->
                            Kortti(e, leveä = true, leveys = 280.dp) { nav.mene(Ruutu.Toisto(e.getString("id"), e.alkukohta())) }
                        }
                    }
                }
            }
            // beta.17: jatko-osat (saman TMDb-kokoelman elokuvat) ja samankaltaiset kuten verkossa.
            val kokoelma = k.optJSONArray("collection")?.objects().orEmpty()
            val samat = k.optJSONArray("similar")?.objects().orEmpty()
            if (kokoelma.isNotEmpty()) {
                item { Rivi(Teksti.samassaSarjassa, kokoelma) { avaa(nav, it) } }
            }
            if (samat.isNotEmpty()) {
                item { Rivi(Teksti.samankaltaisia, samat) { avaa(nav, it) } }
            }
        }
    }
    LaunchedEffect(k, kaudet) { runCatching { toista.requestFocus() } }
}
