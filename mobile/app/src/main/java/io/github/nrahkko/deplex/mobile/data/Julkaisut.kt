package io.github.nrahkko.deplex.mobile.data

import org.json.JSONObject
import java.io.File
import java.net.HttpURLConnection
import java.net.URL
import java.security.MessageDigest

/** Yksi julkaisu päivitysilmoituksen "Mitä uutta" -listaan (`GET /api/julkaisutiedot`). */
data class Julkaisu(
    val versio: String,
    val paiva: String,
    val yhteenveto: String,
    val varoitukset: List<String>,
    /** Osio (added, changed, fixed, removed, security, deprecated) ja sen kohdat, tärkein ensin. */
    val osiot: List<Pair<String, List<String>>>,
)

/**
 * 0.31.0: päivitys palvelimen versioon GitHub-julkaisusta, kun palvelimen oma jakelu ei tarjoa pakettia.
 *
 * Palvelin kertoo versionsa ja muutokset (`/api/julkaisutiedot`). Paketti ja `SHA256SUMS` haetaan julkaisusta
 * ilman laitetunnistetta (oma yhteys, ei Authorization-otsaketta). Tiiviste, koko, paketin nimi ja versio
 * tarkistetaan ennen asennusta, ja Android vaatii lisäksi saman allekirjoitusavaimen. Ei koskaan vanhempaan.
 */
object Julkaisut {
    private const val JUURI = "https://github.com/nrahkko/deplex/releases/download"
    private val JARJESTYS = listOf("removed", "security", "changed", "added", "fixed", "deprecated")
    private val SEMVER = Regex("""^(\d{1,3})\.(\d{1,3})\.(\d{1,3})$""")

    /** Sama kaava kuin build.gradle.kts:ssä; null, jos versio ei ole julkaisuversio (kehitysrakennus). */
    fun koodi(versio: String): Long? =
        SEMVER.matchEntire(versio)?.destructured?.let { (a, b, c) -> a.toLong() * 1_000_000 + b.toLong() * 1_000 + c.toLong() }

    fun jasenna(js: JSONObject, kieli: String): List<Julkaisu> {
        val lista = js.optJSONArray("julkaisut") ?: return emptyList()
        fun kaannos(x: Any?): String = when (x) {
            is String -> x
            is JSONObject -> x.optString(if (kieli == "fi" || kieli == "se") "fi" else "en").ifEmpty { x.optString("en") }
            else -> ""
        }
        return (0 until lista.length()).mapNotNull { i ->
            val j = lista.optJSONObject(i) ?: return@mapNotNull null
            val var_ = j.optJSONArray("varoitukset")
            val os = j.optJSONObject("osiot")
            Julkaisu(
                versio = j.optString("versio"),
                paiva = j.optString("paiva"),
                yhteenveto = kaannos(j.opt("yhteenveto")),
                varoitukset = (0 until (var_?.length() ?: 0)).map { kaannos(var_!!.opt(it)) }.filter { it.isNotEmpty() },
                osiot = JARJESTYS.mapNotNull { o ->
                    val k = os?.optJSONArray(o) ?: return@mapNotNull null
                    val kohdat = (0 until k.length()).map { k.optString(it) }.filter { it.isNotEmpty() }
                    if (kohdat.isEmpty()) null else o to kohdat
                },
            )
        }
    }

    private fun avaa(osoite: String): HttpURLConnection {
        val c = URL(osoite).openConnection() as HttpURLConnection
        c.instanceFollowRedirects = true // GitHub ohjaa tiedostot CDN:ään (https → https)
        c.connectTimeout = 20_000
        c.readTimeout = 60_000
        c.setRequestProperty("User-Agent", "Deplex-Android")
        return c
    }

    /** Paketin tiiviste julkaisun SHA256SUMS-tiedostosta. */
    fun tiiviste(versio: String, nimi: String): String {
        require(SEMVER.matches(versio)) { "versio" }
        val c = avaa("$JUURI/v$versio/SHA256SUMS")
        try {
            if (c.responseCode != 200) throw IllegalStateException("SHA256SUMS ${c.responseCode}")
            val teksti = c.inputStream.use { String(it.readNBytesCompat(256 * 1024)) }
            for (rivi in teksti.lines()) {
                val osat = rivi.trim().split(Regex("\\s+"))
                if (osat.size == 2 && osat[1].removePrefix("*") == nimi && osat[0].length == 64) return osat[0].lowercase()
            }
            throw IllegalStateException("$nimi puuttuu SHA256SUMS-tiedostosta")
        } finally {
            c.disconnect()
        }
    }

    /** Lataa paketin `kohde`-tiedostoon ja tarkistaa tiivisteen; virheessä tiedosto poistetaan. */
    fun lataa(versio: String, nimi: String, kohde: File, sha256: String, enintaan: Long) {
        require(SEMVER.matches(versio)) { "versio" }
        val c = avaa("$JUURI/v$versio/$nimi")
        try {
            if (c.responseCode != 200) throw IllegalStateException("lataus ${c.responseCode}")
            val md = MessageDigest.getInstance("SHA-256")
            var n = 0L
            c.inputStream.use { input ->
                kohde.outputStream().use { out ->
                    val buf = ByteArray(1 shl 16)
                    while (true) {
                        val r = input.read(buf)
                        if (r < 0) break
                        n += r
                        if (n > enintaan) throw IllegalStateException("liian suuri")
                        md.update(buf, 0, r)
                        out.write(buf, 0, r)
                    }
                    out.fd.sync()
                }
            }
            val laskettu = md.digest().joinToString("") { "%02x".format(it) }
            if (laskettu != sha256) throw IllegalStateException("tiiviste ei täsmää")
        } catch (e: Exception) {
            kohde.delete()
            throw e
        } finally {
            c.disconnect()
        }
    }

    private fun java.io.InputStream.readNBytesCompat(max: Int): ByteArray {
        val out = java.io.ByteArrayOutputStream()
        val buf = ByteArray(8192)
        while (out.size() < max) {
            val r = read(buf, 0, minOf(buf.size, max - out.size()))
            if (r < 0) break
            out.write(buf, 0, r)
        }
        return out.toByteArray()
    }
}
