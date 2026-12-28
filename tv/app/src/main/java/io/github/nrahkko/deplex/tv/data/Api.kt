package io.github.nrahkko.deplex.tv.data

import android.media.MediaCodecList
import android.os.Build
import io.github.nrahkko.deplex.tv.BuildConfig
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext
import okhttp3.Call
import okhttp3.Callback
import okhttp3.HttpUrl
import okhttp3.HttpUrl.Companion.toHttpUrl
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import okhttp3.Response
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.io.IOException
import java.net.URLEncoder
import java.security.MessageDigest
import java.util.concurrent.TimeUnit
import kotlin.coroutines.resume
import kotlin.coroutines.resumeWithException

/** Virhe rajapinnasta: tila ja ytimen `error`-koodi. */
class ApiException(val status: Int, val code: String, val body: JSONObject?) : Exception("$status $code")

/**
 * Ytimen rajapinta. Kaikki pyynnöt kulkevat palvelimen ytimen kautta laitetunnisteella
 * (`Authorization: Bearer`); Jellyfiniin televisio ei puhu suoraan.
 */
class Api(private val store: TokenStore, private val vierasStore: TokenStore) {
    /** Osoite kiinnitetty rakennuksessa (`url`); muuten televisio kysyy sen (julkinen versio). */
    val kiintea: Boolean = BuildConfig.BASE_URL.isNotBlank()

    /** Palvelimen osoite ilman loppukauttaviivaa. Tyhjä, kunnes osoite on annettu. */
    @Volatile
    var base: String = BuildConfig.BASE_URL.ifBlank { store.palvelin().orEmpty() }.trimEnd('/')
        private set

    enum class Koe { Ok, EiYhteytta, EiPalvelin }

    /** Onko osoitteessa Deplex-palvelin: `/healthz` vastaa "ok". Tunnistetta ei lähetetä. */
    suspend fun kokeilePalvelin(osoite: String): Koe = withContext(Dispatchers.IO) {
        try {
            val req = Request.Builder().url("$osoite/healthz").header("User-Agent", ua).build()
            koeHttp.newCall(req).execute().use { res ->
                if (res.isSuccessful && res.body?.string()?.trim() == "ok") Koe.Ok else Koe.EiPalvelin
            }
        } catch (e: IOException) {
            Koe.EiYhteytta
        }
    }

    /** Uusi palvelin: vanha laitetunniste pois (se kuului edelliselle palvelimelle). */
    fun asetaPalvelin(osoite: String) {
        check(!kiintea) { "osoite on kiinnitetty rakennuksessa" }
        logoutLocal()
        base = osoite.trimEnd('/')
        store.asetaPalvelin(base)
    }

    /** Television oma tunniste (liittäjän tili; kioskissa kioskitunniste). */
    @Volatile
    private var omaToken: String? = store.load()?.token

    /** TV beta.44: kioskista Kirjaudu-koodilla saatu vierastunniste (toisen käyttäjän tili, 2 h tyhjäkäynti). */
    @Volatile
    private var vierasToken: String? = vierasStore.load()?.token

    /** Pyynnöissä käytettävä tunniste: vieras, jos kioskista on kirjauduttu, muuten television oma. */
    val token: String? get() = vierasToken ?: omaToken

    /** TV beta.44: onko vieras kirjautuneena kioskitelevisioon. */
    val vieras: Boolean get() = vierasToken != null

    /**
     * TV beta.44: television oma istunto on kioskitilassa (ytimen `/api/me` → `kioski: true`). Asetetaan
     * käynnistyksessä ja kun ydin vastaa 403 "kioskitila".
     */
    @Volatile
    var kioski: Boolean = false

    /** Vierasistunnon tyhjäkäyntiraja minuutteina (ytimen `vierasIdleMinutes`, oletus 120). */
    @Volatile
    var vierasIdleMinutes: Int = vierasStore.load()?.name?.substringAfter('|', "")?.toIntOrNull() ?: 120
        private set

    /** Kutsutaan, kun palvelin ei enää tunne tunnistetta (laite poistettu tai vanhentunut). */
    var onUnauthorized: (() -> Unit)? = null

    /** TV beta.44: vierasistunto päättyi palvelimella (401 vierastunnisteella) → takaisin kioskiin. */
    var onVierasLoppui: (() -> Unit)? = null

    /** TV beta.44: kioski kytkettiin päälle kesken käytön (403 "kioskitila") → kioskinäkymään. */
    var onKioski: (() -> Unit)? = null

    /** Kutsutaan, kun profiili on lukittunut (pääprofiilin aikaraja): takaisin profiilivalintaan. */
    var onProfileLost: (() -> Unit)? = null

    /**
     * TV beta.47: onko television omalla istunnolla valittu profiili (null = ei vielä tiedossa). Profiilivalinnassa
     * ja kioskissa ei ole; etätoisto toimii silti lähettäjän profiililla, mutta omalla istunnolla tehdyt lisähaut
     * (soitinasetukset, ohitukset, esikatselukuvat) jätetään silloin tekemättä.
     */
    @Volatile var profiiliValittu: Boolean? = null

