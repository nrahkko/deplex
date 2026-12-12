package io.github.nrahkko.deplex.mobile.ui

import android.content.Context
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import java.util.Locale

/**
 * alpha.3 (kuten TV beta.29): käyttöliittymän tekstit valitulla kielellä. Valinta tallentuu tähän laitteeseen.
 * Lukeminen Composessa tilaa kieltä, joten vaihto päivittää näkymät heti. Pohjoissaame on mukana
 * luonnoskäännöksinä (12.12.2026); sanasto on tarkistettu.
 */
val Teksti: TekstitFi get() = Kielet.nykyinen

data class KieliTieto(val koodi: String, val nimi: String, val tekstit: TekstitFi)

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
    private val valittu: KieliTieto get() = tila ?: kaikki[0]
    val nykyinen: TekstitFi get() = valittu.tekstit
    val koodi: String get() = valittu.koodi

    /** Oletus: puhelimen kieli, jos se on tuettu; muuten suomi. */
    fun lataa(c: Context) {
        val k = prefs(c).getString("kieli", null) ?: Locale.getDefault().language.let { if (it == "no" || it == "nn") "nb" else it }
        kaikki.find { it.koodi == k }?.let { tila = it }
    }

    fun aseta(c: Context, k: String) {
        val uusi = kaikki.find { it.koodi == k } ?: return
        prefs(c).edit().putString("kieli", k).apply()
        tila = uusi
    }

    private fun prefs(c: Context) = c.getSharedPreferences("kieli", Context.MODE_PRIVATE)
}

/** Suomi: pohja. Muut kielet perivät tämän, joten puuttuva käännös näkyy suomeksi. */
open class TekstitFi {
    // Deplex: palvelimen osoite (julkinen versio kysyy sen ensimmäisellä käynnistyksellä).
    open val palvelinOtsikko = "Palvelimen osoite"
    open val palvelinOhje = "Kirjoita Deplex-palvelimesi osoite, esimerkiksi media.example.org."
    open val palvelinJatka = "Jatka"
    open val palvelinKokeillaan = "Yhdistetään…"
    open val palvelinVirheellinen = "Osoite ei kelpaa. Käytä muotoa media.example.org (https)."
    open val palvelinEiDeplex = "Osoitteessa ei vastaa Deplex-palvelin."
    open val palvelinVaihda = "Vaihda palvelin"
    // Yleiset
    open val ladataan = "Ladataan…"
    open val yritaUudelleen = "Yritä uudelleen"
    open val verkkoEiAvautunut = "Palvelimen sivu ei avautunut. Tarkista yhteys ja yritä uudelleen."
    open val takaisin = "Takaisin"
    open val peruuta = "Peruuta"
    open val sulje = "Sulje"
    open val poista = "Poista"
    open val avaa = "Avaa"
    open val yhteysVirhe = "Yhteys ei onnistunut."
    open val moottoriAlhaalla = "Mediapalvelin ei ole juuri nyt käytettävissä."
    open val virhe = "Jokin meni vikaan. Yritä uudelleen."
    open val ilmoitaBugi = "Ilmoita bugi"

    // Päävalikko
    open val koti = "Koti"
    open val haku = "Haku"
    open val kirjasto = "Kirjasto"
    open val tv = "TV"
    open val ladatut = "Ladatut"
    open val muut = "Muut"

    // Lyhenteet ja koot
    open val kausiLyh = "K"
    open val jaksoLyh = "J"
    open fun tunnitMin(t: Int, m: Int) = "$t t $m min"
    open fun min(m: Int) = "$m min"
    open fun gt(g: Double) = "%.1f Gt".format(g)
    open fun mt(m: Long) = "$m Mt"

