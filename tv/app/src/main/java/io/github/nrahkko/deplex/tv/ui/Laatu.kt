package io.github.nrahkko.deplex.tv.ui

import android.app.ActivityManager
import android.content.Context
import org.json.JSONObject

/**
 * 0.44.0 (päätös 25.12.2026, A): välimuisti ja mukautuva laatu, kun talon yhteys on heikko.
 *
 * - Laadun lasku kesken toiston: kaksi latauspysähdystä kahden minuutin sisällä tai yksi yli 8 sekunnin pysähdys.
 *   Kelauksen jälkeinen lataus ja toiston alku eivät laske. Toisto alkaa uudelleen pienemmällä tasolla samasta
 *   kohdasta samoilla raidoilla (1080p → 720p → 480p). Laatu ei nouse kesken toiston.
 * - Kodin ulkopuolella laskettu taso muistetaan 6 tuntia seuraavien toistojen aloituslaaduksi. Kotona aina palvelimen
 *   automaattinen (alkuperäinen).
 */
object Laatu {
    val ALAS = mapOf("original" to "1080p", "1080p" to "720p", "720p" to "480p")
    const val MUISTI_MS = 6 * 3600_000L
    private const val MT = 1024L * 1024
    /** Bittinopeus, kun palvelin ei kerro sitä (alle 0.44.0). */
    private const val TUNTEMATON_NOPEUS = 40_000_000L

    data class Lasku(val mista: String, val mihin: String, val syy: String)

    /** Seuraava pienempi taso, null = ei ole. Palvelin jättää väliin tasot, jotka eivät vähentäisi siirrettävää dataa. */
    fun alempi(laatu: JSONObject?): String? = if (laatu?.has("lower") == true) laatu.str("lower") else ALAS[laatu?.str("applied")]

    /** Muistettu taso, jos se on yhä voimassa (`nyt` testejä varten). */
    fun voimassa(taso: String?, aika: Long, nyt: Long): String? = taso?.takeIf { it in ALAS.values && nyt - aika in 0 until MUISTI_MS }

    private fun prefs(c: Context) = c.getSharedPreferences("laatu", Context.MODE_PRIVATE)

    fun aloitus(c: Context): String? = prefs(c).let { voimassa(it.getString("taso", null), it.getLong("aika", 0L), System.currentTimeMillis()) }

    fun muistaLasku(c: Context, taso: String) {
        prefs(c).edit().putString("taso", taso).putLong("aika", System.currentTimeMillis()).apply()
    }

    /** Soittimen puskurin koko ja jo katsotun osan säilytys (lyhyt takaisinkelaus ilman latausta). */
    data class Puskuri(val tavua: Int, val taakseMs: Int)

    /**
     * Puskuri on sovelluksen omaa muistia: enintään 200 Mt (heikolla laitteella 144 Mt, sama kuin Media3:n oletus) ja
     * enintään 60 % siitä, mitä Android sovellukselle antaa. Katsotulle osalle enintään neljännes: se lasketaan samaan
     * kokoon, ja 60 sekuntia 4K-levykopiota veisi koko puskurin. Silloin lataus eteenpäin seisoisi, kunnes puskuri
     * tyhjenee, ja toisto pysähtelisi hyvälläkin yhteydellä.
     */
    fun puskuri(muistia: Long, heikko: Boolean, bittinopeus: Long): Puskuri {
        val tavua = minOf((if (heikko) 144 else 200) * MT, muistia / 10 * 6)
        val taakse = tavua / 4 * 8_000 / bittinopeus.coerceAtLeast(1)
        return Puskuri(tavua.toInt(), taakse.coerceIn(0, 60_000).toInt())
    }

    fun puskuri(c: Context, toisto: JSONObject): Puskuri = puskuri(Runtime.getRuntime().maxMemory(), heikkoLaite(c), bittinopeus(toisto))

    /** Toistettavan virran arvioitu bittinopeus: tiedoston oma, muunnettuna enintään laadun raja. */
    fun bittinopeus(toisto: JSONObject): Long {
        val tiedosto = toisto.optLong("bitrate", 0).takeIf { it > 0 }
        val raja = toisto.optJSONObject("quality")?.optLong("maxBitrate", 0)?.takeIf { it > 0 }
        val muunnettu = toisto.optString("playMethod") == "Transcode"
        return (if (muunnettu) listOfNotNull(tiedosto, raja).minOrNull() else tiedosto) ?: TUNTEMATON_NOPEUS
    }

    private fun heikkoLaite(c: Context): Boolean {
        val am = c.getSystemService(Context.ACTIVITY_SERVICE) as? ActivityManager ?: return false
        if (am.isLowRamDevice) return true
        val m = ActivityManager.MemoryInfo()
        am.getMemoryInfo(m)
        return m.totalMem in 1 until 2L * 1024 * MT
    }
}

/**
 * Latauspysähdysten laskuri yhdelle toistolle. Puhdas logiikka (ajat parametreina), jotta sen voi testata ilman
 * soitinta. `puskuroi` = soitin alkoi ladata, `valmis` = toisto jatkuu; palauttaa syyn, kun laatua pitää laskea.
 */
class Pysahdykset {
    private val pysahdykset = ArrayDeque<Long>()
    private var alku = 0L
    private var toistunut = false
    private var kelattu = Long.MIN_VALUE / 2

    fun kelattu(nyt: Long) { kelattu = nyt }

    fun puskuroi(nyt: Long) {
        if (!toistunut || alku != 0L || nyt - kelattu < KELAUS_MS) return
        alku = nyt
    }

    fun valmis(nyt: Long): String? {
        toistunut = true
        if (alku == 0L) return null
        alku = 0L
        while (pysahdykset.isNotEmpty() && nyt - pysahdykset.first() >= IKKUNA_MS) pysahdykset.removeFirst()
        pysahdykset.addLast(nyt)
        return if (pysahdykset.size >= 2) { nollaa(); "2 pysähdystä 2 min sisällä" } else null
    }

    /** Kutsutaan säännöllisesti: pitkä pysähdys laskee laatua jo ennen kuin toisto jatkuu. */
    fun tarkista(nyt: Long): String? =
        if (alku != 0L && nyt - alku >= PITKA_MS) { nollaa(); "yli 8 s pysähdys" } else null

    fun nollaa() { pysahdykset.clear(); alku = 0L }

    companion object {
        const val IKKUNA_MS = 120_000L
        const val PITKA_MS = 8_000L
        const val KELAUS_MS = 4_000L
    }
}
