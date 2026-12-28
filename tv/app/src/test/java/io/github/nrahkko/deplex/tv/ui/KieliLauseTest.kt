package io.github.nrahkko.deplex.tv.ui

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** TV beta.59: kielen vaihdon vahvistuslauseet (pohjoissaame äidinkielisen puhujan muodoilla). */
class KieliLauseTest {
    @Test fun suomiJaSaksa() {
        assertEquals("Haluatko vaihtaa kielen suomesta saksaan?", kieliLause("fi", "fi", "de"))
        assertEquals("Möchtest du die Sprache von Finnisch auf Deutsch umstellen?", kieliLause("de", "fi", "de"))
    }

    @Test fun saame() {
        assertEquals("Hálidatgo molsot giela suomas sámegillii?", kieliLause("se", "fi", "se"))
        assertEquals("Hálidatgo molsot giela sámegielas engelasgillii?", kieliLause("se", "se", "en"))
    }

    @Test fun kaikillaKielillaKaikkiMuodot() {
        val koodit = listOf("fi", "en", "se", "sv", "nb", "de", "zh")
        for (k in koodit) for (a in koodit) for (b in koodit) {
            val l = kieliLause(k, a, b)
            assertTrue("$k $a→$b: $l", !l.contains("{") && !l.contains(" $a ") && !l.contains(" $b "))
        }
    }
}
