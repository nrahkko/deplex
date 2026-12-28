# Deplex kevyt (Samsung Tizen)

Kevyt TV-käyttöliittymä Samsung-televisioille (2018–, Tizen 4.0, Chromium 56), joilla Deplexin varsinainen
verkkokäyttöliittymä ei käynnisty (ei ES-moduuleja, ei CSS Gridiä). Englanniksi käyttöohje:
[docs/tv-app.md](../docs/tv-app.md#lightweight-app-for-older-samsung-tvs).

- Paketoitu sovellus (`.wgt`). Lataaja (`js/lataaja.js`) hakee käyttöliittymän (`app.js`, `app.css`) omalta
  Deplex-palvelimelta osoitteesta `/kevyt/`, joten sovellus päivittyy palvelimen mukana ilman uutta asennusta.
  Lataaja hyväksyy `app.js`:n vain, jos sen ensimmäinen ja viimeinen rivi ovat ennallaan. Lataajan omat muutokset
  tulevat televisioon vasta uuden paketin asennuksessa.
- Sama laiterajapinta kuin Android TV -sovelluksella: liittäminen koodilla, `Authorization: Bearer`, komentokanava.
- Tarkoituksella ES5, XHR ja flexbox. Ei käännösvaihetta, ei riippuvuuksia.
- Toisto television omalla soittimella (`<video>` + HLS). Palvelimelle ilmoitetaan vain H.264 + natiivi HLS,
  joten muu sisältö muunnetaan palvelimella (kokeiluasetukset: alkuperäinen ääni ja kuva).

## Mitä sovellus osaa

Liittäminen, profiilit ja PIN, Koti, haku, elokuva- ja sarjakirjastot (järjestys, kategoria, ikäryhmä), kohteen sivu
(ääni ja tekstitys ennen toistoa, sarjalle ja kaudelle omat, lisämateriaalit, puuttuvat jaksot, arviot), toisto (jatkaminen,
kohtaukset, tekstityksen ajoitus, seuraava jakso, laadun lasku hitaalla yhteydellä), suora TV ja ohjelmaopas, tallenteet,
etätoisto puhelimesta tai selaimesta ja seitsemän kieltä.

Ei vielä: musiikki, omat kanavat, pelit, tallennuksen ajastus ja mainoskatkon tunnistus.

## Kielet

Tekstit ovat `app.js`:n `TEKSTIT`-taulukossa: suomenkielinen teksti on avain, rivillä on muut kielet järjestyksessä
englanti, pohjoissaame, ruotsi, norja, saksa ja kiina. Uusi näkyvä teksti kulkee aina funktion `_('…')` kautta.
`testi/tekstit_testi.py` (myös CI:ssä) vaatii rivin jokaiselle tekstille. Pohjoissaameksi lisätään vain tarkistettuja tai
muualla Deplexissä jo olevia tekstejä; `0` = teksti näkyy suomeksi.

## Testaus

    web/node_modules/.bin/acorn --ecma5 --silent tizen/js/app.js   # ES5-jäsennys
    python3 tizen/testi/tekstit_testi.py                           # käännösten eheys
    sh tools/testi/kaynnista.sh                                    # testiydin
    python3 tizen/testi/valityspalvelin.py 8790 &                  # tarjoaa sovelluksen ja välittää rajapinnan testiytimelle
    python3 tizen/testi/kevyt_e2e.py                               # koko käyttöliittymä kaukosäätimen näppäimillä

Muut testit: `lataaja_e2e.py`, `opas_e2e.py`, `kieli_laatu_e2e.py`, `etatoisto_e2e.py` ja `pitkat_listat_e2e.py`
(ajetaan `tools/testi/aja_testit.sh`:n lopussa). Ne ajetaan nykyisellä Chromiumilla ja todentavat logiikan ja
rajapinnan. Vanhan moottorin puutteet (JavaScript, CSS) näkee `chromium56_e2e.py`: se käy päänäkymät läpi oikealla
Chromium 56:lla (Electron 1.6.11), ja se ajetaan käsin ennen julkaisua. Television oma videosoitin (HLS), kaukosäätimen
koodit ja nopeus todentuvat vasta koeajossa televisiossa (`pakkaa.sh koe …` + `testi/koekuuntelija.py` lähiverkon
koneella).

## Paketointi ja asennus

Ks. `pakkaa.sh`. Julkaisun yleinen paketti kysyy palvelimen osoitteen televisiossa. Oma paketti vaatii
Samsung-varmenteen (tekijä + jakelija, television DUID mukana).
