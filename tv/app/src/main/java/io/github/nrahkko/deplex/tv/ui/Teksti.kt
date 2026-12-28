package io.github.nrahkko.deplex.tv.ui

import android.content.Context
import io.github.nrahkko.deplex.tv.BuildConfig
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import java.time.format.DateTimeFormatter
import java.util.Locale

/**
 * Käyttöliittymän tekstit valitulla kielellä. beta.29 (päätös 1.11.2026, vikailmoitus d11b2c92): kieli valitaan
 * aloitusruuduissa ja Asetuksissa (KieliRivi), ja valinta tallentuu tähän televisioon (laitekohtainen).
 * Lukeminen Composessa tilaa kieltä, joten vaihto päivittää näkymät ilman uudelleenkäynnistystä.
 */
val Teksti: TekstitFi get() = Kielet.nykyinen

data class KieliTieto(val koodi: String, val nimi: String, val tekstit: TekstitFi, val pilotti: Boolean = false)

/** Kielet sovitussa järjestyksessä. Pohjoissaame valikossa beta.32:sta (tarkistettu 2.11.2026). */
object Kielet {
    val kaikki: List<KieliTieto> by lazy {
        listOf(
            KieliTieto("fi", "Suomi", TekstitFi()),
            KieliTieto("en", "English", TekstitEn),
            KieliTieto("se", "Davvisámegiella", TekstitSe),
            KieliTieto("sv", "Svenska", TekstitSv),
            KieliTieto("nb", "Norsk", TekstitNb),
            KieliTieto("de", "Deutsch", TekstitDe),
            KieliTieto("zh", "中文（普通话）", TekstitZh),
        )
    }
    private var tila by mutableStateOf<KieliTieto?>(null)
    /**
     * Kieli, kunnes televisiossa valitaan toinen: rakennusasetus (`lang`), muuten television oma valikkokieli (0.44.0,
     * kuten Samsung-sovelluksessa), muuten englanti.
     */
    private val oletus: KieliTieto by lazy {
        val koodi = BuildConfig.DEFAULT_LANG.ifEmpty { jarjestelmankieli(Locale.getDefault().language) }
        kaikki.find { it.koodi == koodi } ?: kaikki.first { it.koodi == "en" }
    }

    /** Androidin kielikoodi sovelluksen koodiksi (norjan molemmat kirjakielet ja vanha "no" → nb). */
    fun jarjestelmankieli(koodi: String): String = koodi.lowercase().let { if (it == "no" || it == "nn") "nb" else it }
    /** Tähän televisioon tallennettu kieli; vieraan tilapäinen valinta palautuu tähän. */
    private var tallennettu: KieliTieto? = null
    private val valittu: KieliTieto get() = tila ?: oletus
    val nykyinen: TekstitFi get() = valittu.tekstit
    val koodi: String get() = valittu.koodi

    /** Valikon kielet: pilotit vain, jos ne on jo valittu. */
    val valikko: List<KieliTieto> get() = kaikki.filter { !it.pilotti || it.koodi == koodi }

    /** Tallennettu valinta; ilman sitä `oletus`. */
    fun lataa(c: Context) {
        val k = prefs(c).getString("kieli", null)
        kaikki.find { it.koodi == k }?.let { tila = it; tallennettu = it }
    }

    fun aseta(c: Context, k: String) {
        val uusi = kaikki.find { it.koodi == k } ?: return
        prefs(c).edit().putString("kieli", k).apply()
        tila = uusi
        tallennettu = uusi
    }

    /** 0.44.0: kioskin vieraan valinta vain tämän käynnin ajaksi, ei tallennu televisioon. */
    fun asetaTilapainen(k: String) {
        tila = kaikki.find { it.koodi == k } ?: return
    }

    /** Vieraan lopetus: takaisin televisioon tallennettuun kieleen. */
    fun palautaTallennettu() {
        tila = tallennettu
    }

