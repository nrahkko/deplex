// 0.25.0: Deplexin TV-sovelluksen asennus. Android TV: sovellus asentaa itse (ADB kotiverkossa). Samsung: ohje
// Apps2Samsungiin ja Deplexin julkaisun yleinen .wgt-paketti. Sivu on sovelluksen oma (tv-ikkuna), ei palvelimen.
(function () {
  const fi = (navigator.language || '').toLowerCase().startsWith('fi');
  // Pohjoissaame: luonnoskäännökset 12.12.2026 (sanasto tarkistettu).
  const se = (navigator.language || '').toLowerCase().startsWith('se');
  const invoke = window.__TAURI_INTERNALS__.invoke;
  const T = se ? {
      otsikko: 'Sajáiduhte Deplexa TV:i',
      android: [
        'TV ásahusain: <b>Device Preferences → About</b>, deaddil <b>Build</b> 7 geardde (Developer options ihtet oidnosii).',
        '<b>Device Preferences → Developer options</b>: bija <b>USB debugging</b> ala. Muhtun TV:in dat lea <b>Network debugging</b> dahje <b>ADB over network</b>.',
        'TV IP-čujuhus: <b>Settings → Network & Internet</b> → du fierpmádat. Dihtor ja TV galget leat seamma ruovttufierpmádagas.',
        'Čále čujuhusa vuolábeallai ja deaddil <b>Sajáiduhte</b>. Go TV jearrá <i>Allow USB debugging?</i>, vállje <b>Always allow from this computer</b> ja <b>OK</b>.',
        'Loahpas jaddat USB debugging. Deplex ođasmuvvá dás duohko ieš, jus du bálvá juohká ođasmahttimiid.'
      ],
      osoite: 'TV IP-čujuhus',
      asenna: 'Sajáiduhte',
      androidVihje: 'Áppa vižžojuvvo Deplexa almmuhusas (veršuvdna {v}), ja dan dárkkistansubmi ja vuolláičála dárkkistuvvojit ovdal sajáiduhttima. Jus TV:s lea dušše <b>Wireless debugging</b> párrakodain, dát vuohki ii doaimma: sajáiduhte Downloader-áppain (rávvagat Deplexa TV-áppa rávvagiin).',
      samsung: [
        'Viečča almmuhusas <span class="osoite">{wgt}</span>',
        'Viečča ja sajáiduhte dihtorii <b>Apps2Samsung</b>: <span class="osoite">https://github.com/Apps2Samsung/Apps2Samsung</span>',
        'TV:s: <b>Apps</b> → deaddil <b>12345</b> → bija <b>Developer mode</b> ala → <b>Host PC IP</b> = dán dihtora čujuhus → álggat TV ođđasit.',
        'Apps2Samsungas vállje TV ja <b>Custom .wgt</b> → vižžon Deplex-páhkka → sajáiduhte. Apps2Samsung vuolláičállá páhka du TV:i.',
        'Raba Deplexa TV:s ja čále iežat bálvá čujuhusa (https).'
      ],
      samsungVihje: 'Apps2Samsung lea sierra rabas gáldokoda prográmma, man Deplex ii bajásdoala. Páhkka doaibmá Samsung-TV:in jagi 2018 (Tizen 4) rájes.',
      vaiheet: {
        ladataan: 'Viežžamin TV-áppa ja dárkkisteamen dan…',
        yhdistetaan: 'Laktása TV:i…',
        hyvaksy: 'Dohkket oktavuođa TV šearpmas (Always allow from this computer).',
        asennetaan: 'Sajáiduhttimin…',
        avataan: 'Rahpamin Deplexa TV:s…',
        valmis: 'Gárvvis. Deplex lea sajáiduhttojuvvon ja rahppojuvvon TV:s. Jaddat USB debugging dál.'
      },
      virhe: 'Sajáiduhttin ii lihkostuvvan: '
    } : fi ? {
    otsikko: 'Asenna Deplex televisioon',
    android: [
      'Television asetuksissa: <b>Laitteen asetukset → Tietoja</b>, paina <b>Koontiversio</b> 7 kertaa (kehittäjäasetukset tulevat näkyviin).',
      '<b>Laitteen asetukset → Kehittäjäasetukset</b>: <b>USB-virheenkorjaus</b> päälle. Joissain televisioissa kohta on <b>Verkkovirheenkorjaus</b> tai <b>ADB verkon kautta</b>.',
      'Television IP-osoite: <b>Asetukset → Verkko ja internet</b> → oma verkkosi. Tietokone ja televisio samassa kotiverkossa.',
      'Kirjoita osoite alle ja paina <b>Asenna</b>. Kun televisio kysyy <i>Sallitaanko virheenkorjaus?</i>, valitse <b>Salli aina tältä tietokoneelta</b> ja <b>OK</b>.',
      'Lopuksi kytke USB-virheenkorjaus pois. Deplex päivittyy jatkossa itsestään, jos palvelimesi jakaa päivitykset.'
    ],
    osoite: 'Television IP-osoite',
    asenna: 'Asenna',
    androidVihje: 'Sovellus ladataan Deplexin julkaisusta (versio {v}), ja sen tiiviste ja allekirjoitus tarkistetaan ennen asennusta. Jos televisiossa on vain <b>Langaton virheenkorjaus</b> pariliitoskoodilla, tämä tapa ei toimi: asenna Downloader-sovelluksella (ohje Deplexin TV-sovelluksen ohjeessa).',
    samsung: [
      'Lataa julkaisusta <span class="osoite">{wgt}</span>',
      'Lataa ja asenna tietokoneelle <b>Apps2Samsung</b>: <span class="osoite">https://github.com/Apps2Samsung/Apps2Samsung</span>',
      'Televisiossa: <b>Apps</b> → näppäile <b>12345</b> → <b>Developer mode</b> päälle → <b>Host PC IP</b> = tämän tietokoneen osoite → käynnistä televisio uudelleen.',
      'Apps2Samsungissa valitse televisio ja <b>Custom .wgt</b> → ladattu Deplex-paketti → asenna. Apps2Samsung allekirjoittaa paketin televisiollesi.',
      'Avaa Deplex televisiossa ja kirjoita palvelimesi osoite (https).'
    ],
    samsungVihje: 'Apps2Samsung on erillinen avoimen lähdekoodin ohjelma, jota Deplex ei ylläpidä. Paketti toimii Samsung-televisioissa vuodesta 2018 (Tizen 4) alkaen.',
    vaiheet: { ladataan: 'Ladataan TV-sovellusta ja tarkistetaan sitä…', yhdistetaan: 'Yhdistetään televisioon…', hyvaksy: 'Hyväksy yhteys television ruudulla (Salli aina tältä tietokoneelta).', asennetaan: 'Asennetaan…', avataan: 'Avataan Deplex televisiossa…', valmis: 'Valmis. Deplex on asennettu ja avattu televisiossa. Kytke USB-virheenkorjaus nyt pois.' },
    virhe: 'Asennus ei onnistunut: '
  } : {
    otsikko: 'Install Deplex on a TV',
    android: [
      'In the TV settings: <b>Device Preferences → About</b>, press <b>Build</b> 7 times (developer options appear).',
      '<b>Device Preferences → Developer options</b>: turn on <b>USB debugging</b>. On some TVs it is <b>Network debugging</b> or <b>ADB over network</b>.',
      'The TV\'s IP address: <b>Settings → Network & Internet</b> → your network. The computer and the TV must be on the same home network.',
      'Enter the address below and press <b>Install</b>. When the TV asks <i>Allow USB debugging?</i>, choose <b>Always allow from this computer</b> and <b>OK</b>.',
      'Afterwards turn USB debugging off. Deplex updates itself if your server hands out updates.'
    ],
    osoite: 'TV IP address',
    asenna: 'Install',
    androidVihje: 'The app is downloaded from the Deplex release (version {v}); its checksum and signature are checked before installing. If the TV only has <b>Wireless debugging</b> with a pairing code, this does not work: install with the Downloader app (see the Deplex TV app guide).',
    samsung: [
      'Download <span class="osoite">{wgt}</span>',
      'Download and install <b>Apps2Samsung</b> on this computer: <span class="osoite">https://github.com/Apps2Samsung/Apps2Samsung</span>',
      'On the TV: <b>Apps</b> → type <b>12345</b> → turn <b>Developer mode</b> on → <b>Host PC IP</b> = this computer\'s address → restart the TV.',
      'In Apps2Samsung choose the TV and <b>Custom .wgt</b> → the downloaded Deplex package → install. Apps2Samsung signs the package for your TV.',
      'Open Deplex on the TV and enter your server\'s address (https).'
    ],
    samsungVihje: 'Apps2Samsung is a separate open-source program that Deplex does not maintain. The package works on Samsung TVs from 2018 (Tizen 4) on.',
    vaiheet: { ladataan: 'Downloading and checking the TV app…', yhdistetaan: 'Connecting to the TV…', hyvaksy: 'Allow the connection on the TV screen (Always allow from this computer).', asennetaan: 'Installing…', avataan: 'Opening Deplex on the TV…', valmis: 'Done. Deplex is installed and open on the TV. Turn USB debugging off now.' },
    virhe: 'Installation failed: '
  };
  const $ = (id) => document.getElementById(id);
  document.documentElement.lang = se ? 'se' : fi ? 'fi' : 'en';
  document.title = T.otsikko;
  $('otsikko').textContent = T.otsikko;
  $('osoite-nimi').textContent = T.osoite;
  $('asenna').textContent = T.asenna;
  // Tekstit ovat sovelluksen omia vakioita (ei palvelimelta tai käyttäjältä), joten innerHTML on tässä turvallinen.
  const lista = (id, rivit) => { $(id).innerHTML = rivit.map((r) => '<li>' + r + '</li>').join(''); };
  invoke('tv_versio').then((v) => {
    const wgt = `https://github.com/nrahkko/deplex/releases/download/v${v}/deplex-tv-samsung-${v}.wgt`;
    lista('android-vaiheet', T.android);
    lista('samsung-vaiheet', T.samsung.map((r) => r.replace('{wgt}', wgt)));
    $('android-vihje').innerHTML = T.androidVihje.replace('{v}', v);
    $('samsung-vihje').textContent = T.samsungVihje;
  });

  const tila = $('tila'), virhe = $('virhe'), nappi = $('asenna');
  let kysely = null;
  function nayta(v) {
    tila.textContent = T.vaiheet[v] || '';
    tila.className = v === 'valmis' ? 'valmis' : '';
  }
  $('lomake').addEventListener('submit', async (e) => {
    e.preventDefault();
    virhe.hidden = true;
    nappi.disabled = true;
    nayta('ladataan');
    kysely = setInterval(() => invoke('tv_tila').then((v) => { if (v) nayta(v); }).catch(() => {}), 400);
    try {
      await invoke('tv_asenna', { osoite: $('osoite').value.trim() });
      nayta('valmis');
    } catch (err) {
      tila.textContent = '';
      virhe.textContent = T.virhe + String(err);
      virhe.hidden = false;
    } finally {
      clearInterval(kysely);
      nappi.disabled = false;
    }
  });
})();
