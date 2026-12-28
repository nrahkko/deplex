package io.github.nrahkko.deplex.tv.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyGridState
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.unit.dp
import androidx.tv.material3.Text
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.delay
import org.json.JSONObject

/** 0.44.0: haku ja sen tulokset säilyvät, kun tuloksesta käydään elokuvan sivulla. Valikosta avattu haku alkaa tyhjästä. */
class HakuTila {
    var teksti by mutableStateOf("")
    /** Sana, jonka tulokset ovat ruudulla; `null` = ei haettu. */
    var haettu by mutableStateOf<String?>(null)
    var tulokset by mutableStateOf<List<JSONObject>>(emptyList())
    var virhe by mutableStateOf(false)
    val ruudukko = LazyGridState()
    /** Kortti, josta lähdettiin. */
    var kortti: String? = null
}

@Composable
fun HakuRuutu() {
    val api = LocalApi.current
    val nav = LocalNav.current
    val t = nav.haku
    val kentta = remember { FocusRequester() }
    val korttiFokus = remember { FocusRequester() }
    val nappaimisto = LocalSoftwareKeyboardController.current
    // Kortti, johon kohdistus palaa elokuvan sivulta; null = ensimmäinen.
    var paluu by remember { mutableStateOf(t.kortti) }
    // Näppäimistön hakupainike vie ensimmäiseen tulokseen, kun tulokset ovat tulleet.
    var tuloksiin by remember { mutableStateOf(false) }

    LaunchedEffect(t.teksti) {
        val sana = t.teksti.trim()
        if (sana == t.haettu) return@LaunchedEffect
        if (sana.length < 2) {
            t.haettu = null
            t.tulokset = emptyList()
            return@LaunchedEffect
        }
        delay(400)
        val osumat = try {
            api.search(sana).objects()
        } catch (e: CancellationException) {
            throw e  // sana muuttui kesken haun
        } catch (e: Exception) {
            null
        }
        t.virhe = osumat == null
        t.tulokset = osumat.orEmpty()
        t.haettu = sana
        t.ruudukko.requestScrollToItem(0)
    }

    Column(Modifier.fillMaxSize().padding(start = 48.dp, end = 48.dp, top = 40.dp)) {
        Kentta(
            t.teksti, Teksti.hakuVihje, kentta, KeyboardOptions(imeAction = ImeAction.Search),
            onValmis = { tuloksiin = true },
        ) {
            t.teksti = it.take(80)
            paluu = null
            tuloksiin = false
        }
        // Listan sisältö lasketaan myös vierityksen aikana, joten se ei saa lukea tilaa, joka ehtii tyhjentyä.
        val tulokset = t.tulokset
        when {
            t.haettu == null -> {}
            tulokset.isEmpty() -> Text(if (t.virhe) Teksti.virhe else Teksti.eiTuloksia, color = Vari.kuura, modifier = Modifier.padding(top = 24.dp))
            else -> LazyVerticalGrid(
                columns = GridCells.Adaptive(150.dp),
                state = t.ruudukko,
                contentPadding = PaddingValues(vertical = 24.dp),
                horizontalArrangement = Arrangement.spacedBy(20.dp),
                verticalArrangement = Arrangement.spacedBy(24.dp),
            ) {
                val kohde = paluu ?: tulokset.first().optString("id")
                items(tulokset, key = { it.optString("id") }) { item ->
                    val id = item.optString("id")
                    Box((if (id == kohde) Modifier.focusRequester(korttiFokus) else Modifier).onFocusChanged { if (it.hasFocus) t.kortti = id }) {
                        Kortti(item) { avaa(nav, item) }
                    }
                }
            }
        }
    }
    LaunchedEffect(Unit) {
        // Palatessa kenttä saa kohdistuksen hetkeksi ennen kortteja, ja hitaalla laitteella näppäimistö ehtii aueta.
        if (paluu != null && korttiFokus.kohdista()) nappaimisto?.hide() else kentta.kohdista()
    }
    LaunchedEffect(tuloksiin, t.haettu) {
        if (tuloksiin && t.haettu == t.teksti.trim() && korttiFokus.kohdista()) tuloksiin = false
    }
}
