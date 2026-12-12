package io.github.nrahkko.deplex.mobile.ui

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.provider.Settings
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.ArrowBack
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.dp
import io.github.nrahkko.deplex.mobile.data.Api
import io.github.nrahkko.deplex.mobile.data.ApiException
import io.github.nrahkko.deplex.mobile.BuildConfig
import io.github.nrahkko.deplex.mobile.data.Julkaisut
import io.github.nrahkko.deplex.mobile.data.Paivitys
import kotlinx.coroutines.launch

/**
 * alpha.5 (ydin beta.57, päätös 10.11.2026): Kirjaudu televisioon. Kioskitelevision Kirjaudu-painike näyttää koodin
 * ja QR-koodin. QR avaa tämän ruudun suoraan (`/liita?koodi=…`, App Links), tai koodin voi kirjoittaa itse.
 * Samassa verkossa ja profiili auki: hyväksyntä ilman Authentik-kirjautumista. Televisio avaa Median tilillesi
 * vieraana; vierasistunto päättyy tauon jälkeen tai kun televisiossa palataan kioskiin.
 */
@Composable
fun TvKoodiRuutu(alku: String?) {
    val api = LocalApi.current
    val nav = LocalNav.current
    val scope = rememberCoroutineScope()
    var koodi by remember { mutableStateOf(alku.orEmpty()) }
    var tieto by remember { mutableStateOf<Api.TvKoodi?>(null) }
    var viesti by remember { mutableStateOf<String?>(null) }
    var valmis by remember { mutableStateOf(false) }
    var kiire by remember { mutableStateOf(false) }

    fun selitys(e: Exception): String = when {
        e !is ApiException -> Teksti.yhteysVirhe
        e.status == 404 -> Teksti.tvKoodiEiLoydy
        e.status == 429 -> Teksti.tvKoodiLiikaa
        e.status == 403 -> Teksti.tvKoodiEiTasta
        else -> Teksti.tvKoodiVirhe
    }

    fun hae() {
        val k = koodi.trim()
        if (k.isEmpty()) return
        kiire = true
        viesti = null
        scope.launch {
            try {
                tieto = api.tvKoodi(k)
            } catch (e: Exception) {
                tieto = null
                viesti = selitys(e)
            } finally {
                kiire = false
            }
        }
    }

    fun ratkaise(hyvaksy: Boolean) {
        kiire = true
        scope.launch {
            try {
                api.ratkaiseTvKoodi(koodi.trim(), hyvaksy)
                valmis = true
                viesti = if (hyvaksy) Teksti.tvKoodiHyvaksytty(tieto?.nimi.orEmpty()) else Teksti.tvKoodiHylatty
            } catch (e: Exception) {
                viesti = selitys(e)
            } finally {
                kiire = false
            }
        }
    }

    LaunchedEffect(alku) { if (!alku.isNullOrBlank()) hae() }

    Column(Modifier.fillMaxSize().padding(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
        Row {
            IconButton(onClick = { nav.takaisin() }) { Icon(Icons.Default.ArrowBack, Teksti.takaisin, tint = Vari.lumi) }
        }
        Text(Teksti.kirjauduTelkkariin, style = MaterialTheme.typography.headlineSmall, color = Vari.lumi)
        val t = tieto
        when {
            valmis -> {
                Text(viesti.orEmpty(), color = Vari.lumi)
                Button(onClick = { nav.takaisin() }) { Text(Teksti.sulje) }
            }
            t == null -> {
                Text(Teksti.tvKoodiOhje, color = Vari.kuura)
                OutlinedTextField(
                    value = koodi,
                    onValueChange = { koodi = it.uppercase().take(12) },
                    label = { Text(Teksti.tvKoodiKentta) },
                    singleLine = true,
                    keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Characters),
                    modifier = Modifier.fillMaxWidth(),
                )
                Button(onClick = ::hae, enabled = !kiire && koodi.isNotBlank()) { Text(Teksti.jatka) }
            }
            !t.kioski -> Text(Teksti.tvKoodiTavallinen(t.nimi), color = Vari.lumi)
            !t.helpotus -> Text(Teksti.tvKoodiEriVerkko(t.nimi), color = Vari.lumi)
            else -> {
                Text(Teksti.tvKoodiKysymys(t.nimi, Istunto.profiili.orEmpty()), color = Vari.lumi)
                t.vierasMin?.let { Text(Teksti.tvKoodiVieras(it), color = Vari.kuura, style = MaterialTheme.typography.bodySmall) }
                Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    Button(onClick = { ratkaise(true) }, enabled = !kiire) { Text(Teksti.hyvaksy) }
                    OutlinedButton(onClick = { ratkaise(false) }, enabled = !kiire) { Text(Teksti.hylkaa) }
                }
            }
        }
        if (!valmis) viesti?.let { Text(it, color = Vari.aurinko) }
    }
}

