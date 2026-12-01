package io.github.nrahkko.deplex.mobile.data

import android.app.Notification
import android.content.Context
import android.net.Uri
import android.os.StatFs
import androidx.media3.common.MediaItem
import androidx.media3.common.MimeTypes
import androidx.media3.common.C
import androidx.media3.database.StandaloneDatabaseProvider
import androidx.media3.datasource.DefaultDataSource
import androidx.media3.datasource.cache.CacheDataSource
import androidx.media3.datasource.cache.NoOpCacheEvictor
import androidx.media3.datasource.cache.SimpleCache
import androidx.media3.datasource.okhttp.OkHttpDataSource
import androidx.media3.exoplayer.DefaultRenderersFactory
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.offline.Download
import androidx.media3.exoplayer.offline.DownloadManager
import androidx.media3.exoplayer.offline.DownloadNotificationHelper
import androidx.media3.exoplayer.offline.DownloadRequest
import androidx.media3.exoplayer.offline.DownloadService
import androidx.media3.exoplayer.scheduler.PlatformScheduler
import androidx.media3.exoplayer.scheduler.Requirements
import androidx.media3.exoplayer.scheduler.Scheduler
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory
import androidx.media3.exoplayer.source.MediaSource
import io.github.nrahkko.deplex.mobile.R
import io.github.nrahkko.deplex.mobile.app
import kotlinx.coroutines.flow.MutableStateFlow
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.util.concurrent.Executors

data class LatausTekstitys(val tiedosto: String, val kieli: String?, val nimi: String?, val oletus: Boolean)

/** Ladattu (tai latautumassa oleva) kohde. Sisältö on Media3:n välimuistissa, tämä on sen kuvaus. */
data class Latauskohde(
    val id: String,
    val nimi: String,
    val sarja: String?,
    val kausi: Int?,
    val jakso: Int?,
    val tyyppi: String,
    val kestoTicks: Long,
    val laatu: String,
    val profiili: String,
    val juliste: String?,
    val tekstitykset: List<LatausTekstitys>,
    val kohtaTicks: Long,
    val aika: Long,
) {
    fun json(): JSONObject = JSONObject()
        .put("id", id).put("nimi", nimi).put("sarja", sarja ?: JSONObject.NULL)
        .put("kausi", kausi ?: JSONObject.NULL).put("jakso", jakso ?: JSONObject.NULL)
        .put("tyyppi", tyyppi).put("kestoTicks", kestoTicks).put("laatu", laatu).put("profiili", profiili)
        .put("juliste", juliste ?: JSONObject.NULL).put("kohtaTicks", kohtaTicks).put("aika", aika)
        .put("tekstitykset", JSONArray(tekstitykset.map {
            JSONObject().put("tiedosto", it.tiedosto).put("kieli", it.kieli ?: JSONObject.NULL)
                .put("nimi", it.nimi ?: JSONObject.NULL).put("oletus", it.oletus)
        }))

    companion object {
        private fun JSONObject.s(k: String): String? = if (isNull(k)) null else optString(k).ifEmpty { null }
        private fun JSONObject.i(k: String): Int? = if (isNull(k)) null else optInt(k)

        fun lue(o: JSONObject) = Latauskohde(
            id = o.getString("id"), nimi = o.optString("nimi"), sarja = o.s("sarja"), kausi = o.i("kausi"), jakso = o.i("jakso"),
            tyyppi = o.optString("tyyppi"), kestoTicks = o.optLong("kestoTicks"), laatu = o.optString("laatu"),
            profiili = o.optString("profiili"), juliste = o.s("juliste"), kohtaTicks = o.optLong("kohtaTicks"), aika = o.optLong("aika"),
            tekstitykset = o.optJSONArray("tekstitykset")?.let { a ->
                (0 until a.length()).mapNotNull { a.optJSONObject(it) }.map { LatausTekstitys(it.optString("tiedosto"), it.s("kieli"), it.s("nimi"), it.optBoolean("oletus")) }
            }.orEmpty(),
        )
    }
}

/**
 * Offline-lataus (Media3 DownloadManager). Ydin antaa toistolle allekirjoitetun osoitteen: suora tiedosto
 * ladataan sellaisenaan ja muunnettu HLS-lähetys segmentteinä. Muutoksia palvelimeen ei tarvita.
 */
