package io.github.nrahkko.deplex.mobile.ui

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import coil.compose.AsyncImage
import io.github.nrahkko.deplex.mobile.app
import io.github.nrahkko.deplex.mobile.data.Api
import io.github.nrahkko.deplex.mobile.data.ApiException
import io.github.nrahkko.deplex.mobile.data.Biometria
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import org.json.JSONObject
import java.io.IOException

/** Käynnistys: tunniste → profiili. Ilman yhteyttä tarjotaan ladattuja kohteita. */
@Composable
fun Kaynnistys() {
    val api = LocalApi.current
    val nav = LocalNav.current
    val offline = LocalContext.current.app.offline
    var virhe by remember { mutableStateOf<String?>(null) }
    var eiYhteytta by remember { mutableStateOf(false) }
    var yritys by remember { mutableStateOf(0) }
    LaunchedEffect(yritys) {
        virhe = null
        eiYhteytta = false
        if (api.base.isEmpty()) {
            nav.vain(Ruutu.Palvelin)
            return@LaunchedEffect
        }
        if (!api.paired()) {
            nav.vain(Ruutu.Pariliitos)
            return@LaunchedEffect
        }
        try {
            api.me() // tunnisteen voimassaolo (401 → pariliitos)
            Istunto.offline = false
            nav.vain(Ruutu.Profiilit)
        } catch (e: ApiException) {
            if (e.status != 401) virhe = Teksti.palvelinVirhe(e.status)
        } catch (e: IOException) {
            eiYhteytta = true
        } catch (e: Exception) {
            virhe = Teksti.yhteysVirhe
        }
    }
    if (eiYhteytta) {
        val onLatauksia = offline.kohteet.value.isNotEmpty()
        Viesti(
            Teksti.eiYhteyttaMediaan + if (onLatauksia) Teksti.voitKatsoaLadattuja else "",
            toiminto = Teksti.yritaUudelleen to { yritys++ },
            toinen = if (onLatauksia) (Teksti.avaaLataukset to { Istunto.offline = true; nav.vain(Ruutu.Profiilit) }) else null,
        )
    } else {
        Viesti(virhe ?: Teksti.ladataan, toiminto = virhe?.let { Teksti.yritaUudelleen to { yritys++ } })
    }
}

/**
 * Deplex: palvelimen osoite (julkinen versio, jossa osoitetta ei ole kiinnitetty rakennuksessa).
 * Osoite kokeillaan (`/healthz` vastaa "ok") ennen tallennusta; sen jälkeen pariliitos.
 */
@Composable
fun PalvelinRuutu() {
    val api = LocalApi.current
    val nav = LocalNav.current
    val scope = rememberCoroutineScope()
    var osoite by remember { mutableStateOf(api.base.removePrefix("https://")) }
    var viesti by remember { mutableStateOf<String?>(null) }
    var kokeillaan by remember { mutableStateOf(false) }

    fun jatka() {
        if (kokeillaan) return
        val url = io.github.nrahkko.deplex.mobile.data.normalisoiPalvelin(osoite)
        if (url == null) {
            viesti = Teksti.palvelinVirheellinen
            return
        }
        kokeillaan = true
        viesti = null
        scope.launch {
            when (api.kokeilePalvelin(url)) {
                Api.Koe.Ok -> {
                    api.asetaPalvelin(url)
                    nav.vain(Ruutu.Pariliitos)
                }
                Api.Koe.EiYhteytta -> viesti = Teksti.palvelimeenEiYhteytta
                Api.Koe.EiPalvelin -> viesti = Teksti.palvelinEiDeplex
            }
            kokeillaan = false
        }
    }

    Column(
        Modifier.fillMaxSize().safeDrawingPadding().padding(28.dp),
        verticalArrangement = Arrangement.spacedBy(18.dp, Alignment.CenterVertically),
    ) {
        Text(Teksti.palvelinOtsikko, style = MaterialTheme.typography.headlineMedium, color = Vari.lumi)
        Text(Teksti.palvelinOhje, color = Vari.kuura)
        OutlinedTextField(
            value = osoite,
            onValueChange = { osoite = it.replace("\n", "").take(200) },
            singleLine = true,
            placeholder = { Text("media.example.org") },
            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri),
            modifier = Modifier.fillMaxWidth(),
        )
        Button(onClick = { jatka() }, enabled = !kokeillaan, modifier = Modifier.fillMaxWidth()) {
            Text(if (kokeillaan) Teksti.palvelinKokeillaan else Teksti.palvelinJatka)
        }
        viesti?.let { Text(it, color = Vari.puolukka) }
    }
}

