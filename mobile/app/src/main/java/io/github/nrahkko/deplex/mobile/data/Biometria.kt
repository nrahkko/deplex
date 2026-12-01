package io.github.nrahkko.deplex.mobile.data

import android.content.Context
import android.content.pm.PackageManager
import android.hardware.biometrics.BiometricManager
import android.hardware.biometrics.BiometricPrompt
import android.os.Build
import android.os.CancellationSignal
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyPermanentlyInvalidatedException
import android.security.keystore.KeyProperties
import android.util.Base64
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec
import kotlin.coroutines.resume
import kotlinx.coroutines.suspendCancellableCoroutine

/**
 * beta.58 / alpha.7 (päätös 10.11.2026, valinta B): profiilin avaus sormenjäljellä tai kasvoilla.
 *
 * Profiilin PIN-koodi salataan Android Keystoren avaimella, jonka käyttö vaatii vahvan biometrian (luokka 3)
 * jokaisella kerralla. Avain ei poistu laitteen turvapiiristä, ja se mitätöityy, jos puhelimeen lisätään uusi
 * sormenjälki tai kasvot (setInvalidatedByBiometricEnrollment). Palvelimelle lähtee sama PIN kuin käsin
 * syötettäessä, joten palvelimen PIN-lukitus ja tarkistus pätevät ennallaan.
 *
 * Androidin oma BiometricPrompt (API 28+): ei uutta kirjastoriippuvuutta. Android 8 (API 26–27) = ei biometriaa.
 */
class Biometria(context: Context) {
    private val p = context.getSharedPreferences("biometria", Context.MODE_PRIVATE)
    private val ctx = context.applicationContext

    /** Onko puhelimessa vahva biometria käytettävissä (rekisteröity sormenjälki tai luokan 3 kasvot). */
    fun kaytettavissa(): Boolean = runCatching { tarkista() }.getOrDefault(false)

