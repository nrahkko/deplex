package io.github.nrahkko.deplex.tv.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.unit.dp
import androidx.tv.material3.Button
import androidx.tv.material3.Icon
import androidx.tv.material3.MaterialTheme
import androidx.tv.material3.OutlinedButton
import androidx.tv.material3.Text
import io.github.nrahkko.deplex.tv.BuildConfig
import io.github.nrahkko.deplex.tv.R
import io.github.nrahkko.deplex.tv.data.Paivitys
import kotlinx.coroutines.launch

@Composable
fun AsetuksetRuutu() {
    val api = LocalApi.current
    val nav = LocalNav.current
    val scope = rememberCoroutineScope()
    val fokus = remember { FocusRequester() }
    var ilmoitus by remember { mutableStateOf(false) }
    // TV beta.44: vieritettävä (1080p-televisiossa 960 × 540 dp; päivityksen painikkeet jäivät ruudun alle).
    Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(64.dp), verticalArrangement = Arrangement.spacedBy(16.dp)) {
        Text(Teksti.asetukset, style = MaterialTheme.typography.displaySmall, color = Vari.lumi)
        // TV beta.48 (vaihtoehto C): samat osiot samassa järjestyksessä kuin verkon asetuksissa; television
        // asetukset ovat osajoukko, loput (toisto, tekstitys) verkossa.
        Osio(Teksti.osioProfiili)
        Button(onClick = { nav.vain(Ruutu.Profiilit) }, modifier = Modifier.focusRequester(fokus)) { Text(Teksti.vaihdaProfiili) }
        Text(Teksti.muutAsetukset, color = Vari.kuura)
        Osio(Teksti.osioLaite)
        // 0.44.0: sama lippurivi kuin aloitusruuduissa; kioskin vieraalle vain tämän käynnin ajaksi.
        KieliRivi(tilapainen = api.vieras, pieni = true, tasaus = Alignment.Start)
        if (!api.vieras) Text(Teksti.kieliOhje, color = Vari.kuura)
        if (!api.vieras) Text(Teksti.laite(api.deviceName()), color = Vari.kuura)
        Text(Teksti.versio(BuildConfig.VERSION_NAME), color = Vari.kuura)
        Paivitystila()
        Osio(Teksti.osioTurvallisuus)
        if (api.vieras) {
            // TV beta.44: kioskista kirjautunut vieras. Ei PIN-koodia: istunto päättyy palvelimella.
            OutlinedButton(onClick = {
                vieraanLopetus(api)
                nav.vain(Ruutu.Kioski)
            }) { Text(Teksti.palaaKioskiin) }
            Text(Teksti.palaaKioskiinOhje(api.vierasIdleMinutes), color = Vari.kuura)
        } else {
            OutlinedButton(onClick = {
                scope.launch {
                    api.logout()
                    nav.vain(Ruutu.Pariliitos)
                }
            }) { Text(Teksti.kirjauduUlos) }
            Text(Teksti.kirjauduUlosOhje, color = Vari.kuura)
        }
        Osio(Teksti.osioTuki)
        // Vikailmoitus (beta.13), kuten verkkosivun käyttäjävalikossa.
        Button(onClick = { ilmoitus = true }) {
            Icon(painterResource(R.drawable.ic_otokka), contentDescription = null, modifier = Modifier.size(20.dp))
            Spacer(Modifier.width(10.dp))
            Text(Teksti.ilmoitaBugi)
        }
    }
    LaunchedEffect(Unit) { runCatching { fokus.requestFocus() } }
    if (ilmoitus) {
        Vikailmoitus(
            valinnat = Valinnat.valikko,
            lahde = "valikko",
            sivu = "/tv-sovellus/asetukset",
            kohdeId = null,
            soitin = null,
            onSulje = {
                ilmoitus = false
                runCatching { fokus.requestFocus() }
            },
        )
    }
}

/** TV beta.48: osion otsikko (sama nimi kuin verkon asetuksissa). */
@Composable
private fun Osio(nimi: String) {
    Spacer(Modifier.height(12.dp))
    Text(nimi, style = MaterialTheme.typography.titleLarge, color = Vari.aurinko)
}

/** beta.23: päivityksen tila, "Päivitä nyt" / "Tarkista päivitykset" ja asennusluvan ohje. */
@Composable
private fun Paivitystila() {
    val api = LocalApi.current
    val context = LocalContext.current
    val lupa = remember { Paivitys.lupa(context) }
    val tila = Paivitys.tila
    Text(
        when (tila) {
            Paivitys.Tila.Tuntematon -> Teksti.paivitysTuntematon
            Paivitys.Tila.AjanTasalla -> Teksti.paivitysAjanTasalla
            is Paivitys.Tila.Ladataan -> Teksti.paivitysLadataan(tila.versio)
            is Paivitys.Tila.Valmis -> Teksti.paivitysValmis(tila.versio)
            is Paivitys.Tila.Asennetaan -> Teksti.paivitysAsennetaan(tila.versio)
            is Paivitys.Tila.Virhe -> Teksti.paivitysVirhe
        },
        color = Vari.kuura,
    )
    Text(if (Paivitys.voiHiljaa(context)) Teksti.paivitysHiljaa else Teksti.paivitysKuitataan, color = Vari.kuura)
    Row(horizontalArrangement = Arrangement.spacedBy(16.dp)) {
        if (tila is Paivitys.Tila.Valmis) {
            Button(onClick = { Paivitys.asennaNyt(context) }) { Text(Teksti.paivitaNyt) }
        } else {
            OutlinedButton(onClick = { Paivitys.tarkista(api, context) }, enabled = tila !is Paivitys.Tila.Ladataan) {
                Text(Teksti.tarkistaPaivitykset)
            }
        }
        if (!lupa) OutlinedButton(onClick = { avaaAsennuslupa(context) }) { Text(Teksti.avaaAsetukset) }
    }
    if (!lupa) Text(Teksti.paivitysLupa, color = Vari.kuura)
}
