package io.github.nrahkko.deplex.tv.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.itemsIndexed
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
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
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.tv.material3.Button
import androidx.tv.material3.Icon
import androidx.tv.material3.ListItem
import androidx.tv.material3.MaterialTheme
import androidx.tv.material3.OutlinedButton
import androidx.tv.material3.Text
import io.github.nrahkko.deplex.tv.R
import io.github.nrahkko.deplex.tv.data.ApiException
import io.github.nrahkko.deplex.tv.data.Diagnostiikka
import kotlinx.coroutines.launch
import org.json.JSONObject

/** Valmis valinta: koodi on sama kuin ytimessä (`ilmoitus.rs`, CATEGORIES) ja verkkosivulla. */
data class Valinta(val koodi: String, val nimi: String, val selite: String)

/**
 * Valinnat (beta.13). Jokainen vastaa vianetsinnän haaraa, ja ilmoitukseen liitetään sitä
 * varten mitatut tiedot (Toistomittari, Diagnostiikka, palvelimen tilannekuva).
 */
object Valinnat {
    // beta.29: nimet ja selitteet valitulla kielellä (Teksti.valinnat); getterit, jotta kielen vaihto näkyy heti.
    private fun v(koodi: String): Valinta {
        val (nimi, selite) = Teksti.valinnat[koodi] ?: TekstitFi().valinnat[koodi] ?: (koodi to "")
        return Valinta(koodi, nimi, selite)
    }
    val eiAla get() = v("ei_ala")
    val patkii get() = v("patkii")
    val nykii get() = v("nykii")
    val epatarkka get() = v("epatarkka")
    val varit get() = v("varit")
    val aani get() = v("aani")
    val tahdistus get() = v("tahdistus")
    val tekstitys get() = v("tekstitys")
    val kelaus get() = v("kelaus")
    val kaatuu get() = v("kaatuu")
    val hidas get() = v("hidas")
    val puuttuu get() = v("puuttuu")
    val kirjautuminen get() = v("kirjautuminen")
    val muu get() = v("muu")
    val kanava get() = v("kanava")

    val soitin get() = listOf(eiAla, patkii, nykii, epatarkka, varit, aani, tahdistus, tekstitys, kelaus, muu)
    val valikko get() = listOf(kaatuu, hidas, puuttuu, kirjautuminen, muu)
    /** beta.19: suora TV. */
    val suora get() = listOf(eiAla, patkii, nykii, epatarkka, aani, tahdistus, tekstitys, kanava, muu)
}

private enum class Vaihe { VALINTA, VAHVISTA, LAHETETAAN, KIITOS }

/**
 * Vikailmoitus televisiossa: 1) valinta kaukosäätimellä, 2) vahvistus (teksti vapaaehtoinen,
 * tekniset tiedot oletuksena mukana), 3) kiitos.
 *
 * @param lahde `soitin` tai `valikko` (tallentuu teknisiin tietoihin)
 * @param sivu polku ilmoitukseen (esim. `/tv-sovellus/toisto`)
 * @param soitin soittimen tilannekuva painallushetkeltä (ennen taukoa), tai null
 * @param alku esivalinta (esim. virhenäkymästä "Toisto ei käynnisty")
 */
