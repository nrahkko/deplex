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
import androidx.compose.ui.Alignment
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
import androidx.tv.material3.Card
import androidx.tv.material3.CardDefaults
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
    // TV beta.50 (ydin 1.5): lisämateriaalit (kirjaston videot ja YouTube). Vanha ydin: ei riviä.
    var lisat by remember(id) { mutableStateOf<List<JSONObject>>(emptyList()) }
    var lisaVirhe by remember(id) { mutableStateOf(false) }
    // TV beta.51 (ydin 1.6): puuttuvat jaksot (Sonarr) ja niiden pyytäminen. Vanha ydin: ei riviä.
    var puuttuvat by remember(id) { mutableStateOf<JSONObject?>(null) }
    var pyynto by remember(id) { mutableStateOf("") }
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
                scope.launch {
                    val l = api.lisamateriaalit(id)
                    lisat = l?.optJSONArray("kirjasto")?.objects().orEmpty() + l?.optJSONArray("youtube")?.objects().orEmpty()
                }
            }
            if (k.optString("type") == "series") {
                scope.launch { puuttuvat = api.puuttuvat(id)?.takeIf { it.optBoolean("tuettu") } }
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
            // TV beta.51: puuttuvat jaksot jaksorivin alla (määrä, jaksot ja pyyntöpainike).
            val pj = puuttuvat?.optJSONArray("puuttuvat")?.objects().orEmpty()
            if (sarja && pj.isNotEmpty()) {
                item {
                    PuuttuvatRivi(
                        jaksot = pj,
                        voiPyytaa = puuttuvat?.optBoolean("voiPyytaa") == true && pyynto.isEmpty(),
                        pyydetty = pyynto == "ok" || puuttuvat?.isNull("pyydetty") == false,
                        virhe = pyynto == "virhe",
                        kaynnissa = pyynto == "haku",
                    ) {
                        pyynto = "haku"
                        scope.launch {
                            pyynto = if (api.pyydaPuuttuvat(id)) "ok" else "virhe"
                            if (pyynto == "ok") api.puuttuvat(id)?.takeIf { it.optBoolean("tuettu") }?.let { puuttuvat = it }
                        }
                    }
                }
            }
            // TV beta.50: lisämateriaalit ennen jatko-osia kuten verkossa. Kirjaston video soittimeen, YouTube-video
            // television YouTube-sovellukseen (kuten traileri).
            if (lisat.isNotEmpty()) {
                item {
                    LisaRivi(lisat, if (lisaVirhe) Teksti.eiYoutubeaVideo else null) { l ->
                        val yt = l.str("youtubeId")
                        if (yt != null) lisaVirhe = !avaaTraileri(ctx, yt) else nav.mene(Ruutu.Toisto(l.getString("id"), l.alkukohta()))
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

/**
 * TV beta.51: puuttuvat jaksot: määrä, jaksot lyhyesti ("1x3, 1x7 …") ja pyyntöpainike tai tieto pyynnöstä.
 */
@Composable
private fun PuuttuvatRivi(jaksot: List<JSONObject>, voiPyytaa: Boolean, pyydetty: Boolean, virhe: Boolean, kaynnissa: Boolean, onPyyda: () -> Unit) {
    val luettelo = jaksot.take(12).joinToString(", ") { "${it.optInt("kausi")}x${it.optInt("jakso")}" } + if (jaksot.size > 12) " …" else ""
    Row(
        Modifier.padding(start = 48.dp, end = 48.dp, top = 18.dp),
        horizontalArrangement = Arrangement.spacedBy(18.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f, fill = false)) {
            Text(Teksti.puuttuu(jaksot.size), color = Vari.lumi, style = MaterialTheme.typography.titleMedium)
            Text(luettelo, color = Vari.kuura, style = MaterialTheme.typography.bodySmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
            if (pyydetty) Text(Teksti.puuttuvatPyydetty, color = Vari.kuura, style = MaterialTheme.typography.bodySmall)
            if (virhe) Text(Teksti.puuttuvatVirhe, color = Vari.aurinko, style = MaterialTheme.typography.bodySmall)
        }
        if (!pyydetty && (voiPyytaa || kaynnissa || virhe)) {
            Button(onClick = onPyyda, enabled = !kaynnissa) { Text(Teksti.pyydaPuuttuvat) }
        }
    }
}

/** TV beta.50: lisämateriaalien rivi; `viesti` (esim. YouTube puuttuu) rivin alla. */
@Composable
private fun LisaRivi(lisat: List<JSONObject>, viesti: String?, onClick: (JSONObject) -> Unit) {
    Column(Modifier.padding(vertical = 10.dp)) {
        Text(Teksti.lisamateriaalit, style = MaterialTheme.typography.titleMedium, color = Vari.lumi, modifier = Modifier.padding(start = 48.dp, bottom = 10.dp))
        LazyRow(contentPadding = PaddingValues(horizontal = 48.dp), horizontalArrangement = Arrangement.spacedBy(16.dp)) {
            items(lisat, key = { l -> l.str("youtubeId")?.let { "yt-$it" } ?: l.optString("id") }) { l -> LisaKortti(l) { onClick(l) } }
        }
        viesti?.let { Text(it, color = Vari.kuura, modifier = Modifier.padding(start = 48.dp, top = 8.dp)) }
    }
}

/**
 * TV beta.50: lisämateriaalin kortti (16:9): kuva, nimi ja "YouTube · Kausi 2 · Kulissien takaa · 12 min". Kirjaston
 * videon kuva on sen oma ruutukaappaus (juliste), YouTube-kuva tulee ytimen kautta.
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
    Column(Modifier.width(300.dp)) {
        Card(
            onClick = onClick,
            modifier = Modifier.fillMaxWidth().aspectRatio(16f / 9f),
            colors = CardDefaults.colors(containerColor = Vari.yo2),
            scale = CardDefaults.scale(focusedScale = 1.06f),
        ) {
            Box(Modifier.fillMaxSize()) {
                if (src != null) {
                    AsyncImage(
                        model = api.url(src),
                        imageLoader = kuvat,
                        contentDescription = lisa.optString("name"),
                        contentScale = ContentScale.Crop,
                        modifier = Modifier.fillMaxSize(),
                    )
                } else {
                    Text(lisa.optString("name"), Modifier.padding(12.dp), color = Vari.kuura, maxLines = 4)
                }
                lisa.katsottuOsuus()?.let { p ->
                    Box(Modifier.align(Alignment.BottomStart).fillMaxWidth().height(4.dp).background(Color(0x66000000))) {
                        Box(Modifier.fillMaxWidth(p).height(4.dp).background(Vari.aurinko))
                    }
                }
            }
        }
        Spacer(Modifier.height(6.dp))
        Text(lisa.optString("name"), maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.bodySmall, color = Vari.lumi)
        Text(tiedot, maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.labelSmall, color = Vari.kuura)
    }
}
