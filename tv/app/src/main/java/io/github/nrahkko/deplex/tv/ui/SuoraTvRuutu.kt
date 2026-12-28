package io.github.nrahkko.deplex.tv.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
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
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.tv.material3.Card
import androidx.tv.material3.CardDefaults
import androidx.tv.material3.MaterialTheme
import androidx.tv.material3.Text
import io.github.nrahkko.deplex.tv.data.ApiException
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import org.json.JSONObject
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter


/** Ohjelman alku tai loppu (`2026-10-31T17:00:00.0000000Z`) hetkeksi; virheellinen = null. */
internal fun hetki(s: String?): Instant? = s?.let { runCatching { Instant.parse(it) }.getOrNull() }

internal fun klo(i: Instant?): String = i?.atZone(ZoneId.systemDefault())?.format(Teksti.klo) ?: ""

/** Nykyisen ohjelman kulunut osuus (0–1) tai null. */
internal fun kulunut(ohjelma: JSONObject?, nyt: Instant = Instant.now()): Float? {
    val o = ohjelma ?: return null
    val alku = hetki(o.str("start")) ?: return null
    val loppu = hetki(o.str("end")) ?: return null
    val kesto = loppu.toEpochMilli() - alku.toEpochMilli()
    if (kesto <= 0) return null
    return ((nyt.toEpochMilli() - alku.toEpochMilli()).toFloat() / kesto).coerceIn(0f, 1f)
}

internal fun JSONObject.kanavaTieto() =
    KanavaTieto(optString("id"), str("number"), optString("name"), logo = str("image"), muu = optBoolean("other"))

/**
 * beta.19 (päätös 31.10.2026): suora TV televisiosovelluksessa – kanavalista nykyisine ja
 * seuraavine ohjelmineen. Lista päivittyy minuutin välein. Valinta avaa kanavan toiston,
 * jossa ylös/alas vaihtaa kanavaa tämän listan järjestyksessä.
 *
 * beta.31 (päätös 2.11.2026): yksityiset omat kanavat. Jos tilillä on yksityinen PIN, listan
 * lopussa on rivi "Yksityiset kanavat": OK avaa PIN-ruudun (kaukosäätimen numerot), ja avattuna
 * yksityiset kanavat näkyvät 🔒-merkillä. Avattuna sama rivi lukitsee. Avaus koskee tätä
 * televisiota ja profiilia ja lukittuu ytimessä 30 min viimeisestä käytöstä.
 */
