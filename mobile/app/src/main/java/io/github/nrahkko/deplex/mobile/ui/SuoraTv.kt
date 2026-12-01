package io.github.nrahkko.deplex.mobile.ui

import android.net.Uri
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.ArrowBack
import androidx.compose.material.icons.filled.Build
import androidx.compose.runtime.rememberCoroutineScope
import io.github.nrahkko.deplex.mobile.data.Diagnostiikka
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.media3.common.MediaItem
import androidx.media3.common.MimeTypes
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.datasource.okhttp.OkHttpDataSource
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory
import coil.compose.AsyncImage
import io.github.nrahkko.deplex.mobile.PipTila
import io.github.nrahkko.deplex.mobile.data.ApiException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import org.json.JSONObject
import java.time.Duration
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter

private val KELLO: DateTimeFormatter = DateTimeFormatter.ofPattern("HH:mm").withZone(ZoneId.systemDefault())

private fun aika(s: String?): Instant? = s?.let { runCatching { Instant.parse(it) }.getOrNull() }

private fun JSONObject.alku(): Instant? = aika(str("start"))
private fun JSONObject.loppu(): Instant? = aika(str("end"))

private fun JSONObject.kellonaika(): String = listOfNotNull(alku(), loppu()).joinToString("–") { KELLO.format(it) }

private fun JSONObject.osuus(nyt: Instant): Float? {
    val a = alku() ?: return null
    val l = loppu() ?: return null
    val kesto = Duration.between(a, l).seconds.toFloat()
    if (kesto <= 0f) return null
    return (Duration.between(a, nyt).seconds / kesto).coerceIn(0f, 1f)
}

