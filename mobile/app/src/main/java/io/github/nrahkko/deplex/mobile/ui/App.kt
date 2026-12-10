package io.github.nrahkko.deplex.mobile.ui

import android.os.SystemClock
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.filled.ArrowDropDown
import androidx.compose.material.icons.filled.Home
import androidx.compose.material.icons.filled.Menu
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.Search
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material3.Icon
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.NavigationRail
import androidx.compose.material3.NavigationRailItem
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import coil.ImageLoader
import io.github.nrahkko.deplex.mobile.PipTila
import io.github.nrahkko.deplex.mobile.app

/** Istunnon tila, jota useampi ruutu tarvitsee. */
object Istunto {
    /** Ei yhteyttä palvelimeen: vain ladatut kohteet. */
    var offline by mutableStateOf(false)
    var profiili by mutableStateOf<String?>(null)
}

/**
 * alpha.5: television QR-linkki (`/liita?koodi=…`) avasi sovelluksen. Koodi odottaa, kunnes profiili on valittu,
 * ja avaa sitten Kirjaudu televisioon -ruudun.
 */
object Syvalinkki {
    var tvKoodi by mutableStateOf<String?>(null)

    /** alpha.9: uutuusilmoituksen napautus (kohde ja laji); avataan, kun profiili on valittu. */
    var kohde by mutableStateOf<Pair<String, String>?>(null)

    fun uutuus(intent: android.content.Intent?) {
        val id = intent?.getStringExtra(io.github.nrahkko.deplex.mobile.data.Uutuudet.KOHDE)?.takeIf { it.isNotBlank() } ?: return
        kohde = id to (intent.getStringExtra(io.github.nrahkko.deplex.mobile.data.Uutuudet.LAJI) ?: "")
        intent.removeExtra(io.github.nrahkko.deplex.mobile.data.Uutuudet.KOHDE)
    }

    fun kasittele(data: android.net.Uri?) {
        if (data == null || data.path?.trimEnd('/') != "/liita") return
        data.getQueryParameter("koodi")?.trim()?.takeIf { it.length in 4..16 }?.let { tvKoodi = it }
    }
}

/** Kuka katsoo -kysely uudelleen, kun sovellukseen palataan näin pitkän tauon jälkeen. */
private const val PROFIILI_TAUON_JALKEEN_MS = 30L * 60_000

