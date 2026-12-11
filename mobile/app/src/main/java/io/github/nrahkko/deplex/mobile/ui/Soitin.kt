package io.github.nrahkko.deplex.mobile.ui

import android.app.Activity
import android.content.pm.ActivityInfo
import android.net.Uri
import android.view.ViewGroup
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.ArrowBack
import androidx.compose.material3.Button
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.MimeTypes
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.datasource.okhttp.OkHttpDataSource
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory
import androidx.media3.ui.CaptionStyleCompat
import androidx.media3.ui.PlayerView
import androidx.media3.ui.SubtitleView
import androidx.media3.ui.TimeBar
import androidx.compose.ui.unit.IntOffset
import androidx.compose.material.icons.filled.Build
import io.github.nrahkko.deplex.mobile.data.Diagnostiikka
import io.github.nrahkko.deplex.mobile.PipTila
import io.github.nrahkko.deplex.mobile.app
import io.github.nrahkko.deplex.mobile.data.ApiException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import org.json.JSONObject

private const val TICKS_PER_MS = 10_000L

/** Koko ruudun tila: järjestelmäpalkit piiloon ja puhelimessa vaakasuunta toiston ajaksi. */
@Composable
internal fun KokoRuutu() {
    val ctx = LocalContext.current
    val vaaka = LocalConfiguration.current.screenWidthDp < 600
    DisposableEffect(Unit) {
        val a = ctx as? Activity
        val ohjain = a?.let { WindowCompat.getInsetsController(it.window, it.window.decorView) }
        ohjain?.systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
        ohjain?.hide(WindowInsetsCompat.Type.systemBars())
        if (vaaka) a?.requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE
        onDispose {
            ohjain?.show(WindowInsetsCompat.Type.systemBars())
            a?.requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED
        }
    }
}

/** Tekstityksen ulkoasu profiilin asetuksista (koko s/m/l/xl, tausta none/shadow/box, väri white/yellow). */
internal fun tekstitysTyyli(v: SubtitleView, a: JSONObject?) {
    val koko = when (a?.optString("subtitleSize")) {
        "s" -> 0.8f
        "l" -> 1.25f
        "xl" -> 1.6f
        else -> 1f
    }
    val tausta = a?.optString("subtitleBackground") ?: "box"
    val vari = if (a?.optString("subtitleColor") == "yellow") 0xFFFFD84A.toInt() else 0xFFFFFFFF.toInt()
    val pohja = if (tausta == "box") 0xAD000000.toInt() else 0x00000000
    val reuna = if (tausta == "shadow") CaptionStyleCompat.EDGE_TYPE_DROP_SHADOW else CaptionStyleCompat.EDGE_TYPE_NONE
    v.setApplyEmbeddedStyles(false)
    v.setStyle(CaptionStyleCompat(vari, pohja, 0x00000000, reuna, 0xFF000000.toInt(), null))
    v.setFractionalTextSize(SubtitleView.DEFAULT_TEXT_SIZE_FRACTION * koko)
    val nosto = (a?.optInt("subtitleLift", 0) ?: 0).coerceIn(0, 40)
    v.setBottomPaddingFraction(SubtitleView.DEFAULT_BOTTOM_PADDING_FRACTION + nosto / 100f)
}

/** Soittimen näkymä: media3 PlayerView omilla ohjaimillaan (tauko, kelaus, tekstitys, nopeus). */
@Composable
internal fun SoitinNakyma(player: ExoPlayer, asetukset: JSONObject?, onKurkistus: ((Kurkistus?) -> Unit)? = null, onOhjaimet: (Boolean) -> Unit) {
    AndroidView(
        modifier = Modifier.fillMaxSize(),
        factory = { c ->
            PlayerView(c).apply {
                layoutParams = ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT)
                this.player = player
                useController = true
                setShowSubtitleButton(true)
                controllerShowTimeoutMs = 3000
                keepScreenOn = true
                setControllerVisibilityListener(PlayerView.ControllerVisibilityListener { v -> onOhjaimet(v == android.view.View.VISIBLE) })
                subtitleView?.let { tekstitysTyyli(it, asetukset) }
                // alpha.3: esikatselukuva kelattaessa (aikajanan kohta suhteessa soittimen näkymään).
                if (onKurkistus != null) {
                    val nakyma = this
                    (findViewById<android.view.View>(androidx.media3.ui.R.id.exo_progress) as? TimeBar)?.addListener(object : TimeBar.OnScrubListener {
                        fun nayta(tb: TimeBar, ms: Long) {
                            val v = tb as? android.view.View ?: return
                            val a = IntArray(2).also { v.getLocationInWindow(it) }
                            val b = IntArray(2).also { nakyma.getLocationInWindow(it) }
                            val kesto = player.duration.takeIf { it > 0 } ?: return
                            val x = a[0] - b[0] + (v.width * (ms.toDouble() / kesto)).toInt()
                            onKurkistus(Kurkistus(ms, IntOffset(x, a[1] - b[1])))
                        }
                        override fun onScrubStart(timeBar: TimeBar, position: Long) = nayta(timeBar, position)
                        override fun onScrubMove(timeBar: TimeBar, position: Long) = nayta(timeBar, position)
                        override fun onScrubStop(timeBar: TimeBar, position: Long, canceled: Boolean) = onKurkistus(null)
                    })
                }
            }
        },
        update = { v ->
            v.useController = !PipTila.pipissa
            v.subtitleView?.let { tekstitysTyyli(it, asetukset) }
        },
    )
}

