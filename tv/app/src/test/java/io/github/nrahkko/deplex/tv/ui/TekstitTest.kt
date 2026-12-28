package io.github.nrahkko.deplex.tv.ui

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** Puuttuva käännös näkyisi suomeksi, ja väärän pituinen luettelo kaataisi kirjaston. */
class TekstitTest {
    private val fi = TekstitFi()
    private val muut = mapOf("en" to TekstitEn, "sv" to TekstitSv, "nb" to TekstitNb, "de" to TekstitDe, "zh" to TekstitZh)

    /** Samat kaikilla tai osalla kielistä: nimet, merkit ja lainasanat. */
    private val samatkin = setOf("getOk", "getYoutube", "getSovellus", "getKloKuvio", "getPaivaKloKuvio")

    private fun tekstit(t: TekstitFi): Map<String, String> = TekstitFi::class.java.methods
        .filter { it.parameterCount == 0 && it.returnType == String::class.java && it.name.startsWith("get") }
        .associate { it.name to it.invoke(t) as String }

    @Test fun jokainenTekstiOnKaannetty() {
        val pohja = tekstit(fi)
        assertTrue(pohja.size > 150)
        val puuttuu = muut.flatMap { (k, t) -> tekstit(t).filter { (n, v) -> v == pohja[n] && n !in samatkin }.map { "$k ${it.key}: ${it.value}" } }
        assertEquals(emptyList<String>(), puuttuu)
    }

    @Test fun kirjastonLuettelotOvatSamanpituiset() {
        for (t in muut.values + fi + TekstitSe) {
            assertEquals(KATEGORIAT.size, t.kategoriat.split('|').size)
            assertEquals(IAT.size, t.iat.split('|').size)
            assertEquals(JARJESTYKSET.size, t.jarjestykset.size)
            assertTrue(t.jarjestykset.all { it.split('|').size == 3 })
        }
    }

    @Test fun lyhenteet() {
        assertEquals("K2 J5", fi.jaksoTunnus(2, 5))
        assertEquals("S2 E5", TekstitEn.jaksoTunnus(2, 5))
        assertEquals("Á2 O5", TekstitSe.jaksoTunnus(2, 5))
        assertEquals("第2季 第5集", TekstitZh.jaksoTunnus(2, 5))
        assertEquals("E5", TekstitNb.jaksoTunnus(null, 5))
        assertEquals("1 h 5 min", TekstitEn.kesto(1, 5))
        assertEquals("48 min", TekstitSv.kesto(0, 48))
        assertEquals("1 elokuva", fi.elokuvia(1))
        assertEquals("1 movie", TekstitEn.elokuvia(1))
    }

    @Test fun televisionKieli() {
        assertEquals("nb", Kielet.jarjestelmankieli("no"))
        assertEquals("nb", Kielet.jarjestelmankieli("nn"))
        assertEquals("fi", Kielet.jarjestelmankieli("FI"))
    }
}
