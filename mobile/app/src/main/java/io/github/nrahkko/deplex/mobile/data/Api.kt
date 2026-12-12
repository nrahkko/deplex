package io.github.nrahkko.deplex.mobile.data

import android.media.MediaCodecList
import android.os.Build
import io.github.nrahkko.deplex.mobile.BuildConfig
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import okhttp3.HttpUrl
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import okhttp3.Interceptor
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.io.IOException
import java.net.URLEncoder
import java.util.concurrent.TimeUnit

/** Virhe rajapinnasta: tila ja ytimen `error`-koodi. */
class ApiException(val status: Int, val code: String, val body: JSONObject?) : Exception("$status $code")

/**
 * Ytimen rajapinta (sama kuin TV-sovelluksella): pyynnöt kulkevat palvelimen ytimen kautta
 * laitetunnisteella (`Authorization: Bearer`). Jellyfiniin sovellus ei puhu suoraan.
 */
class Api(private val store: TokenStore) {
    /** Osoite kiinnitetty rakennuksessa (`-PdeplexUrl=`); muuten sovellus kysyy sen (julkinen versio). */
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
        } catch (e: IllegalArgumentException) {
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

    /** Palvelinosoitteen kokeilu: ei tunnistetta, ei uudelleenohjauksia. */
    private val koeHttp: OkHttpClient = OkHttpClient.Builder()
        .connectTimeout(10, TimeUnit.SECONDS)
        .readTimeout(10, TimeUnit.SECONDS)
        .followRedirects(false)
        .followSslRedirects(false)
        .build()

    @Volatile
    var token: String? = store.load()?.token
        private set

    /** Palvelin ei enää tunne tunnistetta (laite poistettu tai vanhentunut). */
    var onUnauthorized: (() -> Unit)? = null

    /** Profiili on lukittunut: takaisin profiilivalintaan. */
    var onProfileLost: (() -> Unit)? = null

    private val baseUrl: HttpUrl? get() = base.toHttpUrlOrNull()

    /** Tunniste vain omalle palvelimelle (skeema, palvelin ja portti; ei merkkijonon alkua). */
    private fun omaPalvelin(url: HttpUrl): Boolean =
        baseUrl?.let { b -> url.scheme == b.scheme && url.host.equals(b.host, ignoreCase = true) && url.port == b.port } ?: false

    private val tunniste = Interceptor { chain ->
        val req = chain.request()
        val t = token
        if (t != null && omaPalvelin(req.url)) chain.proceed(req.newBuilder().header("Authorization", "Bearer $t").build())
        else chain.proceed(req)
    }

    val http: OkHttpClient = OkHttpClient.Builder()
        .connectTimeout(10, TimeUnit.SECONDS)
        .readTimeout(30, TimeUnit.SECONDS)
        .addInterceptor(tunniste)
        .build()

    /** Lataukset ja toisto: muunnoksen käynnistyminen voi kestää, joten pitempi lukuaika. */
    val httpPitka: OkHttpClient = http.newBuilder().readTimeout(120, TimeUnit.SECONDS).build()

    private val main = android.os.Handler(android.os.Looper.getMainLooper())
    private val ua = "MediaMobiili/${BuildConfig.VERSION_NAME} (Android ${Build.VERSION.RELEASE}; ${Build.MODEL})"

    fun url(path: String?): String? = when {
        path.isNullOrEmpty() -> null
        path.startsWith("http") -> path
        else -> base + path
    }

    private suspend fun call(method: String, path: String, body: JSONObject? = null, pitka: Boolean = false): JSONObject? =
        withContext(Dispatchers.IO) {
            val b = Request.Builder().url(base + path).header("Accept", "application/json").header("User-Agent", ua)
            val rb = body?.toString()?.toRequestBody("application/json".toMediaType())
            when (method) {
                "GET" -> b.get()
                "DELETE" -> b.delete(rb)
                else -> b.method(method, rb ?: "{}".toRequestBody("application/json".toMediaType()))
            }
            (if (pitka) httpPitka else http).newCall(b.build()).execute().use { res ->
                val text = res.body?.string().orEmpty()
                val js = if (text.isNotBlank()) runCatching { JSONObject(text) }.getOrNull() else null
                if (!res.isSuccessful && res.code != 202) {
                    val code = js?.optString("error").orEmpty().ifEmpty { "error" }
                    Diagnostiikka.kirjaa("api", "$method ${path.substringBefore('?')} → ${res.code} $code")
                    if (res.code == 401 && token != null) {
                        logoutLocal()
                        main.post { onUnauthorized?.invoke() }
                    }
                    if (res.code == 409 && code == "profile_required") main.post { onProfileLost?.invoke() }
                    throw ApiException(res.code, code, js)
                }
                js ?: JSONObject().put("_status", res.code)
            }
        }

    // ------------------------------------------------------------ pariliitos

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
            val saved = TokenStore.Saved(js.getString("token"), js.getString("deviceId"), js.optString("name"))
            store.save(saved)
            token = saved.token
            PollResult.Paired(saved.name)
        } else PollResult.Waiting
    } catch (e: ApiException) {
        if (e.status == 403) PollResult.Rejected else PollResult.Expired
    }

    fun paired(): Boolean = token != null
    fun deviceName(): String = store.load()?.name.orEmpty()

    suspend fun logout() {
        val id = store.load()?.deviceId
        if (id != null) runCatching { call("DELETE", "/api/laitteet/$id") }
        logoutLocal()
    }

    private fun logoutLocal() {
        store.clear()
        token = null
    }

    // ------------------------------------------------------------ profiilit

    suspend fun me(): JSONObject = call("GET", "/api/me")!!
    suspend fun profiles(): JSONArray = call("GET", "/api/profiles")!!.getJSONArray("profiles")

    suspend fun selectProfile(id: String, pin: String?): JSONObject {
        val b = JSONObject().put("profileId", id)
        if (pin != null) b.put("pin", pin)
        return call("POST", "/api/session/profile", b)!!
    }

    /** 0.23.0: kertakäyttöinen koodi, jolla WebView avaa selainistunnon tälle tilille ja profiilille. */
    suspend fun verkkoistunto(): String = call("POST", "/api/laite/verkkoistunto", JSONObject())!!.getString("koodi")

    suspend fun leaveProfile() {
        runCatching { call("DELETE", "/api/session/profile") }
    }

    // ------------------------------------------------------------ sisältö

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

    suspend fun item(id: String): JSONObject = call("GET", "/api/items/${enc(id)}")!!
    suspend fun seasons(seriesId: String): JSONArray = call("GET", "/api/shows/${enc(seriesId)}/seasons")!!.getJSONArray("items")
    suspend fun episodes(seriesId: String, seasonId: String): JSONArray =
        call("GET", "/api/shows/${enc(seriesId)}/episodes?seasonId=${enc(seasonId)}")!!.getJSONArray("items")

    suspend fun next(id: String): JSONObject? = call("GET", "/api/items/${enc(id)}/next")!!.optJSONObject("next")
    suspend fun soitin(): JSONObject? = runCatching { call("GET", "/api/me/soitin") }.getOrNull()

    suspend fun favorite(id: String, on: Boolean): Boolean =
        call(if (on) "POST" else "DELETE", "/api/items/${enc(id)}/favorite")!!.optJSONObject("userData")?.optBoolean("favorite", on) ?: on

    suspend fun search(q: String): JSONArray = call("GET", "/api/search?q=${enc(q)}")!!.optJSONArray("items") ?: JSONArray()

    // ------------------------------------------------------------ palvelut, toiveet, trailerit (alpha.6)

    /**
     * Kodin muut palvelut (kuvat, pilvi, tekoäly, pelit). Ydin päättää, mitkä profiili näkee.
     * Puhelin vain avaa linkin: jokainen palvelu kirjautuu itse (päätös 10.11.2026, vaihtoehto A).
     */
    data class Palvelu(val id: String, val nimi: String, val url: String, val tavoitettavissa: Boolean, val poissaViesti: String?)

    suspend fun palvelut(): List<Palvelu> {
        val l = call("GET", "/api/modules")!!.optJSONArray("modules") ?: JSONArray()
        return (0 until l.length()).map { l.getJSONObject(it) }
            .filter { it.optBoolean("available", true) && it.optString("url").startsWith("https://") }
            .map { m ->
                Palvelu(
                    id = m.optString("id"),
                    nimi = m.optString("label"),
                    url = m.optString("url"),
                    tavoitettavissa = m.optBoolean("reachable", true),
                    poissaViesti = m.optString("awayMessage").takeIf { it.isNotBlank() && it != "null" },
                )
            }
    }

    /** YouTube-trailerin tunniste tai null (lapsiprofiileille ei trailereita). */
    suspend fun traileri(id: String): String? =
        call("GET", "/api/items/${enc(id)}/trailer")!!.optJSONObject("trailer")?.optString("youtubeId")?.takeIf { it.isNotBlank() }

    /** Katsottu / ei katsottu; palauttaa uuden tilan. */
    suspend fun katsottu(id: String, on: Boolean): Boolean =
        call(if (on) "POST" else "DELETE", "/api/items/${enc(id)}/played")!!.optJSONObject("userData")?.optBoolean("played", on) ?: on

    suspend fun toiveHaku(q: String): JSONArray = call("GET", "/api/toiveet/haku?q=${enc(q)}")!!.optJSONArray("results") ?: JSONArray()

    /** Toive Seerriin. Palauttaa Median tilan (`odottaa`, `hyvaksytty`, `kirjastossa`) tai `exists`. */
    suspend fun toivo(tyyppi: String, tmdbId: Int, nimi: String): String {
        val js = call("POST", "/api/toiveet", JSONObject().put("type", tyyppi).put("tmdbId", tmdbId).put("title", nimi))!!
        return js.optString("state").ifEmpty { js.optString("status") }
    }

    suspend fun omatToiveet(): JSONArray = call("GET", "/api/toiveet/omat")!!.optJSONArray("wishes") ?: JSONArray()
    suspend fun toiveIlmoitukset(): JSONArray = call("GET", "/api/toiveet/ilmoitukset")!!.optJSONArray("notices") ?: JSONArray()

    suspend fun kuittaaToiveet(ids: List<String>) {
        if (ids.isEmpty()) return
        call("POST", "/api/toiveet/ilmoitukset/kuittaa", JSONObject().put("ids", JSONArray(ids)))
    }

    // ------------------------------------------------------------ musiikki (alpha.6)

    suspend fun albumit(kirjasto: String?, alku: Int, maara: Int, jarjestys: String = "name", esittaja: String? = null): JSONObject {
        val q = buildString {
            append("/api/music/albums?start=").append(alku).append("&limit=").append(maara).append("&sort=").append(jarjestys)
            if (kirjasto != null) append("&parentId=").append(enc(kirjasto))
            if (esittaja != null) append("&artistId=").append(enc(esittaja))
        }
        return call("GET", q)!!
    }

    suspend fun esittajat(kirjasto: String?, alku: Int, maara: Int): JSONObject {
        val q = "/api/music/artists?start=$alku&limit=$maara" + (kirjasto?.let { "&parentId=${enc(it)}" } ?: "")
        return call("GET", q)!!
    }

    suspend fun albumi(id: String): JSONObject = call("GET", "/api/music/albums/${enc(id)}")!!
    suspend fun esittaja(id: String): JSONObject = call("GET", "/api/music/artists/${enc(id)}")!!

    suspend fun kappaleet(kirjasto: String? = null, esittaja: String? = null, sekoita: Boolean = false, maara: Int = 200): JSONArray {
        val q = buildString {
            append("/api/music/tracks?limit=").append(maara)
            if (kirjasto != null) append("&parentId=").append(enc(kirjasto))
            if (esittaja != null) append("&artistId=").append(enc(esittaja))
            if (sekoita) append("&shuffle=true")
        }
        return call("GET", q)!!.optJSONArray("items") ?: JSONArray()
    }

    // ------------------------------------------------------------ päivitys (alpha.5, ydin beta.57)

    /** Onko tälle puhelimelle uudempaa versiota. `null`: vanha ydin tai jakelu pois (404) – ei virhe. */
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
        httpPitka.newCall(req).execute().use { res ->
            if (!res.isSuccessful) throw ApiException(res.code, "lataus", null)
            val otsake = res.header("x-media-tv-sha256")?.lowercase()
            if (otsake != null && otsake != sha256) throw IllegalStateException("tiiviste muuttui")
            val md = java.security.MessageDigest.getInstance("SHA-256")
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

    // ------------------------------------------------------------ kioskitelevisioon kirjautuminen (alpha.5, ydin beta.57)

    /**
     * Television koodin tiedot. `kioskiHelpotus`: kioskitelevision koodin saa hyväksyä tästä puhelimesta
     * (sama verkko, profiili auki). Tavallista liittämistä puhelin ei voi hyväksyä.
     */
    data class TvKoodi(val nimi: String, val kioski: Boolean, val helpotus: Boolean, val vierasMin: Int?)

    suspend fun tvKoodi(koodi: String): TvKoodi {
        val js = call("GET", "/api/laite/pariliitos/${enc(koodi)}")!!
        return TvKoodi(
            nimi = js.optString("name"),
            kioski = js.optBoolean("kioski"),
            helpotus = js.optBoolean("kioskiHelpotus"),
            vierasMin = if (js.isNull("vierasIdleMinutes")) null else js.optInt("vierasIdleMinutes"),
        )
    }

    suspend fun ratkaiseTvKoodi(koodi: String, hyvaksy: Boolean) {
        call("POST", "/api/laite/hyvaksy", JSONObject().put("code", koodi).put("approve", hyvaksy))
    }

    // ------------------------------------------------------------ telkkari (alpha.4, ydin beta.56)

    /**
     * Televisiot, joihin voi lähettää: Chromecastit (palvelin ohjaa) ja Media-televisiot, joissa Media on auki
     * samassa verkossa. `tvHint`: tilillä on Media-televisio, mutta se ei ole nyt näkyvissä.
     */
    /** `ohjaus`: kaukosäätimen sallitut toiminnot (ydin 1.7); null = kaikki (Chromecast). */
    data class Telkkari(val id: String, val nimi: String, val media: Boolean, val tavoitettavissa: Boolean, val toisto: JSONObject?, val ohjaus: Set<String>? = null) {
        fun voi(toiminto: String): Boolean = ohjaus == null || toiminto in ohjaus
    }
    data class Telkkarit(val laitteet: List<Telkkari>, val vihje: Boolean)

    private fun telkkari(d: JSONObject) = Telkkari(
        id = d.getString("id"),
        nimi = d.optString("name"),
        media = d.optString("kind") == "mediatv",
        tavoitettavissa = d.optBoolean("reachable", true),
        toisto = d.optJSONObject("session"),
        ohjaus = d.optJSONArray("controls")?.let { a -> (0 until a.length()).map { a.optString(it) }.toSet() },
    )

    suspend fun telkkarit(): Telkkarit {
        val js = call("GET", "/api/cast/devices")!!
        val l = js.optJSONArray("devices") ?: JSONArray()
        return Telkkarit((0 until l.length()).map { telkkari(l.getJSONObject(it)) }, js.optBoolean("tvHint"))
    }

    suspend fun telkkari(id: String): Telkkari = telkkari(call("GET", "/api/cast/${enc(id)}")!!)

    /** Toisto televisiossa. Media-televisiossa vastaus voi odottaa, kunnes televisiossa hyväksytään pyyntö. */
    suspend fun toistaTelkkarissa(id: String, itemId: String, startTicks: Long, audioIndex: Int? = null): JSONObject {
        val b = JSONObject().put("itemId", itemId).put("startTicks", startTicks)
        if (audioIndex != null) b.put("audioIndex", audioIndex)
        return call("POST", "/api/cast/${enc(id)}/play", b, pitka = true)!!
    }

    /** `stop`, `pause`, `play`, `seek` (arvo sekunteina), `subtitle` tai `audio` (raidan numero; ydin 1.7). */
    suspend fun ohjaaTelkkaria(id: String, action: String, value: Double? = null) {
        val b = JSONObject().put("action", action)
        if (value != null) b.put("value", value)
        call("POST", "/api/cast/${enc(id)}/control", b)
    }

    // ------------------------------------------------------------ toisto

    /**
     * Toiston aloitus. `quality`: null/auto, `original`, `1080p` tai `720p`. Ydin päättää kuvan
     * (suora tiedosto, uudelleenpaketointi tai muunnos) ja palauttaa allekirjoitetun osoitteen.
     */
    suspend fun startPlayback(id: String, startTicks: Long, subtitleIndex: Int? = null, audioIndex: Int? = null, quality: String? = null): JSONObject {
        val b = JSONObject().put("caps", caps()).put("startTicks", startTicks)
        if (subtitleIndex != null) b.put("subtitleIndex", subtitleIndex)
        if (audioIndex != null) b.put("audioIndex", audioIndex)
        if (quality != null && quality != "auto") b.put("quality", quality)
        return call("POST", "/api/playback/${enc(id)}", b)!!
    }

    suspend fun report(event: String, itemId: String, pb: JSONObject, positionTicks: Long, paused: Boolean) {
        val b = JSONObject()
            .put("event", event)
            .put("itemId", itemId)
            .put("mediaSourceId", pb.optString("mediaSourceId"))
            .put("playSessionId", pb.optString("playSessionId"))
            .put("playMethod", pb.optString("playMethod"))
            .put("positionTicks", positionTicks)
            .put("isPaused", paused)
        runCatching { call("POST", "/api/playback/report", b) }
    }

    // ------------------------------------------------------------ suora TV

    suspend fun liveEnabled(): Boolean = call("GET", "/api/livetv/status")?.optBoolean("enabled") ?: false
    suspend fun liveChannelList(): JSONObject = call("GET", "/api/livetv/channels") ?: JSONObject()
    suspend fun liveGuide(start: String, hours: Int): JSONObject = call("GET", "/api/livetv/guide?start=${enc(start)}&hours=$hours")!!
    suspend fun livePlay(channelId: String): JSONObject =
        call("POST", "/api/livetv/play/${enc(channelId)}", JSONObject().put("caps", caps()))!!

    suspend fun liveStop(pb: JSONObject) {
        if (pb.optString("mode") != "jellyfin") return
        val b = JSONObject()
        pb.optString("liveStreamId").takeIf { it.isNotEmpty() && it != "null" }?.let { b.put("liveStreamId", it) }
        pb.optString("playSessionId").takeIf { it.isNotEmpty() && it != "null" }?.let { b.put("playSessionId", it) }
        runCatching { call("POST", "/api/livetv/stop", b) }
    }

    /** Tiedoston lataus (tekstitys, juliste) omaan tiedostoon; Bearer lisätään omalle palvelimelle. */
    suspend fun lataaTiedosto(osoite: String, kohde: File): Boolean = withContext(Dispatchers.IO) {
        try {
            val req = Request.Builder().url(osoite).header("User-Agent", ua).get().build()
            http.newCall(req).execute().use { res ->
                if (!res.isSuccessful) return@withContext false
                kohde.parentFile?.mkdirs()
                res.body!!.byteStream().use { i -> kohde.outputStream().use { o -> i.copyTo(o) } }
                true
            }
        } catch (e: IOException) {
            false
        }
    }

    // ------------------------------------------------------------ alpha.3: TV-sovelluksen ominaisuudet

    /** Mainoskatkot, alkutunnukset ja lopputekstit (ydin beta.46): `[{kind, start, end}]` sekunteina. */
    suspend fun segmentit(id: String): List<JSONObject> = runCatching {
        val a = call("GET", "/api/items/${enc(id)}/segmentit")?.optJSONArray("segments") ?: JSONArray()
        (0 until a.length()).mapNotNull { a.optJSONObject(it) }
    }.getOrDefault(emptyList())

    /** Esikatselukuvien muoto toistettavalle versiolle (ydin beta.49) tai null. */
    suspend fun trickplay(id: String, lahde: String?): JSONObject? = runCatching {
        val q = if (lahde.isNullOrEmpty()) "" else "?lahde=${enc(lahde)}"
        call("GET", "/api/items/${enc(id)}/trickplay$q")?.optJSONObject("trickplay")
    }.getOrNull()

    /**
     * alpha.11 (ydin 1.5): toistettavan version kohtaukset: `laji` "luvut" (tiedoston luvut) tai "automaattinen"
     * (viiden minuutin välein, kun esikatselukuvia on) ja `kohtaukset` [{`alku` s, `nimi`?, `rooli`?}]. Ei kohtauksia,
     * vanha ydin tai virhe = null.
     */
    suspend fun kohtaukset(id: String, lahde: String?): JSONObject? = runCatching {
        val q = if (lahde.isNullOrEmpty()) "" else "?lahde=${enc(lahde)}"
        call("GET", "/api/items/${enc(id)}/kohtaukset$q")
    }.getOrNull()?.takeIf { (it.optJSONArray("kohtaukset")?.length() ?: 0) > 0 }

    /**
     * alpha.12 (ydin 1.6): sarjan puuttuvat jaksot (Sonarr): `tuettu`, `puuttuvat` [{`kausi`, `jakso`, `nimi`, `esitetty`,
     * `tila`}], `tulossa`, `voiPyytaa`, `pyydetty`. Vanha ydin tai virhe = null.
     */
    suspend fun puuttuvat(id: String): JSONObject? =
        runCatching { call("GET", "/api/shows/${enc(id)}/puuttuvat") }.getOrNull()

    /** alpha.12: pyydä puuttuvat jaksot (Sonarrin haku). 429 = jo pyydetty, haku käynnissä: sama lopputulos. */
    suspend fun pyydaPuuttuvat(id: String): Boolean = try {
        call("POST", "/api/shows/${enc(id)}/puuttuvat", JSONObject())
        true
    } catch (e: ApiException) {
        e.status == 429
    } catch (e: Exception) {
        false
    }

    /**
     * alpha.11 (ydin 1.5): elokuvan tai sarjan lisämateriaalit: `kirjasto` (kirjaston kohteita, lisäksi `laji` ja
     * sarjoilla `kausi`) ja `youtube` [{`youtubeId`, `name`, `laji`, `kuva`}]. Vanha ydin tai virhe = null.
     */
    suspend fun lisamateriaalit(id: String): JSONObject? =
        runCatching { call("GET", "/api/items/${enc(id)}/lisamateriaalit") }.getOrNull()

    /** alpha.11: tiedosto tavuina omalta palvelimelta (esikatselukuva-arkki kohtausten kuviin); muu tai virhe = null. */
    suspend fun tavut(osoite: String, max: Long = 8L shl 20): ByteArray? = withContext(Dispatchers.IO) {
        runCatching {
            val u = osoite.toHttpUrlOrNull() ?: return@runCatching null
            if (!omaPalvelin(u)) return@runCatching null
            http.newCall(Request.Builder().url(u).header("User-Agent", ua).build()).execute().use { res ->
                val b = res.body
                if (!res.isSuccessful || b == null || b.contentLength() > max) return@use null
                b.bytes().takeIf { it.size <= max }
            }
        }.getOrNull()
    }

    /** Yksityiset omat kanavat (ydin beta.31): avaus yksityisellä PIN-koodilla ja lukitus. */
    suspend fun unlockPrivate(pin: String): JSONObject =
        call("POST", "/api/livetv/omat/yksityisyys/avaa", JSONObject().put("pin", pin))!!

    suspend fun lockPrivate() {
        runCatching { call("POST", "/api/livetv/omat/yksityisyys/lukitse") }
    }

    /** Vikailmoitus (ydin beta.12): valinta, vapaaehtoinen teksti ja tekniset tiedot. */
    suspend fun reportBug(category: String, message: String?, page: String, itemId: String?, context: JSONObject?): JSONObject {
        val b = JSONObject().put("category", category).put("page", page)
        if (!message.isNullOrBlank()) b.put("message", message)
        if (itemId != null) b.put("itemId", itemId)
        if (context != null) b.put("context", context)
        return call("POST", "/api/ilmoitukset", b)!!
    }

    // ------------------------------------------------------------ uutuusilmoitukset (1.3)

    /** Taustakysely: kaikki profiilit, jotka ovat tilanneet uutuudet tähän puhelimeen (ei pidä istuntoa auki). */
    suspend fun uutuudet(): JSONObject = call("GET", "/api/laite/uutuudet")!!

    /** Profiilin valinnat ja tieto, onko tämä puhelin tilattu (`tamaLaite`). */
    suspend fun uutuusAsetukset(): JSONObject = call("GET", "/api/me/uutuudet")!!

    suspend fun uutuusAseta(asetukset: JSONObject): JSONObject = call("PUT", "/api/me/uutuudet", asetukset)!!

    suspend fun uutuusLaite(paalle: Boolean): JSONObject = call(if (paalle) "PUT" else "DELETE", "/api/me/uutuudet/laite")!!

    /** alpha.10 (ydin 1.4): oma arvio -1, 1 tai 2; null poistaa. Kohteen tunniste rungossa (ei pyyntölokiin). */
    suspend fun arvio(id: String, arvo: Int?) {
        call("PUT", "/api/me/arvio", JSONObject().put("itemId", id).put("arvo", arvo ?: JSONObject.NULL))
    }

    /** alpha.10 (ydin 1.4): suositukset ja yksityisyys (oma profiili; lapsen asetukset pääprofiili selaimessa). */
    suspend fun yksityisyys(): JSONObject = call("GET", "/api/me/yksityisyys")!!

    suspend fun asetaKeruu(pois: Boolean): JSONObject = call("PUT", "/api/me/yksityisyys", JSONObject().put("keruuPois", pois))!!

    suspend fun poistaKatseludata(arviot: Boolean, kohdat: Boolean): JSONObject =
        call("POST", "/api/me/yksityisyys/poista", JSONObject().put("arviot", arviot).put("katselukohdat", kohdat))!!

    /** Ilmoituksen kuva (oma palvelin, tunnisteella). Virhe = ei kuvaa. */
    suspend fun kuvaBitmap(polku: String, leveys: Int = 256): android.graphics.Bitmap? = withContext(Dispatchers.IO) {
        runCatching {
            val u = url(polku) ?: return@runCatching null
            val req = Request.Builder().url(u + (if ('?' in u) "&" else "?") + "w=$leveys").header("User-Agent", ua).get().build()
            http.newCall(req).execute().use { r ->
                if (!r.isSuccessful) null else r.body?.byteStream()?.use { android.graphics.BitmapFactory.decodeStream(it) }
            }
        }.getOrNull()
    }

    private fun enc(s: String) = URLEncoder.encode(s, "UTF-8")

    companion object {
        /** Mitä tämä laite toistaa sellaisenaan (ytimen `Caps`). */
        fun caps(): JSONObject {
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
        }
    }
}

/** Käyttäjän kirjoittama palvelinosoite → `https://palvelin[:portti][/polku]` tai null (Deplex, sama kuin TV:ssä). */
fun normalisoiPalvelin(syote: String): String? {
    val s = syote.trim().trimEnd('/')
    if (s.isEmpty() || s.any { it.isWhitespace() }) return null
    val url = (if (s.contains("://")) s else "https://$s").toHttpUrlOrNull() ?: return null
    if (url.scheme != "https" || url.host.isEmpty() || url.query != null || url.fragment != null) return null
    if (url.username.isNotEmpty() || url.password.isNotEmpty()) return null
    return url.toString().trimEnd('/')
}
