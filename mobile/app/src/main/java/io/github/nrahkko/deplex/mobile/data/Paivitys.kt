package io.github.nrahkko.deplex.mobile.data

import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInstaller
import android.os.Build
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import io.github.nrahkko.deplex.mobile.BuildConfig
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import java.io.File
import java.security.MessageDigest

/**
 * alpha.5 (ydin beta.57, päätös 10.11.2026): puhelinsovelluksen päivitys samalla mallilla kuin TV-sovelluksessa.
 *
 * Ydin kertoo, onko tälle puhelimelle uudempaa versiota (`GET /api/laite/paivitys?versio=`; sovellustunniste
 * `MediaMobiili/` valitsee puhelimen paketin) ja jakaa asennustiedoston. Uusi versio menee ensin testipuhelimille,
 * muille vasta kun ylläpitäjä julkaisee sen (Asetukset → Ylläpito → Puhelinsovellus).
 *
 * Kulku: tarkistus käynnistyessä ja kun sovellukseen palataan (enintään 15 min välein) → lataus sovelluksen omaan
 * kansioon → SHA-256, koko, paketin nimi ja versio tarkistetaan → kysymys "Päivitä nyt / Myöhemmin".
 * Puhelimessa asennus käynnistyy aina käyttäjän painalluksesta (ei hiljaista asennusta kesken käytön);
 * Android pyytää vielä vahvistuksen ja ensimmäisellä kerralla luvan asentaa sovelluksia Mediasta.
 *
 * 0.31.0: jos palvelimen oma jakelu ei tarjoa pakettia, palvelimen versio haetaan GitHub-julkaisusta
 * ([Julkaisut]). Kysymyksessä näkyvät muutokset (lisätty, muutettu, korjattu, poistettu, varoitukset), ja
 * "Myöhemmin" piilottaa kysymyksen tältä versiolta. Päivitys alkaa aina käyttäjän painalluksesta.
 */
object Paivitys {
    sealed interface Tila {
        data object Tuntematon : Tila
        data object AjanTasalla : Tila
        data class Ladataan(val versio: String) : Tila
        data class Valmis(val versio: String) : Tila
        data class Asennetaan(val versio: String) : Tila
        data class Virhe(val teksti: String) : Tila
    }

    var tila by mutableStateOf<Tila>(Tila.Tuntematon)
        private set
    var kehotus by mutableStateOf(false)
    /** 0.31.0: `/api/julkaisutiedot`-vastaus kysymyksen muutoslistaan (null = ei saatavilla). */
    var muutokset by mutableStateOf<org.json.JSONObject?>(null)
        private set

    @Volatile
    var etualalla = false

    private const val TOIMINTO = "io.github.nrahkko.deplex.mobile.PAIVITYS_TULOS"
    private const val APK_MAX = 200L * 1024 * 1024
    private const val VIRHEEN_JALKEEN_MS = 24L * 3600 * 1000
    private const val PALATESSA_MS = 15L * 60_000
    private val nykyinen: Long = BuildConfig.VERSION_CODE.toLong()

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private var tyo: Job? = null
    @Volatile private var viimeisin = 0L
    @Volatile private var valmis: Valmis? = null

    private data class Valmis(val tiedosto: File, val koodi: Long, val nimi: String)

    private fun kansio(c: Context) = File(c.filesDir, "paivitys").apply { mkdirs() }
    private fun prefs(c: Context) = c.getSharedPreferences("paivitys", Context.MODE_PRIVATE)

    /** Käynnistyessä: asennetut ja keskeneräiset tiedostot pois, vanhat asennusistunnot hylätään. */
    fun alusta(context: Context) {
        val p = prefs(context)
        val edellinen = p.getLong("versio", 0L)
        if (edellinen != 0L && edellinen < nykyinen) {
            Diagnostiikka.kirjaa("päivitys", "päivitetty: $edellinen → $nykyinen (${BuildConfig.VERSION_NAME})")
        }
        p.edit().putLong("versio", nykyinen).apply()
        kansio(context).listFiles()?.forEach { f ->
            val koodi = f.name.removePrefix("media-mobiili-").removeSuffix(".apk").toLongOrNull()
            if (!f.name.endsWith(".apk") || koodi == null || koodi <= nykyinen) f.delete()
        }
        runCatching {
            val pi = context.packageManager.packageInstaller
            pi.mySessions.forEach { s -> runCatching { pi.abandonSession(s.sessionId) } }
        }
    }

    /** Sovellus avattiin tai palasi ruudulle: tarkistus, jos edellisestä on yli 15 minuuttia. */
    fun tarkistaPalatessa(api: Api, context: Context) {
        if (api.token != null && System.currentTimeMillis() - viimeisin > PALATESSA_MS) tarkista(api, context)
    }

