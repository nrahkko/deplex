package io.github.nrahkko.deplex.mobile.data

import android.app.PendingIntent
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.media3.common.AudioAttributes
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import androidx.media3.common.Player
import androidx.media3.datasource.DataSpec
import androidx.media3.datasource.DataSourceBitmapLoader
import androidx.media3.datasource.ResolvingDataSource
import androidx.media3.datasource.okhttp.OkHttpDataSource
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory
import androidx.media3.session.MediaController
import androidx.media3.session.MediaSession
import androidx.media3.session.MediaSessionService
import androidx.media3.session.SessionToken
import com.google.common.util.concurrent.MoreExecutors
import io.github.nrahkko.deplex.mobile.MainActivity
import io.github.nrahkko.deplex.mobile.app
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import org.json.JSONObject
import java.util.concurrent.ConcurrentHashMap

/**
 * alpha.6 (päätös 10.11.2026): musiikki puhelimessa. Soitin elää taustapalvelussa (Media3 MediaSessionService),
 * joten musiikki jatkuu näytön sammuttua ja ohjaimet näkyvät ilmoituspalkissa ja lukitusnäytöllä.
 *
 * Kappaleen osoite haetaan vasta, kun kappale alkaa (`ResolvingDataSource`): ydin avaa toistoistunnon per
 * kappale (`POST /api/playback/{id}`) kuten verkon soitin, ja allekirjoitettu osoite on voimassa rajatun ajan.
 * Ääni tulee aina tavallisena tiedostovirtana (suora tai mp3-muunnos), joten soitin ei tarvitse HLS:ää.
 * Kuulotiedot raportoidaan Jellyfiniin (aloitus, eteneminen 10 s välein, lopetus).
 */
object Musiikki {
    /** Käyttöliittymälle: mitä soi (null = ei mitään) ja soiko. */
    var nyt by mutableStateOf<MediaMetadata?>(null)
        private set
    var soi by mutableStateOf(false)
        private set
    var onSeuraava by mutableStateOf(false)
        private set

    private var ohjain: MediaController? = null
    private var odottaa: ((MediaController) -> Unit)? = null

    private const val SKEEMA = "media-kappale"

    fun kappaleUri(id: String): Uri = Uri.parse("$SKEEMA://$id")

    /** Yhteys taustapalveluun; `teko` ajetaan, kun ohjain on valmis. */
    private fun ohjaimella(c: Context, teko: (MediaController) -> Unit) {
        ohjain?.let { teko(it); return }
        odottaa = teko
        val token = SessionToken(c, ComponentName(c, MusiikkiPalvelu::class.java))
        val f = MediaController.Builder(c.applicationContext, token).buildAsync()
        f.addListener({
            val o = runCatching { f.get() }.getOrNull() ?: return@addListener
            ohjain = o
            o.addListener(object : Player.Listener {
                override fun onEvents(player: Player, events: Player.Events) = paivita(player)
            })
            paivita(o)
            odottaa?.invoke(o)
            odottaa = null
        }, MoreExecutors.directExecutor())
    }

    private fun paivita(p: Player) {
        nyt = if (p.mediaItemCount > 0) p.mediaMetadata else null
        soi = p.isPlaying || (p.playWhenReady && p.playbackState == Player.STATE_BUFFERING)
        onSeuraava = p.hasNextMediaItem()
    }

    /** Sovellus avattiin: jos musiikki soi jo taustalla, minisoitin näyttää sen. */
    fun yhdista(c: Context) = ohjaimella(c) { }

    /** Kappaleet jonoon ja soitto kohdasta `alku`. */
    fun soita(c: Context, kappaleet: List<JSONObject>, alku: Int = 0, kansi: (JSONObject) -> String?) {
        if (kappaleet.isEmpty()) return
        val itemit = kappaleet.map { k ->
            val artistit = k.optJSONArray("artists")?.let { a -> (0 until a.length()).mapNotNull { a.optJSONObject(it)?.optString("name") } }.orEmpty()
            MediaItem.Builder()
                .setMediaId(k.optString("id"))
                .setUri(kappaleUri(k.optString("id")))
                .setMediaMetadata(
                    MediaMetadata.Builder()
                        .setTitle(k.optString("name"))
                        .setArtist(artistit.joinToString(", ").ifEmpty { k.optString("albumArtist") })
                        .setAlbumTitle(k.optString("album"))
                        .setArtworkUri(kansi(k)?.let(Uri::parse))
                        .setIsPlayable(true)
                        .setMediaType(MediaMetadata.MEDIA_TYPE_MUSIC)
                        .build(),
                )
                .build()
        }
        ohjaimella(c) { o ->
            o.setMediaItems(itemit, alku.coerceIn(0, itemit.lastIndex), 0L)
            o.prepare()
            o.play()
        }
    }