/** Päivitys ladattu: "Päivitä nyt / Myöhemmin". Ei soittimen päällä. */
@Composable
fun PaivitysKehotus() {
    val context = LocalContext.current
    val versio = (Paivitys.tila as? Paivitys.Tila.Valmis)?.versio ?: return
    AlertDialog(
        onDismissRequest = { Paivitys.kehotus = false },
        title = { Text(Teksti.paivitysOtsikko) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(Teksti.paivitysValmis(versio))
                Text(Teksti.nykyinenVersio(BuildConfig.VERSION_NAME), style = MaterialTheme.typography.bodySmall, color = Vari.kuura)
                if (!Paivitys.lupa(context)) Text(Teksti.paivitysLupa, style = MaterialTheme.typography.bodySmall, color = Vari.kuura)
                Muutokset()
            }
        },
        confirmButton = { TextButton(onClick = { Paivitys.asennaNyt(context) }) { Text(Teksti.paivitaNyt) } },
        dismissButton = { TextButton(onClick = { Paivitys.myohemmin(context) }) { Text(Teksti.myohemmin) } },
    )
}

/** 0.31.0: mitä on lisätty, muutettu, korjattu ja poistettu tämän version ja uuden välillä (palvelimen tiedoista). */
@Composable
fun Muutokset() {
    val js = Paivitys.muutokset ?: return
    val julkaisut = remember(js, Kielet.koodi) { Julkaisut.jasenna(js, Kielet.koodi) }
    if (julkaisut.isEmpty()) return
    Text(Teksti.mitaUutta, style = MaterialTheme.typography.titleSmall)
    Column(
        Modifier.heightIn(max = 320.dp).verticalScroll(rememberScrollState()),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        for (j in julkaisut) {
            Text(j.versio + if (j.paiva.isNotEmpty()) " · ${j.paiva}" else "", style = MaterialTheme.typography.labelLarge)
            if (j.yhteenveto.isNotEmpty()) Text(j.yhteenveto, style = MaterialTheme.typography.bodySmall)
            for (v in j.varoitukset) Text("⚠ $v", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.error)
            for ((osio, kohdat) in j.osiot) {
                Text(
                    Teksti.osio(osio),
                    style = MaterialTheme.typography.labelMedium,
                    color = if (osio == "removed") MaterialTheme.colorScheme.error else Vari.kuura,
                )
                for (k in kohdat) Text("• $k", style = MaterialTheme.typography.bodySmall)
            }
        }
    }
}

/** Androidin "Asenna tuntemattomia sovelluksia" -asetus tälle sovellukselle. */
fun avaaAsennuslupa(context: Context) {
    runCatching {
        context.startActivity(
            Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:${context.packageName}")).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
        )
    }
}

/** Asetusten Päivitykset-osio: tila ja painike. */
@Composable
fun PaivitysOsio() {
    val context = LocalContext.current
    val api = LocalApi.current
    val tila = Paivitys.tila
    Text(
        when (tila) {
            Paivitys.Tila.AjanTasalla -> Teksti.paivitysAjanTasalla
            is Paivitys.Tila.Ladataan -> Teksti.paivitysLadataan(tila.versio)
            is Paivitys.Tila.Valmis -> Teksti.paivitysValmis(tila.versio)
            is Paivitys.Tila.Asennetaan -> Teksti.paivitysAsennetaan(tila.versio)
            is Paivitys.Tila.Virhe -> Teksti.paivitysVirhe
            Paivitys.Tila.Tuntematon -> Teksti.paivitysEiTarkistettu
        },
        color = Vari.kuura, style = MaterialTheme.typography.bodySmall,
    )
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        if (tila is Paivitys.Tila.Valmis) {
            Button(onClick = { Paivitys.asennaNyt(context) }) { Text(Teksti.paivitaNyt) }
        } else {
            OutlinedButton(onClick = { Paivitys.tarkista(api, context) }, enabled = tila !is Paivitys.Tila.Ladataan) { Text(Teksti.tarkistaPaivitykset) }
        }
        if (!Paivitys.lupa(context)) OutlinedButton(onClick = { avaaAsennuslupa(context) }) { Text(Teksti.salliAsennus) }
    }
}
