package io.github.nrahkko.deplex.tv.ui

import android.content.Context
import android.graphics.BitmapFactory
import android.graphics.BitmapRegionDecoder
import android.graphics.Rect
import android.net.Uri
import android.util.LruCache
import android.view.KeyEvent
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.ui.graphics.Brush
import androidx.tv.material3.Card
import androidx.tv.material3.CardDefaults
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import androidx.compose.foundation.border
import androidx.compose.runtime.produceState
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.unit.IntSize
import androidx.core.graphics.drawable.toBitmap
import androidx.media3.ui.TimeBar
import coil.request.ImageRequest
import io.github.nrahkko.deplex.tv.Nappaimet
import android.view.View
import android.view.ViewGroup
import android.widget.ImageButton
import androidx.annotation.OptIn
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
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
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.MimeTypes
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.common.TrackSelectionOverride
import androidx.media3.common.Tracks
import androidx.media3.common.util.UnstableApi
import androidx.media3.common.util.Util
import androidx.media3.datasource.HttpDataSource
import androidx.media3.datasource.okhttp.OkHttpDataSource
import androidx.media3.exoplayer.DefaultLoadControl
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory
import androidx.media3.exoplayer.upstream.DefaultLoadErrorHandlingPolicy
import androidx.media3.exoplayer.upstream.LoadErrorHandlingPolicy
import androidx.media3.ui.CaptionStyleCompat
import androidx.media3.ui.PlayerView
import androidx.media3.ui.SubtitleView
import androidx.tv.material3.Button
import androidx.tv.material3.MaterialTheme
import androidx.tv.material3.OutlinedButton
import androidx.tv.material3.Text
import coil.compose.AsyncImage
import io.github.nrahkko.deplex.tv.R
import io.github.nrahkko.deplex.tv.data.Api
import io.github.nrahkko.deplex.tv.data.ApiException
import io.github.nrahkko.deplex.tv.data.Diagnostiikka
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONObject

private const val TICKS_PER_MS = 10_000L
private const val SIVU = "/tv-sovellus/toisto"

/** beta.17: jakson lopussa laskuri seuraavaan jaksoon (päätös 29.10.2026, vikailmoitus 209e8bff). */
private const val LASKURI_S = 15
/** Kolmen itsestään alkaneen jakson jälkeen kysytään "Katsotko vielä?" (päätös 31.10.2026). */
private const val KYSY_JALKEEN = 3

/** Avoin vikailmoitus: soittimen tilannekuva painallushetkeltä ja mahdollinen esivalinta. */
private data class Avoin(val soitin: JSONObject?, val alku: Valinta?)

/** TV beta.44: ohitettava jakso (ydin beta.46): mainos, alkutunnus, lopputekstit tai kertaus; sekunteina. */
private data class Segmentti(val laji: String, val alku: Double, val loppu: Double)

/** TV beta.44: esikatselukuvan kohta: aika ja aikajanan kohta ikkunassa (kuvan alareunan keskikohta). */
private data class Kurkistus(val ms: Long, val kohta: IntOffset)

/** Alkutunnuksen Ohita-painike näkyy 8 ensimmäistä sekuntia (kuten verkossa); mainoksen koko katkon ajan. */
private const val OHITUS_NAKYY_S = 8.0

/**
 * Toisto: ydin päättää suoran toiston tai muunnoksen laitteen kykyjen mukaan ja antaa
 * allekirjoitetun osoitteen. Katselukohta raportoidaan 10 s välein ja lopetettaessa
 * (sama kuin verkkosivulla), joten "Jatka katselua" toimii laitteiden välillä.
 *
 * beta.13: ötökkäpainike ("Ilmoita bugi") ohjainrivillä tekstitysvalinnan vasemmalla puolella
 * ja virhenäkymässä. Toistomittari kuuntelee ExoPlayeria koko toiston ajan.
 */
