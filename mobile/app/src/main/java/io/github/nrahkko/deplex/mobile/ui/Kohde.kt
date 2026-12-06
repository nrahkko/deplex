package io.github.nrahkko.deplex.mobile.ui

import android.Manifest
import android.content.pm.PackageManager
import android.os.Build
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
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
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.ArrowBack
import androidx.compose.material.icons.filled.Favorite
import androidx.compose.material.icons.filled.FavoriteBorder
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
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
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.core.content.ContextCompat
import androidx.media3.exoplayer.offline.Download
import coil.compose.AsyncImage
import io.github.nrahkko.deplex.mobile.app
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import org.json.JSONObject

private val LADATTAVAT = setOf("movie", "episode", "video")

/** Arvio latauksen koosta: kesto × tavoitebittinopeus (muunnoksen raja). Alkuperäisestä ei arviota. */
fun arvioKoko(ticks: Long, laatu: String): Long? {
    val bps = when (laatu) {
        "720p" -> 4_000_000L
        "1080p" -> 8_000_000L
        else -> return null
    }
    return ticks / 10_000_000L * bps / 8
}

/** Laatuvalinta ennen latausta. `ticks`: yhteenlaskettu kesto arviota varten. */
@Composable
fun LatausDialogi(otsikko: String, ticks: Long, onPeruuta: () -> Unit, onLataa: (String) -> Unit) {
    val ctx = LocalContext.current
    val paikallinen = ctx.app.paikallinen
    val vapaa = remember { ctx.app.offline.vapaaTila() }
    var laatu by remember { mutableStateOf(paikallinen.latausLaatu) }
    var wifi by remember { mutableStateOf(paikallinen.vainWifi) }
    AlertDialog(
        onDismissRequest = onPeruuta,
        title = { Text(Teksti.lataaOtsikko(otsikko)) },
        text = {
            Column {
                listOf("original" to Teksti.alkuperainen, "1080p" to Teksti.laatu1080Arvio, "720p" to Teksti.laatu720Arvio).forEach { (k, nimi) ->
                    Row(Modifier.fillMaxWidth().clickable { laatu = k }, verticalAlignment = Alignment.CenterVertically) {
                        RadioButton(selected = laatu == k, onClick = { laatu = k })
                        Column {
                            Text(nimi)
                            val arvio = arvioKoko(ticks, k)
                            Text(
                                if (arvio != null) Teksti.noinKoko(koonTeksti(arvio)) else Teksti.kokoSellaisenaan,
                                style = MaterialTheme.typography.bodySmall, color = Vari.kuura,
                            )
                        }
                    }
                }
                Spacer(Modifier.height(8.dp))
                Row(Modifier.fillMaxWidth().clickable { wifi = !wifi }, verticalAlignment = Alignment.CenterVertically) {
                    androidx.compose.material3.Checkbox(checked = wifi, onCheckedChange = { wifi = it })
                    Text(Teksti.vainWifi)
                }
                Text(Teksti.vapaataTilaa(koonTeksti(vapaa)), style = MaterialTheme.typography.bodySmall, color = Vari.kuura)
            }
        },
        confirmButton = {
            TextButton(onClick = {
                paikallinen.latausLaatu = laatu
                ctx.app.offline.asetaVainWifi(wifi)
                onLataa(laatu)
            }) { Text(Teksti.lataa) }
        },
        dismissButton = { TextButton(onClick = onPeruuta) { Text(Teksti.peruuta) } },
    )
}

/** Latauksen tilateksti. */
fun latausTila(d: Download?): String = when (d?.state) {
    null -> ""
    Download.STATE_COMPLETED -> Teksti.tilaLadattu
    Download.STATE_DOWNLOADING -> Teksti.tilaLadataan(d.percentDownloaded.takeIf { it >= 0 }?.toInt() ?: 0)
    Download.STATE_QUEUED -> Teksti.tilaJonossa
    Download.STATE_STOPPED -> Teksti.tilaPysaytetty
    Download.STATE_FAILED -> Teksti.tilaEpaonnistui
    Download.STATE_REMOVING -> Teksti.tilaPoistetaan
    else -> Teksti.tilaOdottaa
}