    /**
     * Tunniste vain omalle palvelimelle. Verrataan skeemaa, palvelinta ja porttia eikä merkkijonon alkua —
     * `https://media.example.org.example.net/` alkoi samalla merkkijonolla. Palvelimen voi vaihtaa, joten
     * osoite jäsennetään pyynnön hetkellä.
     */
    private fun omaPalvelin(url: HttpUrl): Boolean {
        val b = base.toHttpUrlOrNull() ?: return false
        return url.scheme == b.scheme && url.host.equals(b.host, ignoreCase = true) && url.port == b.port
    }

    private val tunniste = okhttp3.Interceptor { chain ->
        val req = chain.request()
        val t = token
        // TV beta.44: valmiiksi asetettu tunniste säilyy (vieraan poisto lähtee vierastunnisteella, joka on jo unohdettu).
        if (t != null && omaPalvelin(req.url) && req.header("Authorization") == null) {
            chain.proceed(req.newBuilder().header("Authorization", "Bearer $t").build())
        } else {
            chain.proceed(req)
        }
    }

    val http: OkHttpClient = OkHttpClient.Builder()
        .connectTimeout(10, TimeUnit.SECONDS)
        .readTimeout(30, TimeUnit.SECONDS)
        .addInterceptor(tunniste)
        // Vikailmoitusta varten (beta.13): rajapintakutsujen kestot ja kaikki epäonnistumiset,
        // myös toiston (segmentit). Polku ilman kyselyä; striimin allekirjoitus on polussa
        // (`/stream/v1.<tiedot>.<mac>/…`), ja Diagnostiikka peittää sen (TV beta.43, T8).
        .addInterceptor { chain ->
            val req = chain.request()
            val polku = req.url.encodedPath
            val alku = System.nanoTime()
            try {
                val res = chain.proceed(req)
                val ms = (System.nanoTime() - alku) / 1_000_000
                if (polku.startsWith("/api/") || !res.isSuccessful) Diagnostiikka.kutsu(req.method, polku, res.code, ms)
                res
            } catch (e: java.io.IOException) {
                val ms = (System.nanoTime() - alku) / 1_000_000
                Diagnostiikka.kutsu(req.method, polku, -1, ms)
                Diagnostiikka.kirjaa("verkko", "${req.method} ${polku.take(80)}: ${e.javaClass.simpleName} ${e.message.orEmpty()}")
                throw e
            }
        }
        .build()

    /**
     * beta.21: komentokanava (etätoisto puhelimesta). Oma asiakas: pitkä odotus (25 s) eikä kyselyjä
     * kirjata vikailmoituksen kutsulokiin, jottei se täyty kyselyistä.
     */
    private val komentoHttp: OkHttpClient = OkHttpClient.Builder()
        .connectTimeout(10, TimeUnit.SECONDS)
        .readTimeout(40, TimeUnit.SECONDS)
        .addInterceptor(tunniste)
        .build()

    /** Palvelinosoitteen kokeilu: ei tunnistetta, ei uudelleenohjauksia. */
    private val koeHttp: OkHttpClient = OkHttpClient.Builder()
        .connectTimeout(10, TimeUnit.SECONDS)
        .readTimeout(10, TimeUnit.SECONDS)
        .followRedirects(false)
        .followSslRedirects(false)
        .build()

    private val main = android.os.Handler(android.os.Looper.getMainLooper())

    private val ua = "MediaTV/${BuildConfig.VERSION_NAME} (Android ${Build.VERSION.RELEASE}; ${Build.MODEL})"

    fun url(path: String?): String? = when {
        path.isNullOrEmpty() -> null
        path.startsWith("http") -> path
        else -> base + path
    }

    private suspend fun call(method: String, path: String, body: JSONObject? = null, otsakkeet: Map<String, String> = emptyMap()): JSONObject? =
        withContext(Dispatchers.IO) {
            val b = Request.Builder().url(base + path).header("Accept", "application/json").header("User-Agent", ua)
            otsakkeet.forEach { (k, v) -> b.header(k, v) }
            val rb = body?.toString()?.toRequestBody("application/json".toMediaType())
            when (method) {
                "GET" -> b.get()
                "DELETE" -> b.delete(rb)
                else -> b.method(method, rb ?: "{}".toRequestBody("application/json".toMediaType()))
            }
            val kaytetty = token
            http.newCall(b.build()).execute().use { res ->
                val text = res.body?.string().orEmpty()
                val js = if (text.isNotBlank()) runCatching { JSONObject(text) }.getOrNull() else null
                if (!res.isSuccessful && res.code != 202) {
                    val code = js?.optString("error").orEmpty().ifEmpty { "error" }
                    if (res.code == 401 && kaytetty != null) tunnisteHylatty(kaytetty)
                    if (res.code == 409 && code == "profile_required") {
                        profiiliValittu = false
                        main.post { onProfileLost?.invoke() }
                    }
                    if (res.code == 403 && js?.optString("message")?.startsWith("kioskitila") == true && !vieras) {
                        // TV beta.44: omistaja kytki kioskin päälle selaimessa kesken käytön.
                        kioski = true
                        main.post { onKioski?.invoke() }
                    }
                    throw ApiException(res.code, code, js)
                }
                js ?: JSONObject().put("_status", res.code)
            }
        }

