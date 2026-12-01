package io.github.nrahkko.deplex.tv

import android.os.Bundle
import android.os.SystemClock
import android.view.KeyEvent
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import io.github.nrahkko.deplex.tv.data.Api
import io.github.nrahkko.deplex.tv.data.Diagnostiikka
import io.github.nrahkko.deplex.tv.data.Paivitys
import io.github.nrahkko.deplex.tv.data.TokenStore
import io.github.nrahkko.deplex.tv.ui.Kielet
import io.github.nrahkko.deplex.tv.ui.MediaTvApp

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // Kaatumisen jälki talteen seuraavaa vikailmoitusta varten (beta.13).
        Diagnostiikka.asennaKaatumisvahti(applicationContext)
        // beta.23: päivityskansion siivous ja keskeneräiset asennusistunnot pois.
        Paivitys.alusta(applicationContext)
        // beta.29: tähän televisioon tallennettu kieli (oletus suomi).
        Kielet.lataa(applicationContext)
        val api = Api(TokenStore(applicationContext), TokenStore(applicationContext, "vieras"))
        setContent { MediaTvApp(api) }
    }

    override fun onStart() {
        super.onStart()
        Paivitys.etualalla = true
    }

    override fun onStop() {
        Paivitys.etualalla = false
        super.onStop()
    }

    /** beta.19: suoran TV:n kanavanvaihto (ylös/alas, numerot) ennen kuin soitin ehtii käsitellä näppäimen. */
    override fun dispatchKeyEvent(event: KeyEvent): Boolean {
        // TV beta.44: kioskin vierasistunnon tyhjäkäynti lasketaan viimeisestä kaukosäätimen painalluksesta.
        Nappaimet.viimeisin = SystemClock.elapsedRealtime()
        return Nappaimet.kasittelija?.invoke(event) == true || super.dispatchKeyEvent(event)
    }
}

/** Näkymä voi ottaa kaukosäätimen näppäimet ensimmäisenä (esim. kanavanvaihto soittimessa). */
object Nappaimet {
    @Volatile
    var kasittelija: ((KeyEvent) -> Boolean)? = null

    /** TV beta.44: viimeisimmän painalluksen hetki (`SystemClock.elapsedRealtime`). */
    @Volatile
    var viimeisin: Long = SystemClock.elapsedRealtime()
}
