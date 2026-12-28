package io.github.nrahkko.deplex.tv.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.itemsIndexed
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
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.unit.dp
import androidx.tv.material3.Button
import androidx.tv.material3.ButtonDefaults
import androidx.tv.material3.MaterialTheme
import androidx.tv.material3.OutlinedButton
import androidx.tv.material3.Text
import kotlinx.coroutines.launch

/** Ytimen tunnisteet (`nakyma.rs`); nimet samassa järjestyksessä: `Teksti.kategoriat`, `Teksti.iat`, `Teksti.jarjestykset`. */
internal val KATEGORIAT = listOf(
    "scifi-komedia", "romanttinen-komedia", "toimintakomedia", "sotadraama", "kauhukomedia", "animaatio", "dokumentti", "draama", "fantasia",
    "historia", "jannitys", "kauhu", "komedia", "lannen", "lapset", "musiikki", "mysteeri", "perhe", "rikos", "romanssi", "scifi", "seikkailu",
    "sota", "toiminta", "tositv",
)
internal val IAT = listOf("lapset", "teinit", "perhe", "aikuisen-kanssa", "k18")
internal val JARJESTYKSET = listOf("name", "year", "added", "rating", "length")

private fun nimi(id: String, tunnisteet: List<String>, nimet: String): String? = nimet.split('|').getOrNull(tunnisteet.indexOf(id))
private fun jarjestys(id: String): List<String> = Teksti.jarjestykset[JARJESTYKSET.indexOf(id)].split('|')
private fun suunta(id: String, nouseva: Boolean): String = jarjestys(id)[if (nouseva) 1 else 2]

/** Ruudukon rivejä, joiden alapuolella Takaisin vie ensin ylös painikkeisiin. */
private const val YLARIVIT = 12
private val NAPIN_REUNAT = PaddingValues(horizontal = 14.dp, vertical = 7.dp)

private enum class Lista { Jarjestys, Kategoria, Ika }

/** 0.44.0 (päätös 23.12.2026): koko kirjasto, ylhäällä järjestys, kategoria ja ikä; toimivat yhtä aikaa. */
@Composable
fun KirjastoRuutu(r: Ruutu.Kirjasto) {
    val api = LocalApi.current
    val nav = LocalNav.current
    val scope = rememberCoroutineScope()
    val t = remember(r.id) { nav.kirjastot.getOrPut(r.id) { KirjastoTila() } }
    var lista by remember(r.id) { mutableStateOf<Lista?>(null) }
    /** Painike, johon kohdistus palaa valintalistasta; null = kohdistus kortteihin. */
    var nappiin by remember(r.id) { mutableStateOf<Lista?>(null) }
    var syvalla by remember(r.id) { mutableStateOf(false) }
    val nappiFokus = remember { Lista.entries.associateWith { FocusRequester() } }
    val korttiFokus = remember { FocusRequester() }
    // Kortti, johon kohdistus palaa elokuvan sivulta.
    val paluu = remember(r.id) { t.kohdalla }

    // Kotivideot: kuvat videoista (16:9). Kategorioita ja ikärajoja ei ole, koska tietoja ei haeta verkosta.
    val videot = r.tyyppi == "homevideos"

    fun uusiksi() {
        syvalla = false
        t.alusta()
        scope.launch { t.lisaa(api, r) }
    }

    fun avaaLista(l: Lista) {
        nappiin = l
        if (l == Lista.Jarjestys || t.valinnat != null) {
            lista = l
        } else {
            scope.launch {
                t.valinnat = runCatching { api.nakymaValinnat(r.id) }.getOrNull()
                if (t.valinnat != null) lista = l
            }
        }
    }

    LaunchedEffect(r.id) { if (t.kohteet.isEmpty()) t.lisaa(api, r) }

    Sivupalkki(r, kohdista = false) {
        BackHandler(enabled = syvalla && t.tuettu) {
            scope.launch {
                t.ruudukko.scrollToItem(0)
                runCatching { nappiFokus.getValue(Lista.Jarjestys).requestFocus() }
            }
        }
        Column(Modifier.fillMaxSize()) {
            Row(Modifier.padding(start = 28.dp, end = 28.dp, top = 24.dp), verticalAlignment = Alignment.Bottom, horizontalArrangement = Arrangement.spacedBy(16.dp)) {
                Text(r.nimi, style = MaterialTheme.typography.headlineMedium, color = Vari.lumi)
                if (t.yhteensa >= 0) {
                    Text(
                        when (r.tyyppi) {
                            "tvshows" -> Teksti.sarjoja(t.yhteensa)
                            "movies" -> Teksti.elokuvia(t.yhteensa)
                            else -> Teksti.videoita(t.yhteensa)
                        },
                        style = MaterialTheme.typography.bodyMedium, color = Vari.kuura, modifier = Modifier.padding(bottom = 4.dp),
                    )
                }
            }
            if (t.tuettu) {
                Row(Modifier.padding(horizontal = 28.dp, vertical = 10.dp), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                    Suodatin("${Teksti.jarjestys}: ${jarjestys(t.sort)[0]}, ${suunta(t.sort, t.nouseva)}", nappiFokus.getValue(Lista.Jarjestys)) { avaaLista(Lista.Jarjestys) }
                    if (!videot) {
                        Suodatin("${Teksti.kategoria}: ${nimi(t.kategoria, KATEGORIAT, Teksti.kategoriat) ?: Teksti.kaikki}", nappiFokus.getValue(Lista.Kategoria)) { avaaLista(Lista.Kategoria) }
                        Suodatin("${Teksti.ika}: ${nimi(t.ika, IAT, Teksti.iat) ?: Teksti.kaikki}", nappiFokus.getValue(Lista.Ika)) { avaaLista(Lista.Ika) }
                    }
                    if (!t.oletus) {
                        OutlinedButton(onClick = {
                            nappiin = Lista.Jarjestys
                            runCatching { nappiFokus.getValue(Lista.Jarjestys).requestFocus() }
                            t.oletukset()
                            uusiksi()
                        }, contentPadding = NAPIN_REUNAT) { Text(Teksti.tyhjenna, style = MaterialTheme.typography.labelLarge, maxLines = 1) }
                    }
                }
            }
            val virhe = t.virhe
            when {
                t.kohteet.isEmpty() && virhe != null -> Viesti(virhe, toiminto = Teksti.yrita to { uusiksi() })
                t.kohteet.isEmpty() && t.yhteensa < 0 -> Viesti(Teksti.ladataan)
                t.kohteet.isEmpty() -> Viesti(if (t.kategoria.isEmpty() && t.ika.isEmpty()) Teksti.kirjastoTyhja else Teksti.eiOsumia)
                else -> LazyVerticalGrid(
                    columns = GridCells.Adaptive(if (videot) 210.dp else 118.dp),
                    state = t.ruudukko,
                    contentPadding = PaddingValues(horizontal = 28.dp, vertical = 12.dp),
                    horizontalArrangement = Arrangement.spacedBy(16.dp),
                    verticalArrangement = Arrangement.spacedBy(18.dp),
                ) {
                    itemsIndexed(t.kohteet, key = { _, it -> it.optString("id") }) { i, item ->
                        if (i >= t.kohteet.size - 14) LaunchedEffect(t.kohteet.size) { t.lisaa(api, r) }
                        Box(
                            Modifier
                                .then(if (i == paluu) Modifier.focusRequester(korttiFokus) else Modifier)
                                .onFocusChanged {
                                    if (it.hasFocus) {
                                        t.kohdalla = i
                                        nappiin = null
                                        syvalla = i >= YLARIVIT
                                    } else if (t.kohdalla == i) {
                                        syvalla = false
                                    }
                                },
                        ) { Kortti(item, leveä = videot, leveys = if (videot) 210.dp else 118.dp) { avaa(nav, item) } }
                    }
                }
            }
        }
    }

    lista?.let { l ->
        Valintalista(l, t, onSulje = { lista = null }) {
            lista = null
            uusiksi()
        }
    }

    // Näkymä avautui: valintalistan jälkeen sama painike, muuten ensimmäinen kortti tai se, josta lähdettiin.
    val valmis = t.kohteet.isNotEmpty()
    LaunchedEffect(r.id, valmis) {
        val kohde = nappiin?.let { nappiFokus.getValue(it) } ?: if (valmis) korttiFokus else return@LaunchedEffect
        kohde.kohdista()
    }
}