    /** Tarkistus nyt (myös Asetusten "Tarkista päivitykset"). */
    fun tarkista(api: Api, context: Context) {
        if (tyo?.isActive == true) return
        viimeisin = System.currentTimeMillis()
        val c = context.applicationContext
        tyo = scope.launch {
            try {
                val js = api.paivitys(nykyinen)
                val p = js?.optJSONObject("paivitys")
                if (p == null) {
                    // Palvelimen jakelu ei tarjoa: palvelimen versio GitHub-julkaisusta (0.31.0).
                    if (valmis == null) githubista(api, c)
                    return@launch
                }
                val koodi = p.optLong("versionCode")
                val nimi = p.optString("versionName")
                val sha = p.optString("sha256").lowercase()
                val koko = p.optLong("koko")
                val osoite = p.optString("osoite")
                if (koodi <= nykyinen || koko <= 0 || koko > APK_MAX || sha.length != 64 || !osoite.startsWith("/api/")) {
                    Diagnostiikka.kirjaa("päivitys", "tarjous hylätty: $koodi $nimi")
                    return@launch
                }
                if (System.currentTimeMillis() - prefs(c).getLong("virhe_$koodi", 0L) < VIRHEEN_JALKEEN_MS) return@launch
                val kohde = File(kansio(c), "media-mobiili-$koodi.apk")
                if (valmis?.koodi != koodi) {
                    if (!(kohde.exists() && kohde.length() == koko && sha256(kohde) == sha)) {
                        tila = Tila.Ladataan(nimi)
                        val osittain = File(kansio(c), "media-mobiili-$koodi.osittain")
                        api.lataaPaivitys(osoite, osittain, sha, koko)
                        kohde.delete()
                        if (!osittain.renameTo(kohde)) throw IllegalStateException("tiedostoa ei voi nimetä")
                    }
                    if (!tarkistaPaketti(c, kohde, koodi)) {
                        kohde.delete()
                        throw IllegalStateException("paketti ei ole Deplex $koodi")
                    }
                    valmis = Valmis(kohde, koodi, nimi)
                    Diagnostiikka.kirjaa("päivitys", "ladattu $nimi ($koodi)")
                }
                tila = Tila.Valmis(nimi)
                muutokset = runCatching { api.julkaisutiedot(BuildConfig.VERSION_NAME) }.getOrNull()
                kehotus = prefs(c).getString("ohitettu", null) != nimi
            } catch (e: kotlinx.coroutines.CancellationException) {
                throw e
            } catch (e: Exception) {
                viimeisin = 0L // uusi yritys seuraavalla palaamisella
                Diagnostiikka.kirjaa("päivitys", "tarkistus/lataus epäonnistui: ${e.javaClass.simpleName} ${e.message.orEmpty()}".take(160))
                if (valmis == null) tila = Tila.Virhe(e.message.orEmpty())
            }
        }
    }

    /** 0.31.0: palvelimen versio GitHub-julkaisusta, kun se on uudempi kuin tämä sovellus. */
    private suspend fun githubista(api: Api, c: Context) {
        val oma = BuildConfig.VERSION_NAME
        if (Julkaisut.koodi(oma) == null) {
            tila = Tila.AjanTasalla // kehitysrakennus: ei julkaisuversiota
            return
        }
        val js = api.julkaisutiedot(oma)
        val versio = js?.optString("versio").orEmpty()
        val koodi = Julkaisut.koodi(versio)
        if (js == null || koodi == null || koodi <= nykyinen || js.optBoolean("sovellusUudempi")) {
            tila = Tila.AjanTasalla
            return
        }
        if (System.currentTimeMillis() - prefs(c).getLong("virhe_$koodi", 0L) < VIRHEEN_JALKEEN_MS) return
        muutokset = js
        val kohde = File(kansio(c), "media-mobiili-$koodi.apk")
        if (!kohde.exists()) {
            tila = Tila.Ladataan(versio)
            val nimi = "deplex-mobile-$versio.apk"
            val sha = Julkaisut.tiiviste(versio, nimi)
            val osittain = File(kansio(c), "media-mobiili-$koodi.osittain")
            Julkaisut.lataa(versio, nimi, osittain, sha, APK_MAX)
            if (!osittain.renameTo(kohde)) throw IllegalStateException("tiedostoa ei voi nimetä")
        }
        if (!tarkistaPaketti(c, kohde, koodi)) {
            kohde.delete()
            throw IllegalStateException("paketti ei ole Deplex $versio")
        }
        valmis = Valmis(kohde, koodi, versio)
        Diagnostiikka.kirjaa("päivitys", "ladattu GitHubista $versio ($koodi)")
        tila = Tila.Valmis(versio)
        kehotus = prefs(c).getString("ohitettu", null) != versio
    }

    /** "Myöhemmin": kysymys piiloon tältä versiolta (Asetuksissa päivitys on yhä tarjolla). */
    fun myohemmin(context: Context) {
        kehotus = false
        (tila as? Tila.Valmis)?.let { prefs(context.applicationContext).edit().putString("ohitettu", it.versio).apply() }
    }

