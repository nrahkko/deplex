package io.github.nrahkko.deplex.tv.ui

import androidx.compose.runtime.rememberCoroutineScope
import kotlinx.coroutines.launch
import android.view.KeyEvent
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.tv.material3.MaterialTheme
import androidx.tv.material3.Text
import coil.compose.AsyncImage
import io.github.nrahkko.deplex.tv.Nappaimet
import kotlinx.coroutines.delay
import org.json.JSONObject
import java.time.Duration
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.time.temporal.ChronoUnit
import java.util.Locale

/** Logolaatan pohja: sama kuin kuvissa (`livetv/logot/`), joten laatta jatkuu saumatta. */
val LOGOPOHJA = Color(0xFFF3F1EC)

/**
 * beta.22 (päätös 1.11.2026): kanavan logo vaalealla laatalla. Ilman logoa kanavan nimi
 * tummalla pohjalla kuten ennen.
 */
@Composable
fun KanavaLogo(logo: String?, nimi: String, modifier: Modifier = Modifier, leveys: Int = 240) {
    val api = LocalApi.current
    val kuvat = LocalKuvat.current
    if (logo != null) {
        Box(modifier.background(LOGOPOHJA, RoundedCornerShape(8.dp)).clip(RoundedCornerShape(8.dp)), contentAlignment = Alignment.Center) {
            AsyncImage(
                model = api.url(koko(logo, leveys)),
                imageLoader = kuvat,
                contentDescription = nimi,
                contentScale = ContentScale.Fit,
                modifier = Modifier.fillMaxSize(),
            )
        }
    } else {
        Box(modifier.background(Vari.yo, RoundedCornerShape(8.dp)).padding(4.dp), contentAlignment = Alignment.Center) {
            Text(nimi, color = Vari.kuura, maxLines = 2, style = MaterialTheme.typography.bodySmall, overflow = TextOverflow.Ellipsis)
        }
    }
}

/** Ohjelma oppaassa. */
data class Ohjelma(val id: String, val nimi: String, val alku: Instant, val loppu: Instant, val json: JSONObject) {
    fun kaynnissa(nyt: Instant = Instant.now()) = !alku.isAfter(nyt) && loppu.isAfter(nyt)
}

internal fun JSONObject.ohjelma(): Ohjelma? {
    val alku = hetki(str("start")) ?: return null
    val loppu = hetki(str("end")) ?: return null
    if (!loppu.isAfter(alku)) return null
    return Ohjelma(optString("id"), optString("name"), alku, loppu, this)
}


/** Näkyvä aikaikkuna minuutteina ja oppaan haun pituus tunteina. */
private const val IKKUNA_MIN = 150L
private const val HAKU_H = 12L
/** Ydin antaa oppaan enintään 8 vuorokautta eteenpäin. */
private val ENINTAAN: Duration = Duration.ofDays(8).minusHours(1)

private fun puoliTuntia(i: Instant): Instant {
    val m = i.truncatedTo(ChronoUnit.MINUTES)
    val z = m.atZone(ZoneId.systemDefault())
    return m.minus(Duration.ofMinutes((z.minute % 30).toLong()))
}

/**
 * Oppaan tila: valittu rivi (kanava) ja valittu hetki. Ohjelmasta toiseen siirrytään
 * vasemmalle/oikealle, kanavasta toiseen ylös/alas. Fokus pidetään itse (ei Composen
 * fokusjärjestelmää): ruudukossa on satoja soluja eri leveyksillä, ja television
 * kaukosäätimellä liike pitää olla ennustettava.
 */
