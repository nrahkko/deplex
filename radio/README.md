# Radiopaja

Oma radio- ja toivepalvelin: kuuntelee suomalaisia radiokanavia, tunnistaa kappaleet
Shazamilla ja leikkaa toivotut kappaleet talteen kirjastoon, kun ne soivat radiossa.

Radiopajaa voi käyttää kahdella tavalla:

- **omana sovelluksena** omalla koneella (selainsivu `http://127.0.0.1:8787`), tai
- **moottorina** toisen palvelun takana (`RADIOPAJA_ENGINE=1`): silloin sitä käyttää vain
  toinen ohjelma rajapinnan kautta, ja tallennetut kappaleet menevät yhteiseen
  musiikkikansioon (`RADIOPAJA_LIBRARY`).

Nettihaku (toive haetaan netistä, jos se ei soi radiossa) on erillinen lisäosa. Jos se on
asennettu, sen kuvaus on tiedostossa `LATAUS.md`. Ilman lisäosaa Radiopaja toimii pelkällä
radiolla: toiveet odottavat, kunnes kappale soi.

Kaikki toimii paikallisesti. Käyttöliittymä on suomeksi.

## Käynnistys

```bash
python3 -m venv .venv
.venv/bin/pip install -r requirements.txt
PYTHONPATH=. .venv/bin/python -m radiopaja.main --port 8787
```

Avaa `http://127.0.0.1:8787`. Tarvitset `ffmpeg`-ohjelman (`brew install ffmpeg`).

Asetukset: `RADIOPAJA_CONFIG` (JSON-tiedosto) ja `RADIOPAJA_DATA` (tietohakemisto).
Ilman niitä käytetään hakemiston `data/` oletuksia.

### Ympäristömuuttujat

| Muuttuja | Merkitys |
| --- | --- |
| `RADIOPAJA_CONFIG` | asetustiedoston polku |
| `RADIOPAJA_DATA` | tietohakemisto (tietokanta, väliaikaistiedostot) |
| `RADIOPAJA_LIBRARY` | kirjastokansio; kappaleet tallentuvat muotoon `Esittäjä/Esittäjä-Kappale.m4a` |
| `RADIOPAJA_ENGINE=1` | moottoritila (ks. alla) |
| `RADIOPAJA_UI=0` | selainsivu pois (rajapinta jää) |
| `RADIOPAJA_API_KEY_FILE` | tiedosto, jossa on rajapinnan avain; jokainen `/api/`-kutsu vaatii otsakkeen `X-Radiopaja-Avain` |
| `RADIOPAJA_HOST`, `RADIOPAJA_PORT` | kuunneltava osoite ja portti |
| `RADIOPAJA_RECORDING=0` | 0.4: kappaletoiveet ja nauhoitus kanavalta pois; live-radio, opas ja podcastit toimivat (toiveiden kutsut 403) |
| `RADIOPAJA_LIVE=0` | 0.5: live-radion kuuntelu ja opas pois (403); kanavat jäävät nauhoitusta varten |
| `RADIOPAJA_PODCAST=0` | 0.5: podcastit pois (403), syötteitä ei haeta |
| `RADIOPAJA_SEED=0` | 0.4: ei aloituskanavia tyhjään kantaan (käyttäjä lisää kanavat itse) |
| `RADIOPAJA_SEED_PODCASTS=URL[,URL…]` | 0.6: esimerkkipodcastit; kukin lisätään kerran, ylläpitäjän poistamaa ei palauteta (oletus tyhjä) |
| `RADIOPAJA_SHAZAM=0` | 0.4: tunnistus pois; vain kanavan oma kappaletieto (ICY), seuranta ei ota näytteitä, skannaus ja tutka 409 |

Avain luetaan tiedostosta eikä ympäristömuuttujasta, jotta se ei näy prosessilistassa eikä
kontin tiedoissa. Jos avaintiedostoa ei voi lukea, rajapinta hylkää kaikki kutsut
(paitsi `/api/health`) — se ei aukea vahingossa ilman avainta.

## Toiveen kulku (0.2)

