package io.github.nrahkko.deplex.tv.ui

import android.graphics.Bitmap
import android.os.Build
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.tv.material3.Button
import androidx.tv.material3.MaterialTheme
import androidx.tv.material3.OutlinedButton
import androidx.tv.material3.Text
import com.google.zxing.BarcodeFormat
import com.google.zxing.EncodeHintType
import com.google.zxing.qrcode.QRCodeWriter
import io.github.nrahkko.deplex.tv.data.Api
import kotlinx.coroutines.delay

private fun qr(text: String, px: Int = 480): ImageBitmap {
    val m = QRCodeWriter().encode(text, BarcodeFormat.QR_CODE, px, px, mapOf(EncodeHintType.MARGIN to 1))
    val bmp = Bitmap.createBitmap(px, px, Bitmap.Config.ARGB_8888)
    for (y in 0 until px) for (x in 0 until px) bmp.setPixel(x, y, if (m[x, y]) 0xFF000000.toInt() else 0xFFFFFFFF.toInt())
    return bmp.asImageBitmap()
}

private sealed interface Tila {
    data object Aloitetaan : Tila
    data class Odottaa(val p: Api.Pairing, val qr: ImageBitmap) : Tila
    data class Loppui(val viesti: String) : Tila
}

/**
 * Pariliitos (A2): koodi ja QR-koodi ruudulle, hyväksyntä puhelimella osoitteessa /liita,
 * tunniste noudetaan kerran. Koodi vanhenee 10 minuutissa; uuden saa napista.
 *
 * TV beta.44 `kioskista`: kioskin Kirjaudu. Pyyntö lähtee kioskitunnisteella, jolloin ydin tekee hyväksytystä
 * liitoksesta vierasistunnon (kioski säilyy omistajan nimissä). Takaisin palaa kioskiin.
 */
@Composable
fun PariliitosRuutu(kioskista: Boolean = false) {
    val api = LocalApi.current
    val nav = LocalNav.current
    var tila by remember { mutableStateOf<Tila>(Tila.Aloitetaan) }
    var kierros by remember { mutableStateOf(0) }
    val nimi = remember { Build.MODEL?.takeIf { it.isNotBlank() }?.let { Teksti.televisioMalli(it) } ?: Teksti.televisio }

    LaunchedEffect(kierros) {
        tila = Tila.Aloitetaan
        val p = try {
            api.startPairing(nimi)
        } catch (e: Exception) {
            tila = Tila.Loppui(Teksti.pariVirhe)
            return@LaunchedEffect
        }
        tila = Tila.Odottaa(p, qr(p.url))
        val loppu = System.currentTimeMillis() + p.expiresIn * 1000L
        while (System.currentTimeMillis() < loppu) {
            delay(p.interval * 1000L)
            when (runCatching { api.poll(p.poll) }.getOrElse { Api.PollResult.Waiting }) {
                Api.PollResult.Waiting -> continue
                is Api.PollResult.Paired -> {
                    nav.vain(Ruutu.Profiilit)
                    return@LaunchedEffect
                }
                Api.PollResult.Rejected -> {
                    tila = Tila.Loppui(Teksti.pariHylatty)
                    return@LaunchedEffect
                }
                Api.PollResult.Expired -> break
            }
        }
        tila = Tila.Loppui(Teksti.pariVanhentui)
    }

    // 0.44.0: kieli valitaan jo ensimmäisellä käynnistyksellä; kioskin vieraalle vain tämän käynnin ajaksi.
    Box(Modifier.fillMaxSize()) {
        KieliRivi(Modifier.align(Alignment.BottomCenter).padding(bottom = 20.dp), tilapainen = kioskista, pieni = true)
        Box(Modifier.fillMaxSize().padding(start = 64.dp, end = 64.dp, top = 32.dp, bottom = 104.dp), contentAlignment = Alignment.Center) {
            when (val t = tila) {
                Tila.Aloitetaan -> Text(Teksti.ladataan, color = Vari.kuura)
                is Tila.Loppui -> Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(24.dp)) {
                    Text(t.viesti, style = MaterialTheme.typography.headlineSmall, color = Vari.lumi)
                    Row(horizontalArrangement = Arrangement.spacedBy(16.dp)) {
                        Button(onClick = { kierros++ }) { Text(Teksti.pariUusi) }
                        if (!api.kiintea) OutlinedButton(onClick = { nav.vain(Ruutu.Palvelin) }) { Text(Teksti.palvelinVaihda) }
                    }
                    if (kioskista) Text(Teksti.kirjauduTakaisin, color = Vari.kuura)
                }
                is Tila.Odottaa -> Row(horizontalArrangement = Arrangement.spacedBy(64.dp), verticalAlignment = Alignment.CenterVertically) {
                    Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(20.dp)) {
                        val osoite = api.base.removePrefix("https://") + "/liita"
                        Text(if (kioskista) Teksti.kirjauduTitle else Teksti.pariTitle, style = MaterialTheme.typography.displaySmall, color = Vari.lumi)
                        Text(if (kioskista) Teksti.kirjauduOhje(osoite) else Teksti.pariOhje(osoite), style = MaterialTheme.typography.titleLarge, color = Vari.kuura)
                        Text(
                            t.p.code,
                            fontSize = 72.sp,
                            fontWeight = FontWeight.SemiBold,
                            fontFamily = FontFamily.Monospace,
                            letterSpacing = 6.sp,
                            color = Vari.aurinko,
                        )
                        Text(Teksti.pariOdottaa, color = Vari.kuura)
                        if (kioskista) Text(Teksti.kirjauduTakaisin, color = Vari.kuura)
                        if (!api.kiintea) OutlinedButton(onClick = { nav.vain(Ruutu.Palvelin) }) { Text(Teksti.palvelinVaihda) }
                    }
                    Box(
                        Modifier.size(320.dp).background(Color.White, RoundedCornerShape(12.dp)).padding(12.dp),
                    ) {
                        Image(t.qr, contentDescription = Teksti.qrKoodi, modifier = Modifier.fillMaxSize())
                    }
                }
            }
        }
    }
}