class OpasTila(val kanavat: List<KanavaTieto>, alkuRivi: Int) {
    private val alku0 = puoliTuntia(Instant.now()).minus(Duration.ofMinutes(30))
    val alin: Instant get() = alku0
    var ohjelmat by mutableStateOf<Map<String, List<Ohjelma>>>(emptyMap())
        private set
    var ladattuLoppu by mutableStateOf(alku0)
        private set
    var rivi by mutableIntStateOf(alkuRivi.coerceIn(0, maxOf(0, kanavat.lastIndex)))
        private set
    var kohta by mutableStateOf(Instant.now())
        private set
    var ikkunaAlku by mutableStateOf(puoliTuntia(Instant.now()))
        private set
    var virhe by mutableStateOf(false)
    /** Kasvaa, kun valinta muuttuu (ilmoitus "alkaa klo" näkyy hetken). */
    var huomio by mutableStateOf<String?>(null)
    var huomioAika by mutableLongStateOf(0L)

    val ikkunaLoppu: Instant get() = ikkunaAlku.plus(Duration.ofMinutes(IKKUNA_MIN))

    fun lisaa(json: JSONObject, loppu: Instant) {
        val uudet = json.optJSONArray("programs")?.objects()?.mapNotNull { it.ohjelma() } ?: emptyList()
        val kaikki = HashMap<String, MutableMap<String, Ohjelma>>()
        ohjelmat.forEach { (k, l) -> kaikki[k] = l.associateByTo(LinkedHashMap()) { it.id } }
        uudet.forEach { o -> kaikki.getOrPut(o.json.optString("channelId")) { LinkedHashMap() }[o.id] = o }
        ohjelmat = kaikki.mapValues { (_, m) -> m.values.sortedBy { it.alku } }
        if (loppu.isAfter(ladattuLoppu)) ladattuLoppu = loppu
    }

    /** Seuraavan haun alku, jos näkyvä ikkuna lähestyy ladatun loppua. */
    fun tarvitaanLisaa(): Instant? {
        val raja = Instant.now().plus(ENINTAAN)
        if (!ladattuLoppu.isBefore(raja)) return null
        return if (ikkunaLoppu.plus(Duration.ofHours(1)).isAfter(ladattuLoppu)) ladattuLoppu else null
    }

    fun ohjelmatRivilla(r: Int): List<Ohjelma> = kanavat.getOrNull(r)?.let { ohjelmat[it.id] } ?: emptyList()

    fun valittu(): Ohjelma? = ohjelmatRivilla(rivi).firstOrNull { !it.alku.isAfter(kohta) && it.loppu.isAfter(kohta) }

    private fun asetaKohta(k: Instant) {
        val raja = Instant.now().plus(ENINTAAN)
        kohta = when {
            k.isBefore(alin) -> alin
            k.isAfter(raja) -> raja
            else -> k
        }
        if (kohta.isBefore(ikkunaAlku)) ikkunaAlku = maxOf(alin, puoliTuntia(kohta))
        if (!kohta.isBefore(ikkunaLoppu.minus(Duration.ofMinutes(30)))) {
            ikkunaAlku = maxOf(alin, puoliTuntia(kohta).minus(Duration.ofMinutes(30)))
        }
        huomio = null
    }

    fun ylos() { if (rivi > 0) rivi-- ; huomio = null }
    fun alas() { if (rivi < kanavat.lastIndex) rivi++ ; huomio = null }
    fun sivuYlos() { rivi = maxOf(0, rivi - 6); huomio = null }
    fun sivuAlas() { rivi = minOf(kanavat.lastIndex, rivi + 6); huomio = null }

    fun vasen() {
        val l = ohjelmatRivilla(rivi)
        val v = valittu()
        val ed = if (v != null) l.lastOrNull { !it.loppu.isAfter(v.alku) } else l.lastOrNull { it.alku.isBefore(kohta) }
        asetaKohta(
            when {
                ed != null && ed.loppu.isAfter(alin) -> maxOf(ed.alku, alin)
                v != null -> v.alku.minus(Duration.ofMinutes(30))
                else -> kohta.minus(Duration.ofMinutes(30))
            },
        )
    }

    fun oikea() {
        val l = ohjelmatRivilla(rivi)
        val v = valittu()
        val raja = v?.loppu ?: kohta.plusMillis(1)
        val seur = l.firstOrNull { !it.alku.isBefore(raja) }
        asetaKohta(seur?.alku ?: (v?.loppu ?: kohta.plus(Duration.ofMinutes(30))))
    }