@OptIn(UnstableApi::class)
@Composable
fun ToistoRuutu(r: Ruutu.Toisto) {
    val api = LocalApi.current
    val nav = LocalNav.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var pb by remember(r) { mutableStateOf<JSONObject?>(null) }
    var virhe by remember(r) { mutableStateOf<String?>(null) }
    var virheKoodi by remember(r) { mutableStateOf<String?>(null) }
    var avoin by remember(r) { mutableStateOf<Avoin?>(null) }
    /** Seuraava jakso (vain jaksoille) ja jakson loppu (Seuraavaksi-ruutu näkyvissä). */
    var seuraava by remember(r) { mutableStateOf<JSONObject?>(null) }
    var loppu by remember(r) { mutableStateOf(false) }
    /** beta.33: profiilin soitinasetukset (null = oletukset). */
    var asetukset by remember(r) { mutableStateOf<JSONObject?>(null) }

    @Composable
    fun IlmoitusIkkuna(jalkeen: () -> Unit = {}) {
        avoin?.let { a ->
            Vikailmoitus(
                valinnat = Valinnat.soitin,
                lahde = "soitin",
                sivu = SIVU,
                kohdeId = r.id,
                soitin = a.soitin,
                alku = a.alku,
                onSulje = {
                    avoin = null
                    jalkeen()
                },
            )
        }
    }

    /** TV beta.44: ohitettavat jaksot (tyhjä = ei ohituksia). */
    var segmentit by remember(r) { mutableStateOf<List<Segmentti>>(emptyList()) }
    /** TV beta.45: alkuteema (null = ei) ja onko se ohi; pääkohteen toisto alkaa vasta sen jälkeen. */
    var alku by remember(r) { mutableStateOf<JSONObject?>(null) }
    var alkuValmis by remember(r) { mutableStateOf(false) }

    LaunchedEffect(r) {
        // TV beta.45 (P-TOISTO A, kuten selaimessa): alkuteema vain alusta alkavalle elokuvalle tai jaksolle, ei
        // jatkettaessa, ei itsestään alkaneen seuraavan jakson, ääniraidan vaihdon eikä etätoiston eteen.
        launch {
            if (r.alkuTicks == 0L && r.jatko == 0 && r.eta == null && r.kerta == 0) {
                val kohde = runCatching { api.item(r.id) }.getOrNull()
                val laji = kohde?.optString("type")
                if (laji == "movie" || laji == "episode") alku = api.alkuteema(r.id, laji, kohde.str("seriesId"))
            }
            if (alku == null) alkuValmis = true
        }
        // TV beta.46: kioskin etätoistossa vain toisto ja raportit (ydin sallii kioskille vain ne).
        // TV beta.47: sama, kun etätoisto alkaa profiilivalinnasta (televisiolla ei omaa profiilia): ydin
        // vastaisi omalla istunnolla 409 profile_required, ja sovellus palaisi profiilivalintaan kesken toiston.
        // TV beta.48 (ydin beta.58): etätoistossa soitinasetukset ja ohitukset haetaan aina lähettäjän tunnisteella
        // (lähettäjän tekstitystyyli ja ohitusvalinnat), myös kioskissa ja profiilivalinnasta. Muuten omalla istunnolla.
        val eta = r.eta?.tunniste
        val kioskissa = eta == null && !omatHaut(api, r)
        if (!kioskissa) launch {
            segmentit = api.segmentit(r.id, eta).mapNotNull { j ->
                val a = j.optDouble("start", Double.NaN)
                val l = j.optDouble("end", Double.NaN)
                if (a.isNaN() || l.isNaN() || l - a < 2.0) null else Segmentti(j.optString("kind"), a, l)
            }
        }
        // Seuraava jakso haetaan heti, jotta loppuruutu on valmis (ydin palauttaa null elokuville).
        // Etätoistossa (beta.21) ei seuraavaa jaksoa: puhelin päättää, mitä toistetaan (vaihe 2).
        if (r.eta == null) launch { seuraava = runCatching { api.next(r.id) }.getOrNull() }
        if (!kioskissa) launch { asetukset = api.soitin(eta) }
        // Laadun laskussa uusi toisto on jo pyydetty, ennen kuin vanha lopetettiin.
        r.valmis?.let {
            pb = it
            return@LaunchedEffect
        }
        // 0.44.0: sarjan tai kauden kieli → tämän jakson raita (jakson tiedot haetaan vain, kun kieli on valittu).
        val kieliTiedot = if ((r.aani == null && r.aaniKieli != null) || (r.teksti == null && r.tekstiKieli != null)) {
            runCatching { api.item(r.id).optJSONObject("media") }.getOrNull()
        } else null
        val alkuAani = r.aani ?: ratkaiseAani(kieliTiedot, r.aaniKieli)
        val alkuTeksti = r.teksti ?: ratkaiseTeksti(kieliTiedot, r.tekstiKieli)
        // 0.44.0: tässä toistossa jo laskettu laatu, tai kodin ulkopuolella äskettäin laskettu.
        val laatu = r.laatu ?: Laatu.aloitus(context)
        if (laatu != null) Diagnostiikka.kirjaa("soitin", "laatu $laatu (aloitus)")
        pb = try {
            api.startPlayback(
                r.id, r.alkuTicks, r.eta?.subtitleIndex ?: alkuTeksti, alkuAani ?: r.eta?.audioIndex, r.eta?.tunniste, laatu,
                raidatPalvelimella = r.raidatPalvelimella, muunna = r.muunna, aaniValittu = r.aani != null && r.eta == null,
            )
        } catch (e: ApiException) {
            virheKoodi = "${e.status} ${e.code}"
            Diagnostiikka.kirjaa("soitin", "toiston aloitus epäonnistui: ${e.status} ${e.code}")
            virhe = if (e.code == "engine_unavailable") Teksti.moottoriAlhaalla else Teksti.virhe
            null
        } catch (e: Exception) {
            virheKoodi = e.javaClass.simpleName
            Diagnostiikka.kirjaa("soitin", "toiston aloitus epäonnistui: ${e.javaClass.simpleName}")
            virhe = Teksti.pariVirhe
            null
        }
    }

    if (!alkuValmis) {
        val a = alku
        if (a != null) AlkuteemaRuutu(a) { alkuValmis = true } else Viesti(Teksti.ladataan)
        return
    }

    val p = pb
    if (p == null) {
        Viesti(
            virhe ?: Teksti.ladataan,
            toiminto = virhe?.let { Teksti.yrita to { nav.korvaa(r.copy(kerta = r.kerta + 1)) } },
            toinen = virhe?.let {
                Teksti.ilmoitaBugi to {
                    avoin = Avoin(JSONObject().put("vaihe", "aloitus").put("virhe", virheKoodi ?: JSONObject.NULL), Valinnat.eiAla)
                }
            },
        )
        IlmoitusIkkuna()
        return
    }

    val mittari = remember(p) { Toistomittari() }
    val elinkaari = LocalLifecycleOwner.current.lifecycle
    // TV beta.51 (ydin 1.6): tekstityksen ajoitus. Ydin siirtää WebVTT:n ajat (`siirto=<ms>`, + = myöhemmin);
    // valinta tallentuu tälle televisiolle kohdekohtaisesti. Tekstitysraidat = tekstimuotoiset (kuvaan poltettua ei voi siirtää).
    val tekstiRaidat = remember(p) {
        p.optJSONArray("subtitles")?.objects().orEmpty().filter { it.optString("kind") == "text" && it.str("url") != null }
    }
    var tekstiSiirto by remember(p) { mutableStateOf(Tekstisiirto.lue(context, r.id)) }
    var ajoitusValikko by remember(p) { mutableStateOf(false) }
    var ajoitusNappi by remember(p) { mutableStateOf<View?>(null) }
    // 0.44.0: valittu tekstitys palvelimen raitanumerona, -1 = ei tekstitystä. Alussa palvelimen valinta profiilin
    // kieliasetuksista (`defaultSubtitleIndex`, kuten verkossa) tai ennen toistoa valittu; soittimen omaa valintaa
    // (tiedoston oletusmerkinnät) ei käytetä.
    val tekstitykset = remember(p) { p.optJSONArray("subtitles")?.objects().orEmpty() }
    var tekstiNyt by remember(p) { mutableStateOf(if (p.isNull("defaultSubtitleIndex")) -1 else p.optInt("defaultSubtitleIndex", -1)) }
    /** Katsojan oma valinta (ennen toistoa tai sen aikana); null = palvelimen valinta. */
    var tekstiOma by remember(p) { mutableStateOf(r.eta?.subtitleIndex ?: r.teksti) }
    fun kohde(siirto: Int): MediaItem = MediaItem.Builder()
        .setUri(api.url(p.getString("url")))
        .apply { if (p.optString("kind") == "hls") setMimeType(MimeTypes.APPLICATION_M3U8) }
        .setSubtitleConfigurations(
            tekstiRaidat.map { s ->
                MediaItem.SubtitleConfiguration.Builder(Uri.parse(Tekstisiirto.osoite(api.url(s.str("url")), siirto)))
                    .setMimeType(MimeTypes.TEXT_VTT)
                    .setLanguage(s.str("language"))
                    .setLabel(s.str("title"))
                    .setId("t${s.optInt("index", -1)}")
                    .build()
            },
        )
        .build()
    val player = remember(p) {
        // 0.44.0 (päätös 25.12.2026, A): isompi välimuisti hitaan yhteyden varalle: eteen enintään 180 s, aloitus 2,5 s
        // (ennallaan), pysähdyksen jälkeen 8 s. Koko ja katsotun osan säilytys lasketaan laitteen muistista ja
        // tiedoston bittinopeudesta (Laatu.puskuri).
        val puskuri = Laatu.puskuri(context, p)
        Diagnostiikka.kirjaa(
            "soitin",
            "avataan ${p.optString("playMethod")}, ääni ${p.opt("defaultAudioIndex")}, tekstitys ${p.opt("defaultSubtitleIndex")}, " +
                "${Laatu.bittinopeus(p) / 1_000_000} Mbit/s, puskuri ${puskuri.tavua shr 20} Mt, taakse ${puskuri.taakseMs / 1000} s",
        )
        ExoPlayer.Builder(context)
            .setMediaSourceFactory(
                DefaultMediaSourceFactory(OkHttpDataSource.Factory(api.http)).setLoadErrorHandlingPolicy(SitkeaLataus()),
            )
            .setLoadControl(
                DefaultLoadControl.Builder()
                    .setBufferDurationsMs(60_000, 180_000, 2_500, 8_000)
                    .setBackBuffer(puskuri.taakseMs, true)
                    .setTargetBufferBytes(puskuri.tavua)
                    .setPrioritizeTimeOverSizeThresholds(false)
                    .build(),
            )
            .build()
            .apply {
                addAnalyticsListener(mittari)
                // Tekstitys pois, kunnes raidat ovat selvillä (onTracksChanged): muuten soitin näyttäisi hetken raitaa,
                // jonka tiedosto merkitsee oletukseksi.
                trackSelectionParameters = trackSelectionParameters.buildUpon().setTrackTypeDisabled(C.TRACK_TYPE_TEXT, true).build()
                setMediaItem(kohde(tekstiSiirto), r.alkuTicks / TICKS_PER_MS)
                playWhenReady = true
                prepare()
            }
    }
    // Ajoituksen muutos: tekstitys ladataan uudelleen samasta kohdasta (lyhyt puskurointi), kun painallukset
    // ovat loppuneet. Valittu raita säilyy (onTracksChanged valitsee sen uudelleen).
    var ladattuSiirto by remember(p) { mutableStateOf(tekstiSiirto) }
    LaunchedEffect(player, tekstiSiirto) {
        if (tekstiSiirto == ladattuSiirto) return@LaunchedEffect
        delay(700)
        val kohta = player.currentPosition
        val soi = player.playWhenReady
        player.setMediaItem(kohde(tekstiSiirto), kohta)
        player.playWhenReady = soi
        player.prepare()
        ladattuSiirto = tekstiSiirto
        Tekstisiirto.tallenna(context, r.id, tekstiSiirto)
        Diagnostiikka.kirjaa("soitin", "tekstityksen ajoitus: $tekstiSiirto ms (raita $tekstiNyt)")
    }

    var nakyma by remember(p) { mutableStateOf<PlayerView?>(null) }
    var vikaNappi by remember(p) { mutableStateOf<View?>(null) }
    // TV beta.43 (päätös 7.11.2026): ääniraidat kuten verkossa. Ydin valitsee raidan profiilin kielijärjestyksellä
    // (suomi → englanti) ja ohittaa kuvailutulkkauksen; vaihto aloittaa toiston uudelleen valitulla raidalla.
    val aaniRaidat = remember(p) { p.optJSONArray("audioTracks")?.objects().orEmpty() }
    val valittuAani: Int? = remember(p) { if (p.isNull("defaultAudioIndex")) null else p.optInt("defaultAudioIndex") }
    var aaniValikko by remember(p) { mutableStateOf(false) }
    var aaniNappi by remember(p) { mutableStateOf<View?>(null) }
    // 0.44.0: oma tekstitysvalikko Media3:n valikon tilalla: samat raidat ja nimet kuin selaimessa, myös kuvatekstitykset.
    var tekstiValikko by remember(p) { mutableStateOf(false) }
    var tekstiNappi by remember(p) { mutableStateOf<View?>(null) }
    var vihje by remember(p) { mutableStateOf<IntOffset?>(null) }
    var vihjeTeksti by remember(p) { mutableStateOf("") }
    /** Kohdistetun painikkeen nimi sen yläpuolelle. */
    fun vihjeeksi(nimi: String): (Boolean, IntOffset) -> Unit = { paalla, kohta ->
        vihjeTeksti = nimi
        vihje = if (paalla) kohta else null
    }
    // TV beta.44: ohjainten näkyvyys (Ohita-painike vain ohjainten ollessa piilossa: OK ohittaa), nykyinen
    // ohitettava jakso, itsestään ohitetut ja ilmoitus ohituksesta.
    var ohjaimet by remember(p) { mutableStateOf(false) }
    var ohitaNyt by remember(p) { mutableStateOf<Segmentti?>(null) }
    val ohitetut = remember(p) { mutableSetOf<Segmentti>() }
    var ohitusIlmoitus by remember(p) { mutableStateOf<Pair<Int, String>?>(null) }
    // TV beta.44: esikatselukuvat (ydin beta.49) toistettavalle versiolle; null = pelkkä aika.
    var esikatselu by remember(p) { mutableStateOf<JSONObject?>(null) }
    var kurkistus by remember(p) { mutableStateOf<Kurkistus?>(null) }
    LaunchedEffect(p) { if (omatHaut(api, r)) esikatselu = api.trickplay(r.id, p.str("mediaSourceId")) }
    // TV beta.50 (ydin 1.5): kohtaukset toistettavalle versiolle (tiedoston luvut tai viiden minuutin välein). Ei
    // kohtauksia tai vanha ydin = ei painiketta. Kuvat esikatselukuvien arkeista, kun niitä on.
    var kohtaukset by remember(p) { mutableStateOf<List<Kohtaus>>(emptyList()) }
    var kohtauksetAuto by remember(p) { mutableStateOf(false) }
    var kohtausValikko by remember(p) { mutableStateOf(false) }
    var kohtausNappi by remember(p) { mutableStateOf<View?>(null) }
    val kohtausKuvat = remember(esikatselu) { esikatselu?.let { KohtausKuvat(api, it) }?.takeIf { it.kaytossa } }
    LaunchedEffect(p) {
        if (!omatHaut(api, r)) return@LaunchedEffect
        val k = api.kohtaukset(r.id, p.str("mediaSourceId")) ?: return@LaunchedEffect
        kohtauksetAuto = k.optString("laji") == "automaattinen"
        kohtaukset = kohtauksetJsonista(k)
    }

    /** Painallus: tilannekuva ennen taukoa, sitten tauko ja ilmoitusikkuna. */
    fun avaaIlmoitus(alku: Valinta? = null) {
        val snap = mittari.json(player, p)
        valittuAani?.let { i -> snap.put("aaniraita", i).put("aaniraitaLaji", aaniRaidat.find { it.optInt("index", -1) == i }?.str("kind") ?: JSONObject.NULL) }
        player.pause()
        vihje = null
        avoin = Avoin(snap, alku)
    }

    // TV beta.52: etätoiston raidan vaihto aloittaa toiston uudelleen; purkamisen `stop` ei saa päättää etätoistoa.
    val jatkuu = remember(p) { java.util.concurrent.atomic.AtomicBoolean(false) }
    fun raportoi(scope: CoroutineScope, tapahtuma: String) {
        val ticks = player.currentPosition * TICKS_PER_MS
        val paused = !player.isPlaying
        val j = tapahtuma == "stop" && r.eta != null && jatkuu.get()
        val lasku = if (tapahtuma == "start") r.laatuLaski?.let { JSONObject().put("mista", it.mista).put("mihin", it.mihin).put("syy", it.syy) } else null
        scope.launch(NonCancellable) { api.report(tapahtuma, r.id, p, ticks, paused, r.eta?.tunniste, j, lasku) }
    }

    /**
     * 0.44.0: sama toisto uudelleen samasta kohdasta (ääniraidan vaihto, kuvaan piirrettävä tekstitys, laadun lasku,
     * uusi yritys virheen jälkeen). Katsojan omat valinnat ja jo laskettu laatu säilyvät; muut raidat valitsee palvelin
     * kuten ensimmäisellä kerralla.
     */
    fun samaToisto(aani: Int? = r.aani, teksti: Int? = tekstiOma, laatu: String? = r.laatu, lasku: Laatu.Lasku? = null) =
        r.copy(
            alkuTicks = player.currentPosition.coerceAtLeast(0) * TICKS_PER_MS,
            aani = aani,
            teksti = teksti,
            eta = r.eta?.copy(subtitleIndex = teksti),
            laatu = laatu,
            laatuLaski = lasku,
            kerta = r.kerta + 1,
            valmis = null,
        )
    fun avaaUudelleen(uusi: Ruutu.Toisto) {
        jatkuu.set(true)
        nav.korvaa(uusi)
    }

    /** Suora toisto ei onnistunut: palvelin muuntaa tiedoston, kuten selaimessa. `false`, jos se on jo kokeiltu. */
    fun muunnettuna(syy: String): Boolean {
        if (r.muunna || p.optString("playMethod") == "Transcode") return false
        Diagnostiikka.kirjaa("soitin", "ei toistu sellaisenaan ($syy): pyydetään muunnos")
        avaaUudelleen(samaToisto().copy(muunna = true))
        return true
    }

    /** Tekstitys valikosta: soittimen oma raita vaihtuu heti, kuvaan piirrettävä (tai sen poisto) avaa toiston uudelleen. */
    fun valitseTeksti(i: Int) {
        if (i == tekstiNyt) return
        fun laji(n: Int) = tekstitykset.firstOrNull { it.optInt("index", -9) == n }?.optString("kind")
        Diagnostiikka.kirjaa("soitin", "tekstitys: $tekstiNyt → $i (${laji(i) ?: "ei"})")
        if (laji(i) == "burn" || laji(tekstiNyt) == "burn") {
            avaaUudelleen(samaToisto(teksti = i))
            return
        }
        tekstiNyt = i
        tekstiOma = i
        asetaTeksti(player, tekstitykset, i)
    }

    // TV beta.52 (ydin 1.7): kaukosäädin puhelimesta. Vain tämän etätoiston komennot; tauon, jatkon ja kelauksen
    // jälkeen raportti heti, jotta puhelin näkee tilan. Tekstityksen ja ääniraidan vaihto aloittaa toiston
    // uudelleen samasta kohdasta valitulla raidalla (sama polku kuin television omassa ääniraitavalikossa).
    LaunchedEffect(player, r) {
        val eta = r.eta ?: return@LaunchedEffect
        Kaukosaadin.komennot.collect { k ->
            if (k.id != eta.id) return@collect
            Diagnostiikka.kirjaa("etätoisto", "kaukosäädin: ${k.toiminto}")
            when (k.toiminto) {
                "tauko" -> player.pause()
                "jatka" -> player.play()
                "siirry" -> k.kohta?.let { player.seekTo((it * 1000).toLong().coerceAtLeast(0)) }
                "tekstitys" -> k.indeksi?.let { i -> avaaUudelleen(samaToisto(teksti = i)) }
                "aani" -> k.indeksi?.let { i -> avaaUudelleen(samaToisto(aani = i)) }
            }
            if (k.toiminto == "tauko" || k.toiminto == "jatka" || k.toiminto == "siirry") {
                delay(400)
                raportoi(scope, "progress")
            }
        }
    }

    // 0.44.0: laadun lasku kesken toiston (Laatu.kt): uusi toisto pienemmällä tasolla samasta kohdasta, samat ääni- ja
    // tekstitysraidat. Uusi toisto pyydetään ennen kuin vanha lopetetaan: jos palvelimeen ei saada yhteyttä (verkko
    // poikki), vanha jatkaa lataamista eikä katselu katkea virheeseen. Etätoisto jatkuu.
    val pysahdykset = remember(p) { Pysahdykset() }
    val laskettu = remember(p) { java.util.concurrent.atomic.AtomicBoolean(false) }
    fun laskeLaatua(syy: String) {
        if (loppu || !laskettu.compareAndSet(false, true)) return
        val laatuNyt = p.optJSONObject("quality")?.str("applied")
        val uusi = Laatu.alempi(p.optJSONObject("quality"))
        Diagnostiikka.kirjaa("soitin", "hidas yhteys ($syy): laatu $laatuNyt → ${uusi ?: "ei pienempää"}")
        if (uusi == null || laatuNyt == null) return
        scope.launch {
            val sama = samaToisto(aani = valittuAani ?: r.aani, teksti = tekstiNyt, laatu = uusi, lasku = Laatu.Lasku(laatuNyt, uusi, syy))
            val pyydetty = runCatching {
                api.startPlayback(r.id, sama.alkuTicks, tekstiNyt, sama.aani ?: r.eta?.audioIndex, r.eta?.tunniste, uusi, raidatPalvelimella = r.raidatPalvelimella, muunna = r.muunna)
            }.getOrElse {
                Diagnostiikka.kirjaa("soitin", "laatua ei voitu laskea: ${it.javaClass.simpleName}")
                laskettu.set(false)
                return@launch
            }
            if (p.optJSONObject("quality")?.optBoolean("remote") == true) Laatu.muistaLasku(context, uusi)
            // Katsojan omat valinnat pysyvät omina: palvelimen valitsemaa raitaa ei merkitä niiksi.
            avaaUudelleen(
                sama.copy(
                    alkuTicks = player.currentPosition.coerceAtLeast(0) * TICKS_PER_MS,
                    aani = r.aani, teksti = tekstiOma, eta = r.eta?.copy(subtitleIndex = tekstiOma), valmis = pyydetty,
                ),
            )
        }
    }
    LaunchedEffect(player) {
        while (true) {
            delay(500)
            pysahdykset.tarkista(android.os.SystemClock.elapsedRealtime())?.let { laskeLaatua(it) }
        }
    }
    // Ilmoitus uuden toiston alussa ("Yhteys on hidas: laatu 720p").
    LaunchedEffect(p) {
        r.laatuLaski?.let { ohitusIlmoitus = (ohitusIlmoitus?.first ?: 0) + 1 to Teksti.laatuLaski(it.mihin) }
    }

    DisposableEffect(player) {
        val kuuntelija = object : Player.Listener {
            override fun onPositionDiscontinuity(oldPosition: Player.PositionInfo, newPosition: Player.PositionInfo, reason: Int) {
                if (reason == Player.DISCONTINUITY_REASON_SEEK || reason == Player.DISCONTINUITY_REASON_SEEK_ADJUSTMENT) {
                    pysahdykset.kelattu(android.os.SystemClock.elapsedRealtime())
                }
            }

            override fun onTracksChanged(tracks: Tracks) {
                if (tracks.isEmpty) return
                // Ilman tätä koodekki, jota televisio ei osaa, olisi pelkkä musta kuva tai hiljaisuus ilman virhettä.
                val puuttuu = listOf(C.TRACK_TYPE_VIDEO to "kuvan", C.TRACK_TYPE_AUDIO to "äänen")
                    .firstOrNull { (t, _) -> tracks.containsType(t) && !tracks.isTypeSupported(t, true) }
                if (puuttuu != null && muunnettuna("${puuttuu.second} koodekkia ei tueta")) return
                // Suorassa toistossa raidat valitaan tiedostosta. Ellei haluttua löydy, palvelin tekee sen.
                val aaniOk = p.optString("playMethod") != "DirectPlay" || asetaAani(player, aaniRaidat, valittuAani)
                val tekstiOk = asetaTeksti(player, tekstitykset, tekstiNyt) ||
                    tekstitykset.none { it.optInt("index", -9) == tekstiNyt && it.optString("kind") == "embed" }
                if (!(aaniOk && tekstiOk) && !r.raidatPalvelimella) {
                    Diagnostiikka.kirjaa("soitin", "${if (aaniOk) "tekstitystä $tekstiNyt" else "ääniraitaa $valittuAani"} ei ole soittimessa: palvelin tekee sen")
                    avaaUudelleen(samaToisto(teksti = tekstiNyt).copy(raidatPalvelimella = true))
                }
            }

            override fun onPlaybackStateChanged(state: Int) {
                val nyt = android.os.SystemClock.elapsedRealtime()
                if (state == Player.STATE_BUFFERING) pysahdykset.puskuroi(nyt)
                if (state == Player.STATE_READY) pysahdykset.valmis(nyt)?.let { laskeLaatua(it) }
                if (state == Player.STATE_ENDED) {
                    raportoi(scope, "stop")
                    if (seuraava != null) {
                        // beta.17: Seuraavaksi-ruutu soittimen päälle; ohjaimet piiloon.
                        nakyma?.hideController()
                        loppu = true
                    } else {
                        nav.takaisin()
                    }
                }
            }

            override fun onPlayerError(error: PlaybackException) {
                Diagnostiikka.kirjaa("soitin", "virhe ${error.errorCodeName} kohdassa ${player.currentPosition / 1000} s")
                // Tiedoston rakenne, purku tai äänen toisto: muunnos auttaa. Verkko- ja palvelinvirheeseen (2xxx) ei.
                val tiedostossa = error.errorCode in 3000..5999 || error.errorCode == PlaybackException.ERROR_CODE_FAILED_RUNTIME_CHECK
                if (tiedostossa && muunnettuna(error.errorCodeName)) return
                virhe = if (error.errorCode in 2000..2002) Teksti.pariVirhe else Teksti.virhe
            }
        }
        player.addListener(kuuntelija)
        raportoi(scope, "start")
        onDispose {
            player.removeListener(kuuntelija)
            player.removeAnalyticsListener(mittari)
            if (player.playbackState != Player.STATE_ENDED) raportoi(CoroutineScope(Dispatchers.IO), "stop")
            player.release()
        }
    }

    // beta.20: Home tai television sammutus → tauko ja katselukohta talteen; palattaessa ohjaimet
    // näkyviin, jolloin toisto jatkuu OK:lla samasta kohdasta.
    KunTaustalla(player, taustalle = {
        player.pause()
        raportoi(scope, "progress")
        Diagnostiikka.kirjaa("toisto", "taustalle: tauko kohdassa ${player.currentPosition / 1000} s")
    }, palattu = { nakyma?.showController() })

    /** Valikko suljettiin: ohjaimet näkyviin ja kohdistus painikkeeseen, josta se avattiin, kun rivi on liukunut paikalleen. */
    fun ohjaimiin(nappi: View?) {
        val pv = nakyma ?: return
        pv.showController()
        scope.launch {
            repeat(20) {
                if (pv.isControllerFullyVisible && nappi?.requestFocus() != false) return@launch
                delay(50)
            }
        }
    }

    // TV beta.44: ohitukset profiilin asetuksen mukaan (`skipAds` mainoksille, `skipIntros` muille): ask = Ohita-painike
    // (OK), skip = ohitetaan itsestään kerran, off = ei mitään. Sama logiikka kuin verkon soittimessa.
    LaunchedEffect(player, segmentit, asetukset) {
        if (segmentit.isEmpty()) return@LaunchedEffect
        while (true) {
            delay(400)
            val kohta = player.currentPosition / 1000.0
            val s = segmentit.find { kohta >= it.alku && kohta < it.loppu - 1.0 }
            val tapa = if (s == null) "off" else asetukset?.optString(if (s.laji == "mainos") "skipAds" else "skipIntros")?.ifEmpty { null } ?: "ask"
            when {
                s == null || tapa == "off" || loppu -> ohitaNyt = null
                tapa == "skip" -> {
                    ohitaNyt = null
                    if (s !in ohitetut && player.isPlaying) {
                        ohitetut += s
                        player.seekTo((s.loppu * 1000).toLong())
                        Diagnostiikka.kirjaa("soitin", "${s.laji} ohitettu itsestään (${s.alku.toInt()}–${s.loppu.toInt()} s)")
                        ohitusIlmoitus = (ohitusIlmoitus?.first ?: 0) + 1 to (if (s.laji == "mainos") Teksti.ohitettuMainos else Teksti.ohitettuAlkutunnus)
                    }
                }
                else -> ohitaNyt = s.takeIf { it.laji == "mainos" || kohta - it.alku < OHITUS_NAKYY_S || ohjaimet }
            }
        }
    }
    DisposableEffect(player) {
        val ok = listOf(KeyEvent.KEYCODE_DPAD_CENTER, KeyEvent.KEYCODE_ENTER, KeyEvent.KEYCODE_NUMPAD_ENTER)
        val kasittelija: (KeyEvent) -> Boolean = handler@{ e ->
            val s = ohitaNyt
            if (s == null || ohjaimet || avoin != null || aaniValikko || tekstiValikko || kohtausValikko || ajoitusValikko || loppu || e.keyCode !in ok) return@handler false
            if (e.action == KeyEvent.ACTION_DOWN && e.repeatCount == 0) {
                ohitetut += s
                ohitaNyt = null
                player.seekTo((s.loppu * 1000).toLong())
                Diagnostiikka.kirjaa("soitin", "${s.laji} ohitettu painikkeella")
            }
            true
        }
        Nappaimet.kasittelija = kasittelija
        onDispose { if (Nappaimet.kasittelija === kasittelija) Nappaimet.kasittelija = null }
    }

    LaunchedEffect(player) {
        while (true) {
            delay(10_000)
            // Taustalla (esim. television valmiustila koko yön) ei raportoida turhaan.
            if (!elinkaari.currentState.isAtLeast(Lifecycle.State.STARTED)) continue
            withContext(Dispatchers.Main) { raportoi(scope, "progress") }
        }
    }

    AndroidView(
        factory = { ctx ->
            PlayerView(ctx).apply {
                layoutParams = ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT)
                this.player = player
                useController = true
                setShowSubtitleButton(false)
                controllerShowTimeoutMs = 4000
                keepScreenOn = true
                setControllerVisibilityListener(PlayerView.ControllerVisibilityListener { v ->
                    ohjaimet = v == View.VISIBLE
                    if (v != View.VISIBLE) {
                        kurkistus = null
                        vihje = null
                        // Ohjainten piiloutuessa kohdistettu painike katoaa, ja Android antaa
                        // kohdistuksen ensimmäiselle kohdistettavalle näkymälle eli Composelle.
                        // Palautetaan se soittimelle, jotta seuraava painallus avaa ohjaimet.
                        post { if (avoin == null && virhe == null && !loppu && !aaniValikko && !tekstiValikko && !kohtausValikko && !ajoitusValikko && !hasFocus()) requestFocus() }
                    }
                })
                vikaNappi = lisaaVikaNappi(this, { avaaIlmoitus() }, vihjeeksi(Teksti.ilmoitaBugi))
                if (aaniRaidat.size > 1) {
                    aaniNappi = lisaaNappi(
                        this, R.id.aani_nappi, androidx.media3.ui.R.drawable.exo_ic_audiotrack, Teksti.aaniraita,
                        listOf(androidx.media3.ui.R.id.exo_subtitle), { aaniValikko = true }, vihjeeksi(Teksti.aaniraita),
                    )
                }
                if (tekstitykset.isNotEmpty()) {
                    // Media3:n oman (piilotetun) painikkeen paikalle.
                    tekstiNappi = lisaaNappi(
                        this, R.id.teksti_nappi, androidx.media3.ui.R.drawable.exo_ic_subtitle_on, Teksti.tekstitys,
                        listOf(androidx.media3.ui.R.id.exo_subtitle), { tekstiValikko = true }, vihjeeksi(Teksti.tekstitys),
                    )
                }
                // TV beta.44: esikatselukuva kelattaessa (aikajanan vieritys kaukosäätimellä tai kosketuksella).
                (findViewById<View>(androidx.media3.ui.R.id.exo_progress) as? TimeBar)?.addListener(object : TimeBar.OnScrubListener {
                    fun nayta(tb: TimeBar, ms: Long) {
                        val v = tb as? View ?: return
                        val kesto = player.duration.takeIf { it > 0 } ?: return
                        val sijainti = IntArray(2)
                        v.getLocationInWindow(sijainti)
                        val x = sijainti[0] + v.paddingLeft + ((v.width - v.paddingLeft - v.paddingRight) * (ms.toDouble() / kesto)).toInt()
                        kurkistus = Kurkistus(ms, IntOffset(x, sijainti[1]))
                    }

                    override fun onScrubStart(timeBar: TimeBar, position: Long) = nayta(timeBar, position)
                    override fun onScrubMove(timeBar: TimeBar, position: Long) = nayta(timeBar, position)
                    override fun onScrubStop(timeBar: TimeBar, position: Long, canceled: Boolean) {
                        kurkistus = null
                    }
                })
                nakyma = this
                // beta.13.1: kohdistus vasta kun näkymä on ikkunassa. Tehtaassa kutsuttu
                // requestFocus() ei tehnyt mitään (näkymä ei vielä liitetty), jolloin
                // kaukosäätimen painallukset menivät Composelle eivätkä ohjaimet avautuneet
                // (Philips-kokeilu 26.10.2026: PlayerView ilman kohdistusta, ohjaimet GONE).
                addOnAttachStateChangeListener(object : View.OnAttachStateChangeListener {
                    override fun onViewAttachedToWindow(v: View) {
                        v.post { if (avoin == null && !aaniValikko && !tekstiValikko && !kohtausValikko && !ajoitusValikko && !v.hasFocus()) v.requestFocus() }
                    }

                    override fun onViewDetachedFromWindow(v: View) {}
                })
            }
        },
        modifier = Modifier.fillMaxSize(),
    )
    // TV beta.50: kohtauspainike ohjainriville, kun kohtaukset ovat tulleet (haku valmistuu soittimen luonnin jälkeen).
    LaunchedEffect(nakyma, kohtaukset) {
        val pv = nakyma ?: return@LaunchedEffect
        if (kohtaukset.isNotEmpty() && kohtausNappi == null) {
            kohtausNappi = lisaaNappi(
                pv, R.id.kohtaus_nappi, R.drawable.ic_kohtaukset, Teksti.kohtaukset,
                listOf(R.id.aani_nappi, R.id.ajoitus_nappi, R.id.teksti_nappi, androidx.media3.ui.R.id.exo_subtitle), { kohtausValikko = true }, vihjeeksi(Teksti.kohtaukset),
            )
        }
    }
    // TV beta.51: ajoituspainike tekstitysvalinnan vasemmalle puolelle, kun tekstimuotoisia tekstityksiä on.
    LaunchedEffect(nakyma) {
        val pv = nakyma ?: return@LaunchedEffect
        if (tekstiRaidat.isNotEmpty() && ajoitusNappi == null) {
            ajoitusNappi = lisaaNappi(
                pv, R.id.ajoitus_nappi, R.drawable.ic_ajoitus, Teksti.ajoitus,
                listOf(R.id.teksti_nappi, androidx.media3.ui.R.id.exo_subtitle), { ajoitusValikko = true }, vihjeeksi(Teksti.ajoitus),
            )
        }
    }
    // beta.33: tekstityksen koko, tausta ja väri profiilin asetuksista.
    LaunchedEffect(nakyma, asetukset) {
        nakyma?.subtitleView?.let { tekstitysTyyli(it, asetukset) }
    }
    vihje?.let { Vihje(vihjeTeksti, it) }
    val tp = esikatselu
    val k = kurkistus
    if (tp != null && k != null) Esikatselukuva(tp, k)
    ohitaNyt?.takeIf { !ohjaimet && avoin == null && !aaniValikko && !tekstiValikko && !kohtausValikko && !ajoitusValikko && !loppu }?.let { OhitaPainike(it) }
    ohitusIlmoitus?.let { (n, t) -> YlaBanneri(listOf(t), avain = n, kestoMs = 4_000, ylhaalla = 36.dp) }
    r.eta?.let { EtaBanneri(it) }
    // TV beta.43: kieli-ilmoitus (vain ytimen omasta valinnasta, kuten verkossa) ja "Vain kuvailutulkattu ääni".
    val ilmoitukset = remember(p) {
        buildList {
            val n = p.optJSONObject("audioNotice")
            if (r.aani == null && n != null) {
                val kieli = n.str("language")?.let { Teksti.kieli(it, false) } ?: Teksti.aaniTuntematon
                val toivotut = n.optJSONArray("wanted")?.let { a -> (0 until a.length()).map { Teksti.kieli(a.getString(it), false) } }.orEmpty()
                add(Teksti.aaniIlmoitus(kieli, toivotut) + if ((p.optJSONArray("subtitles")?.length() ?: 0) > 0) " " + Teksti.aaniVihjeTekstitys else "")
            }
            if (p.optBoolean("onlyDescriptive")) add(Teksti.vainKuvailu)
        }
    }
    if (ilmoitukset.isNotEmpty()) YlaBanneri(ilmoitukset, avain = p, kestoMs = 15_000, ylhaalla = if (r.eta != null) 100.dp else 36.dp)
    if (tekstiValikko) {
        val sulje = {
            tekstiValikko = false
            ohjaimiin(tekstiNappi)
        }
        ValintaIkkuna(
            otsikko = Teksti.tekstitys,
            vaihtoehdot = listOf(-1 to Teksti.tekstitysPois) + tekstitykset.map { it.optInt("index", -1) to tekstiNimi(it) },
            valittu = tekstiNyt,
            onValitse = { i ->
                sulje()
                valitseTeksti(i)
            },
            onSulje = sulje,
        )
    }
    if (aaniValikko) {
        ValintaIkkuna(
            otsikko = Teksti.aaniraita,
            vaihtoehdot = aaniRaidat.map { it.optInt("index", -1) to aaniNimi(it) },
            valittu = valittuAani ?: -1,
            onValitse = { i ->
                aaniValikko = false
                if (i != valittuAani) {
                    Diagnostiikka.kirjaa("soitin", "ääniraita vaihdettu: $valittuAani → $i")
                    avaaUudelleen(samaToisto(aani = i))
                } else {
                    ohjaimiin(aaniNappi)
                }
            },
            onSulje = {
                aaniValikko = false
                ohjaimiin(aaniNappi)
            },
        )
    }
    if (ajoitusValikko) {
        AjoitusValikko(
            siirto = tekstiSiirto,
            onMuuta = { tekstiSiirto = (tekstiSiirto + it).coerceIn(-Tekstisiirto.RAJA_MS, Tekstisiirto.RAJA_MS) },
            onNollaa = { tekstiSiirto = 0 },
            onSulje = {
                ajoitusValikko = false
                ohjaimiin(ajoitusNappi)
            },
        )
    }
    if (kohtausValikko && kohtaukset.isNotEmpty()) {
        KohtausValikko(
            kohtaukset = kohtaukset,
            automaattinen = kohtauksetAuto,
            nyt = player.currentPosition / 1000.0,
            kuvat = kohtausKuvat,
            onValitse = { alku ->
                kohtausValikko = false
                player.seekTo((alku * 1000).toLong())
                player.play()
                Diagnostiikka.kirjaa("soitin", "kohtaus valittu: ${alku.toInt()} s")
                ohjaimiin(kohtausNappi)
            },
            onSulje = {
                kohtausValikko = false
                ohjaimiin(kohtausNappi)
            },
        )
    }
    virhe?.let {
        // Soittimen ohjaimet pois: muuten ne näkyisivät viestin alla ja veisivät kohdistuksen.
        LaunchedEffect(nakyma) { nakyma?.useController = false }
        Box(Modifier.fillMaxSize().background(Vari.yo)) {
            Viesti(
                it,
                toiminto = Teksti.yrita to { avaaUudelleen(samaToisto()) },
                toinen = Teksti.ilmoitaBugi to { avaaIlmoitus(Valinnat.eiAla) },
            )
        }
    }
    IlmoitusIkkuna {
        // Takaisin soittimeen: ohjaimet näkyviin ja kohdistus ötökkään, video jää tauolle.
        ohjaimiin(vikaNappi)
    }
    val s = seuraava
    if (loppu && s != null) {
        val kysy = r.jatko >= KYSY_JALKEEN
        // beta.33: laskurin pituus ja automaattisuus profiilin asetuksista.
        val automaattinen = asetukset?.optBoolean("autoplayNext", true) ?: true
        var sekunnit by remember(s) { mutableStateOf(asetukset?.optInt("nextCountdown", LASKURI_S) ?: LASKURI_S) }
        val seuraavaksi = { auto: Boolean ->
            // 0.44.0: valittu ääni ja tekstitys kulkevat seuraavaan jaksoon kielenä.
            val (ak, tk) = jatkoKielet(p, r.aani, tekstiOma)
            // Takaisin palaa sarjan sivulla siihen jaksoon, jota viimeksi katsottiin.
            s.str("seriesId")?.let { nav.kohteet[it] }?.let { t ->
                t.jakso = s.optString("id")
                t.kausi = s.str("seasonId") ?: t.kausi
            }
            nav.korvaa(Ruutu.Toisto(s.getString("id"), s.alkukohta(), if (auto) r.jatko + 1 else 0, aaniKieli = ak ?: r.aaniKieli, tekstiKieli = tk ?: r.tekstiKieli))
        }
        if (!kysy && automaattinen) {
            LaunchedEffect(s) {
                while (sekunnit > 0) {
                    delay(1_000)
                    sekunnit--
                }
                seuraavaksi(true)
            }
        }
        SeuraavaksiRuutu(
            jakso = s,
            kysy = kysy,
            sekunnit = sekunnit.takeIf { automaattinen },
            onJatka = { seuraavaksi(false) },
            onPaluu = { nav.vain(Ruutu.Koti) },
            onSulje = { nav.takaisin() },
        )
    }
}