    /** Kielen otsikko kaikilla kielillä, jotta rivin tunnistaa lukematta suomea (ei käännetä). */
    const val RIVIN_OTSIKKO = "Kieli · Language · Giella · Språk · Sprache · 语言"

    private fun prefs(c: Context) = c.getSharedPreferences("kieli", Context.MODE_PRIVATE)
}

/** Tiedostojen kolmikirjaimiset kielikoodit (myös vanhat "ger", "fre") Androidin kaksikirjaimisiksi. */
private val LYHYET: Map<String, String> by lazy {
    Locale.getISOLanguages().associateBy { k -> runCatching { Locale.forLanguageTag(k).isO3Language }.getOrDefault(k) } + mapOf(
        "alb" to "sq", "arm" to "hy", "baq" to "eu", "bur" to "my", "chi" to "zh", "cze" to "cs", "dut" to "nl", "fre" to "fr", "geo" to "ka",
        "ger" to "de", "gre" to "el", "ice" to "is", "mac" to "mk", "may" to "ms", "per" to "fa", "rum" to "ro", "slo" to "sk", "wel" to "cy",
    )
}

/** 0.44.0: kielen nimi halutulla kielellä ("unkari"); null = kielen oma kieli. Tuntemattomalle koodille null. */
fun kielenNimi(koodi: String, kielella: Locale?): String? {
    val k = koodi.lowercase().substringBefore('-')
    val l = Locale.forLanguageTag(LYHYET[k] ?: k)
    return l.getDisplayLanguage(kielella ?: l).takeIf { it.isNotBlank() && !it.equals(l.language, ignoreCase = true) }
}

/** Suomi: pohja. Muut kielet perivät tämän, joten puuttuva käännös näkyy suomeksi. */
open class TekstitFi {
    // beta.29: kieli, päivämäärät ja kellonajat.
    open val locale: Locale = Locale.forLanguageTag("fi")
    open val kloKuvio = "HH.mm"
    open val paivaKloKuvio = "EEE d.M. 'klo' HH.mm"
    val klo: DateTimeFormatter by lazy { DateTimeFormatter.ofPattern(kloKuvio, locale) }
    val paivaKlo: DateTimeFormatter by lazy { DateTimeFormatter.ofPattern(paivaKloKuvio, locale) }
    /** 0.44.0: laadun lasku hitaalla yhteydellä. */
    open fun laatuLaski(taso: String) = "Yhteys on hidas: laatu $taso"
    open val kieliOhje = "Kieli tallentuu tähän televisioon. Elokuvien ja sarjojen nimet ja kuvaukset näkyvät palvelimen kielellä."
    open val televisio = "Televisio"
    open fun televisioMalli(malli: String) = "Televisio ($malli)"
    open val qrKoodi = "QR-koodi"