    /** Takaisin nykyhetkeen samalla rivillä. */
    fun nyt() = asetaKohta(Instant.now())

    /** 0.44.0: ohjelman ajastus muuttui (timerId tai null): merkki ruudukkoon ja tietoihin. */
    fun merkitse(o: Ohjelma, timerId: String?) {
        o.json.put("timerId", timerId ?: JSONObject.NULL)
        ohjelmat = HashMap(ohjelmat)
    }

    fun kerro(teksti: String) {
        huomio = teksti
        huomioAika = System.currentTimeMillis()
    }

    /**
     * Näppäin oppaassa. `valitse` saa rivin ja valitun ohjelman (OK). Palauttaa true, jos
     * näppäin käsiteltiin. Takaisin-näppäintä ei käsitellä (näkymä sulkee oppaan).
     */
    fun nappain(e: KeyEvent, valitse: (Int, Ohjelma?) -> Unit): Boolean {
        if (e.action != KeyEvent.ACTION_DOWN) {
            return e.keyCode in listOf(
                KeyEvent.KEYCODE_DPAD_UP, KeyEvent.KEYCODE_DPAD_DOWN, KeyEvent.KEYCODE_DPAD_LEFT, KeyEvent.KEYCODE_DPAD_RIGHT,
                KeyEvent.KEYCODE_DPAD_CENTER, KeyEvent.KEYCODE_ENTER, KeyEvent.KEYCODE_NUMPAD_ENTER,
            )
        }
        when (e.keyCode) {
            KeyEvent.KEYCODE_DPAD_UP -> ylos()
            KeyEvent.KEYCODE_DPAD_DOWN -> alas()
            KeyEvent.KEYCODE_CHANNEL_UP, KeyEvent.KEYCODE_PAGE_UP -> sivuYlos()
            KeyEvent.KEYCODE_CHANNEL_DOWN, KeyEvent.KEYCODE_PAGE_DOWN -> sivuAlas()
            KeyEvent.KEYCODE_DPAD_LEFT, KeyEvent.KEYCODE_MEDIA_REWIND -> vasen()
            KeyEvent.KEYCODE_DPAD_RIGHT, KeyEvent.KEYCODE_MEDIA_FAST_FORWARD -> oikea()
            KeyEvent.KEYCODE_DPAD_CENTER, KeyEvent.KEYCODE_ENTER, KeyEvent.KEYCODE_NUMPAD_ENTER -> {
                if (e.repeatCount == 0) valitse(rivi, valittu())
            }
            else -> return false
        }
        return true
    }
}

/**
 * Opasruudukko: valitun ohjelman tiedot ylhäällä, aikajana ja kanavarivit. Käytetään
 * sekä omana näkymänä (Suora TV → Opas) että katselun päällä (◀ tai kaukosäätimen
 * opas-näppäin). `peitto` = katselun päällä: tausta läpikuultava.
 */
