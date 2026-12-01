package io.github.nrahkko.deplex.tv.ui

import android.view.ViewGroup
import androidx.annotation.OptIn
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.media3.common.MediaItem
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.common.util.UnstableApi
import androidx.media3.datasource.okhttp.OkHttpDataSource
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory
import androidx.media3.ui.PlayerView
import androidx.tv.material3.Button
import androidx.tv.material3.MaterialTheme
import androidx.tv.material3.Text
import io.github.nrahkko.deplex.tv.data.Diagnostiikka
import org.json.JSONObject

/**
 * TV beta.45 (päätös 9.11.2026: A; ydin beta.53): alkuteema ennen alusta alkavaa elokuvaa tai sarjan jaksoa, kuten
 * selaimessa (beta.48, P-TOISTO A). Ensin video (Media-tunnus tai ylläpitäjän oma), sitten ylläpitäjän tiedotekortti
 * `kesto` sekuntia. **Ohita** on kohdistettuna koko ajan: OK ohittaa vaiheen (videosta korttiin, kortista elokuvaan).
 * Takaisin poistuu soittimesta. Videon virhe ohittaa sen hiljaa (alkuteema ei saa estää elokuvaa).
 */
@OptIn(UnstableApi::class)
@Composable
fun AlkuteemaRuutu(data: JSONObject, onValmis: () -> Unit) {
    val api = LocalApi.current
    val context = LocalContext.current
    val video = data.optJSONObject("video")
    val kortti = data.optJSONObject("kortti")
    var vaihe by remember(data) { mutableStateOf(if (video != null) "video" else "kortti") }
    val fokus = remember { FocusRequester() }

    fun seuraava() {
        if (vaihe == "video" && kortti != null) vaihe = "kortti" else onValmis()
    }

    Box(Modifier.fillMaxSize().background(Color.Black)) {
        if (vaihe == "video" && video != null) {
            val osoite = api.url(video.str("url"))
            if (osoite == null) {
                LaunchedEffect(Unit) { seuraava() }
            } else {
                val player = remember(osoite) {
                    ExoPlayer.Builder(context)
                        .setMediaSourceFactory(DefaultMediaSourceFactory(OkHttpDataSource.Factory(api.http)))
                        .build()
                        .apply {
                            setMediaItem(MediaItem.fromUri(osoite))
                            playWhenReady = true
                            prepare()
                        }
                }
                DisposableEffect(player) {
                    val kuuntelija = object : Player.Listener {
                        override fun onPlaybackStateChanged(state: Int) {
                            if (state == Player.STATE_ENDED) seuraava()
                        }

                        override fun onPlayerError(error: PlaybackException) {
                            Diagnostiikka.kirjaa("alkuteema", "video ei toistu: ${error.errorCodeName}")
                            seuraava()
                        }
                    }
                    player.addListener(kuuntelija)
                    onDispose {
                        player.removeListener(kuuntelija)
                        player.release()
                    }
                }
                KunTaustalla(player, taustalle = { player.pause() }, palattu = { player.play() })
                AndroidView(
                    factory = { ctx ->
                        PlayerView(ctx).apply {
                            layoutParams = ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT)
                            this.player = player
                            useController = false
                            keepScreenOn = true
                            isFocusable = false
                        }
                    },
                    modifier = Modifier.fillMaxSize(),
                )
            }
        } else if (kortti != null) {
            val kesto = kortti.optInt("kesto", 6).coerceIn(2, 60)
            val edistys = remember(kortti) { Animatable(0f) }
            LaunchedEffect(kortti) {
                edistys.animateTo(1f, tween(kesto * 1000, easing = LinearEasing))
                seuraava()
            }
            Column(
                Modifier.fillMaxSize().padding(horizontal = 160.dp),
                verticalArrangement = Arrangement.Center,
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                Text(Teksti.tiedote, color = Vari.aurinko, style = MaterialTheme.typography.labelLarge)
                Spacer(Modifier.height(14.dp))
                Text(kortti.optString("otsikko"), color = Vari.lumi, style = MaterialTheme.typography.displaySmall, maxLines = 2, overflow = TextOverflow.Ellipsis)
                kortti.str("teksti")?.let {
                    Spacer(Modifier.height(18.dp))
                    Text(it, color = Vari.kuura, style = MaterialTheme.typography.titleMedium, maxLines = 8, overflow = TextOverflow.Ellipsis)
                }
                Spacer(Modifier.height(32.dp))
                Box(Modifier.width(360.dp).height(4.dp).background(Color(0x33FFFFFF))) {
                    Box(Modifier.fillMaxWidth(edistys.value).fillMaxHeight().background(Vari.aurinko))
                }
            }
        } else {
            LaunchedEffect(Unit) { onValmis() }
        }
        Box(Modifier.fillMaxSize().padding(end = 56.dp, bottom = 56.dp), contentAlignment = Alignment.BottomEnd) {
            Button(onClick = { seuraava() }, modifier = Modifier.focusRequester(fokus)) { Text(Teksti.ohita + "  ▸") }
        }
    }
    LaunchedEffect(vaihe) { runCatching { fokus.requestFocus() } }
}