    fun toistaTaiTauko() {
        val o = ohjain ?: return
        if (o.isPlaying) o.pause() else o.play()
    }

    fun seuraava() = ohjain?.seekToNextMediaItem()
    fun edellinen() = ohjain?.seekToPreviousMediaItem()

    fun lopeta() {
        ohjain?.stop()
        ohjain?.clearMediaItems()
    }
}

class MusiikkiPalvelu : MediaSessionService() {
    private var session: MediaSession? = null
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private var raportointi: Job? = null

    /** Kappaleen toistoistunto (`POST /api/playback/{id}` vastaus) raportointia varten. */
    private val istunnot = ConcurrentHashMap<String, Pair<JSONObject, Long>>()

    override fun onCreate() {
        super.onCreate()
        val api = app.api
        val osoite = ResolvingDataSource.Resolver { spec: DataSpec ->
            if (spec.uri.scheme != "media-kappale") return@Resolver spec
            val id = spec.uri.host ?: return@Resolver spec
            val tuore = istunnot[id]?.takeIf { System.currentTimeMillis() - it.second < 3 * 3_600_000L }?.first
            val pb = tuore ?: runBlocking { api.startPlayback(id, 0) }.also { istunnot[id] = it to System.currentTimeMillis() }
            val url = api.url(pb.optString("url")) ?: throw java.io.IOException("ei toisto-osoitetta")
            spec.withUri(Uri.parse(url))
        }
        val lahde = ResolvingDataSource.Factory(OkHttpDataSource.Factory(api.httpPitka), osoite)
        val soitin = ExoPlayer.Builder(this)
            .setMediaSourceFactory(DefaultMediaSourceFactory(lahde))
            .setAudioAttributes(AudioAttributes.Builder().setUsage(C.USAGE_MEDIA).setContentType(C.AUDIO_CONTENT_TYPE_MUSIC).build(), true)
            .setHandleAudioBecomingNoisy(true)
            .setWakeMode(C.WAKE_MODE_NETWORK)
            .build()
        soitin.addListener(object : Player.Listener {
            override fun onMediaItemTransition(mediaItem: MediaItem?, reason: Int) {
                raportoi(soitin, "start")
            }

            override fun onIsPlayingChanged(isPlaying: Boolean) {
                if (!isPlaying) raportoi(soitin, "progress")
            }

            override fun onPlaybackStateChanged(state: Int) {
                if (state == Player.STATE_ENDED) raportoi(soitin, "stop")
            }

            override fun onPlayerError(error: androidx.media3.common.PlaybackException) {
                Diagnostiikka.kirjaa("musiikki", "virhe ${error.errorCodeName}: ${error.message.orEmpty()}".take(160))
                // Vanhentunut osoite: seuraavalla yrityksellä haetaan uusi.
                soitin.currentMediaItem?.mediaId?.let { istunnot.remove(it) }
            }
        })
        val avaa = PendingIntent.getActivity(this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
        session = MediaSession.Builder(this, soitin)
            .setSessionActivity(avaa)
            // Kansikuvat haetaan Median tunnisteella (kuvat vaativat istunnon).
            .setBitmapLoader(DataSourceBitmapLoader(MoreExecutors.listeningDecorator(java.util.concurrent.Executors.newSingleThreadExecutor()), OkHttpDataSource.Factory(api.http)))
            .build()
        raportointi = scope.launch {
            while (isActive) {
                delay(10_000)
                // Soitinta käsitellään vain pääsäikeessä.
                kotlinx.coroutines.withContext(Dispatchers.Main) {
                    session?.player?.takeIf { it.isPlaying }?.let { raportoi(it, "progress") }
                }
            }
        }
    }

    private fun raportoi(p: Player, tapahtuma: String) {
        val id = p.currentMediaItem?.mediaId ?: return
        val pb = istunnot[id]?.first ?: return
        val ticks = p.currentPosition * 10_000L
        val tauolla = !p.isPlaying
        scope.launch { app.api.report(tapahtuma, id, pb, ticks, tauolla) }
    }

    override fun onGetSession(controllerInfo: MediaSession.ControllerInfo): MediaSession? = session

    /** Sovellus pyyhkäistiin pois: jos musiikki ei soi, palvelu loppuu. */
    override fun onTaskRemoved(rootIntent: Intent?) {
        val p = session?.player
        if (p == null || !p.playWhenReady || p.mediaItemCount == 0) stopSelf()
    }

    override fun onDestroy() {
        session?.player?.let { raportoi(it, "stop") }
        raportointi?.cancel()
        session?.run {
            player.release()
            release()
        }
        session = null
        super.onDestroy()
    }
}
