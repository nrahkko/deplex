package io.github.nrahkko.deplex.mobile.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyGridState
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.FilterChip
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import coil.compose.AsyncImage
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.filter
import org.json.JSONObject
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import kotlinx.coroutines.launch

private val KATSOTTAVAT = setOf("movies", "tvshows", "homevideos")
private const val SIVU = 60

/** Kortti: julisteena (2:3) tai leveänä (16:9). */
@Composable
fun Kortti(item: JSONObject, leveä: Boolean = false, leveys: Dp? = null, onClick: () -> Unit) {
    val api = LocalApi.current
    val kuvat = LocalKuvat.current
    val src = if (leveä) item.kuva("still", "thumb", "backdrop", "poster") else item.kuva("poster", "thumb")
    val mod = if (leveys != null) Modifier.width(leveys) else Modifier.fillMaxWidth()
    Column(mod.clickable(onClick = onClick)) {
        Box(Modifier.fillMaxWidth().aspectRatio(if (leveä) 16f / 9f else 2f / 3f).clip(RoundedCornerShape(8.dp)).background(Vari.yo2)) {
            if (src != null) {
                AsyncImage(
                    model = api.url(koko(src, if (leveä) 480 else 300)),
                    imageLoader = kuvat,
                    contentDescription = item.optString("name"),
                    contentScale = ContentScale.Crop,
                    modifier = Modifier.fillMaxSize(),
                )
            } else {
                Text(item.optString("name"), Modifier.padding(8.dp), color = Vari.kuura, maxLines = 4)
            }
            item.katsottuOsuus()?.let { p ->
                Box(Modifier.align(Alignment.BottomStart).fillMaxWidth().height(4.dp).background(Color(0x66000000))) {
                    Box(Modifier.fillMaxWidth(p).height(4.dp).background(Vari.aurinko))
                }
            }
        }
        Spacer(Modifier.height(4.dp))
        Text(item.otsikko(), maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.bodySmall, color = Vari.lumi)
    }
}

@Composable
fun Rivi(otsikko: String, items: List<JSONObject>, leveä: Boolean = false, onClick: (JSONObject) -> Unit) {
    Column(Modifier.padding(vertical = 8.dp)) {
        Text(otsikko, style = MaterialTheme.typography.titleMedium, color = Vari.lumi, modifier = Modifier.padding(start = 16.dp, bottom = 8.dp))
        LazyRow(contentPadding = PaddingValues(horizontal = 16.dp), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            items(items, key = { it.optString("id") }) { item -> Kortti(item, leveä, if (leveä) 240.dp else 120.dp) { onClick(item) } }
        }
    }
}

/** Kohteen avaus: jakso ja elokuva omalle sivulleen, sarja sarjan sivulle. */
fun avaa(nav: Navigaattori, item: JSONObject) {
    // alpha.6: musiikki omille sivuilleen.
    when (item.optString("type")) {
        "album" -> return nav.mene(Ruutu.Albumi(item.optString("id")))
        "artist" -> return nav.mene(Ruutu.Esittaja(item.optString("id")))
        "track" -> item.str("albumId")?.let { return nav.mene(Ruutu.Albumi(it)) }
    }
    val id = when (item.optString("type")) {
        "season" -> item.str("seriesId") ?: item.optString("id")
        else -> item.optString("id")
    }
    nav.mene(Ruutu.Kohde(id))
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
            koti = api.home()
        } catch (e: io.github.nrahkko.deplex.mobile.data.ApiException) {
            virhe = if (e.status == 502) Teksti.moottoriAlhaalla else Teksti.etusivuEiLatautunut
        } catch (e: Exception) {
            virhe = Teksti.yhteysVirhe
        }
    }
    val k = koti
    if (k == null) {
        Viesti(virhe ?: Teksti.ladataan, toiminto = virhe?.let { Teksti.yritaUudelleen to { yritys++ } },
            toinen = virhe?.let { Teksti.avaaLataukset to { Istunto.offline = true; nav.vain(Ruutu.Lataukset) } })
        return
    }
    // alpha.6: Palvelut-rivi (linkit) ja pelirivit (RomM) kuten verkossa; muut tyhjät rivit pois.
    val rivit = k.optJSONArray("rows")?.objects().orEmpty()
        .filter { it.optString("kind") == "services" || (it.optJSONArray("items")?.length() ?: 0) > 0 }
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(vertical = 8.dp)) {
        item { Text("Deplex", style = MaterialTheme.typography.headlineMedium, color = Vari.aurinko, modifier = Modifier.padding(16.dp, 12.dp, 16.dp, 4.dp)) }
        item { ToiveIlmoitukset { nav.mene(Ruutu.Kohde(it)) } }
        items(rivit, key = { it.optString("id") }) { r ->
            if (r.optString("kind") == "services") {
                PalvelutRivi()
                return@items
            }
            if (r.optString("kind") == "games") {
                PeliRivi(r.optString("title"), r.getJSONArray("items").objects(), r.str("moreUrl"))
                return@items
            }
            val otsikko = when (r.optString("kind")) {
                "resume" -> Teksti.jatkaKatselua
                "nextup" -> Teksti.seuraavaksi
                "favorites" -> Teksti.omaLista
                else -> r.optString("title")
            }
            val leveä = r.optString("kind") in setOf("resume", "nextup")
            Rivi(otsikko, r.getJSONArray("items").objects(), leveä) { item ->
                if (leveä && item.optString("type") in setOf("movie", "episode", "video")) {
                    nav.mene(Ruutu.Toisto(item.getString("id"), item.alkukohta()))
                } else {
                    avaa(nav, item)
                }
            }
        }
    }
}

