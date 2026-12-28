package io.github.nrahkko.deplex.tv.ui

import android.os.SystemClock
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import coil.ImageLoader
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import io.github.nrahkko.deplex.tv.data.Api
import io.github.nrahkko.deplex.tv.data.ApiException
import io.github.nrahkko.deplex.tv.data.Diagnostiikka
import io.github.nrahkko.deplex.tv.data.Paivitys
import io.github.nrahkko.deplex.tv.Nappaimet
import kotlinx.coroutines.launch
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.withContext
import org.json.JSONObject

/** Näkymät. Pino: Takaisin-painike palaa edelliseen. */
sealed interface Ruutu {
    data object Kaynnistys : Ruutu
    /** Palvelimen osoite (julkinen versio ilman kiinteää osoitetta). */
    data object Palvelin : Ruutu
    data object Pariliitos : Ruutu
    /** TV beta.44: kioskin Kirjaudu → koodi, jolla toinen käyttäjä kirjautuu tähän televisioon vieraana. */
    data object Kirjaudu : Ruutu
    /** TV beta.44: kioskinäkymä (vain suoran TV:n opas ja kanavat, kieli ja Kirjaudu). */
    data object Kioski : Ruutu
    data object Profiilit : Ruutu
    data object Koti : Ruutu
    data class Kirjasto(val id: String, val nimi: String, val tyyppi: String?) : Ruutu
    data class Kohde(val id: String) : Ruutu
    data object Haku : Ruutu
    /**
     * `jatko` (beta.17): montako jaksoa on peräkkäin alkanut itsestään laskurin loputtua.
     * `eta` (beta.21): puhelimesta pyydetty toisto pyytäjän profiililla.
     * `aani` (TV beta.43): käyttäjän valitsema ääniraita (Jellyfinin indeksi); null = ytimen valinta.
     * `teksti` (0.44.0): katsojan valitsema tekstitys (-1 = ei tekstitystä); null = profiilin oletus.
     * `aaniKieli`, `tekstiKieli` (0.44.0): sarjan tai kauden valinta kielenä, ratkaistaan jaksokohtaisesti.
     * `laatu` (0.44.0): laadun laskun jälkeinen taso, null = automaattinen; `laatuLaski` ilmoitetaan ruudulla ja palvelimelle.
     * `kerta` (0.44.0): monesko avaus samalle katselulle (raidan vaihto, laadun lasku, uusi yritys); alkuteema vain ensimmäisellä.
     * `raidatPalvelimella` (0.44.0): soittimesta ei löytynyt haluttua ääni- tai tekstitysraitaa, joten palvelin tekee sen.
     * `muunna` (0.44.0): televisio ei osannut tiedostoa sellaisenaan, joten palvelin muuntaa sen.
     * `valmis` (0.44.0): palvelimen toistovastaus, jos se on jo pyydetty.
     */
    data class Toisto(
        val id: String,
        val alkuTicks: Long,
        val jatko: Int = 0,
        val eta: Etatoisto? = null,
        val aani: Int? = null,
        val teksti: Int? = null,
        val aaniKieli: String? = null,
        val tekstiKieli: String? = null,
        val laatu: String? = null,
        val laatuLaski: Laatu.Lasku? = null,
        val kerta: Int = 0,
        val raidatPalvelimella: Boolean = false,
        val muunna: Boolean = false,
        val valmis: JSONObject? = null,
    ) : Ruutu
    data object Asetukset : Ruutu
    /** beta.19: suora TV (kanavalista) ja kanavan toisto; ylös/alas vaihtaa kanavaa listan järjestyksessä. */
    data object SuoraTv : Ruutu
    /** 0.44.0: tallenteet ja ajastetut tallennukset. */
    data object Tallenteet : Ruutu
    data class Kanava(val kanavat: List<KanavaTieto>, val indeksi: Int) : Ruutu
    /** beta.22: ohjelmaopas omana näkymänä. `rivi` muistaa valitun kanavan, kun kanavalta palataan. */
    class Opas(val kanavat: List<KanavaTieto>) : Ruutu {
        var rivi: Int = 0
    }
}

