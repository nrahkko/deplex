package io.github.nrahkko.deplex.mobile.data

import android.Manifest
import android.annotation.SuppressLint
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.job.JobInfo
import android.app.job.JobParameters
import android.app.job.JobScheduler
import android.app.job.JobService
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import io.github.nrahkko.deplex.mobile.MainActivity
import io.github.nrahkko.deplex.mobile.R
import io.github.nrahkko.deplex.mobile.app
import io.github.nrahkko.deplex.mobile.ui.Kielet
import io.github.nrahkko.deplex.mobile.ui.Teksti
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import org.json.JSONArray
import org.json.JSONObject

/**
 * Uutuusilmoitukset (ydin 1.3, päätös 3.12.2026, P2 = A): puhelin kysyy ytimeltä muutaman tunnin välein
 * (`GET /api/laite/uutuudet`), onko sen profiileille tullut uutta, ja näyttää ilmoituksen itse. Ei Googlen
 * push-palvelua eikä muita ulkopuolisia palveluja, joten ilmoitus voi tulla muutaman tunnin viiveellä.
 *
 * Ajastus on Androidin JobScheduler (verkko vaaditaan, säilyy uudelleenkäynnistyksen yli). Ydin kertoo välin
 * (`tarkistus`, oletus 3 h) ja hiljaisen ajan: hiljaisena aikana ydin ei palauta ilmoituksia, vaan ne tulevat
 * seuraavalla kerralla. Kun yhtään tilausta ei ole, ajastus lopetetaan.
 */
object Uutuudet {
    const val KANAVA = "uutuudet"
    const val KOHDE = "uutuus_kohde"
    const val LAJI = "uutuus_laji"
    private const val TYO = 1301
    private const val OLETUSVALI = 3L * 3600

    private fun prefs(c: Context) = c.getSharedPreferences("uutuudet", Context.MODE_PRIVATE)

    fun kanava(c: Context) {
        if (Build.VERSION.SDK_INT < 26) return
        Kielet.lataa(c)
        val nm = c.getSystemService(NotificationManager::class.java) ?: return
        nm.createNotificationChannel(
            NotificationChannel(KANAVA, Teksti.uutuusKanava, NotificationManager.IMPORTANCE_DEFAULT).apply { description = Teksti.uutuusKanavaKuvaus },
        )
    }

    /** Ajastaa tarkistuksen ytimen ilmoittamalla välillä (vähintään 15 min, Androidin raja). */
    fun ajasta(c: Context, sekunnit: Long = prefs(c).getLong("vali", OLETUSVALI)) {
        val js = c.getSystemService(JobScheduler::class.java) ?: return
        val vali = sekunnit.coerceAtLeast(15 * 60) * 1000
        prefs(c).edit().putBoolean("ajastettu", true).putLong("vali", vali / 1000).apply()
        val nyt = js.getPendingJob(TYO)
        if (nyt != null && nyt.intervalMillis == vali) return
        val info = JobInfo.Builder(TYO, ComponentName(c, UutuusTyo::class.java))
            .setRequiredNetworkType(JobInfo.NETWORK_TYPE_ANY)
            .setPersisted(true)
            .setPeriodic(vali, vali / 4)
            .build()
        runCatching { js.schedule(info) }.onFailure { Diagnostiikka.kirjaa("uutuudet", "ajastus: ${it.message}") }
    }

    fun peru(c: Context) {
        c.getSystemService(JobScheduler::class.java)?.cancel(TYO)
        prefs(c).edit().putBoolean("ajastettu", false).apply()
    }

    /** Sovelluksen käynnistyessä: ajastus takaisin, jos se oli päällä (esim. sovelluksen päivityksen jälkeen). */
    fun varmista(c: Context) {
        if (prefs(c).getBoolean("ajastettu", false)) ajasta(c)
    }

