package io.github.nrahkko.deplex.tv.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.tv.material3.Button
import androidx.tv.material3.MaterialTheme
import androidx.tv.material3.Text

/**
 * beta.29 (päätös 1.11.2026, vikailmoitus d11b2c92): kielen valinta kaukosäätimellä. Avataan
 * profiilivalinnasta (oikea yläkulma) ja Asetuksista. Valinta tallentuu tähän televisioon, ja tekstit
 * vaihtuvat heti (Teksti lukee Compose-tilaa). Takaisin sulkee muuttamatta mitään.
 */
@Composable
fun KieliValikko(onSulje: () -> Unit) {
    val context = LocalContext.current
    val fokus = remember { FocusRequester() }
    BackHandler { onSulje() }
    Column(
        Modifier.fillMaxSize().padding(48.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.Center,
    ) {
        Text(Teksti.kieliOtsikko, style = MaterialTheme.typography.displaySmall, color = Vari.lumi)
        Spacer(Modifier.height(28.dp))
        val nyt = Kielet.koodi
        Kielet.valikko.forEach { k ->
            Button(
                onClick = {
                    Kielet.aseta(context, k.koodi)
                    onSulje()
                },
                modifier = Modifier
                    .width(380.dp)
                    .padding(vertical = 5.dp)
                    .then(if (k.koodi == nyt) Modifier.focusRequester(fokus) else Modifier),
            ) {
                Text((if (k.koodi == nyt) "✓  " else "") + k.nimi)
            }
        }
        Spacer(Modifier.height(20.dp))
        Text(Teksti.kieliOhje, style = MaterialTheme.typography.bodyMedium, color = Vari.kuura, modifier = Modifier.width(620.dp))
    }
    LaunchedEffect(Unit) { runCatching { fokus.requestFocus() } }
}