/** Etätoisto (beta.21): ytimen komento `toista`. */
data class Etatoisto(
    val id: String,
    val tunniste: String,
    val pyytaja: String,
    val nimi: String,
    val audioIndex: Int?,
    val subtitleIndex: Int?,
)

/** TV beta.52 (ydin 1.7): kaukosäätimen komento puhelimesta käynnissä olevalle etätoistolle. */
data class Ohjaus(val id: String, val toiminto: String, val kohta: Double?, val indeksi: Int?)

/** Komennot komentokanavasta soittimelle (ToistoRuutu kuuntelee oman etätoistonsa komentoja). */
object Kaukosaadin {
    val komennot = kotlinx.coroutines.flow.MutableSharedFlow<Ohjaus>(extraBufferCapacity = 8)
}

/** Kanava toistonäkymää varten: tunniste, numero, nimi, logo (beta.22) ja kuuluuko muihin kanaviin (numero 100–). */
data class KanavaTieto(val id: String, val numero: String?, val nimi: String, val logo: String? = null, val muu: Boolean = false)

class Navigaattori {
    /** 0.44.0: sivupalkin kirjastot ja suoran TV:n oikeus; haetaan Kodissa, tyhjenee profiilin vaihtuessa. */
    var valikko by mutableStateOf<Valikko?>(null)
    /** 0.44.0: kirjastojen valinnat ja paikka ruudukossa, kunnes profiili vaihtuu tai sovellus käynnistyy uudelleen. */
    val kirjastot = mutableMapOf<String, KirjastoTila>()
    /** 0.44.0: elokuvien ja sarjojen sivujen valinnat ja paikka, jotta soittimesta palataan samaan kohtaan. */
    val kohteet = mutableMapOf<String, KohdeTila>()
    /** 0.44.0: Kodin rivien paikka ja kortti, josta lähdettiin. */
    var koti = KotiPaikka()
    var haku = HakuTila()
    /** 0.44.0: suoran TV:n rivi, johon palataan: kanavan tunniste, "opas" tai "tallenteet"; null = ensimmäinen kanava. */
    var suoranRivi: String? = null
    val pino = mutableStateListOf<Ruutu>(Ruutu.Kaynnistys)
    val nyt: Ruutu get() = pino.last()
    fun mene(r: Ruutu) {
        pino.add(r)
    }
    fun takaisin(): Boolean {
        if (pino.size <= 1) return false
        pino.removeAt(pino.lastIndex)
        return true
    }
    fun vain(r: Ruutu) {
        // Muu kuin paluu Kotiin (esim. etätoiston jälkeen) = profiili tai istunto voi vaihtua.
        if (r != Ruutu.Koti) {
            valikko = null
            kirjastot.clear()
            kohteet.clear()
            koti = KotiPaikka()
            haku = HakuTila()
            suoranRivi = null
        }
        pino.clear()
        pino.add(r)
    }
    /** Korvaa nykyisen näkymän (esim. elokuvan toinen versio): Takaisin palaa edelliseen. */
    fun korvaa(r: Ruutu) {
        if (pino.isEmpty()) pino.add(r) else pino[pino.lastIndex] = r
    }
}

val LocalApi = staticCompositionLocalOf<Api> { error("Api puuttuu") }
val LocalNav = staticCompositionLocalOf<Navigaattori> { error("Navigaattori puuttuu") }
val LocalKuvat = staticCompositionLocalOf<ImageLoader> { error("ImageLoader puuttuu") }

