package io.github.nrahkko.deplex.tv.data

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * Laitetunnisteen säilytys. Tunniste salataan avaimella, joka on Androidin Keystoressa
 * (laitteistopohjainen avainsäilö) eikä koskaan poistu sieltä. Asetustiedostossa on vain
 * salattu muoto; varmuuskopiointi on manifestissa pois (allowBackup=false).
 *
 * TV beta.44 (kioski): kaksi paikkaa. `laite` = television oma tunniste (liittäjän tai kioskin), `vieras` =
 * kioskista Kirjaudu-koodilla saatu väliaikainen tunniste. Kummallakin oma asetustiedosto ja oma Keystore-avain,
 * joten vieraan unohtaminen ei koske kioskitunnisteeseen.
 */
class TokenStore(context: Context, private val paikka: String = "laite") {
    private val prefs = context.getSharedPreferences(paikka, Context.MODE_PRIVATE)
    private val alias = if (paikka == "laite") ALIAS else "$ALIAS-$paikka"

    /** Palvelimen osoite versiossa, jossa sitä ei ole kiinnitetty rakennuksessa. Ei poistu clear():lla. */
    private val palvelinPrefs = context.getSharedPreferences("palvelin", Context.MODE_PRIVATE)

    fun palvelin(): String? = palvelinPrefs.getString("osoite", null)

    fun asetaPalvelin(osoite: String) {
        palvelinPrefs.edit().putString("osoite", osoite).apply()
    }

    data class Saved(val token: String, val deviceId: String, val name: String)

    fun load(): Saved? {
        val enc = prefs.getString("token", null) ?: return null
        val token = runCatching { decrypt(enc) }.getOrNull() ?: run { clear(); return null }
        return Saved(token, prefs.getString("deviceId", "") ?: "", prefs.getString("name", "") ?: "")
    }

    fun save(s: Saved) {
        prefs.edit()
            .putString("token", encrypt(s.token))
            .putString("deviceId", s.deviceId)
            .putString("name", s.name)
            .apply()
    }

    fun clear() {
        prefs.edit().clear().apply()
    }

    private fun key(): SecretKey {
        val ks = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (ks.getEntry(alias, null) as? KeyStore.SecretKeyEntry)?.let { return it.secretKey }
        val gen = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore")
        gen.init(
            KeyGenParameterSpec.Builder(alias, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .build()
        )
        return gen.generateKey()
    }

    private fun encrypt(plain: String): String {
        val c = Cipher.getInstance("AES/GCM/NoPadding")
        c.init(Cipher.ENCRYPT_MODE, key())
        val out = c.iv + c.doFinal(plain.toByteArray(Charsets.UTF_8))
        return Base64.encodeToString(out, Base64.NO_WRAP)
    }

    private fun decrypt(enc: String): String {
        val raw = Base64.decode(enc, Base64.NO_WRAP)
        val c = Cipher.getInstance("AES/GCM/NoPadding")
        c.init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(128, raw, 0, 12))
        return String(c.doFinal(raw, 12, raw.size - 12), Charsets.UTF_8)
    }

    private companion object {
        const val ALIAS = "media-laitetunniste"
    }
}
