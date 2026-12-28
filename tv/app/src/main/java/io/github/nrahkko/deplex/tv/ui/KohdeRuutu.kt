package io.github.nrahkko.deplex.tv.ui

import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.runtime.Composable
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
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.tv.material3.Button
import androidx.tv.material3.ButtonDefaults
import androidx.tv.material3.Card
import androidx.tv.material3.CardDefaults
import androidx.tv.material3.FilterChip
import androidx.tv.material3.FilterChipDefaults
import androidx.tv.material3.MaterialTheme
import androidx.tv.material3.OutlinedButton
import androidx.tv.material3.Text
import coil.compose.AsyncImage
import java.util.Locale
import kotlinx.coroutines.launch
import org.json.JSONObject

/** Kausi- ja versiovalinnan värit teemasta (tv-materialin oletus on liila). */
@Composable
private fun sirunVarit() = FilterChipDefaults.colors(
    selectedContainerColor = Vari.yo2,
    selectedContentColor = Vari.aurinko,
    focusedSelectedContainerColor = Vari.aurinko,
    focusedSelectedContentColor = Color(0xFF14110A),
)

/** Versiovalinnan nimi kuten verkossa: kieli · laatu (HDR) · osa · näyte. */
private fun versionNimi(v: JSONObject): String {
    val osat = mutableListOf<String>()
    v.str("language")?.let { osat += Teksti.kieli(it, v.optBoolean("dub")) }
    osat += v.str("quality")?.let { if (v.optBoolean("hdr")) "$it HDR" else it } ?: Teksti.laatuTuntematon
    if (!v.isNull("part")) osat += Teksti.osa(v.optInt("part"))
    if (v.optBoolean("sample")) osat += Teksti.nayte
    return osat.joinToString(" · ")
}

private fun kesto(ticks: Long): String = ((ticks + 300_000_000L) / 600_000_000L).toInt().coerceAtLeast(1).let { Teksti.kesto(it / 60, it % 60) }

/**
 * 0.44.0: sivun valinnat ja paikka (`Navigaattori.kohteet`). Säilyvät toiston yli, kunnes profiili vaihtuu.
 *
 * Ääni ja tekstitys valitaan ennen toistoa. Elokuvalla ja jaksolla raitana (null = profiilin oletus, tekstityksessä
 * -1 = ei tekstitystä), sarjalla ja kaudella kielenä, koska raitojen numerot vaihtelevat jaksoittain. Tarkin voittaa:
 * jakso → kausi → sarja → palvelimen oletus.
 */
class KohdeTila {
    var aani by mutableStateOf<Int?>(null)
    var teksti by mutableStateOf<Int?>(null)
    var sarjaAani by mutableStateOf<String?>(null)
    var sarjaTeksti by mutableStateOf<String?>(null)
    var kaudet by mutableStateOf<Map<String, Pair<String?, String?>>>(emptyMap())
    var jaksot by mutableStateOf<Map<String, Pair<Int?, Int?>>>(emptyMap())
    /** Avoin kausi ja viimeksi toistettu jakso. */
    var kausi: String? = null
    var jakso: String? = null
}