@Composable
fun MediaTvApp(api: Api) {
    val nav = remember { Navigaattori() }
    val context = LocalContext.current
    val kuvat = remember { ImageLoader.Builder(context).okHttpClient(api.http).crossfade(true).build() }

    DisposableEffect(api) {
        api.onUnauthorized = { nav.vain(Ruutu.Pariliitos) }
        // TV beta.47: puhelimesta aloitettu toisto ei katkea, vaikka television omalta istunnolta puuttuisi
        // profiili (etätoisto toimii lähettäjän profiililla); Takaisin palaa toiston jälkeen alla olevaan näkymään.
        api.onProfileLost = {
            if ((nav.nyt as? Ruutu.Toisto)?.eta != null) Diagnostiikka.kirjaa("etätoisto", "oma profiili puuttuu, toisto jatkuu")
            else nav.vain(Ruutu.Profiilit)
        }
        // TV beta.44: vierasistunto päättyi palvelimella → kioskiin; kioski kytkettiin päälle → kioskiin.
        api.onVierasLoppui = {
            Diagnostiikka.kirjaa("kioski", "vierasistunto päättyi palvelimella")
            nav.vain(Ruutu.Kioski)
        }
        api.onKioski = {
            Diagnostiikka.kirjaa("kioski", "kioskitila kytkettiin päälle")
            if (nav.nyt != Ruutu.Kioski) nav.vain(Ruutu.Kioski)
        }
        onDispose {
            api.onUnauthorized = null
            api.onProfileLost = null
            api.onVierasLoppui = null
            api.onKioski = null
        }
    }

    Komennot(api, nav)
    Paivitykset(api)
    VierasAjastin(api, nav)
    ProfiilinTeema(api, nav)
    // beta.23: Media lähti ruudulta → pois puhelimen listalta heti ja ladattu päivitys asennukseen.
    val sovellus = context.applicationContext
    // beta.28 (päätös 1.11.2026, vikailmoitus d11b2c92): "Kuka katsoo?" aina käynnistyessä ja kun
    // sovellukseen palataan yli 30 min tauon jälkeen. Lyhyt käynti kotiruudulla ei kysy uudelleen.
    // elapsedRealtime laskee myös television valmiustilan.
    val taustalleHetki = remember { longArrayOf(0L) }
    KunTaustalla(api, taustalle = {
        taustalleHetki[0] = SystemClock.elapsedRealtime()
        api.poistuRuudulta()
        Paivitys.taustalle(sovellus)
    }, palattu = {
        val poissa = SystemClock.elapsedRealtime() - taustalleHetki[0]
        val valmiiksiAlussa = nav.nyt == Ruutu.Kaynnistys || nav.nyt == Ruutu.Palvelin || nav.nyt == Ruutu.Pariliitos ||
            nav.nyt == Ruutu.Profiilit || nav.nyt == Ruutu.Kioski || nav.nyt == Ruutu.Kirjaudu
        if (api.vieras && taustalleHetki[0] > 0L && poissa >= api.vierasIdleMinutes * 60_000L) {
            // TV beta.44: vieras oli poissa yli tyhjäkäyntirajan → istunto pois ja kioskiin.
            Diagnostiikka.kirjaa("kioski", "paluu ${poissa / 60_000} min tauon jälkeen: vieras ulos")
            vieraanLopetus(api)
            nav.vain(Ruutu.Kioski)
        } else if (api.kioski && !api.vieras) {
            // Kioskissa ei profiileja: näkymä jää ennalleen.
        } else if (taustalleHetki[0] > 0L && poissa >= PROFIILI_TAUON_JALKEEN_MS && !valmiiksiAlussa) {
            Diagnostiikka.kirjaa("profiili", "paluu ${poissa / 60_000} min tauon jälkeen: profiilivalinta")
            nav.vain(Ruutu.Profiilit)
        }
    })

    MediaTheme {
        CompositionLocalProvider(LocalApi provides api, LocalNav provides nav, LocalKuvat provides kuvat) {
            Box(Modifier.fillMaxSize().background(Vari.yo)) {
                BackHandler(enabled = nav.pino.size > 1) { nav.takaisin() }
                when (val r = nav.nyt) {
                    Ruutu.Kaynnistys -> Kaynnistys()
                    Ruutu.Palvelin -> PalvelinRuutu()
                    Ruutu.Pariliitos -> PariliitosRuutu()
                    Ruutu.Kirjaudu -> PariliitosRuutu(kioskista = true)
                    Ruutu.Kioski -> KioskiRuutu()
                    Ruutu.Profiilit -> ProfiilitRuutu()
                    Ruutu.Koti -> KotiRuutu()
                    is Ruutu.Kirjasto -> KirjastoRuutu(r)
                    is Ruutu.Kohde -> KohdeRuutu(r.id)
                    Ruutu.Haku -> HakuRuutu()
                    is Ruutu.Toisto -> ToistoRuutu(r)
                    Ruutu.Asetukset -> AsetuksetRuutu()
                    Ruutu.SuoraTv -> SuoraTvRuutu()
                    Ruutu.Tallenteet -> TallenteetRuutu()
                    is Ruutu.Kanava -> KanavaRuutu(r)
                    is Ruutu.Opas -> OpasRuutu(r)
                }
                // beta.23: päivitys vaatii kuittauksen (Android 9–11 tai lupa puuttuu): kysytään vain kotinäkymässä.
                if (Paivitys.kehotus && nav.nyt == Ruutu.Koti) PaivitysKehotus()
                // TV beta.46: lupakysely missä näkymässä tahansa (myös kioskissa ja toiston aikana).
                LupaIkkuna(api)
            }
        }
    }
}

