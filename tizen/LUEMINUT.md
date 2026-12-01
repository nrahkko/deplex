# Media kevyt (Samsung Tizen)

Kevyt TV-käyttöliittymä vanhoille Samsung-televisioille (2018–, Tizen 4.0, Chromium 56), joilla Median
varsinainen verkkokäyttöliittymä ei käynnisty (ei ES-moduuleja, ei CSS Gridiä). Päätös C, päätös 11.11.2026.

- Paketoitu sovellus (`.wgt`): käyttöliittymä on paketissa, sisältö tulee osoitteesta `https://media.example.org`.
- Sama laiterajapinta kuin Android TV -sovelluksella: liittäminen koodilla, `Authorization: Bearer`.
- Tarkoituksella ES5, XHR ja flexbox. Ei käännösvaihetta, ei riippuvuuksia.
- Toisto television omalla soittimella (`<video>` + HLS). Palvelimelle ilmoitetaan vain H.264 + natiivi HLS,
  joten muu sisältö muunnetaan palvelimella.

## Mitä v0.1.0 osaa

Liittäminen, profiilin valinta ja PIN, Koti (jatka katselua, seuraavaksi, uusimmat), elokuva- ja sarjakirjastot,
kohteen sivu (kaudet ja jaksot), toisto (tauko, siirtyminen, jatkaminen, tekstitysvalinta), Suora TV
(kanavalista, kanavanvaihto, antennikanavien tekstitys), asetukset ja laitetiedot.

Ei vielä: haku, musiikki, TV-opas ja tallenteet, etätoisto puhelimesta, pohjoissaame ja muut kielet,
ääniraidan valinta, mainoskatkon tunnistus.

## Testaus

    python3 tizen/testi/valityspalvelin.py 8790 &      # tarjoaa sovelluksen ja välittää rajapinnan testiytimelle
    python3 tizen/testi/kevyt_e2e.py                   # kaukosäätimen näppäimillä, koko käyttöliittymä kaukosäätimen näppäimillä
    web/node_modules/.bin/acorn --ecma5 --silent tizen/js/app.js   # ES5-jäsennys

Testi ajetaan nykyisellä Chromiumilla: se todentaa logiikan ja rajapinnan, ei vanhan selaimen yhteensopivuutta.
Sen todentaa vasta koeajo televisiossa (`pakkaa.sh koe …` + `testi/koekuuntelija.py` lähiverkon koneella).

## Paketointi ja asennus

Ks. `pakkaa.sh`. Vaatii Samsung-varmenteen (tekijä + jakelija, television DUID mukana).