@Composable
fun SuoraTvRuutu() {
    val api = LocalApi.current
    val nav = LocalNav.current
    var valilehti by remember { mutableStateOf(0) }
    var kanavat by remember { mutableStateOf<List<JSONObject>?>(null) }
    var virhe by remember { mutableStateOf<String?>(null) }
    var yritys by remember { mutableStateOf(0) }
    var nyt by remember { mutableStateOf(Instant.now()) }
    // alpha.3 (kuten TV beta.31): yksityiset omat kanavat yksityisellä PIN-koodilla.
    var yksityiset by remember { mutableStateOf<JSONObject?>(null) }
    var pinAuki by remember { mutableStateOf(false) }
    var pinVirhe by remember { mutableStateOf<String?>(null) }
    val scope = rememberCoroutineScope()

    LaunchedEffect(yritys) {
        while (true) {
            try {
                val vastaus = api.liveChannelList()
                kanavat = vastaus.optJSONArray("channels")?.objects().orEmpty()
                yksityiset = vastaus.optJSONObject("privateChannels")
                virhe = null
            } catch (e: ApiException) {
                if (kanavat == null) virhe = if (e.status == 502) Teksti.moottoriAlhaalla else Teksti.kanavatEiLatautuneet
            } catch (e: Exception) {
                if (kanavat == null) virhe = Teksti.yhteysVirhe
            }
            nyt = Instant.now()
            delay(60_000)
        }
    }
    if (pinAuki) {
        PinDialogi(Teksti.yksityisetKanavat, pinVirhe, onPeruuta = { pinAuki = false; pinVirhe = null }) { pin ->
            scope.launch {
                try {
                    api.unlockPrivate(pin)
                    pinVirhe = null
                    pinAuki = false
                    yritys++
                } catch (e: ApiException) {
                    pinVirhe = when (e.code) {
                        "wrong_pin" -> Teksti.pinYrityksia(e.body?.optInt("remaining") ?: 0)
                        "locked" -> Teksti.yksityisetLukittu
                        else -> Teksti.virhe
                    }
                } catch (e: Exception) {
                    pinVirhe = Teksti.yhteysVirhe
                }
            }
        }
    }
    Column(Modifier.fillMaxSize()) {
        Row(Modifier.padding(16.dp, 12.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            FilterChip(selected = valilehti == 0, onClick = { valilehti = 0 }, label = { Text(Teksti.kanavat) })
            FilterChip(selected = valilehti == 1, onClick = { valilehti = 1 }, label = { Text(Teksti.ohjelmaopas) })
        }
        val lista = kanavat
        if (lista == null) {
            Viesti(virhe ?: Teksti.ladataan, toiminto = virhe?.let { Teksti.yritaUudelleen to { yritys++ } })
        } else if (valilehti == 0) {
            LazyColumn(contentPadding = PaddingValues(horizontal = 16.dp, vertical = 4.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                items(lista, key = { it.optString("id") }) { c -> KanavaRivi(c, nyt) { nav.mene(Ruutu.Kanava(c.optString("id"), c.optString("name"))) } }
                // alpha.3: yksityisten kanavien avaus tai lukitus listan lopussa (vain jos tilillä on yksityinen PIN).
                val yks = yksityiset
                if (yks != null && yks.optBoolean("available")) {
                    item(key = "yksityiset") {
                        val auki = yks.optBoolean("unlocked")
                        Row(
                            Modifier.fillMaxWidth().clip(RoundedCornerShape(10.dp)).background(Vari.yo1)
                                .clickable { if (auki) scope.launch { api.lockPrivate(); yritys++ } else { pinVirhe = null; pinAuki = true } }
                                .padding(14.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Text("🔒", modifier = Modifier.padding(end = 12.dp))
                            Column {
                                Text(Teksti.yksityisetKanavat, color = Vari.lumi)
                                Text(
                                    if (auki) Teksti.yksityisetAuki(yks.str("until")?.let { runCatching { KELLO.format(Instant.parse(it)) }.getOrNull() } ?: "") else Teksti.yksityisetAvaa,
                                    color = Vari.kuura,
                                    style = MaterialTheme.typography.bodySmall,
                                )
                            }
                        }
                    }
                }
            }
        } else {
            Opas(lista) { c -> nav.mene(Ruutu.Kanava(c.optString("id"), c.optString("name"))) }
        }
    }
}

@Composable
private fun KanavaLogo(c: JSONObject, koko: Int = 48) {
    val api = LocalApi.current
    val kuvat = LocalKuvat.current
    Box(Modifier.size(koko.dp).clip(RoundedCornerShape(8.dp)).background(Color(0xFFE9E4D8)), contentAlignment = Alignment.Center) {
        val kuva = c.str("image")
        if (kuva != null) AsyncImage(api.url(kuva), imageLoader = kuvat, contentDescription = c.optString("name"), contentScale = ContentScale.Fit, modifier = Modifier.fillMaxSize().padding(4.dp))
        else Text(c.optString("name").take(2), color = Color(0xFF14110A))
    }
}

@Composable
private fun KanavaRivi(c: JSONObject, nyt: Instant, onClick: () -> Unit) {
    val ohjelma = c.optJSONObject("now")
    val seuraava = c.optJSONArray("upcoming")?.optJSONObject(0)
    Row(
        Modifier.fillMaxWidth().clip(RoundedCornerShape(10.dp)).background(Vari.yo1).clickable(onClick = onClick).padding(10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        KanavaLogo(c)
        Column(Modifier.weight(1f).padding(start = 12.dp)) {
            Text(listOfNotNull(c.str("number"), (if (c.optBoolean("private")) "🔒 " else "") + c.optString("name")).joinToString("  "), color = Vari.lumi, maxLines = 1, overflow = TextOverflow.Ellipsis)
            if (ohjelma != null) {
                Text("${ohjelma.kellonaika()}  ${ohjelma.optString("name")}", color = Vari.kuura, style = MaterialTheme.typography.bodySmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
                ohjelma.osuus(nyt)?.let { p ->
                    Box(Modifier.padding(top = 4.dp).fillMaxWidth().height(3.dp).background(Vari.yo2)) { Box(Modifier.fillMaxWidth(p).height(3.dp).background(Vari.aurinko)) }
                }
            }
            if (seuraava != null) Text("${Teksti.seuraavaksi} ${seuraava.kellonaika().substringBefore("–")} ${seuraava.optString("name")}", color = Vari.kuura, style = MaterialTheme.typography.labelSmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
    }
}

/** Ohjelmaopas: kanavat ryhminä, ohjelmat aikajärjestyksessä seuraavien 24 tunnin ajalta. */
@Composable
private fun Opas(kanavat: List<JSONObject>, avaa: (JSONObject) -> Unit) {
    val api = LocalApi.current
    var ohjelmat by remember { mutableStateOf<List<JSONObject>?>(null) }
    var virhe by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) {
        try {
            val alku = Instant.now().minus(Duration.ofHours(1))
            ohjelmat = api.liveGuide(alku.toString(), 24).optJSONArray("programs")?.objects().orEmpty()
        } catch (e: Exception) {
            virhe = true
        }
    }
    val lista = ohjelmat
    if (lista == null) {
        Viesti(if (virhe) Teksti.opasEiLatautunut else Teksti.ladataan)
        return
    }
    val nyt = Instant.now()
    val ryhmat = lista.groupBy { it.optString("channelId") }
    LazyColumn(contentPadding = PaddingValues(bottom = 16.dp)) {
        kanavat.forEach { c ->
            val omat = ryhmat[c.optString("id")].orEmpty()
                .filter { (it.loppu() ?: nyt) > nyt }
                .sortedBy { it.alku() }
            if (omat.isEmpty()) return@forEach
            item(key = "k_" + c.optString("id")) {
                Row(Modifier.fillMaxWidth().background(Vari.yo1).clickable { avaa(c) }.padding(12.dp, 8.dp), verticalAlignment = Alignment.CenterVertically) {
                    KanavaLogo(c, 36)
                    Text(c.optString("name"), color = Vari.lumi, modifier = Modifier.padding(start = 10.dp))
                }
            }
            items(omat.take(12), key = { "o_" + c.optString("id") + it.optString("id") + it.optString("start") }) { o ->
                val kaynnissa = (o.alku() ?: nyt) <= nyt
                Row(Modifier.fillMaxWidth().clickable(enabled = kaynnissa) { avaa(c) }.padding(16.dp, 6.dp)) {
                    Text(KELLO.format(o.alku() ?: nyt), color = if (kaynnissa) Vari.aurinko else Vari.kuura, modifier = Modifier.width(56.dp))
                    Column {
                        Text(o.optString("name"), color = Vari.lumi, maxLines = 2, overflow = TextOverflow.Ellipsis)
                        val jakso = listOfNotNull(
                            if (o.isNull("seasonNumber") || o.optInt("seasonNumber") == 0) null else "${Teksti.kausiLyh}${o.optInt("seasonNumber")}",
                            if (o.isNull("episodeNumber") || o.optInt("episodeNumber") == 0) null else "${Teksti.jaksoLyh}${o.optInt("episodeNumber")}",
                            o.str("episodeTitle"),
                        ).joinToString(" ")
                        if (jakso.isNotEmpty()) Text(jakso, color = Vari.kuura, style = MaterialTheme.typography.bodySmall)
                    }
                }
            }
        }
    }
}

/** Kanavan toisto (HLS ytimen kautta). Lähetys suljetaan poistuttaessa, jotta viritin vapautuu. */
@Composable
fun KanavaRuutu(r: Ruutu.Kanava) {
    val ctx = LocalContext.current
    val api = LocalApi.current
    val nav = LocalNav.current
    var pb by remember(r) { mutableStateOf<JSONObject?>(null) }
    var virhe by remember(r) { mutableStateOf<String?>(null) }
    var yritys by remember(r) { mutableStateOf(0) }
    var ohjaimet by remember(r) { mutableStateOf(true) }

    KokoRuutu()
    LaunchedEffect(r, yritys) {
        virhe = null
        pb = try {
            api.livePlay(r.id)
        } catch (e: ApiException) {
            virhe = if (e.code == "engine_unavailable") Teksti.moottoriAlhaalla else Teksti.kanavaEiAvautunut(e.status)
            Diagnostiikka.kirjaa("suora", "kanava ei avautunut: ${e.status} ${e.code}")
            null
        } catch (e: Exception) {
            virhe = Teksti.yhteysVirhe
            null
        }
    }
    var vikaAuki by remember(r) { mutableStateOf(false) }
    if (vikaAuki) Vikailmoitus(Valinnat.suora, "suora", "/mobiili/suora/${r.id}", null, null, alku = if (pb == null && virhe != null) Valinnat.eiAla else null) { vikaAuki = false }
    val p = pb
    if (p == null) {
        Viesti(
            virhe ?: Teksti.avataanKanavaa(r.nimi),
            toiminto = virhe?.let { Teksti.yritaUudelleen to { yritys++ } },
            toinen = Teksti.takaisin to { nav.takaisin() },
            kolmas = virhe?.let { Teksti.ilmoitaBugi to { vikaAuki = true } },
        )
        return
    }
    val player = remember(p) {
        ExoPlayer.Builder(ctx)
            .setMediaSourceFactory(DefaultMediaSourceFactory(OkHttpDataSource.Factory(api.httpPitka)))
            .build()
            .apply {
                setMediaItem(MediaItem.Builder().setUri(Uri.parse(api.url(p.getString("url")))).apply { if (p.optString("kind") == "hls" || p.optString("url").contains(".m3u8")) setMimeType(MimeTypes.APPLICATION_M3U8) }.build())
                playWhenReady = true
                prepare()
            }
    }
    DisposableEffect(player) {
        val kuuntelija = object : Player.Listener {
            override fun onPlaybackStateChanged(state: Int) {
                PipTila.sallittu = state == Player.STATE_READY || state == Player.STATE_BUFFERING
            }

            override fun onPlayerError(error: PlaybackException) {
                Diagnostiikka.kirjaa("suora", "virhe ${error.errorCodeName}")
                virhe = Teksti.lahetysKeskeytyi
                pb = null
            }
        }
        player.addListener(kuuntelija)
        onDispose {
            PipTila.sallittu = false
            player.removeListener(kuuntelija)
            player.release()
            CoroutineScope(Dispatchers.IO).launch(NonCancellable) { api.liveStop(p) }
        }
    }
    // Taustalle: lähetys kiinni heti (ei kuva kuvassa -tilassa).
    val elinkaari = LocalLifecycleOwner.current.lifecycle
    DisposableEffect(player, elinkaari) {
        val o = LifecycleEventObserver { _, e -> if (e == Lifecycle.Event.ON_STOP && !PipTila.pipissa) nav.takaisin() }
        elinkaari.addObserver(o)
        onDispose { elinkaari.removeObserver(o) }
    }
    Box(Modifier.fillMaxSize().background(Color.Black)) {
        SoitinNakyma(player, null) { ohjaimet = it }
        if (ohjaimet && !PipTila.pipissa) {
            Row(Modifier.align(Alignment.TopStart).padding(8.dp), verticalAlignment = Alignment.CenterVertically) {
                IconButton(onClick = { nav.takaisin() }, modifier = Modifier.background(Color(0x66000000), RoundedCornerShape(24.dp))) {
                    Icon(Icons.Default.ArrowBack, Teksti.takaisin, tint = Color.White)
                }
                Text(r.nimi, color = Color.White, modifier = Modifier.padding(start = 12.dp))
            }
            IconButton(onClick = { vikaAuki = true }, modifier = Modifier.align(Alignment.TopEnd).padding(8.dp).background(Color(0x66000000), RoundedCornerShape(24.dp))) {
                Icon(Icons.Default.Build, Teksti.ilmoitaBugi, tint = Color.White)
            }
        }
    }
}