    /**
     * 401: palvelin ei tunne tunnistetta. Vierastunniste → vain vieras unohdetaan ja palataan kioskiin
     * (kioskitunniste on yhä voimassa). Television oma tunniste → kaikki pois ja uusi liittäminen.
     */
    private fun tunnisteHylatty(kaytetty: String) {
        when (kaytetty) {
            vierasToken -> {
                unohdaVieras()
                main.post { onVierasLoppui?.invoke() }
            }
            omaToken -> {
                logoutLocal()
                main.post { onUnauthorized?.invoke() }
            }
        }
    }

    // ---------------------------------------------------------------- pariliitos

    data class Pairing(val code: String, val poll: String, val url: String, val expiresIn: Int, val interval: Int)

    suspend fun startPairing(name: String): Pairing {
        val js = call("POST", "/api/laite/pariliitos", JSONObject().put("name", name))!!
        return Pairing(js.getString("code"), js.getString("poll"), js.getString("url"), js.getInt("expiresIn"), js.optInt("interval", 3))
    }

    sealed interface PollResult {
        data object Waiting : PollResult
        data object Rejected : PollResult
        data object Expired : PollResult
        data class Paired(val name: String) : PollResult
    }

    suspend fun poll(poll: String): PollResult = try {
        val js = call("POST", "/api/laite/pariliitos/tila", JSONObject().put("poll", poll))!!
        if (js.has("token")) {
            if (js.optBoolean("vieras")) {
                // TV beta.44: kioskista kirjauduttu. Kioskitunniste jää talteen; vieras omaan paikkaansa.
                // Tyhjäkäyntiraja kulkee nimen perässä (`nimi|minuutit`), ettei säilöön tarvita uutta kenttää.
                val idle = js.optInt("vierasIdleMinutes", 120).coerceIn(5, 24 * 60)
                vierasStore.save(TokenStore.Saved(js.getString("token"), js.getString("deviceId"), js.optString("name") + "|" + idle))
                vierasToken = js.getString("token")
                vierasIdleMinutes = idle
            } else {
                val saved = TokenStore.Saved(js.getString("token"), js.getString("deviceId"), js.optString("name"))
                store.save(saved)
                omaToken = saved.token
                unohdaVieras()
                kioski = false
            }
            PollResult.Paired(js.optString("name"))
        } else {
            PollResult.Waiting
        }
    } catch (e: ApiException) {
        when (e.status) {
            403 -> PollResult.Rejected
            else -> PollResult.Expired
        }
    }

    fun deviceName(): String = store.load()?.name.orEmpty()

    /** Uloskirjautuminen tältä laitteelta: istunto pois palvelimelta ja tunniste pois laitteesta. */
    suspend fun logout() {
        if (vieras) {
            palaaKioskiin()
            return
        }
        val id = store.load()?.deviceId
        if (id != null) runCatching { call("DELETE", "/api/laitteet/$id") }
        logoutLocal()
    }

    /**
     * TV beta.44: vieraan lopetus ("Palaa kioskiin" tai tyhjäkäynti). Vierasistunto päätetään palvelimella
     * vierastunnisteella, jotta seuraava katsoja ei pääse vieraan profiileihin, ja tunniste unohdetaan.
     * Tunniste unohdetaan, vaikka pyyntö epäonnistuisi (palvelin päättää istunnon itse 2 h:n kuluttua).
     */
    suspend fun palaaKioskiin() {
        // Tunniste unohdetaan ensin (talteen poistoa varten): kioskinäkymän pyynnöt lähtevät heti kioskitunnisteella
        // eivätkä vierastunnisteella, jota palvelin on juuri poistamassa (emulaattorikoe 9.11.2026: 401 ja tyhjä opas).
        val v = vierasStore.load()
        val t = vierasToken
        unohdaVieras()
        if (v != null && t != null && base.toHttpUrlOrNull() != null) {
            runCatching {
                withContext(Dispatchers.IO) {
                    val req = Request.Builder().url("$base/api/laitteet/${enc(v.deviceId)}")
                        .header("Accept", "application/json").header("User-Agent", ua)
                        .header("Authorization", "Bearer $t").delete().build()
                    http.newCall(req).execute().close()
                }
            }
        }
    }

    private fun unohdaVieras() {
        vierasStore.clear()
        vierasToken = null
    }

    private fun logoutLocal() {
        store.clear()
        omaToken = null
        unohdaVieras()
        kioski = false
    }

    // ---------------------------------------------------------------- profiilit

    suspend fun me(): JSONObject = call("GET", "/api/me")!!.also { m ->
        // TV beta.44: kioskin tila television omasta istunnosta (vieraan istunto ei ole koskaan kioski).
        if (!vieras) kioski = m.optBoolean("kioski")
    }
    suspend fun profiles(): JSONArray = call("GET", "/api/profiles")!!.getJSONArray("profiles")