/**
 * beta.21: komentokanava puhelimen "Toista telkkarissa" -toiminnolle. Kysely on auki vain, kun
 * Media on näkyvissä (Android 10+ ei salli sovelluksen avautua taustalta, C1 = A): televisio näkyy
 * puhelimen listalla vain silloin. Virheistä odotetaan pidempään (5–60 s).
 */
@Composable
private fun Komennot(api: Api, nav: Navigaattori) {
    val elinkaari = LocalLifecycleOwner.current.lifecycle
    val sovellus = LocalContext.current.applicationContext
    LaunchedEffect(api, elinkaari) {
        elinkaari.repeatOnLifecycle(Lifecycle.State.STARTED) {
            var viive = 0L
            while (isActive) {
                // TV beta.46 (ydin beta.55): myös kioski kuuntelee komentokanavaa: puhelimet näkevät sen, ja
                // toisto puhelimesta alkaa vasta, kun ruudun ääressä oleva hyväksyy sen (Lupa).
                if (api.token == null) {
                    delay(5_000)
                    continue
                }
                try {
                    val k = api.komennot()
                    viive = 0L
                    // beta.34: ydin kehottaa tarkistamaan päivityksen heti (julkaisu tai uusi versio odottaa).
                    if (k?.optString("tyyppi") == "paivitys") {
                        Diagnostiikka.kirjaa("päivitys", "ydin kehotti tarkistamaan")
                        Paivitys.tarkista(api, sovellus)
                    } else if (k != null) withContext(Dispatchers.Main) { kasittele(k, nav) }
                } catch (e: CancellationException) {
                    throw e
                } catch (e: Exception) {
                    viive = (viive * 2).coerceIn(5_000L, 60_000L)
                    Diagnostiikka.kirjaa("etätoisto", "komentokysely epäonnistui: ${e.javaClass.simpleName} ${e.message.orEmpty()}".take(160))
                    delay(viive)
                }
            }
        }
    }
}

/**
 * beta.23: päivitystarkistus käynnistyessä ja ytimen kertoman välin päästä (6 h), kun Media on
 * näkyvissä. Lataus jatkuu, vaikka Media lähtisi ruudulta kesken.
 */
@Composable
private fun Paivitykset(api: Api) {
    val elinkaari = LocalLifecycleOwner.current.lifecycle
    val sovellus = LocalContext.current.applicationContext
    LaunchedEffect(api, elinkaari) {
        elinkaari.repeatOnLifecycle(Lifecycle.State.STARTED) {
            // beta.34: Median palatessa ruudulle tarkistus, jos edellisestä on yli 15 min.
            Paivitys.tarkistaPalatessa(api, sovellus)
            while (isActive) delay(Paivitys.tarkistaJosAika(api, sovellus).coerceAtLeast(5_000L))
        }
    }
}

private fun JSONObject.intOrNull(k: String): Int? = if (has(k) && !isNull(k)) optInt(k) else null

