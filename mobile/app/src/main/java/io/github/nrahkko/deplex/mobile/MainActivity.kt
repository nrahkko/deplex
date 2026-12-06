package io.github.nrahkko.deplex.mobile

import android.app.PictureInPictureParams
import android.content.res.Configuration
import android.os.Build
import android.os.Bundle
import android.util.Rational
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.SystemBarStyle
import androidx.activity.enableEdgeToEdge
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import io.github.nrahkko.deplex.mobile.ui.MediaSovellus

/** Kuva kuvassa -tila: soitin ilmoittaa, onko toisto käynnissä; activity siirtyy PiP-tilaan poistuttaessa. */
object PipTila {
    var sallittu = false
    var pipissa by mutableStateOf(false)
}

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge(
            statusBarStyle = SystemBarStyle.dark(android.graphics.Color.TRANSPARENT),
            navigationBarStyle = SystemBarStyle.dark(android.graphics.Color.TRANSPARENT),
        )
        io.github.nrahkko.deplex.mobile.data.Paivitys.alusta(applicationContext)
        io.github.nrahkko.deplex.mobile.ui.Syvalinkki.kasittele(intent?.data)
        io.github.nrahkko.deplex.mobile.ui.Syvalinkki.uutuus(intent)
        setContent { MediaSovellus() }
    }

    // alpha.5: QR-linkki, kun sovellus on jo auki (singleTask).
    override fun onNewIntent(intent: android.content.Intent) {
        super.onNewIntent(intent)
        io.github.nrahkko.deplex.mobile.ui.Syvalinkki.kasittele(intent.data)
        io.github.nrahkko.deplex.mobile.ui.Syvalinkki.uutuus(intent)
    }

    override fun onResume() {
        super.onResume()
        io.github.nrahkko.deplex.mobile.data.Paivitys.etualalla = true
    }

    override fun onPause() {
        super.onPause()
        io.github.nrahkko.deplex.mobile.data.Paivitys.etualalla = false
    }

    override fun onUserLeaveHint() {
        super.onUserLeaveHint()
        if (PipTila.sallittu && Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            runCatching {
                enterPictureInPictureMode(PictureInPictureParams.Builder().setAspectRatio(Rational(16, 9)).build())
            }
        }
    }

    override fun onPictureInPictureModeChanged(isInPictureInPictureMode: Boolean, newConfig: Configuration) {
        super.onPictureInPictureModeChanged(isInPictureInPictureMode, newConfig)
        PipTila.pipissa = isInPictureInPictureMode
    }
}
