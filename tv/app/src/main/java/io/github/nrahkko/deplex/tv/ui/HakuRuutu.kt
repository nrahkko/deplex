package io.github.nrahkko.deplex.tv.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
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
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.tv.material3.Text
import kotlinx.coroutines.delay
import org.json.JSONObject

@Composable
fun HakuRuutu() {
    val api = LocalApi.current
    val nav = LocalNav.current
    var haku by remember { mutableStateOf("") }
    var tulokset by remember { mutableStateOf<List<JSONObject>?>(null) }
    val kentta = remember { FocusRequester() }

    LaunchedEffect(haku) {
        if (haku.trim().length < 2) {
            tulokset = null
            return@LaunchedEffect
        }
        delay(400)
        tulokset = runCatching { api.search(haku.trim()).objects() }.getOrDefault(emptyList())
    }

    Column(Modifier.fillMaxSize().padding(start = 48.dp, end = 48.dp, top = 40.dp)) {
        BasicTextField(
            value = haku,
            onValueChange = { haku = it.take(80) },
            singleLine = true,
            textStyle = TextStyle(color = Vari.lumi, fontSize = 28.sp),
            cursorBrush = SolidColor(Vari.aurinko),
            keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
            modifier = Modifier.fillMaxWidth().background(Vari.yo2, RoundedCornerShape(10.dp)).padding(18.dp).focusRequester(kentta),
            decorationBox = { inner -> if (haku.isEmpty()) Text(Teksti.hakuVihje, color = Vari.kuura, fontSize = 28.sp); inner() },
        )
        val t = tulokset
        when {
            t == null -> {}
            t.isEmpty() -> Text(Teksti.eiTuloksia, color = Vari.kuura, modifier = Modifier.padding(top = 24.dp))
            else -> LazyVerticalGrid(
                columns = GridCells.Adaptive(150.dp),
                contentPadding = PaddingValues(vertical = 24.dp),
                horizontalArrangement = Arrangement.spacedBy(20.dp),
                verticalArrangement = Arrangement.spacedBy(24.dp),
            ) {
                items(t, key = { it.optString("id") }) { item -> Kortti(item) { avaa(nav, item) } }
            }
        }
    }
    LaunchedEffect(Unit) { runCatching { kentta.requestFocus() } }
}
