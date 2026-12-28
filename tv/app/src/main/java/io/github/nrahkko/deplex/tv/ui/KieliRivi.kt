package io.github.nrahkko.deplex.tv.ui

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Dialog
import androidx.tv.material3.Border
import androidx.tv.material3.Button
import androidx.tv.material3.ButtonDefaults
import androidx.tv.material3.MaterialTheme
import androidx.tv.material3.Text
import io.github.nrahkko.deplex.tv.R

/**
 * 0.44.0 (päätös 25.12.2026: "kieli valikon tulee olla todella selkeä", turisteille): kielirivi suoraan aloitusruudulla.
 * 0.44.0 (päätös 25.12.2026): kielet lippuina. Valittu kieli näkyy nimenä ja lippuna, muut pelkkänä lippuna; kohdistettu
 * lippu avautuu nimeksi ja edellinen palaa lipuksi. Valinta kysytään molemmilla kielillä (vanha ja uusi). Englanti: puoliksi
 * Iso-Britannia ja Yhdysvallat; kiina: Kiinan lippu (päätös 25.12.2026). `tilapainen` (kioskin vieras): valinta ei tallennu
 * televisioon, ja vieraan lopetus palauttaa perheen kielen.
 */
@Composable
fun KieliRivi(modifier: Modifier = Modifier, tilapainen: Boolean = false, pieni: Boolean = false, voiKohdistaa: Boolean = true) {
    val context = LocalContext.current
    val nyt = Kielet.koodi
    var kohdistettu by remember { mutableStateOf<String?>(null) }
    var vahvista by remember { mutableStateOf<String?>(null) }
    val lipunKoko = if (pieni) Modifier.size(width = 36.dp, height = 24.dp) else Modifier.size(width = 54.dp, height = 36.dp)
    Column(modifier, horizontalAlignment = Alignment.CenterHorizontally) {
        Text(
            Kielet.RIVIN_OTSIKKO,
            style = if (pieni) MaterialTheme.typography.labelMedium else MaterialTheme.typography.titleSmall,
            color = Vari.kuura,
        )
        Spacer(Modifier.height(if (pieni) 6.dp else 12.dp))
        Row(horizontalArrangement = Arrangement.spacedBy(if (pieni) 8.dp else 14.dp), verticalAlignment = Alignment.CenterVertically) {
            Kielet.valikko.forEach { k ->
                val valittu = k.koodi == nyt
                val auki = (kohdistettu ?: nyt) == k.koodi
                Button(
                    onClick = { if (!valittu) vahvista = k.koodi },
                    border = ButtonDefaults.border(
                        border = if (valittu) Border(BorderStroke(3.dp, Vari.aurinko)) else Border.None,
                    ),
                    colors = ButtonDefaults.colors(containerColor = Vari.yo2, contentColor = Vari.lumi),
                    modifier = Modifier
                        .focusProperties { canFocus = voiKohdistaa }
                        .onFocusChanged { f ->
                            if (f.isFocused) kohdistettu = k.koodi else if (kohdistettu == k.koodi) kohdistettu = null
                        },
                ) {
                    if (auki) {
                        Text((if (valittu) "✓  " else "") + k.nimi, fontSize = if (pieni) 14.sp else 18.sp)
                        Spacer(Modifier.width(10.dp))
                    }
                    Image(painterResource(lippu(k.koodi)), contentDescription = k.nimi, modifier = lipunKoko.clip(RoundedCornerShape(3.dp)))
                }
            }
        }
    }
    vahvista?.let { uusi ->
        KieliVahvistus(nyt, uusi, onPeruuta = { vahvista = null }) {
            vahvista = null
            if (tilapainen) Kielet.asetaTilapainen(uusi) else Kielet.aseta(context, uusi)
        }
    }
}

fun lippu(koodi: String): Int = when (koodi) {
    "en" -> R.drawable.lippu_en
    "se" -> R.drawable.lippu_se
    "sv" -> R.drawable.lippu_sv
    "nb" -> R.drawable.lippu_nb
    "de" -> R.drawable.lippu_de
    "zh" -> R.drawable.lippu_zh
    else -> R.drawable.lippu_fi
}

/** Vahvistuslause kullakin kielellä; kielten nimet oikeassa muodossa (mistä, mihin). Pohjoissaame: äidinkielisen puhujan kirjoittamat muodot. */
internal class Lause(val pohja: String, val ok: String, val peru: String, val mista: Map<String, String>, val mihin: Map<String, String> = mista)

