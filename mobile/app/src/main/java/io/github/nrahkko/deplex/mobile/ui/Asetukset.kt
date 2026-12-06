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
import androidx.compose.material3.Checkbox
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

            // alpha.9: uutuusilmoitukset (ydin 1.3).
            Otsikko(Teksti.uutuusIlmoitukset)
            UutuusOsio()

            // alpha.10: suositukset ja yksityisyys (ydin 1.4).
            Otsikko(Teksti.yksityisyys)
            YksityisyysOsio()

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

/**
 * alpha.9: uutuusilmoitukset tähän puhelimeen (ydin 1.3). Tilaus koskee valittua profiilia; lajit koskevat myös
 * etusivun Uutta sinulle -riviä. Hiljaisen ajan voi muuttaa selaimessa (Asetukset → Ilmoitukset).
 */
@Composable
private fun UutuusOsio() {
    val ctx = LocalContext.current
    val api = LocalApi.current
    val scope = rememberCoroutineScope()
    val lupa = rememberIlmoitusLupa()
    var tila by remember { mutableStateOf<org.json.JSONObject?>(null) }
    var kiire by remember { mutableStateOf(false) }
    var virhe by remember { mutableStateOf(false) }
    androidx.compose.runtime.LaunchedEffect(Istunto.profiili) {
        tila = runCatching { api.uutuusAsetukset() }.getOrNull()
        virhe = tila == null
    }
    fun tee(toiminto: suspend () -> org.json.JSONObject) {
        kiire = true
        scope.launch {
            runCatching { toiminto() }.onSuccess { tila = it; virhe = false }.onFailure { virhe = true }
            kiire = false
        }
    }
    Text(Teksti.uutuusSelite, color = Vari.kuura, style = MaterialTheme.typography.bodySmall)
    val t = tila
    if (t == null) {
        if (virhe) Text(Teksti.yhteysVirhe, color = Vari.kuura, style = MaterialTheme.typography.bodySmall)
        return
    }
    val tama = t.optBoolean("tamaLaite", false)
    val a = t.optJSONObject("asetukset") ?: org.json.JSONObject()
    val valikoima = t.optJSONObject("valikoima") ?: org.json.JSONObject()
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.SpaceBetween) {
        Text(Teksti.uutuusTahanPuhelimeen, color = Vari.lumi, modifier = Modifier.weight(1f))
        Switch(checked = tama, enabled = !kiire, onCheckedChange = { paalle ->
            if (paalle) {
                lupa {
                    tee {
                        val v = api.uutuusLaite(true)
                        io.github.nrahkko.deplex.mobile.data.Uutuudet.ajasta(ctx, v.optLong("tarkistus", 3L * 3600))
                        v
                    }
                }
            } else {
                // Muut profiilit voivat yhä olla tilattuina tähän puhelimeen; seuraava tarkistus lopettaa ajastuksen, jos ei.
                tee { api.uutuusLaite(false) }
            }
        })
    }
    if (tama && !androidx.core.app.NotificationManagerCompat.from(ctx).areNotificationsEnabled()) {
        Text(Teksti.uutuusLupaPuuttuu, color = Vari.aurinko, style = MaterialTheme.typography.bodySmall)
    }
    if (!tama) return
    fun aseta(avain: String, arvo: Any) = tee { api.uutuusAseta(org.json.JSONObject(a.toString()).put(avain, arvo)) }
    @Composable
    fun Kytkin(nimi: String, avain: String) {
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.SpaceBetween) {
            Text(nimi, color = Vari.lumi)
            Switch(checked = a.optBoolean(avain), enabled = !kiire, onCheckedChange = { aseta(avain, it) })
        }
    }
    Kytkin(Teksti.uutuusElokuvat, "elokuvat")
    Kytkin(Teksti.uutuusSarjat, "sarjat")
    Text(Teksti.uutuusUudetJaksot, color = Vari.kuura, style = MaterialTheme.typography.bodySmall, modifier = Modifier.padding(top = 6.dp))
    listOf("seuratut" to Teksti.uutuusSeuratuista, "kaikki" to Teksti.uutuusKaikista, "ei" to Teksti.uutuusEi).forEach { (k, n) ->
        Valinta(n, a.optString("jaksot") == k) { if (!kiire) aseta("jaksot", k) }
    }
    if (valikoima.optBoolean("musiikki")) Kytkin(Teksti.uutuusAlbumit, "musiikki")
    if (valikoima.optBoolean("pelit")) Kytkin(Teksti.uutuusPelit, "pelit")
    val alku = a.optInt("hiljaaAlku", 22)
    val loppu = a.optInt("hiljaaLoppu", 8)
    Text(
        if (alku == loppu) Teksti.uutuusEiHiljaista else Teksti.uutuusHiljainen(alku, loppu),
        color = Vari.kuura,
        style = MaterialTheme.typography.bodySmall,
        modifier = Modifier.padding(top = 6.dp),
    )
}

/**
 * alpha.10: suositukset ja yksityisyys (ydin 1.4, P1 = A). Sama kuin verkossa (Asetukset → Suositukset ja yksityisyys):
 * infoteksti, katseludatan keruu pois ja katseludatan poisto. Lapsiprofiilin asetuksia muuttaa pääprofiili selaimessa.
 */