1. **Kirjastossa jo?** Jos kappale on jo kirjastossa, toive valmistuu heti.
2. **Soiko juuri nyt?** Jos seuranta tietää kappaleen soivan nyt jollain kanavalla, se
   leikataan heti talteen.
3. **Odottaa radiosta** (`waiting`): muuten toive jää odottamaan. Kun jollain kanavalla
   vaihtuu kappale, Radiopaja vertaa sitä odottaviin toiveisiin ja nauhoittaa osuman.
   Samaa kappaletta samalta kanavalta ei yritetä uudelleen heti epäonnistuneen leikkeen
   jälkeen (jäähy).
4. **Nettihaku** (vain jos lisäosa on asennettu ja toiveella on lupa): kun radio-odotus
   (`radio_wait_hours`, oletus 24 h) on kulunut, toive siirtyy nettihakuun. Hakuja on
   päivässä rajallisesti (`download_daily_limit`, oletus 5); loput odottavat seuraavaa päivää
   ja voivat sillä välin vielä osua radiossa.
5. **Luovutus**: toive, joka ei ole valmistunut `wish_max_days` vuorokaudessa (oletus 14),
   merkitään epäonnistuneeksi.

Moottoritilassa toiveella ei ole nettihaun lupaa oletuksena: sen antaa toiveen tekijä
(`allow_download`), esimerkiksi ylläpitäjän hyväksyntä toisessa palvelussa.

### Laatutarkistus

Radioleike verrataan kappaleen tunnettuihin kestoihin (iTunes-haun versiot, lyhin ja pisin).
Selvästi vajaa leike (alle 60 % lyhimmästä versiosta) hylätään, eikä se päädy kirjastoon;
toive jää odottamaan seuraavaa soittokertaa. Hieman lyhyt tai selvästi pitkä leike
tallennetaan, mutta merkitään tarkistettavaksi ("Valmis, tarkista: …"). Leikettä ei
koskaan lyhennetä automaattisesti, koska radioversio voi aidosti poiketa albumiversiosta.
Tarkistuksen saa pois asetuksella `quality_check`.

## Kuuntelu tarpeen mukaan

Oletuksena (`monitor_mode: "demand"`) kanavia kuunnellaan vain, kun jokin niitä tarvitsee:
toive odottaa radiota, käynnissä on skannaus tai radar, tai joku kysyi "mitä nyt soi".
Muulloin virrat ovat kiinni, eikä Shazamia kutsuta. Viimeisen tarpeen päätyttyä kuuntelu
jatkuu vielä `demand_linger_seconds` (oletus 300 s), jotta seuraava toive saa valmiin
puskurin.

Kanavat, jotka kertovat itse soivan kappaleen (ICY-tieto, jossa on esittäjä ja kappale),
eivät tarvitse Shazam-näytteitä: niiden tieto riittää `icy_trust_seconds` sekunnin ajan
(oletus 420). Shazam näytteistää vain kanavat, jotka eivät kerro kappaletta itse.
Asetuksella `monitor_mode: "always"` saa vanhan, jatkuvan kuuntelun takaisin.

## Live-radio ja opas (0.3)

- `GET /api/guide?rows=8`: päällä olevat kanavat, mitä soi nyt (kanavan oma tieto tai tunnistus, ikä sekunteina) ja
  mitä soi äsken. Historiaan kirjataan vain kappaleet (esittäjä + nimi); se säilyy `history_days` (oletus 7).
- `POST /api/demand {"seconds": 300}`: kanavat kuunteluun hetkeksi (30–900 s), esim. kun opas on auki, jotta tieto
  pysyy tuoreena.
- `GET /api/channels/{id}/listen`: kanavan suora lähetys sellaisenaan (ICY-metatiedot riisuttuina, HLS puretaan
  AAC:ksi). Enintään `listen_max` (4) kuuntelua yhtä aikaa.

## Podcastit (0.3)