@Composable
fun Vikailmoitus(
    valinnat: List<Valinta>,
    lahde: String,
    sivu: String,
    kohdeId: String?,
    soitin: JSONObject?,
    alku: Valinta? = null,
    onSulje: () -> Unit,
) {
    val api = LocalApi.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var vaihe by remember { mutableStateOf(if (alku != null) Vaihe.VAHVISTA else Vaihe.VALINTA) }
    var valittu by remember { mutableStateOf(alku) }
    var teksti by remember { mutableStateOf("") }
    var kirjoittaa by remember { mutableStateOf(false) }
    var liita by remember { mutableStateOf(true) }
    var virhe by remember { mutableStateOf<String?>(null) }

    fun tekniset(): JSONObject {
        val o = JSONObject()
            .put("lahde", lahde)
            .put("laite", Diagnostiikka.laite(context))
            .put("tapahtumat", Diagnostiikka.tapahtumat())
            .put("kutsut", Diagnostiikka.kutsut())
        if (soitin != null) o.put("soitin", soitin)
        Diagnostiikka.edellinenKaatuminen(context)?.let { o.put("edellinen_kaatuminen", it) }
        return o
    }

    fun laheta() {
        val v = valittu ?: return
        vaihe = Vaihe.LAHETETAAN
        virhe = null
        scope.launch {
            try {
                val ctx = if (liita) tekniset() else null
                api.reportBug(v.koodi, teksti.trim().ifEmpty { null }, sivu, kohdeId, ctx)
                if (ctx?.has("edellinen_kaatuminen") == true) Diagnostiikka.kaatuminenIlmoitettu(context)
                vaihe = Vaihe.KIITOS
            } catch (e: ApiException) {
                virhe = if (e.status == 429) Teksti.vikaLiikaa else Teksti.vikaEpaonnistui
                vaihe = Vaihe.VAHVISTA
            } catch (e: Exception) {
                virhe = Teksti.vikaEpaonnistui
                vaihe = Vaihe.VAHVISTA
            }
        }
    }

    Dialog(onDismissRequest = onSulje, properties = DialogProperties(usePlatformDefaultWidth = false)) {
        Box(Modifier.fillMaxSize().background(Color(0xCC05070A)), contentAlignment = Alignment.Center) {
            Column(
                Modifier
                    .fillMaxWidth(0.86f)
                    .background(Vari.yo1, RoundedCornerShape(16.dp))
                    .border(1.dp, Vari.yo2, RoundedCornerShape(16.dp))
                    .padding(horizontal = 32.dp, vertical = 24.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    Icon(painterResource(R.drawable.ic_otokka), contentDescription = null, tint = Vari.aurinko, modifier = Modifier.size(28.dp))
                    Text(Teksti.vikaOtsikko, style = MaterialTheme.typography.headlineSmall, color = Vari.lumi)
                }
                when (vaihe) {
                    Vaihe.VALINTA -> ValintaRuudukko(valinnat) { v ->
                        valittu = v
                        virhe = null
                        vaihe = Vaihe.VAHVISTA
                    }
                    Vaihe.VAHVISTA, Vaihe.LAHETETAAN -> {
                        val v = valittu
                        if (v != null) {
                            Column(Modifier.background(Vari.yo2, RoundedCornerShape(10.dp)).padding(horizontal = 16.dp, vertical = 10.dp)) {
                                Text(v.nimi, style = MaterialTheme.typography.titleMedium, color = Vari.lumi)
                                Text(v.selite, style = MaterialTheme.typography.bodySmall, color = Vari.kuura)
                            }
                        }
                        val lahetaFokus = remember { FocusRequester() }
                        val tekstiFokus = remember { FocusRequester() }
                        if (kirjoittaa) {
                            BasicTextField(
                                value = teksti,
                                onValueChange = { teksti = it.take(2000) },
                                textStyle = TextStyle(color = Vari.lumi, fontSize = 16.sp),
                                cursorBrush = SolidColor(Vari.aurinko),
                                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
                                keyboardActions = KeyboardActions(onDone = { runCatching { lahetaFokus.requestFocus() } }),
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .heightIn(min = 56.dp)
                                    .border(2.dp, Vari.aurinko, RoundedCornerShape(8.dp))
                                    .padding(12.dp)
                                    .kaukosaatimelle()
                                    .focusRequester(tekstiFokus),
                            )
                            LaunchedEffect(Unit) { runCatching { tekstiFokus.requestFocus() } }
                        } else {
                            OutlinedButton(onClick = { kirjoittaa = true }) {
                                Text(if (teksti.isBlank()) Teksti.vikaLisaa else "“${teksti.take(60)}”")
                            }
                            Text(Teksti.vikaLisaaVihje, style = MaterialTheme.typography.bodySmall, color = Vari.kuura)
                        }
                        OutlinedButton(onClick = { liita = !liita }) { Text(if (liita) Teksti.vikaTekniset else Teksti.vikaEiTeknisia) }
                        if (liita) Text(Teksti.vikaTeknisetOhje, style = MaterialTheme.typography.bodySmall, color = Vari.kuura)
                        virhe?.let { Text(it, color = Vari.puolukka, style = MaterialTheme.typography.bodyMedium) }
                        Spacer(Modifier.height(4.dp))
                        Row(horizontalArrangement = Arrangement.spacedBy(16.dp)) {
                            Button(
                                onClick = { if (vaihe == Vaihe.VAHVISTA) laheta() },
                                modifier = Modifier.focusRequester(lahetaFokus),
                            ) { Text(if (vaihe == Vaihe.LAHETETAAN) Teksti.lahetetaan else Teksti.laheta) }
                            OutlinedButton(onClick = {
                                kirjoittaa = false
                                vaihe = Vaihe.VALINTA
                            }) { Text(Teksti.takaisin) }
                            OutlinedButton(onClick = onSulje) { Text(Teksti.peruuta) }
                        }
                        LaunchedEffect(valittu) { if (!kirjoittaa) runCatching { lahetaFokus.requestFocus() } }
                    }
                    Vaihe.KIITOS -> {
                        val fokus = remember { FocusRequester() }
                        Text(Teksti.vikaKiitos, style = MaterialTheme.typography.titleLarge, color = Vari.lumi)
                        Text(Teksti.vikaKiitosOhje, color = Vari.kuura)
                        Button(onClick = onSulje, modifier = Modifier.focusRequester(fokus)) { Text(Teksti.sulje) }
                        LaunchedEffect(Unit) { runCatching { fokus.requestFocus() } }
                    }
                }
            }
        }
    }
}

@Composable
private fun ValintaRuudukko(valinnat: List<Valinta>, onValitse: (Valinta) -> Unit) {
    val ensimmainen = remember { FocusRequester() }
    Text(Teksti.vikaKysymys, style = MaterialTheme.typography.titleMedium, color = Vari.lumi)
    Text(Teksti.vikaOhje, style = MaterialTheme.typography.bodySmall, color = Vari.kuura)
    LazyVerticalGrid(
        columns = GridCells.Fixed(2),
        horizontalArrangement = Arrangement.spacedBy(10.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp),
        contentPadding = PaddingValues(vertical = 4.dp),
        modifier = Modifier.fillMaxWidth().heightIn(max = 340.dp),
    ) {
        itemsIndexed(valinnat, key = { _, v -> v.koodi }) { i, v ->
            ListItem(
                selected = false,
                onClick = { onValitse(v) },
                headlineContent = { Text(v.nimi, maxLines = 1) },
                supportingContent = { Text(v.selite, maxLines = 1) },
                modifier = if (i == 0) Modifier.focusRequester(ensimmainen) else Modifier,
            )
        }
    }
    LaunchedEffect(Unit) { runCatching { ensimmainen.requestFocus() } }
}
