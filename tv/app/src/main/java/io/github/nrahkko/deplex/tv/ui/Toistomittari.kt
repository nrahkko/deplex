package io.github.nrahkko.deplex.tv.ui

import android.os.SystemClock
import androidx.annotation.OptIn
import androidx.media3.common.C
import androidx.media3.common.ColorInfo
import androidx.media3.common.Format
import androidx.media3.common.MimeTypes
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.common.util.UnstableApi
import androidx.media3.datasource.HttpDataSource
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.analytics.AnalyticsListener
import androidx.media3.exoplayer.source.LoadEventInfo
import androidx.media3.exoplayer.source.MediaLoadData
import io.github.nrahkko.deplex.tv.data.Diagnostiikka
import org.json.JSONArray
import org.json.JSONObject
import java.io.IOException

/**
 * Toiston mittari vikailmoitusta varten (beta.13). Kuuntelee ExoPlayeria koko toiston ajan,
 * jotta ilmoitushetkellä tiedetään esimerkiksi montako kertaa video jäi lataamaan (pätkiminen),
 * montako kuvaa pudotettiin (nykiminen), mikä purkaja oli käytössä (värit, ääni) ja mikä oli
 * verkon kaistanarvio videon bittinopeuteen verrattuna (verkko vai palvelin).
 */
@OptIn(UnstableApi::class)
class Toistomittari : AnalyticsListener {
    private var valmisKerran = false
    private var kelausKesken = false
    private var katkoAlkoi: Long? = null
    private var katkoja = 0
    private var katkotMs = 0L
    private var pisinMs = 0L
    private var kelauksia = 0
    private var pudonneet = 0
    private var aanenAlivuotoja = 0
    private var latausvirheita = 0
    private var viimeisinLatausvirhe: String? = null
    private var kaistaKbps: Long? = null
    private var videoPurkaja: String? = null
    private var aaniPurkaja: String? = null
    private var virhe: PlaybackException? = null

    override fun onPlaybackStateChanged(eventTime: AnalyticsListener.EventTime, state: Int) {
        val nyt = SystemClock.elapsedRealtime()
        when (state) {
            Player.STATE_BUFFERING -> if (valmisKerran && katkoAlkoi == null && !kelausKesken) {
                katkoAlkoi = nyt
                katkoja++
            }
            Player.STATE_READY -> {
                valmisKerran = true
                kelausKesken = false
                katkoAlkoi?.let {
                    val ms = nyt - it
                    katkotMs += ms
                    pisinMs = maxOf(pisinMs, ms)
                }
                katkoAlkoi = null
            }
        }
    }

    override fun onPositionDiscontinuity(
        eventTime: AnalyticsListener.EventTime,
        oldPosition: Player.PositionInfo,
        newPosition: Player.PositionInfo,
        reason: Int,
    ) {
        // Kelauksen jälkeinen lataus ei ole pätkimistä; lasketaan erikseen.
        if (reason == Player.DISCONTINUITY_REASON_SEEK) {
            kelauksia++
            kelausKesken = true
        }
    }

    override fun onDroppedVideoFrames(eventTime: AnalyticsListener.EventTime, droppedFrames: Int, elapsedMs: Long) {
        pudonneet += droppedFrames
    }

    override fun onAudioUnderrun(eventTime: AnalyticsListener.EventTime, bufferSize: Int, bufferSizeMs: Long, elapsedSinceLastFeedMs: Long) {
        aanenAlivuotoja++
    }

    override fun onBandwidthEstimate(eventTime: AnalyticsListener.EventTime, totalLoadTimeMs: Int, totalBytesLoaded: Long, bitrateEstimate: Long) {
        kaistaKbps = bitrateEstimate / 1000
    }

    override fun onVideoDecoderInitialized(eventTime: AnalyticsListener.EventTime, decoderName: String, initializedTimestampMs: Long, initializationDurationMs: Long) {
        videoPurkaja = decoderName
    }

    override fun onAudioDecoderInitialized(eventTime: AnalyticsListener.EventTime, decoderName: String, initializedTimestampMs: Long, initializationDurationMs: Long) {
        aaniPurkaja = decoderName
    }

    override fun onLoadError(
        eventTime: AnalyticsListener.EventTime,
        loadEventInfo: LoadEventInfo,
        mediaLoadData: MediaLoadData,
        error: IOException,
        wasCanceled: Boolean,
    ) {
        latausvirheita++
        val tila = (error as? HttpDataSource.InvalidResponseCodeException)?.responseCode
        val polku = loadEventInfo.uri.path.orEmpty().takeLast(60)
        viimeisinLatausvirhe = "${error.javaClass.simpleName}${tila?.let { " $it" }.orEmpty()} …$polku"
        Diagnostiikka.kirjaa("lataus", viimeisinLatausvirhe!!)
    }

    override fun onPlayerError(eventTime: AnalyticsListener.EventTime, error: PlaybackException) {
        virhe = error
        Diagnostiikka.kirjaa("soitin", "${error.errorCodeName}: ${error.message.orEmpty()}")
    }