    // Soitin
    open fun toistoEiKaynnistynyt(tila: Int) = "Toisto ei käynnistynyt ($tila)."
    open val toistoKeskeytyi = "Toisto keskeytyi."
    open val aani = "Ääni"
    // alpha.13 (ydin 1.7): Media-television kaukosäädin.
    open val tekstitys = "Tekstitys"
    open val eiTekstitysta = "Ei tekstitystä"
    open fun raita(i: Int) = "Raita $i"
    open val seuraavaksi = "Seuraavaksi"
    open fun alkaa(s: Int) = "Alkaa $s s kuluttua"
    open val toistaNyt = "Toista nyt"
    open val latausEiLoytynyt = "Latausta ei löytynyt."
    open val ladattuEiToistu = "Ladatun tiedoston toisto epäonnistui. Poista lataus ja lataa uudelleen."
    open val ohitaMainos = "Ohita mainos"
    open val ohitaAlkutunnus = "Ohita alkutunnus"
    open val ohitaLopputekstit = "Ohita lopputekstit"
    open val ohitaKertaus = "Ohita kertaus"
    open val ohitettuMainos = "Mainos ohitettu"
    open val ohitettuAlkutunnus = "Alkutunnus ohitettu"

    // Suora TV
    open val kanavat = "Kanavat"
    open val ohjelmaopas = "Ohjelmaopas"
    open val kanavatEiLatautuneet = "Kanavien lataus epäonnistui."
    open val opasEiLatautunut = "Opasta ei saatu haettua."
    open fun kanavaEiAvautunut(tila: Int) = "Kanava ei avautunut ($tila)."
    open fun avataanKanavaa(nimi: String) = "Avataan kanavaa $nimi…"
    open val lahetysKeskeytyi = "Lähetys keskeytyi."
    open val yksityisetKanavat = "Yksityiset kanavat"
    open val yksityisetAvaa = "Avaa PIN-koodilla"
    open fun yksityisetAuki(klo: String) = "Auki klo $klo asti · napauta lukitaksesi"
    open val yksityisetLukittu = "Liian monta väärää yritystä. Yksityinen PIN on lukittu hetkeksi."
    open fun pinYrityksia(n: Int) = "Väärä PIN-koodi. Yrityksiä jäljellä $n."

    // Vikailmoitus
    open val vikaOtsikko = "Ilmoita bugista tai viasta"
    open val vikaKysymys = "Mikä meni vikaan?"
    open val vikaLisaa = "Kerro lisää (valinnainen)"
    open val vikaLiitaTekniset = "Liitä tekniset tiedot"
    open val vikaTeknisetOhje = "Laite, näyttö, toiston tila ja viimeisimmät virheet. Ei salasanoja eikä katseluhistoriaa."
    open val laheta = "Lähetä"
    open val lahetetaan = "Lähetetään…"
    open val vikaKiitos = "Kiitos! Ilmoitus on vastaanotettu."
    open val vikaKiitosOhje = "Ylläpitäjä näkee sen ja korjaa vian mahdollisuuksien mukaan."
    open val vikaLiikaa = "Olet lähettänyt useita ilmoituksia tunnin sisällä. Yritä myöhemmin."
    open val vikaEpaonnistui = "Lähetys ei onnistunut. Yritä uudelleen."

