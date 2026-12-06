package io.github.nrahkko.deplex.mobile.ui

import android.content.Context
import androidx.annotation.OptIn
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.path
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.media3.common.C
import androidx.media3.common.Player
import androidx.media3.common.util.UnstableApi

/**
 * alpha.12 (ydin 1.6): tekstityksen ajoitus. Ydin siirtää WebVTT:n ajat (`siirto=<ms>`, + = teksti myöhemmin);
 * valinta tallentuu tälle puhelimelle kohdekohtaisesti (syy voi olla laitekohtainen).
 */
internal object Tekstisiirto {
    const val ASKEL_MS = 250
    const val RAJA_MS = 60_000

    private fun prefs(c: Context) = c.getSharedPreferences("tekstisiirto", Context.MODE_PRIVATE)

    fun lue(c: Context, id: String): Int = prefs(c).getInt(id, 0).coerceIn(-RAJA_MS, RAJA_MS)

    fun tallenna(c: Context, id: String, ms: Int) {
        prefs(c).edit().apply { if (ms == 0) remove(id) else putInt(id, ms) }.apply()
    }

    /** Tekstityksen osoite siirrolla (0 = sellaisenaan). */
    fun osoite(url: String?, ms: Int): String? = if (url == null || ms == 0) url else url + (if ('?' in url) "&" else "?") + "siirto=" + ms

    /** Juuri nyt valittu tekstitysraita (ytimen raitanumero) tai null, jos mikään ei ole valittuna. */
    @OptIn(UnstableApi::class)
    fun valittuRaita(player: Player): Int? {
        for (g in player.currentTracks.groups) {
            if (g.type != C.TRACK_TYPE_TEXT || !g.isSelected) continue
            for (i in 0 until g.length) {
                if (!g.isTrackSelected(i)) continue
                // Media3 voi lisätä tunnisteen eteen lähteen numeron ("1:t3").
                g.getTrackFormat(i).id?.substringAfterLast(':')?.removePrefix("t")?.toIntOrNull()?.let { return it }
            }
        }
        return null
    }

    /** "+0,50 s", "−1,25 s" tai "0,00 s". */
    fun teksti(ms: Int): String {
        val etu = if (ms > 0) "+" else if (ms < 0) "−" else ""
        val a = kotlin.math.abs(ms)
        return "%s%d,%02d s".format(etu, a / 1000, a % 1000 / 10)
    }
}

/** Ajoituksen kuvake (kello ja tekstitysrivi), sama kuin televisiossa. */
internal val AjoitusKuvake: ImageVector by lazy {
    ImageVector.Builder("Ajoitus", 24.dp, 24.dp, 24f, 24f).apply {
        path(stroke = SolidColor(Color.White), strokeLineWidth = 1.8f, strokeLineCap = StrokeCap.Round, strokeLineJoin = StrokeJoin.Round) {
            moveTo(12f, 3.5f)
            arcToRelative(6f, 6f, 0f, true, false, 0f, 12f)
            arcToRelative(6f, 6f, 0f, false, false, 0f, -12f)
            close()
            moveTo(12f, 6.5f)
            verticalLineToRelative(3f)
            lineToRelative(2f, 1.5f)
            moveTo(5f, 19.5f)
            horizontalLineToRelative(9f)
            moveTo(17f, 19.5f)
            horizontalLineToRelative(2f)
        }
    }.build()
}

/** Pieni paneeli soittimen yläreunassa: kuva ja tekstitys näkyvät säädön aikana. */
@Composable
internal fun AjoitusPaneeli(siirto: Int, onMuuta: (Int) -> Unit, onNollaa: () -> Unit, onSulje: () -> Unit) {
    val napit = ButtonDefaults.outlinedButtonColors(containerColor = Color(0x33FFFFFF), contentColor = Color.White)
    Box(Modifier.fillMaxSize().padding(top = 56.dp, start = 12.dp, end = 12.dp), contentAlignment = Alignment.TopCenter) {
        Column(
            Modifier.background(Color(0xE60D1628), RoundedCornerShape(14.dp)).padding(horizontal = 16.dp, vertical = 10.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Text(Teksti.ajoitus, color = Color.White, style = MaterialTheme.typography.titleSmall)
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                OutlinedButton(onClick = { onMuuta(-Tekstisiirto.ASKEL_MS) }, colors = napit) { Text("−") }
                Text(Tekstisiirto.teksti(siirto), color = Color.White, style = MaterialTheme.typography.titleMedium, modifier = Modifier.width(96.dp), textAlign = TextAlign.Center)
                OutlinedButton(onClick = { onMuuta(Tekstisiirto.ASKEL_MS) }, colors = napit) { Text("+") }
                TextButton(onClick = onNollaa, enabled = siirto != 0) { Text(Teksti.ajoitusNollaa, color = Color.White) }
                TextButton(onClick = onSulje) { Text(Teksti.sulje, color = Color.White) }
            }
            Text(Teksti.ajoitusAiemmin + "  −  /  +  " + Teksti.ajoitusMyohemmin + " · " + Teksti.ajoitusHuom, color = Color(0xB3FFFFFF), style = MaterialTheme.typography.bodySmall, textAlign = TextAlign.Center)
        }
    }
}