Tilaus syötteen osoitteella (`POST /api/podcasts {"url": ...}`). Syötteet tarkistetaan `podcast_poll_hours` välein
(3 h), ja uusimmat `podcast_keep` (10) jaksoa ladataan kansioon `RADIOPAJA_PODCASTS` (ei musiikkikirjastoon).
Vanhemmat ladatut jaksot poistetaan, kun uusia tulee. Jakso enintään `podcast_max_mb` (500). Moottoritilassa jokainen
osoite tarkistetaan, myös uudelleenohjauksen kohde. Rajapinta: `GET /api/podcasts`, `DELETE /api/podcasts/{id}`,
`POST /api/podcasts/{id}/refresh`, `GET /api/podcasts/{id}/episodes`, `GET /api/podcasts/{id}/cover`,
`GET /api/episodes/{id}/audio` (osittainen lataus tuettu).

## Moottoritila

`RADIOPAJA_ENGINE=1` on tarkoitettu ajoon toisen palvelun takana. Silloin:

- polut ja ulkoiset osoitteet (`download_dir`, `library_dir`, `radio_recorder_base`,
  `contact`) lukitaan: niitä ei voi muuttaa rajapinnasta
- kanavan osoite ei saa johtaa sisäverkkoon (yksityiset, mesh- ja paikalliset osoitteet
  hylätään; poikkeukset asetuksella `allowed_hosts`)
- kopiointi palvelimen levylle ja rajapinnan ohjesivu (`/api/docs`) ovat poissa
- toiveilla ei ole nettihaun lupaa ilman erillistä lupaa

Käynnistyksen asetuksia (`data_dir`, `host`, `port`, `engine`, `ui`, `allowed_hosts`) ei voi
muuttaa rajapinnasta missään tilassa.

## Seuranta

Käynnistyksen yhteydessä alkaa seuranta (`monitor_on_start`, oletus päällä), joka
tunnistaa kuuntelussa olevilla kanavilla soivaa musiikkia (ks. Kuuntelu tarpeen mukaan). Se kirjaa osumat "Nyt soi" -näkymään ja tekee
automaattisen talteenoton mahdolliseksi (`auto_grab`, oletus päällä): jos toivottu
kappale soi jo jollain kanavalla, se nauhoitetaan heti eikä vasta kanavia kierrettäessä.

Seuranta ja toiveet käyttävät samaa Shazam-työsäiettä. Toiveen näytteet menevät
jonossa seurannan edelle, jotta toive ei odota seurannan kierrosta.

Seurannan näyte odottaa jonossa korkeintaan 75 s. Jos Shazam rajoittaa kutsuja,
jono tyhjennetään odottamalla, ja jonossa odottavien seurantanäytteiden
määräaikaa siirretään odotuksen verran — muuten juuri rajoituksen aikana otetut
näytteet vanhenisivat ja kanavalta jäisi kierros väliin.

Seuranta pitää kanavan "nyt soi" -tiedon tuoreena myös silloin, kun sama kappale
soi edelleen: Shazam ei tunnista samaa kappaletta joka kierroksella, ja vanhentunut
aikaleima katkaisisi sekä automaattisen talteenoton että radar-haun. Näytteet
kirjoitetaan monoina 22 kHz:iin (neljäsosa wav-koosta), poistetaan heti
tunnistuksen jälkeen ja yli 10 minuuttia vanhat näytteet (esim. keskeytyneen
tunnistuksen jäänteet) siivotaan kahden minuutin välein, joten tmp-kansio pysyy
tyhjänä myös pitkässä ajossa. Rikkinäinen näyte kirjataan varoituksena eikä
pysäytä seurantaa, samoin kuin tunnistus, joka ei ehtinyt valmistua.

Pitkä näytekin voi jäädä vaille osumaa, jos kanavalla on puheohjelma: silloin
lokaan kirjataan tieto kanavalta korkeintaan kymmenen minuutin välein.

Jos kanava ei ole auennut kahteen kertaan peräkkäin (klassinen, puhe, hiljainen
lähetys), sen näyte pitenee 22 sekuntiin; viiden peräkkäisen hutiin päättyvän
kierroksen jälkeen 40 sekuntiin (`LONGEST_WINDOW`), koska juonto ja mainokset
eivät mahdu 22 sekuntiin. Pidempi näyte ei maksa lisäkutsuja, vain hieman
purkuaikaa, ja se palautuu lyhyeksi heti kun tunnistus onnistuu.