/** beta.21: "Aino toistaa: Frozen" yläreunassa 6 s etätoiston alussa. */
@Composable
private fun EtaBanneri(eta: Etatoisto) {
    var nakyy by remember(eta.id) { mutableStateOf(true) }
    LaunchedEffect(eta.id) {
        delay(6_000)
        nakyy = false
    }
    if (!nakyy) return
    Box(Modifier.fillMaxSize().padding(top = 36.dp), contentAlignment = Alignment.TopCenter) {
        Text(
            Teksti.etatoisto(eta.pyytaja, eta.nimi),
            color = Vari.lumi,
            style = MaterialTheme.typography.titleMedium,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier
                .background(Color(0xE6101418), RoundedCornerShape(10.dp))
                .padding(horizontal = 22.dp, vertical = 12.dp),
        )
    }
}

/** TV beta.43: yläreunan ilmoitukset (kieli, kuvailutulkkaus) `kestoMs` ajan; eivät vie kohdistusta. */
@Composable
private fun YlaBanneri(tekstit: List<String>, avain: Any, kestoMs: Long, ylhaalla: Dp) {
    var nakyy by remember(avain) { mutableStateOf(true) }
    LaunchedEffect(avain) {
        delay(kestoMs)
        nakyy = false
    }
    if (!nakyy) return
    Box(Modifier.fillMaxSize().padding(top = ylhaalla), contentAlignment = Alignment.TopCenter) {
        Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(10.dp)) {
            tekstit.forEach { t ->
                Text(
                    t,
                    color = Vari.lumi,
                    style = MaterialTheme.typography.titleMedium,
                    maxLines = 3,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier
                        .width(900.dp)
                        .background(Color(0xE6101418), RoundedCornerShape(10.dp))
                        .padding(horizontal = 22.dp, vertical = 12.dp),
                )
            }
        }
    }
}

