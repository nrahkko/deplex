package io.github.nrahkko.deplex.tv.data

import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInstaller
import android.os.Build
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import io.github.nrahkko.deplex.tv.BuildConfig
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import java.io.File
import java.security.MessageDigest

/**
 * Sovelluksen automaattinen päivitys (beta.23, 1.11.2026).
 *
 * Pyyntö 1.11.2026: "lisätään tv sovelluksiin automaattinen päivitys ominaisuus". Ydin (beta.25)
 * kertoo, onko tälle televisiolle uudempaa versiota (`GET /api/laite/paivitys?versio=`), ja jakaa
 * asennustiedoston laitetunnisteella. Uusi versio menee ensin testitelevisioille, muille vasta kun
 * ylläpitäjä julkaisee sen selaimessa (Asetukset → Televisiot).
 *
 * Kulku: tarkistus käynnistyessä ja 6 tunnin välein → lataus sovelluksen omaan kansioon →
 * SHA-256, koko, paketin nimi ja versio tarkistetaan → asennus.
 *
 * Asennus:
 *  - Android 12+ ja lupa asentaa sovelluksia: hiljaa, kun Media poistuu ruudulta (Home-nappi tai
 *    television sammutus). Android sallii tämän, kun sovellus päivittää itseään
 *    (`USER_ACTION_NOT_REQUIRED` + `UPDATE_PACKAGES_WITHOUT_USER_ACTION`). Katselu ei katkea.
 *  - Muuten (Android 9–11, lupa puuttuu tai Android vaatii kuittauksen): kotinäkymässä kysytään
 *    "Päivitä nyt / Myöhemmin"; järjestelmä pyytää vielä vahvistuksen.
 *
 * Android ei salli paluuta vanhempaan versioon, joten virheellinen versio korjataan uudemmalla.
 *
 * 0.31.0: jos palvelimen oma jakelu ei tarjoa pakettia, palvelimen versio haetaan GitHub-julkaisusta
 * ([Julkaisut]). Sitä ei asenneta hiljaa: kotinäkymä kysyy aina ja näyttää muutokset (lisätty, muutettu,
 * korjattu, poistettu, varoitukset). "Myöhemmin" piilottaa kysymyksen tältä versiolta.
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

    /** Näkymille: päivityksen tila ja kotinäkymän kysymys. */
    var tila by mutableStateOf<Tila>(Tila.Tuntematon)
        private set
    var kehotus by mutableStateOf(false)
    /** 0.31.0: `/api/julkaisutiedot`-vastaus kysymyksen muutoslistaan (null = ei saatavilla). */
    var muutokset by mutableStateOf<org.json.JSONObject?>(null)
        private set

    /** MainActivity: onko Media näkyvissä (vahvistusikkunan saa avata vain silloin). */
    @Volatile
    var etualalla = false

    /** Sovelluksen tunnisteen mukaan, joten sama kuin ennen, kun tunniste pysyy (oma rakennus). */
    private val TOIMINTO = BuildConfig.APPLICATION_ID + ".PAIVITYS_TULOS"
    private const val APK_MAX = 200L * 1024 * 1024
    private const val VIRHEEN_JALKEEN_MS = 24L * 3600 * 1000
    private val nykyinen: Long = BuildConfig.VERSION_CODE.toLong()

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private var tyo: Job? = null
    @Volatile private var viimeisin = 0L
    @Volatile private var vali = 6L * 3600 * 1000
    @Volatile private var valmis: Valmis? = null

    /** `kysy`: GitHubista haettu paketti asennetaan vain käyttäjän luvalla (ei hiljaa). */
    private data class Valmis(val tiedosto: File, val koodi: Long, val nimi: String, val kysy: Boolean = false)

    private fun kansio(c: Context) = File(c.filesDir, "paivitys").apply { mkdirs() }
    private fun prefs(c: Context) = c.getSharedPreferences("paivitys", Context.MODE_PRIVATE)

    /** Käynnistyessä: keskeneräiset ja asennetut tiedostot pois, vanhat asennusistunnot hylätään. */
    fun alusta(context: Context) {
        val p = prefs(context)
        val edellinen = p.getLong("versio", 0L)
        if (edellinen != 0L && edellinen < nykyinen) {
            Diagnostiikka.kirjaa("päivitys", "päivitetty: $edellinen → $nykyinen (${BuildConfig.VERSION_NAME})")
        }
        p.edit().putLong("versio", nykyinen).apply()
        kansio(context).listFiles()?.forEach { f ->
            val koodi = f.name.removePrefix("media-tv-").removeSuffix(".apk").toLongOrNull()
            if (!f.name.endsWith(".apk") || koodi == null || koodi <= nykyinen) f.delete()
        }
        runCatching {
            val pi = context.packageManager.packageInstaller
            pi.mySessions.forEach { s -> runCatching { pi.abandonSession(s.sessionId) } }
        }
    }

    /** Montako millisekuntia seuraavaan tarkistukseen; käynnistää tarkistuksen, jos on aika. */
    fun tarkistaJosAika(api: Api, context: Context): Long {
        if (api.token == null) return 60_000L
        val jaljella = viimeisin + vali - System.currentTimeMillis()
        if (jaljella > 0) return jaljella.coerceAtMost(3_600_000L)
        tarkista(api, context)
        return vali
    }

    /** beta.34: Media palasi ruudulle; tarkistus, jos edellisestä on yli 15 minuuttia. */
    fun tarkistaPalatessa(api: Api, context: Context) {
        if (api.token != null && System.currentTimeMillis() - viimeisin > 15 * 60_000L) tarkista(api, context)
    }

    /** Tarkistus nyt (myös Asetusten "Tarkista päivitykset"). */
    fun tarkista(api: Api, context: Context) {
        if (tyo?.isActive == true) return
        viimeisin = System.currentTimeMillis()
        val c = context.applicationContext
        tyo = scope.launch {
            try {
                val js = api.paivitys(nykyinen)
                if (js != null) vali = (js.optLong("tarkistaUudelleen", 21_600L) * 1000).coerceIn(15 * 60_000L, 24 * 3_600_000L)
                val p = js?.optJSONObject("paivitys")
                if (p == null) {
                    // Palvelimen jakelu ei tarjoa (tai jakelua ei ole): palvelimen versio GitHubista (0.31.0).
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
                val virheAika = prefs(c).getLong("virhe_$koodi", 0L)
                if (System.currentTimeMillis() - virheAika < VIRHEEN_JALKEEN_MS) return@launch
                val kohde = File(kansio(c), "media-tv-$koodi.apk")
                if (valmis?.koodi != koodi) {
                    if (!(kohde.exists() && kohde.length() == koko && sha256(kohde) == sha)) {
                        tila = Tila.Ladataan(nimi)
                        val osittain = File(kansio(c), "media-tv-$koodi.osittain")
                        api.lataaPaivitys(osoite, osittain, sha, koko)
                        kohde.delete()
                        if (!osittain.renameTo(kohde)) throw IllegalStateException("tiedostoa ei voi nimetä")
                    }
                    if (!tarkistaPaketti(c, kohde, koodi)) {
                        kohde.delete()
                        throw IllegalStateException("paketti ei ole Deplex TV $koodi")
                    }
                    valmis = Valmis(kohde, koodi, nimi)
                    Diagnostiikka.kirjaa("päivitys", "ladattu $nimi ($koodi)")
                }
                tila = Tila.Valmis(nimi)
                muutokset = runCatching { api.julkaisutiedot(BuildConfig.VERSION_NAME) }.getOrNull()
                if (!voiHiljaa(c) && prefs(c).getString("ohitettu", null) != nimi) kehotus = true
            } catch (e: kotlinx.coroutines.CancellationException) {
                throw e
            } catch (e: Exception) {
                viimeisin = System.currentTimeMillis() - vali + 30 * 60_000L // uusi yritys 30 min kuluttua
                Diagnostiikka.kirjaa("päivitys", "tarkistus/lataus epäonnistui: ${e.javaClass.simpleName} ${e.message.orEmpty()}".take(160))
                if (valmis == null) tila = Tila.Virhe(e.message.orEmpty())
            }
        }
    }

    /** 0.31.0: palvelimen versio GitHub-julkaisusta, kun se on uudempi kuin tämä sovellus. */
    private suspend fun githubista(api: Api, c: Context) {
        val oma = BuildConfig.VERSION_NAME
        if (Julkaisut.koodi(oma) == null) {
            if (tila is Tila.Tuntematon) tila = Tila.AjanTasalla // kehitysrakennus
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
        val kohde = File(kansio(c), "media-tv-$koodi.apk")
        if (!kohde.exists()) {
            tila = Tila.Ladataan(versio)
            val nimi = "deplex-tv-$versio.apk"
            val sha = Julkaisut.tiiviste(versio, nimi)
            val osittain = File(kansio(c), "media-tv-$koodi.osittain")
            Julkaisut.lataa(versio, nimi, osittain, sha, APK_MAX)
            if (!osittain.renameTo(kohde)) throw IllegalStateException("tiedostoa ei voi nimetä")
        }
        if (!tarkistaPaketti(c, kohde, koodi)) {
            kohde.delete()
            throw IllegalStateException("paketti ei ole Deplex TV $versio")
        }
        valmis = Valmis(kohde, koodi, versio, kysy = true)
        Diagnostiikka.kirjaa("päivitys", "ladattu GitHubista $versio ($koodi)")
        tila = Tila.Valmis(versio)
        if (prefs(c).getString("ohitettu", null) != versio) kehotus = true
    }

    /** "Myöhemmin": kysymys piiloon tältä versiolta (Asetuksissa päivitys on yhä tarjolla). */
    fun myohemmin(context: Context) {
        kehotus = false
        (tila as? Tila.Valmis)?.let { prefs(context.applicationContext).edit().putString("ohitettu", it.versio).apply() }
    }

    /** Voiko asentaa ilman käyttäjää (Android 12+ ja lupa asentaa sovelluksia). */
    fun voiHiljaa(c: Context): Boolean =
        Build.VERSION.SDK_INT >= 31 && c.packageManager.canRequestPackageInstalls()

    fun lupa(c: Context): Boolean = c.packageManager.canRequestPackageInstalls()

    /**
     * Media poistui ruudulta (ON_STOP): ladattu päivitys asennetaan hiljaa. 3 s odotus antaa
     * soittimen tallentaa katselukohdan ennen kuin asennus sulkee sovelluksen.
     */
    fun taustalle(context: Context) {
        val v = valmis ?: return
        val c = context.applicationContext
        if (v.kysy || !voiHiljaa(c)) return  // GitHubista haettu: vain käyttäjän luvalla
        Thread {
            Thread.sleep(3_000)
            if (etualalla) return@Thread
            asenna(c, v, tausta = true)
        }.apply { name = "paivitys"; isDaemon = true }.start()
    }

    /** Kotinäkymän tai Asetusten "Päivitä nyt". */
    fun asennaNyt(context: Context) {
        val v = valmis ?: return
        kehotus = false
        val c = context.applicationContext
        Thread { asenna(c, v, tausta = false) }.apply { name = "paivitys"; isDaemon = true }.start()
    }

    private fun asenna(c: Context, v: Valmis, tausta: Boolean) {
        try {
            if (!v.tiedosto.exists()) {
                valmis = null
                tila = Tila.Tuntematon
                return
            }
            tila = Tila.Asennetaan(v.nimi)
            Diagnostiikka.kirjaa("päivitys", "asennus ${v.nimi} (${if (tausta) "taustalla" else "käyttäjä"})")
            val pi = c.packageManager.packageInstaller
            pi.mySessions.forEach { s -> runCatching { pi.abandonSession(s.sessionId) } }
            val params = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL).apply {
                setAppPackageName(c.packageName)
                setSize(v.tiedosto.length())
                if (Build.VERSION.SDK_INT >= 31) setRequireUserAction(PackageInstaller.SessionParams.USER_ACTION_NOT_REQUIRED)
            }
            val id = pi.createSession(params)
            pi.openSession(id).use { s ->
                v.tiedosto.inputStream().use { input ->
                    s.openWrite("media-tv.apk", 0, v.tiedosto.length()).use { out ->
                        input.copyTo(out, 1 shl 16)
                        s.fsync(out)
                    }
                }
                val tulos = Intent(c, PaivitysVastaanotin::class.java)
                    .setAction(TOIMINTO)
                    .putExtra("koodi", v.koodi)
                    .putExtra("nimi", v.nimi)
                    .putExtra("tausta", tausta)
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
        val tausta = intent.getBooleanExtra("tausta", false)
        when (tilaKoodi) {
            PackageInstaller.STATUS_PENDING_USER_ACTION -> {
                val vahvistus: Intent? = if (Build.VERSION.SDK_INT >= 33) {
                    intent.getParcelableExtra(Intent.EXTRA_INTENT, Intent::class.java)
                } else {
                    @Suppress("DEPRECATION") intent.getParcelableExtra(Intent.EXTRA_INTENT)
                }
                if (!tausta && etualalla && vahvistus != null) {
                    Diagnostiikka.kirjaa("päivitys", "järjestelmä pyytää vahvistuksen ($nimi)")
                    runCatching { c.startActivity(vahvistus.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }
                        .onFailure { kehotus = true }
                } else {
                    // Taustalla ei saa avata ikkunaa: kysytään, kun Media avataan seuraavan kerran.
                    Diagnostiikka.kirjaa("päivitys", "vaatii kuittauksen ($nimi)")
                    kehotus = true
                }
                tila = Tila.Valmis(nimi)
            }
            PackageInstaller.STATUS_SUCCESS -> Diagnostiikka.kirjaa("päivitys", "asennettu $nimi")
            PackageInstaller.STATUS_FAILURE_ABORTED -> {
                // Käyttäjä perui järjestelmän vahvistuksen: kysytään uudelleen seuraavalla kerralla.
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

    /** Ladattu tiedosto on Media TV ja juuri tarjottu versio (allekirjoituksen tarkistaa Android). */
    private fun tarkistaPaketti(c: Context, f: File, koodi: Long): Boolean {
        @Suppress("DEPRECATION")
        val info = c.packageManager.getPackageArchiveInfo(f.path, 0) ?: return false
        return info.packageName == c.packageName && info.longVersionCode == koodi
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