/** Ruudukko, joka hakee lisää kohteita lähestyttäessä loppua. */
@Composable
private fun Ruudukko(kohteet: List<JSONObject>, tila: LazyGridState, haeLisaa: () -> Unit, onClick: (JSONObject) -> Unit) {
    LaunchedEffect(tila, kohteet.size) {
        snapshotFlow { tila.layoutInfo.visibleItemsInfo.lastOrNull()?.index ?: 0 }
            .filter { it >= kohteet.size - 12 }
            .collect { haeLisaa() }
    }
    LazyVerticalGrid(
        columns = GridCells.Adaptive(110.dp),
        state = tila,
        contentPadding = PaddingValues(16.dp),
        horizontalArrangement = Arrangement.spacedBy(10.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
        modifier = Modifier.fillMaxSize(),
    ) {
        items(kohteet, key = { it.optString("id") }) { k -> Kortti(k) { onClick(k) } }
    }
}

@Composable
fun KirjastoRuutu() {
    val api = LocalApi.current
    val nav = LocalNav.current
    var kirjastot by remember { mutableStateOf<List<JSONObject>?>(null) }
    var valittu by remember { mutableStateOf<JSONObject?>(null) }
    var virhe by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(Unit) {
        try {
            kirjastot = api.libraries().objects().filter { it.optString("type") in KATSOTTAVAT || it.optString("type") == "music" }
            valittu = kirjastot?.firstOrNull()
        } catch (e: Exception) {
            virhe = Teksti.kirjastotEiLatautuneet
        }
    }
    val lista = kirjastot
    if (lista == null) {
        Viesti(virhe ?: Teksti.ladataan)
        return
    }
    Column(Modifier.fillMaxSize()) {
        LazyRow(contentPadding = PaddingValues(16.dp, 12.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            items(lista, key = { it.optString("id") }) { l ->
                FilterChip(selected = valittu?.optString("id") == l.optString("id"), onClick = { valittu = l }, label = { Text(l.optString("name")) })
            }
        }
        val v = valittu
        if (v != null && v.optString("type") == "music") MusiikkiKirjasto(v.getString("id"))
        else if (v != null) KirjastonSisalto(v) { avaa(nav, it) }
    }
}

@Composable
private fun KirjastonSisalto(kirjasto: JSONObject, onClick: (JSONObject) -> Unit) {
    val api = LocalApi.current
    val id = kirjasto.getString("id")
    val tyyppi = when (kirjasto.optString("type")) {
        "movies" -> "movie"
        "tvshows" -> "series"
        else -> null
    }
    val kohteet = remember(id) { mutableStateListOf<JSONObject>() }
    var yhteensa by remember(id) { mutableStateOf(-1) }
    var haetaan by remember(id) { mutableStateOf(false) }
    var virhe by remember(id) { mutableStateOf<String?>(null) }
    val tila = rememberLazyGridState()

    suspend fun lisaa() {
        if (haetaan || (yhteensa >= 0 && kohteet.size >= yhteensa)) return
        haetaan = true
        try {
            val js = api.items(id, tyyppi, kohteet.size, SIVU)
            yhteensa = js.optInt("total", 0)
            kohteet.addAll(js.optJSONArray("items")?.objects().orEmpty())
        } catch (e: Exception) {
            virhe = Teksti.latausEpaonnistui
        } finally {
            haetaan = false
        }
    }
    LaunchedEffect(id) { lisaa() }
    if (kohteet.isEmpty()) {
        Viesti(virhe ?: if (yhteensa == 0) Teksti.tyhjaKirjasto else Teksti.ladataan)
        return
    }
    var pyyda by remember(id) { mutableStateOf(0) }
    LaunchedEffect(pyyda) { if (pyyda > 0) lisaa() }
    Ruudukko(kohteet, tila, haeLisaa = { pyyda++ }, onClick = onClick)
}

@Composable
fun HakuRuutu() {
    val api = LocalApi.current
    val nav = LocalNav.current
    var q by remember { mutableStateOf("") }
    var tulokset by remember { mutableStateOf<List<JSONObject>>(emptyList()) }
    var virhe by remember { mutableStateOf<String?>(null) }
    var haettu by remember { mutableStateOf(false) }
    // alpha.6: toiveet (Seerr) rinnakkain kirjastohaun kanssa, kuten verkossa.
    var toiveet by remember { mutableStateOf<List<JSONObject>>(emptyList()) }
    LaunchedEffect(q) {
        if (q.trim().length < 2) {
            tulokset = emptyList()
            toiveet = emptyList()
            haettu = false
            return@LaunchedEffect
        }
        delay(400)
        launch { toiveet = runCatching { api.toiveHaku(q.trim()).objects() }.getOrDefault(emptyList()) }
        try {
            tulokset = api.search(q.trim()).objects()
            virhe = null
            haettu = true
        } catch (e: Exception) {
            virhe = Teksti.hakuEpaonnistui
        }
    }
    val kirjastossa = tulokset.map { it.optString("id").replace("-", "") }.toSet()
    val toivottavat = toiveet.filter { !(it.optString("status") == "available" && it.optString("itemId").replace("-", "") in kirjastossa) }.take(18)
    Column(Modifier.fillMaxSize()) {
        OutlinedTextField(
            value = q, onValueChange = { q = it }, singleLine = true,
            placeholder = { Text(Teksti.hakuVihje) },
            keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
            keyboardActions = KeyboardActions(onSearch = { }),
            modifier = Modifier.fillMaxWidth().padding(16.dp),
        )
        when {
            virhe != null -> Text(virhe!!, color = Vari.puolukka, modifier = Modifier.padding(16.dp))
            q.trim().length < 2 -> Column(Modifier.verticalScroll(rememberScrollState())) { OmatToiveet { nav.mene(Ruutu.Kohde(it)) } }
            else -> LazyVerticalGrid(
                columns = GridCells.Adaptive(110.dp),
                contentPadding = PaddingValues(vertical = 16.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                if (haettu && tulokset.isEmpty()) {
                    item(span = { GridItemSpan(maxLineSpan) }) { Text(Teksti.eiTuloksia, color = Vari.kuura, modifier = Modifier.padding(horizontal = 16.dp)) }
                }
                items(tulokset, key = { it.optString("id") }) { k -> Box(Modifier.padding(horizontal = 5.dp)) { Kortti(k) { avaa(nav, k) } } }
                if (toivottavat.isNotEmpty()) {
                    item(span = { GridItemSpan(maxLineSpan) }) {
                        Column {
                            Text(Teksti.toivoMediaan, style = MaterialTheme.typography.titleMedium, color = Vari.lumi, modifier = Modifier.padding(16.dp, 12.dp, 16.dp, 0.dp))
                            Text(Teksti.toiveetOhje, color = Vari.kuura, style = MaterialTheme.typography.bodySmall, modifier = Modifier.padding(horizontal = 16.dp))
                        }
                    }
                    items(toivottavat, key = { "toive-" + it.optString("type") + it.optInt("tmdbId") }, span = { GridItemSpan(maxLineSpan) }) { w ->
                        ToiveKortti(w) { nav.mene(Ruutu.Kohde(it)) }
                    }
                }
            }
        }
    }
}