@Composable
private fun YksityisyysOsio() {
    val api = LocalApi.current
    val scope = rememberCoroutineScope()
    var tila by remember { mutableStateOf<org.json.JSONObject?>(null) }
    var kiire by remember { mutableStateOf(false) }
    var virhe by remember { mutableStateOf(false) }
    var ikkuna by remember { mutableStateOf(false) }
    var arviot by remember { mutableStateOf(false) }
    var kohdat by remember { mutableStateOf(false) }
    var ilmoitus by remember { mutableStateOf<String?>(null) }
    androidx.compose.runtime.LaunchedEffect(Istunto.profiili) {
        tila = runCatching { api.yksityisyys() }.getOrNull()
        virhe = tila == null
    }
    val kaynnissa = tila?.optJSONObject("poisto")?.optBoolean("kaynnissa") == true
    // Katselukohtien nollaus etenee taustalla: tila päivittyy, kunnes se on valmis.
    androidx.compose.runtime.LaunchedEffect(kaynnissa) {
        while (kaynnissa) {
            kotlinx.coroutines.delay(1500)
            val uusi = runCatching { api.yksityisyys() }.getOrNull() ?: continue
            tila = uusi
            if (uusi.optJSONObject("poisto")?.optBoolean("kaynnissa") != true) break
        }
    }
    Teksti.yksityisyysInfo.forEach { Text(it, color = Vari.kuura, style = MaterialTheme.typography.bodySmall, modifier = Modifier.padding(bottom = 4.dp)) }
    val t = tila
    if (t == null) {
        if (virhe) Text(Teksti.yhteysVirhe, color = Vari.kuura, style = MaterialTheme.typography.bodySmall)
        return
    }
    val muokattavissa = t.optBoolean("muokattavissa")
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.SpaceBetween) {
        Text(Teksti.keruuPois, color = Vari.lumi, modifier = Modifier.weight(1f))
        Switch(checked = t.optBoolean("keruuPois"), enabled = !kiire && muokattavissa, onCheckedChange = { pois ->
            kiire = true
            scope.launch {
                runCatching { api.asetaKeruu(pois) }.onSuccess { tila = it; virhe = false }.onFailure { virhe = true }
                kiire = false
            }
        })
    }
    Text(Teksti.keruuPoisVihje, color = Vari.kuura, style = MaterialTheme.typography.bodySmall)
    if (virhe) Text(Teksti.yhteysVirhe, color = Vari.aurinko, style = MaterialTheme.typography.bodySmall)
    if (!muokattavissa) {
        Text(Teksti.yksityisyysLapsi, color = Vari.kuura, style = MaterialTheme.typography.bodySmall)
        return
    }
    OutlinedButton(enabled = !kiire && !kaynnissa, onClick = { arviot = false; kohdat = false; ilmoitus = null; ikkuna = true }) {
        Text(Teksti.poistaKatseludata)
    }
    t.optJSONObject("poisto")?.let { p ->
        val teksti = when {
            p.optBoolean("kaynnissa") -> Teksti.nollataan(p.optInt("tehty"), p.optInt("yhteensa"))
            p.optInt("virheita") > 0 -> Teksti.nollattuVirheita(p.optInt("virheita"))
            else -> Teksti.nollattu
        }
        Text(teksti, color = Vari.kuura, style = MaterialTheme.typography.bodySmall)
    }
    ilmoitus?.let { Text(it, color = Vari.aurinko, style = MaterialTheme.typography.bodySmall) }
    if (ikkuna) {
        val maarat = t.optJSONObject("maarat") ?: org.json.JSONObject()
        AlertDialog(
            onDismissRequest = { ikkuna = false },
            title = { Text(Teksti.poistoOtsikko) },
            text = {
                Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    Text(Teksti.poistoAina)
                    Text("• " + Teksti.poistoTilastot(maarat.optInt("tilastot")))
                    Text("• " + Teksti.poistoSuositustiedot)
                    Text(Teksti.poistoValinnaiset, modifier = Modifier.padding(top = 8.dp))
                    Row(Modifier.fillMaxWidth().clickable { arviot = !arviot }, verticalAlignment = Alignment.CenterVertically) {
                        Checkbox(checked = arviot, onCheckedChange = { arviot = it })
                        Text(Teksti.poistoArviot(maarat.optInt("arviot")))
                    }
                    Row(Modifier.fillMaxWidth().clickable { kohdat = !kohdat }, verticalAlignment = Alignment.CenterVertically) {
                        Checkbox(checked = kohdat, onCheckedChange = { kohdat = it })
                        Text(if (maarat.isNull("katselukohdat")) Teksti.poistoKohdatEiMaaraa else Teksti.poistoKohdat(maarat.optInt("katselukohdat")))
                    }
                    Text(if (kohdat) Teksti.poistoKohdatValittu else Teksti.poistoKohdatJaavat, style = MaterialTheme.typography.bodySmall)
                    Text(Teksti.poistoPeruuttamaton, style = MaterialTheme.typography.bodySmall)
                }
            },
            confirmButton = {
                TextButton(onClick = {
                    ikkuna = false
                    kiire = true
                    val (a, k) = arviot to kohdat
                    scope.launch {
                        runCatching { api.poistaKatseludata(a, k); api.yksityisyys() }
                            .onSuccess { tila = it; virhe = false; ilmoitus = Teksti.poistettu }
                            .onFailure { virhe = true }
                        kiire = false
                    }
                }) { Text(Teksti.poistaNappi) }
            },
            dismissButton = { TextButton(onClick = { ikkuna = false }) { Text(Teksti.peruuta) } },
        )
    }
}
