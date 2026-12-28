package io.github.nrahkko.deplex.tv.ui

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

/** Sarjan ja kauden kielivalinta jakson omiin raitoihin, ja raitojen nimet. */
class RaitavalintaTest {
    private val media = JSONObject(
        """{"audio":[{"index":1,"language":"eng"},{"index":2,"language":"fin"},{"index":3,"language":"fin","kind":"descriptive"},{"index":4}],
            "subtitles":[{"index":5,"language":"fin","forced":true},{"index":6,"language":"fin"},{"index":7,"language":"swe","format":"pgs"},{"language":"eng"}]}""",
    )

    @Test fun kieliLoytaaJaksonRaidan() {
        assertEquals(2, ratkaiseAani(media, "fin"))
        assertEquals(3, ratkaiseAani(media, "fin:descriptive"))
        assertNull(ratkaiseAani(media, "swe"))   // ei tässä jaksossa: palvelimen oletus
        assertNull(ratkaiseAani(media, null))
        assertEquals(6, ratkaiseTeksti(media, "fin"))   // pakottamaton ennen pakotettua
        assertEquals(7, ratkaiseTeksti(media, "swe"))
        assertEquals(-1, ratkaiseTeksti(media, EI_TEKSTIA))
        assertNull(ratkaiseTeksti(media, "eng"))   // raidalla ei ole numeroa
        assertNull(ratkaiseTeksti(null, "fin"))
    }

    @Test fun seuraavaJaksoSaaSamanKielen() {
        val toisto = JSONObject(
            """{"audioTracks":[{"index":1,"language":"eng"},{"index":2,"language":"fin"}],"subtitles":[{"index":4,"language":"swe"}]}""",
        )
        assertEquals("fin" to "swe", jatkoKielet(toisto, 2, 4))
        assertEquals(null to EI_TEKSTIA, jatkoKielet(toisto, null, -1))
        assertEquals(null to null, jatkoKielet(toisto, null, null))
    }

    @Test fun tekstityksenNimi() {
        val en = TekstitEn
        fun nimi(js: String) = tekstiNimi(JSONObject(js), en)
        assertEquals("Finnish", nimi("""{"language":"fin","name":"Suomi"}"""))
        assertEquals("Finnish (forced)", nimi("""{"language":"fin","isForced":true}"""))
        assertEquals("English – Signs & Songs", nimi("""{"language":"eng","name":"Signs & Songs"}"""))
        assertEquals("English (SDH, PGS)", nimi("""{"language":"eng","name":"SDH","hearingImpaired":true,"format":"pgs"}"""))
        assertEquals("Ruotsi (VOBSUB)", tekstiNimi(JSONObject("""{"language":"swe","format":"vobsub"}"""), TekstitFi()))
        assertEquals("German", nimi("""{"language":"ger","name":"Deutsch"}"""))
        assertEquals("Hungarian", nimi("""{"language":"hun","name":"magyar"}"""))   // kieli, jota sovelluksen omassa luettelossa ei ole
        assertEquals("Unkari", tekstiNimi(JSONObject("""{"language":"hun"}"""), TekstitFi()))
        assertEquals("QXX", nimi("""{"language":"qxx"}"""))
        assertEquals("–", nimi("""{"language":"und"}"""))
    }
}