internal val LAUSEET = mapOf(
    "fi" to Lause(
        "Haluatko vaihtaa kielen {X} {Y}?", "OK", "Peruuta",
        mapOf("fi" to "suomesta", "en" to "englannista", "se" to "pohjoissaamesta", "sv" to "ruotsista", "nb" to "norjasta", "de" to "saksasta", "zh" to "kiinasta"),
        mapOf("fi" to "suomeen", "en" to "englantiin", "se" to "pohjoissaameen", "sv" to "ruotsiin", "nb" to "norjaan", "de" to "saksaan", "zh" to "kiinaan"),
    ),
    "en" to Lause(
        "Do you want to change the language from {X} to {Y}?", "OK", "Cancel",
        mapOf("fi" to "Finnish", "en" to "English", "se" to "Northern Sámi", "sv" to "Swedish", "nb" to "Norwegian", "de" to "German", "zh" to "Chinese"),
    ),
    "sv" to Lause(
        "Vill du byta språk från {X} till {Y}?", "OK", "Avbryt",
        mapOf("fi" to "finska", "en" to "engelska", "se" to "nordsamiska", "sv" to "svenska", "nb" to "norska", "de" to "tyska", "zh" to "kinesiska"),
    ),
    "nb" to Lause(
        "Vil du bytte språk fra {X} til {Y}?", "OK", "Avbryt",
        mapOf("fi" to "finsk", "en" to "engelsk", "se" to "nordsamisk", "sv" to "svensk", "nb" to "norsk", "de" to "tysk", "zh" to "kinesisk"),
    ),
    "de" to Lause(
        "Möchtest du die Sprache von {X} auf {Y} umstellen?", "OK", "Abbrechen",
        mapOf("fi" to "Finnisch", "en" to "Englisch", "se" to "Nordsamisch", "sv" to "Schwedisch", "nb" to "Norwegisch", "de" to "Deutsch", "zh" to "Chinesisch"),
    ),
    "zh" to Lause(
        "要将语言从{X}切换为{Y}吗？", "确定", "取消",
        mapOf("fi" to "芬兰语", "en" to "英语", "se" to "北萨米语", "sv" to "瑞典语", "nb" to "挪威语", "de" to "德语", "zh" to "中文"),
    ),
    "se" to Lause(
        "Hálidatgo molsot giela {X} {Y}?", "OK", "Gaskkalduhte",
        mapOf("fi" to "suomas", "en" to "engelasgielas", "se" to "sámegielas", "sv" to "ruohas", "nb" to "darogielas", "de" to "tuiskas", "zh" to "kinjas"),
        mapOf("fi" to "suomagillii", "en" to "engelasgillii", "se" to "sámegillii", "sv" to "ruohagillii", "nb" to "darogillii", "de" to "tuiskagillii", "zh" to "kinjagillii"),
    ),
)

internal fun kieliLause(kieli: String, vanha: String, uusi: String): String {
    val l = LAUSEET[kieli] ?: LAUSEET.getValue("fi")
    return l.pohja.replace("{X}", l.mista[vanha] ?: vanha).replace("{Y}", l.mihin[uusi] ?: uusi)
}

@Composable
private fun KieliVahvistus(vanha: String, uusi: String, onPeruuta: () -> Unit, onOk: () -> Unit) {
    val lv = LAUSEET[vanha] ?: LAUSEET.getValue("fi")
    val lu = LAUSEET[uusi] ?: LAUSEET.getValue("fi")
    val okFokus = remember { FocusRequester() }
    Dialog(onDismissRequest = onPeruuta) {
        Box(
            Modifier
                .widthIn(max = 760.dp)
                .clip(RoundedCornerShape(20.dp))
                .background(Color(0xFF141A26))
                .border(3.dp, Vari.aurinko, RoundedCornerShape(20.dp))
                .padding(horizontal = 40.dp, vertical = 32.dp),
        ) {
            Column {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Image(painterResource(lippu(vanha)), contentDescription = null, modifier = Modifier.size(width = 84.dp, height = 56.dp).clip(RoundedCornerShape(4.dp)))
                    Text("→", fontSize = 40.sp, color = Vari.lumi, modifier = Modifier.padding(horizontal = 20.dp))
                    Image(painterResource(lippu(uusi)), contentDescription = null, modifier = Modifier.size(width = 84.dp, height = 56.dp).clip(RoundedCornerShape(4.dp)))
                }
                Spacer(Modifier.height(18.dp))
                Text(kieliLause(vanha, vanha, uusi), style = MaterialTheme.typography.headlineSmall, color = Vari.lumi)
                Spacer(Modifier.height(6.dp))
                Text(kieliLause(uusi, vanha, uusi), style = MaterialTheme.typography.headlineSmall, color = Vari.kuura)
                Spacer(Modifier.height(24.dp))
                Row(horizontalArrangement = Arrangement.spacedBy(16.dp)) {
                    Button(onClick = onOk, modifier = Modifier.focusRequester(okFokus)) {
                        Text(if (lv.ok == lu.ok) lv.ok else "${lv.ok} · ${lu.ok}")
                    }
                    Button(onClick = onPeruuta) { Text("${lv.peru} · ${lu.peru}") }
                }
            }
        }
    }
    LaunchedEffect(Unit) { okFokus.kohdista() }
}
