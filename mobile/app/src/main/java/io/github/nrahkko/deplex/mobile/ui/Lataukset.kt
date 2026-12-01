package io.github.nrahkko.deplex.mobile.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.media3.exoplayer.offline.Download
import coil.compose.AsyncImage
import io.github.nrahkko.deplex.mobile.app
import io.github.nrahkko.deplex.mobile.data.Latauskohde
import kotlinx.coroutines.delay

private fun Latauskohde.otsikko(): String {
    if (tyyppi != "episode") return nimi
    val etu = listOfNotNull(kausi?.let { "${Teksti.kausiLyh}$it" }, jakso?.let { "${Teksti.jaksoLyh}$it" }).joinToString(" ")
    return listOfNotNull(sarja, if (etu.isEmpty()) nimi else "$etu · $nimi").joinToString(" – ")
}

@Composable
fun Lataukset() {
    val nav = LocalNav.current
    val offline = LocalContext.current.app.offline
    val kaikki by offline.kohteet.collectAsState()
    val lataukset by offline.lataukset.collectAsState()
    var vahvistus by remember { mutableStateOf<Latauskohde?>(null) }

    LaunchedEffect(Unit) {
        while (true) {
            offline.paivita()
            delay(1000)
        }
    }
    // Näytetään vain valitun profiilin lataukset (ilman profiilia, esim. ennen valintaa, kaikki).
    val omat = kaikki.filter { Istunto.profiili == null || it.profiili == Istunto.profiili }.sortedByDescending { it.aika }

    vahvistus?.let { k ->
        androidx.compose.material3.AlertDialog(
            onDismissRequest = { vahvistus = null },
            title = { Text(Teksti.poistetaankoLataus) },
            text = { Text(k.otsikko()) },
            confirmButton = { TextButton(onClick = { offline.poista(k.id); vahvistus = null }) { Text(Teksti.poista) } },
            dismissButton = { TextButton(onClick = { vahvistus = null }) { Text(Teksti.peruuta) } },
        )
    }

    Column(Modifier.fillMaxSize()) {
        Text(Teksti.ladatut, style = MaterialTheme.typography.headlineMedium, color = Vari.aurinko, modifier = Modifier.padding(16.dp, 12.dp, 16.dp, 2.dp))
        val kaytetty = offline.cache.cacheSpace
        Text(
            Teksti.laitteella(koonTeksti(kaytetty), koonTeksti(offline.vapaaTila())) + if (Istunto.offline) Teksti.eiYhteyttaLyh else "",
            color = Vari.kuura, style = MaterialTheme.typography.bodySmall, modifier = Modifier.padding(horizontal = 16.dp),
        )
        if (omat.isEmpty()) {
            Viesti(Teksti.eiLatauksia)
            return@Column
        }
        LazyColumn(contentPadding = PaddingValues(16.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            items(omat, key = { it.id }) { k ->
                val dl = lataukset[k.id]
                val valmis = dl?.state == Download.STATE_COMPLETED
                Row(
                    Modifier.fillMaxWidth().clip(RoundedCornerShape(10.dp)).background(Vari.yo1)
                        .clickable(enabled = valmis) { nav.mene(Ruutu.Toisto(k.id, 0, offline = true)) }.padding(10.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Box(Modifier.width(72.dp).aspectRatio(2f / 3f).clip(RoundedCornerShape(6.dp)).background(Vari.yo2)) {
                        k.juliste?.let { AsyncImage(offline.tiedosto(it), contentDescription = null, contentScale = ContentScale.Crop, modifier = Modifier.fillMaxSize()) }
                    }
                    Column(Modifier.weight(1f).padding(horizontal = 12.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                        Text(k.otsikko(), color = Vari.lumi, maxLines = 2, overflow = TextOverflow.Ellipsis)
                        val rivi = listOfNotNull(
                            if (k.kestoTicks > 0) kesto(k.kestoTicks) else null,
                            when (k.laatu) { "original" -> Teksti.alkuperainenPieni; else -> k.laatu },
                            dl?.let { latausTila(it) },
                            dl?.takeIf { it.bytesDownloaded > 0 }?.let { koonTeksti(it.bytesDownloaded) },
                        )
                        Text(rivi.joinToString(" · "), color = Vari.kuura, style = MaterialTheme.typography.bodySmall)
                        if (dl != null && dl.state == Download.STATE_DOWNLOADING && dl.percentDownloaded >= 0) {
                            Box(Modifier.fillMaxWidth().height(4.dp).background(Vari.yo2)) {
                                Box(Modifier.fillMaxWidth(dl.percentDownloaded / 100f).height(4.dp).background(Vari.aurinko))
                            }
                        }
                        if (k.kohtaTicks > 0 && k.kestoTicks > 0 && valmis) {
                            Box(Modifier.fillMaxWidth().height(3.dp).background(Vari.yo2)) {
                                Box(Modifier.fillMaxWidth((k.kohtaTicks.toFloat() / k.kestoTicks).coerceIn(0f, 1f)).height(3.dp).background(Vari.kuura))
                            }
                        }
                        if (dl?.state == Download.STATE_FAILED) Text(Teksti.latausEpaonnistuiPoista, color = Vari.puolukka, style = MaterialTheme.typography.bodySmall)
                    }
                    TextButton(onClick = { vahvistus = k }) { Text(Teksti.poista) }
                }
            }
        }
    }
}
