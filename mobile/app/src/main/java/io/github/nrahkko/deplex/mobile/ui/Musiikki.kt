package io.github.nrahkko.deplex.mobile.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.ArrowBack
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material3.Button
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import coil.compose.AsyncImage
import io.github.nrahkko.deplex.mobile.data.Api
import io.github.nrahkko.deplex.mobile.data.Musiikki
import kotlinx.coroutines.flow.filter
import kotlinx.coroutines.launch
import org.json.JSONObject

/** alpha.6 (päätös 10.11.2026): musiikkikirjasto, albumi ja esittäjä sekä minisoitin. */

private const val MUSIIKKI_SIVU = 60

/** Kansikuva (kappaleelle ydin antaa albumin kuvan, jos tiedostossa ei ole omaa). */
fun kansiOsoite(api: Api, k: JSONObject): String? = api.url(koko(k.kuva("poster", "thumb"), 300))

private fun JSONObject.esittajat(): String =
    optJSONArray("artists")?.objects()?.joinToString(", ") { it.optString("name") }?.ifEmpty { null }
        ?: str("albumArtist").orEmpty()

@Composable
private fun Kansi(api: Api, k: JSONObject, mod: Modifier) {
    val kuvat = LocalKuvat.current
    Box(mod.clip(RoundedCornerShape(8.dp)).background(Vari.yo2), contentAlignment = Alignment.Center) {
        val src = kansiOsoite(api, k)
        if (src != null) AsyncImage(src, imageLoader = kuvat, contentDescription = null, contentScale = ContentScale.Crop, modifier = Modifier.fillMaxSize())
        else Text("♪", color = Vari.kuura, style = MaterialTheme.typography.headlineMedium)
    }
}

