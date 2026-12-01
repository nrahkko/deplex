package io.github.nrahkko.deplex.tv.ui

import android.view.KeyEvent
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.unit.dp
import androidx.tv.material3.Button
import androidx.tv.material3.MaterialTheme
import androidx.tv.material3.OutlinedButton
import androidx.tv.material3.Text
import io.github.nrahkko.deplex.tv.Nappaimet
import io.github.nrahkko.deplex.tv.data.ApiException
import io.github.nrahkko.deplex.tv.data.Diagnostiikka
import kotlinx.coroutines.delay
import java.time.Instant

/**
 * TV beta.44: kioskin muisti näkymien välillä (kanava avattuna kioskinäkymä poistuu koostumuksesta):
 * kanavalista ja valittu rivi, jotta Takaisin palaa samaan kohtaan oppaassa.
 */
private object KioskiMuisti {
    var kanavat: List<KanavaTieto>? = null
    var rivi: Int = 0
}

/** Kuinka usein kioski tarkistaa, onko se yhä kioski (omistaja voi ottaa sen pois selaimessa). */
private const val TARKISTUS_MS = 5L * 60_000L

/**
 * TV beta.44 (päätös 9.11.2026, P-KIOSKI1): vuokra- ja yleisökäytön television kioskinäkymä. Vain suoran TV:n
 * ohjelmaopas; OK käynnissä olevan ohjelman kohdalla avaa kanavan, ja Takaisin palaa oppaaseen. Oikealla
 * ylhäällä kielivalinta ja **Kirjaudu** (▲ oppaan ylimmältä riviltä). Kirjaudu antaa koodin, jolla kuka tahansa
 * Median käyttäjä kirjautuu tähän televisioon omilla profiileillaan (vierasistunto, P-KIOSKI5: 2 h).
 *
 * Ydin sallii kioskitunnisteelle vain oppaan, kanavat ja niiden toiston, päivitykset ja vikailmoituksen; omia
 * kanavia, tilin tietoja tai profiileja ei näy. Antennikanavia voi katsoa kaikista kioskeista yhteensä kaksi
 * kerrallaan (P-KIOSKI4); kolmas saa viestin (429), Ylen kanavat toimivat aina.
 */
@Composable
fun KioskiRuutu() {
    val api = LocalApi.current
    val nav = LocalNav.current
    var kanavat by remember { mutableStateOf(KioskiMuisti.kanavat) }
    var virhe by remember { mutableStateOf<String?>(null) }
    var yritys by remember { mutableStateOf(0) }
    var ylhaalla by remember { mutableStateOf(false) }
    var kieliAuki by remember { mutableStateOf(false) }
    val kirjauduFokus = remember { FocusRequester() }

    // Kioskin tila ja kanavat: heti ja viiden minuutin välein. Kun kioski on otettu pois, tavalliseen näkymään.
    LaunchedEffect(yritys) {
        while (true) {
            try {
                api.me()
                if (!api.kioski || api.vieras) {
                    Diagnostiikka.kirjaa("kioski", "ei enää kioski: profiilivalintaan")
                    nav.vain(Ruutu.Profiilit)
                    return@LaunchedEffect
                }
                val uudet = api.liveChannels().objects().map { it.kanavaTieto() }
                if (uudet.map { it.id } != kanavat?.map { it.id }) {
                    kanavat = uudet
                    KioskiMuisti.kanavat = uudet
                }
                virhe = null
            } catch (e: ApiException) {
                if (kanavat == null) virhe = if (e.status == 502) Teksti.moottoriAlhaalla else Teksti.virhe
            } catch (e: Exception) {
                if (kanavat == null) virhe = Teksti.pariVirhe
            }
            delay(TARKISTUS_MS)
        }
    }

    if (kieliAuki) {
        KieliValikko(onSulje = { kieliAuki = false })
        return
    }

    val lista = kanavat
    val tila = remember(lista) { lista?.takeIf { it.isNotEmpty() }?.let { OpasTila(it, KioskiMuisti.rivi) } }
    // Ilman opasta painikkeet ovat ainoa kohdistettava asia.
    val painikkeissa = ylhaalla || tila == null

    BackHandler(enabled = ylhaalla && tila != null) { ylhaalla = false }

    DisposableEffect(tila) {
        val t = tila ?: return@DisposableEffect onDispose { }
        val kasittelija: (KeyEvent) -> Boolean = handler@{ e ->
            if (kieliAuki) return@handler false
            if (ylhaalla) {
                // Painikerivi: vasen/oikea ja OK Composen kohdistuksella; alas takaisin oppaaseen.
                if (e.keyCode == KeyEvent.KEYCODE_DPAD_DOWN) {
                    if (e.action == KeyEvent.ACTION_DOWN) ylhaalla = false
                    return@handler true
                }
                return@handler false
            }
            if ((e.keyCode == KeyEvent.KEYCODE_DPAD_UP && t.rivi == 0) || e.keyCode == KeyEvent.KEYCODE_MENU) {
                if (e.action == KeyEvent.ACTION_DOWN) ylhaalla = true
                return@handler true
            }
            t.nappain(e) { i, o ->
                val nyt = Instant.now()
                when {
                    o == null || o.kaynnissa(nyt) -> {
                        KioskiMuisti.rivi = i
                        nav.mene(Ruutu.Kanava(t.kanavat, i))
                    }
                    o.alku.isAfter(nyt) -> t.kerro(Teksti.alkaaKlo(klo(o.alku)))
                    else -> t.kerro(Teksti.paattynyt)
                }
            }
        }
        Nappaimet.kasittelija = kasittelija
        onDispose { if (Nappaimet.kasittelija === kasittelija) Nappaimet.kasittelija = null }
    }
    LaunchedEffect(painikkeissa) {
        if (painikkeissa) {
            delay(50)
            runCatching { kirjauduFokus.requestFocus() }
        }
    }

    Column(Modifier.fillMaxSize()) {
        Row(
            Modifier.fillMaxWidth().padding(start = 40.dp, end = 40.dp, top = 20.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            Text(Teksti.suoraTv, style = MaterialTheme.typography.headlineSmall, color = Vari.lumi)
            Spacer(Modifier.weight(1f))
            if (!painikkeissa) Text(Teksti.kioskiVihje, style = MaterialTheme.typography.labelMedium, color = Vari.kuura)
            OutlinedButton(
                onClick = { kieliAuki = true },
                modifier = Modifier.focusProperties { canFocus = painikkeissa },
            ) { Text("🌐  " + Kielet.nimi) }
            Button(
                onClick = { nav.mene(Ruutu.Kirjaudu) },
                modifier = Modifier.focusRequester(kirjauduFokus).focusProperties { canFocus = painikkeissa },
            ) { Text(Teksti.kirjaudu) }
        }
        Box(Modifier.fillMaxWidth().weight(1f)) {
            if (tila != null) {
                OpasNakyma(tila, peitto = false, vihje = Teksti.opasVihje)
            } else {
                Viesti(
                    virhe ?: if (lista == null) Teksti.ladataan else Teksti.eiKanavia,
                    toiminto = virhe?.let { Teksti.yrita to { yritys++ } },
                )
            }
        }
    }
}
