package io.github.nrahkko.deplex.tv.ui

import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.provider.Settings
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
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.tv.material3.Button
import androidx.tv.material3.MaterialTheme
import androidx.tv.material3.OutlinedButton
import androidx.tv.material3.Text
import io.github.nrahkko.deplex.tv.BuildConfig
import io.github.nrahkko.deplex.tv.data.Julkaisut
import io.github.nrahkko.deplex.tv.data.Paivitys

/**
 * beta.23: päivitys on ladattu, mutta Android ei asenna sitä ilman kuittausta (Android 9–11,
 * lupa asentaa sovelluksia puuttuu, tai järjestelmä vaati kuittauksen). Näytetään vain kotinäkymässä.
 */
@Composable
fun PaivitysKehotus() {
    val context = LocalContext.current
    val versio = (Paivitys.tila as? Paivitys.Tila.Valmis)?.versio ?: return
    val fokus = remember { FocusRequester() }
    Dialog(onDismissRequest = { Paivitys.kehotus = false }, properties = DialogProperties(usePlatformDefaultWidth = false)) {
        Box(Modifier.fillMaxSize().background(Color(0xCC05070A)), contentAlignment = Alignment.Center) {
            Column(
                Modifier
                    .fillMaxWidth(0.6f)
                    .background(Vari.yo1, RoundedCornerShape(16.dp))
                    .border(1.dp, Vari.yo2, RoundedCornerShape(16.dp))
                    .padding(horizontal = 32.dp, vertical = 24.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Text(Teksti.paivitysOtsikko, style = MaterialTheme.typography.headlineSmall, color = Vari.lumi)
                Text(Teksti.paivitysValmis(versio), style = MaterialTheme.typography.bodyLarge, color = Vari.lumi)
                Text(Teksti.nykyinenVersio(BuildConfig.VERSION_NAME), style = MaterialTheme.typography.bodyMedium, color = Vari.kuura)
                Muutokset()
                Text(Teksti.paivitysOhje, style = MaterialTheme.typography.bodyMedium, color = Vari.kuura)
                if (!Paivitys.lupa(context)) Text(Teksti.paivitysLupaKysytaan, style = MaterialTheme.typography.bodyMedium, color = Vari.kuura)
                Spacer(Modifier.height(4.dp))
                Row(horizontalArrangement = Arrangement.spacedBy(16.dp)) {
                    Button(onClick = { Paivitys.asennaNyt(context) }, modifier = Modifier.focusRequester(fokus)) { Text(Teksti.paivitaNyt) }
                    OutlinedButton(onClick = { Paivitys.myohemmin(context) }) { Text(Teksti.myohemmin) }
                }
            }
        }
    }
    LaunchedEffect(Unit) { runCatching { fokus.requestFocus() } }
}

/** Androidin "Asenna tuntemattomia sovelluksia" -asetus tälle sovellukselle; false, jos ei löydy. */
fun avaaAsennuslupa(context: Context): Boolean = try {
    context.startActivity(
        Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:${context.packageName}"))
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
    )
    true
} catch (e: ActivityNotFoundException) {
    false
} catch (e: SecurityException) {
    false
}

/**
 * 0.31.0: mitä on lisätty, muutettu, korjattu ja poistettu (palvelimen tiedoista). Televisiossa ei vieritetä
 * kaukosäätimellä tekstiä, joten näytetään tiivis lista: enintään kolme julkaisua ja kustakin osiosta kolme kohtaa.
 */
@Composable
fun Muutokset() {
    val js = Paivitys.muutokset ?: return
    val julkaisut = remember(js, Kielet.koodi) { Julkaisut.jasenna(js, Kielet.koodi) }
    if (julkaisut.isEmpty()) return
    Text(Teksti.mitaUutta, style = MaterialTheme.typography.titleMedium, color = Vari.lumi)
    for (j in julkaisut.take(3)) {
        Text(j.versio, style = MaterialTheme.typography.labelLarge, color = Vari.lumi)
        for (v in j.varoitukset.take(2)) Text("⚠ $v", style = MaterialTheme.typography.bodySmall, color = Color(0xFFFFB4A9), maxLines = 2)
        for ((osio, kohdat) in j.osiot) {
            val alku = if (osio == "removed") Color(0xFFFFB4A9) else Vari.kuura
            Text(Teksti.osio(osio) + ": " + kohdat.take(3).joinToString(" · ") + if (kohdat.size > 3) " …" else "",
                style = MaterialTheme.typography.bodySmall, color = alku, maxLines = 2)
        }
    }
    if (julkaisut.size > 3) Text("…", style = MaterialTheme.typography.bodySmall, color = Vari.kuura)
}
