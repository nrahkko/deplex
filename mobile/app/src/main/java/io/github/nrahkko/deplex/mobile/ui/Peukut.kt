package io.github.nrahkko.deplex.mobile.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.addPathNodes
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch

// alpha.10 (ydin 1.4): oma arvio. Samat viivakuvakkeet kuin verkossa (Icon.svelte: peukkuYlos, peukkuAlas, peukkuKaksi).
private const val YLOS =
    "M3.5 10.5H7V20H3.5Z M7 10.5L10.7 4.2C11.3 3.2 12.9 3.5 13 4.7L13.1 9.5H18.4C19.6 9.5 20.5 10.6 20.2 11.8L18.9 18.6C18.7 19.4 18 20 17.1 20H7"
private const val ALAS =
    "M3.5 13.5H7V4H3.5Z M7 13.5L10.7 19.8C11.3 20.8 12.9 20.5 13 19.3L13.1 14.5H18.4C19.6 14.5 20.5 13.4 20.2 12.2L18.9 5.4C18.7 4.6 18 4 17.1 4H7"
private const val TAKA =
    "M1.43 6.28H4.05V13.4H1.43Z M4.05 6.28L6.82 1.55C7.28 0.8 8.48 1.02 8.55 1.93L8.62 5.53H12.6C13.5 5.53 14.18 6.35 13.95 7.25L12.97 12.35C12.82 12.95 12.3 13.4 11.63 13.4H4.05"
private const val ETU =
    "M8.82 13.28H11.45V20.4H8.82Z M11.45 13.28L14.22 8.55C14.68 7.8 15.88 8.03 15.95 8.93L16.02 12.53H20C20.9 12.53 21.57 13.35 21.35 14.25L20.38 19.35C20.22 19.95 19.7 20.4 19.03 20.4H11.45"

/** Viivakuvake; `taytetty` täyttää kerroksen (sävy tulee Iconin tint-värinä). */
private fun kuvake(nimi: String, vararg kerrokset: Pair<String, Boolean>): ImageVector {
    val b = ImageVector.Builder(nimi, 24.dp, 24.dp, 24f, 24f)
    kerrokset.forEach { (d, taytetty) ->
        b.addPath(
            pathData = addPathNodes(d),
            fill = if (taytetty) SolidColor(Color.White) else null,
            stroke = SolidColor(Color.White),
            strokeLineWidth = 1.8f,
            strokeLineCap = StrokeCap.Round,
            strokeLineJoin = StrokeJoin.Round,
        )
    }
    return b.build()
}

private val PeukkuYlos by lazy { kuvake("peukku-ylos", YLOS to false) }
private val PeukkuYlosValittu by lazy { kuvake("peukku-ylos-valittu", YLOS to true) }
private val PeukkuAlas by lazy { kuvake("peukku-alas", ALAS to false) }
private val PeukkuAlasValittu by lazy { kuvake("peukku-alas-valittu", ALAS to true) }
private val PeukkuKaksi by lazy { kuvake("peukku-kaksi", TAKA to false, ETU to true) }

/**
 * Kolme peukkua (ei minun juttuni, pidin, rakastin). Sama painike uudelleen poistaa arvion. Virhe palauttaa
 * edellisen arvon ja kertoo siitä.
 */
@Composable
fun Arviointi(id: String, alku: Int?, tallenna: suspend (Int?) -> Unit) {
    var arvio by remember(id) { mutableStateOf(alku) }
    var virhe by remember(id) { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    Row(horizontalArrangement = Arrangement.spacedBy(4.dp), verticalAlignment = Alignment.CenterVertically) {
        listOf(-1 to Teksti.arvioAlas, 1 to Teksti.arvioYlos, 2 to Teksti.arvioRakastin).forEach { (a, nimi) ->
            val valittu = arvio == a
            IconButton(onClick = {
                val vanha = arvio
                val uusi = if (valittu) null else a
                arvio = uusi
                virhe = false
                scope.launch {
                    if (runCatching { tallenna(uusi) }.isFailure) {
                        arvio = vanha
                        virhe = true
                    }
                }
            }) {
                val kuva = when (a) {
                    -1 -> if (valittu) PeukkuAlasValittu else PeukkuAlas
                    1 -> if (valittu) PeukkuYlosValittu else PeukkuYlos
                    else -> PeukkuKaksi
                }
                Icon(kuva, nimi, tint = if (valittu) Vari.aurinko else Vari.kuura)
            }
        }
        if (virhe) Text(Teksti.arvioVirhe, color = Vari.aurinko, style = MaterialTheme.typography.bodySmall)
    }
}
