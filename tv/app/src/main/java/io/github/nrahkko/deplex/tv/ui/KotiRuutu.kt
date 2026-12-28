package io.github.nrahkko.deplex.tv.ui

import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.items
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.unit.dp
import io.github.nrahkko.deplex.tv.data.ApiException
import org.json.JSONObject

private val KATSOTTAVAT = setOf("movies", "tvshows", "homevideos")

/** 0.44.0: Kodin rivien vieritys ja viimeksi kohdistettu kortti (`rivi` = null: kohdistus oli sivupalkissa). */
class KotiPaikka {
    val pysty = LazyListState()
    val vaaka = mutableMapOf<String, LazyListState>()
    var rivi: String? = null
    var kortti: String? = null
}

@Composable
fun KotiRuutu() {
    val api = LocalApi.current
    val nav = LocalNav.current
    var koti by remember { mutableStateOf<JSONObject?>(null) }
    var virhe by remember { mutableStateOf<String?>(null) }
    var yritys by remember { mutableStateOf(0) }

    LaunchedEffect(yritys) {
        virhe = null
        try {
            // beta.19: suora TV näkyy, jos profiili saa katsoa sitä (aikuiset oletuksena).
            nav.valikko = Valikko(
                api.libraries().objects().filter { it.optString("type") in KATSOTTAVAT }
                    .map { Ruutu.Kirjasto(it.getString("id"), it.optString("name"), it.str("type")) },
                runCatching { api.liveEnabled() }.getOrDefault(false),
            )
            koti = api.home()
        } catch (e: ApiException) {
            virhe = if (e.status == 502) Teksti.moottoriAlhaalla else Teksti.virhe
        } catch (e: Exception) {
            virhe = Teksti.pariVirhe
        }
    }

    val k = koti
    if (k == null) {
        Viesti(virhe ?: Teksti.ladataan, toiminto = virhe?.let { Teksti.yrita to { yritys++ } })
        return
    }
    val rivit = k.optJSONArray("rows")?.objects().orEmpty()
        .filter { (it.optJSONArray("items")?.length() ?: 0) > 0 }
        // Musiikki kuuluu vaiheeseen 2.
        .filter { it.optString("libraryType") != "music" }
    // 0.44.0: Haku, Suora TV, kirjastot ja Asetukset siirtyivät yläriviltä sivupalkkiin. Takaisin elokuvan sivulta tai
    // soittimesta palaa samaan korttiin; jos se poistui riviltä (katsottu loppuun), rivin ensimmäiseen.
    val paluu = remember {
        val r = rivit.firstOrNull { it.optString("id") == nav.koti.rivi }?.getJSONArray("items")?.objects()
        r?.let { k -> (k.firstOrNull { it.optString("id") == nav.koti.kortti } ?: k.first()).optString("id") }?.let { nav.koti.rivi to it }
    }
    // Valikon kautta palattaessa Koti alkaa ylhäältä (Jatka katselua).
    val paikka = remember { if (paluu == null) nav.koti = KotiPaikka(); nav.koti }
    val korttiFokus = remember { FocusRequester() }
    var valikkoon by remember { mutableStateOf(paluu == null) }
    LaunchedEffect(Unit) {
        if (paluu != null && !korttiFokus.kohdista()) valikkoon = true
    }
    Sivupalkki(Ruutu.Koti, kohdista = valikkoon, valikossa = { paikka.rivi = null }) {
        LazyColumn(Modifier.fillMaxSize(), state = paikka.pysty, contentPadding = PaddingValues(vertical = 24.dp)) {
            items(rivit, key = { it.optString("id") }) { r ->
                val rivi = r.optString("id")
                val otsikko = when (r.optString("kind")) {
                    "resume" -> Teksti.jatkaKatselua
                    "nextup" -> Teksti.seuraavaksi
                    "favorites" -> Teksti.omaLista
                    else -> r.optString("title")
                }
                val jatko = r.optString("kind") in setOf("resume", "nextup")
                val leveä = jatko || r.optString("libraryType") == "homevideos"
                Rivi(
                    otsikko, r.getJSONArray("items").objects(), leveä,
                    tila = paikka.vaaka.getOrPut(rivi) { LazyListState() },
                    lisa = { item ->
                        val id = item.optString("id")
                        (if (paluu == rivi to id) Modifier.focusRequester(korttiFokus) else Modifier).onFocusChanged {
                            if (it.hasFocus) {
                                paikka.rivi = rivi
                                paikka.kortti = id
                            }
                        }
                    },
                ) { item ->
                    // Jatka katselua ja Seuraavaksi: toisto suoraan, muut tiedot-sivulle.
                    if (jatko && item.optString("type") in setOf("movie", "episode", "video")) {
                        nav.mene(Ruutu.Toisto(item.getString("id"), item.alkukohta()))
                    } else {
                        avaa(nav, item)
                    }
                }
            }
        }
    }
}