    suspend fun selectProfile(id: String, pin: String?): JSONObject {
        val b = JSONObject().put("profileId", id)
        if (pin != null) b.put("pin", pin)
        return call("POST", "/api/session/profile", b)!!.also { profiiliValittu = true }
    }

    suspend fun leaveProfile() {
        profiiliValittu = false
        runCatching { call("DELETE", "/api/session/profile") }
    }

    // ---------------------------------------------------------------- sisältö

    suspend fun home(): JSONObject = call("GET", "/api/home")!!
    suspend fun libraries(): JSONArray = call("GET", "/api/libraries")!!.getJSONArray("libraries")

    suspend fun items(parentId: String, type: String?, start: Int, limit: Int, sort: String = "name"): JSONObject {
        val q = buildString {
            append("/api/items?parentId=").append(enc(parentId)).append("&start=").append(start).append("&limit=").append(limit)
            append("&sort=").append(sort)
            if (type != null) append("&type=").append(enc(type))
        }
        return call("GET", q)!!
    }

    /** 0.44.0: Elokuvat ja Sarjat -näkymä: `total`, `next` (null = loppu), `items`. Vanhempi palvelin (alle 0.43.0): 404. */
    suspend fun nakyma(kirjasto: String, sort: String, nouseva: Boolean, kategoria: String, ika: String, alku: Int, maara: Int): JSONObject =
        call("GET", "/api/nakyma/${enc(kirjasto)}?sort=$sort&order=${if (nouseva) "asc" else "desc"}&kategoria=${enc(kategoria)}&ika=${enc(ika)}&start=$alku&limit=$maara")!!

    /** 0.44.0: kategoriat ja ikäryhmät, joissa profiilille on sisältöä: [{`id`, `count`}]. */
    suspend fun nakymaValinnat(kirjasto: String): JSONObject = call("GET", "/api/nakyma/${enc(kirjasto)}/valinnat")!!

    suspend fun item(id: String): JSONObject = call("GET", "/api/items/${enc(id)}")!!
    suspend fun seasons(seriesId: String): JSONArray = call("GET", "/api/shows/${enc(seriesId)}/seasons")!!.getJSONArray("items")
    suspend fun episodes(seriesId: String, seasonId: String): JSONArray =
        call("GET", "/api/shows/${enc(seriesId)}/episodes?seasonId=${enc(seasonId)}")!!.getJSONArray("items")

    /**
     * TV beta.44: ohitettavat jaksot (ydin beta.46): `kind` mainos / alkutunnus / lopputekstit / kertaus, `start` ja
     * `end` sekunteina. Vanha ydin tai virhe = tyhjä lista.
     */
    suspend fun segmentit(id: String, etatoisto: String? = null): List<JSONObject> = runCatching {
        // TV beta.48 (ydin beta.58): etätoistossa lähettäjän tunnisteella (kohteen ohitukset, myös kioskissa).
        val a = call("GET", "/api/items/${enc(id)}/segmentit", null, etaOtsake(etatoisto))?.optJSONArray("segments") ?: JSONArray()
        (0 until a.length()).mapNotNull { a.optJSONObject(it) }
    }.getOrDefault(emptyList())

    /**
     * TV beta.44: esikatselukuvien muoto toistettavalle versiolle (ydin beta.49) tai null (ei kuvia, vanha ydin).
     * Osoitteessa `{arkki}` korvataan arkin numerolla.
     */
    suspend fun trickplay(id: String, lahde: String?): JSONObject? = runCatching {
        val q = if (lahde.isNullOrEmpty()) "" else "?lahde=${enc(lahde)}"
        call("GET", "/api/items/${enc(id)}/trickplay$q")?.optJSONObject("trickplay")
    }.getOrNull()

    /**
     * TV beta.45 (ydin beta.53): alkuteema ennen alusta alkavaa elokuvaa tai jaksoa: `video` (`url`, `kesto`) ja/tai
     * `kortti` (`otsikko`, `teksti`, `kesto` s). Ydin päättää asetuksista, kohderyhmästä ja katselukerrasta. Vanha ydin
     * antaa televisiolle tyhjän; virhe tai yli 1,5 s = null (toisto ei odota alkuteemaa).
     */
    suspend fun alkuteema(id: String, laji: String, sarja: String?): JSONObject? {
        val q = "laji=${enc(laji)}" + if (laji == "episode" && !sarja.isNullOrEmpty()) "&sarja=${enc(sarja)}" else ""
        // Pyyntö omassa korutiinissaan: OkHttpin execute ei keskeydy aikarajasta, joten odotus katkaistaan erikseen.
        val haku = kotlinx.coroutines.CoroutineScope(Dispatchers.IO).async { runCatching { call("GET", "/api/items/${enc(id)}/alkuteema?$q") }.getOrNull() }
        val js = kotlinx.coroutines.withTimeoutOrNull(1_500) { haku.await() }
        return js?.takeIf { it.optJSONObject("video") != null || it.optJSONObject("kortti") != null }
    }