    /** Yksi tarkistus. Palauttaa näytettyjen ilmoitusten määrän. */
    suspend fun tarkista(c: Context, api: Api): Int {
        if (!api.paired()) {
            peru(c)
            return 0
        }
        val js = api.uutuudet()
        val profiilit = js.optJSONArray("profiilit") ?: JSONArray()
        if (profiilit.length() == 0) {
            peru(c)
            return 0
        }
        ajasta(c, js.optLong("tarkistus", OLETUSVALI))
        Kielet.lataa(c)
        kanava(c)
        var n = 0
        val useita = profiilit.length() > 1
        for (i in 0 until profiilit.length()) {
            val p = profiilit.getJSONObject(i)
            val ilm = p.optJSONArray("ilmoitukset") ?: continue
            for (j in 0 until ilm.length()) {
                if (nayta(c, api, p, ilm.getJSONObject(j), useita)) n++
            }
        }
        if (n > 0) Diagnostiikka.kirjaa("uutuudet", "$n ilmoitusta")
        return n
    }

    // ------------------------------------------------------------ ilmoitus

    private fun luku(o: JSONObject, k: String): Int = o.optInt(k, 0)

    private fun jaksoteksti(jaksot: JSONArray?): String {
        if (jaksot == null || jaksot.length() == 0) return ""
        val n = (0 until jaksot.length()).map { jaksot.getJSONObject(it) }.map { luku(it, "kausi") to luku(it, "jakso") }
        val kaudet = n.map { it.first }.distinct()
        return when {
            n.size == 1 -> {
                val nimi = jaksot.getJSONObject(0).optString("nimi").takeIf { it.isNotBlank() && it != "null" }
                Teksti.uutuusJakso(n[0].first, n[0].second) + (nimi?.let { ": $it" } ?: "")
            }
            kaudet.size == 1 && n.last().second - n.first().second + 1 == n.size -> Teksti.uutuusJaksot(kaudet[0], n.first().second, n.last().second)
            kaudet.size == 1 -> Teksti.uutuusJaksojaKaudella(kaudet[0], n.size)
            else -> Teksti.uutuusKaudet(kaudet.first(), kaudet.last())
        }
    }

    private fun nimet(i: JSONObject): List<String> {
        val a = i.optJSONArray("nimet") ?: return emptyList()
        return (0 until a.length()).map { a.optString(it) }.filter { it.isNotBlank() }
    }

    private fun nimiVuosi(i: JSONObject): String {
        val v = i.optInt("vuosi", 0)
        return if (v > 0) "${i.optString("nimi")} ($v)" else i.optString("nimi")
    }

    /** Otsikko, teksti ja (koosteessa) rivit valitulla kielellä; tuntematon laji ytimen suomenkielisellä tekstillä. */
    private fun muotoile(i: JSONObject): Triple<String, String, List<String>> = when (i.optString("laji")) {
        "elokuva" -> Triple(Teksti.uutuusElokuva, nimiVuosi(i), emptyList())
        "sarja" -> Triple(Teksti.uutuusSarja, nimiVuosi(i), emptyList())
        "jaksot" -> Triple(Teksti.uutuusJaksoja(i.optInt("maara", 1), i.optString("nimi")), jaksoteksti(i.optJSONArray("jaksot")), emptyList())
        "albumi" -> Triple(Teksti.uutuusAlbumi, listOf(i.optString("tekija"), i.optString("nimi")).filter { it.isNotBlank() }.joinToString(" – "), emptyList())
        "albumit" -> Triple(Teksti.uutuusAlbumeja(i.optInt("maara")), nimet(i).joinToString(", "), nimet(i))
        "peli" -> Triple(Teksti.uutuusPeli, i.optString("nimi") + i.optString("tekija").takeIf { it.isNotBlank() }?.let { " ($it)" }.orEmpty(), emptyList())
        "pelit" -> Triple(Teksti.uutuusPeleja(i.optInt("maara")), nimet(i).joinToString(", "), nimet(i))
        "kooste" -> {
            val m = i.optJSONObject("maarat") ?: JSONObject()
            val osat = listOfNotNull(
                m.optInt("elokuva").takeIf { it > 0 }?.let { Teksti.uutuusMaaraElokuvia(it) },
                m.optInt("sarja").takeIf { it > 0 }?.let { Teksti.uutuusMaaraSarjoja(it) },
                m.optInt("jakso").takeIf { it > 0 }?.let { Teksti.uutuusMaaraJaksoja(it) },
                m.optInt("albumi").takeIf { it > 0 }?.let { Teksti.uutuusMaaraAlbumeja(it) },
                m.optInt("peli").takeIf { it > 0 }?.let { Teksti.uutuusMaaraPeleja(it) },
            )
            Triple(Teksti.uutuusKooste, osat.joinToString(", "), nimet(i))
        }
        else -> Triple(i.optString("otsikko"), i.optString("teksti"), emptyList())
    }

