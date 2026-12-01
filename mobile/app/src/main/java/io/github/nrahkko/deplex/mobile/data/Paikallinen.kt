package io.github.nrahkko.deplex.mobile.data

import android.content.Context
import android.util.Base64
import org.json.JSONArray
import org.json.JSONObject
import java.security.SecureRandom
import javax.crypto.SecretKeyFactory
import javax.crypto.spec.PBEKeySpec

/**
 * Laitteen paikallinen tila, jota tarvitaan ilman verkkoa (lento):
 * - viimeksi haettu profiililista, jotta profiilin voi valita offline-tilassa
 * - profiilin PIN-koodin tiiviste (PBKDF2), jotta PIN tarkistetaan myös ilman palvelinta
 *   (tallennetaan vasta, kun palvelin on hyväksynyt PIN-koodin verkossa)
 * - sovelluksen asetukset (toistolaatu, latauslaatu, vain Wi-Fi)
 */
class Paikallinen(context: Context) {
    private val p = context.getSharedPreferences("paikallinen", Context.MODE_PRIVATE)

    // ------------------------------------------------------------ profiilit

    fun tallennaProfiilit(a: JSONArray) {
        p.edit().putString("profiilit", a.toString()).apply()
    }

    fun profiilit(): List<JSONObject> {
        val a = runCatching { JSONArray(p.getString("profiilit", "[]")) }.getOrDefault(JSONArray())
        return (0 until a.length()).mapNotNull { a.optJSONObject(it) }
    }

    var viimeProfiili: String?
        get() = p.getString("viimeProfiili", null)
        set(v) = p.edit().putString("viimeProfiili", v).apply()

    // ------------------------------------------------------------ PIN offline-tilaa varten

    fun tallennaPin(profiiliId: String, pin: String) {
        val suola = ByteArray(16).also { SecureRandom().nextBytes(it) }
        p.edit()
            .putString("pin_$profiiliId", Base64.encodeToString(suola, Base64.NO_WRAP) + ":" + Base64.encodeToString(tiiviste(pin, suola), Base64.NO_WRAP))
            .apply()
    }

    fun poistaPin(profiiliId: String) {
        p.edit().remove("pin_$profiiliId").apply()
    }

    /** `null`: tälle profiilille ei ole paikallista tiivistettä (PIN pitää tarkistaa verkossa). */
    fun tarkistaPin(profiiliId: String, pin: String): Boolean? {
        val tallennettu = p.getString("pin_$profiiliId", null) ?: return null
        val (s, h) = tallennettu.split(":").takeIf { it.size == 2 } ?: return null
        val laskettu = tiiviste(pin, Base64.decode(s, Base64.NO_WRAP))
        return java.security.MessageDigest.isEqual(laskettu, Base64.decode(h, Base64.NO_WRAP))
    }

    private fun tiiviste(pin: String, suola: ByteArray): ByteArray =
        SecretKeyFactory.getInstance("PBKDF2WithHmacSHA256").generateSecret(PBEKeySpec(pin.toCharArray(), suola, 60_000, 256)).encoded

    // ------------------------------------------------------------ asetukset

    /** Suoratoiston laatu: auto, original, 1080p, 720p. */
    var toistoLaatu: String
        get() = p.getString("toistoLaatu", "auto") ?: "auto"
        set(v) = p.edit().putString("toistoLaatu", v).apply()

    /** Latauksen laatu: original, 1080p, 720p. */
    var latausLaatu: String
        get() = p.getString("latausLaatu", "1080p") ?: "1080p"
        set(v) = p.edit().putString("latausLaatu", v).apply()

    var vainWifi: Boolean
        get() = p.getBoolean("vainWifi", true)
        set(v) = p.edit().putBoolean("vainWifi", v).apply()
}