    /**
     * TV beta.50 (ydin 1.5): toistettavan version kohtaukset: `laji` "luvut" (tiedoston luvut) tai "automaattinen"
     * (viiden minuutin välein, kun esikatselukuvia on) ja `kohtaukset` [{`alku` s, `nimi`?, `rooli`?}]. Ei kohtauksia,
     * vanha ydin tai virhe = null (ei kohtauspainiketta).
     */
    suspend fun kohtaukset(id: String, lahde: String?): JSONObject? = runCatching {
        val q = if (lahde.isNullOrEmpty()) "" else "?lahde=${enc(lahde)}"
        call("GET", "/api/items/${enc(id)}/kohtaukset$q")
    }.getOrNull()?.takeIf { (it.optJSONArray("kohtaukset")?.length() ?: 0) > 0 }

    /**
     * TV beta.51 (ydin 1.6): sarjan puuttuvat jaksot (Sonarr): `tuettu`, `puuttuvat` [{`kausi`, `jakso`, `nimi`, `esitetty`,
     * `tila`}], `tulossa`, `voiPyytaa`, `pyydetty`. Vanha ydin tai virhe = null.
     */
    suspend fun puuttuvat(id: String): JSONObject? =
        runCatching { call("GET", "/api/shows/${enc(id)}/puuttuvat") }.getOrNull()

    /** TV beta.51: pyydä puuttuvat jaksot (Sonarrin haku). 429 = jo pyydetty, haku käynnissä: sama lopputulos. */
    suspend fun pyydaPuuttuvat(id: String): Boolean = try {
        call("POST", "/api/shows/${enc(id)}/puuttuvat", JSONObject())
        true
    } catch (e: ApiException) {
        e.status == 429
    } catch (e: Exception) {
        false
    }

    /**
     * TV beta.50 (ydin 1.5): elokuvan tai sarjan lisämateriaalit: `kirjasto` (kirjaston kohteita, lisäksi `laji` ja
     * sarjoilla `kausi`) ja `youtube` [{`youtubeId`, `name`, `laji`, `kuva`}]. Vanha ydin tai virhe = null.
     */
    suspend fun lisamateriaalit(id: String): JSONObject? =
        runCatching { call("GET", "/api/items/${enc(id)}/lisamateriaalit") }.getOrNull()

    /**
     * TV beta.50: tiedosto tavuina omalta palvelimelta (esikatselukuva-arkki kohtausten kuviin). Muu palvelin, yli
     * `max` tavua tai virhe = null.
     */
    suspend fun tavut(osoite: String, max: Long = 8L shl 20): ByteArray? = withContext(Dispatchers.IO) {
        runCatching {
            val u = osoite.toHttpUrl()
            if (!omaPalvelin(u)) return@runCatching null
            http.newCall(Request.Builder().url(u).header("User-Agent", ua).build()).execute().use { res ->
                val b = res.body
                if (!res.isSuccessful || b == null || b.contentLength() > max) return@use null
                b.bytes().takeIf { it.size <= max }
            }
        }.getOrNull()
    }

    suspend fun next(id: String): JSONObject? = call("GET", "/api/items/${enc(id)}/next")!!.optJSONObject("next")

    /**
     * beta.33: profiilin soitinasetukset (Asetukset → Mediasoitin): tekstityksen koko, tausta ja väri,
     * seuraava jakso. Vanhempi ydin (404) tai virhe = null, jolloin käytetään oletuksia.
     */
    suspend fun soitin(etatoisto: String? = null): JSONObject? =
        // TV beta.48 (ydin beta.58): etätoistossa lähettäjän soitinasetukset (tekstitys, ohitukset). Vanha ydin → 403 → oletukset.
        runCatching { call("GET", "/api/me/soitin", null, etaOtsake(etatoisto)) }.getOrNull()

    /** beta.17: Oma lista (profiilin Jellyfin-suosikki). Palauttaa uuden tilan. */
    suspend fun favorite(id: String, on: Boolean): Boolean =
        call(if (on) "POST" else "DELETE", "/api/items/${enc(id)}/favorite")!!.optJSONObject("userData")?.optBoolean("favorite", on) ?: on
    /** TV beta.49 (ydin 1.4): oma arvio -1, 1 tai 2; null poistaa. Kohteen tunniste rungossa (ei pyyntölokiin). */
    suspend fun arvio(id: String, arvo: Int?) {
        call("PUT", "/api/me/arvio", JSONObject().put("itemId", id).put("arvo", arvo ?: JSONObject.NULL))
    }
    /** beta.18: YouTube-trailerin tunniste tai null (ei lapsiprofiileille, ydin päättää). */
    suspend fun trailer(id: String): String? =
        call("GET", "/api/items/${enc(id)}/trailer")!!.optJSONObject("trailer")?.optString("youtubeId")
            ?.takeIf { t -> t.length == 11 && t.all { it.isLetterOrDigit() || it == '-' || it == '_' } }
    suspend fun search(q: String): JSONArray = call("GET", "/api/search?q=${enc(q)}")!!.optJSONArray("items") ?: JSONArray()

