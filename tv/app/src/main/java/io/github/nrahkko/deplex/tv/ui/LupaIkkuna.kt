package io.github.nrahkko.deplex.tv.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.tv.material3.Button
import androidx.tv.material3.MaterialTheme
import androidx.tv.material3.OutlinedButton
import androidx.tv.material3.Text
import io.github.nrahkko.deplex.tv.data.Api
import io.github.nrahkko.deplex.tv.data.Diagnostiikka
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/**
 * TV beta.46 (ydin beta.55, päätös 9.–10.11.2026): lupakysely puhelimesta tulevalle toistolle.
 * `aina` = tarjotaanko "Salli aina" (ei kioskissa: kioskissa päättää aina ruudun ääressä oleva).
 */
data class LupaKysely(val id: String, val pyytaja: String, val nimi: String, val aina: Boolean, val aikaa: Int)

object Lupa {
    var kysely by mutableStateOf<LupaKysely?>(null)
}

/**
 * Ruudun päälle tuleva kysely: *"<pyytäjä> haluaa katsoa: <nimi>"* → Salli kerran / Salli aina / Hylkää
 * (kioskissa Hyväksy / Hylkää). Vastaamatta ytimen ilmoittama aika → ikkuna sulkeutuu (ydin hylkää).
 * Takaisin-painike = Hylkää.
 */
@Composable
fun LupaIkkuna(api: Api) {
    val k = Lupa.kysely ?: return
    val scope = rememberCoroutineScope()
    val fokus = remember(k.id) { FocusRequester() }
    var jaljella by remember(k.id) { mutableIntStateOf(k.aikaa) }
    var lahetetty by remember(k.id) { mutableStateOf(false) }

    fun vastaa(vastaus: String) {
        if (lahetetty) return
        lahetetty = true
        Diagnostiikka.kirjaa("etätoisto", "lupakysely: $vastaus")
        scope.launch {
            runCatching { api.lupa(k.id, vastaus) }
                .onFailure { Diagnostiikka.kirjaa("etätoisto", "lupavastaus epäonnistui: ${it.javaClass.simpleName}") }
            if (Lupa.kysely?.id == k.id) Lupa.kysely = null
        }
    }

    LaunchedEffect(k.id) {
        while (jaljella > 0) {
            delay(1_000)
            jaljella -= 1
        }
        if (Lupa.kysely?.id == k.id) Lupa.kysely = null
    }

    Dialog(onDismissRequest = { vastaa("hylkaa") }, properties = DialogProperties(usePlatformDefaultWidth = false)) {
        Box(Modifier.fillMaxSize().background(Color(0xCC05070A)), contentAlignment = Alignment.Center) {
            Column(
                Modifier
                    .fillMaxWidth(0.6f)
                    .background(Vari.yo1, RoundedCornerShape(16.dp))
                    .border(1.dp, Vari.yo2, RoundedCornerShape(16.dp))
                    .padding(horizontal = 32.dp, vertical = 24.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Text(Teksti.lupaOtsikko(k.pyytaja), style = MaterialTheme.typography.headlineSmall, color = Vari.lumi)
                Text(k.nimi, style = MaterialTheme.typography.titleLarge, color = Vari.lumi)
                Text(Teksti.lupaAikaa(jaljella), style = MaterialTheme.typography.bodyMedium, color = Vari.kuura)
                Spacer(Modifier.height(4.dp))
                Row(horizontalArrangement = Arrangement.spacedBy(16.dp)) {
                    Button(onClick = { vastaa("kerran") }, modifier = Modifier.focusRequester(fokus)) {
                        Text(if (k.aina) Teksti.salliKerran else Teksti.hyvaksy)
                    }
                    if (k.aina) OutlinedButton(onClick = { vastaa("aina") }) { Text(Teksti.salliAina) }
                    OutlinedButton(onClick = { vastaa("hylkaa") }) { Text(Teksti.hylkaa) }
                }
            }
        }
    }
    LaunchedEffect(k.id) { runCatching { fokus.requestFocus() } }
}
