package io.github.nrahkko.deplex.tv.ui

import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.rememberUpdatedState
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner

/**
 * beta.20 (Philips-kokeilu 31.10.2026): sovellus siirtyy taustalle, kun painetaan Home-nappia tai
 * televisio sammutetaan kaukosäätimellä. ExoPlayer ei pysähdy siitä itse: ääni kuului aloitusnäkymän
 * päällä, ja antennikanavan lähetys pysyi auki, kunnes sovellus suljettiin.
 *
 * [taustalle] kutsutaan heti, kun näkymä pysähtyy (ON_STOP), ja [palattu], kun sovellukseen palataan
 * (ON_START taustalla käynnin jälkeen). Kutsut tehdään suoraan elinkaaritapahtumasta, ei
 * uudelleenpiirron kautta: taustalla Compose ei piirrä, joten tilamuutoksen varaan rakennettu
 * pysäytys jäisi odottamaan paluuta.
 */
@Composable
fun KunTaustalla(avain: Any?, taustalle: () -> Unit, palattu: () -> Unit = {}) {
    val elinkaari = LocalLifecycleOwner.current.lifecycle
    val pysayta by rememberUpdatedState(taustalle)
    val jatka by rememberUpdatedState(palattu)
    DisposableEffect(elinkaari, avain) {
        var taustalla = false
        // Lisättäessä tarkkailija saa ON_CREATE- ja ON_START-tapahtumat heti; ne ohitetaan,
        // koska taustalla ei ole vielä käyty.
        val tarkkailija = LifecycleEventObserver { _, e ->
            when (e) {
                Lifecycle.Event.ON_STOP -> if (!taustalla) {
                    taustalla = true
                    pysayta()
                }
                Lifecycle.Event.ON_START -> if (taustalla) {
                    taustalla = false
                    jatka()
                }
                else -> Unit
            }
        }
        elinkaari.addObserver(tarkkailija)
        onDispose { elinkaari.removeObserver(tarkkailija) }
    }
}