class Offline(private val ctx: Context, private val api: Api, private val paikallinen: Paikallinen) {
    private val dbProvider = StandaloneDatabaseProvider(ctx)
    val cache = SimpleCache(File(ctx.filesDir, "offline-cache"), NoOpCacheEvictor(), dbProvider)
    private val upstream = OkHttpDataSource.Factory(api.httpPitka)
    val manager: DownloadManager = DownloadManager(ctx, dbProvider, cache, upstream, Executors.newFixedThreadPool(2)).apply {
        maxParallelDownloads = 1
        minRetryCount = 5
        requirements = vaatimukset()
        resumeDownloads()
    }

    private val hakemisto = File(ctx.filesDir, "offline").apply { mkdirs() }
    private val indeksi = File(hakemisto, "index.json")

    val kohteet = MutableStateFlow(lueIndeksi())
    val lataukset = MutableStateFlow<Map<String, Download>>(emptyMap())

    init {
        manager.addListener(object : DownloadManager.Listener {
            override fun onDownloadChanged(downloadManager: DownloadManager, download: Download, finalException: Exception?) = paivita()
            override fun onDownloadRemoved(downloadManager: DownloadManager, download: Download) = paivita()
        })
        paivita()
    }

    private fun vaatimukset() = Requirements(if (paikallinen.vainWifi) Requirements.NETWORK_UNMETERED else Requirements.NETWORK)

    fun asetaVainWifi(arvo: Boolean) {
        paikallinen.vainWifi = arvo
        manager.requirements = vaatimukset()
    }

    /** Lukee latausten tilan (kutsutaan tilamuutoksessa ja edistymisen näytössä sekunnin välein). */
    fun paivita() {
        val m = mutableMapOf<String, Download>()
        runCatching {
            manager.downloadIndex.getDownloads().use { c -> while (c.moveToNext()) m[c.download.request.id] = c.download }
        }
        manager.currentDownloads.forEach { m[it.request.id] = it }
        lataukset.value = m
    }

    // ------------------------------------------------------------ indeksi

    @Synchronized
    private fun lueIndeksi(): List<Latauskohde> = runCatching {
        val a = JSONArray(indeksi.readText())
        (0 until a.length()).mapNotNull { a.optJSONObject(it) }.map { Latauskohde.lue(it) }
    }.getOrDefault(emptyList())

    @Synchronized
    private fun kirjoitaIndeksi(l: List<Latauskohde>) {
        val tmp = File(hakemisto, "index.json.tmp")
        tmp.writeText(JSONArray(l.map { it.json() }).toString())
        tmp.renameTo(indeksi)
        kohteet.value = l
    }

    fun tiedosto(nimi: String) = File(hakemisto, nimi)

    fun vapaaTila(): Long = StatFs(ctx.filesDir.path).availableBytes

    fun onLadattu(id: String): Boolean = lataukset.value[id]?.state == Download.STATE_COMPLETED

    // ------------------------------------------------------------ lataus

