package io.github.nrahkko.deplex.tv.ui

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** Laadun laskun laukaisu, muistettu taso ja soittimen puskuri (ilman soitinta tai emulaattoria). */
class LaatuTest {
    @Test fun kaksiPysahdystaKahdenMinuutinSisalla() {
        val p = Pysahdykset()
        assertNull(p.valmis(0))           // toiston alku ei laske
        p.puskuroi(10_000); assertNull(p.valmis(11_000))
        p.puskuroi(60_000); assertEquals("2 pysähdystä 2 min sisällä", p.valmis(61_000))
    }

    @Test fun pysahdyksetYliKahdenMinuutinVaelillaEivatLaske() {
        val p = Pysahdykset()
        p.valmis(0)
        p.puskuroi(10_000); assertNull(p.valmis(11_000))
        p.puskuroi(140_000); assertNull(p.valmis(141_000))
    }

    @Test fun alkuJaKelausEivatLaske() {
        val p = Pysahdykset()
        p.puskuroi(1_000); assertNull(p.valmis(2_000))   // ensimmäinen lataus ennen toistoa
        p.kelattu(30_000); p.puskuroi(31_000); assertNull(p.valmis(32_000))
        p.kelattu(40_000); p.puskuroi(41_000); assertNull(p.valmis(42_000))
        assertNull(p.tarkista(60_000))
    }

    @Test fun pitkaPysahdys() {
        val p = Pysahdykset()
        p.valmis(0)
        p.puskuroi(10_000)
        assertNull(p.tarkista(17_000))
        assertEquals("yli 8 s pysähdys", p.tarkista(18_000))
        assertNull(p.valmis(19_000))   // nollattu: ei kaksoislaskua
    }

    @Test fun porrastusJaEiNousua() {
        assertEquals("1080p", Laatu.ALAS["original"])
        assertEquals("720p", Laatu.ALAS["1080p"])
        assertEquals("480p", Laatu.ALAS["720p"])
        assertNull(Laatu.ALAS["480p"])
    }

    @Test fun palvelinValitseeSeuraavanTason() {
        assertEquals("480p", Laatu.alempi(JSONObject("""{"applied":"original","lower":"480p"}""")))
        assertNull(Laatu.alempi(JSONObject("""{"applied":"original","lower":null}""")))   // pienempi taso ei keventäisi
        assertEquals("1080p", Laatu.alempi(JSONObject("""{"applied":"original"}""")))      // vanhempi palvelin
        assertNull(Laatu.alempi(null))
    }

    @Test fun laskettuTasoMuistetaanKuusiTuntia() {
        val nyt = 100_000_000L
        assertEquals("720p", Laatu.voimassa("720p", nyt - 1000, nyt))
        assertEquals("480p", Laatu.voimassa("480p", nyt, nyt))
        assertNull(Laatu.voimassa("720p", nyt - Laatu.MUISTI_MS, nyt))
        assertNull(Laatu.voimassa("720p", nyt + 60_000, nyt))   // television kello siirtyi taaksepäin
        assertNull(Laatu.voimassa("original", nyt, nyt))
        assertNull(Laatu.voimassa(null, 0, nyt))
    }

    private val mt = 1024 * 1024
    private val paljon = 512L * mt

    @Test fun puskuriMahtuuSovelluksenMuistiin() {
        assertEquals(200 * mt, Laatu.puskuri(paljon, heikko = false, bittinopeus = 8_000_000).tavua)
        assertEquals(144 * mt, Laatu.puskuri(paljon, heikko = true, bittinopeus = 8_000_000).tavua)
        assertTrue(Laatu.puskuri(192L * mt, heikko = true, bittinopeus = 8_000_000).tavua <= 116 * mt)
    }

    @Test fun katsottuOsaVieEnintaanNeljanneksenPuskurista() {
        for (nopeus in listOf(1_500_000L, 8_000_000L, 25_000_000L, 80_000_000L, 120_000_000L)) {
            val p = Laatu.puskuri(paljon, heikko = false, bittinopeus = nopeus)
            assertTrue("$nopeus", p.taakseMs * (nopeus / 8_000) <= p.tavua / 4)
            assertTrue("$nopeus", p.taakseMs in 1..60_000)
        }
        assertEquals(60_000, Laatu.puskuri(paljon, heikko = false, bittinopeus = 1_500_000).taakseMs)
    }

    @Test fun bittinopeusTiedostostaTaiLaadunRajasta() {
        val suora = JSONObject().put("playMethod", "DirectPlay").put("bitrate", 60_000_000)
        assertEquals(60_000_000L, Laatu.bittinopeus(suora))
        val muunnettu = JSONObject().put("playMethod", "Transcode").put("bitrate", 60_000_000)
            .put("quality", JSONObject().put("maxBitrate", 8_000_000))
        assertEquals(8_000_000L, Laatu.bittinopeus(muunnettu))
        assertEquals(40_000_000L, Laatu.bittinopeus(JSONObject().put("bitrate", JSONObject.NULL)))   // palvelin ei kerro
    }
}