    // 0.44.0: sivupalkki sekä kirjaston järjestys, kategoria ja ikä.
    open val koti = "Koti"
    open val jarjestys = "Järjestys"
    open val kategoria = "Kategoria"
    open val ika = "Ikä"
    open val tyhjenna = "Tyhjennä"
    open val eiOsumia = "Ei osumia näillä valinnoilla."
    open val kirjastoTyhja = "Kirjasto on tyhjä."
    open fun elokuvia(n: Int) = if (n == 1) "1 elokuva" else "$n elokuvaa"
    open fun sarjoja(n: Int) = if (n == 1) "1 sarja" else "$n sarjaa"
    open fun videoita(n: Int) = if (n == 1) "1 video" else "$n videota"
    /** Elokuvan tai jakson kesto. */
    open fun kesto(h: Int, min: Int) = if (h > 0) "$h t $min min" else "$min min"
    /** Kausi ja jakso lyhyesti ("K2 J5"); jompikumpi voi puuttua. */
    open fun jaksoTunnus(k: Int?, j: Int?) = tunnus("K", "J", k, j)
    protected fun tunnus(kausi: String, jakso: String, k: Int?, j: Int?) = listOfNotNull(k?.let { "$kausi$it" }, j?.let { "$jakso$it" }).joinToString(" ")
    /** "nimi|nousevan suunnan nimi|laskevan suunnan nimi" järjestyksessä name, year, added, rating, length. */
    open val jarjestykset = listOf(
        "Nimi|A–Ö|Ö–A",
        "Julkaisuvuosi|vanhin ensin|uusin ensin",
        "Lisätty|vanhin ensin|uusin ensin",
        "Arvostelu|heikoin ensin|paras ensin",
        "Pituus|lyhin ensin|pisin ensin",
    )
    /** Samassa järjestyksessä kuin `KATEGORIAT` ja `IAT` (KirjastoRuutu.kt). */
    open val kategoriat =
        "Scifi-komedia|Romanttinen komedia|Toimintakomedia|Sotadraama|Kauhukomedia|Animaatio|Dokumentti|Draama|Fantasia|Historia|Jännitys|Kauhu|Komedia|Länkkäri|Lapset|Musiikki|Mysteeri|Perhe|Rikos|Romanssi|Scifi|Seikkailu|Sota|Toiminta|Tosi-TV"
    open val iat = "Lapset|Teinit|Perhe|Aikuisen kanssa|K-18"

