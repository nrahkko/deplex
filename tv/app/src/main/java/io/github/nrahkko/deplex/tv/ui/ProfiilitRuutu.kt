package io.github.nrahkko.deplex.tv.ui

import android.view.KeyEvent
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.tv.material3.Button
import androidx.tv.material3.ClickableSurfaceDefaults
import androidx.tv.material3.MaterialTheme
import androidx.tv.material3.OutlinedButton
import androidx.tv.material3.Surface
import androidx.tv.material3.Text
import coil.compose.AsyncImage
import io.github.nrahkko.deplex.tv.Nappaimet
import io.github.nrahkko.deplex.tv.data.ApiException
import kotlinx.coroutines.launch
import org.json.JSONObject

private fun vari(hex: String?): Color = runCatching { Color(android.graphics.Color.parseColor(hex ?: "#d9a441")) }.getOrDefault(Vari.aurinko)

@Composable
fun ProfiilitRuutu() {
    val api = LocalApi.current
    val nav = LocalNav.current
    val kuvat = LocalKuvat.current
    val scope = rememberCoroutineScope()
    var profiilit by remember { mutableStateOf<List<JSONObject>?>(null) }
    var virhe by remember(Kielet.koodi) { mutableStateOf<String?>(null) }  // kielen vaihto poistaa vanhankielisen viestin
    var pinFor by remember { mutableStateOf<JSONObject?>(null) }
    var yritys by remember { mutableStateOf(0) }

    LaunchedEffect(yritys) {
        virhe = null
        api.leaveProfile()
        profiilit = runCatching { api.profiles().objects() }.getOrElse { virhe = Teksti.pariVirhe; null }
    }

    fun valitse(p: JSONObject, pin: String?) {
        scope.launch {
            try {
                api.selectProfile(p.getString("id"), pin)
                pinFor = null
                nav.vain(Ruutu.Koti)
            } catch (e: ApiException) {
                virhe = when (e.code) {
                    "pin_required" -> { pinFor = p; null }
                    "wrong_pin" -> Teksti.pinYrityksia(e.body?.optInt("remaining") ?: 0)
                    "locked" -> { pinFor = null; Teksti.pinLukittu }
                    "reauth_required" -> { pinFor = null; Teksti.pinSelaimessa }
                    else -> Teksti.virhe
                }
            } catch (e: Exception) {
                virhe = Teksti.pariVirhe
            }
        }
    }

    val lista = profiilit
    val pinProfiili = pinFor
    if (pinProfiili != null) {
        PinRuutu(pinProfiili.optString("name"), virhe, onPeruuta = { pinFor = null; virhe = null }) { pin -> valitse(pinProfiili, pin) }
        return
    }
    if (lista == null) {
        Viesti(virhe ?: Teksti.ladataan, toiminto = virhe?.let { Teksti.yrita to { yritys++ } })
        return
    }
    val fokus = remember { FocusRequester() }
    Box(Modifier.fillMaxSize()) {
    Row(
        Modifier.align(Alignment.TopEnd).padding(top = 28.dp, end = 40.dp),
        horizontalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        // TV beta.44: kioskista kirjautunut vieras voi palata kioskiin jo profiilivalinnasta.
        if (api.vieras) {
            OutlinedButton(onClick = {
                vieraanLopetus(api)
                nav.vain(Ruutu.Kioski)
            }) { Text(Teksti.palaaKioskiin) }
        }
    }
    Column(Modifier.fillMaxSize(), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.Center) {
        Text(Teksti.kukaKatsoo, style = MaterialTheme.typography.displaySmall, color = Vari.lumi)
        Spacer(Modifier.height(36.dp))
        // 0.44.0: vieritettävä rivi, koska kuusi profiilia ei mahdu ruudulle vierekkäin.
        LazyRow(
            Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(40.dp, Alignment.CenterHorizontally),
            contentPadding = PaddingValues(horizontal = 48.dp, vertical = 12.dp),
        ) {
            itemsIndexed(lista, key = { _, p -> p.optString("id") }) { i, p ->
                val lukittu = p.optBoolean("locked")
                Column(horizontalAlignment = Alignment.CenterHorizontally) {
                    Surface(
                        onClick = { if (p.optBoolean("hasPin")) pinFor = p else valitse(p, null) },
                        enabled = !lukittu,
                        shape = ClickableSurfaceDefaults.shape(CircleShape),
                        scale = ClickableSurfaceDefaults.scale(focusedScale = 1.1f),
                        modifier = Modifier.size(140.dp).then(if (i == 0) Modifier.focusRequester(fokus) else Modifier),
                    ) {
                        Box(Modifier.fillMaxSize().background(vari(p.str("avatarColor"))), contentAlignment = Alignment.Center) {
                            val avatar = p.str("avatar")
                            if (avatar != null) {
                                AsyncImage(api.url(avatar), imageLoader = kuvat, contentDescription = null, contentScale = ContentScale.Crop, modifier = Modifier.fillMaxSize().clip(CircleShape))
                            } else {
                                Text(p.optString("name").take(1).uppercase(), fontSize = 56.sp, color = Color(0xFF14110A))
                            }
                        }
                    }
                    Spacer(Modifier.height(14.dp))
                    Text(p.optString("name"), style = MaterialTheme.typography.titleMedium, color = if (lukittu) Vari.kuura else Vari.lumi)
                    if (lukittu) Text(Teksti.pinLukittu, style = MaterialTheme.typography.bodySmall, color = Vari.kuura)
                }
            }
        }
        if (virhe != null) {
            Spacer(Modifier.height(32.dp))
            Text(virhe!!, color = Vari.puolukka)
        }
        // 0.44.0: kielirivi suoraan ruudulla; kioskin vieraalle tilapäinen.
        Spacer(Modifier.height(52.dp))
        KieliRivi(tilapainen = api.vieras)
    }
    }
    LaunchedEffect(lista) { fokus.kohdista() }
}