@Composable
fun MediaSovellus() {
    val context = LocalContext.current
    val api = remember { context.app.api }
    val nav = remember { Navigaattori() }
    val kuvat = remember { ImageLoader.Builder(context).okHttpClient(api.http).crossfade(true).build() }
    // alpha.3: kieli (laitekohtainen) ja profiilin teema.
    remember { Kielet.lataa(context) }
    LaunchedEffect(Istunto.profiili, Istunto.offline) {
        if (Istunto.profiili == null || Istunto.offline) {
            Vari.oletus()
            return@LaunchedEffect
        }
        runCatching { api.me().optJSONObject("profile") }.getOrNull()?.let { p -> Vari.teema(p.optString("theme"), p.optJSONObject("appearance")) }
    }

    // alpha.6: taustalla soiva musiikki minisoittimeen.
    LaunchedEffect(Unit) { io.github.nrahkko.deplex.mobile.data.Musiikki.yhdista(context) }
    // alpha.5: QR-linkin koodi, kun profiili on auki.
    LaunchedEffect(Syvalinkki.tvKoodi, Istunto.profiili, Istunto.offline) {
        val k = Syvalinkki.tvKoodi ?: return@LaunchedEffect
        if (Istunto.profiili != null && !Istunto.offline) {
            // Profiilivalinta siirtyy ensin kotinäkymään; ruutu avataan sen päälle.
            kotlinx.coroutines.delay(400)
            Syvalinkki.tvKoodi = null
            nav.mene(Ruutu.TvKoodi(k))
        }
    }
    // alpha.9: uutuusilmoituksesta kohteen sivulle (albumi omalle sivulleen), kun profiili on auki.
    LaunchedEffect(Syvalinkki.kohde, Istunto.profiili, Istunto.offline) {
        val (id, laji) = Syvalinkki.kohde ?: return@LaunchedEffect
        if (Istunto.profiili != null && !Istunto.offline) {
            kotlinx.coroutines.delay(400)
            Syvalinkki.kohde = null
            nav.vain(Ruutu.Verkko(if (laji == "albumi") "/albumi/$id" else "/kohde/$id"))
        }
    }
    // alpha.5: päivitystarkistus avattaessa ja palattaessa (enintään 15 min välein).
    LaunchedEffect(Istunto.profiili) {
        if (Istunto.profiili != null) io.github.nrahkko.deplex.mobile.data.Paivitys.tarkistaPalatessa(api, context)
    }

    DisposableEffect(api) {
        api.onUnauthorized = { nav.vain(Ruutu.Pariliitos) }
        api.onProfileLost = { if (!Istunto.offline) nav.vain(Ruutu.Profiilit) }
        onDispose {
            api.onUnauthorized = null
            api.onProfileLost = null
        }
    }

    val elinkaari = LocalLifecycleOwner.current.lifecycle
    DisposableEffect(elinkaari) {
        var pois = 0L
        val kuuntelija = LifecycleEventObserver { _, e ->
            if (e == Lifecycle.Event.ON_STOP) pois = SystemClock.elapsedRealtime()
            if (e == Lifecycle.Event.ON_START && Istunto.profiili != null) io.github.nrahkko.deplex.mobile.data.Paivitys.tarkistaPalatessa(api, context)
            if (e == Lifecycle.Event.ON_START && pois > 0L) {
                val alussa = nav.nyt in listOf(Ruutu.Kaynnistys, Ruutu.Palvelin, Ruutu.Pariliitos, Ruutu.Profiilit)
                if (SystemClock.elapsedRealtime() - pois >= PROFIILI_TAUON_JALKEEN_MS && !alussa && nav.nyt !is Ruutu.Toisto) nav.vain(Ruutu.Profiilit)
            }
        }
        elinkaari.addObserver(kuuntelija)
        onDispose { elinkaari.removeObserver(kuuntelija) }
    }

    MediaTheme {
        CompositionLocalProvider(LocalApi provides api, LocalNav provides nav, LocalKuvat provides kuvat) {
            Box(Modifier.fillMaxSize().background(Vari.yo)) {
                BackHandler(enabled = nav.pino.size > 1 && !PipTila.pipissa) { nav.takaisin() }
                when (val r = nav.nyt) {
                    Ruutu.Kaynnistys -> Kaynnistys()
                    Ruutu.Palvelin -> PalvelinRuutu()
                    Ruutu.Pariliitos -> PariliitosRuutu()
                    Ruutu.Profiilit -> {
                        // 0.23.0: uusi profiili → sivulle avataan uusi istunto samalla profiililla.
                        LaunchedEffect(Unit) { Verkkonakyma.avattu = false }
                        ProfiilitRuutu()
                    }
                    is Ruutu.Toisto -> ToistoRuutu(r)
                    is Ruutu.Kanava -> KanavaRuutu(r)
                    // 0.23.0 (Android-hybridi): verkossa selaus on palvelimen omaa käyttöliittymää; ilman verkkoa natiivit ladatut.
                    is Ruutu.Verkko -> if (Istunto.offline) Kuori(Ruutu.Lataukset) else VerkkoRuutu(r.polku)
                    Ruutu.Koti -> if (Istunto.offline) Kuori(r) else VerkkoRuutu()
                    Ruutu.Lataukset, Ruutu.Asetukset -> if (Istunto.offline) Kuori(r) else Erillinen(r)
                    else -> Kuori(r)
                }
                if (io.github.nrahkko.deplex.mobile.data.Paivitys.kehotus && nav.nyt !is Ruutu.Toisto && nav.nyt !is Ruutu.Kanava) PaivitysKehotus()
            }
        }
    }
}

private class Valikko(val ruutu: Ruutu, val nimi: String, val kuvake: ImageVector)

/** 0.23.0: sovelluksen omat näkymät (ladatut, asetukset) sivun päällä: takaisin palaa sivulle. */
@Composable
private fun Erillinen(r: Ruutu) {
    val nav = LocalNav.current
    androidx.compose.foundation.layout.Column(Modifier.fillMaxSize().safeDrawingPadding()) {
        androidx.compose.material3.TextButton(onClick = { nav.takaisin() }, modifier = Modifier.padding(4.dp)) {
            Icon(Icons.AutoMirrored.Filled.ArrowBack, null)
            Text(" " + Teksti.takaisin)
        }
        Box(Modifier.weight(1f).fillMaxWidth()) {
            when (r) {
                Ruutu.Lataukset -> Lataukset()
                Ruutu.Asetukset -> AsetuksetRuutu()
                else -> Unit
            }
        }
        MiniSoitin()
    }
}