    open val sovellus = BuildConfig.APP_NAME
    /** beta.21: puhelimesta pyydetty toisto. */
    open fun etatoisto(kuka: String, mita: String) = if (mita.isBlank()) "$kuka toistaa" else "$kuka toistaa: $mita"
    // TV beta.46: lupakysely puhelimesta tulevalle toistolle.
    open fun lupaOtsikko(kuka: String) = "$kuka haluaa katsoa televisiosta"
    open fun lupaAikaa(s: Int) = "Vastaa $s s kuluessa. Takaisin hylkää."
    open val salliKerran = "Salli kerran"
    open val salliAina = "Salli aina"
    open val hyvaksy = "Hyväksy"
    open val hylkaa = "Hylkää"
    open val pariTitle = "Liitä televisio"
    open fun pariOhje(osoite: String) = "Avaa puhelimella $osoite tai lue QR-koodi ja kirjoita koodi:"
    open val pariOdottaa = "Odotetaan hyväksyntää puhelimesta…"
    open val pariHylatty = "Liittäminen hylättiin."
    open val pariVanhentui = "Koodi vanheni."
    open val pariUusi = "Uusi koodi"
    open val pariVirhe = "Palvelimeen ei saada yhteyttä."
    // Palvelimen osoite (julkinen versio ilman kiinteää osoitetta).
    open val palvelinOtsikko = "Palvelimen osoite"
    open val palvelinOhje = "Kirjoita Deplex-palvelimesi osoite, esimerkiksi media.example.org."
    open val palvelinJatka = "Jatka"
    open val palvelinKokeillaan = "Yhdistetään…"
    open val palvelinVirheellinen = "Osoite ei kelpaa. Käytä muotoa media.example.org (https)."
    open val palvelinEiDeplex = "Osoitteessa ei vastaa Deplex-palvelin."
    open val palvelinVaihda = "Vaihda palvelin"
    open val laitteenNimi = "Television nimi"
    open val aloita = "Aloita"
    open val kukaKatsoo = "Kuka katsoo?"
    open val pinOtsikko = "PIN-koodi"
    /** beta.28: numeronäppäimet. */
    open val pinNumerot = "Voit näppäillä numerot myös kaukosäätimen numeronäppäimillä."
    open val pinVaarin = "Väärä PIN-koodi."
    open fun pinYrityksia(n: Int) = "Väärä PIN-koodi. Yrityksiä jäljellä $n."
    open val pinLukittu = "Profiili on lukittu hetkeksi."
    open val pinSelaimessa = "Pääprofiilille pitää ensin asettaa PIN-koodi selaimessa."
    open val pyyhi = "Pyyhi"
    open val ok = "OK"
    open val peruuta = "Peruuta"
    open val jatkaKatselua = "Jatka katselua"
    open val seuraavaksi = "Seuraavaksi"
    open val haku = "Haku"
    open val hakuVihje = "Kirjoita nimi"
    open val eiTuloksia = "Ei tuloksia."
    open val asetukset = "Asetukset"
    // TV beta.48 (päätös 10.11.2026, vaihtoehto C): asetusten osiot samassa järjestyksessä kuin verkossa.
    open val osioProfiili = "Profiili ja ulkoasu"
    open val osioLaite = "Tämä laite"
    open val osioTurvallisuus = "Kirjautuminen ja turvallisuus"
    open val osioTuki = "Tuki"
    open val muutAsetukset = "Toisto-, tekstitys- ja muut asetukset: avaa Deplex selaimessa → Asetukset."
    open val vaihdaProfiili = "Vaihda profiilia"
    open val kirjauduUlos = "Kirjaudu ulos tältä televisiolta"
    open val kirjauduUlosOhje = "Televisio pitää liittää uudelleen. Laitteen voi poistaa myös selaimessa: Asetukset → Perhe."
    open fun versio(v: String) = "Versio $v"
    // Päivitykset (beta.23).
    open val paivitysOtsikko = "Deplex TV:n päivitys"
    open fun paivitysValmis(v: String) = "Uusi versio $v on ladattu."
    open val paivitysOhje = "Deplex sulkeutuu päivityksen ajaksi. Avaa se sen jälkeen uudelleen."
    open val paivitysLupaKysytaan = "Televisio kysyy luvan asentaa Deplexin päivityksiä. Salli se, niin jatkossa päivitykset asentuvat itsestään."
    open val paivitaNyt = "Päivitä nyt"
    open val myohemmin = "Myöhemmin"
    open val tarkistaPaivitykset = "Tarkista päivitykset"
    open val paivitysTuntematon = "Päivityksiä ei ole vielä tarkistettu."
    open val paivitysAjanTasalla = "Sovellus on ajan tasalla."
    open fun paivitysLadataan(v: String) = "Ladataan versiota $v…"
    open fun paivitysAsennetaan(v: String) = "Asennetaan versiota $v…"
    // 0.31.0: päivityskysymyksen muutoslista
    open val mitaUutta = "Mitä uutta"
    open fun nykyinenVersio(v: String) = "Nykyinen versio: $v"
    open fun osio(nimi: String) = when (nimi) {
        "added" -> "Lisätty"; "changed" -> "Muutettu"; "fixed" -> "Korjattu"; "removed" -> "Poistettu"
        "security" -> "Tietoturva"; else -> "Huomioitavaa"
    }
    open val paivitysVirhe = "Päivitys ei onnistunut. Yritetään myöhemmin uudelleen."
    open val paivitysHiljaa = "Päivitykset asentuvat itsestään, kun Deplex ei ole auki."
    open val paivitysKuitataan = "Päivitykset ladataan itsestään; asennus kuitataan kotinäkymässä."
    open val paivitysLupa = "Salli Deplexin asentaa päivitykset: Asetukset → Sovellukset → Tuntemattomat lähteet → Deplex."
    open val avaaAsetukset = "Avaa asetukset"
    open fun laite(n: String) = "Tämä televisio: $n"
    open val toista = "Toista"
    open val jatka = "Jatka"
    open val alusta = "Alusta"
    open val tuotantokaudet = "Tuotantokaudet"
    open val tekstitys = "Tekstitys"
    open val tekstitysPois = "Ei tekstitystä"
    // TV beta.43 (päätös 7.11.2026): ääniraidan valinta, kuvailutulkkaus ja kieli-ilmoitus.
    open val aaniraita = "Ääniraita"
    open val valintaOletus = "Oletus"
    open val pakotettu = "pakotettu"
    open val kokoSarja = "Koko sarja"
    open val kutenSarjassa = "kuten sarjassa"
    open val jaksoVihje = "Pidä OK pohjassa jaksossa: jakson oma ääni ja tekstitys"
    open val kuvailutulkkaus = "kuvailutulkkaus"
    open val kommenttiraita = "kommenttiraita"
    open val vainKuvailu = "Vain kuvailutulkattu ääni"
    open val aaniTuntematon = "tuntematon kieli"
    open val aaniVihjeTekstitys = "Tekstityksen voi valita ohjainriviltä."
    open fun aaniIlmoitus(kieli: String, toivotut: List<String>) = "Ääni: ${kieli.lowercase(locale)}. Ääntä toivotuilla kielillä (${toivotut.joinToString(", ") { it.lowercase(locale) }}) ei ole."
    open val ladataan = "Ladataan"
    open val moottoriAlhaalla = "Mediamoottori ei vastaa. Yritä hetken kuluttua."
    open val virhe = "Jotain meni pieleen."
    open val yrita = "Yritä uudelleen"
    open val kaikki = "Kaikki"