@Composable
private fun Valintalista(l: Lista, t: KirjastoTila, onSulje: () -> Unit, onMuuttui: () -> Unit) {
    fun rajaus(kentta: String, tunnisteet: List<String>, nimet: String): List<Pair<String, String>> =
        listOf("" to "${Teksti.kaikki} (${t.valinnat?.optInt("total") ?: 0})") +
            t.valinnat?.optJSONArray(kentta)?.objects().orEmpty().mapNotNull { x ->
                nimi(x.optString("id"), tunnisteet, nimet)?.let { x.optString("id") to "$it (${x.optInt("count")})" }
            }
    when (l) {
        Lista.Jarjestys -> ValintaIkkuna(
            Teksti.jarjestys,
            // Nykyisen kohdalla näkyy suunta; saman valinta uudelleen kääntää sen.
            JARJESTYKSET.map { it to if (it == t.sort) "${jarjestys(it)[0]}: ${suunta(it, t.nouseva)}  ⇅" else jarjestys(it)[0] },
            t.sort,
            onValitse = {
                if (it == t.sort) {
                    t.nouseva = !t.nouseva
                } else {
                    t.sort = it
                    t.nouseva = it == "name"
                }
                onMuuttui()
            },
            onSulje = onSulje,
        )
        Lista.Kategoria -> ValintaIkkuna(Teksti.kategoria, rajaus("kategoriat", KATEGORIAT, Teksti.kategoriat), t.kategoria, onValitse = {
            t.kategoria = it
            onMuuttui()
        }, onSulje = onSulje)
        Lista.Ika -> ValintaIkkuna(Teksti.ika, rajaus("iat", IAT, Teksti.iat), t.ika, onValitse = {
            t.ika = it
            onMuuttui()
        }, onSulje = onSulje)
    }
}

@Composable
private fun Suodatin(teksti: String, fokus: FocusRequester, onClick: () -> Unit) {
    Button(
        onClick = onClick,
        modifier = Modifier.focusRequester(fokus),
        contentPadding = NAPIN_REUNAT,
        scale = ButtonDefaults.scale(focusedScale = 1.03f),
    ) { Text(teksti, style = MaterialTheme.typography.labelLarge, maxLines = 1) }
}
