package io.github.nrahkko.deplex.tv.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.focusGroup
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.tv.material3.Card
import androidx.tv.material3.CardDefaults
import androidx.tv.material3.MaterialTheme
import androidx.tv.material3.Text

/** Sivupalkin sisältö: profiilin elokuva-, sarja- ja kotivideokirjastot ja se, saako profiili katsoa suoraa TV:tä. */
class Valikko(val kirjastot: List<Ruutu.Kirjasto>, val suora: Boolean)

/**
 * 0.44.0: vasen valikko Kodissa ja kirjastoissa (Koti, Haku, Suora TV, kirjastot, Asetukset).
 * OK avaa; pelkkä kohdistus ei vaihda näkymää, joten listat eivät lataudu turhaan. Sisällöstä vasemmalle tultaessa
 * kohdistus menee nykyiseen näkymään. `kohdista` = kohdistus valikkoon, kun näkymä avautuu; `valikossa` kutsutaan, kun
 * kohdistus siirtyy valikkoon.
 */
@Composable
fun Sivupalkki(nyt: Ruutu, kohdista: Boolean, valikossa: () -> Unit = {}, sisalto: @Composable () -> Unit) {
    val nav = LocalNav.current
    val valikko = nav.valikko
    val valittu = remember { FocusRequester() }

    Row(Modifier.fillMaxSize()) {
        Column(
            Modifier
                .width(172.dp)
                .fillMaxHeight()
                .background(Vari.yo1)
                .onFocusChanged { if (it.hasFocus) valikossa() }
                .focusProperties { onEnter = { valittu.requestFocus() } }
                .focusGroup()
                .verticalScroll(rememberScrollState())
                .padding(start = 24.dp, end = 10.dp, top = 28.dp, bottom = 28.dp),
            verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            Text(Teksti.sovellus, Modifier.padding(start = 14.dp, bottom = 16.dp), style = MaterialTheme.typography.titleLarge, color = Vari.aurinko)
            Kohta(Teksti.koti, nyt == Ruutu.Koti, valittu) { if (nyt != Ruutu.Koti) nav.takaisin() }
            Kohta(Teksti.haku, false, valittu) {
                nav.haku = HakuTila()
                nav.mene(Ruutu.Haku)
            }
            if (valikko?.suora == true) {
                Kohta(Teksti.suoraTv, false, valittu) {
                    nav.suoranRivi = null
                    nav.mene(Ruutu.SuoraTv)
                }
            }
            valikko?.kirjastot?.forEach { k ->
                Kohta(k.nimi, nyt == k, valittu) {
                    // Kirjastosta toiseen: Takaisin palaa aina Kotiin.
                    if (k != nyt) { if (nyt is Ruutu.Kirjasto) nav.korvaa(k) else nav.mene(k) }
                }
            }
            Kohta(Teksti.asetukset, false, valittu) { nav.mene(Ruutu.Asetukset) }
        }
        Box(Modifier.weight(1f).fillMaxHeight()) { sisalto() }
    }
    if (kohdista) LaunchedEffect(nyt) { valittu.kohdista() }
}

@Composable
private fun Kohta(nimi: String, nykyinen: Boolean, valittu: FocusRequester, avaa: () -> Unit) {
    Card(
        onClick = avaa,
        modifier = Modifier.fillMaxWidth().then(if (nykyinen) Modifier.focusRequester(valittu) else Modifier),
        shape = CardDefaults.shape(RoundedCornerShape(8.dp)),
        colors = CardDefaults.colors(
            containerColor = Color.Transparent,
            contentColor = if (nykyinen) Vari.aurinko else Vari.kuura,
            focusedContainerColor = Vari.aurinko,
            focusedContentColor = Color(0xFF14110A),
        ),
        scale = CardDefaults.scale(focusedScale = 1f),
    ) {
        Text(nimi, Modifier.padding(horizontal = 14.dp, vertical = 9.dp), style = MaterialTheme.typography.titleSmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}