/** beta.18: traileri avautuu television YouTube-sovelluksessa (selainosoite varalla). */
private fun avaaTraileri(ctx: Context, youtubeId: String): Boolean {
    val yritykset = listOf(
        Intent(Intent.ACTION_VIEW, Uri.parse("vnd.youtube:$youtubeId")),
        Intent(Intent.ACTION_VIEW, Uri.parse("https://www.youtube.com/watch?v=$youtubeId")),
    )
    for (i in yritykset) {
        try {
            ctx.startActivity(i.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
            return true
        } catch (_: ActivityNotFoundException) {
        }
    }
    return false
}

@Composable
fun KohdeRuutu(id: String) {
    val api = LocalApi.current
    val nav = LocalNav.current
    val kuvat = LocalKuvat.current
    var kohde by remember(id) { mutableStateOf<JSONObject?>(null) }
    var kaudet by remember(id) { mutableStateOf<List<JSONObject>>(emptyList()) }
    var kausi by remember(id) { mutableStateOf<String?>(null) }
    var jaksot by remember(id) { mutableStateOf<List<JSONObject>>(emptyList()) }
    var virhe by remember(id) { mutableStateOf<String?>(null) }
    var suosikki by remember(id) { mutableStateOf(false) }
    var traileri by remember(id) { mutableStateOf<String?>(null) }
    var traileriVirhe by remember(id) { mutableStateOf(false) }
    // TV beta.49 (ydin 1.4): oma arvio. Kenttä puuttuu vanhalta ytimeltä ja jaksoilta: ei painikkeita.
    var arvioKaytossa by remember(id) { mutableStateOf(false) }
    var arvio by remember(id) { mutableStateOf<Int?>(null) }
    var arvioVirhe by remember(id) { mutableStateOf(false) }
    // TV beta.50 (ydin 1.5): lisämateriaalit (kirjaston videot ja YouTube). Vanha ydin: ei riviä.
    var lisat by remember(id) { mutableStateOf<List<JSONObject>>(emptyList()) }
    var lisaVirhe by remember(id) { mutableStateOf(false) }
    // TV beta.51 (ydin 1.6): puuttuvat jaksot (Sonarr) ja niiden pyytäminen. Vanha ydin: ei riviä.
    var puuttuvat by remember(id) { mutableStateOf<JSONObject?>(null) }
    var pyynto by remember(id) { mutableStateOf("") }
    // 0.44.0 (päätös 11.12.2026): ääni ja tekstitys valitaan ennen toistoa; sarjalle, kaudelle ja jaksolle (pitkä
    // OK-painallus jaksokortissa). `valikko` = avoin valintaikkuna.
    val t = remember(id) { nav.kohteet.getOrPut(id) { KohdeTila() } }
    var valAani by t::aani
    var valTeksti by t::teksti
    var sarjaAani by t::sarjaAani
    var sarjaTeksti by t::sarjaTeksti
    var kausiValinnat by t::kaudet
    var jaksoValinnat by t::jaksot
    var valikko by remember(id) { mutableStateOf<String?>(null) }
    /** Jaksojen raidat (jakson tunniste → palvelimen `media`-yhteenveto). */
    var raidat by remember(id) { mutableStateOf<Map<String, JSONObject?>>(emptyMap()) }
    var avoinJakso by remember(id) { mutableStateOf<JSONObject?>(null) }
    val scope = rememberCoroutineScope()
    val ctx = LocalContext.current

    LaunchedEffect(id) {
        try {
            val k = api.item(id)
            kohde = k
            suosikki = k.optJSONObject("userData")?.optBoolean("favorite") ?: false
            arvioKaytossa = k.has("omaArvio")
            arvio = if (k.isNull("omaArvio")) null else k.optInt("omaArvio")
            if (k.optString("type") == "movie" || k.optString("type") == "series") {
                scope.launch { traileri = runCatching { api.trailer(id) }.getOrNull() }
                scope.launch {
                    val l = api.lisamateriaalit(id)
                    lisat = l?.optJSONArray("kirjasto")?.objects().orEmpty() + l?.optJSONArray("youtube")?.objects().orEmpty()
                }
            }
            if (k.optString("type") == "series") {
                scope.launch { puuttuvat = api.puuttuvat(id)?.takeIf { it.optBoolean("tuettu") } }
                kaudet = api.seasons(id).objects()
                // Soittimesta palatessa sama kausi, muuten ensimmäinen kesken oleva tai katsomaton.
                kausi = kaudet.firstOrNull { it.optString("id") == t.kausi }?.optString("id")
                    ?: kaudet.firstOrNull { (it.optJSONObject("userData")?.optInt("unplayed", 0) ?: 0) > 0 }?.optString("id")
                    ?: kaudet.firstOrNull()?.optString("id")
            }
        } catch (e: Exception) {
            virhe = Teksti.virhe
        }
    }
    LaunchedEffect(kausi) {
        val s = kausi ?: return@LaunchedEffect
        t.kausi = s
        jaksot = runCatching { api.episodes(id, s).objects() }.getOrDefault(emptyList())
        // 0.44.0: kauden ensimmäisen jakson raidat valintojen kieliksi (sarja ja kausi).
        jaksot.firstOrNull()?.optString("id")?.let { eid ->
            if (eid !in raidat) raidat = raidat + (eid to runCatching { api.item(eid).optJSONObject("media") }.getOrNull())
        }
    }

    val k = kohde
    if (k == null) {
        Viesti(virhe ?: Teksti.ladataan)
        return
    }
    val toista = remember { FocusRequester() }
    // Sarjan sivun ylin painike: kohdistus, jos kausirivi ei mahdu ruudulle.
    val ylin = remember { FocusRequester() }
    val jaksoFokus = remember { FocusRequester() }
    val kausiTila = rememberLazyListState()
    val jaksoTila = rememberLazyListState()
    val sarja = k.optString("type") == "series"
    val tausta = k.kuva("backdrop", "still", "thumb")

    Box(Modifier.fillMaxSize()) {
        if (tausta != null) {
            AsyncImage(api.url(koko(tausta, 1280)), imageLoader = kuvat, contentDescription = null, contentScale = ContentScale.Crop, modifier = Modifier.fillMaxSize())
            Box(Modifier.fillMaxSize().background(Brush.horizontalGradient(listOf(Vari.yo, Vari.yo.copy(alpha = 0.85f), Color.Transparent))))
            Box(Modifier.fillMaxSize().background(Brush.verticalGradient(listOf(Color.Transparent, Vari.yo), startY = 300f)))
        }
        // beta.17: vaakareunus kohteittain, jotta Rivi-osat (omalla 48 dp:n reunuksellaan) asettuvat samaan linjaan.
        LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(top = 64.dp, bottom = 32.dp)) {
            item {
                Column(Modifier.padding(horizontal = 48.dp).fillMaxWidth(0.55f), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    k.str("seriesName")?.let { Text(it, color = Vari.kuura, style = MaterialTheme.typography.titleMedium) }
                    Text(k.otsikko(), style = MaterialTheme.typography.displaySmall, color = Vari.lumi)
                    val tiedot = listOfNotNull(
                        if (k.isNull("year")) null else k.optInt("year").toString(),
                        k.str("officialRating"),
                        if (k.isNull("runtimeTicks")) null else kesto(k.optLong("runtimeTicks")),
                        k.optJSONArray("genres")?.let { g -> (0 until minOf(g.length(), 3)).joinToString(", ") { g.optString(it) } }?.ifEmpty { null },
                    )
                    Text(tiedot.joinToString("  ·  "), color = Vari.kuura)
                    k.str("overview")?.let { Text(it, color = Vari.lumi, maxLines = 6, overflow = TextOverflow.Ellipsis) }
                    val versiot = k.optJSONArray("versions")?.objects().orEmpty()
                    if (!sarja && versiot.size > 1) {
                        Text(Teksti.versio, color = Vari.kuura, style = MaterialTheme.typography.labelLarge, modifier = Modifier.padding(top = 4.dp))
                        LazyRow(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                            items(versiot, key = { it.optString("id") }) { v ->
                                val tama = v.optBoolean("current")
                                FilterChip(
                                    selected = tama,
                                    onClick = { if (!tama) nav.korvaa(Ruutu.Kohde(v.getString("id"))) },
                                    colors = sirunVarit(),
                                ) {
                                    Column {
                                        Text(versionNimi(v))
                                        v.str("hint")?.let { Text(it, maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.labelSmall) }
                                    }
                                }
                            }
                        }
                    }
                    // beta.17: Oma lista (profiilin Jellyfin-suosikki).
                    val listaNappi: @Composable () -> Unit = {
                        OutlinedButton(onClick = {
                            scope.launch { suosikki = runCatching { api.favorite(id, !suosikki) }.getOrDefault(suosikki) }
                        }, modifier = Modifier.focusRequester(ylin)) { Text(if (suosikki) Teksti.omallaListalla else Teksti.omalleListalle) }
                    }
                    // beta.18: traileri (YouTube-sovellus).
                    val traileriNappi: @Composable () -> Unit = {
                        traileri?.let { t ->
                            OutlinedButton(onClick = { traileriVirhe = !avaaTraileri(ctx, t) }) { Text(Teksti.traileri) }
                        }
                    }
                    if (!sarja) {
                        val alku = k.alkukohta()
                        Row(horizontalArrangement = Arrangement.spacedBy(12.dp), modifier = Modifier.padding(top = 8.dp)) {
                            if (alku > 0) {
                                Button(onClick = { nav.mene(Ruutu.Toisto(id, alku, aani = valAani, teksti = valTeksti)) }, modifier = Modifier.focusRequester(toista)) { Text(Teksti.jatka) }
                                Button(onClick = { nav.mene(Ruutu.Toisto(id, 0, aani = valAani, teksti = valTeksti)) }) { Text(Teksti.alusta) }
                            } else {
                                Button(onClick = { nav.mene(Ruutu.Toisto(id, 0, aani = valAani, teksti = valTeksti)) }, modifier = Modifier.focusRequester(toista)) { Text(Teksti.toista) }
                            }
                            listaNappi()
                            traileriNappi()
                        }
                        // 0.44.0: ääni- ja tekstitysvalinta heti toistopainikkeiden alla (kaukosäätimellä alas).
                        val raidat = aaniValinnat(k)
                        val tekstit = tekstiValinnat(k)
                        if (raidat.size > 1 || tekstit.isNotEmpty()) {
                            Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                                if (raidat.size > 1) {
                                    OutlinedButton(onClick = { valikko = "aani" }) {
                                        Text("${Teksti.aaniraita}: " + (raidat.find { it.optInt("index", -9) == valAani }?.let { aaniNimi(it) } ?: Teksti.valintaOletus), maxLines = 1, overflow = TextOverflow.Ellipsis)
                                    }
                                }
                                if (tekstit.isNotEmpty()) {
                                    OutlinedButton(onClick = { valikko = "teksti" }) {
                                        val nimi = when (valTeksti) {
                                            null -> Teksti.valintaOletus
                                            -1 -> Teksti.tekstitysPois
                                            else -> tekstit.find { it.optInt("index", -9) == valTeksti }?.let { tekstiNimi(it) } ?: Teksti.valintaOletus
                                        }
                                        Text("${Teksti.tekstitys}: $nimi", maxLines = 1, overflow = TextOverflow.Ellipsis)
                                    }
                                }
                            }
                        }
                    } else {
                        Row(horizontalArrangement = Arrangement.spacedBy(12.dp), modifier = Modifier.padding(top = 8.dp)) {
                            listaNappi()
                            traileriNappi()
                        }
                        // 0.44.0: koko sarjan ääni ja tekstitys (kielenä).
                        val m = jaksot.firstOrNull()?.optString("id")?.let { raidat[it] }
                        KieliNapit(Teksti.kokoSarja, aaniKielet(m), tekstiKielet(m), sarjaAani, sarjaTeksti, Teksti.valintaOletus,
                            onAani = { valikko = "s-aani" }, onTeksti = { valikko = "s-teksti" })
                    }
                    if (arvioKaytossa) {
                        // Sama painike koko ajan (ei vaihdeta Button/OutlinedButton), jotta kohdistus pysyy painalluksessa.
                        Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                            listOf(-1 to Teksti.arvioAlas, 1 to Teksti.arvioYlos, 2 to Teksti.arvioRakastin).forEach { (a, nimi) ->
                                OutlinedButton(onClick = {
                                    val vanha = arvio
                                    val uusi = if (vanha == a) null else a
                                    arvio = uusi
                                    arvioVirhe = false
                                    scope.launch {
                                        if (runCatching { api.arvio(id, uusi) }.isFailure) {
                                            arvio = vanha
                                            arvioVirhe = true
                                        }
                                    }
                                }) { Text(if (arvio == a) "✓  $nimi" else nimi) }
                            }
                        }
                        if (arvioVirhe) Text(Teksti.arvioVirhe, color = Vari.kuura)
                    }
                    if (traileriVirhe) Text(Teksti.eiYoutubea, color = Vari.kuura)
                }
            }
            if (sarja && kaudet.isNotEmpty()) {
                item {
                    LazyRow(
                        state = kausiTila,
                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                        contentPadding = PaddingValues(horizontal = 48.dp),
                        modifier = Modifier.padding(top = 24.dp),
                    ) {
                        items(kaudet, key = { it.optString("id") }) { s ->
                            FilterChip(
                                selected = s.optString("id") == kausi,
                                onClick = { kausi = s.optString("id") },
                                modifier = if (s.optString("id") == kausi) Modifier.focusRequester(toista) else Modifier,
                                colors = sirunVarit(),
                            ) { Text(s.optString("name")) }
                        }
                    }
                }
                item {
                    LazyRow(
                        state = jaksoTila,
                        horizontalArrangement = Arrangement.spacedBy(16.dp),
                        contentPadding = PaddingValues(horizontal = 48.dp),
                        modifier = Modifier.padding(top = 16.dp),
                    ) {
                        items(jaksot, key = { it.optString("id") }) { e ->
                            val eid = e.getString("id")
                            val oma = jaksoValinnat[eid]
                            Box(if (eid == t.jakso) Modifier.focusRequester(jaksoFokus) else Modifier) {
                                Kortti(e, leveä = true, leveys = 280.dp, onLongClick = {
                                    avoinJakso = e
                                    if (eid !in raidat) scope.launch { raidat = raidat + (eid to runCatching { api.item(eid).optJSONObject("media") }.getOrNull()) }
                                }) {
                                    t.jakso = eid
                                    nav.mene(jaksonToisto(e, oma, kausiValinnat[kausi], sarjaAani, sarjaTeksti))
                                }
                            }
                        }
                    }
                }
                item {
                    Column(Modifier.padding(horizontal = 48.dp, vertical = 8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        // 0.44.0: kauden ääni ja tekstitys (vain kun kausia on useampi) ja vihje jakson omasta valinnasta.
                        val m = jaksot.firstOrNull()?.optString("id")?.let { raidat[it] }
                        if (kaudet.size > 1) {
                            val kv = kausiValinnat[kausi]
                            val nimi = kaudet.firstOrNull { it.optString("id") == kausi }?.optString("name") ?: ""
                            KieliNapit(nimi, aaniKielet(m), tekstiKielet(m), kv?.first, kv?.second,
                                if (sarjaAani != null || sarjaTeksti != null) Teksti.kutenSarjassa else Teksti.valintaOletus,
                                onAani = { valikko = "k-aani" }, onTeksti = { valikko = "k-teksti" })
                        }
                        Text(Teksti.jaksoVihje, color = Vari.kuura, style = MaterialTheme.typography.labelLarge)
                    }
                }
            }
            // TV beta.51: puuttuvat jaksot jaksorivin alla (määrä, jaksot ja pyyntöpainike).
            val pj = puuttuvat?.optJSONArray("puuttuvat")?.objects().orEmpty()
            if (sarja && pj.isNotEmpty()) {
                item {
                    PuuttuvatRivi(
                        jaksot = pj,
                        voiPyytaa = puuttuvat?.optBoolean("voiPyytaa") == true && pyynto.isEmpty(),
                        pyydetty = pyynto == "ok" || puuttuvat?.isNull("pyydetty") == false,
                        virhe = pyynto == "virhe",
                        kaynnissa = pyynto == "haku",
                    ) {
                        pyynto = "haku"
                        scope.launch {
                            pyynto = if (api.pyydaPuuttuvat(id)) "ok" else "virhe"
                            if (pyynto == "ok") api.puuttuvat(id)?.takeIf { it.optBoolean("tuettu") }?.let { puuttuvat = it }
                        }
                    }
                }
            }
            // TV beta.50: lisämateriaalit ennen jatko-osia kuten verkossa. Kirjaston video soittimeen, YouTube-video
            // television YouTube-sovellukseen (kuten traileri).
            if (lisat.isNotEmpty()) {
                item {
                    LisaRivi(lisat, if (lisaVirhe) Teksti.eiYoutubeaVideo else null) { l ->
                        val yt = l.str("youtubeId")
                        if (yt != null) lisaVirhe = !avaaTraileri(ctx, yt) else nav.mene(Ruutu.Toisto(l.getString("id"), l.alkukohta()))
                    }
                }
            }
            // beta.17: jatko-osat (saman TMDb-kokoelman elokuvat) ja samankaltaiset kuten verkossa.
            val kokoelma = k.optJSONArray("collection")?.objects().orEmpty()
            val samat = k.optJSONArray("similar")?.objects().orEmpty()
            if (kokoelma.isNotEmpty()) {
                item { Rivi(Teksti.samassaSarjassa, kokoelma) { avaa(nav, it) } }
            }
            if (samat.isNotEmpty()) {
                item { Rivi(Teksti.samankaltaisia, samat) { avaa(nav, it) } }
            }
        }
    }
    // Kohdistus kerran, kun sivu on ladattu: elokuvalla Toista, sarjalla soittimesta palatessa sama jakso, muuten avoin
    // kausi. Molemmat rivit vieritetään ensin kohdalleen, koska ruudun ulkopuolista ei voi kohdistaa.
    var kohdistettu by remember(id) { mutableStateOf(false) }
    LaunchedEffect(k, kaudet, jaksot) {
        if (kohdistettu) return@LaunchedEffect
        if (sarja) {
            if (kaudet.isEmpty()) return@LaunchedEffect
            kausiTila.scrollToItem((kaudet.indexOfFirst { it.optString("id") == kausi } - 1).coerceAtLeast(0))
            if (t.jakso != null) {
                if (jaksot.isEmpty()) return@LaunchedEffect
                val i = jaksot.indexOfFirst { it.optString("id") == t.jakso }
                if (i >= 0) {
                    jaksoTila.scrollToItem(i)
                    if (jaksoFokus.kohdista()) {
                        kohdistettu = true
                        return@LaunchedEffect
                    }
                }
            }
        }
        if (!toista.kohdista() && sarja) ylin.kohdista()
        kohdistettu = true
    }
    val kieliM = jaksot.firstOrNull()?.optString("id")?.let { raidat[it] }
    val kausiNyt = kausi
    when (valikko) {
        "s-aani", "k-aani" -> ValintaIkkuna(
            otsikko = "${Teksti.aaniraita} – " + if (valikko == "s-aani") Teksti.kokoSarja else (kaudet.firstOrNull { it.optString("id") == kausiNyt }?.optString("name") ?: ""),
            vaihtoehdot = listOf<Pair<String?, String>>(null to (if (valikko == "k-aani" && sarjaAani != null) Teksti.kutenSarjassa else Teksti.valintaOletus)) +
                aaniKielet(kieliM).map { it.first to kieliNimi(it.first) },
            valittu = if (valikko == "s-aani") sarjaAani else kausiValinnat[kausiNyt]?.first,
            onValitse = { v ->
                if (valikko == "s-aani") sarjaAani = v
                else if (kausiNyt != null) kausiValinnat = kausiValinnat + (kausiNyt to (v to kausiValinnat[kausiNyt]?.second))
                valikko = null
            },
            onSulje = { valikko = null },
        )
        "s-teksti", "k-teksti" -> ValintaIkkuna(
            otsikko = "${Teksti.tekstitys} – " + if (valikko == "s-teksti") Teksti.kokoSarja else (kaudet.firstOrNull { it.optString("id") == kausiNyt }?.optString("name") ?: ""),
            vaihtoehdot = listOf<Pair<String?, String>>(null to (if (valikko == "k-teksti" && sarjaTeksti != null) Teksti.kutenSarjassa else Teksti.valintaOletus), EI_TEKSTIA to Teksti.tekstitysPois) +
                tekstiKielet(kieliM).map { it.first to kieliNimi(it.first) },
            valittu = if (valikko == "s-teksti") sarjaTeksti else kausiValinnat[kausiNyt]?.second,
            onValitse = { v ->
                if (valikko == "s-teksti") sarjaTeksti = v
                else if (kausiNyt != null) kausiValinnat = kausiValinnat + (kausiNyt to (kausiValinnat[kausiNyt]?.first to v))
                valikko = null
            },
            onSulje = { valikko = null },
        )
        "aani" -> ValintaIkkuna(
            otsikko = Teksti.aaniraita,
            vaihtoehdot = listOf<Pair<Int?, String>>(null to Teksti.valintaOletus) + aaniValinnat(k).map { it.optInt("index") to aaniNimi(it) },
            valittu = valAani,
            onValitse = { valAani = it; valikko = null },
            onSulje = { valikko = null },
        )
        "teksti" -> ValintaIkkuna(
            otsikko = Teksti.tekstitys,
            vaihtoehdot = listOf<Pair<Int?, String>>(null to Teksti.valintaOletus, -1 to Teksti.tekstitysPois) + tekstiValinnat(k).map { it.optInt("index") to tekstiNimi(it) },
            valittu = valTeksti,
            onValitse = { valTeksti = it; valikko = null },
            onSulje = { valikko = null },
        )
    }
    avoinJakso?.let { e ->
        val eid = e.getString("id")
        val m = raidat[eid]
        val oma = jaksoValinnat[eid] ?: (null to null)
        JaksoIkkuna(
            otsikko = e.otsikko(),
            ladataan = eid !in raidat,
            aanet = listOf<Pair<Int?, String>>(null to Teksti.valintaOletus) + mediaRaidat(m, "audio").map { it.optInt("index") to aaniNimi(it) },
            tekstit = listOf<Pair<Int?, String>>(null to Teksti.valintaOletus, -1 to Teksti.tekstitysPois) + mediaRaidat(m, "subtitles").map { it.optInt("index") to tekstiNimi(it) },
            aani = oma.first,
            teksti = oma.second,
            onAani = { jaksoValinnat = jaksoValinnat + (eid to (it to oma.second)) },
            onTeksti = { jaksoValinnat = jaksoValinnat + (eid to (oma.first to it)) },
            onToista = {
                avoinJakso = null
                t.jakso = eid
                nav.mene(jaksonToisto(e, jaksoValinnat[eid], kausiValinnat[kausi], sarjaAani, sarjaTeksti))
            },
            onSulje = { avoinJakso = null },
        )
    }
}

