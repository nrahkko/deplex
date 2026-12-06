package io.github.nrahkko.deplex.mobile.ui

import androidx.compose.foundation.layout.Box
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.addPathNodes
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import io.github.nrahkko.deplex.mobile.data.Api
import io.github.nrahkko.deplex.mobile.data.ApiException
import io.github.nrahkko.deplex.mobile.data.Diagnostiikka
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import org.json.JSONObject

/**
 * alpha.4 (ydin beta.56): Toista telkkarissa. Sama lista kuin verkkosovelluksessa: Chromecastit ja
 * Media-televisiot, joissa Media on auki samassa verkossa. Media-televisio voi kysyä ruudulla luvan
 * (toisen tilin pyyntö tai kioskitelevisio); puhelin odottaa vastausta ja kertoo, mitä televisiossa tapahtui.
 */

/** Material-kuvake "cast" (Apache 2.0); ydinkuvakkeissa sitä ei ole. */
val TelkkariKuvake: ImageVector by lazy {
    ImageVector.Builder("cast", 24.dp, 24.dp, 24f, 24f).addPath(
        addPathNodes(
            "M21,3L3,3c-1.1,0 -2,0.9 -2,2v3h2L3,5h18v14h-7v2h7c1.1,0 2,-0.9 2,-2L23,5c0,-1.1 -0.9,-2 -2,-2z" +
                "M1,18v3h3c0,-1.66 -1.34,-3 -3,-3zM1,14v2c2.76,0 5,2.24 5,5h2c0,-3.87 -3.13,-7 -7,-7z" +
                "M1,10v2c4.97,0 9,4.03 9,9h2c0,-6.08 -4.93,-11 -11,-11z",
        ),
        fill = SolidColor(Color.White),
    ).build()
}

private sealed interface Vaihe {
    data object Lista : Vaihe
    data class Odottaa(val laite: Api.Telkkari) : Vaihe
    data class Ohjain(val laite: Api.Telkkari) : Vaihe
    data class Virhe(val teksti: String) : Vaihe
}

/** Virheen selitys käyttäjälle palvelimen vastauksesta. */
private fun selitys(e: Exception): String {
    if (e !is ApiException) return Teksti.yhteysVirhe
    val viesti = e.body?.optString("message").orEmpty()
    return when {
        e.status == 403 && viesti.contains("hylättiin") -> Teksti.telkkariHylkasi
        e.status == 403 && viesti.contains("ei vastattu") -> Teksti.telkkariEiVastannut
        e.status == 409 && viesti.contains("toinen pyyntö") -> Teksti.telkkariToinenPyynto
        e.status == 429 -> Teksti.telkkariLiianMonta
        e.status == 404 -> Teksti.telkkariPoistui
        e.status == 502 -> Teksti.telkkariEiVastaa
        else -> Teksti.telkkariEiOnnistunut
    }
}

/**
 * Dialogi: valitse televisio → odota → kaukosäädin. `alkuTicks` antaa kohdan, josta televisio jatkaa
 * (soittimesta nykyinen kohta). `onAlkoi` kutsutaan, kun televisio aloitti (soitin pysäyttää oman toistonsa).
 */
@Composable
fun TelkkariDialogi(itemId: String, alkuTicks: Long, aani: Int? = null, onAlkoi: () -> Unit = {}, onSulje: () -> Unit) {
    val api = LocalApi.current
    val scope = rememberCoroutineScope()
    var vaihe by remember { mutableStateOf<Vaihe>(Vaihe.Lista) }
    var lista by remember { mutableStateOf<Api.Telkkarit?>(null) }
    var listaVirhe by remember { mutableStateOf<String?>(null) }
    var kierros by remember { mutableStateOf(0) }

    LaunchedEffect(kierros) {
        listaVirhe = null
        try {
            val l = api.telkkarit()
            lista = l
            // Oma toisto jo käynnissä tästä kohteesta: suoraan kaukosäätimeen.
            l.laitteet.firstOrNull { it.toisto?.optBoolean("mine") == true && it.toisto.optString("itemId") == itemId }
                ?.let { vaihe = Vaihe.Ohjain(it) }
        } catch (e: Exception) {
            listaVirhe = selitys(e)
        }
    }

    fun toista(t: Api.Telkkari) {
        vaihe = Vaihe.Odottaa(t)
        scope.launch {
            try {
                api.toistaTelkkarissa(t.id, itemId, alkuTicks, aani)
                Diagnostiikka.kirjaa("telkkari", "toisto alkoi: ${if (t.media) "Media-televisio" else "Chromecast"}")
                onAlkoi()
                vaihe = Vaihe.Ohjain(t)
            } catch (e: Exception) {
                Diagnostiikka.kirjaa("telkkari", "toisto ei alkanut: ${e.message}")
                vaihe = Vaihe.Virhe(selitys(e))
            }
        }
    }

    val v = vaihe
    AlertDialog(
        onDismissRequest = { if (v !is Vaihe.Odottaa) onSulje() },
        title = {
            Text(
                when (v) {
                    is Vaihe.Ohjain -> v.laite.nimi
                    is Vaihe.Odottaa -> v.laite.nimi
                    else -> Teksti.toistaTelkkarissa
                },
            )
        },
        text = {
            when (v) {
                Vaihe.Lista -> LaiteLista(lista, listaVirhe, onValitse = ::toista)
                is Vaihe.Odottaa -> Odotus(v.laite)
                is Vaihe.Ohjain -> Kaukosaadin(v.laite)
                is Vaihe.Virhe -> Text(v.teksti)
            }
        },
        confirmButton = {
            when (v) {
                is Vaihe.Virhe -> TextButton(onClick = { vaihe = Vaihe.Lista; kierros++ }) { Text(Teksti.takaisin) }
                Vaihe.Lista -> TextButton(onClick = { lista = null; kierros++ }) { Text(Teksti.paivitaLista) }
                else -> {}
            }
        },
        dismissButton = {
            if (v !is Vaihe.Odottaa) TextButton(onClick = onSulje) { Text(Teksti.sulje) }
        },
    )
}

