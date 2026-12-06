package io.github.nrahkko.deplex.mobile

import android.app.Application
import android.content.Context
import io.github.nrahkko.deplex.mobile.data.Api
import io.github.nrahkko.deplex.mobile.data.Offline
import io.github.nrahkko.deplex.mobile.data.Paikallinen
import io.github.nrahkko.deplex.mobile.data.TokenStore

/** Sovelluksen yhteiset oliot: rajapinta, paikallinen tila ja offline-latausmoottori. */
class MediaApp : Application() {
    lateinit var api: Api
        private set
    lateinit var paikallinen: Paikallinen
        private set
    lateinit var offline: Offline
        private set

    override fun onCreate() {
        super.onCreate()
        api = Api(TokenStore(this))
        paikallinen = Paikallinen(this)
        offline = Offline(this, api, paikallinen)
        // alpha.9: uutuusilmoitusten kanava ja ajastus (jos tilattu).
        io.github.nrahkko.deplex.mobile.data.Uutuudet.kanava(this)
        io.github.nrahkko.deplex.mobile.data.Uutuudet.varmista(this)
    }
}

val Context.app: MediaApp get() = applicationContext as MediaApp
