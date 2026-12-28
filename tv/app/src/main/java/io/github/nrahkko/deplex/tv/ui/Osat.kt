package io.github.nrahkko.deplex.tv.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActionScope
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusDirection
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.compose.ui.window.DialogWindowProvider
import androidx.tv.material3.Button
import androidx.tv.material3.Card
import androidx.tv.material3.CardDefaults
import androidx.tv.material3.MaterialTheme
import androidx.tv.material3.OutlinedButton
import androidx.tv.material3.Text
import coil.compose.AsyncImage
import org.json.JSONArray
import org.json.JSONObject

// ------------------------------------------------------------------ JSON-apurit

fun JSONArray.objects(): List<JSONObject> = (0 until length()).mapNotNull { optJSONObject(it) }

fun JSONObject.str(key: String): String? = if (isNull(key)) null else optString(key).ifEmpty { null }

fun JSONObject.kuva(vararg keys: String): String? {
    val img = optJSONObject("images") ?: return null
    return keys.firstNotNullOfOrNull { img.str(it) }
}

/** Kuvaosoite pyydetyllä leveydellä (ydin skaalaa). */
fun koko(url: String?, w: Int): String? = url?.let { "$it${if ('?' in it) '&' else '?'}w=$w" }

fun JSONObject.katsottuOsuus(): Float? {
    val u = optJSONObject("userData") ?: return null
    if (u.isNull("progress")) return null
    // 1.5.1: ydin antaa osuuden 0–1 (ei prosentteja); jako sadalla piirsi palkin sadasosan levyisenä.
    return u.optDouble("progress").toFloat().takeIf { it > 0f && it < 1f }
}

fun JSONObject.alkukohta(): Long = optJSONObject("userData")?.optLong("positionTicks", 0) ?: 0

/** Jakson otsikko: "K2 J5 · Nimi" (englanniksi "S2 E5 · Nimi"). */
fun JSONObject.otsikko(): String {
    val name = optString("name")
    if (optString("type") != "episode") return name
    val s = if (isNull("seasonNumber")) null else optInt("seasonNumber")
    val e = if (isNull("indexNumber")) null else optInt("indexNumber")
    val prefix = Teksti.jaksoTunnus(s, e)
    return if (prefix.isEmpty()) name else "$prefix · $name"
}

// ------------------------------------------------------------------ osat

@Composable
fun Viesti(teksti: String, toiminto: Pair<String, () -> Unit>? = null, toinen: Pair<String, () -> Unit>? = null) {
    val fokus = remember { FocusRequester() }
    Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
        Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(20.dp)) {
            Text(teksti, style = MaterialTheme.typography.titleMedium, color = Vari.kuura)
            Row(horizontalArrangement = Arrangement.spacedBy(16.dp)) {
                if (toiminto != null) Button(onClick = toiminto.second, modifier = Modifier.focusRequester(fokus)) { Text(toiminto.first) }
                // Toinen toiminto (beta.13): esim. "Ilmoita bugi" toiston virhenäkymässä.
                if (toinen != null) OutlinedButton(onClick = toinen.second) { Text(toinen.first) }
            }
        }
    }
    if (toiminto != null) LaunchedEffect(Unit) { fokus.kohdista() }
}

/**
 * 0.44.0: kohdistus, kun kohde on piirretty: listojen kortit syntyvät vasta asettelussa. Palauttaa, onnistuiko se
 * (`requestFocus` ei kaadu eikä tee mitään, jos kohdetta ei ole ruudulla).
 */
suspend fun FocusRequester.kohdista(): Boolean {
    repeat(5) {
        withFrameNanos { }
        if (runCatching { requestFocus() }.getOrDefault(false)) return true
    }
    return false
}

/**
 * 0.44.0: näkymä sivun tai soittimen päällä omana ikkunanaan (Dialog): kohdistus ei karkaa alla oleviin painikkeisiin ja
 * palaa suljettaessa siihen, josta näkymä avattiin. Takaisin sulkee. Sisältö piirtää taustansa itse.
 */