    /** Napautus: kohteen sivu (elokuva, sarja, albumi), peli RomM:ssä tai sovelluksen etusivu. */
    private fun avaus(c: Context, i: JSONObject, koodi: Int): PendingIntent {
        val url = i.optString("url").takeIf { it.startsWith("https://") || it.startsWith("http://") }
        val kohde = i.optString("kohde").takeIf { it.isNotBlank() && it != "null" }
        val intent = when {
            url != null && i.optString("laji").startsWith("peli") -> Intent(Intent.ACTION_VIEW, Uri.parse(url))
            else -> Intent(c, MainActivity::class.java).apply {
                if (kohde != null) {
                    putExtra(KOHDE, kohde)
                    putExtra(LAJI, i.optString("laji"))
                }
            }
        }.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        return PendingIntent.getActivity(c, koodi, intent, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
    }

    @SuppressLint("MissingPermission")
    private suspend fun nayta(c: Context, api: Api, p: JSONObject, i: JSONObject, useita: Boolean): Boolean {
        if (Build.VERSION.SDK_INT >= 33 &&
            ContextCompat.checkSelfPermission(c, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
        ) return false
        val nm = NotificationManagerCompat.from(c)
        if (!nm.areNotificationsEnabled()) return false
        val (otsikko, teksti, rivit) = muotoile(i)
        if (otsikko.isBlank()) return false
        val koodi = "${p.optString("id")}:${i.optString("id")}".hashCode()
        val b = NotificationCompat.Builder(c, KANAVA)
            .setSmallIcon(R.drawable.ic_stat)
            .setContentTitle(otsikko)
            .setContentText(teksti)
            .setAutoCancel(true)
            .setGroup(KANAVA)
            .setCategory(NotificationCompat.CATEGORY_RECOMMENDATION)
            .setContentIntent(avaus(c, i, koodi))
        if (useita) b.setSubText(p.optString("nimi"))
        if (rivit.size > 1) {
            val tyyli = NotificationCompat.InboxStyle().setSummaryText(teksti)
            rivit.take(6).forEach { tyyli.addLine(it) }
            b.setStyle(tyyli)
        } else {
            b.setStyle(NotificationCompat.BigTextStyle().bigText(teksti))
        }
        // Vain ytimen kuvat (`/img/…`): kuvan haku ei pidä istuntoa auki. Pelien kansikuvia ei haeta.
        i.optString("kuva").takeIf { it.startsWith("/img/") }?.let { api.kuvaBitmap(it) }?.let { b.setLargeIcon(it) }
        nm.notify(koodi, b.build())
        return true
    }
}

/** Androidin ajastama tarkistus (Uutuudet.ajasta). */
class UutuusTyo : JobService() {
    private var tyo: Job? = null

    override fun onStartJob(params: JobParameters): Boolean {
        tyo = CoroutineScope(Dispatchers.IO).launch {
            runCatching { Uutuudet.tarkista(applicationContext, applicationContext.app.api) }
                .onFailure { Diagnostiikka.kirjaa("uutuudet", "tarkistus: ${it.message}") }
            jobFinished(params, false)
        }
        return true
    }

    override fun onStopJob(params: JobParameters): Boolean {
        tyo?.cancel()
        return true
    }
}
