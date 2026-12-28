package io.github.nrahkko.deplex.tv.ui

import android.net.Uri
import android.view.KeyEvent
import android.view.View
import android.view.ViewGroup
import androidx.activity.compose.BackHandler
import androidx.annotation.OptIn
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.media3.common.MediaItem
import androidx.media3.common.MimeTypes
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.common.util.UnstableApi
import androidx.media3.datasource.okhttp.OkHttpDataSource
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory
import androidx.media3.ui.PlayerView
import androidx.tv.material3.MaterialTheme
import androidx.tv.material3.Text
import io.github.nrahkko.deplex.tv.Nappaimet
import io.github.nrahkko.deplex.tv.data.ApiException
import io.github.nrahkko.deplex.tv.data.Diagnostiikka
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.joinAll
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull
import org.json.JSONObject
import java.time.Instant

private const val SIVU = "/tv-sovellus/suora"
/** Kanavatiedot näkyvät avattaessa ja kanavaa vaihdettaessa näin kauan. */
private const val TIEDOT_MS = 5_000L
/** Numeronäppäimillä valittu kanava avataan, kun näppäilyssä on tauko. */
private const val NUMERO_ODOTUS_MS = 1_300L

/** Avoin vikailmoitus suorasta TV:stä: soittimen tilannekuva ja mahdollinen esivalinta. */
private data class AvoinSuora(val soitin: JSONObject?, val alku: Valinta?)

/**
 * beta.19 (päätös 31.10.2026): suoran TV:n toisto televisiossa. Ydin antaa allekirjoitetun
 * HLS-osoitteen: Ylen kanavat netistä (läpivienti), antennikanavat Jellyfinin muuntamina.
 * Siksi suora TV toimii myös paikoissa, joissa on netti mutta ei antennia.
 *
 * - **Ylös/alas** ja kaukosäätimen **kanavanäppäimet** vaihtavat kanavaa (kun ohjaimet ovat piilossa).
 * - **Numerot** valitsevat kanavan numerolla (1,3 s tauon jälkeen).
 * - **OK** avaa ohjaimet (tauko, ääniraita, tekstitys) ja kanavatiedot.
 * - Antennikanavan lähetys suljetaan heti, kun kanava vaihtuu tai katselu loppuu (viritin vapautuu).
 * - beta.20: sama, kun sovellus siirtyy taustalle (Home, television sammutus). Palattaessa kanava
 *   avataan uudelleen. Uusi lähetys avataan vasta, kun edellisen sulku on mennyt perille: saman
 *   kanavan lähetystunnus on Jellyfinissä sama, joten myöhästynyt sulku katkaisisi uuden lähetyksen.
 * - beta.22 (päätös 1.11.2026): **◀** (ohjaimet piilossa) tai kaukosäätimen **opas-näppäin** avaa
 *   ohjelmaoppaan katselun päälle; OK käynnissä olevan ohjelman kohdalla vaihtaa kanavaa.
 *   Kanavatiedoissa logo ja kolme seuraavaa ohjelmaa.
 */