@Composable
fun OpasNakyma(tila: OpasTila, peitto: Boolean, vihje: String) {
    val api = LocalApi.current
    // Haku: ensimmäinen 12 tuntia ja lisää, kun ikkuna lähestyy ladatun loppua.
    LaunchedEffect(tila, tila.ikkunaAlku) {
        val alku = if (tila.ohjelmat.isEmpty()) tila.alin else tila.tarvitaanLisaa() ?: return@LaunchedEffect
        try {
            val json = api.liveGuide(alku.toString(), HAKU_H.toInt())
            tila.lisaa(json, alku.plus(Duration.ofHours(HAKU_H)))
            tila.virhe = false
        } catch (e: Exception) {
            if (tila.ohjelmat.isEmpty()) tila.virhe = true
        }
    }
    var nyt by remember { mutableStateOf(Instant.now()) }
    LaunchedEffect(tila) {
        while (true) {
            delay(30_000)
            nyt = Instant.now()
        }
    }
    LaunchedEffect(tila.huomioAika) {
        if (tila.huomio == null) return@LaunchedEffect
        delay(3_000)
        tila.huomio = null
    }

    val lista = rememberLazyListState()
    val ensimmainenMuu = tila.kanavat.indexOfFirst { it.muu }
    LaunchedEffect(tila.rivi) {
        val kohde = tila.rivi + if (ensimmainenMuu in 1..tila.rivi) 1 else 0
        lista.animateScrollToItem(maxOf(0, kohde - 2))
    }

    Column(
        Modifier
            .fillMaxSize()
            .background(if (peitto) Color(0xF00C0F14) else Vari.yo)
            .padding(start = 40.dp, end = 40.dp, top = 28.dp, bottom = 20.dp),
    ) {
        OhjelmanTiedot(tila, nyt, vihje)
        Spacer(Modifier.height(14.dp))
        BoxWithConstraints(Modifier.fillMaxSize()) {
            val kanavaLeveys = 190.dp
            val kaista = maxWidth - kanavaLeveys
            val dpMin = kaista / IKKUNA_MIN.toFloat()
            Column(Modifier.fillMaxSize()) {
                Aikajana(tila, kanavaLeveys, dpMin)
                if (tila.virhe) {
                    Text(Teksti.virhe, color = Vari.kuura, modifier = Modifier.padding(24.dp))
                }
                LazyColumn(Modifier.fillMaxSize(), state = lista) {
                    tila.kanavat.forEachIndexed { i, k ->
                        if (i == ensimmainenMuu && i > 0) {
                            item(key = "muut") {
                                Text(
                                    Teksti.muutKanavat,
                                    color = Vari.kuura,
                                    style = MaterialTheme.typography.labelLarge,
                                    modifier = Modifier.padding(top = 10.dp, bottom = 4.dp),
                                )
                            }
                        }
                        item(key = k.id) { OpasRivi(tila, i, k, kanavaLeveys, kaista, dpMin, nyt) }
                    }
                }
            }
        }
    }
}

@Composable
private fun OhjelmanTiedot(tila: OpasTila, nyt: Instant, vihje: String) {
    val k = tila.kanavat.getOrNull(tila.rivi)
    val o = tila.valittu()
    Row(Modifier.fillMaxWidth().height(132.dp), verticalAlignment = Alignment.Top) {
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(4.dp)) {
            Text(
                listOfNotNull(k?.numero, k?.nimi).joinToString("  "),
                color = Vari.aurinko,
                style = MaterialTheme.typography.labelLarge,
            )
            if (o != null) {
                Text(o.nimi, color = Vari.lumi, style = MaterialTheme.typography.headlineSmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
                val jakso = listOfNotNull(
                    o.json.str("episodeTitle"),
                    if (o.json.has("seasonNumber") && !o.json.isNull("seasonNumber") && o.json.has("episodeNumber") && !o.json.isNull("episodeNumber"))
                        Teksti.jaksoTunnus(o.json.optInt("seasonNumber"), o.json.optInt("episodeNumber")) else null,
                    o.json.str("officialRating"),
                ).joinToString(" · ")
                Text(
                    "${o.alku.atZone(ZoneId.systemDefault()).format(Teksti.paivaKlo)}–${klo(o.loppu)}" + if (jakso.isNotEmpty()) "  ·  $jakso" else "",
                    color = Vari.kuura,
                    style = MaterialTheme.typography.bodyMedium,
                    maxLines = 1,
                )
                o.json.str("overview")?.let {
                    Text(it, color = Vari.kuura, style = MaterialTheme.typography.bodySmall, maxLines = 2, overflow = TextOverflow.Ellipsis)
                }
            } else {
                Text(Teksti.ohjelmatonta, color = Vari.kuura, style = MaterialTheme.typography.titleMedium)
            }
        }
        Column(Modifier.width(300.dp).padding(start = 24.dp), horizontalAlignment = Alignment.End, verticalArrangement = Arrangement.spacedBy(6.dp)) {
            val tila2 = when {
                o == null -> null
                o.kaynnissa(nyt) -> Teksti.okKatso
                o.alku.isAfter(nyt) -> (if (o.json.str("timerId") != null) "● ${Teksti.tallennusAjastettu} · " else "") + Teksti.alkaaKlo(klo(o.alku))
                else -> Teksti.paattynyt
            }
            val ilmoitus = tila.huomio ?: tila2
            if (ilmoitus != null) Text(ilmoitus, color = Vari.aurinko, style = MaterialTheme.typography.titleSmall, textAlign = TextAlign.End)
            Text(vihje, color = Color(0x99B7B0A2), style = MaterialTheme.typography.labelSmall, textAlign = TextAlign.End)
        }
    }
}

