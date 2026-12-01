package io.github.nrahkko.deplex.tv.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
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
import androidx.compose.ui.unit.dp
import androidx.tv.material3.Button
import androidx.tv.material3.Text
import io.github.nrahkko.deplex.tv.data.ApiException
import org.json.JSONObject

private val KATSOTTAVAT = setOf("movies", "tvshows", "homevideos")

@Composable
fun KotiRuutu() {
    val api = LocalApi.current
    val nav = LocalNav.current
    var koti by remember { mutableStateOf<JSONObject?>(null) }
    var kirjastot by remember { mutableStateOf<List<JSONObject>>(emptyList()) }
    var virhe by remember { mutableStateOf<String?>(null) }
    var yritys by remember { mutableStateOf(0) }
    /** beta.19: suora TV näkyy, jos profiili saa katsoa sitä (aikuiset oletuksena). */
    var suora by remember { mutableStateOf(false) }

    LaunchedEffect(yritys) {
        virhe = null
        try {
            kirjastot = api.libraries().objects().filter { it.optString("type") in KATSOTTAVAT }
            suora = runCatching { api.liveEnabled() }.getOrDefault(false)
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
    val ylin = remember { FocusRequester() }

    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(vertical = 32.dp)) {
        item {
            Row(Modifier.padding(horizontal = 48.dp, vertical = 8.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                Button(onClick = { nav.mene(Ruutu.Haku) }, modifier = Modifier.focusRequester(ylin)) { Text(Teksti.haku) }
                if (suora) Button(onClick = { nav.mene(Ruutu.SuoraTv) }) { Text(Teksti.suoraTv) }
                kirjastot.forEach { l ->
                    Button(onClick = { nav.mene(Ruutu.Kirjasto(l.getString("id"), l.optString("name"), l.str("type"))) }) { Text(l.optString("name")) }
                }
                Button(onClick = { nav.mene(Ruutu.Asetukset) }) { Text(Teksti.asetukset) }
            }
        }
        items(rivit, key = { it.optString("id") }) { r ->
            val otsikko = when (r.optString("kind")) {
                "resume" -> Teksti.jatkaKatselua
                "nextup" -> Teksti.seuraavaksi
                "favorites" -> Teksti.omaLista
                else -> r.optString("title")
            }
            val leveä = r.optString("kind") in setOf("resume", "nextup")
            Rivi(otsikko, r.getJSONArray("items").objects(), leveä) { item ->
                // Jatka katselua ja Seuraavaksi: toisto suoraan, muut tiedot-sivulle.
                if (leveä && item.optString("type") in setOf("movie", "episode", "video")) {
                    nav.mene(Ruutu.Toisto(item.getString("id"), item.alkukohta()))
                } else {
                    avaa(nav, item)
                }
            }
        }
    }
    LaunchedEffect(k) { runCatching { ylin.requestFocus() } }
}