private fun kasittele(k: JSONObject, nav: Navigaattori) {
    val id = k.optString("id")
    when (k.optString("tyyppi")) {
        "toista" -> {
            val eta = Etatoisto(
                id = id,
                tunniste = k.optString("tunniste"),
                pyytaja = k.optString("pyytaja"),
                nimi = listOfNotNull(k.optString("nimi").takeIf { it.isNotBlank() }, k.optString("tarkenne").takeIf { it.isNotBlank() && it != "null" })
                    .joinToString(" · "),
                audioIndex = k.intOrNull("audioIndex"),
                subtitleIndex = k.intOrNull("subtitleIndex"),
            )
            val r = Ruutu.Toisto(k.optString("itemId"), k.optLong("startTicks"), eta = eta)
            Diagnostiikka.kirjaa("etätoisto", "toisto puhelimesta: ${eta.pyytaja}")
            // Toisto tai kanava korvataan; muuten Takaisin palaa siihen, mitä televisiossa oli auki.
            if (nav.nyt is Ruutu.Toisto || nav.nyt is Ruutu.Kanava) nav.korvaa(r) else nav.mene(r)
        }
        // TV beta.46: lupakysely puhelimesta tulevalle toistolle; ydin perii sen, jos vastausta ei tule.
        "lupa" -> {
            Lupa.kysely = LupaKysely(
                id = id,
                pyytaja = k.optString("pyytaja"),
                nimi = listOfNotNull(k.optString("nimi").takeIf { it.isNotBlank() }, k.optString("tarkenne").takeIf { it.isNotBlank() && it != "null" })
                    .joinToString(" · "),
                aina = k.optBoolean("aina", false),
                aikaa = k.optInt("aikaa", 30).coerceIn(5, 120),
            )
            Diagnostiikka.kirjaa("etätoisto", "lupakysely puhelimesta: ${k.optString("pyytaja")}")
        }
        "lupa_peru" -> if (Lupa.kysely?.id == id) Lupa.kysely = null
        // TV beta.52: kaukosäädin (tauko, jatko, kelaus, tekstitys, ääniraita) käynnissä olevalle etätoistolle.
        "ohjaus" -> {
            if ((nav.nyt as? Ruutu.Toisto)?.eta?.id == id) {
                Kaukosaadin.komennot.tryEmit(Ohjaus(id, k.optString("toiminto"), k.optDouble("kohta").takeIf { !it.isNaN() }, k.intOrNull("indeksi")))
            }
        }
        "lopeta" -> {
            if ((nav.nyt as? Ruutu.Toisto)?.eta?.id == id) {
                Diagnostiikka.kirjaa("etätoisto", "lopetus puhelimesta")
                nav.takaisin()
            }
        }
    }
}

/** beta.28: tauko, jonka jälkeen palatessa kysytään profiili uudelleen. */
const val PROFIILI_TAUON_JALKEEN_MS = 30L * 60_000L

/**
 * Käynnistys: (palvelimen osoite →) tunniste → profiili → koti. beta.28: profiilivalinta näytetään aina käynnistyessä,
 * vaikka laitteen istunnossa olisi jo profiili (ProfiilitRuutu vapauttaa sen, kuten profiilin vaihdossa).
 */
@Composable
private fun Kaynnistys() {
    val api = LocalApi.current
    val nav = LocalNav.current
    var virhe by remember { mutableStateOf<String?>(null) }
    var yritys by remember { mutableStateOf(0) }
    LaunchedEffect(yritys) {
        virhe = null
        if (api.base.isEmpty()) {
            nav.vain(Ruutu.Palvelin)
            return@LaunchedEffect
        }
        if (api.token == null) {
            nav.vain(Ruutu.Pariliitos)
            return@LaunchedEffect
        }
        try {
            // Tunnisteen voimassaolo (401 → pariliitos). TV beta.44: vierastunniste ensin; jos palvelin on jo
            // päättänyt sen (401), Api unohtaa vieraan ja kysytään uudelleen television omalla tunnisteella.
            runCatching { api.me() }.getOrElse { e ->
                if (e is ApiException && e.status == 401 && api.token != null && !api.vieras) api.me() else throw e
            }
            nav.vain(if (api.kioski && !api.vieras) Ruutu.Kioski else Ruutu.Profiilit)
        } catch (e: ApiException) {
            if (e.status != 401) virhe = Teksti.virhe
        } catch (e: Exception) {
            virhe = Teksti.pariVirhe
        }
    }
    Viesti(
        virhe ?: Teksti.ladataan,
        toiminto = virhe?.let { Teksti.yrita to { yritys++ } },
        // Julkinen versio: palvelin voi olla vaihtunut. Kiinteän osoitteen versiossa ei näytetä.
        toinen = if (virhe != null && !api.kiintea) Teksti.palvelinVaihda to { nav.vain(Ruutu.Palvelin) } else null,
    )
}