/** Elokuva tai jakso: verkosta tai ladatusta tiedostosta (`offline`). */
@Composable
fun ToistoRuutu(r: Ruutu.Toisto) {
    KokoRuutu()
    if (r.offline) OfflineToisto(r) else VerkkoToisto(r)
}

@Composable
private fun VerkkoToisto(r: Ruutu.Toisto) {
    val ctx = LocalContext.current
    val api = LocalApi.current
    val nav = LocalNav.current
    val paikallinen = ctx.app.paikallinen
    val scope = rememberCoroutineScope()
    var pb by remember(r) { mutableStateOf<JSONObject?>(null) }
    var virhe by remember(r) { mutableStateOf<String?>(null) }
    var aani by remember(r) { mutableStateOf<Int?>(r.aani) }
    var alkuMs by remember(r) { mutableStateOf(r.alku / TICKS_PER_MS) }
    var yritys by remember(r) { mutableStateOf(0) }
    var seuraava by remember(r) { mutableStateOf<JSONObject?>(null) }
    var loppu by remember(r) { mutableStateOf(false) }
    var asetukset by remember(r) { mutableStateOf<JSONObject?>(null) }
    var ohjaimet by remember(r) { mutableStateOf(true) }
    var aaniValikko by remember(r) { mutableStateOf(false) }
    var nykyinenMs by remember(r) { mutableStateOf(0L) }
    // alpha.3: ohitukset, esikatselukuvat ja vikailmoitus (kuten TV-sovelluksessa).
    var segmentit by remember(r) { mutableStateOf<List<Segmentti>>(emptyList()) }
    var ohitaNyt by remember(r) { mutableStateOf<Segmentti?>(null) }
    val ohitetut = remember(r) { mutableSetOf<Segmentti>() }
    var ilmoitus by remember(r) { mutableStateOf<String?>(null) }
    var esikatselu by remember(r) { mutableStateOf<JSONObject?>(null) }
    var kurkistus by remember(r) { mutableStateOf<Kurkistus?>(null) }
    var vika by remember(r) { mutableStateOf<JSONObject?>(null) }
    var vikaAuki by remember(r) { mutableStateOf(false) }
    var telkkari by remember(r) { mutableStateOf<Long?>(null) }
    // alpha.11 (ydin 1.5): kohtaukset toistettavalle versiolle; tyhjä = ei painiketta.
    var kohtaukset by remember(r) { mutableStateOf<List<Kohtaus>>(emptyList()) }
    var kohtauksetAuto by remember(r) { mutableStateOf(false) }
    var kohtausPaneeli by remember(r) { mutableStateOf(false) }

    LaunchedEffect(r) {
        launch { seuraava = runCatching { api.next(r.id) }.getOrNull() }
        launch { asetukset = api.soitin() }
        launch { segmentit = segmentitJsonista(api.segmentit(r.id)) }
    }
    LaunchedEffect(ilmoitus) {
        if (ilmoitus != null) {
            delay(3_000)
            ilmoitus = null
        }
    }
    LaunchedEffect(r, aani, yritys) {
        virhe = null
        pb = null
        pb = try {
            api.startPlayback(r.id, alkuMs * TICKS_PER_MS, r.teksti, aani, paikallinen.toistoLaatu)
        } catch (e: ApiException) {
            virhe = if (e.code == "engine_unavailable") Teksti.moottoriAlhaalla else Teksti.toistoEiKaynnistynyt(e.status)
            Diagnostiikka.kirjaa("soitin", "toiston aloitus epäonnistui: ${e.status} ${e.code}")
            null
        } catch (e: Exception) {
            virhe = Teksti.yhteysVirhe
            null
        }
    }

    if (vikaAuki) {
        Vikailmoitus(Valinnat.soitin, "soitin", "/mobiili/toisto", r.id, vika, alku = if (pb == null && virhe != null) Valinnat.eiAla else null) { vikaAuki = false }
    }
    val p = pb
    if (p == null) {
        Viesti(
            virhe ?: Teksti.ladataan,
            toiminto = virhe?.let { Teksti.yritaUudelleen to { yritys++ } },
            toinen = virhe?.let { Teksti.takaisin to { nav.takaisin() } },
            kolmas = virhe?.let { Teksti.ilmoitaBugi to { vika = null; vikaAuki = true } },
        )
        return
    }
    LaunchedEffect(p) { esikatselu = api.trickplay(r.id, p.str("mediaSourceId")) }
    LaunchedEffect(p) {
        val k = api.kohtaukset(r.id, p.str("mediaSourceId"))
        kohtauksetAuto = k?.optString("laji") == "automaattinen"
        kohtaukset = k?.let { kohtauksetJsonista(it) }.orEmpty()
    }
    val kohtausKuvat = remember(esikatselu) { esikatselu?.let { KohtausKuvat(api, it) }?.takeIf { it.kaytossa } }

    // alpha.12 (ydin 1.6): tekstityksen ajoitus (Ajoitus.kt). Tekstiraidat = tekstimuotoiset tekstitykset.
    val tekstiRaidat = remember(p) {
        p.optJSONArray("subtitles")?.objects().orEmpty().filter { it.optString("kind") == "text" && it.str("url") != null }
    }
    var tekstiSiirto by remember(p) { mutableStateOf(Tekstisiirto.lue(ctx, r.id)) }
    var ajoitusPaneeli by remember(p) { mutableStateOf(false) }
    // `valittu`: null = ytimen oletusvalinta (toiston alussa), muuten juuri nyt valittu raita (-1 = ei mikään).
    fun kohde(siirto: Int, valittu: Int?): MediaItem {
        val oletusTekstitys: Int? = valittu ?: if (p.has("defaultSubtitleIndex")) p.optInt("defaultSubtitleIndex", -1) else null
        val tekstitykset = tekstiRaidat.map { s ->
            val oletus = if (oletusTekstitys != null) s.optInt("index", -2) == oletusTekstitys else s.optBoolean("isForced") || s.optBoolean("isDefault")
            MediaItem.SubtitleConfiguration.Builder(Uri.parse(Tekstisiirto.osoite(api.url(s.str("url")), siirto)))
                .setMimeType(MimeTypes.TEXT_VTT)
                .setLanguage(s.str("language"))
                .setLabel(s.str("title"))
                .setId("t${s.optInt("index", -1)}")
                .setSelectionFlags(if (oletus) C.SELECTION_FLAG_DEFAULT else 0)
                .build()
        }
        return MediaItem.Builder()
            .setUri(api.url(p.getString("url")))
            .apply { if (p.optString("kind") == "hls") setMimeType(MimeTypes.APPLICATION_M3U8) }
            .setSubtitleConfigurations(tekstitykset)
            .build()
    }
    val player = remember(p) {
        ExoPlayer.Builder(ctx)
            .setMediaSourceFactory(DefaultMediaSourceFactory(OkHttpDataSource.Factory(api.httpPitka)))
            .build()
            .apply {
                setMediaItem(kohde(tekstiSiirto, null), alkuMs)
                playWhenReady = true
                prepare()
            }
    }
    // Ajoituksen muutos: tekstitys ladataan uudelleen samasta kohdasta, kun painallukset ovat loppuneet. Valittu
    // raita säilyy: se merkitään oletukseksi ja käyttäjän aiempi raitavalinta puretaan.
    var ladattuSiirto by remember(p) { mutableStateOf(tekstiSiirto) }
    LaunchedEffect(player, tekstiSiirto) {
        if (tekstiSiirto == ladattuSiirto) return@LaunchedEffect
        delay(700)
        val valittu = Tekstisiirto.valittuRaita(player) ?: -1
        val kohta = player.currentPosition
        val soi = player.playWhenReady
        player.trackSelectionParameters = player.trackSelectionParameters.buildUpon().clearOverridesOfType(C.TRACK_TYPE_TEXT).build()
        player.setMediaItem(kohde(tekstiSiirto, valittu), kohta)
        player.playWhenReady = soi
        player.prepare()
        ladattuSiirto = tekstiSiirto
        Tekstisiirto.tallenna(ctx, r.id, tekstiSiirto)
        Diagnostiikka.kirjaa("soitin", "tekstityksen ajoitus: $tekstiSiirto ms (raita $valittu)")
    }

    fun raportoi(sc: CoroutineScope, tapahtuma: String) {
        val ticks = player.currentPosition * TICKS_PER_MS
        val paused = !player.isPlaying
        sc.launch(NonCancellable) { api.report(tapahtuma, r.id, p, ticks, paused) }
    }

    DisposableEffect(player) {
        val kuuntelija = object : Player.Listener {
            override fun onPlaybackStateChanged(state: Int) {
                PipTila.sallittu = state == Player.STATE_READY || state == Player.STATE_BUFFERING
                if (state == Player.STATE_ENDED) {
                    raportoi(scope, "stop")
                    if (seuraava != null) loppu = true else nav.takaisin()
                }
            }

            override fun onPlayerError(error: PlaybackException) {
                Diagnostiikka.kirjaa("soitin", "virhe ${error.errorCodeName}: ${error.message.orEmpty()}")
                virhe = Teksti.toistoKeskeytyi
                pb = null
            }
        }
        player.addListener(kuuntelija)
        raportoi(scope, "start")
        onDispose {
            PipTila.sallittu = false
            player.removeListener(kuuntelija)
            if (player.playbackState != Player.STATE_ENDED) raportoi(CoroutineScope(Dispatchers.IO), "stop")
            player.release()
        }
    }

    // Taustalle (ei kuva kuvassa): tauko ja katselukohta talteen.
    val elinkaari = LocalLifecycleOwner.current.lifecycle
    DisposableEffect(player, elinkaari) {
        val o = LifecycleEventObserver { _, e ->
            if (e == Lifecycle.Event.ON_STOP && !PipTila.pipissa) {
                player.pause()
                raportoi(scope, "progress")
            }
        }
        elinkaari.addObserver(o)
        onDispose { elinkaari.removeObserver(o) }
    }
    LaunchedEffect(player) {
        while (true) {
            delay(10_000)
            nykyinenMs = player.currentPosition
            if (elinkaari.currentState.isAtLeast(Lifecycle.State.STARTED) && player.isPlaying) raportoi(scope, "progress")
        }
    }

    val aaniRaidat = remember(p) { p.optJSONArray("audioTracks")?.objects().orEmpty() }
    val valittuAani: Int? = remember(p) { if (p.isNull("defaultAudioIndex")) null else p.optInt("defaultAudioIndex") }

    OhitusSeuranta(player, segmentit, asetukset, ohjaimet, ohitetut, { ohitaNyt = it }, { ilmoitus = it })

    Box(Modifier.fillMaxSize().background(Color.Black)) {
        SoitinNakyma(player, asetukset, onKurkistus = { kurkistus = it }) { ohjaimet = it }
        if (ohjaimet && !PipTila.pipissa) {
            IconButton(onClick = { nav.takaisin() }, modifier = Modifier.align(Alignment.TopStart).padding(8.dp).background(Color(0x66000000), RoundedCornerShape(24.dp))) {
                Icon(Icons.Default.ArrowBack, Teksti.takaisin, tint = Color.White)
            }
            Row(Modifier.align(Alignment.TopEnd).padding(8.dp), horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                // alpha.11: kohtaukset (tiedoston luvut tai viiden minuutin välein).
                if (kohtaukset.isNotEmpty()) {
                    IconButton(onClick = { kohtausPaneeli = true }, modifier = Modifier.background(Color(0x66000000), RoundedCornerShape(24.dp))) {
                        Icon(KohtausKuvake, Teksti.kohtaukset, tint = Color.White)
                    }
                }
                // alpha.12: tekstityksen ajoitus, kun tekstimuotoisia tekstityksiä on.
                if (tekstiRaidat.isNotEmpty()) {
                    IconButton(onClick = { ajoitusPaneeli = !ajoitusPaneeli }, modifier = Modifier.background(Color(0x66000000), RoundedCornerShape(24.dp))) {
                        Icon(AjoitusKuvake, Teksti.ajoitus, tint = Color.White)
                    }
                }
                // alpha.4: Toista telkkarissa nykyisestä kohdasta; puhelin pysähtyy, kun televisio aloittaa.
                IconButton(onClick = { telkkari = player.currentPosition * TICKS_PER_MS }, modifier = Modifier.background(Color(0x66000000), RoundedCornerShape(24.dp))) {
                    Icon(TelkkariKuvake, Teksti.toistaTelkkarissa, tint = Color.White)
                }
                // alpha.3: ötökkä = Ilmoita bugi (soittimen tilannekuva painallushetkeltä, ennen taukoa).
                IconButton(onClick = {
                    vika = soittimenTila(player, p)
                    player.pause()
                    vikaAuki = true
                }, modifier = Modifier.background(Color(0x66000000), RoundedCornerShape(24.dp))) {
                    Icon(Icons.Default.Build, Teksti.ilmoitaBugi, tint = Color.White)
                }
            if (aaniRaidat.size > 1) {
                Box {
                    OutlinedButton(onClick = { aaniValikko = true }, colors = androidx.compose.material3.ButtonDefaults.outlinedButtonColors(containerColor = Color(0x66000000), contentColor = Color.White)) { Text(Teksti.aani) }
                    DropdownMenu(expanded = aaniValikko, onDismissRequest = { aaniValikko = false }) {
                        aaniRaidat.forEach { a ->
                            val idx = a.optInt("index", -1)
                            DropdownMenuItem(
                                text = { Text((if (idx == valittuAani) "✓ " else "") + (a.str("title") ?: a.str("language") ?: Teksti.raita(idx))) },
                                onClick = {
                                    aaniValikko = false
                                    alkuMs = player.currentPosition
                                    aani = idx
                                },
                            )
                        }
                    }
                }
            }
            }
        }
        val tp = esikatselu
        val k = kurkistus
        if (tp != null && k != null && !PipTila.pipissa) Esikatselukuva(tp, k)
        ohitaNyt?.takeIf { !loppu && !PipTila.pipissa }?.let { s ->
            OhitaPainike(s) {
                ohitetut += s
                ohitaNyt = null
                player.seekTo((s.loppu * 1000).toLong())
                Diagnostiikka.kirjaa("soitin", "${s.laji} ohitettu painikkeella")
            }
        }
        ilmoitus?.takeIf { !PipTila.pipissa }?.let { SoitinIlmoitus(it) }
        if (kohtausPaneeli && kohtaukset.isNotEmpty() && !PipTila.pipissa) {
            KohtausPaneeli(
                kohtaukset = kohtaukset,
                automaattinen = kohtauksetAuto,
                nyt = player.currentPosition / 1000.0,
                kuvat = kohtausKuvat,
                onValitse = { alku ->
                    kohtausPaneeli = false
                    player.seekTo((alku * 1000).toLong())
                    player.play()
                    Diagnostiikka.kirjaa("soitin", "kohtaus valittu: ${alku.toInt()} s")
                },
                onSulje = { kohtausPaneeli = false },
            )
        }
        if (ajoitusPaneeli && !PipTila.pipissa) {
            AjoitusPaneeli(
                siirto = tekstiSiirto,
                onMuuta = { tekstiSiirto = (tekstiSiirto + it).coerceIn(-Tekstisiirto.RAJA_MS, Tekstisiirto.RAJA_MS) },
                onNollaa = { tekstiSiirto = 0 },
                onSulje = { ajoitusPaneeli = false },
            )
        }
        telkkari?.let { kohta ->
            TelkkariDialogi(r.id, kohta, aani = aani, onAlkoi = {
                player.pause()
                raportoi(scope, "progress")
            }, onSulje = { telkkari = null })
        }
        if (loppu) {
            seuraava?.let { s ->
                SeuraavaKortti(s, onToista = { nav.korvaa(Ruutu.Toisto(s.getString("id"), 0)) }, onSulje = { nav.takaisin() })
            }
        }
    }
}

