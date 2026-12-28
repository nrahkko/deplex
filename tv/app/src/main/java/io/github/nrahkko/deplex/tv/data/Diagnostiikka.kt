package io.github.nrahkko.deplex.tv.data

import android.annotation.SuppressLint
import android.app.ActivityManager
import android.content.Context
import android.hardware.display.DisplayManager
import android.media.AudioDeviceInfo
import android.media.AudioManager
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.net.wifi.WifiManager
import android.os.Build
import android.view.Display
import androidx.annotation.OptIn
import androidx.media3.common.C
import androidx.media3.common.util.UnstableApi
import androidx.media3.exoplayer.audio.AudioCapabilities
import io.github.nrahkko.deplex.tv.BuildConfig
import org.json.JSONArray
import android.util.Log
import org.json.JSONObject
import java.io.File
import java.io.PrintWriter
import java.io.StringWriter
import java.time.Instant

/**
 * Vikailmoituksen tekniset tiedot (beta.13). Pidetään vain muistissa (kaatumisjälki tiedostossa)
 * ja lähetetään vain, kun käyttäjä tekee ilmoituksen tekniset tiedot liitettyinä.
 * Ei tunnisteita, ei kyselyparametreja (striimien allekirjoitukset), ei katseluhistoriaa.
 */
object Diagnostiikka {
    private const val MAX_TAPAHTUMIA = 25
    private const val MAX_KUTSUJA = 15
    private const val MAX_TEKSTI = 200
    private const val KAATUMINEN = "viimeisin_kaatuminen.txt"
    private const val KAATUMINEN_MAX = 3000
    private const val KAATUMINEN_IKA_MS = 14L * 24 * 3600 * 1000

    private val tapahtumat = ArrayDeque<JSONObject>()
    private val kutsut = ArrayDeque<JSONObject>()

    private val STRIIMI = Regex("""/stream/v1\.[^/\s"')]+""")

    /**
     * TV beta.43 (T8, kokonaisarvio 7.11.2026): striimin allekirjoitettu osa (istunnon ja profiilin tunnisteet)
     * pois kaikesta, mitä kirjataan — sama kuin selaimen `maskStream`.
     */
    fun peita(teksti: String): String = teksti.replace(STRIIMI, "/stream/…")

    /** Tapahtuma: soittimen virhe, latausvirhe, yhteysongelma tms. */
    fun kirjaa(laji: String, teksti: String) = synchronized(this) {
        if (BuildConfig.DEBUG) Log.d("Deplex", "$laji: $teksti")
        tapahtumat.addLast(JSONObject().put("aika", Instant.now().toString()).put("laji", laji).put("teksti", peita(teksti).take(MAX_TEKSTI)))
        while (tapahtumat.size > MAX_TAPAHTUMIA) tapahtumat.removeFirst()
    }

    /** Palvelinkutsu: polku ilman kyselyä, tila ja kesto ("hidas"-ilmoitus). */
    fun kutsu(metodi: String, polku: String, tila: Int, ms: Long) = synchronized(this) {
        kutsut.addLast(JSONObject().put("aika", Instant.now().toString()).put("kutsu", "$metodi ${peita(polku).take(120)}").put("tila", tila).put("ms", ms))
        while (kutsut.size > MAX_KUTSUJA) kutsut.removeFirst()
    }

    fun tapahtumat(): JSONArray = synchronized(this) { JSONArray(tapahtumat.toList()) }
    fun kutsut(): JSONArray = synchronized(this) { JSONArray(kutsut.toList()) }

    // ---------------------------------------------------------------- kaatumiset

    /** Kaatumisen jälki talteen (seuraavaa ilmoitusta varten), sitten järjestelmän oma käsittely. */
    fun asennaKaatumisvahti(context: Context) {
        val dir = context.applicationContext.filesDir
        val edellinen = Thread.getDefaultUncaughtExceptionHandler()
        Thread.setDefaultUncaughtExceptionHandler { saie, e ->
            runCatching {
                val sw = StringWriter()
                e.printStackTrace(PrintWriter(sw))
                File(dir, KAATUMINEN).writeText("${Instant.now()} ${BuildConfig.VERSION_NAME} säie=${saie.name}\n${sw.toString().take(KAATUMINEN_MAX)}")
            }
            edellinen?.uncaughtException(saie, e)
        }
    }

    /** Edellinen kaatuminen, jos se on alle 14 vrk vanha eikä sitä ole jo ilmoitettu. */
    fun edellinenKaatuminen(context: Context): JSONObject? {
        val f = File(context.filesDir, KAATUMINEN)
        if (!f.exists() || System.currentTimeMillis() - f.lastModified() > KAATUMINEN_IKA_MS) return null
        val teksti = runCatching { f.readText() }.getOrNull() ?: return null
        return JSONObject().put("otsake", teksti.lineSequence().firstOrNull().orEmpty()).put("jalki", teksti.take(KAATUMINEN_MAX))
    }

    fun kaatuminenIlmoitettu(context: Context) {
        val f = File(context.filesDir, KAATUMINEN)
        if (f.exists()) f.renameTo(File(context.filesDir, "$KAATUMINEN.ilmoitettu"))
    }

    // ---------------------------------------------------------------- laite