@OptIn(UnstableApi::class)
@Composable
fun KanavaRuutu(r: Ruutu.Kanava) {
    val api = LocalApi.current
    val nav = LocalNav.current
    val context = LocalContext.current
    val elinkaari = LocalLifecycleOwner.current.lifecycle
    var indeksi by remember(r) { mutableIntStateOf(r.indeksi.coerceIn(0, maxOf(0, r.kanavat.lastIndex))) }
    // Kasvaa, kun sovellukseen palataan taustalta: sama kanava avataan uudelleen.
    var avausKerta by remember(r) { mutableIntStateOf(0) }
    // Lähetysten sulkupyynnöt matkalla; uusi avaus odottaa niitä.
    val sulut = remember(r) { mutableListOf<Job>() }
    // Toistossa olevan kanavan pysäytys taustalle siirryttäessä (asettaa soitinosa).
    val pysaytys = remember(r) { arrayOfNulls<() -> Unit>(1) }
    val kanava = r.kanavat.getOrNull(indeksi) ?: run {
        nav.takaisin()
        return
    }
    var pb by remember(kanava, avausKerta) { mutableStateOf<JSONObject?>(null) }
    var virhe by remember(kanava, avausKerta) { mutableStateOf<String?>(null) }
    var virheKoodi by remember(kanava, avausKerta) { mutableStateOf<String?>(null) }
    var ohjelma by remember(kanava) { mutableStateOf<JSONObject?>(null) }
    var tulevat by remember(kanava) { mutableStateOf<List<JSONObject>>(emptyList()) }
    // beta.22: ohjelmaopas katselun päällä.
    var opas by remember(r) { mutableStateOf<OpasTila?>(null) }
    var tiedotAuki by remember { mutableStateOf(0L) }
    var numero by remember { mutableStateOf("") }
    // Näytön tasolla (ei kanavakohtainen), jotta näppäinkäsittelijä näkee aina saman tilan.
    var avoin by remember(r) { mutableStateOf<AvoinSuora?>(null) }

    fun vaihda(uusi: Int) {
        if (r.kanavat.isEmpty()) return
        indeksi = Math.floorMod(uusi, r.kanavat.size)
        tiedotAuki = System.currentTimeMillis()
    }

    LaunchedEffect(kanava, avausKerta) {
        // Takaisin palaa viimeksi katsotun kanavan riville, vaikka kanava vaihtui katsellessa.
        nav.suoranRivi = kanava.id
        if (api.kioski) KioskiMuisti.rivi = indeksi
        tiedotAuki = System.currentTimeMillis()
        withTimeoutOrNull(2_000) { sulut.toList().joinAll() }
        sulut.removeAll { it.isCompleted }
        val tulos = try {
            api.livePlay(kanava.id)
        } catch (e: ApiException) {
            virheKoodi = "${e.status} ${e.code}"
            Diagnostiikka.kirjaa("suora", "kanavan ${kanava.numero ?: kanava.id} avaus epäonnistui: ${e.status} ${e.code}")
            virhe = when {
                e.code == "engine_unavailable" -> Teksti.moottoriAlhaalla
                // TV beta.44 (P-KIOSKI4): kioskien yhteiset antennikanavat käytössä.
                e.status == 429 -> Teksti.kioskiVirittimet
                else -> Teksti.virhe
            }
            null
        } catch (e: Exception) {
            virheKoodi = e.javaClass.simpleName
            Diagnostiikka.kirjaa("suora", "kanavan avaus epäonnistui: ${e.javaClass.simpleName}")
            virhe = Teksti.pariVirhe
            null
        }
        if (tulos != null && !elinkaari.currentState.isAtLeast(Lifecycle.State.STARTED)) {
            // Avaus valmistui vasta taustalla (OK ja heti Home): lähetys kiinni, palattaessa uusi avaus.
            sulut += CoroutineScope(Dispatchers.IO).launch(NonCancellable) { api.liveStop(tulos) }
            return@LaunchedEffect
        }
        pb = tulos
    }
    // Nykyinen ja seuraava ohjelma kanavatietoihin (minuutin välein).
    LaunchedEffect(kanava) {
        while (true) {
            runCatching {
                val c = api.liveChannels().objects().firstOrNull { it.optString("id") == kanava.id }
                ohjelma = c?.optJSONObject("now")
                tulevat = c?.optJSONArray("upcoming")?.objects()?.take(3) ?: emptyList()
            }
            delay(60_000)
        }
    }
    // Numeronäppäily: kanava avataan tauon jälkeen.
    LaunchedEffect(numero) {
        if (numero.isEmpty()) return@LaunchedEffect
        delay(NUMERO_ODOTUS_MS)
        val i = r.kanavat.indexOfFirst { it.numero == numero }
        if (i >= 0) vaihda(i)
        numero = ""
    }

    var nakyma by remember { mutableStateOf<PlayerView?>(null) }
    DisposableEffect(r) {
        val kasittelija: (KeyEvent) -> Boolean = handler@{ e ->
            if (avoin != null) return@handler false
            opas?.let { o ->
                if (e.keyCode == KeyEvent.KEYCODE_GUIDE) {
                    if (e.action == KeyEvent.ACTION_DOWN) opas = null
                    return@handler true
                }
                return@handler o.nappain(e) { i, ohj ->
                    val nyt = Instant.now()
                    when {
                        ohj == null || ohj.kaynnissa(nyt) -> {
                            if (i != indeksi) vaihda(i) else tiedotAuki = System.currentTimeMillis()
                            opas = null
                        }
                        ohj.alku.isAfter(nyt) -> o.kerro(Teksti.alkaaKlo(klo(ohj.alku)))
                        else -> o.kerro(Teksti.paattynyt)
                    }
                }
            }
            if (e.action != KeyEvent.ACTION_DOWN) return@handler false
            val ohjaimet = nakyma?.isControllerFullyVisible == true
            when (e.keyCode) {
                KeyEvent.KEYCODE_GUIDE -> { opas = OpasTila(r.kanavat, indeksi); true }
                KeyEvent.KEYCODE_DPAD_LEFT -> if (!ohjaimet) { opas = OpasTila(r.kanavat, indeksi); true } else false
                KeyEvent.KEYCODE_CHANNEL_UP -> { vaihda(indeksi - 1); true }
                KeyEvent.KEYCODE_CHANNEL_DOWN -> { vaihda(indeksi + 1); true }
                // Lista on numerojärjestyksessä: ylös = pienempi numero, kuten kanavalistassa.
                KeyEvent.KEYCODE_DPAD_UP -> if (!ohjaimet) { vaihda(indeksi - 1); true } else false
                KeyEvent.KEYCODE_DPAD_DOWN -> if (!ohjaimet) { vaihda(indeksi + 1); true } else false
                in KeyEvent.KEYCODE_0..KeyEvent.KEYCODE_9 -> {
                    if (numero.length < 3) numero += (e.keyCode - KeyEvent.KEYCODE_0).toString()
                    tiedotAuki = System.currentTimeMillis()
                    true
                }
                else -> false
            }
        }
        Nappaimet.kasittelija = kasittelija
        // Vain oma käsittelijä pois: edellinen tai seuraava näkymä (opas) on voinut jo asettaa omansa.
        onDispose { if (Nappaimet.kasittelija === kasittelija) Nappaimet.kasittelija = null }
    }
    BackHandler(enabled = opas != null) { opas = null }

    KunTaustalla(r, taustalle = { pysaytys[0]?.invoke() }, palattu = { avausKerta++ })

    val p = pb
    if (p == null) {
        Box(Modifier.fillMaxSize()) {
            Viesti(
                virhe ?: Teksti.ladataan,
                toiminto = virhe?.let { Teksti.yrita to { avausKerta++ } },
                toinen = virhe?.let {
                    Teksti.ilmoitaBugi to {
                        avoin = AvoinSuora(JSONObject().put("vaihe", "aloitus").put("kanava", kanava.numero ?: kanava.id)
                            .put("virhe", virheKoodi ?: JSONObject.NULL), Valinnat.eiAla)
                    }
                },
            )
            KanavaTiedot(kanava, ohjelma, tulevat, numero, null, tiedotAuki)
            opas?.let { OpasNakyma(it, peitto = true, vihje = Teksti.opasVihjePeitto) }
        }
        AvoinIkkuna(avoin, kanava) { avoin = null }
        return
    }

    val mittari = remember(p) { Toistomittari() }
    val player = remember(p) {
        val item = MediaItem.Builder()
            .setUri(Uri.parse(api.url(p.getString("url"))))
            .setMimeType(MimeTypes.APPLICATION_M3U8)
            .build()
        ExoPlayer.Builder(context)
            .setMediaSourceFactory(DefaultMediaSourceFactory(OkHttpDataSource.Factory(api.http)))
            .build()
            .apply {
                addAnalyticsListener(mittari)
                setMediaItem(item)
                playWhenReady = true
                prepare()
            }
    }
    var vihje by remember(p) { mutableStateOf<IntOffset?>(null) }
    val suljettu = remember(p) { booleanArrayOf(false) }

    /** Antennikanava: Jellyfinin lähetys kiinni kerran, jotta viritin vapautuu. */
    fun sulje() {
        if (suljettu[0]) return
        suljettu[0] = true
        sulut += CoroutineScope(Dispatchers.IO).launch(NonCancellable) { api.liveStop(p) }
    }

    DisposableEffect(player) {
        val kuuntelija = object : Player.Listener {
            override fun onPlayerError(error: PlaybackException) {
                if (error.errorCode == PlaybackException.ERROR_CODE_BEHIND_LIVE_WINDOW) {
                    // Suora lähetys karkasi puskurin ohi (esim. pitkä tauko): takaisin reaaliaikaan.
                    player.seekToDefaultPosition()
                    player.prepare()
                    return
                }
                Diagnostiikka.kirjaa("suora", "toistovirhe ${error.errorCodeName} kanavalla ${kanava.numero ?: kanava.id}")
                virheKoodi = error.errorCodeName
                virhe = Teksti.virhe
            }
        }
        player.addListener(kuuntelija)
        pysaytys[0] = {
            // Haku ja ääni loppuvat heti; soitin vapautetaan, kun kanava avataan uudelleen.
            player.stop()
            sulje()
            Diagnostiikka.kirjaa("suora", "taustalle: kanavan ${kanava.numero ?: kanava.id} toisto pysäytetty")
        }
        onDispose {
            pysaytys[0] = null
            player.removeListener(kuuntelija)
            player.removeAnalyticsListener(mittari)
            player.release()
            sulje()
        }
    }

    fun avaaIlmoitus(alku: Valinta? = null) {
        val snap = mittari.json(player, p).put("kanava", kanava.numero ?: kanava.id).put("tapa", p.optString("mode"))
        player.pause()
        vihje = null
        avoin = AvoinSuora(snap, alku)
    }

    Box(Modifier.fillMaxSize()) {
        // Uusi soitinnäkymä jokaiselle kanavalle: näkymän kuuntelijat viittaavat tämän kanavan soittimeen.
        key(p) {
        AndroidView(
            factory = { ctx ->
                PlayerView(ctx).apply {
                    layoutParams = ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT)
                    useController = true
                    setShowSubtitleButton(true)
                    controllerShowTimeoutMs = 4000
                    keepScreenOn = true
                    setControllerVisibilityListener(PlayerView.ControllerVisibilityListener { v ->
                        if (v == View.VISIBLE) {
                            tiedotAuki = System.currentTimeMillis()
                        } else {
                            vihje = null
                            post { if (avoin == null && virhe == null && !hasFocus()) requestFocus() }
                        }
                    })
                    lisaaVikaNappi(this, { avaaIlmoitus() }) { paalla, kohta -> vihje = if (paalla) kohta else null }
                    nakyma = this
                    addOnAttachStateChangeListener(object : View.OnAttachStateChangeListener {
                        override fun onViewAttachedToWindow(v: View) {
                            v.post { if (avoin == null && !v.hasFocus()) v.requestFocus() }
                        }

                        override fun onViewDetachedFromWindow(v: View) {}
                    })
                }
            },
            update = { it.player = player },
            modifier = Modifier.fillMaxSize(),
        )
        }
        KanavaTiedot(kanava, ohjelma, tulevat, numero, if (p.optBoolean("fallback")) Teksti.antennista else null, tiedotAuki)
        vihje?.let { Vihje(Teksti.ilmoitaBugi, it) }
        virhe?.let {
            Box(Modifier.fillMaxSize().background(Color(0xCC060A14))) {
                Viesti(it, toiminto = Teksti.yrita to { avausKerta++ }, toinen = Teksti.ilmoitaBugi to { avaaIlmoitus(Valinnat.eiAla) })
            }
        }
        opas?.let { OpasNakyma(it, peitto = true, vihje = Teksti.opasVihjePeitto) }
    }
    AvoinIkkuna(avoin, kanava) {
        avoin = null
        nakyma?.showController()
    }
}

