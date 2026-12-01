package io.github.nrahkko.deplex.mobile.data

import android.content.Context
import android.os.Build
import io.github.nrahkko.deplex.mobile.BuildConfig
import org.json.JSONArray
import org.json.JSONObject
import java.time.Instant

/**
 * alpha.3: vikailmoituksen tekniset tiedot (kuten TV-sovelluksessa): viimeisimmät 25 tapahtumaa (epäonnistuneet
 * rajapintakutsut, soittimen virheet) muistissa. Ei salasanoja, tunnisteita eikä katseluhistoriaa.
 */
object Diagnostiikka {
    private const val ENINTAAN = 25
    private val tapahtumat = ArrayDeque<JSONObject>()

    @Synchronized
    fun kirjaa(laji: String, teksti: String) {
        tapahtumat.addLast(JSONObject().put("at", Instant.now().toString()).put("kind", laji).put("text", teksti.take(200)))
        while (tapahtumat.size > ENINTAAN) tapahtumat.removeFirst()
    }

    @Synchronized
    fun tapahtumat(): JSONArray = JSONArray().apply { tapahtumat.forEach { put(it) } }

    fun laite(context: Context): JSONObject {
        val m = context.resources.displayMetrics
        return JSONObject()
            .put("sovellus", "mobiili ${BuildConfig.VERSION_NAME}")
            .put("malli", "${Build.MANUFACTURER} ${Build.MODEL}")
            .put("android", Build.VERSION.RELEASE)
            .put("naytto", "${m.widthPixels}×${m.heightPixels} @${m.density}")
    }
}
