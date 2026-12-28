package io.github.nrahkko.deplex.tv.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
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
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.tv.material3.Button
import androidx.tv.material3.MaterialTheme
import androidx.tv.material3.Text
import io.github.nrahkko.deplex.tv.data.Api
import io.github.nrahkko.deplex.tv.data.Diagnostiikka
import io.github.nrahkko.deplex.tv.data.normalisoiPalvelin
import kotlinx.coroutines.launch

/**
 * Palvelimen osoite (julkinen versio, jossa osoitetta ei ole kiinnitetty rakennuksessa).
 * Osoite kokeillaan (`/healthz` vastaa "ok") ennen tallennusta; sen jälkeen pariliitos.
 * Versiossa, jossa osoite on kiinnitetty (`url`), tätä näkymää ei näytetä.
 */
@Composable
fun PalvelinRuutu() {
    val api = LocalApi.current
    val nav = LocalNav.current
    val scope = rememberCoroutineScope()
    var osoite by remember { mutableStateOf(api.base.removePrefix("https://")) }
    var viesti by remember { mutableStateOf<String?>(null) }
    var kokeillaan by remember { mutableStateOf(false) }
    val kentta = remember { FocusRequester() }

    fun jatka() {
        if (kokeillaan) return
        val url = normalisoiPalvelin(osoite)
        if (url == null) {
            viesti = Teksti.palvelinVirheellinen
            return
        }
        kokeillaan = true
        viesti = null
        scope.launch {
            when (api.kokeilePalvelin(url)) {
                Api.Koe.Ok -> {
                    Diagnostiikka.kirjaa("palvelin", "osoite asetettu")
                    api.asetaPalvelin(url)
                    nav.vain(Ruutu.Pariliitos)
                }
                Api.Koe.EiYhteytta -> viesti = Teksti.pariVirhe
                Api.Koe.EiPalvelin -> viesti = Teksti.palvelinEiDeplex
            }
            kokeillaan = false
        }
    }

    Box(Modifier.fillMaxSize()) {
        KieliRivi(Modifier.align(Alignment.BottomCenter).padding(bottom = 20.dp), pieni = true)
        Column(
            Modifier.fillMaxSize().padding(start = 64.dp, end = 64.dp, top = 32.dp, bottom = 104.dp),
            verticalArrangement = Arrangement.spacedBy(24.dp, Alignment.CenterVertically),
        ) {
            Text(Teksti.palvelinOtsikko, style = MaterialTheme.typography.displaySmall, color = Vari.lumi)
            Text(Teksti.palvelinOhje, style = MaterialTheme.typography.titleLarge, color = Vari.kuura)
            BasicTextField(
                value = osoite,
                onValueChange = { osoite = it.replace("\n", "").take(200) },
                singleLine = true,
                textStyle = TextStyle(color = Vari.lumi, fontSize = 28.sp),
                cursorBrush = SolidColor(Vari.aurinko),
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri, imeAction = ImeAction.Go),
                keyboardActions = KeyboardActions(onGo = { jatka() }),
                modifier = Modifier.fillMaxWidth().background(Vari.yo2, RoundedCornerShape(10.dp)).padding(18.dp).focusRequester(kentta),
                decorationBox = { inner ->
                    if (osoite.isEmpty()) Text("media.example.org", color = Vari.kuura, fontSize = 28.sp)
                    inner()
                },
            )
            Row(horizontalArrangement = Arrangement.spacedBy(24.dp), verticalAlignment = Alignment.CenterVertically) {
                Button(onClick = { jatka() }, enabled = !kokeillaan) {
                    Text(if (kokeillaan) Teksti.palvelinKokeillaan else Teksti.palvelinJatka)
                }
                viesti?.let { Text(it, style = MaterialTheme.typography.titleMedium, color = Vari.puolukka) }
            }
        }
    }
    LaunchedEffect(Unit) { runCatching { kentta.requestFocus() } }
}