/** TV beta.43: ääniraidan nimi kuten verkossa: "Englanti – kuvailutulkkaus, EAC3 5.1". */
internal fun aaniNimi(a: JSONObject): String {
    val kieli = a.str("language")?.let { Teksti.kieli(it, false) } ?: Teksti.aaniTuntematon
    val laji = when (a.optString("kind")) {
        "descriptive" -> " – ${Teksti.kuvailutulkkaus}"
        "commentary" -> " – ${Teksti.kommenttiraita}"
        else -> ""
    }
    val kanavat = when (val n = a.optInt("channels", 0)) {
        0 -> null
        1 -> "mono"
        2 -> "2.0"
        6 -> "5.1"
        8 -> "7.1"
        else -> "$n ch"
    }
    val tekniikka = listOfNotNull(a.str("codec")?.uppercase(), kanavat).joinToString(" ")
    return kieli + laji + if (tekniikka.isNotEmpty()) ", $tekniikka" else ""
}

/**
 * beta.17: jakson lopussa seuraavan jakson kuva, nimi ja kuvaus, laskuri ja kaksi painiketta.
 * Kolmen itsestään alkaneen jakson jälkeen laskuria ei ole: kysytään "Katsotko vielä?".
 */
@Composable
private fun SeuraavaksiRuutu(jakso: JSONObject, kysy: Boolean, sekunnit: Int?, onJatka: () -> Unit, onPaluu: () -> Unit, onSulje: () -> Unit) {
    val api = LocalApi.current
    val kuvat = LocalKuvat.current
    val jatka = remember { FocusRequester() }
    Kerros(onSulje) {
        Box(Modifier.fillMaxSize().background(Color(0xD9060A14)), contentAlignment = Alignment.Center) {
            Row(
                Modifier
                    .background(Color(0xF20D1628), RoundedCornerShape(14.dp))
                    .padding(28.dp),
                horizontalArrangement = Arrangement.spacedBy(28.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                jakso.kuva("still", "thumb", "backdrop")?.let { src ->
                    AsyncImage(
                        model = api.url(koko(src, 640)),
                        imageLoader = kuvat,
                        contentDescription = null,
                        contentScale = ContentScale.Crop,
                        modifier = Modifier.width(360.dp).aspectRatio(16f / 9f).background(Vari.yo2, RoundedCornerShape(10.dp)),
                    )
                }
                Column(Modifier.width(420.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    Text(if (kysy) Teksti.katsotkoViela else Teksti.seuraavaksi, color = Vari.aurinko, style = MaterialTheme.typography.labelLarge)
                    Text(jakso.otsikko(), color = Vari.lumi, style = MaterialTheme.typography.headlineSmall, maxLines = 2, overflow = TextOverflow.Ellipsis)
                    jakso.str("overview")?.let { Text(it, color = Vari.kuura, maxLines = 4, overflow = TextOverflow.Ellipsis) }
                    if (!kysy && sekunnit != null) Text(Teksti.alkaa(sekunnit), color = Vari.kuura, style = MaterialTheme.typography.bodySmall)
                    Row(horizontalArrangement = Arrangement.spacedBy(14.dp), modifier = Modifier.padding(top = 8.dp)) {
                        Button(onClick = onJatka, modifier = Modifier.focusRequester(jatka)) {
                            Text(if (kysy) Teksti.jatkaKatselua else if (sekunnit == null) Teksti.toista else Teksti.jatkaHeti)
                        }
                        OutlinedButton(onClick = onPaluu) { Text(Teksti.paluuPaavalikkoon) }
                    }
                }
            }
        }
        LaunchedEffect(Unit) { jatka.kohdista() }
    }
}

/**
 * Oma painike Media3:n ohjainriville (`exo_basic_controls`) samalla tyylillä kuin muut painikkeet, ensimmäisen löytyvän
 * `ennen`-näkymän vasemmalle puolelle. Järjestys: ötökkä, kohtaukset, ääniraita, ajoitus, tekstitys. `onFokus`: kohdistus
 * ja painikkeen yläreunan keskikohta (Vihje). Palauttaa painikkeen, tai null, jos ohjainrivi puuttuu (Media3:n asettelu
 * muuttunut).
 */
@OptIn(UnstableApi::class)
private fun lisaaNappi(
    pv: PlayerView, tunnus: Int, kuvake: Int, nimi: String, ennen: List<Int>, onClick: () -> Unit, onFokus: (Boolean, IntOffset) -> Unit,
): View? {
    val rivi = pv.findViewById<ViewGroup>(androidx.media3.ui.R.id.exo_basic_controls)
    if (rivi == null) {
        Diagnostiikka.kirjaa("soitin", "ohjainriviä exo_basic_controls ei löytynyt: painike puuttuu ($nimi)")
        return null
    }
    val nappi = ImageButton(pv.context, null, 0, androidx.media3.ui.R.style.ExoStyledControls_Button_Bottom).apply {
        id = tunnus
        setImageResource(kuvake)
        contentDescription = nimi
        setOnClickListener { onClick() }
        setOnFocusChangeListener { v, paalla ->
            fun kerro() {
                val sijainti = IntArray(2)
                v.getLocationInWindow(sijainti)
                onFokus(v.isFocused, IntOffset(sijainti[0] + v.width / 2, sijainti[1]))
            }
            kerro()
            // Ohjainrivi liukuu näkyviin: paikka on oikea vasta sen jälkeen.
            if (paalla && !pv.isControllerFullyVisible) v.postDelayed({ if (v.isFocused) kerro() }, 350)
        }
    }
    val kohta = ennen.firstNotNullOfOrNull { n -> pv.findViewById<View>(n)?.let { rivi.indexOfChild(it) }?.takeIf { it >= 0 } } ?: 0
    rivi.addView(nappi, kohta)
    return nappi
}

/** Vikailmoitus (ötökkä) myös kanavan toistoon; Media3:n tekstitysvalinnan vasemmalle puolelle. */
@OptIn(UnstableApi::class)
internal fun lisaaVikaNappi(pv: PlayerView, onClick: () -> Unit, onFokus: (Boolean, IntOffset) -> Unit): View? =
    lisaaNappi(pv, R.id.vika_nappi, R.drawable.ic_otokka, Teksti.ilmoitaBugi, listOf(androidx.media3.ui.R.id.exo_subtitle), onClick, onFokus)

/** Palvelimen `format` → Media3:n muoto tiedoston omille kuvatekstityksille. */
private val KUVAMUODOT = mapOf("pgs" to MimeTypes.APPLICATION_PGS, "vobsub" to MimeTypes.APPLICATION_VOBSUB, "dvb" to MimeTypes.APPLICATION_DVBSUBS)

/**
 * Palvelimen raitanumeron ryhmä soittimessa. Erilliset tiedostot tunnistaa numerosta ("t3"; Media3 lisää eteen lähteen
 * numeron, "1:t3"). Tiedoston omilla kuvatekstityksillä ei ole palvelimen numeroa: ne ovat samassa järjestyksessä kuin
 * palvelimen listassa, kun verrataan saman muodon raitoja.
 */
@OptIn(UnstableApi::class)
private fun tekstiryhma(raidat: Tracks, tekstitykset: List<JSONObject>, indeksi: Int): Tracks.Group? {
    val ryhmat = raidat.groups.filter { it.type == C.TRACK_TYPE_TEXT && it.length > 0 }
    ryhmat.firstOrNull { it.getTrackFormat(0).id?.substringAfterLast(':') == "t$indeksi" }?.let { return it }
    val omat = tekstitykset.filter { it.optString("kind") == "embed" }
    val raita = omat.firstOrNull { it.optInt("index", -9) == indeksi } ?: return null
    val muoto = KUVAMUODOT[raita.str("format")] ?: return null
    val samat = ryhmat.filter { g -> g.getTrackFormat(0).let { (it.codecs ?: it.sampleMimeType) == muoto || it.sampleMimeType == muoto } }
    val ehdokas = samat.getOrNull(omat.filter { it.str("format") == raita.str("format") }.sortedBy { it.optInt("index") }.indexOf(raita))
    // Varmistus: jos kieli on eri mutta juuri yksi raita on oikeaa kieltä, se on haluttu.
    val kieli = raita.str("language")?.let { Util.normalizeLanguageCode(it) }
    if (kieli != null && ehdokas?.getTrackFormat(0)?.language != kieli) {
        samat.singleOrNull { it.getTrackFormat(0).language == kieli }?.let { return it }
    }
    return ehdokas
}

/**
 * 0.44.0: suoraan toistetun tiedoston ääniraita palvelimen raitanumerolla. Soittimen oma valinta (television kieli,
 * kanavien määrä) voisi olla eri kuin palvelimen, jos tiedosto ei merkitse yhtä oletusraitaa. Raidat ovat samassa
 * järjestyksessä kuin palvelimen listassa; jos määrä eroaa, ratkaisee ainoa samankielinen. `false` = raitaa ei löytynyt
 * tai televisio ei osaa sitä.
 */
@OptIn(UnstableApi::class)
internal fun asetaAani(player: Player, raidat: List<JSONObject>, indeksi: Int?): Boolean {
    val ryhmat = player.currentTracks.groups.filter { it.type == C.TRACK_TYPE_AUDIO && it.length > 0 }
    val n = raidat.indexOfFirst { it.optInt("index", -9) == indeksi }
    if (n < 0 || ryhmat.isEmpty()) return true
    val kieli = raidat[n].str("language")?.takeIf { it != "und" }?.let { Util.normalizeLanguageCode(it) }
    fun samaKieli(g: Tracks.Group) = g.getTrackFormat(0).language.let { it == null || kieli == null || it == kieli }
    val ryhma = ryhmat.getOrNull(n)?.takeIf { ryhmat.size == raidat.size && samaKieli(it) }
        ?: ryhmat.singleOrNull { it.getTrackFormat(0).language == kieli }
        ?: return ryhmat.size == 1 && raidat.size == 1
    if (!ryhma.isSupported) return false
    if (!ryhma.isSelected) {
        Diagnostiikka.kirjaa("soitin", "ääniraita $indeksi tiedostosta: ${ryhma.getTrackFormat(0).language ?: "kieli ei tiedossa"}")
        player.trackSelectionParameters = player.trackSelectionParameters.buildUpon()
            .setOverrideForType(TrackSelectionOverride(ryhma.mediaTrackGroup, 0))
            .build()
    }
    return true
}

/** Valitsee soittimen tekstitysraidan palvelimen raitanumerolla (-1 = ei tekstitystä). `false` = raitaa ei ole soittimessa. */
@OptIn(UnstableApi::class)
internal fun asetaTeksti(player: Player, tekstitykset: List<JSONObject>, indeksi: Int): Boolean {
    val ryhma = if (indeksi < 0) null else tekstiryhma(player.currentTracks, tekstitykset, indeksi)
    val uudet = player.trackSelectionParameters.buildUpon()
        .clearOverridesOfType(C.TRACK_TYPE_TEXT)
        .setTrackTypeDisabled(C.TRACK_TYPE_TEXT, ryhma == null)
        .apply { if (ryhma != null) setOverrideForType(TrackSelectionOverride(ryhma.mediaTrackGroup, 0)) }
        .build()
    if (uudet != player.trackSelectionParameters) player.trackSelectionParameters = uudet
    return indeksi < 0 || ryhma != null
}

/**
 * 0.44.0: verkkovirheen sieto puskurin mittaiseksi. Media3 luovuttaa oletuksena kolmen yrityksen eli muutaman sekunnin
 * jälkeen, ja toisto päättyisi virheeseen, kun puskuri loppuu, vaikka verkko olisi jo palannut. Yhteysvirheitä yritetään
 * noin kaksi ja puoli minuuttia; palvelimen hylkäämää pyyntöä (HTTP-virhe) vain kolme kertaa kuten ennen.
 */
@OptIn(UnstableApi::class)
private class SitkeaLataus : DefaultLoadErrorHandlingPolicy() {
    override fun getMinimumLoadableRetryCount(dataType: Int): Int = 30

    override fun getRetryDelayMsFor(loadErrorInfo: LoadErrorHandlingPolicy.LoadErrorInfo): Long {
        val hylatty = generateSequence<Throwable>(loadErrorInfo.exception) { it.cause }.any { it is HttpDataSource.InvalidResponseCodeException }
        return if (hylatty && loadErrorInfo.errorCount > 3) C.TIME_UNSET else super.getRetryDelayMsFor(loadErrorInfo)
    }
}

/** TV beta.51: tekstityksen ajoituksen tallennus (laitekohtainen, kohdekohtainen) ja apurit. */
internal object Tekstisiirto {
    const val ASKEL_MS = 250
    const val RAJA_MS = 60_000

    private fun prefs(c: Context) = c.getSharedPreferences("tekstisiirto", Context.MODE_PRIVATE)

    fun lue(c: Context, id: String): Int = prefs(c).getInt(id, 0).coerceIn(-RAJA_MS, RAJA_MS)

    fun tallenna(c: Context, id: String, ms: Int) {
        prefs(c).edit().apply { if (ms == 0) remove(id) else putInt(id, ms) }.apply()
    }

    /** Tekstityksen osoite siirrolla (0 = sellaisenaan). */
    fun osoite(url: String?, ms: Int): String? = if (url == null || ms == 0) url else url + (if ('?' in url) "&" else "?") + "siirto=" + ms

    /** "+0,50 s", "−1,25 s" tai "0,00 s". */
    fun teksti(ms: Int): String {
        val etu = if (ms > 0) "+" else if (ms < 0) "−" else ""
        val a = kotlin.math.abs(ms)
        return "%s%d,%02d s".format(etu, a / 1000, a % 1000 / 10)
    }
}

/**
 * TV beta.51: tekstityksen ajoitus. Pieni paneeli ruudun yläreunassa, jotta kuva ja tekstitys näkyvät säädön aikana.
 * Vasen/oikea siirtää kohdistusta painikkeiden välillä, OK painaa; Takaisin sulkee.
 */
@Composable
private fun AjoitusValikko(siirto: Int, onMuuta: (Int) -> Unit, onNollaa: () -> Unit, onSulje: () -> Unit) {
    val fokus = remember { FocusRequester() }
    Kerros(onSulje) {
        Box(Modifier.fillMaxSize().padding(top = 36.dp), contentAlignment = Alignment.TopCenter) {
            Column(
                Modifier
                    .background(Color(0xF20D1628), RoundedCornerShape(14.dp))
                    .padding(horizontal = 28.dp, vertical = 20.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                Text(Teksti.ajoitus, style = MaterialTheme.typography.titleLarge, color = Vari.lumi)
                Spacer(Modifier.height(12.dp))
                Row(horizontalArrangement = Arrangement.spacedBy(14.dp), verticalAlignment = Alignment.CenterVertically) {
                    Button(onClick = { onMuuta(-Tekstisiirto.ASKEL_MS) }) { Text("−  " + Teksti.ajoitusAiemmin) }
                    Text(Tekstisiirto.teksti(siirto), color = Vari.aurinko, style = MaterialTheme.typography.headlineSmall, modifier = Modifier.width(150.dp), textAlign = TextAlign.Center)
                    Button(onClick = { onMuuta(Tekstisiirto.ASKEL_MS) }, modifier = Modifier.focusRequester(fokus)) { Text(Teksti.ajoitusMyohemmin + "  +") }
                    Button(onClick = onNollaa) { Text(Teksti.ajoitusNollaa) }
                    Button(onClick = onSulje) { Text(Teksti.sulje) }
                }
                Spacer(Modifier.height(10.dp))
                Text(Teksti.ajoitusHuom, color = Vari.kuura, style = MaterialTheme.typography.bodySmall)
            }
        }
        LaunchedEffect(Unit) { fokus.kohdista() }
    }
}

/** TV beta.50: kohtaus ytimen vastauksesta: alku sekunteina, nimi (luvun oma) ja rooli (alkutunnus, lopputekstit, kertaus). */
internal data class Kohtaus(val alku: Double, val nimi: String?, val rooli: String?)

internal fun kohtauksetJsonista(k: JSONObject): List<Kohtaus> =
    k.optJSONArray("kohtaukset")?.objects().orEmpty().mapNotNull { j ->
        val alku = j.optDouble("alku", Double.NaN)
        if (alku.isNaN() || alku < 0) null else Kohtaus(alku, j.str("nimi"), j.str("rooli"))
    }.sortedBy { it.alku }

/** Kohtauksen nimi kuten verkossa: luvun oma nimi, rooli tai "Kohtaus n". */
internal fun kohtauksenNimi(k: Kohtaus, n: Int): String = k.nimi ?: Teksti.kohtausRooli(k.rooli) ?: Teksti.kohtaus(n + 1)

/** Kellonaika videossa: 1:02:03 tai 2:03. */
internal fun kello(sekunnit: Double): String {
    val s = sekunnit.toLong().coerceAtLeast(0)
    return if (s >= 3600) String.format(java.util.Locale.ROOT, "%d:%02d:%02d", s / 3600, s / 60 % 60, s % 60)
    else String.format(java.util.Locale.ROOT, "%d:%02d", s / 60, s % 60)
}

/**
 * TV beta.50: kohtausvalikko alareunassa: vaakarivi kohtauksia (kuva, nimi, aika), kohdistus nykyisessä kohtauksessa.
 * OK siirtyy kohtaukseen ja toisto jatkuu; Takaisin sulkee. Video jatkuu taustalla kuten ääniraitavalikossa.
 */
@Composable
private fun KohtausValikko(
    kohtaukset: List<Kohtaus>,
    automaattinen: Boolean,
    nyt: Double,
    kuvat: KohtausKuvat?,
    onValitse: (Double) -> Unit,
    onSulje: () -> Unit,
) {
    val nykyinen = remember(kohtaukset) { kohtaukset.indexOfLast { it.alku <= nyt + 0.5 }.coerceAtLeast(0) }
    val fokus = remember { FocusRequester() }
    val tila = rememberLazyListState(initialFirstVisibleItemIndex = (nykyinen - 1).coerceAtLeast(0))
    Kerros(onSulje) {
        Box(
            Modifier.fillMaxSize().background(Brush.verticalGradient(0.35f to Color(0x00060A14), 0.7f to Color(0xE6060A14))),
            contentAlignment = Alignment.BottomStart,
        ) {
            Column(Modifier.padding(bottom = 40.dp)) {
                Row(Modifier.padding(start = 48.dp, bottom = 14.dp), verticalAlignment = Alignment.Bottom) {
                    Text(Teksti.kohtaukset, style = MaterialTheme.typography.headlineSmall, color = Vari.lumi)
                    if (automaattinen) {
                        Text(Teksti.kohtauksetAuto, color = Vari.kuura, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.padding(start = 16.dp, bottom = 3.dp))
                    }
                }
                LazyRow(state = tila, contentPadding = PaddingValues(horizontal = 48.dp), horizontalArrangement = Arrangement.spacedBy(16.dp)) {
                    itemsIndexed(kohtaukset, key = { _, k -> k.alku }) { i, k ->
                        KohtausKortti(
                            k, i, i == nykyinen, kuvat,
                            if (i == nykyinen) Modifier.focusRequester(fokus) else Modifier,
                        ) { onValitse(k.alku) }
                    }
                }
            }
        }
        LaunchedEffect(Unit) { fokus.kohdista() }
    }
}

@Composable
private fun KohtausKortti(k: Kohtaus, n: Int, nykyinen: Boolean, kuvat: KohtausKuvat?, modifier: Modifier, onClick: () -> Unit) {
    val kuva by produceState<ImageBitmap?>(initialValue = kuvat?.valmis(k.alku), k.alku, kuvat) {
        if (value == null && kuvat != null) value = kuvat.kuva(k.alku)
    }
    Column(Modifier.width(240.dp)) {
        Card(
            onClick = onClick,
            modifier = modifier.fillMaxWidth().aspectRatio(16f / 9f),
            colors = CardDefaults.colors(containerColor = Vari.yo2),
            scale = CardDefaults.scale(focusedScale = 1.08f),
        ) {
            Box(Modifier.fillMaxSize()) {
                kuva?.let { Image(it, contentDescription = null, contentScale = ContentScale.Crop, modifier = Modifier.fillMaxSize()) }
                Text(
                    kello(k.alku),
                    color = Vari.lumi,
                    style = MaterialTheme.typography.labelSmall,
                    modifier = Modifier
                        .align(Alignment.BottomEnd)
                        .padding(6.dp)
                        .background(Color(0xCC000000), RoundedCornerShape(4.dp))
                        .padding(horizontal = 6.dp, vertical = 2.dp),
                )
                if (nykyinen) Box(Modifier.align(Alignment.BottomStart).fillMaxWidth().height(4.dp).background(Vari.aurinko))
            }
        }
        Spacer(Modifier.height(6.dp))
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
 * TV beta.50: kohtausten kuvat esikatselukuvien arkeista. Arkki (JPEG, esim. 10 × 10 ruutua, 3200 × 1800) haetaan
 * kerran tavuina, ja siitä puretaan vain kohtauksen ruutu (BitmapRegionDecoder): koko arkkia ei pureta muistiin.
 * Kuva otetaan 2 s alun jälkeen (luvun ensimmäinen ruutu on usein musta), kuten verkossa.
 */
internal class KohtausKuvat(private val api: Api, tp: JSONObject) {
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

/** Vihje painikkeen yläpuolella, keskitettynä (kuten verkkosivun "Ilmoita bugi" hiiren alla). */
@Composable
internal fun Vihje(teksti: String, ankkuri: IntOffset) {
    Layout(
        content = {
            Text(
                teksti,
                color = Vari.lumi,
                modifier = Modifier
                    .background(Color(0xF0101418), RoundedCornerShape(6.dp))
                    .padding(horizontal = 10.dp, vertical = 5.dp),
            )
        },
        modifier = Modifier.fillMaxSize(),
    ) { mitattavat, rajat ->
        val p = mitattavat.first().measure(Constraints())
        val vali = 10.dp.roundToPx()
        layout(rajat.maxWidth, rajat.maxHeight) {
            p.place(
                (ankkuri.x - p.width / 2).coerceIn(0, maxOf(0, rajat.maxWidth - p.width)),
                (ankkuri.y - p.height - vali).coerceAtLeast(0),
            )
        }
    }
}

/**
 * beta.33: tekstityksen ulkoasu profiilin asetuksista (Asetukset → Mediasoitin): koko (s, m, l, xl),
 * tausta (none, shadow, box) ja väri (white, yellow). Oletukset kuten ennen: valkoinen, laatikko, m.
 * beta.42: lisäksi korkeus (`subtitleLift`).
 */
@OptIn(UnstableApi::class)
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
    // beta.42: tekstityksen korkeus profiilin asetuksesta (0, 8, 16 tai 24 prosenttia näkymän korkeudesta ylöspäin).
    // Vanha ydin ei lähetä kenttää: nosto 0 = SubtitleViewin oletusreunus.
    val nosto = (a?.optInt("subtitleLift", 0) ?: 0).coerceIn(0, 40)
    v.setBottomPaddingFraction(SubtitleView.DEFAULT_BOTTOM_PADDING_FRACTION + nosto / 100f)
}

/** TV beta.44: "Ohita alkutunnus · OK" oikeassa alakulmassa, kun ohjaimet ovat piilossa (OK ohittaa). */
@Composable
private fun OhitaPainike(s: Segmentti) {
    val teksti = when (s.laji) {
        "mainos" -> Teksti.ohitaMainos
        "alkutunnus" -> Teksti.ohitaAlkutunnus
        "lopputekstit" -> Teksti.ohitaLopputekstit
        else -> Teksti.ohitaKertaus
    }
    Box(Modifier.fillMaxSize().padding(end = 56.dp, bottom = 72.dp), contentAlignment = Alignment.BottomEnd) {
        Row(
            Modifier.background(Color(0xF0101418), RoundedCornerShape(10.dp)).padding(horizontal = 22.dp, vertical = 14.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(teksti, color = Vari.lumi, style = MaterialTheme.typography.titleMedium)
            Spacer(Modifier.width(14.dp))
            Text(
                "OK",
                color = Color(0xFF14110A),
                style = MaterialTheme.typography.labelLarge,
                modifier = Modifier.background(Vari.aurinko, RoundedCornerShape(6.dp)).padding(horizontal = 10.dp, vertical = 4.dp),
            )
        }
    }
}

/**
 * TV beta.44 (ydin beta.49, P-TRICKPLAY A): esikatselukuva aikajanan yläpuolella kelattaessa. Arkit (ruudukko
 * `columns` × `rows`, kuva joka `intervalMs`) haetaan ytimen kautta ja pidetään muistissa toiston ajan.
 */
@Composable
private fun Esikatselukuva(tp: JSONObject, k: Kurkistus) {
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
    // Arkin todellinen koko voi poiketa ilmoitetusta (Jellyfinin skaalaus): mitoitetaan sarakkeista.
    val sw = img.width / sarakkeet
    val sh = img.height / rivit
    if (sw <= 0 || sh <= 0) return
    val leveys = 288.dp
    Layout(
        content = {
            Box(
                Modifier
                    .width(leveys)
                    .aspectRatio(sw.toFloat() / sh)
                    .background(Color.Black, RoundedCornerShape(8.dp))
                    .border(2.dp, Vari.lumi, RoundedCornerShape(8.dp))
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
        val vali2 = 18.dp.roundToPx()
        layout(rajat.maxWidth, rajat.maxHeight) {
            p.place(
                (k.kohta.x - p.width / 2).coerceIn(0, maxOf(0, rajat.maxWidth - p.width)),
                (k.kohta.y - p.height - vali2).coerceAtLeast(0),
            )
        }
    }
}

/**
 * TV beta.47: saako toiston aikana tehdä lisähakuja television omalla istunnolla (soitinasetukset, ohitukset,
 * esikatselukuvat). Ei kioskissa (ydin sallii vain toiston ja raportit) eikä etätoistossa, kun televisiolla ei
 * ole valittua profiilia (profiilivalinta tai käynnistys). Silloin käytetään oletuksia.
 */
internal fun omatHaut(api: Api, r: Ruutu.Toisto): Boolean {
    if (api.kioski && !api.vieras) return false
    if (r.eta != null && api.profiiliValittu != true) return false
    return true
}