    /** Laite, näyttö (tila, HDR), äänilaite ja sen tukemat muodot, verkko ja muisti. */
    @OptIn(UnstableApi::class)
    fun laite(context: Context): JSONObject {
        val o = JSONObject()
            .put("valmistaja", Build.MANUFACTURER)
            .put("malli", Build.MODEL)
            .put("android", Build.VERSION.RELEASE)
            .put("sdk", Build.VERSION.SDK_INT)
            .put("sovellus", "${BuildConfig.VERSION_NAME} (${BuildConfig.VERSION_CODE})")
        runCatching { o.put("naytto", naytto(context)) }
        runCatching { o.put("aani", aani(context)) }
        runCatching { o.put("verkko", verkko(context)) }
        runCatching {
            val am = context.getSystemService(Context.ACTIVITY_SERVICE) as ActivityManager
            val mi = ActivityManager.MemoryInfo().also { am.getMemoryInfo(it) }
            o.put("muisti", JSONObject().put("vapaa_mt", mi.availMem / 1_048_576).put("yhteensa_mt", mi.totalMem / 1_048_576).put("vahissa", mi.lowMemory))
        }
        return o
    }

    private fun naytto(context: Context): JSONObject {
        val d = (context.getSystemService(Context.DISPLAY_SERVICE) as DisplayManager).getDisplay(Display.DEFAULT_DISPLAY)
        val m = d.mode
        val tilat = d.supportedModes.map { "${it.physicalWidth}x${it.physicalHeight}@${"%.2f".format(it.refreshRate)}" }.distinct()
        val hdr = d.hdrCapabilities?.supportedHdrTypes?.map {
            when (it) {
                Display.HdrCapabilities.HDR_TYPE_DOLBY_VISION -> "Dolby Vision"
                Display.HdrCapabilities.HDR_TYPE_HDR10 -> "HDR10"
                Display.HdrCapabilities.HDR_TYPE_HLG -> "HLG"
                4 -> "HDR10+"
                else -> "tyyppi $it"
            }
        }.orEmpty()
        return JSONObject()
            .put("tila", "${m.physicalWidth}x${m.physicalHeight}@${"%.2f".format(m.refreshRate)}")
            .put("tilat", JSONArray(tilat.take(12)))
            .put("hdr", JSONArray(hdr))
    }

    @OptIn(UnstableApi::class)
    private fun aani(context: Context): JSONObject {
        val am = context.getSystemService(Context.AUDIO_SERVICE) as AudioManager
        val laitteet = am.getDevices(AudioManager.GET_DEVICES_OUTPUTS).map { aanilaite(it.type) }.distinct()
        @Suppress("DEPRECATION")
        val caps = AudioCapabilities.getCapabilities(context)
        val muodot = listOf(
            C.ENCODING_AC3 to "AC3",
            C.ENCODING_E_AC3 to "E-AC3",
            C.ENCODING_E_AC3_JOC to "Atmos (E-AC3)",
            C.ENCODING_DTS to "DTS",
            C.ENCODING_DTS_HD to "DTS-HD",
            C.ENCODING_DOLBY_TRUEHD to "TrueHD",
        ).filter { (enc, _) -> caps.supportsEncoding(enc) }.map { it.second }
        return JSONObject()
            .put("laitteet", JSONArray(laitteet))
            .put("lapivienti", JSONArray(muodot))
            .put("kanavia_enintaan", caps.maxChannelCount)
    }

    private fun aanilaite(t: Int): String = when (t) {
        AudioDeviceInfo.TYPE_HDMI -> "HDMI"
        AudioDeviceInfo.TYPE_HDMI_ARC -> "HDMI ARC"
        29 -> "HDMI eARC"
        AudioDeviceInfo.TYPE_BLUETOOTH_A2DP -> "Bluetooth"
        26, 27 -> "Bluetooth LE"
        AudioDeviceInfo.TYPE_BUILTIN_SPEAKER -> "sisäinen kaiutin"
        AudioDeviceInfo.TYPE_WIRED_HEADPHONES, AudioDeviceInfo.TYPE_WIRED_HEADSET -> "kuulokkeet"
        AudioDeviceInfo.TYPE_USB_DEVICE, AudioDeviceInfo.TYPE_USB_HEADSET -> "USB"
        AudioDeviceInfo.TYPE_LINE_DIGITAL -> "optinen/digitaalinen"
        AudioDeviceInfo.TYPE_LINE_ANALOG, AudioDeviceInfo.TYPE_AUX_LINE -> "analoginen linja"
        else -> "tyyppi $t"
    }

    @SuppressLint("MissingPermission")
    @Suppress("DEPRECATION")
    private fun verkko(context: Context): JSONObject {
        val o = JSONObject()
        val cm = context.getSystemService(Context.CONNECTIVITY_SERVICE) as ConnectivityManager
        val caps = cm.getNetworkCapabilities(cm.activeNetwork)
        if (caps == null) return o.put("yhteys", "ei verkkoa")
        o.put("yhteys", when {
            caps.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET) -> "kaapeli"
            caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) -> "wifi"
            caps.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR) -> "mobiili"
            caps.hasTransport(NetworkCapabilities.TRANSPORT_VPN) -> "vpn"
            else -> "muu"
        })
        o.put("arvio_alas_kbps", caps.linkDownstreamBandwidthKbps)
        if (caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI)) {
            runCatching {
                val wm = context.applicationContext.getSystemService(Context.WIFI_SERVICE) as WifiManager
                val i = wm.connectionInfo
                o.put("wifi", JSONObject().put("signaali_dbm", i.rssi).put("nopeus_mbps", i.linkSpeed).put("taajuus_mhz", i.frequency))
            }
        }
        return o
    }
}
