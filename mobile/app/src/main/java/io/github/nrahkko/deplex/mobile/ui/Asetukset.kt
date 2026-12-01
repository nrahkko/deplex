package io.github.nrahkko.deplex.mobile.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import io.github.nrahkko.deplex.mobile.BuildConfig
import io.github.nrahkko.deplex.mobile.app
import io.github.nrahkko.deplex.mobile.data.Biometria
import kotlinx.coroutines.launch

@Composable
private fun Otsikko(t: String) = Text(t, style = MaterialTheme.typography.titleMedium, color = Vari.aurinko, modifier = Modifier.padding(top = 12.dp))

@Composable
private fun Valinta(nimi: String, valittu: Boolean, onClick: () -> Unit) {
    Row(Modifier.fillMaxWidth().clickable(onClick = onClick), verticalAlignment = Alignment.CenterVertically) {
        RadioButton(selected = valittu, onClick = onClick)
        Text(nimi, color = Vari.lumi)
    }
}

@Composable
fun AsetuksetRuutu() {
    val ctx = LocalContext.current
    val api = LocalApi.current
    val nav = LocalNav.current
    val sovellus = ctx.app
    val paikallinen = sovellus.paikallinen
    val scope = rememberCoroutineScope()
    var toisto by remember { mutableStateOf(paikallinen.toistoLaatu) }
    var lataus by remember { mutableStateOf(paikallinen.latausLaatu) }
    var wifi by remember { mutableStateOf(paikallinen.vainWifi) }
    var ulos by remember { mutableStateOf(false) }
    var poisto by remember { mutableStateOf(false) }
    var vikaAuki by remember { mutableStateOf(false) }
    // alpha.7: sormenjälki- ja kasvoavausten unohtaminen (kaikki profiilit, myös "Ei kiitos" -vastaukset).
    val bio = remember { Biometria(ctx) }
    var bioTallessa by remember { mutableStateOf(bio.onkoMitaan()) }

    if (vikaAuki) Vikailmoitus(Valinnat.valikko, "valikko", "/mobiili/muut", null, null) { vikaAuki = false }

    if (ulos) {
        AlertDialog(
            onDismissRequest = { ulos = false },
            title = { Text(Teksti.kirjaudutaankoUlos) },
            text = { Text(Teksti.kirjauduUlosSelite) },
            confirmButton = {
                TextButton(onClick = { ulos = false; scope.launch { api.logout(); Istunto.profiili = null; nav.vain(Ruutu.Pariliitos) } }) { Text(Teksti.kirjauduUlos) }
            },
            dismissButton = { TextButton(onClick = { ulos = false }) { Text(Teksti.peruuta) } },
        )
    }
    if (poisto) {
        AlertDialog(
            onDismissRequest = { poisto = false },
            title = { Text(Teksti.poistetaankoKaikki) },
            text = { Text(Teksti.poistetaankoKaikkiSelite) },
            confirmButton = {
                TextButton(onClick = { poisto = false; sovellus.offline.kohteet.value.toList().forEach { sovellus.offline.poista(it.id) } }) { Text(Teksti.poistaKaikki) }
            },
            dismissButton = { TextButton(onClick = { poisto = false }) { Text(Teksti.peruuta) } },
        )
    }

    Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(16.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
        Text(Teksti.muut, style = MaterialTheme.typography.headlineMedium, color = Vari.aurinko)

        if (Istunto.offline) {
            Otsikko(Teksti.yhteys)
            Text(Teksti.eiYhteyttaLadatutToimivat, color = Vari.kuura)
            Button(onClick = { Istunto.offline = false; nav.vain(Ruutu.Kaynnistys) }) { Text(Teksti.yritaYhteytta) }
        } else {
            Otsikko(Teksti.profiili)
            OutlinedButton(onClick = { nav.vain(Ruutu.Profiilit) }) { Text(Teksti.vaihdaProfiilia) }
            if (bioTallessa) {
                OutlinedButton(onClick = {
                    bio.unohdaKaikki()
                    bioTallessa = false
                    android.widget.Toast.makeText(ctx, Teksti.bioUnohdettu, android.widget.Toast.LENGTH_SHORT).show()
                }) { Text(Teksti.bioUnohda) }
            }

            // alpha.5: kioskitelevisioon kirjautuminen koodilla (QR avaa saman ruudun suoraan).
            Otsikko(Teksti.kirjauduTelkkariin)
            OutlinedButton(onClick = { nav.mene(Ruutu.TvKoodi(null)) }) { Text(Teksti.kirjauduTelkkariin) }

            Otsikko(Teksti.toistolaatu)
            listOf("auto" to Teksti.laatuAuto, "original" to Teksti.alkuperainen, "1080p" to "1080p", "720p" to Teksti.laatu720Saasto).forEach { (k, n) ->
                Valinta(n, toisto == k) { toisto = k; paikallinen.toistoLaatu = k }
            }
        }

        Otsikko(Teksti.lataukset)
        Text(Teksti.oletuslaatu, color = Vari.kuura, style = MaterialTheme.typography.bodySmall)
        listOf("original" to Teksti.alkuperainen, "1080p" to "1080p", "720p" to "720p").forEach { (k, n) ->
            Valinta(n, lataus == k) { lataus = k; paikallinen.latausLaatu = k }
        }
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.SpaceBetween) {
            Text(Teksti.vainWifi, color = Vari.lumi)
            Switch(checked = wifi, onCheckedChange = { wifi = it; sovellus.offline.asetaVainWifi(it) })
        }
        OutlinedButton(onClick = { poisto = true }) { Text(Teksti.poistaKaikkiLataukset) }

        Otsikko(Teksti.kieli)
        Kielet.kaikki.forEach { k -> Valinta(k.nimi, Kielet.koodi == k.koodi) { Kielet.aseta(ctx, k.koodi) } }

        Otsikko(Teksti.laite)
        Text(Teksti.nimi(api.deviceName()), color = Vari.lumi)
        Text(Teksti.versio(BuildConfig.VERSION_NAME), color = Vari.kuura, style = MaterialTheme.typography.bodySmall)
        if (!Istunto.offline) OutlinedButton(onClick = { ulos = true }) { Text(Teksti.kirjauduUlosLaitteelta) }

        if (!Istunto.offline) {
            Otsikko(Teksti.paivitykset)
            PaivitysOsio()
        }

        // alpha.6: profiilit, PIN-koodit, etusivu ja ylläpito ovat selaimessa (vaativat tuoreen kirjautumisen).
        if (!Istunto.offline) {
            Otsikko(Teksti.kaikkiAsetukset)
            Text(Teksti.kaikkiAsetuksetSelite, color = Vari.kuura, style = MaterialTheme.typography.bodySmall)
            OutlinedButton(onClick = { avaaSelaimessa(ctx, api.base + "/asetukset") }) { Text(Teksti.avaaSelaimessa) }
        }

        // Deplex: palvelimen vaihto (vain julkinen versio; vanha laitetunniste poistetaan).
        if (!api.kiintea) {
            Text(api.base.removePrefix("https://"), color = Vari.kuura, style = MaterialTheme.typography.bodySmall)
            OutlinedButton(onClick = { nav.vain(Ruutu.Palvelin) }) { Text(Teksti.palvelinVaihda) }
        }

        if (!Istunto.offline) {
            Otsikko(Teksti.apua)
            Text(Teksti.ilmoitaBugiSelite, color = Vari.kuura, style = MaterialTheme.typography.bodySmall)
            OutlinedButton(onClick = { vikaAuki = true }) { Text(Teksti.ilmoitaBugi) }
        }
    }
}
