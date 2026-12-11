package io.github.nrahkko.deplex.mobile.ui

import android.annotation.SuppressLint
import android.content.Intent
import android.net.Uri
import android.view.ViewGroup
import android.webkit.CookieManager
import android.webkit.ValueCallback
import android.webkit.WebChromeClient
import android.webkit.WebResourceRequest
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.viewinterop.AndroidView
import androidx.webkit.WebViewCompat
import androidx.webkit.WebViewFeature
import io.github.nrahkko.deplex.mobile.BuildConfig
import io.github.nrahkko.deplex.mobile.app
import io.github.nrahkko.deplex.mobile.data.Api
import io.github.nrahkko.deplex.mobile.data.Musiikki
import kotlinx.coroutines.launch
import org.json.JSONObject
import java.net.URLEncoder

/**
 * 0.23.0 (Android-hybridi, valinta A): palvelimen oma käyttöliittymä WebView'ssa, joten puhelimessa ja tabletissa on
 * samat ominaisuudet kuin selaimessa. Video, suora TV, musiikki, lataukset, profiilin valinta ja uloskirjautuminen
 * pysyvät sovelluksen omina: sivu pyytää niitä viestillä (`window.deplexAndroid`, web/src/lib/android.ts).
 *
 * Turvallisuus:
 * - silta (`addWebMessageListener`) on olemassa vain palvelimen omalla alkuperällä ja vain pääkehyksessä;
 * - selainistunto avataan laitteen istunnosta kertakoodilla (`/auth/laite-siirto`, koodi otsakkeessa);
 * - käyttäjän napauttamat linkit muille sivustoille avautuvat selaimessa; uudelleenohjaukset (kirjautumispalvelu)
 *   pysyvät näkymässä, koska tuore kirjautuminen (ylläpito) kulkee niiden kautta;
 * - sivu ei saa tiedostojärjestelmää, sisältö-URI:ja eikä sekoitettua sisältöä.
 */
object Verkkonakyma {
    /** Yksi WebView sovelluksen ajan: natiivista soittimesta palattaessa sivu on samassa kohdassa. */
    @SuppressLint("StaticFieldLeak")
    var nakyma: WebView? = null
    var avattu = false
    var kasittelija: ((String) -> Unit)? = null
    var tiedostot: ((ValueCallback<Array<Uri>>, WebChromeClient.FileChooserParams) -> Boolean)? = null

    /** Sivu ladataan uudelleen, kun palataan natiivista näkymästä (jatka katselua, ladatut). */
    var paivitaPalatessa = false

    fun alkupera(api: Api): String? = runCatching { Uri.parse(api.base) }.getOrNull()?.let { u ->
        val oletus = if (u.scheme == "https") 443 else 80
        "${u.scheme}://${u.host}" + if (u.port != -1 && u.port != oletus) ":${u.port}" else ""
    }

    fun samaPalvelin(api: Api, url: Uri?): Boolean {
        val b = runCatching { Uri.parse(api.base) }.getOrNull() ?: return false
        if (url == null) return false
        val port = { u: Uri -> if (u.port != -1) u.port else if (u.scheme == "https") 443 else 80 }
        return url.scheme == b.scheme && url.host.equals(b.host, ignoreCase = true) && port(url) == port(b)
    }

    /** Uloskirjautuessa: evästeet ja näkymä pois (seuraava kirjautuminen alkaa puhtaalta pöydältä). */
    fun tyhjenna() {
        nakyma?.let { it.stopLoading(); it.loadUrl("about:blank"); it.clearHistory() }
        avattu = false
        CookieManager.getInstance().removeAllCookies(null)
        CookieManager.getInstance().flush()
    }