/** Päävalikko: alapalkki puhelimessa, sivupalkki tabletissa. */
@Composable
private fun Kuori(nyt: Ruutu) {
    val api = LocalApi.current
    val nav = LocalNav.current
    var suora by remember { mutableStateOf(false) }
    LaunchedEffect(Istunto.offline) {
        suora = !Istunto.offline && runCatching { api.liveEnabled() }.getOrDefault(false)
    }
    val kohteet = if (Istunto.offline) {
        listOf(Valikko(Ruutu.Lataukset, Teksti.ladatut, Icons.Default.ArrowDropDown), Valikko(Ruutu.Asetukset, Teksti.muut, Icons.Default.Settings))
    } else {
        listOfNotNull(
            Valikko(Ruutu.Koti, Teksti.koti, Icons.Default.Home),
            Valikko(Ruutu.Haku, Teksti.haku, Icons.Default.Search),
            Valikko(Ruutu.Kirjastot, Teksti.kirjasto, Icons.Default.Menu),
            if (suora) Valikko(Ruutu.SuoraTv, "TV", Icons.Default.PlayArrow) else null,
            Valikko(Ruutu.Lataukset, Teksti.ladatut, Icons.Default.ArrowDropDown),
            Valikko(Ruutu.Asetukset, Teksti.muut, Icons.Default.Settings),
        )
    }
    val juuri = kohteet.map { it.ruutu }
    // Kohteen sivu kuuluu siihen valikon kohtaan, josta se avattiin: valikko pysyy näkyvissä.
    val valittu = nav.pino.lastOrNull { it in juuri } ?: juuri.first()
    val leveä = LocalConfiguration.current.screenWidthDp >= 600
    val sisalto: @Composable () -> Unit = {
        when (nyt) {
            Ruutu.Koti -> KotiRuutu()
            Ruutu.Kirjastot -> KirjastoRuutu()
            Ruutu.Haku -> HakuRuutu()
            Ruutu.SuoraTv -> SuoraTvRuutu()
            Ruutu.Lataukset -> Lataukset()
            Ruutu.Asetukset -> AsetuksetRuutu()
            is Ruutu.Kohde -> KohdeRuutu(nyt.id)
            is Ruutu.TvKoodi -> TvKoodiRuutu(nyt.koodi)
            is Ruutu.Albumi -> AlbumiRuutu(nyt.id)
            is Ruutu.Esittaja -> EsittajaRuutu(nyt.id)
            else -> Unit
        }
    }
    if (leveä) {
        Row(Modifier.fillMaxSize().safeDrawingPadding()) {
            NavigationRail(containerColor = Vari.yo1) {
                kohteet.forEach { k ->
                    NavigationRailItem(
                        selected = k.ruutu == valittu,
                        onClick = { nav.vain(k.ruutu) },
                        icon = { Icon(k.kuvake, k.nimi) },
                        label = { Text(k.nimi) },
                    )
                }
            }
            androidx.compose.foundation.layout.Column(Modifier.weight(1f).fillMaxSize()) {
                Box(Modifier.weight(1f).fillMaxWidth()) { sisalto() }
                MiniSoitin()
            }
        }
    } else {
        Scaffold(
            containerColor = Vari.yo,
            bottomBar = {
                androidx.compose.foundation.layout.Column {
                MiniSoitin()
                NavigationBar(containerColor = Vari.yo1) {
                    kohteet.forEach { k ->
                        NavigationBarItem(
                            selected = k.ruutu == valittu,
                            onClick = { nav.vain(k.ruutu) },
                            icon = { Icon(k.kuvake, k.nimi) },
                            label = { Text(k.nimi, maxLines = 1, style = androidx.compose.material3.MaterialTheme.typography.labelSmall) },
                        )
                    }
                }
                }
            },
        ) { sisus -> Box(Modifier.padding(sisus).fillMaxSize()) { sisalto() } }
    }
}