    // ---------------------------------------------------------------- toisto

    /**
     * Toiston aloitus. `etatoisto` (beta.21): puhelimesta pyydetty toisto pyytäjän profiililla; tunniste
     * kelpaa vain tähän kohteeseen ja vain tämän television laitetunnisteen kanssa.
     */
    suspend fun startPlayback(
        id: String,
        startTicks: Long,
        subtitleIndex: Int? = null,
        audioIndex: Int? = null,
        etatoisto: String? = null,
        quality: String? = null,
        raidatPalvelimella: Boolean = false,
        muunna: Boolean = false,
        aaniValittu: Boolean = false,
    ): JSONObject {
        // `muunna`: vain se, minkä jokainen televisio toistaa (H.264 ja AAC, HLS), kuten selaimen toinen yritys.
        val kyvyt = if (muunna) JSONObject().put("hlsNative", true) else caps(!raidatPalvelimella)
        val b = JSONObject().put("caps", kyvyt).put("startTicks", startTicks)
        // Laadun lasku hitaalla yhteydellä; null = palvelimen automaattinen.
        if (quality != null) b.put("quality", quality)
        if (subtitleIndex != null) b.put("subtitleIndex", subtitleIndex)
        if (audioIndex != null) b.put("audioIndex", audioIndex)
        // Katsojan itse valitsema ääniraita: palvelin muistaa sen sarjalle, kuten selaimessa.
        if (audioIndex != null && aaniValittu) b.put("audioChosen", true)
        return call("POST", "/api/playback/${enc(id)}", b, etaOtsake(etatoisto))!!
    }

    private fun etaOtsake(etatoisto: String?): Map<String, String> =
        if (etatoisto != null) mapOf(ETATOISTO_OTSAKE to etatoisto) else emptyMap()

    suspend fun report(event: String, itemId: String, pb: JSONObject, positionTicks: Long, paused: Boolean, etatoisto: String? = null, jatkuu: Boolean = false, laatuLaski: JSONObject? = null) {
        val b = JSONObject()
            .put("event", event)
            .put("itemId", itemId)
            .put("mediaSourceId", pb.optString("mediaSourceId"))
            .put("playSessionId", pb.optString("playSessionId"))
            .put("playMethod", pb.optString("playMethod"))
            .put("positionTicks", positionTicks)
            .put("isPaused", paused)
        // TV beta.52 (ydin 1.7): etätoiston stop, jonka jälkeen sama kohde alkaa heti uudelleen (raidan vaihto).
        if (jatkuu) b.put("jatkuu", true)
        // 0.44.0: laadun lasku ytimen lokiin.
        if (laatuLaski != null) b.put("laatuLaski", laatuLaski)
        runCatching { call("POST", "/api/playback/report", b, etaOtsake(etatoisto)) }
    }

    // ---------------------------------------------------------------- etätoisto (beta.21)

    /**
     * Seuraava komento puhelimelta: ydin vastaa heti, kun komento tulee, tai tyhjällä (null)
     * odotuksen jälkeen. Kysely pitää television näkyvissä puhelimen Toista telkkarissa -listalla.
     */
    /** TV beta.46 (ydin beta.55): vastaus lupakyselyyn (`kerran`, `aina` tai `hylkaa`). */
    suspend fun lupa(id: String, vastaus: String) {
        call("POST", "/api/laite/lupa", JSONObject().put("id", id).put("vastaus", vastaus))
    }

    suspend fun komennot(odota: Int = 25): JSONObject? {
        // TV beta.52 (ydin 1.7): ohjaus=1 = sovellus osaa kaukosäätimen komennot (tauko, kelaus, tekstitys, ääniraita).
        // Tunniste talteen: televisio voidaan liittää uudelleen pitkän kyselyn aikana, ja 401 koskee vain kysyjän tunnistetta.
        val t = token ?: return null
        val req = Request.Builder().url("$base/api/laite/komennot?odota=$odota&ohjaus=1")
            .header("Accept", "application/json").header("User-Agent", ua).header("Authorization", "Bearer $t").get().build()
        // beta.23: kysely katkaistaan heti, kun Media lähtee ruudulta (korutiini perutaan).
        val res = komentoHttp.newCall(req).odota()
        try {
            return withContext(Dispatchers.IO) { lueKomento(res, t) }
        } finally {
            res.close()
        }
    }

    private fun lueKomento(res: Response, t: String): JSONObject? {
        if (res.code == 204) return null
        val text = res.body?.string().orEmpty()
        val js = if (text.isNotBlank()) runCatching { JSONObject(text) }.getOrNull() else null
        if (!res.isSuccessful) {
            if (res.code == 401) tunnisteHylatty(t)
            throw ApiException(res.code, js?.optString("error").orEmpty().ifEmpty { "error" }, js)
        }
        return js?.optJSONObject("komento")
    }

