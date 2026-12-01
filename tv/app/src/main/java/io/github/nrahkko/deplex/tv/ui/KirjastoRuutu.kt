package io.github.nrahkko.deplex.tv.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.itemsIndexed
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.tv.material3.MaterialTheme
import androidx.tv.material3.Text
import org.json.JSONObject

private const val SIVU = 60

@Composable
fun KirjastoRuutu(r: Ruutu.Kirjasto) {
    val api = LocalApi.current
    val nav = LocalNav.current
    val kohteet = remember(r.id) { mutableStateListOf<JSONObject>() }
    var yhteensa by remember(r.id) { mutableStateOf(-1) }
    var haetaan by remember(r.id) { mutableStateOf(false) }
    var virhe by remember(r.id) { mutableStateOf<String?>(null) }
    val tyyppi = when (r.tyyppi) {
        "movies" -> "movie"
        "tvshows" -> "series"
        else -> null
    }

    suspend fun lisaa() {
        if (haetaan || (yhteensa >= 0 && kohteet.size >= yhteensa)) return
        haetaan = true
        try {
            val js = api.items(r.id, tyyppi, kohteet.size, SIVU)
            yhteensa = js.optInt("total", 0)
            kohteet.addAll(js.optJSONArray("items")?.objects().orEmpty())
        } catch (e: Exception) {
            virhe = Teksti.virhe
        } finally {
            haetaan = false
        }
    }

    LaunchedEffect(r.id) { lisaa() }

    if (kohteet.isEmpty()) {
        Viesti(virhe ?: Teksti.ladataan)
        return
    }
    Column(Modifier.fillMaxSize()) {
        Text(r.nimi, style = MaterialTheme.typography.headlineMedium, color = Vari.lumi, modifier = Modifier.padding(start = 48.dp, top = 32.dp, bottom = 8.dp))
        LazyVerticalGrid(
            columns = GridCells.Adaptive(150.dp),
            contentPadding = PaddingValues(horizontal = 48.dp, vertical = 16.dp),
            horizontalArrangement = Arrangement.spacedBy(20.dp),
            verticalArrangement = Arrangement.spacedBy(24.dp),
        ) {
            itemsIndexed(kohteet, key = { _, it -> it.optString("id") }) { i, item ->
                if (i >= kohteet.size - 12) LaunchedEffect(kohteet.size) { lisaa() }
                Kortti(item) { avaa(nav, item) }
            }
        }
    }
}