    fun lupa(c: Context): Boolean = c.packageManager.canRequestPackageInstalls()

    /** "Päivitä nyt" (kysymys tai Asetukset). */
    fun asennaNyt(context: Context) {
        val v = valmis ?: return
        kehotus = false
        val c = context.applicationContext
        Thread { asenna(c, v) }.apply { name = "paivitys"; isDaemon = true }.start()
    }

    private fun asenna(c: Context, v: Valmis) {
        try {
            if (!v.tiedosto.exists()) {
                valmis = null
                tila = Tila.Tuntematon
                return
            }
            tila = Tila.Asennetaan(v.nimi)
            Diagnostiikka.kirjaa("päivitys", "asennus ${v.nimi}")
            val pi = c.packageManager.packageInstaller
            pi.mySessions.forEach { s -> runCatching { pi.abandonSession(s.sessionId) } }
            val params = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL).apply {
                setAppPackageName(c.packageName)
                setSize(v.tiedosto.length())
            }
            val id = pi.createSession(params)
            pi.openSession(id).use { s ->
                v.tiedosto.inputStream().use { input ->
                    s.openWrite("media-mobiili.apk", 0, v.tiedosto.length()).use { out ->
                        input.copyTo(out, 1 shl 16)
                        s.fsync(out)
                    }
                }
                val tulos = Intent(c, PaivitysVastaanotin::class.java)
                    .setAction(TOIMINTO)
                    .putExtra("koodi", v.koodi)
                    .putExtra("nimi", v.nimi)
                val liput = PendingIntent.FLAG_UPDATE_CURRENT or (if (Build.VERSION.SDK_INT >= 31) PendingIntent.FLAG_MUTABLE else 0)
                s.commit(PendingIntent.getBroadcast(c, id, tulos, liput).intentSender)
            }
        } catch (e: Exception) {
            Diagnostiikka.kirjaa("päivitys", "asennusta ei voitu aloittaa: ${e.javaClass.simpleName} ${e.message.orEmpty()}".take(160))
            tila = Tila.Virhe(e.message.orEmpty())
        }
    }

    /** Asennuksen tulos järjestelmältä ([PaivitysVastaanotin]). */
    fun tulos(c: Context, intent: Intent) {
        val tilaKoodi = intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)
        val koodi = intent.getLongExtra("koodi", 0L)
        val nimi = intent.getStringExtra("nimi").orEmpty()
        when (tilaKoodi) {
            PackageInstaller.STATUS_PENDING_USER_ACTION -> {
                val vahvistus: Intent? = if (Build.VERSION.SDK_INT >= 33) {
                    intent.getParcelableExtra(Intent.EXTRA_INTENT, Intent::class.java)
                } else {
                    @Suppress("DEPRECATION") intent.getParcelableExtra(Intent.EXTRA_INTENT)
                }
                if (etualalla && vahvistus != null) {
                    runCatching { c.startActivity(vahvistus.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }.onFailure { kehotus = true }
                } else {
                    kehotus = true
                }
                tila = Tila.Valmis(nimi)
            }
            PackageInstaller.STATUS_SUCCESS -> Diagnostiikka.kirjaa("päivitys", "asennettu $nimi")
            PackageInstaller.STATUS_FAILURE_ABORTED -> {
                Diagnostiikka.kirjaa("päivitys", "peruttu ($nimi)")
                tila = Tila.Valmis(nimi)
            }
            else -> {
                val viesti = intent.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE).orEmpty()
                Diagnostiikka.kirjaa("päivitys", "asennus epäonnistui $nimi: $tilaKoodi $viesti".take(200))
                prefs(c).edit().putLong("virhe_$koodi", System.currentTimeMillis()).apply()
                valmis?.tiedosto?.delete()
                valmis = null
                kehotus = false
                tila = Tila.Virhe(viesti)
            }
        }
    }

    /** Ladattu tiedosto on tämä sovellus ja juuri tarjottu versio (allekirjoituksen tarkistaa Android). */
    private fun tarkistaPaketti(c: Context, f: File, koodi: Long): Boolean {
        @Suppress("DEPRECATION")
        val info = c.packageManager.getPackageArchiveInfo(f.path, 0) ?: return false
        return info.packageName == c.packageName && androidx.core.content.pm.PackageInfoCompat.getLongVersionCode(info) == koodi
    }

    fun sha256(f: File): String {
        val md = MessageDigest.getInstance("SHA-256")
        f.inputStream().use { input ->
            val buf = ByteArray(1 shl 16)
            while (true) {
                val n = input.read(buf)
                if (n < 0) break
                md.update(buf, 0, n)
            }
        }
        return md.digest().joinToString("") { "%02x".format(it) }
    }
}

/** Asennuksen tulos (manifestissa, ei ulkoisesti kutsuttava). */
class PaivitysVastaanotin : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        Paivitys.tulos(context.applicationContext, intent)
    }
}