    /**
     * beta.23: Media lähti ruudulta (Home, television sammutus). Televisio poistuu puhelimen
     * listalta heti eikä vasta noin minuutin kuluttua. Ei odoteta vastausta; vanha ydin (405) ohitetaan.
     */
    fun poistuRuudulta() {
        // TV beta.44: kioskissa ei komentokanavaa (ydin sallii kioskille vain suoran TV:n).
        if (token == null || (kioski && !vieras)) return
        val req = Request.Builder().url("$base/api/laite/komennot").header("User-Agent", ua).delete().build()
        komentoHttp.newCall(req).enqueue(object : Callback {
            override fun onFailure(call: Call, e: IOException) = Unit
            override fun onResponse(call: Call, response: Response) = response.close()
        })
    }

    private suspend fun Call.odota(): Response = suspendCancellableCoroutine { c ->
        c.invokeOnCancellation { runCatching { cancel() } }
        enqueue(object : Callback {
            override fun onFailure(call: Call, e: IOException) {
                if (c.isActive) c.resumeWithException(e)
            }

            override fun onResponse(call: Call, response: Response) {
                c.resume(response) { _, vastaus, _ -> vastaus.close() }
            }
        })
    }

    // ---------------------------------------------------------------- päivitys (beta.23)

    /**
     * Onko tälle televisiolle uudempaa versiota (ydin beta.25). `null`: vanha ydin tai jakelu ei
     * käytössä (404) – ei virhe.
     */
    /** 0.31.0: palvelimen versio ja muutokset sovelluksen version jälkeen (päivitysilmoitus). Ei vaadi istuntoa. */
    suspend fun julkaisutiedot(alkaen: String): JSONObject? = try {
        call("GET", "/api/julkaisutiedot?alkaen=" + java.net.URLEncoder.encode(alkaen, "UTF-8"))
    } catch (e: ApiException) {
        if (e.status == 404) null else throw e
    }

    suspend fun paivitys(versio: Long): JSONObject? = try {
        call("GET", "/api/laite/paivitys?versio=$versio")
    } catch (e: ApiException) {
        if (e.status == 404) null else throw e
    }

    /** Asennustiedosto talteen; SHA-256 ja koko tarkistetaan ennen kuin tiedostoon luotetaan. */
    suspend fun lataaPaivitys(osoite: String, kohde: File, sha256: String, koko: Long) = withContext(Dispatchers.IO) {
        require(osoite.startsWith("/api/")) { "osoite" }
        val req = Request.Builder().url(base + osoite).header("User-Agent", ua).get().build()
        http.newCall(req).execute().use { res ->
            if (!res.isSuccessful) throw ApiException(res.code, "lataus", null)
            val otsake = res.header("x-media-tv-sha256")?.lowercase()
            if (otsake != null && otsake != sha256) throw IllegalStateException("tiiviste muuttui")
            val md = MessageDigest.getInstance("SHA-256")
            var n = 0L
            res.body!!.byteStream().use { input ->
                kohde.outputStream().use { out ->
                    val buf = ByteArray(1 shl 16)
                    while (true) {
                        val r = input.read(buf)
                        if (r < 0) break
                        n += r
                        if (n > koko) throw IllegalStateException("liian suuri")
                        md.update(buf, 0, r)
                        out.write(buf, 0, r)
                    }
                    out.fd.sync()
                }
            }
            val laskettu = md.digest().joinToString("") { "%02x".format(it) }
            if (n != koko || laskettu != sha256) {
                kohde.delete()
                throw IllegalStateException("tiiviste tai koko ei täsmää")
            }
        }
    }

    // ---------------------------------------------------------------- suora TV (beta.19)

    /** Saako profiili katsoa suoraa TV:tä (ydin: aikuiset oletuksena, lapset vain erikseen sallittuna). */
    suspend fun liveEnabled(): Boolean = call("GET", "/api/livetv/status")?.optBoolean("enabled") ?: false

    /** Kanavat numerojärjestyksessä nykyisine ja tulevine ohjelmineen. */
    suspend fun liveChannels(): JSONArray = call("GET", "/api/livetv/channels")?.optJSONArray("channels") ?: JSONArray()

    /**
     * beta.31: kanavalista ja yksityisten kanavien tila (`privateChannels`: available = tilillä
     * on yksityinen PIN, unlocked = auki tällä televisiolla, until = lukittuu).
     */
    suspend fun liveChannelList(): JSONObject = call("GET", "/api/livetv/channels") ?: JSONObject()

    /** beta.31: avaa yksityiset kanavat tällä televisiolla ja profiililla (yksityinen PIN). */
    suspend fun unlockPrivate(pin: String): JSONObject =
        call("POST", "/api/livetv/omat/yksityisyys/avaa", JSONObject().put("pin", pin))!!

    /** beta.31: lukitse yksityiset kanavat tällä televisiolla. */
    suspend fun lockPrivate() {
        runCatching { call("POST", "/api/livetv/omat/yksityisyys/lukitse") }
    }

    /**
     * beta.22: ohjelmaopas aikaikkunalle (`start` ISO 8601, enintään 24 tuntia): kanavat ja
     * ohjelmat. Ydin rajaa ikärajat ja piilottaa varakanavat.
     */
    suspend fun liveGuide(start: String, hours: Int): JSONObject =
        call("GET", "/api/livetv/guide?start=${enc(start)}&hours=$hours")!!