    // Oma lista ja jatko-osat (beta.17).
    open val omaLista = "Oma lista"
    // 0.44.0: etusivun rivit (palvelin lähettää otsikot suomeksi; samat sanat kuin Samsung-sovelluksessa).
    open val uuttaSinulle = "Uutta sinulle"
    open val sinulle = "Sinulle"
    open fun satunnaisia(sarjoja: Boolean) = if (sarjoja) "Satunnaisia sarjoja" else "Satunnaisia elokuvia"
    open fun katsomattomia(sarjoja: Boolean) = if (sarjoja) "Katsomattomia sarjoja" else "Katsomattomia elokuvia"
    open fun koskaTykkasit(nimi: String) = "Koska tykkäsit: $nimi"
    open fun koskaKatsoit(nimi: String) = "Koska katsoit: $nimi"
    open val kotiTyhja = "Ei vielä mitään näytettävää. Valitse vasemmalta kirjasto tai Suora TV."
    open val omalleListalle = "♡  Omalle listalle"
    open val omallaListalla = "♥  Omalla listalla"
    open val traileri = "▶  Traileri"
    // TV beta.49 (ydin 1.4): oma arvio (sama painike uudelleen poistaa).
    open val arvioAlas = "Ei minun juttuni"
    open val arvioYlos = "Pidin"
    open val arvioRakastin = "Rakastin"
    open val arvioVirhe = "Arviota ei saatu tallennettua."
    // Suora TV (beta.19)
    open val suoraTv = "Suora TV"
    open val eiKanavia = "Kanavia ei löytynyt."
    open val nyt = "Nyt"
    open val ohjelmatonta = "Ei ohjelmatietoja"
    open val kanavaVaihto = "▲▼ kanava · ◀ opas · numerot · OK ohjaimet"
    open val antennista = "Antennista: nettilähetys ei vastannut"
    open fun seuraavaksiKlo(klo: String, nimi: String) = "$klo  $nimi"
    // Opas ja muut kanavat (beta.22).
    open val opas = "Ohjelmaopas"
    open val opasKuvaus = "Kaikkien kanavien ohjelmat"
    open val opasVihje = "▲▼ kanava · ◀▶ ohjelma · OK katso · Takaisin"
    open val opasVihjePeitto = "▲▼ kanava · ◀▶ ohjelma · OK vaihda kanavaa · Takaisin sulkee"
    // TV beta.44: kioski.
    open val kirjaudu = "Kirjaudu"
    open val kioskiVihje = "▲ Kirjaudu ja kieli"
    open val kirjauduTitle = "Kirjaudu tälle televisiolle"
    open fun kirjauduOhje(osoite: String) =
        "Avaa puhelimella $osoite tai lue QR-koodi. Voit myös kirjoittaa koodin Deplexin asetuksissa kohtaan Liitä televisio koodilla:"
    open val kirjauduTakaisin = "Takaisin palaa suoraan TV:hen."
    open val kioskiVirittimet = "Antennikanavat ovat juuri nyt muiden katsojien käytössä. Kokeile hetken päästä tai valitse Ylen kanava."
    open val palaaKioskiin = "Palaa suoraan TV:hen"
    open fun palaaKioskiinOhje(min: Int) =
        "Kirjaa sinut ulos tältä televisiolta. Kirjautuminen päättyy myös itsestään, kun televisiota ei ole käytetty ${min / 60} tuntiin."
    // TV beta.44: ohitukset (ydin beta.46).
    open val ohitaMainos = "Ohita mainos"
    open val ohitaAlkutunnus = "Ohita alkutunnus"
    open val ohitaLopputekstit = "Ohita lopputekstit"
    open val ohitaKertaus = "Ohita kertaus"
    open val ohitettuMainos = "Mainos ohitettu"
    open val ohitettuAlkutunnus = "Alkutunnus ohitettu"
    // TV beta.45: alkuteema (selaimen sanoin).
    open val ohita = "Ohita"
    open val tiedote = "Tiedote"
    open val muutKanavat = "Muut kanavat"
    open val omatKanavat = "Omat kanavat"
    // Yksityiset kanavat (beta.31).
    open val yksityisetKanavat = "Yksityiset kanavat"
    open val yksityisetAvaa = "Avaa PIN-koodilla"
    open fun yksityisetAuki(klo: String) = "Auki klo $klo asti · OK lukitsee"
    open val yksityisetLukittu = "Liian monta väärää yritystä. Yksityinen PIN on lukittu hetkeksi."
    open val eiToistu = "Ei toistu"
    open val tulossa = "Tulossa"
    open val okKatso = "OK: katso nyt"
    open val paattynyt = "Ohjelma on jo päättynyt"
    open fun alkaaKlo(klo: String) = "Alkaa klo $klo"