@Composable
private fun AvoinIkkuna(avoin: AvoinSuora?, kanava: KanavaTieto, onSulje: () -> Unit) {
    avoin?.let { a ->
        Vikailmoitus(
            valinnat = Valinnat.suora,
            lahde = "suora",
            sivu = SIVU,
            kohdeId = kanava.id,
            soitin = a.soitin,
            alku = a.alku,
            onSulje = onSulje,
        )
    }
}

/**
 * Kanavatiedot ruudun alareunassa: numero, logo, nimi, nykyinen ohjelma aikoineen ja edistyminen,
 * tulevat ohjelmat (beta.22: kolme). Näkyy viisi sekuntia avattaessa, kanavaa vaihdettaessa ja
 * ohjainten tullessa näkyviin. Numeronäppäily näkyy oikeassa yläkulmassa.
 */
@Composable
private fun KanavaTiedot(kanava: KanavaTieto, ohjelma: JSONObject?, tulevat: List<JSONObject>, numero: String, huomio: String?, avattu: Long) {
    var nakyy by remember { mutableStateOf(true) }
    LaunchedEffect(avattu) {
        nakyy = true
        delay(TIEDOT_MS)
        nakyy = false
    }
    if (numero.isNotEmpty()) {
        Box(Modifier.fillMaxSize().padding(36.dp), contentAlignment = Alignment.TopEnd) {
            Text(
                numero,
                color = Vari.aurinko,
                style = MaterialTheme.typography.displaySmall,
                modifier = Modifier.background(Color(0xE60C0F14), RoundedCornerShape(10.dp)).padding(horizontal = 20.dp, vertical = 8.dp),
            )
        }
    }
    if (!nakyy) return
    Box(Modifier.fillMaxSize().padding(start = 48.dp, end = 48.dp, bottom = 120.dp), contentAlignment = Alignment.BottomStart) {
        Row(
            Modifier
                .fillMaxWidth(0.88f)
                .background(Color(0xE60C0F14), RoundedCornerShape(14.dp))
                .padding(horizontal = 24.dp, vertical = 18.dp),
            horizontalArrangement = Arrangement.spacedBy(22.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(kanava.numero ?: "", color = Vari.aurinko, style = MaterialTheme.typography.displaySmall)
            if (kanava.logo != null) KanavaLogo(kanava.logo, kanava.nimi, Modifier.size(width = 128.dp, height = 72.dp))
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Text(kanava.nimi, color = Vari.kuura, style = MaterialTheme.typography.labelLarge)
                if (ohjelma != null) {
                    Text(ohjelma.optString("name"), color = Vari.lumi, style = MaterialTheme.typography.titleLarge, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                        Text("${klo(hetki(ohjelma.str("start")))}–${klo(hetki(ohjelma.str("end")))}", color = Vari.kuura, style = MaterialTheme.typography.bodySmall)
                        kulunut(ohjelma, Instant.now())?.let { osuus ->
                            Box(Modifier.width(220.dp).height(4.dp).background(Color(0x33FFFFFF))) {
                                Box(Modifier.fillMaxWidth(osuus).fillMaxHeight().background(Vari.aurinko))
                            }
                        }
                    }
                } else {
                    Text(Teksti.ohjelmatonta, color = Vari.kuura, style = MaterialTheme.typography.bodyMedium)
                }
                huomio?.let { Text(it, color = Vari.aurinko, style = MaterialTheme.typography.bodySmall) }
                Text(Teksti.kanavaVaihto, color = Color(0x99B7B0A2), style = MaterialTheme.typography.labelSmall)
            }
            if (tulevat.isNotEmpty()) {
                Column(Modifier.width(320.dp), verticalArrangement = Arrangement.spacedBy(3.dp)) {
                    Text(Teksti.tulossa, color = Vari.aurinko, style = MaterialTheme.typography.labelMedium)
                    tulevat.forEach { t ->
                        Text(
                            Teksti.seuraavaksiKlo(klo(hetki(t.str("start"))), t.optString("name")),
                            color = Vari.kuura,
                            style = MaterialTheme.typography.bodySmall,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
            }
        }
    }
}
