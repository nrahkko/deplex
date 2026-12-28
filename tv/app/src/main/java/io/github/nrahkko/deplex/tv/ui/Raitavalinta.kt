package io.github.nrahkko.deplex.tv.ui

import org.json.JSONObject

/**
 * 0.44.0 (päätös 11.12.2026, sama malli kuin ytimen web 1.16.4): ääni ja tekstitys sarjalle, kaudelle ja jaksolle.
 *
 * Sarjan ja kauden valinta on kieli, koska raitojen numerot vaihtelevat jaksoittain: toistoruutu hakee jakson
 * tiedot ja etsii saman kielen raidan. Kuvailutulkkaus ja kommenttiraita erotetaan ("fin:descriptive").
 * Tekstityksessä [EI_TEKSTIA] = ei tekstitystä. Jakson oma valinta on raidan indeksi (kuten elokuvalla).
 */
const val EI_TEKSTIA = "ei"

private fun kieli(l: String?): String? = l?.trim()?.lowercase()?.takeIf { it.isNotEmpty() && it != "und" }

/** Ääniraidan kieliavain ("fin", "fin:descriptive") tai null, jos kieltä ei ole. */
fun aaniAvain(a: JSONObject): String? {
    val k = kieli(a.str("language")) ?: return null
    val laji = a.str("kind")
    return if (laji == "descriptive" || laji == "commentary") "$k:$laji" else k
}

/** Ytimen `media`-yhteenvedon raidat (indeksillä). */
fun mediaRaidat(m: JSONObject?, laji: String): List<JSONObject> =
    m?.optJSONArray(laji)?.objects().orEmpty().filter { it.has("index") && !it.isNull("index") }

/** Äänen kielet valintaan: ensimmäinen raita kustakin kielestä ja lajista. */
fun aaniKielet(m: JSONObject?): List<Pair<String, JSONObject>> =
    mediaRaidat(m, "audio").mapNotNull { a -> aaniAvain(a)?.let { it to a } }.distinctBy { it.first }

/** Tekstitysten kielet valintaan; pakottamaton raita edustaa kieltä, jos niitä on molempia. */
fun tekstiKielet(m: JSONObject?): List<Pair<String, JSONObject>> {
    val raidat = mediaRaidat(m, "subtitles")
    return raidat.mapNotNull { kieli(it.str("language")) }.distinct().map { k ->
        k to (raidat.firstOrNull { kieli(it.str("language")) == k && !it.optBoolean("forced") }
            ?: raidat.first { kieli(it.str("language")) == k })
    }
}

/** Kielen ääniraita tästä jaksosta, tai null (ytimen oletus). */
fun ratkaiseAani(m: JSONObject?, avain: String?): Int? =
    avain?.let { a -> aaniKielet(m).firstOrNull { it.first == a.lowercase() }?.second?.optInt("index") }

/** Kielen tekstitys tästä jaksosta; [EI_TEKSTIA] → -1; puuttuva kieli → null (ytimen oletus). */
fun ratkaiseTeksti(m: JSONObject?, avain: String?): Int? = when (avain) {
    null -> null
    EI_TEKSTIA -> -1
    else -> tekstiKielet(m).firstOrNull { it.first == avain.lowercase() }?.second?.optInt("index")
}

/** Toistovastauksen raidoista kieliavaimet seuraavalle jaksolle (ääni, tekstitys). */
fun jatkoKielet(p: JSONObject, aani: Int?, teksti: Int?): Pair<String?, String?> {
    val a = aani?.let { i -> p.optJSONArray("audioTracks")?.objects().orEmpty().firstOrNull { it.optInt("index", -9) == i } }
    val t = when {
        teksti == null -> null
        teksti < 0 -> EI_TEKSTIA
        else -> p.optJSONArray("subtitles")?.objects().orEmpty().firstOrNull { it.optInt("index", -9) == teksti }?.str("language")?.let(::kieli)
    }
    return a?.let(::aaniAvain) to t
}