@Composable
fun SuoraTvRuutu() {
    val api = LocalApi.current
    val nav = LocalNav.current
    var kanavat by remember { mutableStateOf<List<JSONObject>?>(null) }
    var virhe by remember { mutableStateOf<String?>(null) }
    var yritys by remember { mutableStateOf(0) }
    val riviFokus = remember { FocusRequester() }
    var yksityiset by remember { mutableStateOf<JSONObject?>(null) }
    var pinAuki by remember { mutableStateOf(false) }
    var pinVirhe by remember { mutableStateOf<String?>(null) }
    var fokusYksityisiin by remember { mutableStateOf(false) }
    val yksFokus = remember { FocusRequester() }
    val listaTila = rememberLazyListState()
    val scope = rememberCoroutineScope()

    LaunchedEffect(yritys) {
        while (true) {
            try {
                val r = api.liveChannelList()
                kanavat = r.optJSONArray("channels")?.objects() ?: emptyList()
                yksityiset = r.optJSONObject("privateChannels")
                virhe = null
            } catch (e: ApiException) {
                if (kanavat == null) virhe = if (e.status == 502) Teksti.moottoriAlhaalla else Teksti.virhe
            } catch (e: Exception) {
                if (kanavat == null) virhe = Teksti.pariVirhe
            }
            delay(60_000)
        }
    }

    if (pinAuki) {
        PinRuutu(Teksti.yksityisetKanavat, pinVirhe, onPeruuta = { pinAuki = false; pinVirhe = null; fokusYksityisiin = true }) { pin ->
            scope.launch {
                try {
                    api.unlockPrivate(pin)
                    pinVirhe = null
                    pinAuki = false
                    fokusYksityisiin = true
                    yritys++
                } catch (e: ApiException) {
                    pinVirhe = when (e.code) {
                        "wrong_pin" -> Teksti.pinYrityksia(e.body?.optInt("remaining") ?: 0)
                        "locked" -> Teksti.yksityisetLukittu
                        else -> Teksti.virhe
                    }
                } catch (e: Exception) {
                    pinVirhe = Teksti.pariVirhe
                }
            }
        }
        return
    }

    val lista = kanavat
    if (lista == null || lista.isEmpty()) {
        Viesti(
            virhe ?: if (lista == null) Teksti.ladataan else Teksti.eiKanavia,
            toiminto = virhe?.let { Teksti.yrita to { yritys++ } },
        )
        return
    }
    val tiedot = remember(lista) { lista.map { it.kanavaTieto() } }
    // 0.44.0: kanavalta palataan sille riville, jota viimeksi katsottiin, ei listan alkuun.
    val rivit = remember(lista) { listOf("opas", "tallenteet") + lista.map { it.optString("id") } }
    val kohde = remember { nav.suoranRivi?.takeIf { it in rivit } ?: rivit[2] }
    fun Modifier.rivi(avain: String) = if (avain == kohde) focusRequester(riviFokus) else this
    fun avaa(avain: String, r: Ruutu) {
        nav.suoranRivi = avain
        nav.mene(r)
    }

    Column(Modifier.fillMaxSize()) {
        Text(
            Teksti.suoraTv,
            style = MaterialTheme.typography.headlineMedium,
            color = Vari.lumi,
            modifier = Modifier.padding(start = 48.dp, top = 32.dp, bottom = 12.dp),
        )
        LazyColumn(
            Modifier.fillMaxSize(),
            state = listaTila,
            contentPadding = PaddingValues(start = 48.dp, end = 48.dp, top = 6.dp, bottom = 32.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            // beta.22: ohjelmaopas listan ylimpänä (ylös ensimmäiseltä kanavalta).
            item(key = "opas") {
                Card(
                    onClick = { avaa("opas", Ruutu.Opas(tiedot)) },
                    modifier = Modifier.fillMaxWidth().height(54.dp).rivi("opas"),
                    colors = CardDefaults.colors(containerColor = Vari.yo1, focusedContainerColor = Vari.yo2),
                    scale = CardDefaults.scale(focusedScale = 1.02f),
                ) {
                    Row(Modifier.fillMaxSize().padding(horizontal = 18.dp), verticalAlignment = Alignment.CenterVertically) {
                        Text("☰", color = Vari.aurinko, style = MaterialTheme.typography.titleLarge, modifier = Modifier.width(56.dp))
                        Text(Teksti.opas, color = Vari.lumi, style = MaterialTheme.typography.titleMedium)
                        Text("  ·  ${Teksti.opasKuvaus}", color = Vari.kuura, style = MaterialTheme.typography.bodyMedium)
                    }
                }
            }
            // 0.44.0: tallenteet ja ajastukset oppaan alla.
            item(key = "tallenteet") {
                Card(
                    onClick = { avaa("tallenteet", Ruutu.Tallenteet) },
                    modifier = Modifier.fillMaxWidth().height(54.dp).rivi("tallenteet"),
                    colors = CardDefaults.colors(containerColor = Vari.yo1, focusedContainerColor = Vari.yo2),
                    scale = CardDefaults.scale(focusedScale = 1.02f),
                ) {
                    Row(Modifier.fillMaxSize().padding(horizontal = 18.dp), verticalAlignment = Alignment.CenterVertically) {
                        Text("●", color = Vari.aurinko, style = MaterialTheme.typography.titleLarge, modifier = Modifier.width(56.dp))
                        Text(Teksti.tallenteet, color = Vari.lumi, style = MaterialTheme.typography.titleMedium)
                        Text("  ·  ${Teksti.tallenteetKuvaus}", color = Vari.kuura, style = MaterialTheme.typography.bodyMedium)
                    }
                }
            }
            itemsIndexed(lista, key = { _, c -> c.optString("id") }) { i, c ->
                // beta.28: omat kanavat (beta.27, numerot 500–699) omana ryhmänään kuten verkkosivulla.
                val edellinen = lista.getOrNull(i - 1)
                val otsikko = when {
                    c.optBoolean("own") && edellinen?.optBoolean("own") != true -> Teksti.omatKanavat
                    c.optBoolean("other") && !c.optBoolean("own") && edellinen?.optBoolean("other") == false -> Teksti.muutKanavat
                    else -> null
                }
                if (otsikko != null) {
                    Text(
                        otsikko,
                        color = Vari.kuura,
                        style = MaterialTheme.typography.titleSmall,
                        modifier = Modifier.padding(top = 14.dp, bottom = 2.dp),
                    )
                }
                val nyt = c.optJSONObject("now")
                val seuraava = c.optJSONArray("upcoming")?.objects()?.firstOrNull()
                Card(
                    onClick = { avaa(c.optString("id"), Ruutu.Kanava(tiedot, i)) },
                    modifier = Modifier.fillMaxWidth().height(96.dp).rivi(c.optString("id")),
                    colors = CardDefaults.colors(containerColor = Vari.yo1, focusedContainerColor = Vari.yo2),
                    scale = CardDefaults.scale(focusedScale = 1.02f),
                ) {
                    Row(Modifier.fillMaxSize().padding(horizontal = 18.dp), verticalAlignment = Alignment.CenterVertically) {
                        Text(c.str("number") ?: "", color = Vari.aurinko, style = MaterialTheme.typography.titleLarge, modifier = Modifier.width(56.dp))
                        KanavaLogo(c.str("image"), c.optString("name"), Modifier.size(width = 120.dp, height = 68.dp))
                        Column(Modifier.weight(1f).padding(start = 20.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                            Text(
                                (if (c.optBoolean("private")) "🔒 " else "") + c.optString("name"),
                                color = Vari.kuura,
                                style = MaterialTheme.typography.labelMedium,
                                maxLines = 1,
                            )
                            if (nyt != null) {
                                Row(verticalAlignment = Alignment.CenterVertically) {
                                    Text(
                                        "${klo(hetki(nyt.str("start")))}–${klo(hetki(nyt.str("end")))}  ",
                                        color = Vari.kuura,
                                        style = MaterialTheme.typography.bodySmall,
                                    )
                                    Text(nyt.optString("name"), color = Vari.lumi, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                                }
                                kulunut(nyt)?.let { p ->
                                    Box(Modifier.fillMaxWidth(0.6f).height(3.dp).background(Color(0x33FFFFFF))) {
                                        Box(Modifier.fillMaxWidth(p).fillMaxHeight().background(Vari.aurinko))
                                    }
                                }
                            } else if (c.has("works") && !c.optBoolean("works", true)) {
                                // beta.32: oman kanavan toistokoe epäonnistui – syy näkyviin (vikailmoitukset 2.11.2026).
                                Text(
                                    "${Teksti.eiToistu}: ${c.str("problem") ?: ""}",
                                    color = Vari.kuura,
                                    style = MaterialTheme.typography.bodyMedium,
                                    maxLines = 2,
                                    overflow = TextOverflow.Ellipsis,
                                )
                            } else {
                                Text(Teksti.ohjelmatonta, color = Vari.kuura, style = MaterialTheme.typography.bodyMedium)
                            }
                        }
                        if (seuraava != null) {
                            Text(
                                Teksti.seuraavaksiKlo(klo(hetki(seuraava.str("start"))), seuraava.optString("name")),
                                color = Vari.kuura,
                                style = MaterialTheme.typography.bodySmall,
                                maxLines = 2,
                                overflow = TextOverflow.Ellipsis,
                                modifier = Modifier.width(260.dp).padding(start = 16.dp),
                            )
                        }
                    }
                }
            }
            // beta.31: yksityisten kanavien avaus tai lukitus listan lopussa.
            val yks = yksityiset
            if (yks?.optBoolean("available") == true) {
                item(key = "yksityiset") {
                    val auki = yks.optBoolean("unlocked")
                    Card(
                        onClick = {
                            if (auki) {
                                scope.launch {
                                    api.lockPrivate()
                                    yritys++
                                }
                            } else {
                                pinVirhe = null
                                pinAuki = true
                            }
                        },
                        modifier = Modifier.fillMaxWidth().height(64.dp).focusRequester(yksFokus),
                        colors = CardDefaults.colors(containerColor = Vari.yo1, focusedContainerColor = Vari.yo2),
                        scale = CardDefaults.scale(focusedScale = 1.02f),
                    ) {
                        Row(Modifier.fillMaxSize().padding(horizontal = 18.dp), verticalAlignment = Alignment.CenterVertically) {
                            Text(if (auki) "🔓" else "🔒", color = Vari.aurinko, style = MaterialTheme.typography.titleLarge, modifier = Modifier.width(56.dp))
                            Text(Teksti.yksityisetKanavat, color = Vari.lumi, style = MaterialTheme.typography.titleMedium)
                            Text(
                                "  ·  " + if (auki) Teksti.yksityisetAuki(klo(hetki(yks.str("until")))) else Teksti.yksityisetAvaa,
                                color = Vari.kuura,
                                style = MaterialTheme.typography.bodyMedium,
                            )
                        }
                    }
                }
            }
        }
    }
    LaunchedEffect(Unit) {
        if (fokusYksityisiin) {
            // Paluu PIN-ruudulta: kohdistus takaisin yksityisten riville (listan loppu).
            fokusYksityisiin = false
            listaTila.scrollToItem(lista.size + 1)
            if (yksFokus.kohdista()) return@LaunchedEffect
        }
        val n = rivit.indexOf(kohde)
        if (n > 3) listaTila.scrollToItem(n - 1)
        riviFokus.kohdista()
    }
}