@Composable
private fun SeuraavaKortti(s: JSONObject, onToista: () -> Unit, onSulje: () -> Unit) {
    var sekunnit by remember { mutableStateOf(10) }
    LaunchedEffect(Unit) {
        while (sekunnit > 0) {
            delay(1000)
            sekunnit--
        }
        onToista()
    }
    Box(Modifier.fillMaxSize().background(Color(0xCC000000)), contentAlignment = Alignment.Center) {
        Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(12.dp), modifier = Modifier.padding(24.dp)) {
            Text(Teksti.seuraavaksi, color = Vari.kuura)
            Text(s.otsikko(), style = MaterialTheme.typography.titleLarge, color = Vari.lumi)
            Text(Teksti.alkaa(sekunnit), color = Vari.kuura)
            Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                Button(onClick = onToista) { Text(Teksti.toistaNyt) }
                OutlinedButton(onClick = onSulje) { Text(Teksti.sulje) }
            }
        }
    }
}

/** Ladattu kohde: kaikki luetaan laitteelta, ei verkkoyhteyttä. Katselukohta tallentuu laitteelle. */
@Composable
private fun OfflineToisto(r: Ruutu.Toisto) {
    val ctx = LocalContext.current
    val nav = LocalNav.current
    val offline = ctx.app.offline
    val kohde = remember(r) { offline.kohteet.value.firstOrNull { it.id == r.id } }
    val mi = remember(r) { kohde?.let { offline.mediaItem(it) } }
    var ohjaimet by remember(r) { mutableStateOf(true) }
    var virhe by remember(r) { mutableStateOf<String?>(null) }
    if (kohde == null || mi == null) {
        Viesti(Teksti.latausEiLoytynyt, toiminto = Teksti.takaisin to { nav.takaisin() })
        return
    }
    val player = remember(r) {
        ExoPlayer.Builder(ctx).setMediaSourceFactory(offline.lahdeTehdas()).build().apply {
            // Jatketaan siitä, mihin laitteella jäätiin; muuten Jatka katselua -kohdasta.
            val alku = if (kohde.kohtaTicks > 0) kohde.kohtaTicks else r.alku
            setMediaItem(mi, alku / TICKS_PER_MS)
            playWhenReady = true
            prepare()
        }
    }
    DisposableEffect(player) {
        val kuuntelija = object : Player.Listener {
            override fun onPlaybackStateChanged(state: Int) {
                PipTila.sallittu = state == Player.STATE_READY || state == Player.STATE_BUFFERING
                if (state == Player.STATE_ENDED) {
                    offline.tallennaKohta(r.id, 0)
                    nav.takaisin()
                }
            }

            override fun onPlayerError(error: PlaybackException) {
                virhe = Teksti.ladattuEiToistu
            }
        }
        player.addListener(kuuntelija)
        onDispose {
            PipTila.sallittu = false
            if (player.playbackState != Player.STATE_ENDED) offline.tallennaKohta(r.id, player.currentPosition * TICKS_PER_MS)
            player.removeListener(kuuntelija)
            player.release()
        }
    }
    val elinkaari = LocalLifecycleOwner.current.lifecycle
    DisposableEffect(player, elinkaari) {
        val o = LifecycleEventObserver { _, e ->
            if (e == Lifecycle.Event.ON_STOP && !PipTila.pipissa) {
                player.pause()
                offline.tallennaKohta(r.id, player.currentPosition * TICKS_PER_MS)
            }
        }
        elinkaari.addObserver(o)
        onDispose { elinkaari.removeObserver(o) }
    }
    LaunchedEffect(player) {
        while (true) {
            delay(10_000)
            if (player.isPlaying) offline.tallennaKohta(r.id, player.currentPosition * TICKS_PER_MS)
        }
    }
    Box(Modifier.fillMaxSize().background(Color.Black)) {
        SoitinNakyma(player, null) { ohjaimet = it }
        if (ohjaimet && !PipTila.pipissa) {
            IconButton(onClick = { nav.takaisin() }, modifier = Modifier.align(Alignment.TopStart).padding(8.dp).background(Color(0x66000000), RoundedCornerShape(24.dp))) {
                Icon(Icons.Default.ArrowBack, Teksti.takaisin, tint = Color.White)
            }
        }
        virhe?.let { Text(it, color = Vari.puolukka, modifier = Modifier.align(Alignment.Center).padding(24.dp)) }
    }
}

/** alpha.3: soittimen tilannekuva vikailmoitukseen (kuten TV:n Toistomittari, suppeampi). */
private fun soittimenTila(player: ExoPlayer, pb: JSONObject): JSONObject {
    val v = player.videoFormat
    return JSONObject()
        .put("kohta_s", player.currentPosition / 1000)
        .put("kesto_s", (player.duration.takeIf { it > 0 } ?: 0L) / 1000)
        .put("puskuri_s", (player.bufferedPosition - player.currentPosition).coerceAtLeast(0) / 1000)
        .put("tila", player.playbackState)
        .put("toistossa", player.isPlaying)
        .put("tapa", pb.optString("playMethod"))
        .put("muoto", pb.optString("kind"))
        .put("kuva", v?.let { "${it.width}×${it.height} ${it.sampleMimeType.orEmpty()}" })
        .put("aani", player.audioFormat?.sampleMimeType)
}