Kerrallaan käynnissä on enintään kaksi näytettä ja jonossa enintään neljä
(`MAX_INFLIGHT`, `MAX_PENDING`). Käynnistyksen jälkeen puskurien täyttyessä kaikki
kanavat eivät siis lähde yhtä aikaa, vaan kierros täydentyy muutamassa minuutissa.

Skannaus ja radar lukevat saman kirjatun tiedon: jos seuranta on tunnistanut
kanavalla soivan kappaleen äskettäin, sitä ei tunnisteta uudelleen.

Kun kerralla saa lähteä vain kaksi näytettä, kanavat kierretään kauimmin
näytteistämättömästä, jotta yksikään kanava ei jää jonon loppupäähän nälkään.

Näytteiden väli lasketaan kanavamäärästä (`kanavia × 62 s / 3`), jotta seuranta
mahtuu Shazamin kiintiöön eikä jono kasva loputtomiin: 8 kanavalla jokaiselta
kanavalta näytteistetään noin kolmen minuutin välein. Väli ei kasva yli neljän
minuutin, vaikka kanavia olisi enemmän kuin kiintiöön mahtuu mukavasti; silloin
jono kasvaa hitaimmin ja nyt soi -tieto vanhenee nopeimmin. Kanavien
vähentäminen nopeuttaa sekä seurantaa että skannausta.

## Toiveiden kesto ja palautuminen

Aikaraja `wish_timeout_seconds` (oletus 600 s) lasketaan viimeisimmästä tilan- tai
edistymismerkinnästä, ei toiveen alusta. Vahtikoira tarkistaa tilanteen 20 sekunnin välein ja
keskeyttää vain toiveen, joka ei ole edennyt mihinkään aikarajaan: toive merkitään
epäonnistuneeksi syyllä "Aikakatkaisu" ja jonopaikka vapautetaan, jotta muut toiveet eivät jää
odottamaan. Näin hidas mutta etenevä toive (esimerkiksi lataus, joka kokeilee useita
player-asiakkaita) saa jatkaa, mutta oikeasti jumiin jäänyt katkeaa. Keskeytettyä toivetta voi
yrittää uudelleen Toiveet-näkymän Yritä-napista.

Yksittäinen nauhoitusyritys voi kestää kymmeniä sekunteja: se odottaa kanavan puskuria ja
tekee Shazam-kutsuja. Siksi `capture.attempt` päivittää toiveen aikaleimaa taustasäikeellä
5 sekunnin välein koko yrityksen ajan (`capture.heartbeat`). Ilman tätä vahtikoira katkaisi
etenevän toiveen, jos aikaraja oli lyhyt — näin kävi 28.11.2026 kokeessa 45 sekunnin rajalla.

Käynnistyksen yhteydessä keskeneräiset toiveet (kaikki paitsi valmiit ja epäonnistuneet)
palautetaan jonoon. Aiemmin sammutus saattoi jättää toiveen tilaan `recording`, jossa mikään
säie ei sitä enää ajanut, ja toive roikkui ikuisesti.

## Miten tunnistus toimii

1. Jokaiselta päällä olevalta kanavalta pidetään pyörivää äänipuskuria (oletus 480 s).
2. Kun toive saapuu, kanavalta otetaan kaksi 12 sekunnin näytettä. Shazam palauttaa
   kappaleen ja sijainnin kappaleen sisällä (`song_offset`); alkuhetki on
   näytteen keskikohta miinus sijainti.
3. Alkua tarkennetaan hiljaisuudentunnistuksella, loppu etsitään seuraavasta
   pitkästä hiljaisuudesta. Jos kappale ei ehdi loppuun, tallennetaan se, mitä ehdittiin.
4. Jos kumpikaan näyte ei osu tai esittäjä on väärä, toive jää odottamaan seuraavaa
   soittokertaa (ks. Toiveen kulku).