/** 0.44.0: jakson toisto valinnoilla; jakson oma raita voittaa kauden ja sarjan kielen. */
private fun jaksonToisto(e: JSONObject, oma: Pair<Int?, Int?>?, kausi: Pair<String?, String?>?, sarjaAani: String?, sarjaTeksti: String?) =
    Ruutu.Toisto(
        e.getString("id"), e.alkukohta(),
        aani = oma?.first, teksti = oma?.second,
        aaniKieli = kausi?.first ?: sarjaAani, tekstiKieli = kausi?.second ?: sarjaTeksti,
    )

private fun kieliNimi(avain: String): String {
    val osat = avain.split(":")
    val nimi = Teksti.kieli(osat[0], false)
    return when (osat.getOrNull(1)) {
        "descriptive" -> "$nimi – ${Teksti.kuvailutulkkaus}"
        "commentary" -> "$nimi – ${Teksti.kommenttiraita}"
        else -> nimi
    }
}

/** 0.44.0: "Koko sarja · Ääniraita: suomi" ja "Tekstitys: Oletus" -painikkeet. */
@Composable
private fun KieliNapit(
    otsikko: String,
    aanet: List<Pair<String, JSONObject>>,
    tekstit: List<Pair<String, JSONObject>>,
    aani: String?,
    teksti: String?,
    oletus: String,
    onAani: () -> Unit,
    onTeksti: () -> Unit,
) {
    if (aanet.size <= 1 && tekstit.isEmpty()) return
    Row(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
        Text(otsikko, color = Vari.kuura, style = MaterialTheme.typography.labelLarge)
        if (aanet.size > 1) {
            OutlinedButton(onClick = onAani) {
                Text("${Teksti.aaniraita}: " + (aani?.let(::kieliNimi) ?: oletus), maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
        if (tekstit.isNotEmpty()) {
            OutlinedButton(onClick = onTeksti) {
                val nimi = when (teksti) {
                    null -> oletus
                    EI_TEKSTIA -> Teksti.tekstitysPois
                    else -> kieliNimi(teksti)
                }
                Text("${Teksti.tekstitys}: $nimi", maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
    }
}

/** 0.44.0: jakson oma ääni ja tekstitys (pitkä OK-painallus): valinnat merkitään ✓:llä, Toista aloittaa. */
@Composable
private fun JaksoIkkuna(
    otsikko: String,
    ladataan: Boolean,
    aanet: List<Pair<Int?, String>>,
    tekstit: List<Pair<Int?, String>>,
    aani: Int?,
    teksti: Int?,
    onAani: (Int?) -> Unit,
    onTeksti: (Int?) -> Unit,
    onToista: () -> Unit,
    onSulje: () -> Unit,
) {
    val fokus = remember { FocusRequester() }
    Ikkuna(onSulje) {
        Text(otsikko, style = MaterialTheme.typography.headlineSmall, color = Vari.lumi, maxLines = 1, overflow = TextOverflow.Ellipsis)
        Spacer(Modifier.height(14.dp))
        Button(onClick = onToista, modifier = Modifier.width(560.dp).focusRequester(fokus), scale = ButtonDefaults.scale(focusedScale = 1.03f)) { Text(Teksti.toista) }
        Spacer(Modifier.height(10.dp))
        if (ladataan) {
            Text(Teksti.ladataan, color = Vari.kuura)
        } else {
            LazyColumn(Modifier.heightIn(max = 340.dp)) {
                if (aanet.size > 2) {
                    item { Text(Teksti.aaniraita, color = Vari.kuura, modifier = Modifier.padding(top = 6.dp)) }
                    items(aanet.size) { n ->
                        val (i, nimi) = aanet[n]
                        OutlinedButton(onClick = { onAani(i) }, modifier = Modifier.width(560.dp).padding(vertical = 3.dp), scale = ButtonDefaults.scale(focusedScale = 1.03f)) {
                            Text((if (i == aani) "✓  " else "") + nimi, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        }
                    }
                }
                if (tekstit.size > 2) {
                    item { Text(Teksti.tekstitys, color = Vari.kuura, modifier = Modifier.padding(top = 10.dp)) }
                    items(tekstit.size) { n ->
                        val (i, nimi) = tekstit[n]
                        OutlinedButton(onClick = { onTeksti(i) }, modifier = Modifier.width(560.dp).padding(vertical = 3.dp), scale = ButtonDefaults.scale(focusedScale = 1.03f)) {
                            Text((if (i == teksti) "✓  " else "") + nimi, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        }
                    }
                }
            }
        }
        LaunchedEffect(Unit) { fokus.kohdista() }
    }
}

/** 0.44.0: ytimen `media`-yhteenvedon raidat, joilla on indeksi (ydin 1.16.2; vanhempi ydin → ei valintaa). */
private fun aaniValinnat(k: JSONObject): List<JSONObject> =
    k.optJSONObject("media")?.optJSONArray("audio")?.objects().orEmpty().filter { it.has("index") && !it.isNull("index") }

private fun tekstiValinnat(k: JSONObject): List<JSONObject> =
    k.optJSONObject("media")?.optJSONArray("subtitles")?.objects().orEmpty().filter { it.has("index") && !it.isNull("index") }

/**
 * Tekstitysraidan nimi valikoihin: kieli, raidan oma nimi ("Signs") ja tarkenteet: pakotettu, SDH ja kuvatekstityksen
 * muoto. Sama sivulla ennen toistoa ja soittimessa (palvelimen kentät ovat niissä erinimisiä).
 */
internal fun tekstiNimi(s: JSONObject, t: TekstitFi = Teksti): String {
    val koodi = s.str("language")?.takeIf { it != "und" }
    val kieli = koodi?.let { t.kieli(it, false) }
    val tavalliset = koodi?.let {
        listOfNotNull(kieli, kielenNimi(it, Locale.ENGLISH), kielenNimi(it, null), "SDH", "Forced").map { n -> n.lowercase() }
    }.orEmpty()
    val oma = s.str("name")?.trim()?.takeIf { it.isNotEmpty() && it.length <= 40 && it.lowercase() !in tavalliset }
    val nimi = listOfNotNull(kieli, oma).joinToString(" – ").ifEmpty { s.str("title") ?: "–" }
    val tarkenteet = listOfNotNull(
        t.pakotettu.takeIf { s.optBoolean("forced") || s.optBoolean("isForced") },
        "SDH".takeIf { s.optBoolean("hearingImpaired") || s.optBoolean("isHearingImpaired") },
        s.str("format")?.takeIf { it in setOf("pgs", "vobsub", "dvb") }?.uppercase(),
    )
    return nimi + if (tarkenteet.isEmpty()) "" else tarkenteet.joinToString(", ", " (", ")")
}

/** 0.44.0: valintaikkuna kaukosäätimelle (kuten soittimen ääniraitavalikko); nykyinen ✓ ja kohdistettu, Takaisin sulkee. */
@Composable
internal fun <T> ValintaIkkuna(otsikko: String, vaihtoehdot: List<Pair<T, String>>, valittu: T, onValitse: (T) -> Unit, onSulje: () -> Unit) {
    val fokus = remember { FocusRequester() }
    Ikkuna(onSulje) {
        Text(otsikko, style = MaterialTheme.typography.headlineSmall, color = Vari.lumi, maxLines = 1, overflow = TextOverflow.Ellipsis)
        Spacer(Modifier.height(18.dp))
        val alku = vaihtoehdot.indexOfFirst { it.first == valittu }.coerceAtLeast(0)
        // Pitkä lista (kategoriat, kymmenet tekstitykset) avataan nykyisen kohdalta, jotta kohdistus löytää sen.
        LazyColumn(Modifier.heightIn(max = 400.dp), state = rememberLazyListState((alku - 2).coerceAtLeast(0))) {
            items(vaihtoehdot.size) { n ->
                val (i, nimi) = vaihtoehdot[n]
                Button(
                    onClick = { onValitse(i) },
                    modifier = Modifier
                        .width(560.dp)
                        .padding(vertical = 4.dp)
                        .then(if (n == alku) Modifier.focusRequester(fokus) else Modifier),
                    scale = ButtonDefaults.scale(focusedScale = 1.03f),
                ) {
                    Text((if (i == valittu) "✓  " else "") + nimi, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            }
        }
        LaunchedEffect(Unit) { fokus.kohdista() }
    }
}

/**
 * TV beta.51: puuttuvat jaksot: määrä, jaksot lyhyesti ("1x3, 1x7 …") ja pyyntöpainike tai tieto pyynnöstä.
 */
@Composable
private fun PuuttuvatRivi(jaksot: List<JSONObject>, voiPyytaa: Boolean, pyydetty: Boolean, virhe: Boolean, kaynnissa: Boolean, onPyyda: () -> Unit) {
    val luettelo = jaksot.take(12).joinToString(", ") { "${it.optInt("kausi")}x${it.optInt("jakso")}" } + if (jaksot.size > 12) " …" else ""
    Row(
        Modifier.padding(start = 48.dp, end = 48.dp, top = 18.dp),
        horizontalArrangement = Arrangement.spacedBy(18.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f, fill = false)) {
            Text(Teksti.puuttuu(jaksot.size), color = Vari.lumi, style = MaterialTheme.typography.titleMedium)
            Text(luettelo, color = Vari.kuura, style = MaterialTheme.typography.bodySmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
            if (pyydetty) Text(Teksti.puuttuvatPyydetty, color = Vari.kuura, style = MaterialTheme.typography.bodySmall)
            if (virhe) Text(Teksti.puuttuvatVirhe, color = Vari.aurinko, style = MaterialTheme.typography.bodySmall)
        }
        if (!pyydetty && (voiPyytaa || kaynnissa || virhe)) {
            Button(onClick = onPyyda, enabled = !kaynnissa) { Text(Teksti.pyydaPuuttuvat) }
        }
    }
}

/** TV beta.50: lisämateriaalien rivi; `viesti` (esim. YouTube puuttuu) rivin alla. */
@Composable
private fun LisaRivi(lisat: List<JSONObject>, viesti: String?, onClick: (JSONObject) -> Unit) {
    Column(Modifier.padding(vertical = 10.dp)) {
        Text(Teksti.lisamateriaalit, style = MaterialTheme.typography.titleMedium, color = Vari.lumi, modifier = Modifier.padding(start = 48.dp, bottom = 10.dp))
        LazyRow(contentPadding = PaddingValues(horizontal = 48.dp), horizontalArrangement = Arrangement.spacedBy(16.dp)) {
            items(lisat, key = { l -> l.str("youtubeId")?.let { "yt-$it" } ?: l.optString("id") }) { l -> LisaKortti(l) { onClick(l) } }
        }
        viesti?.let { Text(it, color = Vari.kuura, modifier = Modifier.padding(start = 48.dp, top = 8.dp)) }
    }
}

/**
 * TV beta.50: lisämateriaalin kortti (16:9): kuva, nimi ja "YouTube · Kausi 2 · Kulissien takaa · 12 min". Kirjaston
 * videon kuva on sen oma ruutukaappaus (juliste), YouTube-kuva tulee ytimen kautta.
 */
@Composable
private fun LisaKortti(lisa: JSONObject, onClick: () -> Unit) {
    val api = LocalApi.current
    val kuvat = LocalKuvat.current
    val youtube = lisa.str("youtubeId") != null
    val src = if (youtube) lisa.str("kuva") else koko(lisa.kuva("poster", "thumb", "still", "backdrop"), 480)
    val tiedot = listOfNotNull(
        if (youtube) Teksti.youtube else null,
        if (lisa.isNull("kausi")) null else Teksti.kausi(lisa.optInt("kausi")),
        Teksti.lisaLaji(lisa.str("laji")),
        // Alle minuutin kestoa ei näytetä (kuten verkossa).
        if (lisa.isNull("runtimeTicks") || lisa.optLong("runtimeTicks") < 600_000_000L) null else kesto(lisa.optLong("runtimeTicks")),
    ).joinToString(" · ")
    Column(Modifier.width(300.dp)) {
        Card(
            onClick = onClick,
            modifier = Modifier.fillMaxWidth().aspectRatio(16f / 9f),
            colors = CardDefaults.colors(containerColor = Vari.yo2),
            scale = CardDefaults.scale(focusedScale = 1.06f),
        ) {
            Box(Modifier.fillMaxSize()) {
                if (src != null) {
                    AsyncImage(
                        model = api.url(src),
                        imageLoader = kuvat,
                        contentDescription = lisa.optString("name"),
                        contentScale = ContentScale.Crop,
                        modifier = Modifier.fillMaxSize(),
                    )
                } else {
                    Text(lisa.optString("name"), Modifier.padding(12.dp), color = Vari.kuura, maxLines = 4)
                }
                lisa.katsottuOsuus()?.let { p ->
                    Box(Modifier.align(Alignment.BottomStart).fillMaxWidth().height(4.dp).background(Color(0x66000000))) {
                        Box(Modifier.fillMaxWidth(p).height(4.dp).background(Vari.aurinko))
                    }
                }
            }
        }
        Spacer(Modifier.height(6.dp))
        Text(lisa.optString("name"), maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.bodySmall, color = Vari.lumi)
        Text(tiedot, maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.labelSmall, color = Vari.kuura)
    }
}
