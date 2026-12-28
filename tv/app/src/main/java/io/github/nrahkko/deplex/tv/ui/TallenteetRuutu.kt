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
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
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
import kotlinx.coroutines.launch
import org.json.JSONObject
import java.time.Instant
import java.time.ZoneId

/** Jatketaan kohdasta, jos tallennetta on katsottu yli puoli minuuttia eikä se ole katsottu loppuun. */
private const val JATKA_TICKS = 30L * 10_000_000L

/**
 * 0.44.0 (päätös 12.12.2026, ehdotelman P1 ja päätös 4 B): tallenteet televisiossa. Suora TV → Tallenteet
 * näyttää valmiit ja käynnissä olevat tallenteet sekä ajastetut tallennukset. OK tallenteen kohdalla aloittaa
 * toiston (jatkaa kohdasta). Oikealla oleva painike poistaa tallenteen tai peruu ajastuksen: ensimmäinen OK
 * kysyy vahvistuksen, toinen tekee sen. Poisto ja peruutus näkyvät vain profiileille, jotka saavat hallita
 * tallennuksia (ydin: aikuiset).
 */
@Composable
fun TallenteetRuutu() {
    val api = LocalApi.current
    val nav = LocalNav.current
    val scope = rememberCoroutineScope()
    var tallenteet by remember { mutableStateOf<List<JSONObject>?>(null) }
    var ajastukset by remember { mutableStateOf<List<JSONObject>>(emptyList()) }
    var saaHallita by remember { mutableStateOf(false) }
    var virhe by remember { mutableStateOf<String?>(null) }
    var huomio by remember { mutableStateOf<String?>(null) }
    var varmistus by remember { mutableStateOf<String?>(null) }
    var yritys by remember { mutableStateOf(0) }
    val ensimmainen = remember { FocusRequester() }

    LaunchedEffect(yritys) {
        try {
            val r = api.recordings()
            saaHallita = r.optBoolean("canDelete")
            val nyt = Instant.now()
            ajastukset = runCatching { api.timers().optJSONArray("timers")?.objects() }.getOrNull()
                ?.filter { (hetki(it.str("end")) ?: Instant.MAX).isAfter(nyt) }
                ?.sortedBy { it.str("start") ?: "" }
                ?: emptyList()
            tallenteet = r.optJSONArray("items")?.objects() ?: emptyList()
            virhe = null
        } catch (e: ApiException) {
            if (tallenteet == null) virhe = if (e.status == 502) Teksti.moottoriAlhaalla else Teksti.virhe
        } catch (e: Exception) {
            if (tallenteet == null) virhe = Teksti.pariVirhe
        }
    }

    val lista = tallenteet
    if (lista == null) {
        Viesti(virhe ?: Teksti.ladataan, toiminto = virhe?.let { Teksti.yrita to { yritys++ } })
        return
    }
    if (lista.isEmpty() && ajastukset.isEmpty()) {
        Viesti(Teksti.eiTallenteita)
        return
    }

    fun paivaKlo(s: String?): String = hetki(s)?.atZone(ZoneId.systemDefault())?.format(Teksti.paivaKlo) ?: ""

    Column(Modifier.fillMaxSize()) {
        Row(
            Modifier.fillMaxWidth().padding(start = 48.dp, end = 48.dp, top = 32.dp, bottom = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(Teksti.tallenteet, style = MaterialTheme.typography.headlineMedium, color = Vari.lumi, modifier = Modifier.weight(1f))
            huomio?.let { Text(it, color = Vari.aurinko, style = MaterialTheme.typography.titleSmall) }
        }
        LazyColumn(
            Modifier.fillMaxSize(),
            contentPadding = PaddingValues(start = 48.dp, end = 48.dp, bottom = 32.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            itemsIndexed(lista, key = { _, t -> "t:" + t.optString("id") }) { i, t ->
                val id = t.optString("id")
                val avain = "t:$id"
                val kesken = t.optBoolean("inProgress")
                val nimi = t.optString("name")
                val sarja = t.str("seriesName")
                TallenneRivi(
                    merkki = if (kesken) "●" else "▶",
                    otsikko = if (sarja != null && sarja != nimi) "$sarja: $nimi" else nimi,
                    alarivi = t.str("channelName") ?: "",
                    aika = paivaKlo(t.str("recordedAt")),
                    osuus = t.katsottuOsuus(),
                    toiminto = when {
                        !saaHallita || kesken -> null
                        varmistus == avain -> Teksti.vahvistaPoisto
                        else -> Teksti.poistaTallenne
                    },
                    modifier = if (i == 0) Modifier.focusRequester(ensimmainen) else Modifier,
                    onValitse = {
                        varmistus = null
                        if (kesken) {
                            huomio = Teksti.tallennusKesken
                        } else {
                            val kohta = t.alkukohta()
                            val katsottu = t.optJSONObject("userData")?.optBoolean("played") == true
                            nav.mene(Ruutu.Toisto(id, if (kohta > JATKA_TICKS && !katsottu) kohta else 0L))
                        }
                    },
                    onToiminto = {
                        if (varmistus == avain) {
                            varmistus = null
                            scope.launch {
                                try {
                                    api.deleteRecording(id)
                                    huomio = Teksti.tallennePoistettu
                                    yritys++
                                } catch (e: Exception) {
                                    huomio = Teksti.poistoEiOnnistunut
                                }
                            }
                        } else {
                            varmistus = avain
                        }
                    },
                )
            }
            if (ajastukset.isNotEmpty()) {
                item(key = "ajastetut") {
                    Text(
                        Teksti.ajastetut,
                        color = Vari.kuura,
                        style = MaterialTheme.typography.titleSmall,
                        modifier = Modifier.padding(top = 14.dp, bottom = 2.dp),
                    )
                }
                itemsIndexed(ajastukset, key = { _, a -> "a:" + a.optString("id") }) { i, a ->
                    val id = a.optString("id")
                    val avain = "a:$id"
                    val jakso = a.str("episodeTitle")
                    TallenneRivi(
                        merkki = "●",
                        otsikko = a.optString("name") + if (jakso != null) ": $jakso" else "",
                        alarivi = a.str("channelName") ?: "",
                        aika = paivaKlo(a.str("start")),
                        osuus = null,
                        toiminto = when {
                            !saaHallita -> null
                            varmistus == avain -> Teksti.vahvistaPeruutus
                            else -> Teksti.peruTallennus
                        },
                        modifier = if (i == 0 && lista.isEmpty()) Modifier.focusRequester(ensimmainen) else Modifier,
                        onValitse = {
                            varmistus = null
                            huomio = Teksti.alkaaKlo(klo(hetki(a.str("start"))))
                        },
                        onToiminto = {
                            if (varmistus == avain) {
                                varmistus = null
                                scope.launch {
                                    try {
                                        api.deleteTimer(id)
                                        huomio = Teksti.tallennusPeruttu
                                        yritys++
                                    } catch (e: Exception) {
                                        huomio = Teksti.tallennusEiOnnistunut
                                    }
                                }
                            } else {
                                varmistus = avain
                            }
                        },
                    )
                }
            }
        }
    }
    LaunchedEffect(lista.size, ajastukset.size) { ensimmainen.kohdista() }
}

@Composable
private fun TallenneRivi(
    merkki: String,
    otsikko: String,
    alarivi: String,
    aika: String,
    osuus: Float?,
    toiminto: String?,
    modifier: Modifier,
    onValitse: () -> Unit,
    onToiminto: () -> Unit,
) {
    Row(Modifier.fillMaxWidth().height(84.dp), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        Card(
            onClick = onValitse,
            modifier = modifier.weight(1f).fillMaxHeight(),
            colors = CardDefaults.colors(containerColor = Vari.yo1, focusedContainerColor = Vari.yo2),
            scale = CardDefaults.scale(focusedScale = 1.01f),
        ) {
            Row(Modifier.fillMaxSize().padding(horizontal = 18.dp), verticalAlignment = Alignment.CenterVertically) {
                Text(merkki, color = Vari.aurinko, style = MaterialTheme.typography.titleLarge, modifier = Modifier.width(56.dp))
                Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    Text(otsikko, color = Vari.lumi, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    if (alarivi.isNotEmpty()) {
                        Text(alarivi, color = Vari.kuura, style = MaterialTheme.typography.bodySmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    }
                    if (osuus != null) {
                        Box(Modifier.fillMaxWidth(0.5f).height(3.dp).background(Color(0x33FFFFFF))) {
                            Box(Modifier.fillMaxWidth(osuus).fillMaxHeight().background(Vari.aurinko))
                        }
                    }
                }
                Text(aika, color = Vari.kuura, style = MaterialTheme.typography.bodySmall, modifier = Modifier.padding(start = 16.dp))
            }
        }
        if (toiminto != null) {
            Card(
                onClick = onToiminto,
                modifier = Modifier.width(210.dp).fillMaxHeight(),
                colors = CardDefaults.colors(containerColor = Vari.yo1, focusedContainerColor = Vari.yo2),
                scale = CardDefaults.scale(focusedScale = 1.02f),
            ) {
                Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                    Text(toiminto, color = Vari.lumi, style = MaterialTheme.typography.titleSmall)
                }
            }
        }
    }
}