/** Pyytää ilmoitusluvan (Android 13+) ennen ensimmäistä latausta; lataus alkaa joka tapauksessa. */
@Composable
fun rememberIlmoitusLupa(): (() -> Unit) -> Unit {
    val ctx = LocalContext.current
    var jatko by remember { mutableStateOf<(() -> Unit)?>(null) }
    val launcher = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {
        jatko?.invoke()
        jatko = null
    }
    return { toiminto ->
        if (Build.VERSION.SDK_INT >= 33 && ContextCompat.checkSelfPermission(ctx, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) {
            jatko = toiminto
            launcher.launch(Manifest.permission.POST_NOTIFICATIONS)
        } else {
            toiminto()
        }
    }
}

@Composable
fun KohdeRuutu(id: String) {
    val api = LocalApi.current
    val nav = LocalNav.current
    val kuvat = LocalKuvat.current
    val ctx = LocalContext.current
    val offline = ctx.app.offline
    val scope = rememberCoroutineScope()
    var k by remember(id) { mutableStateOf<JSONObject?>(null) }
    var virhe by remember(id) { mutableStateOf<String?>(null) }
    var suosikki by remember(id) { mutableStateOf(false) }
    var kaudet by remember(id) { mutableStateOf<List<JSONObject>>(emptyList()) }
    var kausi by remember(id) { mutableStateOf<String?>(null) }
    var jaksot by remember(id) { mutableStateOf<List<JSONObject>>(emptyList()) }
    var dialogi by remember(id) { mutableStateOf<List<JSONObject>?>(null) }
    var viesti by remember(id) { mutableStateOf<String?>(null) }
    var telkkari by remember(id) { mutableStateOf(false) }
    // alpha.6: traileri ja katsottu-merkintä.
    var traileri by remember(id) { mutableStateOf<String?>(null) }
    var katsottu by remember(id) { mutableStateOf(false) }
    // alpha.11 (ydin 1.5): lisämateriaalit (kirjaston videot ja YouTube). Vanha ydin: ei riviä.
    var lisat by remember(id) { mutableStateOf<List<JSONObject>>(emptyList()) }
    // alpha.12 (ydin 1.6): puuttuvat jaksot (Sonarr) ja niiden pyytäminen. Vanha ydin: ei osiota.
    var puuttuvat by remember(id) { mutableStateOf<JSONObject?>(null) }
    var pyynto by remember(id) { mutableStateOf("") }
    val pyydaLupa = rememberIlmoitusLupa()
    val lataukset by offline.lataukset.collectAsState()
    val kohteet by offline.kohteet.collectAsState()

    // Latausten edistyminen päivittyy sekunnin välein, kun sivu on auki.
    LaunchedEffect(Unit) {
        while (true) {
            offline.paivita()
            delay(1000)
        }
    }
    LaunchedEffect(id) {
        try {
            val js = api.item(id)
            k = js
            suosikki = js.optJSONObject("userData")?.optBoolean("favorite") ?: false
            katsottu = js.optJSONObject("userData")?.optBoolean("played") ?: false
            launch { traileri = runCatching { api.traileri(id) }.getOrNull() }
            if (js.optString("type") == "movie" || js.optString("type") == "series") launch {
                val l = api.lisamateriaalit(id)
                lisat = l?.optJSONArray("kirjasto")?.objects().orEmpty() + l?.optJSONArray("youtube")?.objects().orEmpty()
            }
            if (js.optString("type") == "series") {
                launch { puuttuvat = api.puuttuvat(id)?.takeIf { it.optBoolean("tuettu") } }
                val s = api.seasons(id).objects()
                kaudet = s
                kausi = s.firstOrNull { (it.optJSONObject("userData")?.optInt("unplayed", 0) ?: 0) > 0 }?.optString("id") ?: s.firstOrNull()?.optString("id")
            }
        } catch (e: Exception) {
            virhe = Teksti.kohdeEiLatautunut
        }
    }
    LaunchedEffect(kausi) {
        val s = kausi ?: return@LaunchedEffect
        jaksot = runCatching { api.episodes(id, s).objects() }.getOrDefault(emptyList())
    }

    val item = k
    if (item == null) {
        Viesti(virhe ?: Teksti.ladataan, toiminto = if (virhe != null) Teksti.takaisin to { nav.takaisin() } else null)
        return
    }
    val sarja = item.optString("type") == "series"
    val kuva = item.kuva("backdrop", "thumb", "poster")
    val profiili = Istunto.profiili.orEmpty()

    fun aloitaLataus(kohteet: List<JSONObject>, laatu: String) {
        dialogi = null
        pyydaLupa {
            scope.launch {
                var virheita = 0
                for (e in kohteet) {
                    try {
                        if (e.str("seriesName") == null) item.str("name")?.let { if (sarja) e.put("seriesName", it) }
                        offline.lataa(e, laatu, profiili)
                    } catch (ex: Exception) {
                        virheita++
                    }
                }
                viesti = if (virheita == 0) Teksti.latausAloitettu else Teksti.latauksiaEiAlkanut(virheita)
            }
        }
    }

    if (telkkari) {
        TelkkariDialogi(id, item.alkukohta(), onSulje = { telkkari = false })
    }

    /** alpha.11: kirjaston lisämateriaali soittimeen, YouTube-video YouTubeen (kuten traileri). */
    fun avaaLisa(l: JSONObject) {
        val yt = l.str("youtubeId")
        if (yt != null) avaaTraileri(ctx, yt) else nav.mene(Ruutu.Toisto(l.getString("id"), l.alkukohta()))
    }

    dialogi?.let { lista ->
        LatausDialogi(
            otsikko = if (lista.size == 1) lista[0].otsikko() else Teksti.jaksoja(lista.size),
            ticks = lista.sumOf { it.optLong("runtimeTicks") },
            onPeruuta = { dialogi = null },
            onLataa = { laatu -> aloitaLataus(lista, laatu) },
        )
    }

    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 24.dp)) {
        item {
            Box(Modifier.fillMaxWidth().aspectRatio(16f / 9f).background(Vari.yo2)) {
                if (kuva != null) {
                    AsyncImage(api.url(koko(kuva, 960)), imageLoader = kuvat, contentDescription = null, contentScale = ContentScale.Crop, modifier = Modifier.fillMaxSize())
                }
                Box(Modifier.fillMaxSize().background(androidx.compose.ui.graphics.Brush.verticalGradient(listOf(androidx.compose.ui.graphics.Color.Transparent, Vari.yo))))
                IconButton(onClick = { nav.takaisin() }, modifier = Modifier.padding(8.dp).background(androidx.compose.ui.graphics.Color(0x66000000), RoundedCornerShape(24.dp))) {
                    Icon(Icons.Default.ArrowBack, Teksti.takaisin, tint = Vari.lumi)
                }
            }
        }
        item {
            Column(Modifier.padding(horizontal = 16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                item.str("seriesName")?.let { Text(it, color = Vari.kuura) }
                Text(item.optString("name"), style = MaterialTheme.typography.headlineSmall, color = Vari.lumi)
                Text(
                    listOfNotNull(
                        if (item.isNull("year")) null else item.optInt("year").toString(),
                        item.str("officialRating"),
                        if (item.isNull("runtimeTicks")) null else kesto(item.optLong("runtimeTicks")),
                        item.optJSONArray("genres")?.let { g -> (0 until minOf(g.length(), 3)).joinToString(", ") { g.optString(it) } }?.ifEmpty { null },
                    ).joinToString(" · "),
                    color = Vari.kuura, style = MaterialTheme.typography.bodyMedium,
                )
                item.str("overview")?.let { Text(it, color = Vari.lumi, maxLines = 8, overflow = TextOverflow.Ellipsis) }

                val versiot = item.optJSONArray("versions")?.objects().orEmpty()
                if (versiot.size > 1) {
                    LazyRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        items(versiot, key = { it.optString("id") }) { v ->
                            FilterChip(
                                selected = v.optBoolean("current"),
                                onClick = { if (!v.optBoolean("current")) nav.korvaa(Ruutu.Kohde(v.getString("id"))) },
                                label = { Text(listOfNotNull(v.str("language"), v.str("quality")).joinToString(" · ").ifEmpty { "Versio" }) },
                            )
                        }
                    }
                }

                if (item.optString("type") in LADATTAVAT) {
                    val alku = item.alkukohta()
                    val dl = lataukset[id]
                    val ladattu = kohteet.any { it.id == id } && dl != null
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                        Button(onClick = { nav.mene(Ruutu.Toisto(id, alku, offline = ladattu && dl?.state == Download.STATE_COMPLETED)) }) {
                            Text(if (alku > 0) Teksti.jatka else Teksti.toista)
                        }
                        IconButton(onClick = { telkkari = true }) { Icon(TelkkariKuvake, Teksti.toistaTelkkarissa, tint = Vari.lumi) }
                        if (ladattu) {
                            OutlinedButton(onClick = { offline.poista(id) }) { Text(if (dl?.state == Download.STATE_COMPLETED) Teksti.poistaLataus else Teksti.peruutaLataus) }
                        } else {
                            OutlinedButton(onClick = { dialogi = listOf(item) }) { Text(Teksti.lataaNappi) }
                        }
                        IconButton(onClick = { scope.launch { suosikki = runCatching { api.favorite(id, !suosikki) }.getOrDefault(suosikki) } }) {
                            Icon(if (suosikki) Icons.Default.Favorite else Icons.Default.FavoriteBorder, Teksti.omaLista, tint = Vari.aurinko)
                        }
                    }
                    if (ladattu) Text(latausTila(dl), color = Vari.kuura, style = MaterialTheme.typography.bodySmall)
                } else if (sarja) {
                    IconButton(onClick = { scope.launch { suosikki = runCatching { api.favorite(id, !suosikki) }.getOrDefault(suosikki) } }) {
                        Icon(if (suosikki) Icons.Default.Favorite else Icons.Default.FavoriteBorder, Teksti.omaLista, tint = Vari.aurinko)
                    }
                }
                // alpha.10 (ydin 1.4): oma arvio (elokuvat ja sarjat; vanha ydin ei lähetä kenttää).
                if (item.has("omaArvio")) {
                    Arviointi(id, if (item.isNull("omaArvio")) null else item.optInt("omaArvio")) { api.arvio(id, it) }
                }
                // alpha.6: traileri (YouTube) ja katsottu-merkintä.
                if (traileri != null || item.optString("type") in LADATTAVAT) {
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        traileri?.let { t -> OutlinedButton(onClick = { avaaTraileri(ctx, t) }) { Text(Teksti.traileri) } }
                        if (item.optString("type") in LADATTAVAT) {
                            OutlinedButton(onClick = {
                                scope.launch { katsottu = runCatching { api.katsottu(id, !katsottu) }.getOrDefault(katsottu) }
                            }) { Text(if (katsottu) Teksti.katsottuMerkitty else Teksti.merkitseKatsotuksi) }
                        }
                    }
                }
                viesti?.let { Text(it, color = Vari.aurinko, style = MaterialTheme.typography.bodySmall) }
            }
        }
        if (sarja) {
            item {
                Column(Modifier.padding(top = 12.dp)) {
                    LazyRow(contentPadding = PaddingValues(horizontal = 16.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        items(kaudet, key = { it.optString("id") }) { s ->
                            FilterChip(selected = s.optString("id") == kausi, onClick = { kausi = s.optString("id") }, label = { Text(s.optString("name")) })
                        }
                    }
                    if (jaksot.isNotEmpty()) {
                        OutlinedButton(onClick = { dialogi = jaksot }, modifier = Modifier.padding(horizontal = 16.dp, vertical = 4.dp)) { Text(Teksti.lataaKausi) }
                    }
                }
            }
            items(jaksot, key = { it.optString("id") }) { e ->
                val eid = e.optString("id")
                val dl = lataukset[eid]
                Row(Modifier.fillMaxWidth().clickable { nav.mene(Ruutu.Toisto(eid, e.alkukohta(), offline = dl?.state == Download.STATE_COMPLETED)) }.padding(horizontal = 16.dp, vertical = 6.dp), verticalAlignment = Alignment.CenterVertically) {
                    Box(Modifier.width(140.dp).aspectRatio(16f / 9f).clip(RoundedCornerShape(6.dp)).background(Vari.yo2)) {
                        e.kuva("still", "thumb", "backdrop", "poster")?.let { AsyncImage(api.url(koko(it, 320)), imageLoader = kuvat, contentDescription = null, contentScale = ContentScale.Crop, modifier = Modifier.fillMaxSize()) }
                        e.katsottuOsuus()?.let { p ->
                            Box(Modifier.align(Alignment.BottomStart).fillMaxWidth().height(3.dp).background(androidx.compose.ui.graphics.Color(0x66000000))) {
                                Box(Modifier.fillMaxWidth(p).height(3.dp).background(Vari.aurinko))
                            }
                        }
                    }
                    Column(Modifier.weight(1f).padding(horizontal = 12.dp)) {
                        Text(e.otsikko(), maxLines = 2, overflow = TextOverflow.Ellipsis, color = Vari.lumi)
                        val sisalto = listOfNotNull(if (e.isNull("runtimeTicks")) null else kesto(e.optLong("runtimeTicks")), latausTila(dl).ifEmpty { null })
                        if (sisalto.isNotEmpty()) Text(sisalto.joinToString(" · "), style = MaterialTheme.typography.bodySmall, color = Vari.kuura)
                    }
                    if (dl == null) {
                        TextButton(onClick = { dialogi = listOf(e) }) { Text("⬇") }
                    } else {
                        TextButton(onClick = { offline.poista(eid) }) { Text(if (dl.state == Download.STATE_COMPLETED) "✓" else "✕") }
                    }
                }
            }
            // alpha.12: puuttuvat jaksot jaksolistan alla (määrä, jaksot ja pyyntöpainike).
            val pj = puuttuvat?.optJSONArray("puuttuvat")?.objects().orEmpty()
            if (pj.isNotEmpty()) item {
                val pyydetty = pyynto == "ok" || puuttuvat?.isNull("pyydetty") == false
                val luettelo = pj.take(12).joinToString(", ") { "${it.optInt("kausi")}x${it.optInt("jakso")}" } + if (pj.size > 12) " …" else ""
                Column(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 10.dp)) {
                    Text(Teksti.puuttuu(pj.size), color = Vari.lumi, style = MaterialTheme.typography.titleSmall)
                    Text(luettelo, color = Vari.kuura, style = MaterialTheme.typography.bodySmall, maxLines = 2, overflow = TextOverflow.Ellipsis)
                    if (pyydetty) {
                        Text(Teksti.puuttuvatPyydetty, color = Vari.kuura, style = MaterialTheme.typography.bodySmall)
                    } else if (puuttuvat?.optBoolean("voiPyytaa") == true || pyynto == "virhe") {
                        OutlinedButton(
                            onClick = {
                                pyynto = "haku"
                                scope.launch {
                                    pyynto = if (api.pyydaPuuttuvat(id)) "ok" else "virhe"
                                    if (pyynto == "ok") api.puuttuvat(id)?.takeIf { it.optBoolean("tuettu") }?.let { puuttuvat = it }
                                }
                            },
                            enabled = pyynto != "haku",
                            modifier = Modifier.padding(top = 4.dp),
                        ) { Text(Teksti.pyydaPuuttuvat) }
                    }
                    if (pyynto == "virhe") Text(Teksti.puuttuvatVirhe, color = Vari.aurinko, style = MaterialTheme.typography.bodySmall)
                }
            }
            if (lisat.isNotEmpty()) item { LisaRivi(lisat) { avaaLisa(it) } }
        } else {
            val samat = item.optJSONArray("collection")?.objects().orEmpty()
            val samankaltaiset = item.optJSONArray("similar")?.objects().orEmpty()
            if (lisat.isNotEmpty()) item { LisaRivi(lisat) { avaaLisa(it) } }
            if (samat.isNotEmpty()) item { Rivi(Teksti.samassaSarjassa, samat) { avaa(nav, it) } }
            if (samankaltaiset.isNotEmpty()) item { Rivi(Teksti.samankaltaisia, samankaltaiset) { avaa(nav, it) } }
        }
    }
}
