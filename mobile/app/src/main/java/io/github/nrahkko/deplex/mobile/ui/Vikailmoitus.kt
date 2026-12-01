package io.github.nrahkko.deplex.mobile.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Checkbox
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.RadioButton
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
import io.github.nrahkko.deplex.mobile.data.ApiException
import io.github.nrahkko.deplex.mobile.data.Diagnostiikka
import kotlinx.coroutines.launch
import org.json.JSONObject

/** Valinta: koodi on sama kuin ytimessä (`ilmoitus.rs`, CATEGORIES), verkkosivulla ja TV-sovelluksessa. */
data class Valinta(val koodi: String, val nimi: String, val selite: String)

/** alpha.3: vikailmoituksen valinnat valitulla kielellä (getterit, jotta kielen vaihto näkyy heti). */
object Valinnat {
    private fun v(koodi: String): Valinta {
        val (nimi, selite) = Teksti.valinnat[koodi] ?: TekstitFi().valinnat[koodi] ?: (koodi to "")
        return Valinta(koodi, nimi, selite)
    }
    val eiAla get() = v("ei_ala")
    val soitin get() = listOf("ei_ala", "patkii", "nykii", "epatarkka", "varit", "aani", "tahdistus", "tekstitys", "kelaus", "muu").map(::v)
    val valikko get() = listOf("kaatuu", "hidas", "puuttuu", "kirjautuminen", "muu").map(::v)
    val suora get() = listOf("ei_ala", "patkii", "nykii", "epatarkka", "aani", "tahdistus", "tekstitys", "kanava", "muu").map(::v)
}

/**
 * alpha.3: vikailmoitus puhelimessa (kuten TV-sovelluksessa): valinta, vapaaehtoinen teksti, tekniset tiedot
 * (oletuksena mukana) ja lähetys. `sivu` = polku ilmoitukseen, `soitin` = soittimen tilannekuva tai null.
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
    var valittu by remember { mutableStateOf(alku) }
    var teksti by remember { mutableStateOf("") }
    var liita by remember { mutableStateOf(true) }
    var tila by remember { mutableStateOf("valinta") }
    var virhe by remember { mutableStateOf<String?>(null) }

    fun laheta() {
        val v = valittu ?: return
        tila = "lahetetaan"
        virhe = null
        scope.launch {
            try {
                val ctx = if (liita) {
                    JSONObject().put("lahde", lahde).put("laite", Diagnostiikka.laite(context)).put("tapahtumat", Diagnostiikka.tapahtumat())
                        .apply { if (soitin != null) put("soitin", soitin) }
                } else {
                    null
                }
                api.reportBug(v.koodi, teksti.trim().ifEmpty { null }, sivu, kohdeId, ctx)
                tila = "kiitos"
            } catch (e: ApiException) {
                tila = "valinta"
                virhe = if (e.status == 429) Teksti.vikaLiikaa else Teksti.vikaEpaonnistui
            } catch (e: Exception) {
                tila = "valinta"
                virhe = Teksti.vikaEpaonnistui
            }
        }
    }

    if (tila == "kiitos") {
        AlertDialog(
            onDismissRequest = onSulje,
            title = { Text(Teksti.vikaKiitos) },
            text = { Text(Teksti.vikaKiitosOhje) },
            confirmButton = { TextButton(onClick = onSulje) { Text(Teksti.sulje) } },
        )
        return
    }
    AlertDialog(
        onDismissRequest = onSulje,
        title = { Text(Teksti.vikaOtsikko) },
        text = {
            Column(Modifier.heightIn(max = 520.dp).verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Text(Teksti.vikaKysymys, style = MaterialTheme.typography.titleSmall)
                valinnat.forEach { v ->
                    Row(Modifier.fillMaxWidth().clickable { valittu = v }, verticalAlignment = Alignment.CenterVertically) {
                        RadioButton(selected = valittu?.koodi == v.koodi, onClick = { valittu = v })
                        Column(Modifier.padding(vertical = 4.dp)) {
                            Text(v.nimi)
                            Text(v.selite, style = MaterialTheme.typography.bodySmall, color = Vari.kuura)
                        }
                    }
                }
                OutlinedTextField(
                    value = teksti,
                    onValueChange = { teksti = it.take(2000) },
                    label = { Text(Teksti.vikaLisaa) },
                    modifier = Modifier.fillMaxWidth().padding(top = 8.dp),
                    minLines = 2,
                )
                Row(Modifier.fillMaxWidth().clickable { liita = !liita }, verticalAlignment = Alignment.CenterVertically) {
                    Checkbox(checked = liita, onCheckedChange = { liita = it })
                    Text(Teksti.vikaLiitaTekniset)
                }
                Text(Teksti.vikaTeknisetOhje, style = MaterialTheme.typography.bodySmall, color = Vari.kuura)
                virhe?.let { Text(it, color = Vari.puolukka) }
            }
        },
        confirmButton = {
            TextButton(onClick = { laheta() }, enabled = valittu != null && tila != "lahetetaan") {
                Text(if (tila == "lahetetaan") Teksti.lahetetaan else Teksti.laheta)
            }
        },
        dismissButton = { TextButton(onClick = onSulje) { Text(Teksti.peruuta) } },
    )
}