/** Musiikkikirjasto: Albumit / Esittäjät ja Sekoita kaikki. */
@Composable
fun MusiikkiKirjasto(kirjasto: String) {
    val api = LocalApi.current
    val nav = LocalNav.current
    val ctx = LocalContext.current
    val scope = rememberCoroutineScope()
    var esittajat by remember(kirjasto) { mutableStateOf(false) }
    val kohteet = remember(kirjasto, esittajat) { mutableStateListOf<JSONObject>() }
    var yhteensa by remember(kirjasto, esittajat) { mutableStateOf(-1) }
    var haetaan by remember(kirjasto, esittajat) { mutableStateOf(false) }
    val tila = rememberLazyGridState()

    suspend fun lisaa() {
        if (haetaan || (yhteensa >= 0 && kohteet.size >= yhteensa)) return
        haetaan = true
        runCatching { if (esittajat) api.esittajat(kirjasto, kohteet.size, MUSIIKKI_SIVU) else api.albumit(kirjasto, kohteet.size, MUSIIKKI_SIVU) }
            .onSuccess { js ->
                yhteensa = js.optInt("total", 0)
                kohteet.addAll(js.optJSONArray("items")?.objects().orEmpty())
            }
        haetaan = false
    }
    LaunchedEffect(kirjasto, esittajat) { lisaa() }
    LaunchedEffect(tila, kohteet.size) {
        snapshotFlow { tila.layoutInfo.visibleItemsInfo.lastOrNull()?.index ?: 0 }.filter { it >= kohteet.size - 12 }.collect { lisaa() }
    }

    LazyVerticalGrid(columns = GridCells.Adaptive(140.dp), state = tila, contentPadding = PaddingValues(16.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
        item(span = { GridItemSpan(maxLineSpan) }) {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                FilterChip(selected = !esittajat, onClick = { esittajat = false }, label = { Text(Teksti.albumit) })
                FilterChip(selected = esittajat, onClick = { esittajat = true }, label = { Text(Teksti.esittajatOtsikko) })
                OutlinedButton(onClick = {
                    scope.launch {
                        val l = runCatching { api.kappaleet(kirjasto = kirjasto, sekoita = true, maara = 200).objects() }.getOrDefault(emptyList())
                        Musiikki.soita(ctx, l) { kansiOsoite(api, it) }
                    }
                }) { Text(Teksti.sekoitaKaikki) }
            }
        }
        items(kohteet, key = { it.optString("id") }) { k ->
            Column(Modifier.clickable { if (esittajat) nav.mene(Ruutu.Esittaja(k.optString("id"))) else nav.mene(Ruutu.Albumi(k.optString("id"))) }) {
                Kansi(api, k, Modifier.fillMaxWidth().aspectRatio(1f))
                Text(k.optString("name"), color = Vari.lumi, maxLines = 2, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(top = 4.dp))
                if (!esittajat) Text(k.esittajat(), color = Vari.kuura, style = MaterialTheme.typography.bodySmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
        if (yhteensa == 0) item(span = { GridItemSpan(maxLineSpan) }) { Text(Teksti.tyhjaKirjasto, color = Vari.kuura) }
    }
}

@Composable
fun AlbumiRuutu(id: String) {
    val api = LocalApi.current
    val nav = LocalNav.current
    val ctx = LocalContext.current
    var albumi by remember(id) { mutableStateOf<JSONObject?>(null) }
    var kappaleet by remember(id) { mutableStateOf<List<JSONObject>>(emptyList()) }
    var virhe by remember(id) { mutableStateOf(false) }
    LaunchedEffect(id) {
        runCatching { api.albumi(id) }.onSuccess { js ->
            albumi = js.optJSONObject("album")
            kappaleet = js.optJSONArray("tracks")?.objects().orEmpty()
        }.onFailure { virhe = true }
    }
    val a = albumi
    if (a == null) {
        Viesti(if (virhe) Teksti.kohdeEiLatautunut else Teksti.ladataan, toiminto = if (virhe) Teksti.takaisin to { nav.takaisin() } else null)
        return
    }
    fun soita(alku: Int, sekoita: Boolean = false) {
        val l = if (sekoita) kappaleet.shuffled() else kappaleet
        Musiikki.soita(ctx, l, alku) { kansiOsoite(api, it) ?: kansiOsoite(api, a) }
    }
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 24.dp)) {
        item {
            IconButton(onClick = { nav.takaisin() }, modifier = Modifier.padding(4.dp)) { Icon(Icons.Default.ArrowBack, Teksti.takaisin, tint = Vari.lumi) }
            Row(Modifier.padding(horizontal = 16.dp), verticalAlignment = Alignment.CenterVertically) {
                Kansi(api, a, Modifier.size(140.dp))
                Column(Modifier.padding(start = 16.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    Text(a.optString("name"), style = MaterialTheme.typography.titleLarge, color = Vari.lumi)
                    val tekija = a.optJSONArray("albumArtists")?.objects()?.firstOrNull()
                    Text(a.esittajat(), color = Vari.aurinko, modifier = Modifier.clickable(enabled = tekija?.str("id") != null) {
                        tekija?.str("id")?.let { nav.mene(Ruutu.Esittaja(it)) }
                    })
                    if (!a.isNull("year")) Text(a.optInt("year").toString(), color = Vari.kuura, style = MaterialTheme.typography.bodySmall)
                }
            }
            Row(Modifier.padding(16.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Button(onClick = { soita(0) }, enabled = kappaleet.isNotEmpty()) { Text(Teksti.toista) }
                OutlinedButton(onClick = { soita(0, sekoita = true) }, enabled = kappaleet.size > 1) { Text(Teksti.sekoita) }
            }
        }
        itemsIndexed(kappaleet, key = { _, k -> k.optString("id") }) { i, k ->
            Row(Modifier.fillMaxWidth().clickable { soita(i) }.padding(horizontal = 16.dp, vertical = 10.dp), verticalAlignment = Alignment.CenterVertically) {
                Text(if (k.isNull("indexNumber")) "·" else k.optInt("indexNumber").toString(), color = Vari.kuura, modifier = Modifier.width(32.dp))
                Column(Modifier.weight(1f)) {
                    Text(k.optString("name"), color = Vari.lumi, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    val e = k.esittajat()
                    if (e.isNotEmpty() && e != a.esittajat()) Text(e, color = Vari.kuura, style = MaterialTheme.typography.bodySmall, maxLines = 1)
                }
                if (!k.isNull("runtimeTicks")) Text(kesto(k.optLong("runtimeTicks")), color = Vari.kuura, style = MaterialTheme.typography.bodySmall)
            }
        }
    }
}

@Composable
fun EsittajaRuutu(id: String) {
    val api = LocalApi.current
    val nav = LocalNav.current
    val ctx = LocalContext.current
    val scope = rememberCoroutineScope()
    var esittaja by remember(id) { mutableStateOf<JSONObject?>(null) }
    var albumit by remember(id) { mutableStateOf<List<JSONObject>>(emptyList()) }
    var virhe by remember(id) { mutableStateOf(false) }
    LaunchedEffect(id) {
        runCatching { api.esittaja(id) }.onSuccess { js ->
            esittaja = js.optJSONObject("artist")
            albumit = js.optJSONArray("albums")?.objects().orEmpty()
        }.onFailure { virhe = true }
    }
    val e = esittaja
    if (e == null) {
        Viesti(if (virhe) Teksti.kohdeEiLatautunut else Teksti.ladataan, toiminto = if (virhe) Teksti.takaisin to { nav.takaisin() } else null)
        return
    }
    fun soita(sekoita: Boolean) {
        scope.launch {
            val l = runCatching { api.kappaleet(esittaja = id, sekoita = sekoita, maara = 300).objects() }.getOrDefault(emptyList())
            Musiikki.soita(ctx, l) { kansiOsoite(api, it) }
        }
    }
    LazyVerticalGrid(columns = GridCells.Adaptive(140.dp), contentPadding = PaddingValues(16.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
        item(span = { GridItemSpan(maxLineSpan) }) {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                IconButton(onClick = { nav.takaisin() }) { Icon(Icons.Default.ArrowBack, Teksti.takaisin, tint = Vari.lumi) }
                Text(e.optString("name"), style = MaterialTheme.typography.headlineSmall, color = Vari.lumi)
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Button(onClick = { soita(false) }) { Text(Teksti.toistaKaikki) }
                    OutlinedButton(onClick = { soita(true) }) { Text(Teksti.sekoita) }
                }
            }
        }
        items(albumit, key = { it.optString("id") }) { k ->
            Column(Modifier.clickable { nav.mene(Ruutu.Albumi(k.optString("id"))) }) {
                Kansi(api, k, Modifier.fillMaxWidth().aspectRatio(1f))
                Text(k.optString("name"), color = Vari.lumi, maxLines = 2, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(top = 4.dp))
                if (!k.isNull("year")) Text(k.optInt("year").toString(), color = Vari.kuura, style = MaterialTheme.typography.bodySmall)
            }
        }
    }
}

/** Minisoitin valikon yläpuolella, kun musiikki on jonossa. */
@Composable
fun MiniSoitin() {
    val m = Musiikki.nyt ?: return
    Row(
        Modifier.fillMaxWidth().background(Vari.yo1).padding(start = 16.dp, end = 4.dp, top = 6.dp, bottom = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            Text(m.title?.toString().orEmpty(), color = Vari.lumi, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(listOfNotNull(m.artist?.toString(), m.albumTitle?.toString()).filter { it.isNotBlank() }.joinToString(" · "),
                color = Vari.kuura, style = MaterialTheme.typography.bodySmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        IconButton(onClick = { Musiikki.edellinen() }) { Text("⏮", color = Vari.lumi) }
        IconButton(onClick = { Musiikki.toistaTaiTauko() }) {
            if (Musiikki.soi) Text("⏸", color = Vari.aurinko, style = MaterialTheme.typography.titleLarge)
            else Icon(Icons.Default.PlayArrow, Teksti.toista, tint = Vari.aurinko)
        }
        IconButton(onClick = { Musiikki.seuraava() }, enabled = Musiikki.onSeuraava) { Text("⏭", color = if (Musiikki.onSeuraava) Vari.lumi else Vari.kuura) }
        IconButton(onClick = { Musiikki.lopeta() }) { Icon(Icons.Default.Close, Teksti.sulje, tint = Vari.kuura) }
    }
}