@Composable
internal fun Kerros(onSulje: () -> Unit, sisalto: @Composable () -> Unit) {
    Dialog(onDismissRequest = onSulje, properties = DialogProperties(usePlatformDefaultWidth = false)) {
        // Ilman järjestelmän omaa himmennystä: esimerkiksi tekstityksen ajoitus säädetään kuvaa katsoen.
        val ikkuna = (LocalView.current.parent as? DialogWindowProvider)?.window
        SideEffect { ikkuna?.setDimAmount(0f) }
        sisalto()
    }
}

/** 0.44.0: valintaikkuna keskellä ruutua. */
@Composable
internal fun Ikkuna(onSulje: () -> Unit, sisalto: @Composable ColumnScope.() -> Unit) {
    Kerros(onSulje) {
        // Pitkällä painalluksella avattuna ikkuna saa vielä saman painalluksen toistot ja vapautuksen. Ne kuuluvat
        // kortille eivätkä saa painaa ikkunan painiketta: odotetaan ensimmäistä uutta painallusta.
        val uusiPainallus = remember { booleanArrayOf(false) }
        Box(
            Modifier.fillMaxSize().background(Color(0xD9060A14)).onPreviewKeyEvent { e ->
                if (e.type == KeyEventType.KeyDown && e.nativeKeyEvent.repeatCount == 0) uusiPainallus[0] = true
                !uusiPainallus[0]
            },
            contentAlignment = Alignment.Center,
        ) {
            Column(
                Modifier.background(Color(0xF20D1628), RoundedCornerShape(14.dp)).padding(28.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
                content = sisalto,
            )
        }
    }
}

/**
 * 0.44.0: tekstikentästä pääsee pois nuolilla ylös ja alas, ja OK avaa näppäimistön. Compose tekee sen itse vain
 * säätimelle, joka näkyy omana laitteenaan. Television oma säädin HDMI-johdon yli (CEC) tulee näennäislaitteena: nuoli
 * jäi kenttään, eikä hakutuloksiin tai painikkeeseen päässyt.
 */
@Composable
internal fun Modifier.kaukosaatimelle(): Modifier {
    val fokus = LocalFocusManager.current
    val nappaimisto = LocalSoftwareKeyboardController.current
    return onPreviewKeyEvent { e ->
        val toiminto: (() -> Unit)? = when (e.key) {
            Key.DirectionDown -> ({ fokus.moveFocus(FocusDirection.Down) })
            Key.DirectionUp -> ({ fokus.moveFocus(FocusDirection.Up) })
            Key.DirectionCenter -> ({ nappaimisto?.show() })
            else -> null
        }
        if (e.type == KeyEventType.KeyDown) toiminto?.invoke()
        toiminto != null
    }
}

/** 0.44.0: yksirivinen tekstikenttä. `onValmis` = näppäimistön oma painike (hae, jatka); näppäimistö sulkeutuu siitä. */
@Composable
internal fun Kentta(
    arvo: String,
    vihje: String,
    fokus: FocusRequester,
    nappaimet: KeyboardOptions,
    onValmis: () -> Unit,
    onMuuttuu: (String) -> Unit,
) {
    val nappaimisto = LocalSoftwareKeyboardController.current
    val muoto = RoundedCornerShape(10.dp)
    var kohdistettu by remember { mutableStateOf(false) }
    val valmis: KeyboardActionScope.() -> Unit = {
        nappaimisto?.hide()
        onValmis()
    }
    BasicTextField(
        value = arvo,
        onValueChange = onMuuttuu,
        singleLine = true,
        textStyle = TextStyle(color = Vari.lumi, fontSize = 28.sp),
        cursorBrush = SolidColor(Vari.aurinko),
        keyboardOptions = nappaimet,
        keyboardActions = KeyboardActions(onAny = valmis),
        modifier = Modifier
            .fillMaxWidth()
            .background(Vari.yo2, muoto)
            .border(2.dp, if (kohdistettu) Vari.aurinko else Color.Transparent, muoto)
            .padding(18.dp)
            .kaukosaatimelle()
            .focusRequester(fokus)
            .onFocusChanged { kohdistettu = it.isFocused },
        decorationBox = { inner ->
            if (arvo.isEmpty()) Text(vihje, color = Vari.kuura, fontSize = 28.sp)
            inner()
        },
    )
}

/** Kortti: julisteena (2:3) tai leveänä (16:9). */
@Composable
fun Kortti(item: JSONObject, leveä: Boolean = false, leveys: Dp = if (leveä) 300.dp else 150.dp, onLongClick: (() -> Unit)? = null, onClick: () -> Unit) {
    val api = LocalApi.current
    val kuvat = LocalKuvat.current
    val src = if (leveä) item.kuva("still", "thumb", "backdrop", "poster") else item.kuva("poster", "thumb")
    Column(Modifier.width(leveys)) {
        Card(
            onClick = onClick,
            onLongClick = onLongClick,
            modifier = Modifier.fillMaxWidth().aspectRatio(if (leveä) 16f / 9f else 2f / 3f),
            colors = CardDefaults.colors(containerColor = Vari.yo2),
            scale = CardDefaults.scale(focusedScale = 1.06f),
        ) {
            Box(Modifier.fillMaxSize()) {
                if (src != null) {
                    AsyncImage(
                        model = api.url(koko(src, if (leveä) 480 else 300)),
                        imageLoader = kuvat,
                        contentDescription = item.optString("name"),
                        contentScale = ContentScale.Crop,
                        modifier = Modifier.fillMaxSize(),
                    )
                } else {
                    Text(item.optString("name"), Modifier.padding(12.dp), color = Vari.kuura, maxLines = 4)
                }
                item.katsottuOsuus()?.let { p ->
                    Box(Modifier.align(Alignment.BottomStart).fillMaxWidth().height(4.dp).background(Color(0x66000000))) {
                        Box(Modifier.fillMaxWidth(p).height(4.dp).background(Vari.aurinko))
                    }
                }
            }
        }
        // Kohdistettu kortti suurenee: nimi ei saa jäädä sen reunan alle.
        Spacer(Modifier.height(if (leveä) 8.dp else 10.dp))
        Text(item.otsikko(), maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.bodySmall, color = Vari.lumi)
    }
}

/** `tila` = rivin vierityksen paikka, `lisa` = kortin lisämääreet (Koti muistaa kortin, josta lähdettiin). */
@Composable
fun Rivi(
    otsikko: String,
    items: List<JSONObject>,
    leveä: Boolean = false,
    tila: LazyListState = rememberLazyListState(),
    lisa: (JSONObject) -> Modifier = { Modifier },
    onClick: (JSONObject) -> Unit,
) {
    Column(Modifier.padding(vertical = 10.dp)) {
        Text(otsikko, style = MaterialTheme.typography.titleMedium, color = Vari.lumi, modifier = Modifier.padding(start = 48.dp, bottom = 10.dp))
        LazyRow(state = tila, contentPadding = PaddingValues(horizontal = 48.dp), horizontalArrangement = Arrangement.spacedBy(16.dp)) {
            items(items, key = { it.optString("id") }) { item -> Box(lisa(item)) { Kortti(item, leveä) { onClick(item) } } }
        }
    }
}

/** Kohteen avaus: jakso ja elokuva omalle sivulleen, sarja sarjan sivulle. */
fun avaa(nav: Navigaattori, item: JSONObject) {
    val id = when (item.optString("type")) {
        "season" -> item.str("seriesId") ?: item.optString("id")
        else -> item.optString("id")
    }
    nav.mene(Ruutu.Kohde(id))
}