@Composable
private fun Aikajana(tila: OpasTila, kanavaLeveys: Dp, dpMin: Dp) {
    Box(Modifier.fillMaxWidth().height(26.dp)) {
        var t = tila.ikkunaAlku
        while (t.isBefore(tila.ikkunaLoppu)) {
            val x = kanavaLeveys + dpMin * Duration.between(tila.ikkunaAlku, t).toMinutes().toFloat()
            Text(klo(t), color = Vari.kuura, style = MaterialTheme.typography.labelMedium, modifier = Modifier.offset(x = x + 4.dp))
            t = t.plus(Duration.ofMinutes(30))
        }
    }
}

@Composable
private fun OpasRivi(tila: OpasTila, i: Int, k: KanavaTieto, kanavaLeveys: Dp, kaista: Dp, dpMin: Dp, nyt: Instant) {
    val valittuRivi = i == tila.rivi
    val valittu = if (valittuRivi) tila.valittu() else null
    Row(Modifier.fillMaxWidth().height(64.dp).padding(vertical = 3.dp)) {
        Row(
            Modifier.width(kanavaLeveys).fillMaxHeight().padding(end = 10.dp)
                .background(if (valittuRivi) Vari.yo2 else Color.Transparent, RoundedCornerShape(8.dp))
                .padding(horizontal = 6.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(k.numero ?: "", color = Vari.aurinko, style = MaterialTheme.typography.titleSmall, modifier = Modifier.width(40.dp))
            KanavaLogo(k.logo, k.nimi, Modifier.size(width = 96.dp, height = 54.dp), leveys = 200)
        }
        Box(Modifier.width(kaista).fillMaxHeight().clip(RoundedCornerShape(4.dp))) {
            val alku = tila.ikkunaAlku
            val loppu = tila.ikkunaLoppu
            val nakyvat = tila.ohjelmatRivilla(i).filter { it.loppu.isAfter(alku) && it.alku.isBefore(loppu) }
            if (nakyvat.isEmpty()) {
                Box(
                    Modifier.fillMaxSize().padding(end = 2.dp)
                        .background(Vari.yo1, RoundedCornerShape(6.dp))
                        .then(if (valittuRivi) Modifier.border(2.dp, Vari.aurinko, RoundedCornerShape(6.dp)) else Modifier)
                        .padding(horizontal = 12.dp),
                    contentAlignment = Alignment.CenterStart,
                ) {
                    Text(Teksti.ohjelmatonta, color = Vari.kuura, style = MaterialTheme.typography.bodySmall)
                }
            }
            nakyvat.forEach { o ->
                val a = maxOf(o.alku, alku)
                val l = minOf(o.loppu, loppu)
                val x = dpMin * Duration.between(alku, a).toMinutes().toFloat()
                val w = dpMin * Duration.between(a, l).toMinutes().toFloat() - 3.dp
                if (w > 2.dp) {
                    val onValittu = valittu?.id == o.id
                    val kaynnissa = o.kaynnissa(nyt)
                    Box(
                        Modifier.offset(x = x).width(w).fillMaxHeight()
                            .background(
                                when {
                                    onValittu -> Vari.aurinko
                                    kaynnissa -> Vari.yo2
                                    else -> Vari.yo1
                                },
                                RoundedCornerShape(6.dp),
                            )
                            .padding(horizontal = 10.dp, vertical = 6.dp),
                    ) {
                        Column {
                            Text(
                                (if (o.json.str("timerId") != null) "● " else "") + o.nimi,
                                color = if (onValittu) Color(0xFF14110A) else if (!o.loppu.isAfter(nyt)) Vari.kuura else Vari.lumi,
                                style = MaterialTheme.typography.titleSmall,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                            if (w > 90.dp) {
                                Text(
                                    "${klo(o.alku)}–${klo(o.loppu)}",
                                    color = if (onValittu) Color(0xCC14110A) else Vari.kuura,
                                    style = MaterialTheme.typography.labelSmall,
                                    maxLines = 1,
                                )
                            }
                        }
                    }
                }
            }
            // Nyt-viiva.
            if (nyt.isAfter(alku) && nyt.isBefore(loppu)) {
                val x = dpMin * Duration.between(alku, nyt).toMinutes().toFloat()
                Box(Modifier.offset(x = x).width(2.dp).fillMaxHeight().background(Vari.puolukka))
            }
        }
    }
}

/**
 * beta.22: ohjelmaopas omana näkymänä (Suora TV → Ohjelmaopas). OK käynnissä olevan ohjelman
 * kohdalla avaa kanavan; tulevan ohjelman kohdalla kertoo alkamisajan.
 */
@Composable
fun OpasRuutu(r: Ruutu.Opas) {
    val nav = LocalNav.current
    val api = LocalApi.current
    val scope = rememberCoroutineScope()
    val tila = remember(r) { OpasTila(r.kanavat, r.rivi) }
    // 0.44.0: tulevan ohjelman tallennus. Ensimmäinen OK kertoo, toinen OK kuuden sekunnin sisällä ajastaa tai peruu.
    var hallinta by remember { mutableStateOf(false) }
    var varmistus by remember { mutableStateOf<String?>(null) }
    var varmistusAika by remember { mutableLongStateOf(0L) }
    LaunchedEffect(Unit) { hallinta = runCatching { api.liveCanManage() }.getOrDefault(false) }
    DisposableEffect(tila) {
        val kasittelija: (KeyEvent) -> Boolean = { e ->
            tila.nappain(e) { i, o ->
                val nyt = Instant.now()
                when {
                    o == null || o.kaynnissa(nyt) -> {
                        r.rivi = i
                        nav.mene(Ruutu.Kanava(r.kanavat, i))
                    }
                    o.alku.isAfter(nyt) -> {
                        val ajastettu = o.json.str("timerId")
                        val hetkiNyt = System.currentTimeMillis()
                        if (!hallinta) {
                            tila.kerro(Teksti.alkaaKlo(klo(o.alku)))
                        } else if (varmistus == o.id && hetkiNyt - varmistusAika < 6_000) {
                            varmistus = null
                            val kanava = r.kanavat.getOrNull(i)?.id ?: ""
                            scope.launch {
                                try {
                                    if (ajastettu != null) {
                                        api.deleteTimer(ajastettu)
                                        tila.merkitse(o, null)
                                        tila.kerro(Teksti.tallennusPeruttu)
                                    } else {
                                        val vastaus = api.createTimer(o.id, kanava)
                                        tila.merkitse(o, vastaus.str("timerId") ?: "ajastettu")
                                        tila.kerro(Teksti.tallennusAjastettu)
                                    }
                                } catch (e: Exception) {
                                    tila.kerro(Teksti.tallennusEiOnnistunut)
                                }
                            }
                        } else {
                            varmistus = o.id
                            varmistusAika = hetkiNyt
                            tila.kerro(if (ajastettu != null) Teksti.peruTallennusOk else Teksti.tallennaOk(klo(o.alku)))
                        }
                    }
                    else -> tila.kerro(Teksti.paattynyt)
                }
            }
        }
        Nappaimet.kasittelija = kasittelija
        // Vain oma käsittelijä pois: seuraava näkymä on voinut jo asettaa omansa.
        onDispose { if (Nappaimet.kasittelija === kasittelija) Nappaimet.kasittelija = null }
    }
    OpasNakyma(tila, peitto = false, vihje = if (hallinta) Teksti.opasVihjeTallennus else Teksti.opasVihje)
}