@Composable
private fun LaiteLista(lista: Api.Telkkarit?, virhe: String?, onValitse: (Api.Telkkari) -> Unit) {
    if (virhe != null) {
        Text(virhe)
        return
    }
    if (lista == null) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp)
            Text(Teksti.haetaanTelkkareita)
        }
        return
    }
    Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
        if (lista.laitteet.isEmpty()) Text(Teksti.eiTelkkareita)
        lista.laitteet.forEach { t ->
            val kaytossa = t.toisto?.let { s ->
                if (s.optBoolean("mine")) Teksti.toistaa(s.optString("title")) else Teksti.kaytossa(s.optString("profileName"))
            }
            Row(
                Modifier.fillMaxWidth().clickable(enabled = t.tavoitettavissa) { onValitse(t) }.padding(vertical = 10.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Icon(TelkkariKuvake, null, tint = if (t.tavoitettavissa) Vari.aurinko else Vari.kuura)
                Column(Modifier.weight(1f)) {
                    Text(t.nimi, color = if (t.tavoitettavissa) Color.Unspecified else Vari.kuura)
                    val ali = kaytossa ?: when {
                        !t.tavoitettavissa -> Teksti.telkkariEiVastaa
                        t.media -> Teksti.mediaTelkkari
                        else -> "Chromecast"
                    }
                    Text(ali, style = MaterialTheme.typography.bodySmall, color = Vari.kuura, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            }
        }
        if (lista.vihje) Text(Teksti.avaaMediaTelkkarissa, style = MaterialTheme.typography.bodySmall, color = Vari.kuura)
    }
}

@Composable
private fun Odotus(t: Api.Telkkari) {
    var pitka by remember { mutableStateOf(false) }
    LaunchedEffect(t) {
        delay(2_500)
        pitka = true
    }
    Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp)
            Text(Teksti.odotetaanTelkkaria)
        }
        // Media-televisio voi kysyä luvan ruudulla (toisen tilin televisio tai kioski).
        if (pitka && t.media) Text(Teksti.hyvaksyTelkkarissa, style = MaterialTheme.typography.bodySmall, color = Vari.kuura)
    }
}