    @SuppressLint("SetJavaScriptEnabled")
    fun luo(c: android.content.Context, api: Api): WebView {
        nakyma?.let { return it }
        val w = WebView(c)
        w.settings.apply {
            javaScriptEnabled = true
            domStorageEnabled = true
            allowFileAccess = false
            allowContentAccess = false
            mediaPlaybackRequiresUserGesture = true
            mixedContentMode = android.webkit.WebSettings.MIXED_CONTENT_NEVER_ALLOW
            setSupportMultipleWindows(false)
            userAgentString = "$userAgentString DeplexAndroid/${BuildConfig.VERSION_NAME}"
        }
        CookieManager.getInstance().setAcceptCookie(true)
        CookieManager.getInstance().setAcceptThirdPartyCookies(w, false)
        w.setBackgroundColor(android.graphics.Color.parseColor("#0C0F14"))
        w.webViewClient = object : WebViewClient() {
            override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean {
                val u = request.url
                if (u.scheme !in setOf("http", "https")) return true
                if (samaPalvelin(api, u)) return false
                // Käyttäjän napauttama linkki toiselle sivustolle → selain. Uudelleenohjaus (kirjautumispalvelu) → tässä.
                if (request.hasGesture()) {
                    runCatching { view.context.startActivity(Intent(Intent.ACTION_VIEW, u).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }
                    return true
                }
                return false
            }
        }
        w.webChromeClient = object : WebChromeClient() {
            override fun onShowFileChooser(view: WebView, callback: ValueCallback<Array<Uri>>, params: FileChooserParams): Boolean =
                tiedostot?.invoke(callback, params) ?: run { callback.onReceiveValue(null); true }
        }
        val alkupera = alkupera(api)
        if (alkupera != null && WebViewFeature.isFeatureSupported(WebViewFeature.WEB_MESSAGE_LISTENER)) {
            WebViewCompat.addWebMessageListener(w, "deplexAndroid", setOf(alkupera)) { _, viesti, lahde, paakehys, _ ->
                if (paakehys && lahde.toString().trimEnd('/') == alkupera) viesti.data?.let { d -> kasittelija?.invoke(d) }
            }
        }
        nakyma = w
        return w
    }
}

@Composable
fun VerkkoRuutu(polku: String = "/") {
    val ctx = LocalContext.current
    val api = LocalApi.current
    val nav = LocalNav.current
    val scope = rememberCoroutineScope()
    val pyydaLupa = rememberIlmoitusLupa()
    var virhe by remember { mutableStateOf<String?>(null) }
    var lataus by remember { mutableStateOf<JSONObject?>(null) }
    var tiedostoPaluu by remember { mutableStateOf<ValueCallback<Array<Uri>>?>(null) }
    val tiedostoValitsin = rememberLauncherForActivityResult(ActivityResultContracts.StartActivityForResult()) { r ->
        tiedostoPaluu?.onReceiveValue(WebChromeClient.FileChooserParams.parseResult(r.resultCode, r.data))
        tiedostoPaluu = null
    }
    val wv = remember { Verkkonakyma.luo(ctx, api) }

    suspend fun avaa(p: String) {
        virhe = null
        try {
            val koodi = api.verkkoistunto()
            val next = URLEncoder.encode(p, "UTF-8")
            wv.loadUrl("${api.base}/auth/laite-siirto?next=$next", mapOf("X-Deplex-Siirto" to koodi))
            Verkkonakyma.avattu = true
        } catch (e: Exception) {
            virhe = Teksti.verkkoEiAvautunut
        }
    }

    Verkkonakyma.kasittelija = { data ->
        val m = runCatching { JSONObject(data) }.getOrNull()
        when (m?.optString("t")) {
            "toista" -> m.str("id")?.let { id ->
                Verkkonakyma.paivitaPalatessa = true
                // 0.26.0: kohdesivun ääni- ja tekstitysvalinta (puuttuva = ytimen oletus).
                val aani = m.optInt("aani", Int.MIN_VALUE).takeIf { m.has("aani") && it in 0..999 }
                val teksti = m.optInt("teksti", Int.MIN_VALUE).takeIf { m.has("teksti") && it in -1..999 }
                nav.mene(Ruutu.Toisto(id, (m.optDouble("alku", 0.0).coerceAtLeast(0.0) * 10_000_000).toLong(), aani = aani, teksti = teksti))
            }
            "kanava" -> m.str("id")?.let { id -> nav.mene(Ruutu.Kanava(id, m.optString("nimi"))) }
            "musiikki" -> {
                val kappaleet = m.optJSONArray("kappaleet")?.objects()?.take(500).orEmpty()
                Musiikki.soita(ctx, kappaleet, m.optInt("alku", 0)) { kansiOsoite(api, it) }
            }
            "lataa" -> m.str("id")?.let { id ->
                scope.launch { lataus = runCatching { api.item(id) }.getOrNull() }
            }
            "profiilit" -> scope.launch {
                api.leaveProfile()
                Verkkonakyma.avattu = false
                nav.vain(Ruutu.Profiilit)
            }
            "istunto" -> scope.launch { avaa("/") }
            "ulos" -> scope.launch {
                api.logout()
                Verkkonakyma.tyhjenna()
                nav.vain(Ruutu.Pariliitos)
            }
            "asetukset" -> nav.mene(Ruutu.Asetukset)
            "lataukset" -> nav.mene(Ruutu.Lataukset)
        }
    }
    Verkkonakyma.tiedostot = { callback, params ->
        tiedostoPaluu?.onReceiveValue(null)
        tiedostoPaluu = callback
        runCatching { tiedostoValitsin.launch(params.createIntent()) }.isSuccess.also { if (!it) { callback.onReceiveValue(null); tiedostoPaluu = null } }
    }

    LaunchedEffect(polku) {
        if (!Verkkonakyma.avattu) {
            avaa(polku)
        } else if (polku != "/") {
            wv.loadUrl(api.base + polku)
        } else if (Verkkonakyma.paivitaPalatessa) {
            Verkkonakyma.paivitaPalatessa = false
            wv.reload()
        }
    }
    DisposableEffect(Unit) {
        wv.onResume()
        onDispose { (wv.parent as? ViewGroup)?.removeView(wv) }
    }
    // Takaisin: sivun historia ensin; juuressa sovellus taustalle (pinossa ei ole muuta).
    BackHandler(enabled = nav.pino.size <= 1 || wv.canGoBack()) {
        if (wv.canGoBack()) wv.goBack() else (ctx as? android.app.Activity)?.moveTaskToBack(true)
    }

    lataus?.let { item ->
        LatausDialogi(item.otsikko(), item.optLong("runTimeTicks"), onPeruuta = { lataus = null }) { laatu ->
            lataus = null
            pyydaLupa {
                scope.launch {
                    try {
                        ctx.app.offline.lataa(item, laatu, Istunto.profiili.orEmpty())
                        android.widget.Toast.makeText(ctx, Teksti.latausAloitettu, android.widget.Toast.LENGTH_LONG).show()
                    } catch (e: Exception) {
                        android.widget.Toast.makeText(ctx, Teksti.latauksiaEiAlkanut(1), android.widget.Toast.LENGTH_LONG).show()
                    }
                }
            }
        }
    }

    androidx.compose.foundation.layout.Column(Modifier.fillMaxSize().safeDrawingPadding()) {
        Box(Modifier.weight(1f).fillMaxSize()) {
            val v = virhe
            if (v != null) {
                Viesti(v, toiminto = Teksti.yritaUudelleen to { scope.launch { avaa(polku) } }, toinen = Teksti.ladatut to { nav.mene(Ruutu.Lataukset) })
            } else {
                AndroidView(factory = { (wv.parent as? ViewGroup)?.removeView(wv); wv }, modifier = Modifier.fillMaxSize())
            }
        }
        // Sovelluksen oma musiikkisoitin (taustalla soiva musiikki) sivun alla.
        MiniSoitin()
    }
}