    /** Tilannekuva ilmoitushetkellä. `pb` = ytimen toistopäätös (suora / muunnos ja syyt). */
    fun json(player: ExoPlayer, pb: JSONObject?): JSONObject {
        val nyt = SystemClock.elapsedRealtime()
        val avoinKatko = katkoAlkoi?.let { nyt - it } ?: 0L
        val o = JSONObject()
            .put("tila", when (player.playbackState) {
                Player.STATE_IDLE -> "idle"
                Player.STATE_BUFFERING -> "lataa"
                Player.STATE_READY -> "valmis"
                else -> "loppu"
            })
            .put("toistossa", player.isPlaying)
            .put("kohta_s", player.currentPosition / 1000)
            .put("kesto_s", if (player.duration == C.TIME_UNSET) JSONObject.NULL else player.duration / 1000)
            .put("puskuri_s", player.totalBufferedDuration / 1000)
            .put("katkoja", katkoja)
            .put("katkot_yht_s", (katkotMs + avoinKatko) / 100 / 10.0)
            .put("pisin_katko_s", maxOf(pisinMs, avoinKatko) / 100 / 10.0)
            .put("kelauksia", kelauksia)
            .put("pudonneet_kuvat", pudonneet)
            .put("aanen_alivuotoja", aanenAlivuotoja)
            .put("latausvirheita", latausvirheita)
        kaistaKbps?.let { o.put("kaista_arvio_kbps", it) }
        viimeisinLatausvirhe?.let { o.put("viimeisin_latausvirhe", it) }
        if (pb != null) {
            o.put("toistopaatos", JSONObject()
                .put("tapa", pb.optString("playMethod"))
                .put("muoto", pb.optString("kind"))
                .put("sailio", pb.opt("container") ?: JSONObject.NULL)
                .put("syyt", pb.optJSONArray("transcodeReasons") ?: JSONArray()))
        }
        player.videoFormat?.let { o.put("video", video(it)) }
        player.audioFormat?.let { o.put("aani", aani(it)) }
        // Ei äänen purkajaa vaikka ääni toistuu = läpivienti vahvistimelle/televisiolle.
        o.put("purkajat", JSONObject().put("video", videoPurkaja ?: JSONObject.NULL).put("aani", aaniPurkaja ?: JSONObject.NULL))
        o.put("tekstitys", tekstitys(player, pb))
        virhe?.let { e ->
            val http = generateSequence(e.cause) { it.cause }.filterIsInstance<HttpDataSource.InvalidResponseCodeException>().firstOrNull()
            o.put("virhe", JSONObject()
                .put("koodi", e.errorCodeName)
                .put("viesti", e.message.orEmpty().take(200))
                .put("syy", e.cause?.javaClass?.simpleName ?: JSONObject.NULL)
                .put("http", http?.responseCode ?: JSONObject.NULL))
        }
        return o
    }

    private fun video(f: Format): JSONObject = JSONObject()
        .put("mime", f.sampleMimeType ?: JSONObject.NULL)
        .put("koodekit", f.codecs ?: JSONObject.NULL)
        .put("koko", "${f.width}x${f.height}")
        .put("kuvataajuus", if (f.frameRate > 0) f.frameRate.toDouble() else JSONObject.NULL)
        .put("bittinopeus_kbps", if (f.bitrate > 0) f.bitrate / 1000 else JSONObject.NULL)
        .put("dynamiikka", dynamiikka(f))
        .put("bittisyys", f.colorInfo?.lumaBitdepth?.takeIf { it > 0 } ?: JSONObject.NULL)

    private fun dynamiikka(f: Format): String = when {
        f.sampleMimeType == MimeTypes.VIDEO_DOLBY_VISION -> "Dolby Vision"
        f.colorInfo?.colorTransfer == C.COLOR_TRANSFER_ST2084 -> "HDR10 (PQ)"
        f.colorInfo?.colorTransfer == C.COLOR_TRANSFER_HLG -> "HLG"
        ColorInfo.isTransferHdr(f.colorInfo) -> "HDR"
        else -> "SDR"
    }

    private fun aani(f: Format): JSONObject = JSONObject()
        .put("mime", f.sampleMimeType ?: JSONObject.NULL)
        .put("kanavat", f.channelCount)
        .put("naytetaajuus", f.sampleRate)
        .put("kieli", f.language ?: JSONObject.NULL)

    private fun tekstitys(player: ExoPlayer, pb: JSONObject?): JSONObject {
        val valittu = player.currentTracks.groups
            .filter { it.type == C.TRACK_TYPE_TEXT && it.isSelected }
            .flatMap { g -> (0 until g.length).filter { g.isTrackSelected(it) }.map { g.getTrackFormat(it) } }
            .firstOrNull()
        val tarjolla = JSONArray()
        pb?.optJSONArray("subtitles")?.objects()?.forEach { s ->
            tarjolla.put(JSONObject().put("laji", s.optString("kind")).put("kieli", s.opt("language") ?: JSONObject.NULL).put("muoto", s.opt("codec") ?: JSONObject.NULL))
        }
        return JSONObject()
            .put("valittu", valittu?.let { JSONObject().put("kieli", it.language ?: JSONObject.NULL).put("nimi", it.label ?: JSONObject.NULL) } ?: JSONObject.NULL)
            .put("tarjolla", tarjolla)
    }
}