Shazam sallii noin kolme tunnistusta minuutissa. Kaikki kutsut kulkevat yhden
työsäikeen jonon läpi liukuvalla ikkunalla, joten rajoitus ei katkaise työtä —
se vain hidastaa työtä. Skannaus ottaa ensin seurannan tuoreet osumat (ilman
uutta kutsua) ja tunnistaa itse vain loput kanavat yhdellä näytteellä. Skannauksen
ajaksi seuranta päästää irti kiintiöstä (`Monitor.hold`), joten se ei kilpaile
samasta jonosta; skannauksen päätyttyä kiintiö vapautetaan. Kahdeksalla kanavalla
skannaus kestää silti noin 3–5 minuuttia, koska kiintiö on 3 kutsua minuutissa;
kanavien vähentäminen lyhentää skannausta suoraan. Epäselvät kanavat saavat yhden
pidemmän näytteen, ja niiden kohdalla kestää kauemmin. Käyttöliittymä näyttää
kuluneen ajan ja etenemisen (`GET /api/scan`: montako kanavaa on käyty ja montako
tunnistettu), jotta odotus ei näytä jumittumiselta.

Toiveen alkuhetki lasketaan Shazamin ilmoittamasta sijainnista. Jos arvio osuu
puskurin alkuhetkeen tai sen taakse, kappale on alkanut ennen nauhoituksen alkua:
silloin alku otetaan puskurin alusta ensimmäisestä hiljaisuudesta, jotta edellisen
kappaleen häntä ei jää mukaan.

## Tunnettu ympäristöasia

Osa virroista (esim. Radio Voima) aloittaa lähetyksen tunnistetekstillä, jota
ffmpeg ei tunnista putkesta. `radio.to_wav` ja `radio.decode_pcm` päättelevät
muodon tavujonosta, antavat sen ffmpegille ja ohittavat rikkinäiset kehykset
(`-fflags +discardcorrupt`), koska puskurista leikattu ikkuna alkaa usein kesken
kehyksen. Jos muotovihje osuu väärään koodekkiin (esim. Yle-kanavan AAC-kehys
tulkitaan MP3:ksi), kirjoitus yritetään uudelleen muilla muodoilla (ilman vihjettä,
sitten aac ja mp3) ennen kuin se tulkitaan virheeksi. AAC:n ADTS-synkki etsitään
ennen MP3-arvauksia, jotta satunnainen 0xFF-tavu ei johda väärään vihjeeseen.
Jos kirjoitettu WAV jää alle 0,2 sekuntiin, se tulkitaan virheeksi.

HLS-virrat (`.m3u8`, esim. Radio Rock) eivät ole tavuvirtaa vaan soittolista
TS-palasia. `StreamReader` tunnistaa ne osoitteesta ja lukee audion ffmpegin
putkesta (`-c:a copy -f adts`), joten puskuri, leikkaus ja tunnistus toimivat
samoin kuin muillakin kanavilla. ICY-metatietoja HLS-kanavalta ei tule, joten
nyt soi -tieto syntyy yksinomaan tunnistuksesta.