/** TV beta.44: vieraan lopetus taustalla (istunto pois palvelimelta); näkymä vaihdetaan kutsujassa heti. */
internal fun vieraanLopetus(api: Api) {
    // 0.44.0: vieraan valitsema kieli oli tilapäinen; seuraava katsoja näkee television oman kielen.
    Kielet.palautaTallennettu()
    // UNDISPATCHED: vierastunniste unohtuu heti tässä kutsussa (palaaKioskiin unohtaa sen ennen ensimmäistä
    // keskeytystä), joten seuraavaksi avautuva kioskinäkymä käyttää jo kioskitunnistetta.
    kotiScope.launch(start = kotlinx.coroutines.CoroutineStart.UNDISPATCHED) { api.palaaKioskiin() }
}

private val kotiScope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.SupervisorJob() + Dispatchers.Main)

/**
 * TV beta.44 (P-KIOSKI5): vieras palaa kioskiin, kun kaukosäädintä ei ole painettu `vierasIdleMinutes`
 * aikaan (oletus 2 h). Elokuvan tai kanavan katselu ei ole tyhjäkäyntiä: raja lasketaan vasta, kun toisto
 * on päättynyt. Palvelin päättää istunnon samalla rajalla itsekin (toiston raportit pitävät sen hengissä).
 */
@Composable
private fun VierasAjastin(api: Api, nav: Navigaattori) {
    val elinkaari = LocalLifecycleOwner.current.lifecycle
    LaunchedEffect(api, elinkaari) {
        elinkaari.repeatOnLifecycle(Lifecycle.State.STARTED) {
            var katseluLoppui = SystemClock.elapsedRealtime()
            while (isActive) {
                delay(30_000)
                if (!api.vieras) continue
                val nyt = SystemClock.elapsedRealtime()
                val katsoo = nav.nyt is Ruutu.Toisto || nav.nyt is Ruutu.Kanava
                if (katsoo) {
                    katseluLoppui = nyt
                    continue
                }
                val hiljaa = nyt - maxOf(Nappaimet.viimeisin, katseluLoppui)
                if (hiljaa >= api.vierasIdleMinutes * 60_000L) {
                    Diagnostiikka.kirjaa("kioski", "vieras ${hiljaa / 60_000} min tyhjäkäynnillä: takaisin kioskiin")
                    vieraanLopetus(api)
                    nav.vain(Ruutu.Kioski)
                }
            }
        }
    }
}

/**
 * TV beta.44: profiilin teema (ydin beta.45/47) television väreihin, kun profiili on valittu. Kioskissa,
 * liittämisessä ja profiilivalinnassa oletusvärit (Yö), jottei edellisen katsojan teema jää näkyviin.
 */
@Composable
private fun ProfiilinTeema(api: Api, nav: Navigaattori) {
    val profiilissa = when (nav.nyt) {
        Ruutu.Kaynnistys, Ruutu.Pariliitos, Ruutu.Kirjaudu, Ruutu.Kioski, Ruutu.Profiilit -> false
        else -> true
    }
    LaunchedEffect(profiilissa) {
        if (!profiilissa) {
            Vari.oletus()
            return@LaunchedEffect
        }
        runCatching { api.me().optJSONObject("profile") }.getOrNull()?.let { p ->
            Vari.teema(p.optString("theme"), p.optJSONObject("appearance"))
        }
    }
}