    // 0.44.0: tallenteet ja ajastus.
    open val tallenteet = "Tallenteet"
    open val tallenteetKuvaus = "Tallennetut ohjelmat ja ajastukset"
    open val eiTallenteita = "Ei tallenteita. Ajasta tallennus ohjelmaoppaasta."
    open val ajastetut = "Ajastetut tallennukset"
    open val tallennusKesken = "Tallennus on vielä kesken."
    open val poistaTallenne = "Poista"
    open val vahvistaPoisto = "Vahvista poisto"
    open val tallennePoistettu = "Tallenne poistettu"
    open val poistoEiOnnistunut = "Poisto ei onnistunut"
    open val peruTallennus = "Peru tallennus"
    open val vahvistaPeruutus = "Vahvista peruutus"
    open val tallennusAjastettu = "Tallennus ajastettu"
    open val tallennusPeruttu = "Tallennus peruttu"
    open val tallennusEiOnnistunut = "Tallennus ei onnistunut"
    open val peruTallennusOk = "Tallennus ajastettu · Peru: paina OK uudelleen"
    open fun tallennaOk(klo: String) = "Alkaa klo $klo · Tallenna: paina OK uudelleen"
    open val opasVihjeTallennus = "▲▼ kanava · ◀▶ ohjelma · OK katso tai tallenna · Takaisin"
    open val eiYoutubea = "Traileria ei voi avata: televisiosta puuttuu YouTube-sovellus."
    open val samassaSarjassa = "Samassa sarjassa"
    open val samankaltaisia = "Samankaltaisia"
    // TV beta.50 (ydin 1.5): lisämateriaalit ja kohtaukset (samat sanat kuin verkossa).
    open val lisamateriaalit = "Lisämateriaalit"
    protected open val lisaLajit: Map<String, String> = mapOf(
        "kulissit" to "Kulissien takaa", "poistettu" to "Poistettu kohtaus", "featurette" to "Featurette",
        "haastattelu" to "Haastattelu", "kohtaus" to "Kohtaus", "lyhyt" to "Lyhytelokuva", "traileri" to "Traileri",
        "klippi" to "Klippi", "muu" to "Lisämateriaali", "mokat" to "Mokat", "teaser" to "Teaser", "alkutekstit" to "Alkutekstit",
    )
    fun lisaLaji(laji: String?): String = lisaLajit[laji] ?: lisaLajit["muu"].orEmpty()
    open val youtube = "YouTube"
    open fun kausi(n: Int) = if (n == 0) "Erikoisjaksot" else "Kausi $n"
    open val eiYoutubeaVideo = "Videota ei voi avata: televisiosta puuttuu YouTube-sovellus."
    open val kohtaukset = "Kohtaukset"
    open fun kohtaus(n: Int) = "Kohtaus $n"
    protected open val kohtausRoolit: Map<String, String> = mapOf("alkutunnus" to "Alkutunnus", "lopputekstit" to "Lopputekstit", "kertaus" to "Kertaus")
    fun kohtausRooli(rooli: String?): String? = rooli?.let { kohtausRoolit[it] }
    open val kohtauksetAuto = "Viiden minuutin välein"
    // TV beta.51 (ydin 1.6): tekstityksen ajoitus ja puuttuvat jaksot (samat sanat kuin verkossa).
    open val ajoitus = "Tekstityksen ajoitus"
    open val ajoitusAiemmin = "Aiemmin"
    open val ajoitusMyohemmin = "Myöhemmin"
    open val ajoitusNollaa = "Nollaa"
    open val ajoitusHuom = "Koskee vain tätä laitetta ja tätä ohjelmaa."
    open fun puuttuu(n: Int) = if (n == 1) "1 jakso puuttuu" else "$n jaksoa puuttuu"
    open val pyydaPuuttuvat = "Pyydä puuttuvat jaksot"
    open val puuttuvatPyydetty = "Pyydetty. Jaksoja haetaan, ja ne ilmestyvät tähän latauduttuaan."
    open val puuttuvatVirhe = "Pyyntö ei onnistunut. Yritä hetken kuluttua uudelleen."

