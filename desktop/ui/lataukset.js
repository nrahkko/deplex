// 0.29.0: sovelluksen oma Lataukset-sivu. Näyttää offline-lataukset myös ilman verkkoa ja toistaa ne mpv:llä
// sovelluksen kansiosta. Katselukohta tallentuu laitteeseen; palvelimen sivu lähettää sen palvelimelle, kun verkko palaa.
(function () {
  const fi = (navigator.language || '').toLowerCase().startsWith('fi');
  // Pohjoissaame: luonnoskäännökset 12.12.2026 (sanasto tarkistettu).
  const se = (navigator.language || '').toLowerCase().startsWith('se');
  const t = se
    ? {
      otsikko: 'Viežžamat',
      offline: 'Ii oaččo oktavuođa bálvái. Vižžon filmmat ja oasit doibmet fierpmádaga haga.',
      valmis: (n) => (n === 1 ? 'Gárvvis mátkái: 1 viežžan' : `Gárvvis mátkái: ${n} viežžama`),
      tyhja: 'Eai leat viežžamat. Filmma dahje oasi siiddus lea Viečča mátkái -boallu.',
      toista: 'Čuojat',
      poista: 'Sihko',
      yhdista: 'Laktás bálvái',
      soi: 'Čuojaha mpv:in…',
      jatkuu: (a) => `Joatká sajis ${a}`,
      katsottu: 'Geahččon',
      kesken: (p) => `Viežžamin ${p} %`,
      pysaytetty: 'Gaskan: joatkke viežžama bálvá siiddus',
      puuttuu: 'Jávkan: viečča ođđasit bálvá siiddus',
      virhe: 'Viežžan ii lihkostuvvan',
      gt: 'GB',
      mt: 'MB'
    }
    : fi
    ? {
        otsikko: 'Lataukset',
        offline: 'Palvelimeen ei saada yhteyttä. Ladatut elokuvat ja jaksot toimivat ilman verkkoa.',
        valmis: (n) => (n === 1 ? 'Valmis matkalle: 1 lataus' : `Valmis matkalle: ${n} latausta`),
        tyhja: 'Ei latauksia. Elokuvan tai jakson sivulla on Lataa matkalle -painike.',
        toista: 'Toista',
        poista: 'Poista',
        yhdista: 'Yhdistä palvelimeen',
        soi: 'Toistetaan mpv:llä…',
        jatkuu: (a) => `Jatkuu kohdasta ${a}`,
        katsottu: 'Katsottu',
        kesken: (p) => `Ladataan ${p} %`,
        pysaytetty: 'Kesken: jatka latausta palvelimen sivulla',
        puuttuu: 'Kadonnut: lataa uudelleen palvelimen sivulla',
        virhe: 'Lataus epäonnistui'
      }
    : {
        otsikko: 'Downloads',
        offline: 'Cannot reach the server. Downloaded films and episodes work without a connection.',
        valmis: (n) => (n === 1 ? 'Ready for travel: 1 download' : `Ready for travel: ${n} downloads`),
        tyhja: 'No downloads. A film or episode page has a Download for travel button.',
        toista: 'Play',
        poista: 'Remove',
        yhdista: 'Connect to the server',
        soi: 'Playing in mpv…',
        jatkuu: (a) => `Continues from ${a}`,
        katsottu: 'Watched',
        kesken: (p) => `Downloading ${p} %`,
        pysaytetty: 'Unfinished: resume on the server page',
        puuttuu: 'Missing: download again on the server page',
        virhe: 'Download failed'
      };
  document.documentElement.lang = se ? 'se' : fi ? 'fi' : 'en';
  const invoke = window.__TAURI_INTERNALS__.invoke;
  const $ = (id) => document.getElementById(id);
  $('otsikko').textContent = t.otsikko;
  $('yhdista').textContent = t.yhdista;
  $('tyhja').textContent = t.tyhja;
  const offline = new URLSearchParams(location.search).has('offline');
  const koko = (b) => (b >= 1e9 ? `${(b / 1e9).toFixed(1)} ${fi ? 'Gt' : 'GB'}` : `${Math.max(1, Math.round(b / 1e6))} ${fi ? 'Mt' : 'MB'}`);
  const aika = (s) => {
    s = Math.floor(s);
    const h = Math.floor(s / 3600), m = Math.floor((s % 3600) / 60), x = s % 60;
    return (h ? `${h}:${String(m).padStart(2, '0')}` : `${m}`) + `:${String(x).padStart(2, '0')}`;
  };
  let toistettava = null;
  let ajastin = null;

  function virhe(e) {
    $('virhe').textContent = String(e);
    $('virhe').hidden = false;
  }

  async function piirra() {
    let lista;
    try {
      lista = await invoke('lataukset_lista');
    } catch (e) {
      virhe(e);
      return;
    }
    const l = lista.lataukset.slice().sort((a, b) => b.lisatty - a.lisatty);
    const valmiit = l.filter((x) => x.tila === 'valmis');
    $('tila').textContent = offline ? t.offline : valmiit.length ? `${t.valmis(valmiit.length)} (${koko(valmiit.reduce((s, x) => s + x.koko, 0))})` : '';
    $('tila').classList.toggle('ok', !offline && valmiit.length > 0);
    $('tyhja').hidden = l.length > 0;
    const ul = $('lista');
    ul.textContent = '';
    for (const x of l) {
      const li = document.createElement('li');
      li.dataset.lataus = x.tila;
      // Juliste on sovelluksen kansiossa, jota sivu ei lue suoraan: tilalla pelkkä paikka.
      li.appendChild(document.createElement('span')).className = 'kuva';
      const teksti = document.createElement('div');
      const nimi = document.createElement('div');
      nimi.className = 'nimi';
      nimi.textContent = x.sarja ? `${x.sarja}: ${x.nimi}` : x.nimi;
      const meta = document.createElement('div');
      meta.className = 'meta';
      const osat = [];
      if (x.tila === 'valmis') {
        osat.push(koko(x.koko));
        if (x.katsottu) osat.push(t.katsottu);
        else if (x.kohta > 0) osat.push(t.jatkuu(aika(x.kohta)));
      } else if (x.tila === 'ladataan' || x.tila === 'jonossa') {
        osat.push(t.kesken(x.koko ? Math.floor((x.ladattu / x.koko) * 100) : 0));
      } else if (x.tila === 'puuttuu') {
        osat.push(t.puuttuu);
      } else if (x.tila === 'virhe') {
        osat.push(t.virhe);
      } else {
        osat.push(t.pysaytetty);
      }
      meta.textContent = osat.join(' · ');
      teksti.append(nimi, meta);
      li.appendChild(teksti);
      const napit = document.createElement('div');
      napit.className = 'napit';
      if (x.tila === 'valmis') {
        const b = document.createElement('button');
        b.type = 'button';
        b.textContent = t.toista;
        b.dataset.lataukset = 'toista';
        b.onclick = () => toista(x);
        napit.appendChild(b);
      }
      const p = document.createElement('button');
      p.type = 'button';
      p.className = 'toissijainen';
      p.textContent = t.poista;
      p.dataset.lataukset = 'poista';
      p.onclick = async () => {
        try {
          await invoke('lataus_poista', { avain: x.avain });
        } catch (e) {
          virhe(e);
        }
        piirra();
      };
      napit.appendChild(p);
      li.appendChild(napit);
      ul.appendChild(li);
    }
  }

  async function toista(x) {
    try {
      await invoke('lataus_toista', { avain: x.avain });
    } catch (e) {
      virhe(e);
      return;
    }
    toistettava = x.avain;
    $('soi').textContent = t.soi;
    $('soi').hidden = false;
    clearInterval(ajastin);
    // mpv:n kohta talteen muutaman sekunnin välein ja lopussa.
    ajastin = setInterval(async () => {
      let tila;
      try {
        tila = await invoke('mpv_tila');
      } catch {
        return;
      }
      if (tila.aika > 0) {
        const loppu = !tila.kaynnissa && tila.kesto > 0 && tila.aika >= tila.kesto - 30;
        await invoke('lataus_kohta', { avain: toistettava, sekunnit: tila.aika, loppu }).catch(() => {});
      }
      if (!tila.kaynnissa) {
        clearInterval(ajastin);
        toistettava = null;
        $('soi').hidden = true;
        piirra();
      }
    }, 3000);
  }

  $('yhdista').onclick = () => invoke('palvelin_avaa').catch(virhe);
  piirra();
  setInterval(() => {
    if (!toistettava) piirra();
  }, 4000);
})();