@Composable
private fun Kaukosaadin(t: Api.Telkkari) {
    val api = LocalApi.current
    val scope = rememberCoroutineScope()
    var toisto by remember { mutableStateOf<JSONObject?>(t.toisto) }
    // alpha.13 (ydin 1.7): sallitut toiminnot tilakyselystä (Media-televisio kertoo, osaako sovellus kaukosäätimen).
    var laite by remember { mutableStateOf(t) }
    var paattyi by remember { mutableStateOf(false) }
    var virhe by remember { mutableStateOf<String?>(null) }
    var paivita by remember { mutableStateOf(0) }

    LaunchedEffect(t.id, paivita) {
        var tyhjia = 0
        while (true) {
            try {
                val nyt = api.telkkari(t.id)
                laite = nyt
                val s = nyt.toisto
                if (s != null) {
                    toisto = s
                    tyhjia = 0
                } else if (++tyhjia >= 3) {
                    // Media-televisio aloittaa hetken viiveellä; kolme tyhjää tilaa peräkkäin = toisto loppui.
                    paattyi = true
                    toisto = null
                }
            } catch (e: Exception) {
                if (e is ApiException && e.status == 404) {
                    paattyi = true
                    toisto = null
                }
            }
            delay(2_000)
        }
    }

    fun ohjaa(action: String, value: Double? = null) {
        scope.launch {
            virhe = runCatching { api.ohjaaTelkkaria(t.id, action, value) }.exceptionOrNull()?.let { selitys(it as? Exception ?: Exception(it)) }
            paivita++
        }
    }

    Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
        val s = toisto
        when {
            s != null -> {
                Text(s.optString("title"), style = MaterialTheme.typography.titleMedium)
                s.optString("subtitle").takeIf { it.isNotEmpty() && it != "null" }?.let { Text(it, color = Vari.kuura) }
                val tila = s.optString("playerState")
                Text(
                    when (tila) {
                        "PLAYING" -> Teksti.telkkariToistaa
                        "PAUSED" -> Teksti.telkkariTauolla
                        "BUFFERING" -> Teksti.telkkariAloittaa
                        else -> Teksti.telkkariValmis
                    },
                    color = Vari.kuura, style = MaterialTheme.typography.bodySmall,
                )
                val kesto = s.optDouble("duration").takeIf { !it.isNaN() && it > 0 }
                val kohta = s.optDouble("position").takeIf { !it.isNaN() } ?: 0.0
                if (kesto != null) {
                    LinearProgressIndicator(progress = { (kohta / kesto).toFloat().coerceIn(0f, 1f) }, modifier = Modifier.fillMaxWidth())
                    Text("${aika(kohta)} / ${aika(kesto)}", style = MaterialTheme.typography.bodySmall, color = Vari.kuura)
                }
                val ohjattava = laite.voi("pause") && laite.voi("seek")
                if (ohjattava) {
                    // Chromecast: palvelin ohjaa televisiota. Media-televisio (ydin 1.7, TV beta.52): komennot sovellukselle.
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        OutlinedButton(onClick = { ohjaa("seek", (kohta - 30).coerceAtLeast(0.0)) }) { Text("−30 s") }
                        OutlinedButton(onClick = { ohjaa(if (tila == "PAUSED") "play" else "pause") }) {
                            Text(if (tila == "PAUSED") Teksti.jatka else Teksti.tauko)
                        }
                        OutlinedButton(onClick = { ohjaa("seek", kohta + 30) }) { Text("+30 s") }
                    }
                }
                // alpha.13: tekstitys ja ääniraita Media-televisiossa (televisio jatkaa samasta kohdasta valitulla raidalla).
                if (t.media && laite.voi("subtitle") && laite.voi("audio")) {
                    val tekstit = s.optJSONArray("subtitles")?.objects().orEmpty()
                    val aanet = s.optJSONArray("audioTracks")?.objects().orEmpty()
                    val tekstiNyt = if (s.isNull("subtitleIndex")) -1 else s.optInt("subtitleIndex", -1)
                    val aaniNyt = if (s.isNull("audioIndex")) null else s.optInt("audioIndex")
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        if (tekstit.isNotEmpty()) RaitaValikko(
                            otsikko = Teksti.tekstitys,
                            rivit = listOf(-1 to Teksti.eiTekstitysta) + tekstit.map { it.optInt("index", -1) to raidanNimi(it) },
                            valittu = tekstiNyt,
                        ) { ohjaa("subtitle", it.toDouble()) }
                        if (aanet.size > 1) RaitaValikko(
                            otsikko = Teksti.aani,
                            rivit = aanet.map { it.optInt("index", -1) to raidanNimi(it) },
                            valittu = aaniNyt,
                        ) { ohjaa("audio", it.toDouble()) }
                    }
                }
                Button(onClick = { ohjaa("stop") }) { Text(Teksti.lopetaTelkkarissa) }
                if (t.media && !ohjattava) Text(Teksti.mediaTelkkariOhjaus, style = MaterialTheme.typography.bodySmall, color = Vari.kuura)
            }
            paattyi -> Text(Teksti.telkkariToistoPaattyi)
            else -> Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp)
                Text(Teksti.telkkariAloittaa)
            }
        }
        virhe?.let { Text(it, color = Vari.aurinko, style = MaterialTheme.typography.bodySmall) }
    }
}

/** alpha.13: raidan nimi kaukosäätimessä: oma nimi tai kieli. */
private fun raidanNimi(r: JSONObject): String =
    r.optString("title").takeIf { it.isNotBlank() && it != "null" } ?: r.optString("language").takeIf { it.isNotBlank() && it != "null" } ?: Teksti.raita(r.optInt("index"))

/** alpha.13: raitavalinta kaukosäätimessä (tekstitys tai ääni). */
@Composable
private fun RaitaValikko(otsikko: String, rivit: List<Pair<Int, String>>, valittu: Int?, onValitse: (Int) -> Unit) {
    var auki by remember { mutableStateOf(false) }
    Box {
        OutlinedButton(onClick = { auki = true }) { Text(otsikko) }
        DropdownMenu(expanded = auki, onDismissRequest = { auki = false }) {
            rivit.forEach { (i, nimi) ->
                DropdownMenuItem(
                    text = { Text((if (i == valittu) "✓ " else "") + nimi) },
                    onClick = {
                        auki = false
                        if (i != valittu) onValitse(i)
                    },
                )
            }
        }
    }
}

private fun aika(s: Double): String {
    val t = s.toLong()
    val h = t / 3600
    val m = (t % 3600) / 60
    val sek = t % 60
    return if (h > 0) "%d:%02d:%02d".format(h, m, sek) else "%d:%02d".format(m, sek)
}