    // Seuraava jakso (beta.17).
    open val katsotkoViela = "Katsotko vielä?"
    open fun alkaa(s: Int) = "Alkaa $s s kuluttua"
    open val jatkaHeti = "Jatka heti"
    open val paluuPaavalikkoon = "Paluu päävalikkoon"

    // Elokuvan versiot (beta.15): sama elokuva useana tiedostona.
    open val versio = "Versio"
    open val laatuTuntematon = "laatu ei tiedossa"
    open val nayte = "näyte"
    open fun osa(n: Int) = "osa $n"
    protected open val kielet: Map<String, String> = mapOf(
        "fin" to "Suomi", "sme" to "Saame", "eng" to "Englanti", "swe" to "Ruotsi", "nor" to "Norja", "dan" to "Tanska",
        "deu" to "Saksa", "ger" to "Saksa", "fra" to "Ranska", "fre" to "Ranska", "spa" to "Espanja", "ita" to "Italia",
        "rus" to "Venäjä", "jpn" to "Japani", "kor" to "Korea", "zho" to "Kiina", "chi" to "Kiina", "nld" to "Hollanti",
        "por" to "Portugali", "pol" to "Puola", "tur" to "Turkki", "est" to "Viro", "ukr" to "Ukraina",
    )
    protected open val puhutut: Map<String, String> = mapOf("fin" to "Suomeksi puhuttu", "sme" to "Saameksi puhuttu", "swe" to "Ruotsiksi puhuttu", "eng" to "Englanniksi puhuttu")
    fun kieli(koodi: String, puhuttu: Boolean): String =
        (if (puhuttu) puhutut[koodi] else null) ?: kielet[koodi]
            ?: kielenNimi(koodi, locale)?.replaceFirstChar { it.titlecase(locale) } ?: koodi.uppercase()