/**
 * PIN-näppäimistö kaukosäätimelle (4–6 numeroa).
 *
 * beta.28 (vikailmoitus d11b2c92): kaukosäätimen numeronäppäimet toimivat suoraan. Aiempi kommentti
 * lupasi tämän, mutta näppäimiä ei käsitelty, joten PIN piti syöttää ruudun näppäimistöltä nuolilla.
 * Numerot otetaan [Nappaimet]-käsittelijällä ennen kohdistettua painiketta (kuten kanavanvaihdossa).
 * Ensimmäisen numeronäppäimen jälkeen kohdistus siirtyy OK-painikkeeseen: muuten kaukosäätimen
 * OK painaisi kohdistettua "1"-painiketta ja lisäisi numeron. Poisto (DEL/CLEAR) pyyhkii,
 * Enter hyväksyy ja Takaisin peruu.
 */
@Composable
fun PinRuutu(nimi: String, virhe: String?, onPeruuta: () -> Unit, onOk: (String) -> Unit) {
    var pin by remember { mutableStateOf("") }
    val fokus = remember { FocusRequester() }
    val okFokus = remember { FocusRequester() }
    val hyvaksy by rememberUpdatedState(onOk)

    DisposableEffect(Unit) {
        val kasittelija: (KeyEvent) -> Boolean = handler@{ e ->
            val numero = when (e.keyCode) {
                in KeyEvent.KEYCODE_0..KeyEvent.KEYCODE_9 -> e.keyCode - KeyEvent.KEYCODE_0
                in KeyEvent.KEYCODE_NUMPAD_0..KeyEvent.KEYCODE_NUMPAD_9 -> e.keyCode - KeyEvent.KEYCODE_NUMPAD_0
                else -> -1
            }
            val poisto = e.keyCode == KeyEvent.KEYCODE_DEL || e.keyCode == KeyEvent.KEYCODE_CLEAR
            val enter = e.keyCode == KeyEvent.KEYCODE_ENTER || e.keyCode == KeyEvent.KEYCODE_NUMPAD_ENTER
            if (numero < 0 && !poisto && !enter) return@handler false
            if (e.action == KeyEvent.ACTION_DOWN && e.repeatCount == 0) {
                when {
                    poisto -> pin = pin.dropLast(1)
                    enter -> if (pin.length >= 4) { val p = pin; pin = ""; hyvaksy(p) }
                    else -> {
                        if (pin.length < 6) pin += numero.toString()
                        runCatching { okFokus.requestFocus() }
                    }
                }
            }
            true
        }
        Nappaimet.kasittelija = kasittelija
        onDispose { if (Nappaimet.kasittelija === kasittelija) Nappaimet.kasittelija = null }
    }
    BackHandler { onPeruuta() }

    Column(Modifier.fillMaxSize(), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.Center) {
        Text("${Teksti.pinOtsikko}: $nimi", style = MaterialTheme.typography.headlineMedium, color = Vari.lumi)
        Spacer(Modifier.height(20.dp))
        Text(if (pin.isEmpty()) " " else "●".repeat(pin.length), fontSize = 40.sp, letterSpacing = 12.sp, color = Vari.aurinko)
        if (virhe != null) Text(virhe, color = Vari.puolukka, modifier = Modifier.padding(top = 8.dp))
        Spacer(Modifier.height(24.dp))
        val rivit = listOf(listOf("1", "2", "3"), listOf("4", "5", "6"), listOf("7", "8", "9"), listOf(Teksti.pyyhi, "0", Teksti.ok))
        rivit.forEachIndexed { ri, rivi ->
            Row(horizontalArrangement = Arrangement.spacedBy(12.dp), modifier = Modifier.padding(vertical = 6.dp)) {
                rivi.forEachIndexed { ci, k ->
                    Button(
                        onClick = {
                            when (k) {
                                Teksti.pyyhi -> pin = pin.dropLast(1)
                                Teksti.ok -> if (pin.length >= 4) { onOk(pin); pin = "" }
                                else -> if (pin.length < 6) pin += k
                            }
                        },
                        modifier = Modifier.width(110.dp).then(
                            when {
                                ri == 0 && ci == 0 -> Modifier.focusRequester(fokus)
                                k == Teksti.ok -> Modifier.focusRequester(okFokus)
                                else -> Modifier
                            }
                        ),
                    ) { Text(k, fontSize = 22.sp) }
                }
            }
        }
        Spacer(Modifier.height(16.dp))
        Button(onClick = onPeruuta) { Text(Teksti.peruuta) }
        Spacer(Modifier.height(12.dp))
        Text(Teksti.pinNumerot, style = MaterialTheme.typography.bodySmall, color = Vari.kuura)
    }
    LaunchedEffect(Unit) { runCatching { fokus.requestFocus() } }
}