Osa kanavista lähettää kappaleen otsikon kehystettynä ("Musiikkia, nu spelas
Esittäjä - Kappale", Sisuradio). `clean_meta_title` poistaa kehyksen, jotta
esittäjäksi ei jää koko lausetta ja toive osuu oikeaan kappaleeseen. Myös
YleX3M:n ja Yle Radio 1:n kaltaiset kanavat voivat lähettää otsikon muodossa
"Esittäjä - Kappale"; nyt soi -näkymä näyttää silloin otsikon sellaisenaan
eikä toista esittäjää.

Jotkin kanavat liittävät otsikon alkuun oman nimensä ja kuvauksensa
("Kaaosradio 24h Su Hard Techno/ Trance Freeform - Artisti - Kappale").
`ChannelTap._strip_channel_prefix` poistaa tunnuksen, kun se vastaa kanavan
nimeä ja päättyy sanarajaan, joten esittäjäksi jää oikea artisti.

Radio-browserin hakurojapinta vastaa 502:lla, jos User-Agent sisältää
ääkkösiä. Haku käyttää siksi omaa ASCII-muotoista agenttia (`SEARCH_UA`), ja
peililista on de1, de2 ja all (kuolleet peilit ohitetaan).

## Testit

```bash
.venv/bin/python -m pytest tests -q
```

Testit eivät käytä verkkoa: Shazam, äänen purku ja lataus on korvattu valeosumilla.

## Rakenne

| Tiedosto | Tehtävä |
| --- | --- |
| `radiopaja/radio.py` | virran luku, ICY-metat, puskuri, hiljaisuudentunnistus, kanavahaku |
| `radiopaja/audio.py` | Shazam-tunnistus ja kutsujen säännöstely |
| `radiopaja/capture.py` | kappaleen alku- ja loppuhetken päättely ja leikkaus |
| `radiopaja/recorder.py` | kanavalukijat ja jatkuva seuranta |
| `radiopaja/worker.py` | toiveiden jono, kanavajärjestys, tilat |
| `radiopaja/library.py` | kirjasto, tägit, kansikuvat, sovituslogiikka |
| `radiopaja/lataus.py` | nettihaun liitos ja päiväkiintiö; toimii myös ilman lisäosaa |
| `radiopaja/verkko.py` | kanavaosoitteiden tarkistus moottoritilassa |
| `radiopaja/nimet.py` | hakusanan ja otsikon siistiminen |
| `tools/vie_deplex.py` | vienti ilman nettihakua (ks. alla) |
| `radiopaja/api.py` | HTTP-rajapinta, skannaus ja radar |
| `static/index.html` | selainkäyttöliittymä |

## Rajapinta

`/api/channels`, `/api/scan`, `/api/now`, `/api/radar`, `/api/wishes`, `/api/tracks`,
`/api/monitor`, `/api/settings`, `/api/logs`, `/api/status`.
`POST /api/scan` palauttaa `found` (tunnistetut), `unmatched` (ääntä oli, mutta
ei tunnistunut) ja `silent` (ääntä ei tullut tai puskuria ei ollut). `GET /api/scan`
kertoo käynnissä olevan skannauksen etenemisen (`running`, `done`, `total`, `found`,
`seconds`). Yhden
kanavan rikkinäinen näyte ei kaada koko skannausta, vaan kirjautuu varoituksena
ja kanava päätyy `unmatched`-listaan.

`GET /api/channels` antaa jokaiselle kanavalle `now`-tiedon lisäksi `now_age`
(sekunteja viimeisestä tunnistuksesta), jotta käyttöliittymä voi merkitä
yli 10 minuuttia vanhan tiedon vanhentuneeksi sen sijaan että näyttäisi sitä
tuoreena. Jos seurannan muisti on tyhjä (juuri käynnistetty), tieto luetaan
kirjatusta rivistä ikineen — muuten käyttöliittymä näyttäisi tyhjää myös niillä
kanavilla, joilta on tunnistettu jotain äskettäin.
`GET /api/radar?term=Esittäjä+-+Kappale` kertoo, alkaako kappale soida jollain
kanavalla annetun ajan sisällä — se lukee seurannan tunnistuksia, ei tee uusia
Shazam-kutsuja.
Kappaleen toisto `GET /api/tracks/{id}/stream`, lataus `GET /api/tracks/{id}/download`.

Kanavahaku (`POST /api/channels/search`) etsii ensin nimen perusteella ja
täydentää tulosta genremerkinnöillä, koska monen kanavan nimi ei sisällä
lajityyppiä (esim. "jazz").

`GET /api/monitor` kertoo seurannan tilan (`monitor`, `mode`, `listening`, `reason`) eikä
muuta mitään; kytkentä tehdään `POST /api/monitor`. Toiveen voi luoda kentillä
`allow_download`, `radio_wait_hours` (0–720) ja `origin`. `GET /api/health` vastaa aina
ilman avainta.

## Vienti ilman nettihakua

```bash
python3 tools/vie_deplex.py /polku/vientiin
```

Kopioi Radiopajan ilman nettihaun lisäosaa (`downloader.py`, `watcher.py`, `api_lataus.py`,
niiden testit, `LATAUS.md`) ja ilman selainsivua. Vienti tarkistaa, ettei jäljelle jääneissä
tiedostoissa mainita lisäosan työkaluja tai henkilötietoja, ja ajaa testit viedyssä
hakemistossa. Jos tarkistus löytää jotain, vienti keskeytyy eikä jätä keskeneräistä
hakemistoa.