/** Pariliitos: puhelin saa koodin, jonka hyväksyt palvelimen selainkäyttöliittymässä (kirjautuminen ja kaksivaiheinen tunnistus siellä). */
@Composable
fun PariliitosRuutu() {
    val api = LocalApi.current
    val nav = LocalNav.current
    val ctx = LocalContext.current
    var pari by remember { mutableStateOf<Api.Pairing?>(null) }
    var virhe by remember { mutableStateOf<String?>(null) }
    var yritys by remember { mutableStateOf(0) }

    LaunchedEffect(yritys) {
        virhe = null
        pari = null
        val nimi = "${Build.MANUFACTURER.replaceFirstChar { it.uppercase() }} ${Build.MODEL}".take(40)
        val p = try {
            api.startPairing(nimi)
        } catch (e: Exception) {
            virhe = Teksti.palvelimeenEiYhteytta
            return@LaunchedEffect
        }
        pari = p
        val loppuu = System.currentTimeMillis() + p.expiresIn * 1000L
        while (System.currentTimeMillis() < loppuu) {
            delay(p.interval * 1000L)
            when (val t = runCatching { api.poll(p.poll) }.getOrDefault(Api.PollResult.Waiting)) {
                is Api.PollResult.Paired -> {
                    nav.vain(Ruutu.Profiilit)
                    return@LaunchedEffect
                }
                Api.PollResult.Rejected -> {
                    virhe = Teksti.liittaminenHylattiin
                    pari = null
                    return@LaunchedEffect
                }
                Api.PollResult.Expired -> break
                Api.PollResult.Waiting -> Unit
            }
        }
        virhe = Teksti.koodiVanheni
        pari = null
    }

    Column(
        Modifier.fillMaxSize().safeDrawingPadding().padding(28.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(18.dp, Alignment.CenterVertically),
    ) {
        Text(Teksti.liitaLaite, style = MaterialTheme.typography.headlineMedium, color = Vari.lumi)
        val p = pari
        if (p != null) {
            Text(Teksti.hyvaksyKoodi, color = Vari.kuura, textAlign = TextAlign.Center)
            Text(p.code, fontSize = 36.sp, fontFamily = FontFamily.Monospace, color = Vari.aurinko)
            Button(
                onClick = { avaaSelaimessa(ctx, p.url) },
                modifier = Modifier.fillMaxWidth(),
            ) { Text(Teksti.avaaHyvaksyntasivu) }
            OutlinedButton(
                onClick = {
                    val cm = ctx.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
                    cm.setPrimaryClip(ClipData.newPlainText("koodi", p.code))
                },
            ) { Text(Teksti.kopioiKoodi) }
            Text(
                Teksti.pariOhje,
                color = Vari.kuura, textAlign = TextAlign.Center, style = MaterialTheme.typography.bodySmall,
            )
        } else if (virhe != null) {
            Text(virhe!!, color = Vari.puolukka, textAlign = TextAlign.Center)
            Button(onClick = { yritys++ }) { Text(Teksti.uusiKoodi) }
        } else {
            Text(Teksti.haetaanKoodia, color = Vari.kuura)
        }
    }
}

private fun vari(hex: String?): Color =
    runCatching { Color(android.graphics.Color.parseColor(hex ?: "#d9a441")) }.getOrDefault(Vari.aurinko)

/** Kuka katsoo? Verkossa profiilit palvelimelta, ilman verkkoa viimeksi haettu lista ja paikallinen PIN-tarkistus. */
@Composable
fun ProfiilitRuutu() {
    val api = LocalApi.current
    val nav = LocalNav.current
    val kuvat = LocalKuvat.current
    val paikallinen = LocalContext.current.app.paikallinen
    val scope = rememberCoroutineScope()
    var profiilit by remember { mutableStateOf<List<JSONObject>?>(null) }
    var virhe by remember { mutableStateOf<String?>(null) }
    var pinFor by remember { mutableStateOf<JSONObject?>(null) }
    var yritys by remember { mutableStateOf(0) }
    // alpha.7 (päätös 10.11.2026, B): sormenjälki tai kasvot PIN-koodin sijaan. `tarjous` = profiili ja juuri
    // syötetty PIN, kun kysytään "Avataanko jatkossa sormenjäljellä tai kasvoilla?".
    val ctx = LocalContext.current
    val bio = remember { Biometria(ctx) }
    var tarjous by remember { mutableStateOf<Pair<JSONObject, String>?>(null) }

    LaunchedEffect(yritys) {
        virhe = null
        if (Istunto.offline) {
            profiilit = paikallinen.profiilit()
            return@LaunchedEffect
        }
        api.leaveProfile()
        Istunto.profiili = null
        profiilit = try {
            api.profiles().objects().also { paikallinen.tallennaProfiilit(org.json.JSONArray(it)) }
        } catch (e: Exception) {
            virhe = Teksti.profiilejaEiSaatu
            null
        }
    }

    fun avattu(id: String) {
        paikallinen.viimeProfiili = id
        Istunto.profiili = id
        pinFor = null
        nav.vain(if (Istunto.offline) Ruutu.Lataukset else Ruutu.Koti)
    }

    fun valitse(p: JSONObject, pin: String?, biometrialla: Boolean = false) {
        val id = p.getString("id")
        if (Istunto.offline) {
            if (p.optBoolean("hasPin")) {
                when (paikallinen.tarkistaPin(id, pin.orEmpty())) {
                    true -> Unit
                    false -> { virhe = Teksti.vaaraPin; return }
                    null -> { virhe = Teksti.pinEiTarkistettavissa; pinFor = null; return }
                }
            }
            pinFor = null
            Istunto.profiili = id
            nav.vain(Ruutu.Lataukset)
            return
        }
        scope.launch {
            try {
                api.selectProfile(id, pin)
                if (pin != null) paikallinen.tallennaPin(id, pin)
                if (pin != null && !biometrialla && bio.kaytettavissa() && !bio.kaytossa(id) && !bio.kieltaytynyt(id)) {
                    // Profiili on jo auki palvelimella; kysytään biometria ennen siirtymistä etusivulle.
                    pinFor = null
                    tarjous = p to pin
                    return@launch
                }
                avattu(id)
            } catch (e: ApiException) {
                virhe = when (e.code) {
                    "pin_required" -> { pinFor = p; null }
                    // PIN vaihtui palvelimella: tallennettu ei enää kelpaa, kysytään uusi (ja biometria uudelleen).
                    "wrong_pin" -> if (biometrialla) {
                        bio.poista(id)
                        pinFor = p
                        Teksti.bioPinVaihtui
                    } else {
                        Teksti.vaaraPinYrityksia(e.body?.optInt("remaining") ?: 0)
                    }
                    "locked" -> { pinFor = null; Teksti.profiiliLukittu }
                    "reauth_required" -> { pinFor = null; Teksti.tuoreKirjautuminen }
                    else -> Teksti.profiiliEiAuennut
                }
            } catch (e: Exception) {
                virhe = Teksti.yhteysVirhe
            }
        }
    }

    tarjous?.let { (p, pin) ->
        val id = p.getString("id")
        AlertDialog(
            onDismissRequest = {},
            title = { Text(Teksti.bioTarjousOtsikko) },
            text = { Text(Teksti.bioTarjous(p.optString("name"))) },
            confirmButton = {
                TextButton(onClick = {
                    scope.launch {
                        bio.tallenna(ctx, id, pin, Teksti.bioOtsikko(p.optString("name")), Teksti.peruuta)
                        tarjous = null
                        avattu(id)
                    }
                }) { Text(Teksti.bioKylla) }
            },
            dismissButton = { TextButton(onClick = { bio.kieltaydy(id); tarjous = null; avattu(id) }) { Text(Teksti.bioEiKiitos) } },
        )
    }

    /** Profiilin napautus: biometria, jos se on tälle profiilille käytössä, muuten PIN-ikkuna. */
    fun napautus(p: JSONObject) {
        virhe = null
        val id = p.getString("id")
        if (!bio.kaytettavissa() || !bio.kaytossa(id)) {
            pinFor = p
            return
        }
        scope.launch {
            when (val r = bio.avaa(ctx, id, Teksti.bioOtsikko(p.optString("name")), Teksti.kaytaPinia)) {
                is Biometria.Tulos.Ok -> valitse(p, r.pin, biometrialla = true)
                Biometria.Tulos.Mitatoity -> { virhe = Teksti.bioMitatoity; pinFor = p }
                else -> pinFor = p
            }
        }
    }

    pinFor?.let { p ->
        PinDialogi(p.optString("name"), virhe, onPeruuta = { pinFor = null; virhe = null }) { pin -> valitse(p, pin) }
    }

    Column(
        Modifier.fillMaxSize().safeDrawingPadding().padding(24.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(24.dp, Alignment.CenterVertically),
    ) {
        Text(if (Istunto.offline) Teksti.kukaKatsooOffline else Teksti.kukaKatsoo, style = MaterialTheme.typography.headlineMedium, color = Vari.lumi)
        val lista = profiilit
        if (lista == null && virhe == null) Text(Teksti.ladataan, color = Vari.kuura)
        if (lista != null && lista.isEmpty()) Text(Teksti.profiilejaEiTallessa, color = Vari.kuura, textAlign = TextAlign.Center)
        FlowRow(horizontalArrangement = Arrangement.spacedBy(24.dp, Alignment.CenterHorizontally), verticalArrangement = Arrangement.spacedBy(24.dp)) {
            lista.orEmpty().forEach { p ->
                val lukittu = p.optBoolean("locked")
                Column(
                    Modifier.clickable(enabled = !lukittu) { if (p.optBoolean("hasPin")) napautus(p) else valitse(p, null) },
                    horizontalAlignment = Alignment.CenterHorizontally,
                ) {
                    Box(Modifier.size(96.dp).clip(CircleShape).background(vari(p.str("avatarColor"))), contentAlignment = Alignment.Center) {
                        val avatar = p.str("avatar")
                        if (avatar != null) {
                            AsyncImage(api.url(avatar), imageLoader = kuvat, contentDescription = null, contentScale = ContentScale.Crop, modifier = Modifier.fillMaxSize())
                        } else {
                            Text(p.optString("name").take(1).uppercase(), fontSize = 40.sp, color = Color(0xFF14110A))
                        }
                    }
                    Spacer(Modifier.height(8.dp))
                    Text(p.optString("name"), color = if (lukittu) Vari.kuura else Vari.lumi)
                    if (p.optBoolean("hasPin")) Text("PIN", style = MaterialTheme.typography.labelSmall, color = Vari.kuura)
                }
            }
        }
        if (pinFor == null && virhe != null) Text(virhe!!, color = Vari.puolukka, textAlign = TextAlign.Center)
        if (Istunto.offline) {
            OutlinedButton(onClick = { Istunto.offline = false; nav.vain(Ruutu.Kaynnistys) }) { Text(Teksti.yritaYhteytta) }
        } else if (virhe != null && lista == null) {
            Button(onClick = { yritys++ }) { Text(Teksti.yritaUudelleen) }
        }
    }
}

@Composable
internal fun PinDialogi(nimi: String, virhe: String?, onPeruuta: () -> Unit, onHyvaksy: (String) -> Unit) {
    var pin by remember { mutableStateOf("") }
    AlertDialog(
        onDismissRequest = onPeruuta,
        title = { Text(Teksti.pinOtsikko(nimi)) },
        text = {
            Column {
                OutlinedTextField(
                    value = pin,
                    onValueChange = { v -> if (v.length <= 6 && v.all { it.isDigit() }) pin = v },
                    singleLine = true,
                    visualTransformation = PasswordVisualTransformation(),
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.NumberPassword),
                )
                if (virhe != null) Text(virhe, color = Vari.puolukka, style = MaterialTheme.typography.bodySmall)
            }
        },
        confirmButton = { TextButton(enabled = pin.length >= 4, onClick = { val p = pin; pin = ""; onHyvaksy(p) }) { Text(Teksti.avaa) } },
        dismissButton = { TextButton(onClick = onPeruuta) { Text(Teksti.peruuta) } },
    )
}

/**
 * alpha.5: osoite selaimeen. `/liita`-linkit avaavat nyt Media-sovelluksen (App Links), joten oman liittämisen
 * hyväksyntäsivu avataan nimenomaan selaimeen: muuten linkki palaisi tähän sovellukseen.
 */
fun avaaSelaimessa(ctx: android.content.Context, url: String) {
    val intent = Intent(Intent.ACTION_VIEW, Uri.parse(url)).addCategory(Intent.CATEGORY_BROWSABLE).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
    val pm = ctx.packageManager
    val yleinen = Intent(Intent.ACTION_VIEW, Uri.parse("https://example.org/")).addCategory(Intent.CATEGORY_BROWSABLE)
    val oletus = pm.resolveActivity(yleinen, android.content.pm.PackageManager.MATCH_DEFAULT_ONLY)?.activityInfo?.packageName
    val selain = oletus?.takeIf { it != ctx.packageName && it != "android" }
        ?: pm.queryIntentActivities(yleinen, 0).map { it.activityInfo.packageName }.firstOrNull { it != ctx.packageName }
    if (selain != null) intent.setPackage(selain)
    runCatching { ctx.startActivity(intent) }
}