    // alpha.8: mikä tahansa poikkeus (puuttuva lupa, valmistajan rikkinäinen toteutus) = ei biometriaa, ei kaatumista.
    private fun tarkista(): Boolean {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.P) return false
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            val bm = ctx.getSystemService(BiometricManager::class.java) ?: return false
            return bm.canAuthenticate(BiometricManager.Authenticators.BIOMETRIC_STRONG) == BiometricManager.BIOMETRIC_SUCCESS
        }
        @Suppress("DEPRECATION")
        val fp = ctx.getSystemService(android.hardware.fingerprint.FingerprintManager::class.java)
        @Suppress("DEPRECATION")
        return ctx.packageManager.hasSystemFeature(PackageManager.FEATURE_FINGERPRINT) && fp?.hasEnrolledFingerprints() == true
    }

    fun kaytossa(profiiliId: String): Boolean = p.contains("pin_$profiiliId")

    /** Käyttäjä vastasi "Ei kiitos" tälle profiilille: ei kysytä uudelleen ennen kuin asetus nollataan. */
    fun kieltaytynyt(profiiliId: String): Boolean = p.getBoolean("ei_$profiiliId", false)

    fun kieltaydy(profiiliId: String) {
        p.edit().putBoolean("ei_$profiiliId", true).apply()
    }

    fun onkoMitaan(): Boolean = p.all.keys.any { it.startsWith("pin_") || it.startsWith("ei_") }

    /** Poistaa tämän profiilin biometrisen avauksen (esim. PIN vaihtui palvelimella). */
    fun poista(profiiliId: String) {
        p.edit().remove("pin_$profiiliId").apply()
        runCatching { keystore().deleteEntry(alias(profiiliId)) }
    }

    /** Asetukset → "Unohda": kaikki profiilit, myös kieltäytymiset. */
    fun unohdaKaikki() {
        val ks = runCatching { keystore() }.getOrNull()
        p.all.keys.filter { it.startsWith("pin_") }.forEach { k -> runCatching { ks?.deleteEntry(alias(k.removePrefix("pin_"))) } }
        p.edit().clear().apply()
    }

    sealed interface Tulos {
        data class Ok(val pin: String) : Tulos
        data object Peruttu : Tulos
        /** Avain mitätöityi (uusi sormenjälki tai kasvot) tai tallenne rikki: syötä PIN, ja tallennus kysytään uudelleen. */
        data object Mitatoity : Tulos
        data class Virhe(val viesti: String) : Tulos
    }

    /** Tallentaa PIN-koodin: käyttäjä vahvistaa biometrialla, sitten PIN salataan. */
    suspend fun tallenna(activity: Context, profiiliId: String, pin: String, otsikko: String, peruuta: String): Tulos {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.P) return Tulos.Virhe("ei tuettu")
        val cipher = try {
            runCatching { keystore().deleteEntry(alias(profiiliId)) }
            Cipher.getInstance(MUUNNOS).apply { init(Cipher.ENCRYPT_MODE, uusiAvain(profiiliId)) }
        } catch (e: Exception) {
            return Tulos.Virhe(e.javaClass.simpleName)
        }
        return when (val r = kysy(activity, cipher, otsikko, peruuta)) {
            is Kysely.Ok -> try {
                val ct = r.cipher.doFinal(pin.toByteArray(Charsets.UTF_8))
                val arvo = Base64.encodeToString(r.cipher.iv, Base64.NO_WRAP) + ":" + Base64.encodeToString(ct, Base64.NO_WRAP)
                p.edit().putString("pin_$profiiliId", arvo).remove("ei_$profiiliId").apply()
                Tulos.Ok(pin)
            } catch (e: Exception) {
                Tulos.Virhe(e.javaClass.simpleName)
            }
            Kysely.Peruttu -> Tulos.Peruttu
            is Kysely.Virhe -> Tulos.Virhe(r.viesti)
        }
    }

    /** Avaa PIN-koodin biometrialla. */
    suspend fun avaa(activity: Context, profiiliId: String, otsikko: String, peruuta: String): Tulos {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.P) return Tulos.Virhe("ei tuettu")
        val tallenne = p.getString("pin_$profiiliId", null)?.split(":")?.takeIf { it.size == 2 } ?: return Tulos.Mitatoity
        val cipher = try {
            val avain = keystore().getKey(alias(profiiliId), null) as? SecretKey ?: run { poista(profiiliId); return Tulos.Mitatoity }
            Cipher.getInstance(MUUNNOS).apply {
                init(Cipher.DECRYPT_MODE, avain, GCMParameterSpec(128, Base64.decode(tallenne[0], Base64.NO_WRAP)))
            }
        } catch (e: KeyPermanentlyInvalidatedException) {
            poista(profiiliId)
            return Tulos.Mitatoity
        } catch (e: Exception) {
            poista(profiiliId)
            return Tulos.Mitatoity
        }
        return when (val r = kysy(activity, cipher, otsikko, peruuta)) {
            is Kysely.Ok -> try {
                Tulos.Ok(String(r.cipher.doFinal(Base64.decode(tallenne[1], Base64.NO_WRAP)), Charsets.UTF_8))
            } catch (e: Exception) {
                poista(profiiliId)
                Tulos.Mitatoity
            }
            Kysely.Peruttu -> Tulos.Peruttu
            is Kysely.Virhe -> Tulos.Virhe(r.viesti)
        }
    }

    private sealed interface Kysely {
        data class Ok(val cipher: Cipher) : Kysely
        data object Peruttu : Kysely
        data class Virhe(val viesti: String) : Kysely
    }

    @Suppress("NewApi")
    private suspend fun kysy(activity: Context, cipher: Cipher, otsikko: String, peruuta: String): Kysely =
        suspendCancellableCoroutine { k ->
            val signaali = CancellationSignal()
            k.invokeOnCancellation { signaali.cancel() }
            val b = BiometricPrompt.Builder(activity).setTitle(otsikko)
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) b.setAllowedAuthenticators(BiometricManager.Authenticators.BIOMETRIC_STRONG)
            b.setNegativeButton(peruuta, activity.mainExecutor) { _, _ -> if (k.isActive) k.resume(Kysely.Peruttu) }
            val kehote = try { b.build() } catch (e: Exception) {
                k.resume(Kysely.Virhe(e.javaClass.simpleName)); return@suspendCancellableCoroutine
            }
            try { kehote.authenticate(
                BiometricPrompt.CryptoObject(cipher),
                signaali,
                activity.mainExecutor,
                object : BiometricPrompt.AuthenticationCallback() {
                    override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult) {
                        val c = result.cryptoObject?.cipher
                        if (k.isActive) k.resume(if (c != null) Kysely.Ok(c) else Kysely.Virhe("cipher puuttuu"))
                    }

                    override fun onAuthenticationError(errorCode: Int, errString: CharSequence) {
                        if (!k.isActive) return
                        // Peruuta-painike tulee setNegativeButton-kuuntelijaan; tässä käyttäjän tai järjestelmän peruutus.
                        val peruttu = errorCode == BiometricPrompt.BIOMETRIC_ERROR_USER_CANCELED ||
                            errorCode == BiometricPrompt.BIOMETRIC_ERROR_CANCELED
                        k.resume(if (peruttu) Kysely.Peruttu else Kysely.Virhe(errString.toString()))
                    }
                    // onAuthenticationFailed: väärä sormi; järjestelmä antaa yrittää uudelleen samassa ikkunassa.
                },
            ) } catch (e: Exception) {
                if (k.isActive) k.resume(Kysely.Virhe(e.javaClass.simpleName))
            }
        }

    private fun keystore(): KeyStore = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }

    private fun alias(profiiliId: String) = "media-profiili-pin-$profiiliId"

    private fun uusiAvain(profiiliId: String): SecretKey {
        val spec = KeyGenParameterSpec.Builder(alias(profiiliId), KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setKeySize(256)
            .setUserAuthenticationRequired(true)
            .setInvalidatedByBiometricEnrollment(true)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            spec.setUserAuthenticationParameters(0, KeyProperties.AUTH_BIOMETRIC_STRONG)
        }
        return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore").apply { init(spec.build()) }.generateKey()
    }

    private companion object {
        const val MUUNNOS = "AES/GCM/NoPadding"
    }
}