    /**
     * Aloittaa kohteen latauksen. `item` on `Api.item()`-vastaus, `laatu` on `original`, `1080p` tai `720p`.
     * Heittää poikkeuksen, jos toiston aloitus ei onnistu (ei verkkoa, ydin alhaalla).
     */
    suspend fun lataa(item: JSONObject, laatu: String, profiili: String) {
        val id = item.getString("id")
        if (kohteet.value.any { it.id == id } && lataukset.value[id]?.state != Download.STATE_FAILED) return
        val pb = api.startPlayback(id, 0, null, null, laatu)
        val hls = pb.optString("kind") == "hls"
        val osoite = api.url(pb.getString("url")) ?: error("ei osoitetta")

        val tekstit = mutableListOf<LatausTekstitys>()
        pb.optJSONArray("subtitles")?.let { a ->
            for (n in 0 until a.length()) {
                val s = a.optJSONObject(n) ?: continue
                if (s.optString("kind") != "text") continue
                val url = api.url(s.optString("url").ifEmpty { null }) ?: continue
                val nimi = "tekstitys_${id}_${s.optInt("index", n)}.vtt"
                if (api.lataaTiedosto(url, tiedosto(nimi))) {
                    tekstit += LatausTekstitys(
                        nimi, s.optString("language").ifEmpty { null }, s.optString("title").ifEmpty { null },
                        s.optBoolean("isForced") || s.optBoolean("isDefault"),
                    )
                }
            }
        }
        val kuva = item.optJSONObject("images")?.let { im -> listOf("poster", "thumb").firstNotNullOfOrNull { im.optString(it).ifEmpty { null } } }
        var julisteTiedosto: String? = null
        if (kuva != null) {
            val nimi = "juliste_$id.jpg"
            val url = api.url(kuva + (if ('?' in kuva) "&" else "?") + "w=400")!!
            if (api.lataaTiedosto(url, tiedosto(nimi))) julisteTiedosto = nimi
        }

        val uusi = Latauskohde(
            id = id, nimi = item.optString("name"),
            sarja = item.optString("seriesName").ifEmpty { null },
            kausi = if (item.isNull("seasonNumber")) null else item.optInt("seasonNumber"),
            jakso = if (item.isNull("indexNumber")) null else item.optInt("indexNumber"),
            tyyppi = item.optString("type"), kestoTicks = item.optLong("runtimeTicks"), laatu = laatu, profiili = profiili,
            juliste = julisteTiedosto, tekstitykset = tekstit, kohtaTicks = 0, aika = System.currentTimeMillis(),
        )
        kirjoitaIndeksi(kohteet.value.filter { it.id != id } + uusi)

        val pyynto = DownloadRequest.Builder(id, Uri.parse(osoite)).apply {
            if (hls) setMimeType(MimeTypes.APPLICATION_M3U8) else setCustomCacheKey(id)
        }.build()
        DownloadService.sendAddDownload(ctx, LatausPalvelu::class.java, pyynto, false)
        paivita()
    }

    fun poista(id: String) {
        DownloadService.sendRemoveDownload(ctx, LatausPalvelu::class.java, id, false)
        val k = kohteet.value.firstOrNull { it.id == id }
        k?.juliste?.let { tiedosto(it).delete() }
        k?.tekstitykset?.forEach { tiedosto(it.tiedosto).delete() }
        kirjoitaIndeksi(kohteet.value.filter { it.id != id })
    }

    fun tallennaKohta(id: String, ticks: Long) {
        kirjoitaIndeksi(kohteet.value.map { if (it.id == id) it.copy(kohtaTicks = ticks) else it })
    }

    // ------------------------------------------------------------ offline-toisto

    /** Toistolähde, joka lukee vain välimuistista (tekstitystiedostot paikallisista tiedostoista). */
    fun lahdeTehdas(): MediaSource.Factory = DefaultMediaSourceFactory(
        CacheDataSource.Factory().setCache(cache).setUpstreamDataSourceFactory(DefaultDataSource.Factory(ctx)),
    )

    fun mediaItem(k: Latauskohde): MediaItem? {
        val dl = runCatching { manager.downloadIndex.getDownload(k.id) }.getOrNull() ?: return null
        val tekstit = k.tekstitykset.map { t ->
            MediaItem.SubtitleConfiguration.Builder(Uri.fromFile(tiedosto(t.tiedosto)))
                .setMimeType(MimeTypes.TEXT_VTT).setLanguage(t.kieli).setLabel(t.nimi)
                .setSelectionFlags(if (t.oletus) C.SELECTION_FLAG_DEFAULT else 0).build()
        }
        return dl.request.toMediaItem().buildUpon().setSubtitleConfigurations(tekstit).build()
    }
}

/** Etualueen palvelu, joka pitää latauksen käynnissä ja näyttää edistymisen ilmoituksessa. */
class LatausPalvelu : DownloadService(
    1, DEFAULT_FOREGROUND_NOTIFICATION_UPDATE_INTERVAL, "lataukset", R.string.lataus_kanava, 0,
) {
    override fun getDownloadManager(): DownloadManager = application.app.offline.manager
    override fun getScheduler(): Scheduler? = null
    override fun getForegroundNotification(downloads: MutableList<Download>, notMetRequirements: Int): Notification =
        DownloadNotificationHelper(this, "lataukset")
            .buildProgressNotification(this, R.drawable.ic_stat, null, null, downloads, notMetRequirements)
}