    /** Kanavan toisto: Ylen nettilähetys läpivientinä tai antennikanava Jellyfinin muuntamana. */
    suspend fun livePlay(channelId: String): JSONObject =
        call("POST", "/api/livetv/play/${enc(channelId)}", JSONObject().put("caps", caps()))!!

    /** Katselu loppui: Jellyfinin avaama lähetys suljetaan heti, jotta viritin vapautuu. */
    suspend fun liveStop(pb: JSONObject) {
        if (pb.optString("mode") != "jellyfin") return
        val b = JSONObject()
        pb.optString("liveStreamId").takeIf { it.isNotEmpty() && it != "null" }?.let { b.put("liveStreamId", it) }
        pb.optString("playSessionId").takeIf { it.isNotEmpty() && it != "null" }?.let { b.put("playSessionId", it) }
        runCatching { call("POST", "/api/livetv/stop", b) }
    }

    // ---------------------------------------------------------------- tallenteet (0.44.0)

    /** Saako profiili ajastaa ja poistaa tallennuksia (ydin: aikuisten profiilit). */
    suspend fun liveCanManage(): Boolean = call("GET", "/api/livetv/status")?.optBoolean("canManage") ?: false

    /** Tallenteet uusimmasta alkaen: `items` ja `canDelete`. */
    suspend fun recordings(): JSONObject = call("GET", "/api/livetv/recordings") ?: JSONObject()

    suspend fun deleteRecording(id: String) {
        call("DELETE", "/api/livetv/recordings/${enc(id)}")
    }

    /** Ajastetut tallennukset: `timers` ja `seriesTimers`. */
    suspend fun timers(): JSONObject = call("GET", "/api/livetv/timers") ?: JSONObject()

    /** Ajastaa ohjelman tallennuksen. Oman kanavan ohjelma tarvitsee myös kanavan tunnisteen. */
    suspend fun createTimer(programId: String, channelId: String): JSONObject =
        call("POST", "/api/livetv/timers", JSONObject().put("programId", programId).put("channelId", channelId)) ?: JSONObject()

    suspend fun deleteTimer(id: String) {
        call("DELETE", "/api/livetv/timers/${enc(id)}")
    }

    // ---------------------------------------------------------------- vikailmoitus (beta.13)

    /**
     * Vikailmoitus: valinta (koodi, ks. ytimen `CATEGORIES`), vapaaehtoinen teksti ja tekniset
     * tiedot. Palvelin lisää teknisiin tietoihin oman tilannekuvansa (kuorma, Jellyfinin muunnos).
     */
    suspend fun reportBug(category: String, message: String?, page: String, itemId: String?, context: JSONObject?): JSONObject {
        val b = JSONObject().put("category", category).put("page", page)
        if (!message.isNullOrBlank()) b.put("message", message)
        if (itemId != null) b.put("itemId", itemId)
        if (context != null) b.put("context", context)
        return call("POST", "/api/ilmoitukset", b)!!
    }

    private fun enc(s: String) = URLEncoder.encode(s, "UTF-8")

    companion object {
        /** Etätoiston rajattu tunniste (beta.21). */
        const val ETATOISTO_OTSAKE = "X-Media-Etatoisto"

        /** Mitä tämä laite toistaa sellaisenaan (ytimen `Caps`). ExoPlayer hoitaa mkv/webm. */
        fun caps(raidat: Boolean = true): JSONObject {
            val types = MediaCodecList(MediaCodecList.REGULAR_CODECS).codecInfos
                .filter { !it.isEncoder }
                .flatMap { it.supportedTypes.asList() }
                .map { it.lowercase() }
                .toSet()
            return JSONObject()
                .put("hevc", "video/hevc" in types)
                .put("av1", "video/av01" in types)
                .put("vp9", "video/x-vnd.on2.vp9" in types)
                .put("mkv", true)
                .put("webm", true)
                .put("ac3", "audio/ac3" in types)
                .put("eac3", "audio/eac3" in types)
                .put("opus", true)
                .put("flac", true)
                .put("hlsNative", true)
                // 0.44.0: suorassa toistossa Media3 näyttää tiedoston omat kuvatekstitykset (PGS, VobSub, DVB) ja vaihtaa ääniraitaa.
                .put("kuvatekstit", raidat)
                .put("aaniraidat", raidat)
        }
    }
}

/** Käyttäjän kirjoittama osoite muotoon https://isäntä[:portti][/polku]; null, jos ei kelpaa. */
fun normalisoiPalvelin(syote: String): String? {
    val s = syote.trim().trimEnd('/')
    if (s.isEmpty() || s.any { it.isWhitespace() }) return null
    val url = (if (s.contains("://")) s else "https://$s").toHttpUrlOrNull() ?: return null
    if (url.scheme != "https" || url.host.isEmpty() || url.query != null || url.fragment != null) return null
    if (url.username.isNotEmpty() || url.password.isNotEmpty()) return null
    return url.toString().trimEnd('/')
}