    // Vikailmoitus (beta.13). Valintojen nimet: Vikailmoitus.kt (samat koodit kuin ytimessä).
    open val ilmoitaBugi = "Ilmoita bugi"
    open val vikaOtsikko = "Ilmoita bugista tai viasta"
    open val vikaKysymys = "Mikä meni vikaan?"
    open val vikaOhje = "Valitse lähin vaihtoehto. Pelkkä valinta riittää."
    open val vikaLisaa = "Kerro lisää (valinnainen)"
    open val vikaLisaaVihje = "Paina OK kirjoittaaksesi tai puhuaksesi"
    open val vikaTekniset = "✓ Liitä tekniset tiedot"
    open val vikaEiTeknisia = "Ei teknisiä tietoja"
    open val vikaTeknisetOhje = "Laite, näyttö, ääni, verkko, toiston tila ja viimeisimmät virheet. Ei salasanoja eikä katseluhistoriaa."
    open val laheta = "Lähetä"
    open val lahetetaan = "Lähetetään…"
    open val takaisin = "Takaisin"
    open val sulje = "Sulje"
    open val vikaKiitos = "Kiitos! Ilmoitus on vastaanotettu."
    open val vikaKiitosOhje = "Ylläpitäjä näkee sen ja korjaa vian mahdollisuuksien mukaan."
    open val vikaLiikaa = "Olet lähettänyt useita ilmoituksia tunnin sisällä. Yritä myöhemmin."
    open val vikaEpaonnistui = "Lähetys ei onnistunut. Yritä uudelleen."

    /** beta.29: vikailmoituksen valinnat (koodi → nimi, selite); koodit kuten ytimessä. */
    open val valinnat: Map<String, Pair<String, String>> = mapOf(
        "ei_ala" to ("Toisto ei käynnisty" to "Musta ruutu, latausrinkula tai virheilmoitus"),
        "patkii" to ("Pätkii tai jää lataamaan" to "Toisto pysähtyy ja latautuu uudelleen"),
        "nykii" to ("Kuva nykii tai hyppii" to "Toisto jatkuu, mutta liike ei ole sulavaa"),
        "epatarkka" to ("Kuva epätarkka tai palikoita" to "Sumea kuva tai kulmikkaita palikoita"),
        "varit" to ("Värit väärin tai liian tumma" to "Haalea, tumma, vihreä tai violetti kuva"),
        "aani" to ("Ääni puuttuu, väärä tai rätisee" to "Ei ääntä, väärä kieli tai rätinää"),
        "tahdistus" to ("Ääni ja kuva eri tahdissa" to "Puhe ei osu suun liikkeisiin"),
        "tekstitys" to ("Tekstitys puuttuu tai väärin" to "Puuttuu, väärä kieli tai väärään aikaan"),
        "kelaus" to ("Kelaus tai katselukohta" to "Kelaus jumittaa tai kohta ei säily"),
        "kaatuu" to ("Sovellus kaatuu tai jumittuu" to "Sulkeutuu, jäätyy tai näyttää virheen"),
        "hidas" to ("Hidas tai ei reagoi" to "Näkymät aukeavat hitaasti tai painallus ei tee mitään"),
        "puuttuu" to ("Jotain puuttuu" to "Elokuva, jakso tai kansikuva puuttuu"),
        "kirjautuminen" to ("Kirjautuminen, profiili tai PIN" to "Liittäminen, profiilin valinta tai PIN-koodi"),
        "muu" to ("Jokin muu" to "Kerro lisää seuraavassa vaiheessa"),
        "kanava" to ("Kanava tai ohjelmaopas" to "Kanava ei aukea tai ohjelmatiedot väärin"),
    )
}