    /** Vikailmoituksen valinnat (koodi → nimi, selite); koodit kuten ytimessä. */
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
        "muu" to ("Jokin muu" to "Kerro lisää tekstikentässä"),
        "kanava" to ("Kanava tai ohjelmaopas" to "Kanava ei aukea tai ohjelmatiedot väärin"),
    )

    // Kohde ja lataus
    open fun lataaOtsikko(o: String) = "Lataa: $o"
    open val alkuperainen = "Alkuperäinen"
    open val laatu1080Arvio = "1080p (noin 8 Mbit/s)"
    open val laatu720Arvio = "720p (noin 4 Mbit/s)"
    open fun noinKoko(k: String) = "noin $k"
    open val kokoSellaisenaan = "tiedoston koko sellaisenaan, voi olla useita Gt"
    open val vainWifi = "Lataa vain Wi-Fi-verkossa"
    open fun vapaataTilaa(k: String) = "Vapaata tilaa $k"
    open val lataa = "Lataa"
    open val tilaLadattu = "Ladattu"
    open fun tilaLadataan(p: Int) = "Ladataan $p %"
    open val tilaJonossa = "Jonossa"
    open val tilaPysaytetty = "Pysäytetty"
    open val tilaEpaonnistui = "Epäonnistui"
    open val tilaPoistetaan = "Poistetaan"
    open val tilaOdottaa = "Odottaa"
    open val kohdeEiLatautunut = "Kohteen lataus epäonnistui."
    open val latausAloitettu = "Lataus aloitettu. Näet edistymisen Ladatut-välilehdellä."
    open fun latauksiaEiAlkanut(n: Int) = "$n lataus(ta) ei alkanut. Tarkista yhteys."
    open fun jaksoja(n: Int) = "$n jaksoa"
    open val jatka = "Jatka"
    open val toista = "Toista"
    open val poistaLataus = "Poista lataus"
    open val peruutaLataus = "Peruuta lataus"
    open val lataaNappi = "⬇ Lataa"
    open val omaLista = "Oma lista"
    open val lataaKausi = "⬇ Lataa koko kausi"
    open val samassaSarjassa = "Samassa sarjassa"
    open val samankaltaisia = "Samankaltaisia"

    // Selaus
    open val etusivuEiLatautunut = "Etusivun lataus epäonnistui."
    open val avaaLataukset = "Avaa lataukset"
    open val jatkaKatselua = "Jatka katselua"
    open val kirjastotEiLatautuneet = "Kirjastojen lataus epäonnistui."
    open val latausEpaonnistui = "Lataus epäonnistui."
    open val tyhjaKirjasto = "Tyhjä kirjasto."
    open val hakuEpaonnistui = "Haku epäonnistui."
    open val hakuVihje = "Hae elokuvia ja sarjoja"
    open val eiTuloksia = "Ei tuloksia."

    // Ladatut
    open val poistetaankoLataus = "Poistetaanko lataus?"
    open fun laitteella(kaytetty: String, vapaa: String) = "Laitteella $kaytetty · vapaata $vapaa"
    open val eiYhteyttaLyh = " · ei yhteyttä"
    open val eiLatauksia = "Ei latauksia. Avaa elokuva tai jakso ja paina Lataa, niin voit katsoa sen ilman verkkoa."
    open val alkuperainenPieni = "alkuperäinen"
    open val latausEpaonnistuiPoista = "Lataus epäonnistui. Poista ja yritä uudelleen verkossa."

    // Muut (asetukset)
    open val kirjaudutaankoUlos = "Kirjaudutaanko ulos tältä laitteelta?"
    open val kirjauduUlosSelite = "Laite poistetaan Deplexin laitelistalta ja ladatut kohteet jäävät laitteelle, mutta niitä ei voi katsoa ennen uutta liittämistä."
    open val kirjauduUlos = "Kirjaudu ulos"
    open val poistetaankoKaikki = "Poistetaanko kaikki lataukset?"
    open val poistetaankoKaikkiSelite = "Kaikki tälle laitteelle ladatut elokuvat ja jaksot poistetaan."
    open val poistaKaikki = "Poista kaikki"
    open val yhteys = "Yhteys"
    open val eiYhteyttaLadatutToimivat = "Ei yhteyttä palvelimeen. Ladatut kohteet toimivat normaalisti."
    open val yritaYhteytta = "Yritä yhteyttä uudelleen"
    open val profiili = "Profiili"
    open val vaihdaProfiilia = "Vaihda profiilia"
    open val toistolaatu = "Toistolaatu verkosta"
    open val laatuAuto = "Automaattinen (kotona alkuperäinen, muualla 1080p)"
    open val laatu720Saasto = "720p (säästää dataa)"
    open val lataukset = "Lataukset"
    open val oletuslaatu = "Oletuslaatu latauksille"
    open val poistaKaikkiLataukset = "Poista kaikki lataukset"
    open val laite = "Laite"
    open fun nimi(n: String) = "Nimi: $n"
    open fun versio(v: String) = "Versio $v"
    open val kirjauduUlosLaitteelta = "Kirjaudu ulos tältä laitteelta"
    open val kieli = "Kieli"
    open val apua = "Apua"
    open val ilmoitaBugiSelite = "Kerro, jos jokin ei toimi. Ilmoitus menee ylläpitäjälle."

    // Kirjautuminen ja profiilit
    open fun palvelinVirhe(tila: Int) = "Palvelin ei vastaa oikein ($tila)."
    open val eiYhteyttaMediaan = "Ei yhteyttä Deplexiin."
    open val voitKatsoaLadattuja = " Voit katsoa ladattuja kohteita."
    open val palvelimeenEiYhteytta = "Palvelimeen ei saada yhteyttä."
    open val liittaminenHylattiin = "Liittäminen hylättiin."
    open val koodiVanheni = "Koodi vanheni."
    open val liitaLaite = "Liitä laite Deplexiin"
    open val hyvaksyKoodi = "Hyväksy tämä koodi Deplexissä:"
    open val avaaHyvaksyntasivu = "Avaa hyväksyntäsivu"
    open val kopioiKoodi = "Kopioi koodi"
    open val pariOhje = "Kirjaudu hyväksyntäsivulla ja paina Hyväksy. Palaa sitten tähän, sovellus jatkaa itse."
    open val uusiKoodi = "Uusi koodi"
    open val haetaanKoodia = "Haetaan koodia…"
    open val profiilejaEiSaatu = "Profiileja ei saatu haettua."
    open val vaaraPin = "Väärä PIN-koodi."
    open val pinEiTarkistettavissa = "PIN-koodia ei voi tarkistaa ilman yhteyttä. Avaa sovellus kerran verkossa ja anna PIN."
    open fun vaaraPinYrityksia(n: Int) = "Väärä PIN-koodi ($n yritystä jäljellä)."
    open val profiiliLukittu = "Profiili on lukittu hetkeksi."
    open val tuoreKirjautuminen = "Tähän tarvitaan tuore kirjautuminen: avaa Deplex selaimessa."
    open val profiiliEiAuennut = "Profiilin avaus epäonnistui."
    open val kukaKatsoo = "Kuka katsoo?"
    open val kukaKatsooOffline = "Kuka katsoo? (ei yhteyttä)"
    open val profiilejaEiTallessa = "Profiileja ei ole tallessa. Yhdistä verkkoon ja yritä uudelleen."
    open fun pinOtsikko(nimi: String) = "PIN-koodi: $nimi"
    // alpha.7: sormenjälki tai kasvot (päätös 10.11.2026, B)
    open val bioTarjousOtsikko = "Sormenjälki tai kasvot"
    open val bioKylla = "Kyllä"
    open val bioEiKiitos = "Ei kiitos"
    open val kaytaPinia = "Käytä PIN-koodia"
    open val bioPinVaihtui = "PIN-koodi on vaihtunut. Syötä uusi PIN-koodi."
    open val bioMitatoity = "Puhelimen sormenjäljet tai kasvot muuttuivat. Syötä PIN-koodi kerran, niin voit ottaa avauksen uudelleen käyttöön."
    open val bioUnohda = "Unohda sormenjälki- ja kasvoavaukset"
    open val bioUnohdettu = "Sormenjälki- ja kasvoavaukset poistettu tästä puhelimesta."
    open fun bioTarjous(nimi: String) = "Avataanko profiili $nimi jatkossa sormenjäljellä tai kasvoilla? PIN-koodi toimii edelleen."
    open fun bioOtsikko(nimi: String) = "Avaa profiili $nimi"

    // Toista telkkarissa (alpha.4)
    open val toistaTelkkarissa = "Toista telkkarissa"
    open val paivitaLista = "Päivitä"
    open val haetaanTelkkareita = "Haetaan televisioita…"
    open val eiTelkkareita = "Lähellä ei ole televisioita. Avaa Deplex televisiossa samassa Wi-Fi-verkossa."
    open val mediaTelkkari = "Deplex-televisio"
    open val avaaMediaTelkkarissa = "Deplex-televisiosi ei näy nyt. Avaa Deplex televisiossa, niin se tulee listaan."
    open val odotetaanTelkkaria = "Lähetetään televisioon…"
    open val hyvaksyTelkkarissa = "Jos televisio kysyy, hyväksy pyyntö television ruudulla."
    open val telkkariHylkasi = "Televisiossa hylättiin pyyntö."
    open val telkkariEiVastannut = "Televisiossa ei vastattu pyyntöön ajoissa."
    open val telkkariToinenPyynto = "Televisiossa odottaa jo toinen pyyntö. Yritä hetken päästä."
    open val telkkariLiianMonta = "Liian monta pyyntöä. Odota hetki."
    open val telkkariPoistui = "Televisio ei ole enää näkyvissä. Onko Deplex yhä auki televisiossa?"
    open val telkkariEiVastaa = "Televisio ei vastaa. Onko se päällä?"
    open val telkkariEiOnnistunut = "Toisto televisiossa ei onnistunut."
    open val telkkariToistaa = "Toistaa"
    open val telkkariTauolla = "Tauolla"
    open val telkkariAloittaa = "Aloitetaan…"
    open val telkkariValmis = "Valmiina"
    open val tauko = "Tauko"
    open val lopetaTelkkarissa = "Lopeta telkkarissa"
    open val mediaTelkkariOhjaus = "Tauko ja kelaus television kaukosäätimellä."
    open val telkkariToistoPaattyi = "Toisto televisiossa päättyi."
    open fun toistaa(nimi: String) = "Toistaa: $nimi"
    open fun kaytossa(profiili: String) = "Käytössä: $profiili"

    // Kirjaudu televisioon ja päivitykset (alpha.5)
    open val kirjauduTelkkariin = "Kirjaudu televisioon"
    open val tvKoodiOhje = "Paina televisiossa Kirjaudu ja kirjoita sen näyttämä koodi tähän. Voit myös skannata television QR-koodin puhelimen kameralla."
    open val tvKoodiKentta = "Television koodi"
    open val tvKoodiEiLoydy = "Koodia ei löytynyt tai se on vanhentunut. Tarkista koodi televisiosta."
    open val tvKoodiLiikaa = "Liian monta väärää koodia. Odota hetki."
    open val tvKoodiEiTasta = "Tätä koodia ei voi hyväksyä puhelimesta. Avaa Deplex selaimessa."
    open val tvKoodiVirhe = "Hyväksyntä ei onnistunut."
    open val tvKoodiHylatty = "Hylätty. Televisio palaa kioskiin."
    open val hyvaksy = "Hyväksy"
    open val hylkaa = "Hylkää"
    open val paivitykset = "Päivitykset"
    open val paivitysOtsikko = "Päivitys valmiina"
    open val paivitysLupa = "Android kysyy ensimmäisellä kerralla luvan asentaa sovelluksia Deplexistä."
    open val paivitaNyt = "Päivitä nyt"
    open val myohemmin = "Myöhemmin"
    open val paivitysAjanTasalla = "Sovellus on ajan tasalla."
    open val paivitysVirhe = "Päivityksen haku ei onnistunut."
    open val paivitysEiTarkistettu = "Päivityksiä ei ole vielä tarkistettu."
    open val tarkistaPaivitykset = "Tarkista päivitykset"
    open val salliAsennus = "Salli asennus"
    open fun tvKoodiHyvaksytty(nimi: String) = "Valmis. $nimi avaa Deplexin tililläsi. Valitse profiili televisiosta."
    open fun tvKoodiTavallinen(nimi: String) = "$nimi ei ole kioskitelevisio. Uusi laite liitetään tiliin selaimessa (Deplex), ja se vaatii kirjautumisen."
    open fun tvKoodiEriVerkko(nimi: String) = "$nimi on kioskitelevisio, mutta et ole samassa verkossa sen kanssa. Yhdistä samaan Wi-Fi-verkkoon tai hyväksy selaimessa kirjautumalla."
    open fun tvKoodiKysymys(nimi: String, profiili: String) = "Avataanko $nimi tililläsi? Televisiossa valitaan profiili, ja PIN-koodilliset profiilit kysyvät PIN-koodin."
    open fun tvKoodiVieras(min: Int) = if (min % 60 == 0) "Televisio palaa kioskiin, kun sitä ei ole käytetty ${min / 60} tuntiin, tai kun televisiossa valitaan Palaa kioskiin." else "Televisio palaa kioskiin, kun sitä ei ole käytetty $min minuuttiin, tai kun televisiossa valitaan Palaa kioskiin."
    open fun paivitysValmis(versio: String) = "Uusi versio $versio on ladattu."
    open fun paivitysLadataan(versio: String) = "Ladataan versiota $versio…"
    open fun paivitysAsennetaan(versio: String) = "Asennetaan versiota $versio…"
    // 0.31.0: päivityskysymyksen muutoslista
    open val mitaUutta = "Mitä uutta"
    open fun nykyinenVersio(versio: String) = "Nykyinen versio: $versio"
    open fun osio(nimi: String) = when (nimi) {
        "added" -> "Lisätty"; "changed" -> "Muutettu"; "fixed" -> "Korjattu"; "removed" -> "Poistettu"
        "security" -> "Tietoturva"; else -> "Huomioitavaa"
    }

    // Palvelut, toiveet, traileri ja kaikki asetukset (alpha.6)
    open val palvelut = "Palvelut"
    open val vainKotona = "Toimii vain kotona."
    open val naytaKaikki = "Näytä kaikki"
    open val toiveOdottaa = "Odottaa hyväksyntää"
    open val toiveHyvaksytty = "Hyväksytty, tulossa"
    open val toiveHylatty = "Hylätty"
    open val toiveKirjastossa = "Kirjastossa"
    open val sarja = "Sarja"
    open val elokuva = "Elokuva"
    open val toivo = "Toivo"
    open val katso = "Katso"
    open val toivottu = "Toivottu"
    open val eiToivottavissa = "Ei toivottavissa"
    open val toiveEiOnnistunut = "Toive ei mennyt perille."
    open val toiveetOhje = "Puuttuuko jotain? Toivo, niin se tulee kirjastoon hyväksynnän jälkeen."
    open val omatToiveet = "Omat toiveet"
    open val selva = "Selvä"
    open val toivoMediaan = "Toivo Deplexiin"
    open val traileri = "Traileri"
    open val katsottuMerkitty = "Katsottu ✓"
    open val merkitseKatsotuksi = "Merkitse katsotuksi"
    open val kaikkiAsetukset = "Kaikki asetukset"
    open val kaikkiAsetuksetSelite = "Profiilit, PIN-koodit, etusivun rivit ja ylläpito ovat selaimessa. Selain kysyy kirjautumisen."
    open val avaaSelaimessa = "Avaa selaimessa"
    open fun toiveSaapui(nimi: String) = "Toiveesi $nimi on nyt kirjastossa."
    open fun toiveHylattiin(nimi: String, syy: String?) = "Toiveesi $nimi hylättiin" + (syy?.let { ": $it" } ?: ".")

    // Musiikki (alpha.6)
    open val albumit = "Albumit"
    open val esittajatOtsikko = "Esittäjät"
    open val sekoitaKaikki = "Sekoita kaikki"
    open val sekoita = "Sekoita"
    open val toistaKaikki = "Toista kaikki"

    // Uutuusilmoitukset (alpha.9, ydin 1.3)
    open val uutuusIlmoitukset = "Uutuusilmoitukset"
    open val uutuusSelite = "Deplex ilmoittaa, kun kirjastoon tulee uutta. Puhelin tarkistaa uutuudet itse muutaman tunnin välein, joten ilmoitus voi tulla viiveellä. Tieto ei kulje Googlen kautta. Tilaus koskee valittua profiilia."
    open val uutuusTahanPuhelimeen = "Ilmoitukset tähän puhelimeen"
    open val uutuusLupaPuuttuu = "Ilmoitukset ovat estettyinä. Salli Deplexin ilmoitukset puhelimen asetuksista."
    open val uutuusElokuvat = "Uudet elokuvat"
    open val uutuusSarjat = "Uudet sarjat"
    open val uutuusUudetJaksot = "Uudet jaksot"
    open val uutuusSeuratuista = "Seuraamistani sarjoista"
    open val uutuusKaikista = "Kaikista sarjoista"
    open val uutuusEi = "Ei"
    open val uutuusAlbumit = "Uudet albumit"
    open val uutuusPelit = "Uudet pelit"
    open val uutuusEiHiljaista = "Ei hiljaista aikaa. Muuta selaimessa: Asetukset → Ilmoitukset."
    open fun uutuusHiljainen(alku: Int, loppu: Int) = "Hiljainen aika klo $alku–$loppu: ilmoitukset tulevat sen jälkeen. Muuta selaimessa: Asetukset → Ilmoitukset."
    open val uutuusKanava = "Uutuudet"
    open val uutuusKanavaKuvaus = "Kirjastoon tulleet elokuvat, sarjat, musiikki ja pelit"
    open val uutuusElokuva = "Uusi elokuva"
    open val uutuusSarja = "Uusi sarja"
    open val uutuusAlbumi = "Uusi albumi"
    open val uutuusPeli = "Uusi peli"
    open val uutuusKooste = "Uutta Deplexissä"
    open fun uutuusJaksoja(n: Int, sarja: String) = if (n == 1) "Uusi jakso: $sarja" else "$n uutta jaksoa: $sarja"
    open fun uutuusJakso(kausi: Int, jakso: Int) = "Kausi $kausi, jakso $jakso"
    open fun uutuusJaksot(kausi: Int, alku: Int, loppu: Int) = "Kausi $kausi, jaksot $alku–$loppu"
    open fun uutuusJaksojaKaudella(kausi: Int, n: Int) = "Kausi $kausi: $n jaksoa"
    open fun uutuusKaudet(alku: Int, loppu: Int) = "Kaudet $alku–$loppu"
    open fun uutuusAlbumeja(n: Int) = "$n uutta albumia"
    open fun uutuusPeleja(n: Int) = "$n uutta peliä"
    open fun uutuusMaaraElokuvia(n: Int) = if (n == 1) "1 elokuva" else "$n elokuvaa"
    open fun uutuusMaaraSarjoja(n: Int) = if (n == 1) "1 sarja" else "$n sarjaa"
    open fun uutuusMaaraJaksoja(n: Int) = if (n == 1) "1 jakso" else "$n jaksoa"
    open fun uutuusMaaraAlbumeja(n: Int) = if (n == 1) "1 albumi" else "$n albumia"
    open fun uutuusMaaraPeleja(n: Int) = if (n == 1) "1 peli" else "$n peliä"

    // alpha.10 (ydin 1.4): oma arvio sekä suositukset ja yksityisyys.
    open val arvioOtsikko = "Oma arvio"
    open val arvioAlas = "Ei minun juttuni"
    open val arvioYlos = "Pidin"
    open val arvioRakastin = "Rakastin"
    open val arvioVirhe = "Arviota ei saatu tallennettua."
    open val yksityisyys = "Suositukset ja yksityisyys"
    open val yksityisyysInfo = listOf(
        "Deplex ehdottaa sinulle katsottavaa omien arvioidesi (peukut kohteen sivulla) ja katselujesi perusteella. Suositukset lasketaan Deplexin palvelimella kirjaston omista tiedoista: lajityypeistä, tekijöistä, studiosta, vuosikymmenestä, maasta ja kielestä. Tietoja ei lähetetä muihin palveluihin.",
        "Arviosi ja suosituksesi näkyvät vain tälle profiilille. Niitä ei näytetä muille profiileille eikä ylläpidossa, ja ne poistuvat, kun profiili poistetaan.",
        "Ylläpitäjä näkee ylläpidon tilastoista, mitä tällä profiililla on katsottu, milloin ja millä laitteella, ellei katseludatan keruuta ole kytketty pois.",
        "Kun keruu on pois, katseluja ei tallenneta tilastoihin, aiemmin tallennetut piilotetaan niistä, eikä suosituksia tehdä. Ylläpitäjä näkee silloin profiilista vain kokonaismäärät, kuten montako toistoa on käynnissä.",
        "Tiedot ovat myös palvelimen varmuuskopioissa, joita käytetään vain palautukseen, ja poistetut tiedot häviävät niistä viiveellä. Ylläpitäjällä on palvelimeen tekninen pääsy, joten periaatteessa hän voisi lukea tiedot suoraan tietokannasta; Deplex ei näytä niitä hänelle.",
    )
    open val keruuPois = "Älä kerää katseludataa, ei räätälöityjä suosituksia"
    open val keruuPoisVihje = "Katselukohdat ja katsottu-merkinnät säilyvät, jotta Jatka katselua ja Seuraavaksi toimivat. Arvioita voi silti antaa."
    open val yksityisyysLapsi = "Lapsiprofiilin asetuksia muuttaa tilin pääprofiili selaimessa: Asetukset → Perhe → profiilin Muokkaa."
    open val poistaKatseludata = "Poista katseludata, nollaa suositukset"
    open val poistoOtsikko = "Poista katseludata ja nollaa suositukset"
    open val poistoAina = "Poistetaan heti:"
    open fun poistoTilastot(n: Int) = if (n == 1) "Ylläpidon tilastoihin tallennettu katselu (1)" else "Ylläpidon tilastoihin tallennetut katselut ($n)"
    open val poistoSuositustiedot = "Suositusten pohja: suositukset alkavat alusta, eikä aiempia katseluja käytetä niihin tai näytetä ylläpidon Jellyfin-historiassa."
    open val poistoValinnaiset = "Valitse, poistetaanko myös:"
    open fun poistoArviot(n: Int) = "Omat arviot ($n)"
    open fun poistoKohdat(n: Int) = "Katselukohdat ja katsottu-merkinnät ($n kohdetta)"
    open val poistoKohdatEiMaaraa = "Katselukohdat ja katsottu-merkinnät"
    open val poistoKohdatValittu = "Kaikki näkyy katsomattomana, ja Jatka katselua- ja Seuraavaksi-rivit tyhjenevät. Myös musiikin toistokerrat nollautuvat. Oma lista säilyy."
    open val poistoKohdatJaavat = "Katselukohdat ja katsottu-merkinnät jäävät Jatka katselua- ja Seuraavaksi-rivejä varten."
    open val poistoPeruuttamaton = "Poistoa ei voi perua."
    open val poistaNappi = "Poista"
    open val poistettu = "Katseludata poistettu, ja suositukset alkavat alusta."
    open fun nollataan(tehty: Int, yhteensa: Int) = "Katselukohtia ja katsottu-merkintöjä nollataan: $tehty/$yhteensa"
    open val nollattu = "Katselukohdat ja katsottu-merkinnät on nollattu."
    open fun nollattuVirheita(n: Int) = "Katselukohdat on nollattu, mutta $n kohdetta jäi ennalleen. Yritä uudelleen myöhemmin."

    // alpha.11 (ydin 1.5): lisämateriaalit ja kohtaukset (samat sanat kuin verkossa).
    open val lisamateriaalit = "Lisämateriaalit"
    protected open val lisaLajit: Map<String, String> = mapOf(
        "kulissit" to "Kulissien takaa", "poistettu" to "Poistettu kohtaus", "featurette" to "Featurette",
        "haastattelu" to "Haastattelu", "kohtaus" to "Kohtaus", "lyhyt" to "Lyhytelokuva", "traileri" to "Traileri",
        "klippi" to "Klippi", "muu" to "Lisämateriaali", "mokat" to "Mokat", "teaser" to "Teaser", "alkutekstit" to "Alkutekstit",
    )
    fun lisaLaji(laji: String?): String = lisaLajit[laji] ?: lisaLajit["muu"].orEmpty()
    open val youtube = "YouTube"
    open fun kausi(n: Int) = if (n == 0) "Erikoisjaksot" else "Kausi $n"
    open val kohtaukset = "Kohtaukset"
    open fun kohtaus(n: Int) = "Kohtaus $n"
    protected open val kohtausRoolit: Map<String, String> = mapOf("alkutunnus" to "Alkutunnus", "lopputekstit" to "Lopputekstit", "kertaus" to "Kertaus")
    fun kohtausRooli(rooli: String?): String? = rooli?.let { kohtausRoolit[it] }
    open val kohtauksetAuto = "Viiden minuutin välein"
    // alpha.12 (ydin 1.6): tekstityksen ajoitus ja puuttuvat jaksot (samat sanat kuin verkossa).
    open val ajoitus = "Tekstityksen ajoitus"
    open val ajoitusAiemmin = "Aiemmin"
    open val ajoitusMyohemmin = "Myöhemmin"
    open val ajoitusNollaa = "Nollaa"
    open val ajoitusHuom = "Koskee vain tätä laitetta ja tätä ohjelmaa."
    open fun puuttuu(n: Int) = if (n == 1) "1 jakso puuttuu" else "$n jaksoa puuttuu"
    open val pyydaPuuttuvat = "Pyydä puuttuvat jaksot"
    open val puuttuvatPyydetty = "Pyydetty. Jaksoja haetaan, ja ne ilmestyvät tähän latauduttuaan."
    open val puuttuvatVirhe = "Pyyntö ei onnistunut. Yritä hetken kuluttua uudelleen."
}
