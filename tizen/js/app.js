/* Media kevyt (Tizen 4.0+, Chromium 56). Tarkoituksella ES5: ei moduuleja, ei async/await, ei ?. eikä ??.
   Rajapinta: sama laiterajapinta kuin Android TV -sovelluksella (pariliitos, Authorization: Bearer). */
(function () {
  'use strict';

  var VERSIO = '0.3.5';
  var LAHDE = window.MEDIA_KEVYT_LAHDE || 'paketti';
  var KAYNNISTETTY = Date.now();
  var BASE = typeof window.MEDIA_BASE === 'string' ? window.MEDIA_BASE : '';
  var KOE = window.MEDIA_KOE || null;
  var TICKS = 10000000;
  var CAPS = { hevc: false, av1: false, vp9: false, mkv: false, webm: false, ac3: false, eac3: false, opus: false, flac: false, hlsNative: true };
  /** Toiston kyvyt. Kokeiluasetukset (0.3.0): alkuperäinen ääni (AC-3/E-AC-3) ja kuva (HEVC) ilman muunnosta.
      `varma` = pelkkä perusjoukko (suora TV ja paluu, kun kokeilu ei toistunut). */
  function kyvyt(varma) {
    var c = {}, k;
    for (k in CAPS) c[k] = CAPS[k];
    if (!varma && muisti('alkupaani') === '1') { c.ac3 = true; c.eac3 = true; }
    if (!varma && muisti('alkupkuva') === '1') c.hevc = true;
    return c;
  }
  function kokeilu() { return muisti('alkupaani') === '1' || muisti('alkupkuva') === '1'; }

  var juuri = document.getElementById('juuri');
  var video = document.getElementById('video');
  var soitinEl = document.getElementById('soitin');
  var ilmoitusEl = document.getElementById('ilmoitus');

  var token = null;
  var me = null;
  var pino = [];
  var kohd = null;

  // ------------------------------------------------------------ apurit

  function el(tag, cls, txt) {
    var e = document.createElement(tag);
    if (cls) e.className = cls;
    if (txt !== undefined && txt !== null) e.textContent = txt;
    return e;
  }
  function lisaa(p) {
    for (var i = 1; i < arguments.length; i++) if (arguments[i]) p.appendChild(arguments[i]);
    return p;
  }
  function tyhjenna(n) { while (n.firstChild) n.removeChild(n.firstChild); }
  function muisti(k, v) {
    try {
      if (v === undefined) return window.localStorage.getItem('media.' + k);
      if (v === null) window.localStorage.removeItem('media.' + k);
      else window.localStorage.setItem('media.' + k, String(v));
    } catch (e) { /* ei tallennusta: asetukset koskevat vain tätä käynnistystä */ }
    return null;
  }
  function kaksi(n) { return n < 10 ? '0' + n : '' + n; }
  function kesto(s) {
    s = Math.max(0, Math.floor(s || 0));
    var h = Math.floor(s / 3600), m = Math.floor((s % 3600) / 60);
    return (h ? h + '.' + kaksi(m) : '' + m) + '.' + kaksi(s % 60);
  }
  function kello(iso) {
    var d = new Date(iso);
    return isNaN(d.getTime()) ? '' : kaksi(d.getHours()) + '.' + kaksi(d.getMinutes());
  }
  var ilmoitusAjastin = null;
  function ilmoita(t, ms) {
    ilmoitusEl.textContent = t;
    ilmoitusEl.className = '';
    clearTimeout(ilmoitusAjastin);
    ilmoitusAjastin = setTimeout(function () { ilmoitusEl.className = 'piilo'; }, ms || 4000);
  }

  // ------------------------------------------------------------ diagnostiikka (koeajo)

  var Diag = {
    rivit: [],
    loki: function (laji, tiedot) {
      var r = { t: Date.now(), laji: laji, d: tiedot };
      Diag.rivit.push(r);
      if (Diag.rivit.length > 200) Diag.rivit.shift();
      if (!KOE) return;
      try {
        var x = new XMLHttpRequest();
        x.open('POST', KOE, true);
        x.setRequestHeader('Content-Type', 'text/plain');
        x.send(JSON.stringify(r));
      } catch (e) { /* koepalvelin ei vastaa: ei haittaa käyttöä */ }
    },
    kyvyt: function () {
      var v = document.createElement('video');
      var tyypit = ['application/vnd.apple.mpegurl', 'application/x-mpegURL', 'video/mp4; codecs="avc1.640028, mp4a.40.2"', 'video/mp4; codecs="hvc1.1.6.L120.90"',
        'video/mp2t', 'video/webm; codecs="vp9"', 'audio/mp4; codecs="ac-3"', 'audio/mp4; codecs="ec-3"'];
      var soi = {}, mse = {};
      for (var i = 0; i < tyypit.length; i++) {
        soi[tyypit[i]] = v.canPlayType(tyypit[i]);
        mse[tyypit[i]] = !!(window.MediaSource && window.MediaSource.isTypeSupported && window.MediaSource.isTypeSupported(tyypit[i]));
      }
      var css = {};
      var c = window.CSS && window.CSS.supports ? window.CSS.supports.bind(window.CSS) : function () { return null; };
      css.grid = c('display', 'grid'); css.muuttujat = c('--a', '0'); css.sticky = c('position', 'sticky'); css.objectFit = c('object-fit', 'cover');
      var laskuri = parseInt(muisti('kaynnistykset') || '0', 10) + 1;
      muisti('kaynnistykset', laskuri);
      var tz = {};
      try {
        if (window.tizen) {
          tz.on = true;
          tz.malli = window.tizen.systeminfo.getCapability('http://tizen.org/system/model_name');
          tz.alusta = window.tizen.systeminfo.getCapability('http://tizen.org/feature/platform.version');
        }
      } catch (e) { tz.virhe = String(e && e.message || e); }
      return {
        versio: VERSIO, lahde: LAHDE, ua: navigator.userAgent, ruutu: [window.innerWidth, window.innerHeight, window.devicePixelRatio], kaynnistyksia: laskuri,
        soi: soi, mse: mse, css: css, tizen: tz, webapis: !!window.webapis,
        promise: typeof Promise, fetch: typeof window.fetch, osoite: String(location.href).slice(0, 80), tunniste: !!token
      };
    }
  };
  window.onerror = function (viesti, tiedosto, rivi) {
    Diag.loki('virhe', { viesti: String(viesti), rivi: rivi, tiedosto: String(tiedosto || '').slice(-40) });
  };

  // ------------------------------------------------------------ rajapinta

  function kutsu(metodi, polku, runko) {
    return new Promise(function (ok, virhe) {
      var x = new XMLHttpRequest();
      x.open(metodi, BASE + polku, true);
      x.setRequestHeader('Accept', 'application/json');
      if (token) x.setRequestHeader('Authorization', 'Bearer ' + token);
      if (runko) x.setRequestHeader('Content-Type', 'application/json');
      x.timeout = 30000;
      x.onload = function () {
        var js = null;
        try { js = x.responseText ? JSON.parse(x.responseText) : null; } catch (e) { js = null; }
        if (x.status >= 200 && x.status < 300) return ok(js);
        var koodi = js && js.error ? js.error : 'http_' + x.status;
        if (x.status === 401 && token && polku.indexOf('/api/laite/pariliitos') !== 0) {
          // Laite on poistettu tai tunniste vanhentunut: liitetään uudelleen.
          token = null; muisti('token', null); me = null;
          aloita();
        }
        if (x.status >= 400) Diag.loki('kutsu', { m: metodi, p: polku.split('?')[0].slice(0, 60), s: x.status, k: koodi });
        virhe({ status: x.status, koodi: koodi, data: js });
      };
      x.onerror = x.ontimeout = function () {
        Diag.loki('kutsu', { m: metodi, p: polku.split('?')[0].slice(0, 60), s: 0 });
        virhe({ status: 0, koodi: 'verkko' });
      };
      x.send(runko ? JSON.stringify(runko) : null);
    });
  }

  // Kuvat vaativat tunnisteen otsakkeessa, joten ne haetaan itse ja näytetään blob-osoitteena.
  var kuvat = { jono: [], kesken: 0, valimuisti: {}, jarjestys: [] };
  function kuva(kohde, polku, leveys) {
    if (!polku) return;
    var osoite = polku + (polku.indexOf('?') >= 0 ? '&' : '?') + 'w=' + leveys;
    if (kuvat.valimuisti[osoite]) { kohde.style.backgroundImage = 'url(' + kuvat.valimuisti[osoite] + ')'; return; }
    kuvat.jono.push({ e: kohde, u: osoite });
    // Kortti liitetään sivulle vasta kutsujan jälkeen, joten jono käsitellään seuraavalla kierroksella.
    setTimeout(kuvaJono, 0);
  }
  function kuvaJono() {
    while (kuvat.kesken < 4 && kuvat.jono.length) {
      var t = kuvat.jono.shift();
      if (!document.body.contains(t.e)) continue;
      kuvaHae(t);
    }
  }
  function kuvaHae(t) {
    kuvat.kesken++;
    var x = new XMLHttpRequest();
    x.open('GET', BASE + t.u, true);
    x.responseType = 'blob';
    if (token) x.setRequestHeader('Authorization', 'Bearer ' + token);
    x.timeout = 20000;
    x.onloadend = function () {
      kuvat.kesken--;
      if (x.status === 200 && x.response) {
        var b = URL.createObjectURL(x.response);
        kuvat.valimuisti[t.u] = b;
        kuvat.jarjestys.push(t.u);
        if (kuvat.jarjestys.length > 160) {
          var vanha = kuvat.jarjestys.shift();
          URL.revokeObjectURL(kuvat.valimuisti[vanha]);
          delete kuvat.valimuisti[vanha];
        }
        t.e.style.backgroundImage = 'url(' + b + ')';
      }
      kuvaJono();
    };
    x.send();
  }

  // ------------------------------------------------------------ kohdistus ja liikkuminen

  function kohdista(e) {
    if (!e) return;
    if (kohd && kohd !== e) kohd.classList.remove('kohd');
    kohd = e;
    e.classList.add('kohd');
    nakyviin(e);
    if (e._kohdistui) e._kohdistui();
    if (KOE) Diag.loki('kohdistus', { nakyma: pino.length ? pino[pino.length - 1].nimi : '', teksti: (e.getAttribute('data-nimi') || e.textContent || '').slice(0, 50) });
  }
  function nakyviin(e) {
    var p = e.parentNode;
    while (p && p !== document.body) {
      if (p.classList && p.classList.contains('nauha')) siirra(p, e, 'left', 'left', 'right', p._raja || [390, 1890]);
      if (p.classList && (p.classList.contains('vieri') || p.classList.contains('vierij'))) siirra(p, e, 'top', 'top', 'bottom', p._raja || [70, 1030]);
      p = p.parentNode;
    }
  }
  function siirra(sailio, e, ominaisuus, alku, loppu, raja) {
    var r = e.getBoundingClientRect();
    var nyt = parseInt(sailio.style[ominaisuus] || '0', 10) || 0;
    var perus = sailio._perus || 0;
    if (r[loppu] > raja[1]) nyt -= Math.round(r[loppu] - raja[1]);
    else if (r[alku] < raja[0]) nyt += Math.round(raja[0] - r[alku]);
    if (nyt > perus) nyt = perus;
    sailio.style[ominaisuus] = nyt + 'px';
  }
  function nakyvat(alue) {
    var kaikki = alue.querySelectorAll('.f'), out = [];
    for (var i = 0; i < kaikki.length; i++) if (kaikki[i].offsetWidth > 0) out.push(kaikki[i]);
    return out;
  }
  /** Lähin kohdistettava elementti suunnassa. Palauttaa true, jos kohdistus siirtyi. */
  function liiku(suunta, alue) {
    if (!kohd || !document.body.contains(kohd)) { var eka = nakyvat(alue)[0]; if (eka) kohdista(eka); return !!eka; }
    var a = kohd.getBoundingClientRect();
    var ax = a.left + a.width / 2, ay = a.top + a.height / 2;
    var paras = null, parasPisteet = 1e12;
    var lista = nakyvat(alue);
    for (var i = 0; i < lista.length; i++) {
      var e = lista[i];
      if (e === kohd) continue;
      var b = e.getBoundingClientRect();
      var bx = b.left + b.width / 2, by = b.top + b.height / 2;
      var dx = bx - ax, dy = by - ay, paa, sivu, limittyy;
      if (suunta === 'vasen') { if (b.right > a.left + 4) continue; paa = a.left - b.right; sivu = Math.abs(dy); limittyy = b.bottom > a.top && b.top < a.bottom; }
      else if (suunta === 'oikea') { if (b.left < a.right - 4) continue; paa = b.left - a.right; sivu = Math.abs(dy); limittyy = b.bottom > a.top && b.top < a.bottom; }
      else if (suunta === 'ylos') { if (b.bottom > a.top + 4) continue; paa = a.top - b.bottom; sivu = Math.abs(dx); limittyy = b.right > a.left && b.left < a.right; }
      else { if (b.top < a.bottom - 4) continue; paa = b.top - a.bottom; sivu = Math.abs(dx); limittyy = b.right > a.left && b.left < a.right; }
      var pisteet = paa + (limittyy ? 0 : 3000) + sivu * (limittyy ? 0.3 : 2);
      if (pisteet < parasPisteet) { parasPisteet = pisteet; paras = e; }
    }
    if (paras) kohdista(paras);
    return !!paras;
  }
  function valittava(e, valitse, nimi) {
    e.classList.add('f');
    e._valitse = valitse;
    if (nimi) e.setAttribute('data-nimi', nimi);
    return e;
  }

  // ------------------------------------------------------------ näkymäpino

  function nayta(n, korvaa) {
    if (korvaa) pino = [];
    var edellinen = pino[pino.length - 1];
    if (edellinen) { edellinen._palaa = kohd; edellinen.el.style.display = 'none'; }
    if (kohd) kohd.classList.remove('kohd');
    pino.push(n);
    juuri.appendChild(n.el);
    kohd = null;
    if (korvaa) { var l = juuri.children; for (var i = l.length - 1; i >= 0; i--) if (l[i] !== n.el) juuri.removeChild(l[i]); }
    Diag.loki('nakyma', { nimi: n.nimi });
    if (n.avattu) n.avattu();
  }
  function takaisin() {
    if (pino.length <= 1) return false;
    var n = pino.pop();
    if (n.sulje) n.sulje();
    if (kohd) kohd.classList.remove('kohd');
    juuri.removeChild(n.el);
    var e = pino[pino.length - 1];
    e.el.style.display = '';
    kohd = null;
    if (e._palaa && document.body.contains(e._palaa)) kohdista(e._palaa);
    else liiku('alas', e.el);
    Diag.loki('nakyma', { nimi: e.nimi, paluu: true });
    if (e.palattu) e.palattu();
    return true;
  }
  function virheteksti(v) {
    if (!v) return 'Tuntematon virhe.';
    if (v.status === 0) return 'Yhteys Deplexiin ei toimi. Tarkista television verkko.';
    if (v.koodi === 'profile_required') return 'Valitse profiili.';
    return 'Jokin meni vikaan (' + v.koodi + ').';
  }

  // ------------------------------------------------------------ liittäminen

  function Liitos() {
    var n = { nimi: 'liitos', el: el('div', 'keski') };
    var koodi = el('div', 'koodi', '······');
    var ohje = el('div', 'himmea', '');
    var tilaEl = el('div', 'himmea', 'Haetaan koodia…');
    var uusi = valittava(el('div', 'nappi', 'Hae uusi koodi'), function () { uusittu = 0; hae(); }, 'Hae uusi koodi');
    lisaa(n.el, el('h1', null, 'Liitä televisio Deplexiin'), el('div', null, 'Avaa puhelimella tai tietokoneella'), ohje, koodi, tilaEl, uusi);
    var ajastin = null, voimassa = true, uusittu = 0;
    function hae() {
      clearTimeout(ajastin);
      tilaEl.textContent = 'Haetaan koodia…';
      kutsu('POST', '/api/laite/pariliitos', { name: laitenimi() }).then(function (p) {
        koodi.textContent = p.code;
        ohje.textContent = BASE.replace('https://', '') + '/liita';
        tilaEl.textContent = 'Kirjoita koodi ja hyväksy laite. Koodi on voimassa ' + Math.round(p.expiresIn / 60) + ' minuuttia.';
        Diag.loki('liitos', { koodi: p.code });
        kysy(p.poll, (p.interval || 3) * 1000);
      }, function (v) { tilaEl.textContent = virheteksti(v); });
    }
    function kysy(poll, vali) {
      if (!voimassa) return;
      ajastin = setTimeout(function () {
        kutsu('POST', '/api/laite/pariliitos/tila', { poll: poll }).then(function (r) {
          if (r && r.token) {
            token = r.token; muisti('token', token); muisti('laite', r.deviceId || '');
            Diag.loki('liitos', { valmis: true });
            aloita();
          } else kysy(poll, vali);
        }, function (v) {
          if (v.status === 403) tilaEl.textContent = 'Liittäminen hylättiin.';
          else if (v.status === 0) return kysy(poll, vali);
          else if (voimassa && !document.hidden && ++uusittu <= 12) hae(); // koodi vanheni: uusi koodi itsestään (enintään noin 2 tuntia)
          else tilaEl.textContent = 'Koodi vanheni. Hae uusi koodi painamalla OK.';
        });
      }, vali);
    }
    n.avattu = function () { kohdista(uusi); hae(); };
    n.sulje = function () { voimassa = false; clearTimeout(ajastin); };
    return n;
  }
  function laitenimi() {
    var malli = '';
    try { if (window.tizen) malli = window.tizen.systeminfo.getCapability('http://tizen.org/system/model_name'); } catch (e) { malli = ''; }
    return ('Samsung-TV ' + (malli || '')).replace(/\s+$/, '').slice(0, 40);
  }

  // ------------------------------------------------------------ profiilit

  function Profiilit() {
    var n = { nimi: 'profiilit', el: el('div', 'keski') };
    var rivi = el('div', 'profiilit');
    var viesti = el('div', 'himmea', '');
    lisaa(n.el, el('h1', null, 'Kuka katsoo?'), rivi, viesti);
    n.avattu = function () {
      kutsu('GET', '/api/profiles').then(function (r) {
        tyhjenna(rivi);
        (r.profiles || []).forEach(function (p) {
          var k = valittava(el('div', 'profiili'), function () { valitse(p, null); }, p.name);
          var pallo = el('div', 'pallo', (p.name || '?').charAt(0).toUpperCase());
          pallo.style.background = p.avatarColor || '#d9a441';
          lisaa(k, pallo, el('div', null, p.name), el('div', 'ala', p.hasPin ? 'PIN-koodi' : (p.kind === 'child' ? 'Lapsi' : '')));
          rivi.appendChild(k);
        });
        liiku('alas', n.el);
      }, function (v) { viesti.textContent = virheteksti(v); });
    };
    function valitse(p, pin) {
      var runko = { profileId: p.id };
      if (pin) runko.pin = pin;
      kutsu('POST', '/api/session/profile', runko).then(function (m) {
        me = m;
        nayta(Paa(), true);
      }, function (v) {
        if (v.koodi === 'pin_required') nayta(Pin(p, function (koodi) { valitse(p, koodi); }));
        else if (v.koodi === 'wrong_pin') ilmoita('Väärä PIN-koodi.' + (v.data && v.data.remaining ? ' Yrityksiä jäljellä ' + v.data.remaining + '.' : ''));
        else if (v.koodi === 'reauth_required') ilmoita('Aseta tälle profiilille ensin PIN-koodi Deplexin asetuksista puhelimella tai tietokoneella.', 8000);
        else if (v.koodi === 'pin_locked') ilmoita('PIN-koodi on lukittu hetkeksi liian monen yrityksen takia.', 6000);
        else ilmoita(virheteksti(v));
      });
    }
    return n;
  }

  function Pin(p, valmis) {
    var n = { nimi: 'pin', el: el('div', 'keski') };
    var arvo = '';
    var naytto = el('div', 'pin', '');
    var numerot = el('div', 'numerot');
    function paivita() { var s = ''; for (var i = 0; i < arvo.length; i++) s += '•'; naytto.textContent = s; }
    function lisaaNumero(d) { if (arvo.length < 6) { arvo += d; paivita(); } }
    ['1', '2', '3', '4', '5', '6', '7', '8', '9', '←', '0', 'OK'].forEach(function (m) {
      numerot.appendChild(valittava(el('div', 'nappi', m), function () {
        if (m === '←') { arvo = arvo.slice(0, -1); paivita(); }
        else if (m === 'OK') { if (arvo.length >= 4) { takaisin(); valmis(arvo); } }
        else lisaaNumero(m);
      }, 'pin ' + m));
    });
    lisaa(n.el, el('h1', null, p.name), el('div', 'himmea', 'Anna PIN-koodi'), naytto, numerot);
    n.avattu = function () { kohdista(numerot.children[4]); };
    n.nappain = function (k) {
      if (k.length === 1 && k >= '0' && k <= '9') { lisaaNumero(k); return true; }
      return false;
    };
    return n;
  }

  // ------------------------------------------------------------ päänäkymä

  function kortti(it, leve) {
    var k = el('div', 'kortti' + (leve ? ' leve' : ''));
    var kv = el('div', 'kuva');
    var im = it.images || {};
    var polku = leve ? (im.still || im.thumb || im.backdrop || im.poster) : (im.poster || im.still || im.backdrop);
    if (it.type === 'episode' && !leve) polku = im.poster || im.still;
    kuva(kv, polku, leve ? 400 : 220);
    var ud = it.userData || {};
    if (ud.progress) { var e = el('div', 'edistys'); e.style.width = Math.round(Math.min(1, ud.progress) * 100) + '%'; kv.appendChild(e); }
    var nimi = it.type === 'episode' && it.seriesName ? it.seriesName + ': ' + it.name : it.name;
    lisaa(k, kv, el('div', 'nimi', nimi));
    return valittava(k, function () { nayta(Kohde(it.id)); }, nimi);
  }

  function Paa() {
    var n = { nimi: 'paa', el: el('div', 'sivu') };
    var valikko = el('div', 'valikko');
    var sisalto = el('div', 'sisalto');
    lisaa(n.el, valikko, sisalto);
    lisaa(valikko, el('div', 'logo', 'Deplex'));
    var rivit = [], nykyinen = null, kanavaAjastin = null;

    function osio(nimi, avaa) {
      var r = valittava(el('div', 'rivi', nimi), function () { avaaOsio(r, true); }, 'valikko ' + nimi);
      r._avaa = avaa;
      r._kohdistui = function () { avaaOsio(r, false); };
      rivit.push(r);
      valikko.appendChild(r);
      return r;
    }
    function avaaOsio(r, siirry) {
      if (nykyinen !== r) {
        if (nykyinen) nykyinen.classList.remove('valittu');
        nykyinen = r; r.classList.add('valittu');
        clearInterval(kanavaAjastin);
        tyhjenna(sisalto);
        var v = el('div', 'vieri');
        sisalto.appendChild(v);
        r._avaa(v);
      }
      if (siirry) { var eka = nakyvat(sisalto)[0]; if (eka) kohdista(eka); }
    }

    function koti(v) {
      v.appendChild(el('div', 'himmea', 'Ladataan…'));
      kutsu('GET', '/api/home').then(function (h) {
        tyhjenna(v);
        (h.rows || []).forEach(function (rivi) {
          if (!rivi.items || !rivi.items.length || rivi.libraryType === 'music') return;
          // 0.3.1 (ydin 1.3): Uutta sinulle -rivi. 0.3.2 (ydin 1.4): Sinulle ja Koska tykkäsit … (otsikko ytimeltä).
          if (['resume', 'nextup', 'uutuudet', 'sinulle', 'koska', 'latest', 'favorites', 'genre', 'random', 'unplayed'].indexOf(rivi.kind) < 0) return;
          var otsikot = { resume: 'Jatka katselua', nextup: 'Seuraavaksi', uutuudet: 'Uutta sinulle', sinulle: 'Sinulle', favorites: 'Oma lista', latest: 'Uusimmat: ' + (rivi.title || '') };
          var hy = el('div', 'hylly');
          var nauha = el('div', 'nauha');
          var leve = rivi.kind === 'resume' || rivi.kind === 'nextup';
          if (leve) nauha.style.height = '320px';
          rivi.items.forEach(function (it) { if (it.mediaType !== 'Audio' && it.type !== 'album') nauha.appendChild(kortti(it, leve)); });
          if (!nauha.children.length) return;
          lisaa(hy, el('div', 'otsikko', otsikot[rivi.kind] || rivi.title || ''), nauha);
          v.appendChild(hy);
        });
        if (!v.children.length) v.appendChild(el('div', 'himmea', 'Ei vielä mitään näytettävää. Valitse vasemmalta kirjasto tai Suora TV.'));
      }, function (e) { tyhjenna(v); v.appendChild(el('div', 'himmea', virheteksti(e))); });
    }

    function kanavat(v) {
      v.appendChild(el('div', 'himmea', 'Ladataan kanavia…'));
      function lataa(eka) {
        kutsu('GET', '/api/livetv/channels').then(function (r) {
          var lista = r.channels || [];
          Soitin.kanavat = lista;
          var kohdNro = kohd && kohd.getAttribute('data-kanava');
          tyhjenna(v);
          lista.forEach(function (c) {
            var k = valittava(el('div', 'kanava'), function () { Soitin.suora(c); }, 'kanava ' + c.number + ' ' + c.name);
            k.setAttribute('data-kanava', c.id);
            var nyt = c.now ? c.now.name : '';
            lisaa(k, el('div', 'nro', c.number || ''), el('div', 'knimi', c.name), el('div', 'nyt', nyt), el('div', 'aika', c.now ? kello(c.now.start) + '–' + kello(c.now.end) : ''));
            v.appendChild(k);
            if (!eka && kohdNro === c.id) kohdista(k);
          });
          if (!lista.length) v.appendChild(el('div', 'himmea', 'Suora TV ei ole käytössä tällä profiililla.'));
        }, function (e) { if (eka) { tyhjenna(v); v.appendChild(el('div', 'himmea', e.status === 403 ? 'Suora TV ei ole käytössä tällä profiililla.' : virheteksti(e))); } });
      }
      lataa(true);
      kanavaAjastin = setInterval(function () { if (!Soitin.auki && pino[pino.length - 1] === n) lataa(false); }, 120000);
    }

    function kirjasto(lib) {
      return function (v) {
        var ruudukko = el('div', 'ruudukko');
        v.appendChild(ruudukko);
        var alku = 0, yht = null, lataa = false;
        function sivu() {
          if (lataa || (yht !== null && alku >= yht)) return;
          lataa = true;
          kutsu('GET', '/api/items?parentId=' + encodeURIComponent(lib.id) + '&start=' + alku + '&limit=60&sort=name').then(function (r) {
            lataa = false;
            yht = r.total === undefined || r.total === null ? alku + (r.items || []).length : r.total;
            (r.items || []).forEach(function (it) {
              var k = kortti(it, false);
              k._kohdistui = function () { if (ruudukko.children.length - Array.prototype.indexOf.call(ruudukko.children, k) < 14) sivu(); };
              ruudukko.appendChild(k);
            });
            alku += (r.items || []).length;
            if (!(r.items || []).length) yht = alku;
            if (!ruudukko.children.length) v.appendChild(el('div', 'himmea', 'Kirjasto on tyhjä.'));
          }, function (e) { lataa = false; if (!alku) v.appendChild(el('div', 'himmea', virheteksti(e))); });
        }
        sivu();
      };
    }

    function haku(v) {
      var kentta = document.createElement('input');
      kentta.type = 'text'; kentta.className = 'hakukentta'; kentta.setAttribute('placeholder', 'Hae elokuvaa tai sarjaa');
      var kehys = valittava(el('div', 'hakukehys'), function () { kentta.focus(); }, 'hakukenttä');
      kehys.appendChild(kentta);
      var tulokset = el('div', 'ruudukko'), viesti = el('div', 'himmea', 'Paina OK ja kirjoita.');
      lisaa(v, kehys, viesti, tulokset);
      var ajastin = null, kierros = 0;
      function hae() {
        var q = kentta.value.replace(/^\s+|\s+$/g, ''), oma = ++kierros;
        if (q.length < 2) { tyhjenna(tulokset); viesti.textContent = 'Kirjoita vähintään kaksi merkkiä.'; return; }
        viesti.textContent = 'Haetaan…';
        kutsu('GET', '/api/search?q=' + encodeURIComponent(q)).then(function (r) {
          if (oma !== kierros) return;
          tyhjenna(tulokset);
          var n = 0;
          (r.items || []).forEach(function (it) {
            if (['movie', 'series', 'episode'].indexOf(it.type) < 0) return;
            tulokset.appendChild(kortti(it, false)); n++;
          });
          viesti.textContent = n ? '' : 'Ei tuloksia haulla "' + q + '".';
        }, function (e) { if (oma === kierros) viesti.textContent = virheteksti(e); });
      }
      kentta.addEventListener('input', function () { clearTimeout(ajastin); ajastin = setTimeout(hae, 500); });
      kentta.addEventListener('blur', function () { clearTimeout(ajastin); hae(); });
    }

    function tallenteet(v) {
      v.appendChild(el('div', 'himmea', 'Ladataan tallenteita…'));
      kutsu('GET', '/api/livetv/recordings').then(function (r) {
        tyhjenna(v);
        var lista = r.items || [];
        lista.forEach(function (it) {
          var k = valittava(el('div', 'kanava'), function () {
            if (it.inProgress) return ilmoita('Tallennus on vielä kesken.');
            var ud = it.userData || {};
            Soitin.toista(it, ud.positionTicks > 30 * TICKS && !ud.played ? ud.positionTicks : 0);
          }, 'tallenne ' + it.name);
          var pv = it.recordedAt ? new Date(it.recordedAt) : null;
          var aika = pv && !isNaN(pv.getTime()) ? pv.getDate() + '.' + (pv.getMonth() + 1) + '. ' + kello(it.recordedAt) : '';
          lisaa(k, el('div', 'nro', it.inProgress ? '●' : '▶'), el('div', 'nyt', it.seriesName && it.seriesName !== it.name ? it.seriesName + ': ' + it.name : it.name),
            el('div', 'knimi', it.channelName || ''), el('div', 'aika', aika));
          v.appendChild(k);
        });
        if (!lista.length) v.appendChild(el('div', 'himmea', 'Ei tallenteita. Tallennus ajastetaan Deplexissä puhelimella tai tietokoneella.'));
      }, function (e) { tyhjenna(v); v.appendChild(el('div', 'himmea', virheteksti(e))); });
    }

    function asetukset(v) {
      var prof = me && me.profile ? me.profile.name : '';
      lisaa(v, el('h2', null, 'Asetukset'), el('div', 'himmea', 'Profiili: ' + prof + ' · Deplex kevyt ' + VERSIO + ' · ' + (LAHDE.indexOf('palvelin') === 0 ? 'päivittyy itsestään' : 'versio: ' + LAHDE)));
      var napit = el('div', null);
      napit.style.marginTop = '30px';
      var teksti = muisti('tvteksti') === '0' ? 'Suoran TV:n tekstitys: pois' : 'Suoran TV:n tekstitys: päällä';
      var t = valittava(el('div', 'nappi', teksti), function () {
        var pois = muisti('tvteksti') === '0';
        muisti('tvteksti', pois ? '1' : '0');
        t.textContent = pois ? 'Suoran TV:n tekstitys: päällä' : 'Suoran TV:n tekstitys: pois';
      }, 'asetus tekstitys');
      function kytkin(avain, nimi, tunniste) {
        var n = valittava(el('div', 'nappi', ''), function () { muisti(avain, muisti(avain) === '1' ? '0' : '1'); piirra(); }, tunniste);
        function piirra() { n.textContent = nimi + ': ' + (muisti(avain) === '1' ? 'päällä' : 'pois'); }
        piirra();
        return n;
      }
      var aaniK = kytkin('alkupaani', 'Alkuperäinen ääni (kokeilu)', 'asetus alkupaani');
      var kuvaK = kytkin('alkupkuva', 'Alkuperäinen kuva (kokeilu)', 'asetus alkupkuva');
      lisaa(napit, t, el('br'), aaniK, kuvaK, el('br'),
        valittava(el('div', 'nappi', 'Vaihda profiilia'), function () {
          kutsu('DELETE', '/api/session/profile').then(function () { me = null; nayta(Profiilit(), true); }, function () { nayta(Profiilit(), true); });
        }, 'Vaihda profiilia'),
        valittava(el('div', 'nappi', 'Tietoja laitteesta'), function () { nayta(Tiedot()); }, 'Tietoja laitteesta'), el('br'),
        valittava(el('div', 'nappi', 'Poista televisio Deplexistä'), function () {
          var id = muisti('laite');
          var loppu = function () { token = null; me = null; muisti('token', null); muisti('laite', null); aloita(); };
          if (id) kutsu('DELETE', '/api/laitteet/' + encodeURIComponent(id)).then(loppu, loppu); else loppu();
        }, 'Poista televisio Deplexistä'));
      if (window.MEDIA_KYSY) {
        // Yleinen paketti (0.25.0): palvelimen vaihto. Laite poistetaan nykyiseltä palvelimelta, sitten osoite kysytään uudelleen.
        lisaa(napit, valittava(el('div', 'nappi', 'Vaihda palvelin'), function () {
          var id = muisti('laite');
          var loppu = function () {
            muisti('token', null); muisti('laite', null);
            try { window.localStorage.removeItem('media.kevyt.palvelin'); window.localStorage.removeItem('media.kevyt.js'); window.localStorage.removeItem('media.kevyt.css'); window.localStorage.removeItem('media.kevyt.tiiviste'); } catch (e) { /* ei muistia */ }
            window.location.reload();
          };
          if (id) kutsu('DELETE', '/api/laitteet/' + encodeURIComponent(id)).then(loppu, loppu); else loppu();
        }, 'Vaihda palvelin'));
      }
      v.appendChild(napit);
      v.appendChild(el('div', 'himmea', 'Kokeilut: televisio toistaa äänen (AC-3) tai kuvan (HEVC) sellaisenaan ilman palvelimen muunnosta. Jos ääni tai kuva puuttuu, kytke kokeilu pois.'));
    }

    n.avattu = function () {
      osio('Koti', koti);
      osio('Haku', haku);
      kutsu('GET', '/api/livetv/status').then(function (s) { return s && s.enabled; }, function () { return false; }).then(function (tv) {
        if (tv) { osio('Suora TV', kanavat); osio('Tallenteet', tallenteet); }
        return kutsu('GET', '/api/libraries');
      }).then(function (r) {
        (r.libraries || []).forEach(function (l) { if (l.type === 'movies' || l.type === 'tvshows') osio(l.name, kirjasto(l)); });
      }, function () { /* kirjastot puuttuvat: Koti ja asetukset toimivat silti */ }).then(function () {
        osio('Asetukset', asetukset);
      });
      kohdista(rivit[0]);
    };
    n.palattu = function () { if (nykyinen && nykyinen._avaa === koti) { var r = nykyinen; nykyinen = null; var palaa = kohd; avaaOsio(r, false); if (!document.body.contains(palaa)) kohdista(r); } };
    n.sulje = function () { clearInterval(kanavaAjastin); };
    n.nappain = function (k) {
      if (k === 'takaisin') {
        if (kohd && kohd.parentNode !== valikko && nykyinen) { kohdista(nykyinen); return true; }
        poistu();
        return true;
      }
      if (k === 'vasen' && kohd && kohd.parentNode !== valikko) {
        if (!liiku('vasen', sisalto) && nykyinen) kohdista(nykyinen);
        return true;
      }
      if (k === 'oikea' && kohd && kohd.parentNode === valikko) { var eka = nakyvat(sisalto)[0]; if (eka) kohdista(eka); return true; }
      if ((k === 'ylos' || k === 'alas') && kohd && kohd.parentNode === valikko) { liiku(k, valikko); return true; }
      if ((k === 'ylos' || k === 'alas' || k === 'oikea') && kohd) { liiku(k, sisalto); return true; }
      return false;
    };
    return n;
  }

  function Tiedot() {
    var n = { nimi: 'tiedot', el: el('div', 'kohde') };
    var verho = el('div', 'verho');
    var teksti = el('div', 'diag', '');
    var k = Diag.kyvyt();
    teksti.textContent = JSON.stringify(k, null, 1) + '\n\nViimeisimmät tapahtumat:\n' + Diag.rivit.slice(-12).map(function (r) { return r.laji + ' ' + JSON.stringify(r.d); }).join('\n');
    lisaa(verho, el('h2', null, 'Tietoja laitteesta'), teksti);
    n.el.appendChild(verho);
    n.avattu = function () { Diag.loki('kyvyt', k); };
    return n;
  }

  // ------------------------------------------------------------ lisämateriaalit (0.3.4)

  var LISALAJIT = { kulissit: 'Kulissien takaa', poistettu: 'Poistettu kohtaus', featurette: 'Featurette', haastattelu: 'Haastattelu',
    kohtaus: 'Kohtaus', lyhyt: 'Lyhytelokuva', traileri: 'Traileri', klippi: 'Klippi', muu: 'Lisämateriaali' };

  function Lisat(it, lista) {
    var n = { nimi: 'lisat', el: el('div', 'kohde') };
    var verho = el('div', 'verho');
    var ikkuna = el('div', 'lisaikkuna');
    var v = el('div', 'vierij');
    var ruudukko = el('div', 'ruudukko');
    lisaa(v, ruudukko); lisaa(ikkuna, v);
    lisaa(verho, el('h1', null, it.name), el('div', 'meta', 'Lisämateriaalit'), ikkuna);
    n.el.appendChild(verho);
    var im = it.images || {};
    if (im.backdrop) kuva(n.el, im.backdrop, 1280);
    lista.forEach(function (x) { ruudukko.appendChild(lisaKortti(x)); });
    n.avattu = function () {
      var r = ikkuna.getBoundingClientRect();
      v._raja = [r.top + 12, r.bottom - 12];
      kohdista(ruudukko.firstChild);
    };
    return n;
  }

  function lisaKortti(x) {
    var k = el('div', 'kortti leve');
    var kv = el('div', 'kuva');
    var im = x.images || {};
    kuva(kv, im.poster || im.thumb || im.still || im.backdrop, 400);
    var ud = x.userData || {};
    if (ud.progress) { var e = el('div', 'edistys'); e.style.width = Math.round(Math.min(1, ud.progress) * 100) + '%'; kv.appendChild(e); }
    var tiedot = [];
    if (typeof x.kausi === 'number') tiedot.push(x.kausi === 0 ? 'Erikoisjaksot' : 'Kausi ' + x.kausi);
    tiedot.push(LISALAJIT[x.laji] || 'Lisämateriaali');
    var min = x.runtimeTicks ? Math.round(x.runtimeTicks / TICKS / 60) : 0;
    if (min >= 1) tiedot.push(min + ' min');
    lisaa(k, kv, el('div', 'nimi', x.name), el('div', 'lisatieto', tiedot.join(' · ')));
    return valittava(k, function () {
      Soitin.toista(x, ud.positionTicks > 30 * TICKS && !ud.played ? ud.positionTicks : 0);
    }, 'lisä ' + x.name);
  }

  // ------------------------------------------------------------ kohteen sivu

  function Kohde(id) {
    var n = { nimi: 'kohde', el: el('div', 'kohde') };
    var verho = el('div', 'verho');
    n.el.appendChild(verho);
    verho.appendChild(el('div', 'himmea', 'Ladataan…'));
    var kohde = null;

    function piirra(it) {
      kohde = it;
      tyhjenna(verho);
      var im = it.images || {};
      if (im.backdrop) kuva(n.el, im.backdrop, 1280);
      var t = el('div', 'tiedot');
      var otsikko = it.type === 'episode' && it.seriesName ? it.seriesName : it.name;
      var meta = [];
      if (it.type === 'episode') meta.push('Kausi ' + (it.seasonNumber || '?') + ', jakso ' + (it.indexNumber || '?') + ': ' + it.name);
      if (it.year) meta.push(it.year);
      if (it.runtimeTicks) meta.push(Math.round(it.runtimeTicks / TICKS / 60) + ' min');
      if (it.officialRating) meta.push(it.officialRating);
      if (it.genres && it.genres.length) meta.push(it.genres.slice(0, 3).join(', '));
      lisaa(t, el('h1', null, otsikko), el('div', 'meta', meta.join(' · ')), el('div', 'kuvaus', it.overview || ''));
      verho.appendChild(t);
      if (it.type === 'series') {
        var sa = arviot(it);
        if (sa) { verho.appendChild(sa); lisamateriaalit(it, sa); puuttuvat(it, sa); }
        return sarja(it);
      }
      var napit = el('div', null);
      var ud = it.userData || {};
      var kohta = ud.positionTicks || 0;
      if (kohta > 30 * TICKS) {
        napit.appendChild(valittava(el('div', 'nappi', 'Jatka kohdasta ' + kesto(kohta / TICKS)), function () { Soitin.toista(it, kohta); }, 'Jatka'));
        napit.appendChild(valittava(el('div', 'nappi', 'Alusta'), function () { Soitin.toista(it, 0); }, 'Alusta'));
      } else {
        napit.appendChild(valittava(el('div', 'nappi', 'Toista'), function () { Soitin.toista(it, 0); }, 'Toista'));
      }
      verho.appendChild(napit);
      if (it.type === 'movie') lisamateriaalit(it, napit);
      var ar = arviot(it);
      if (ar) verho.appendChild(ar);
      kohdista(napit.firstChild);
    }

    // 0.3.4 (ydin 1.5): kirjaston lisämateriaalit omaan näkymäänsä (YouTube-videoita kevyt ei avaa). Nappi tulee
    // olemassa olevalle riville, jottei sivun asettelu muutu. Vanha ydin tai virhe: ei nappia.
    function lisamateriaalit(it, rivi) {
      kutsu('GET', '/api/items/' + encodeURIComponent(it.id) + '/lisamateriaalit').then(function (r) {
        var l = (r && r.kirjasto) || [];
        if (!l.length || kohde !== it || !document.body.contains(rivi)) return;
        rivi.appendChild(valittava(el('div', 'nappi', 'Lisämateriaalit (' + l.length + ')'), function () { nayta(Lisat(it, l)); }, 'Lisämateriaalit'));
      }, function () { /* ei lisämateriaaleja */ });
    }

    // 0.3.5 (ydin 1.6): sarjan puuttuvat jaksot (Sonarr). Nappi samalle riville: "Pyydä puuttuvat jaksot (N)";
    // pyynnön jälkeen tai jos haku on jo käynnissä, sama nappi kertoo tilan. Vanha ydin tai ei puuttuvia: ei nappia.
    function puuttuvat(it, rivi) {
      kutsu('GET', '/api/shows/' + encodeURIComponent(it.id) + '/puuttuvat').then(function (r) {
        var n = r && r.tuettu && r.puuttuvat ? r.puuttuvat.length : 0;
        if (!n || kohde !== it || !document.body.contains(rivi)) return;
        var pyydetty = !!r.pyydetty, kaynnissa = false;
        var nappi = el('div', 'nappi', pyydetty ? 'Puuttuu ' + n + ' jaksoa, haku käynnissä' : (r.voiPyytaa ? 'Pyydä puuttuvat jaksot (' + n + ')' : 'Puuttuu ' + n + ' jaksoa'));
        rivi.appendChild(valittava(nappi, function () {
          if (pyydetty || kaynnissa || !r.voiPyytaa) return;
          kaynnissa = true;
          kutsu('POST', '/api/shows/' + encodeURIComponent(it.id) + '/puuttuvat', {}).then(function () {
            pyydetty = true; nappi.textContent = 'Pyydetty, jaksoja haetaan';
          }, function (e) {
            kaynnissa = false;
            if (e && e.status === 429) { pyydetty = true; nappi.textContent = 'Pyydetty, jaksoja haetaan'; }
            else nappi.textContent = 'Pyyntö ei onnistunut, yritä uudelleen';
          });
        }, 'Puuttuvat jaksot'));
      }, function () { /* vanha ydin tai virhe: ei nappia */ });
    }

    // 0.3.3 (ydin 1.4): oma arvio. Sama painike uudelleen poistaa arvion. Vanha ydin ei lähetä kenttää: ei painikkeita.
    function arviot(it) {
      if (!it.hasOwnProperty('omaArvio')) return null;
      var rivi = el('div', 'arviot');
      var nykyinen = it.omaArvio;
      var napit = [];
      function paivita() {
        napit.forEach(function (b) {
          var valittu = b._arvo === nykyinen;
          b.textContent = (valittu ? '✓ ' : '') + b._nimi;
          if (valittu) b.classList.add('valittu'); else b.classList.remove('valittu');
        });
      }
      [[-1, 'Ei minun juttuni'], [1, 'Pidin'], [2, 'Rakastin']].forEach(function (v) {
        var b = valittava(el('div', 'nappi', v[1]), function () {
          var vanha = nykyinen;
          nykyinen = nykyinen === v[0] ? null : v[0];
          paivita();
          kutsu('PUT', '/api/me/arvio', { itemId: it.id, arvo: nykyinen }).then(function () { it.omaArvio = nykyinen; }, function () { nykyinen = vanha; paivita(); });
        }, 'arvio ' + v[1]);
        b._arvo = v[0];
        b._nimi = v[1];
        napit.push(b);
        rivi.appendChild(b);
      });
      paivita();
      return rivi;
    }

    function sarja(it) {
      var kaudet = el('div', 'kaudet');
      var laatikko = el('div', 'jaksot');
      var lista = el('div', 'vierij');
      lista._raja = [560, 1040];
      laatikko.appendChild(lista);
      lisaa(verho, kaudet, laatikko);
      function jaksot(kausi) {
        tyhjenna(lista); lista.style.top = '0px';
        kutsu('GET', '/api/shows/' + encodeURIComponent(it.id) + '/episodes?seasonId=' + encodeURIComponent(kausi.id)).then(function (r) {
          (r.items || []).forEach(function (j) {
            var ud = j.userData || {};
            var merkki = ud.played ? '✓ ' : (ud.positionTicks > 30 * TICKS ? '▶ ' : '');
            lista.appendChild(valittava(el('div', 'jakso', merkki + (j.indexNumber ? j.indexNumber + '. ' : '') + j.name), function () {
              Soitin.toista(j, ud.positionTicks > 30 * TICKS && !ud.played ? ud.positionTicks : 0);
            }, 'jakso ' + j.name));
          });
        }, function (e) { lista.appendChild(el('div', 'himmea', virheteksti(e))); });
      }
      kutsu('GET', '/api/shows/' + encodeURIComponent(it.id) + '/seasons').then(function (r) {
        var ks = r.items || [];
        ks.forEach(function (k, i) {
          var nappi = valittava(el('div', 'nappi', k.name), function () { jaksot(k); }, 'kausi ' + k.name);
          nappi._kohdistui = function () { if (nappi._auki) return; for (var j = 0; j < kaudet.children.length; j++) kaudet.children[j]._auki = false; nappi._auki = true; jaksot(k); };
          kaudet.appendChild(nappi);
          if (i === 0) kohdista(nappi);
        });
        if (!ks.length) verho.appendChild(el('div', 'himmea', 'Ei jaksoja.'));
      }, function (e) { verho.appendChild(el('div', 'himmea', virheteksti(e))); });
    }

    n.avattu = function () { kutsu('GET', '/api/items/' + encodeURIComponent(id)).then(piirra, function (e) { tyhjenna(verho); verho.appendChild(el('div', 'himmea', virheteksti(e))); }); };
    n.palattu = function () { if (kohde && kohde.type !== 'series') kutsu('GET', '/api/items/' + encodeURIComponent(id)).then(piirra, function () {}); };
    return n;
  }

  // ------------------------------------------------------------ soitin

  var KIELET = { fin: 'Suomi', fi: 'Suomi', sme: 'Pohjoissaame', se: 'Pohjoissaame', swe: 'Ruotsi', sv: 'Ruotsi', eng: 'Englanti', en: 'Englanti',
    nor: 'Norja', nob: 'Norja', no: 'Norja', nb: 'Norja', dan: 'Tanska', da: 'Tanska', ger: 'Saksa', deu: 'Saksa', de: 'Saksa', fre: 'Ranska', fra: 'Ranska', fr: 'Ranska',
    spa: 'Espanja', es: 'Espanja', rus: 'Venäjä', ru: 'Venäjä', est: 'Viro', et: 'Viro', smn: 'Inarinsaame', sms: 'Koltansaame' };
  var KIELIJARJ = ['fin', 'fi', 'sme', 'se', 'smn', 'sms', 'swe', 'sv', 'eng', 'en'];
  function kieliJarjestys(k) { var i = KIELIJARJ.indexOf(String(k || '').toLowerCase()); return i < 0 ? 99 : i; }
  /** Ääniraidan nimi: kieli suomeksi ja kanavamäärä; tuntemattomalle palvelimen antama nimi. */
  function aaniNimi(t) {
    var k = KIELET[String(t.language || '').toLowerCase()];
    if (!k) return t.title || t.language || ('Raita ' + t.index);
    var ch = t.channels === 6 ? ' 5.1' : t.channels === 8 ? ' 7.1' : t.channels === 2 ? ' stereo' : '';
    return k + ch + (t.kind === 'descriptive' ? ' (kuvailutulkkaus)' : t.kind === 'commentary' ? ' (kommenttiraita)' : '');
  }

  /** Tekstitysraidan nimi katsojalle: kieli suomeksi; tuntemattomalle kielelle palvelimen antama nimi. */
  function kieliNimi(s) {
    var k = KIELET[String(s.language || '').toLowerCase()];
    if (k) return k + (s.kind === 'burn' ? ' (kuvaan piirretty)' : '');
    return s.title || s.language || ('Raita ' + s.index);
  }

  var Soitin = {
    auki: false, suoraTila: false, pb: null, kohde: null, kanava: null, kanavat: [], osdAjastin: null, raportti: null, haku: null, hakuAjastin: null,
    odottavaKohta: 0, lista: null, sukupolvi: 0,

    piirra: function () {
      tyhjenna(soitinEl);
      var yla = el('div', 'yla'), ala = el('div', 'ala');
      Soitin.otsikko = el('div', 'otsikko', ''); Soitin.alaots = el('div', 'alaots', '');
      Soitin.tilaEl = el('div', 'tila', 'Avataan…');
      Soitin.jana = el('div', 'jana'); Soitin.tay = el('div', 'tay'); Soitin.jana.appendChild(Soitin.tay);
      Soitin.ajatV = el('span', null, ''); Soitin.ajatO = el('span', null, '');
      var ajat = el('div', 'ajat'); lisaa(ajat, Soitin.ajatV, Soitin.ajatO);
      Soitin.vihje = el('div', 'himmea', '');
      lisaa(yla, Soitin.otsikko, Soitin.alaots);
      lisaa(ala, Soitin.jana, ajat, Soitin.vihje);
      lisaa(soitinEl, yla, Soitin.tilaEl, ala);
    },
    avaa: function () {
      Soitin.auki = true; Soitin.sukupolvi++;
      document.body.classList.add('toisto');
      soitinEl.className = '';
      Soitin.piirra();
      Soitin.osd(true);
    },
    osd: function (pysyva) {
      soitinEl.classList.remove('osdpois');
      clearTimeout(Soitin.osdAjastin);
      if (!pysyva) Soitin.osdAjastin = setTimeout(function () { if (!video.paused && !Soitin.lista) soitinEl.classList.add('osdpois'); }, 5000);
    },
    virhe: function (t) { Soitin.tilaEl.textContent = t; Soitin.osd(true); Diag.loki('toistovirhe', { t: t }); },

    toista: function (it, kohtaTicks, lisat) {
      Soitin.pysayta(true);
      Soitin.avaa();
      Soitin.suoraTila = false; Soitin.kohde = it; Soitin.pb = null;
      Soitin.otsikko.textContent = it.type === 'episode' && it.seriesName ? it.seriesName : it.name;
      Soitin.alaots.textContent = it.type === 'episode' ? 'K' + (it.seasonNumber || '?') + ' J' + (it.indexNumber || '?') + ' · ' + it.name : (it.year || '');
      Soitin.vihje.textContent = 'OK: tauko · ◀ ▶: siirry · ▲ ▼: tekstitys ja ääni · Takaisin: lopeta';
      var g = Soitin.sukupolvi;
      var varma = !!(lisat && lisat.varma);
      Soitin.lisat = lisat || {};
      Soitin.kokeilu = !varma && kokeilu();
      Soitin.toistui = false;
      Soitin.seuraava = null;
      Soitin.kohtaukset = null;
      // 0.3.5 (ydin 1.6): tekstityksen ajoitus, laitekohtainen ja kohdekohtainen (ms, + = myöhemmin).
      Soitin.tekstiSiirto = Math.max(-60000, Math.min(60000, parseInt(muisti('tekstisiirto.' + it.id), 10) || 0));
      var runko = { caps: kyvyt(varma), startTicks: Math.round(kohtaTicks || 0) };
      if (lisat && lisat.subtitleIndex !== undefined) runko.subtitleIndex = lisat.subtitleIndex;
      if (lisat && lisat.audioIndex !== undefined) runko.audioIndex = lisat.audioIndex;
      kutsu('POST', '/api/playback/' + encodeURIComponent(it.id), runko).then(function (pb) {
        if (g !== Soitin.sukupolvi) return;
        Soitin.pb = pb;
        Soitin.tekstiValinta = lisat && lisat.subtitleIndex !== undefined ? lisat.subtitleIndex : -1;
        Soitin.aaniValinta = lisat && lisat.audioIndex !== undefined ? lisat.audioIndex : (typeof pb.defaultAudioIndex === 'number' ? pb.defaultAudioIndex : null);
        Soitin.odottavaKohta = (kohtaTicks || 0) / TICKS;
        Diag.loki('toisto', { laji: pb.kind, tapa: pb.playMethod, sailio: pb.container, syyt: pb.transcodeReasons });
        Soitin.lataa(BASE + pb.url);
        if (!(lisat && lisat.subtitleIndex !== undefined) && typeof pb.defaultSubtitleIndex === 'number' && pb.defaultSubtitleIndex >= 0) {
          // Palvelimen valitsema oletustekstitys (profiilin kieli): tekstiraita liitetään suoraan.
          (pb.subtitles || []).forEach(function (t) { if (t.index === pb.defaultSubtitleIndex && t.kind === 'text' && t.url) Soitin.liitaTeksti(t); });
        }
        Soitin.haeKohtaukset(it, pb, g);
        Soitin.raportoi('start');
        clearInterval(Soitin.raportti);
        Soitin.raportti = setInterval(function () { Soitin.raportoi('progress'); }, 10000);
      }, function (v) { if (g === Soitin.sukupolvi) Soitin.virhe(v.koodi === 'rating_blocked' ? 'Ikäraja estää toiston tällä profiililla.' : 'Toisto ei alkanut. ' + virheteksti(v)); });
    },

    suora: function (kanava, ilmanTekstia) {
      Soitin.pysayta(true);
      Soitin.avaa();
      Soitin.suoraTila = true; Soitin.kanava = kanava; Soitin.kohde = null; Soitin.pb = null;
      Soitin.otsikko.textContent = (kanava.number ? kanava.number + '  ' : '') + kanava.name;
      Soitin.alaots.textContent = kanava.now ? kanava.now.name + '  ' + kello(kanava.now.start) + '–' + kello(kanava.now.end) : '';
      Soitin.jana.style.visibility = 'hidden';
      Soitin.ajatV.textContent = ''; Soitin.ajatO.textContent = '';
      Soitin.vihje.textContent = '▲ ▼: vaihda kanavaa · Takaisin: lopeta';
      var g = Soitin.sukupolvi;
      var haluaa = !ilmanTekstia && muisti('tvteksti') !== '0';
      kutsu('POST', '/api/livetv/play/' + encodeURIComponent(kanava.id), { caps: kyvyt(true), subtitles: haluaa }).then(function (pb) {
        if (g !== Soitin.sukupolvi) { Soitin.vapauta(pb); return; }
        Soitin.pb = pb;
        Soitin.odottavaKohta = 0;
        if (pb.subtitles && pb.subtitles.available) Soitin.vihje.textContent = '▲ ▼: vaihda kanavaa · OK: tekstitys ' + (pb.subtitles.on ? 'pois' : 'päälle') + ' · Takaisin: lopeta';
        Diag.loki('suora', { kanava: kanava.name, tila: pb.mode, teksti: pb.subtitles || null });
        Soitin.lataa(BASE + pb.url);
      }, function (v) {
        if (g !== Soitin.sukupolvi) return;
        Soitin.virhe(v.status === 429 ? 'Kaikki antennikanavien paikat ovat käytössä. Kokeile hetken päästä.' : 'Kanava ei auennut. ' + virheteksti(v));
      });
    },

    lataa: function (osoite) {
      Soitin.tilaEl.textContent = 'Avataan…';
      while (video.firstChild) video.removeChild(video.firstChild);
      video.src = osoite;
      video.load();
      var p = video.play();
      if (p && p.catch) p.catch(function (e) { Diag.loki('play', { virhe: String(e && e.name) }); });
    },
    raportoi: function (tapahtuma) {
      var pb = Soitin.pb, it = Soitin.kohde;
      if (!pb || !it || Soitin.suoraTila) return;
      var s = video.currentTime || 0;
      if (tapahtuma !== 'start' && s < 1 && Soitin.odottavaKohta > 1) s = Soitin.odottavaKohta;
      kutsu('POST', '/api/playback/report', { event: tapahtuma, itemId: it.id, mediaSourceId: pb.mediaSourceId, playSessionId: pb.playSessionId, playMethod: pb.playMethod,
        positionTicks: Math.round(s * TICKS), isPaused: !!video.paused }).then(function () {}, function () {});
    },
    vapauta: function (pb) {
      if (pb && pb.mode === 'jellyfin' && (pb.liveStreamId || pb.playSessionId)) {
        kutsu('POST', '/api/livetv/stop', { liveStreamId: pb.liveStreamId || null, playSessionId: pb.playSessionId || null }).then(function () {}, function () {});
      }
    },
    pysayta: function (jatkuu) {
      if (!Soitin.auki) return;
      Soitin.sukupolvi++;
      clearInterval(Soitin.raportti); clearTimeout(Soitin.osdAjastin); clearTimeout(Soitin.hakuAjastin); clearInterval(Soitin.seuraavaAjastin);
      Soitin.seuraava = null; Soitin.kohtaukset = null;
      Soitin.haku = null; Soitin.lista = null;
      if (Soitin.suoraTila) Soitin.vapauta(Soitin.pb); else Soitin.raportoi('stop');
      try { video.pause(); } catch (e) { /* ei toistoa */ }
      video.removeAttribute('src');
      while (video.firstChild) video.removeChild(video.firstChild);
      video.load();
      Soitin.pb = null;
      Soitin.auki = false;
      if (!jatkuu) {
        document.body.classList.remove('toisto');
        soitinEl.className = 'piilo';
        var n = pino[pino.length - 1];
        if (n && n.palattu) n.palattu();
      }
    },
    vaihdaKanava: function (suunta) {
      var l = Soitin.kanavat || [];
      if (!l.length || !Soitin.kanava) return;
      var i = 0;
      for (var j = 0; j < l.length; j++) if (l[j].id === Soitin.kanava.id) i = j;
      Soitin.suora(l[(i + suunta + l.length) % l.length]);
    },
    siirry: function (s) {
      var pituus = Soitin.pituus();
      if (!pituus) return;
      var pohja = Soitin.haku !== null ? Soitin.haku : video.currentTime;
      Soitin.haku = Math.max(0, Math.min(pituus - 5, pohja + s));
      Soitin.paivita();
      Soitin.osd(true);
      clearTimeout(Soitin.hakuAjastin);
      Soitin.hakuAjastin = setTimeout(function () {
        try { video.currentTime = Soitin.haku; } catch (e) { Diag.loki('haku', { virhe: String(e) }); }
        Soitin.haku = null;
        Soitin.osd(false);
      }, 700);
    },
    pituus: function () {
      var d = video.duration;
      if (d && isFinite(d) && d > 0) return d;
      return Soitin.pb && Soitin.pb.durationTicks ? Soitin.pb.durationTicks / TICKS : 0;
    },
    paivita: function () {
      if (Soitin.suoraTila || !Soitin.auki) return;
      var p = Soitin.pituus(), s = Soitin.haku !== null ? Soitin.haku : video.currentTime || 0;
      Soitin.tay.style.width = (p ? Math.min(100, s / p * 100) : 0) + '%';
      Soitin.ajatV.textContent = kesto(s);
      Soitin.ajatO.textContent = p ? kesto(p) : '';
    },
    tekstilista: function () {
      var pb = Soitin.pb;
      if (!pb || Soitin.suoraTila) return;
      var subs = pb.subtitles || [], aanet = pb.audioTracks || [];
      var l = el('div', 'lista');
      l.appendChild(el('h2', null, 'Tekstitys'));
      function rivi(nimi, valittu, valitse, tunniste) {
        var r = valittava(el('div', 'jakso', (valittu ? '✓ ' : '') + nimi), valitse, tunniste + ' ' + nimi);
        l.appendChild(r);
        return r;
      }
      var eka = rivi('Ei tekstitystä', Soitin.tekstiValinta === -1, function () { Soitin.valitseTeksti(-1); }, 'tekstitys');
      subs.slice().sort(function (a, b) { return kieliJarjestys(a.language) - kieliJarjestys(b.language); }).forEach(function (t) {
        rivi(kieliNimi(t), Soitin.tekstiValinta === t.index, function () { Soitin.valitseTeksti(t.index); }, 'tekstitys');
      });
      // 0.3.5 (ydin 1.6): ajoitus valitulle tekstimuotoiselle tekstitykselle (ydin siirtää ajat: siirto=<ms>).
      var raitaNyt = null;
      subs.forEach(function (t) { if (t.index === Soitin.tekstiValinta && t.kind === 'text' && t.url) raitaNyt = t; });
      if (raitaNyt) {
        var ajoitusOts = el('h2', null, 'Tekstityksen ajoitus: ' + Soitin.siirtoTeksti());
        ajoitusOts.setAttribute('data-ajoitus', '1');
        l.appendChild(ajoitusOts);
        var muuta = function (ms) {
          return function () {
            Soitin.siirraTekstia(raitaNyt, ms === null ? 0 : Soitin.tekstiSiirto + ms);
            ajoitusOts.textContent = 'Tekstityksen ajoitus: ' + Soitin.siirtoTeksti();
          };
        };
        l.appendChild(valittava(el('div', 'jakso', 'Aiemmin (−0,25 s)'), muuta(-250), 'ajoitus aiemmin'));
        l.appendChild(valittava(el('div', 'jakso', 'Myöhemmin (+0,25 s)'), muuta(250), 'ajoitus myöhemmin'));
        l.appendChild(valittava(el('div', 'jakso', 'Nollaa ajoitus'), muuta(null), 'ajoitus nollaa'));
      }
      if (aanet.length > 1) {
        l.appendChild(el('h2', null, 'Ääni'));
        aanet.forEach(function (t) {
          rivi(aaniNimi(t), Soitin.aaniValinta === t.index, function () { Soitin.valitseAani(t.index); }, 'ääni');
        });
      }
      soitinEl.appendChild(l);
      Soitin.lista = l;
      kohdista(eka);
      Soitin.osd(true);
    },
    /** 0.3.4 (ydin 1.5): kohtaukset toistettavalle versiolle (tiedoston luvut tai viiden minuutin välein). */
    haeKohtaukset: function (it, pb, g) {
      kutsu('GET', '/api/items/' + encodeURIComponent(it.id) + '/kohtaukset?lahde=' + encodeURIComponent(pb.mediaSourceId || it.id)).then(function (r) {
        if (g !== Soitin.sukupolvi || !r || !r.kohtaukset || !r.kohtaukset.length) return;
        Soitin.kohtaukset = r;
        if (!Soitin.seuraava) Soitin.vihje.textContent = 'OK: tauko · ◀ ▶: siirry · ▲: kohtaukset · ▼: tekstitys ja ääni · Takaisin: lopeta';
      }, function () { /* vanha ydin tai virhe: ei kohtauksia */ });
    },
    kohtauslista: function () {
      var kk = Soitin.kohtaukset;
      if (!kk) return;
      var ROOLIT = { alkutunnus: 'Alkutunnus', lopputekstit: 'Lopputekstit', kertaus: 'Kertaus' };
      var l = el('div', 'lista kohtauslista');
      l.appendChild(el('h2', null, 'Kohtaukset'));
      if (kk.laji === 'automaattinen') l.appendChild(el('div', 'himmea', 'Viiden minuutin välein'));
      var ikkuna = el('div', 'kikkuna'), v = el('div', 'vierij');
      lisaa(ikkuna, v); lisaa(l, ikkuna);
      var nyt = video.currentTime || 0, nykyinen = null;
      kk.kohtaukset.forEach(function (x, i) {
        var nimi = x.nimi || ROOLIT[x.rooli] || ('Kohtaus ' + (i + 1));
        var r = valittava(el('div', 'jakso'), function () { Soitin.valitseKohtaus(x.alku); }, 'kohtaus ' + nimi);
        lisaa(r, el('span', 'kaika', kesto(x.alku)), document.createTextNode(nimi));
        if (x.alku <= nyt + 0.5) nykyinen = r;
        v.appendChild(r);
      });
      if (nykyinen) nykyinen.classList.add('valittu');
      soitinEl.appendChild(l);
      Soitin.lista = l;
      // Lyhyt lista ilman tyhjää tilaa; pitkä vierii 560 px:n ikkunassa.
      ikkuna.style.height = Math.min(560, v.offsetHeight) + 'px';
      var rr = ikkuna.getBoundingClientRect();
      v._raja = [rr.top + 4, rr.bottom - 4];
      kohdista(nykyinen || v.firstChild);
      Soitin.osd(true);
    },
    valitseKohtaus: function (alku) {
      Soitin.suljeLista();
      try { video.currentTime = alku; } catch (e) { Diag.loki('haku', { virhe: String(e) }); }
      if (video.paused) video.play();
      Diag.loki('kohtaus', { alku: Math.round(alku) });
    },
    valitseAani: function (indeksi) {
      var it = Soitin.kohde, kohta = Math.round((video.currentTime || 0) * TICKS);
      Soitin.suljeLista();
      if (indeksi === Soitin.aaniValinta) return;
      Diag.loki('aani', { indeksi: indeksi });
      // Ääniraidan vaihto: toisto avataan uudelleen samasta kohdasta, tekstitysvalinta säilyy.
      var lisat = { audioIndex: indeksi };
      if (Soitin.tekstiValinta >= 0) lisat.subtitleIndex = Soitin.tekstiValinta;
      Soitin.toista(it, kohta, lisat);
    },
    suljeLista: function () {
      if (Soitin.lista) { soitinEl.removeChild(Soitin.lista); Soitin.lista = null; kohd = null; Soitin.osd(false); }
    },
    valitseTeksti: function (indeksi) {
      var pb = Soitin.pb, it = Soitin.kohde, kohta = Math.round((video.currentTime || 0) * TICKS);
      Soitin.suljeLista();
      var raita = null;
      (pb.subtitles || []).forEach(function (s) { if (s.index === indeksi) raita = s; });
      var poltettuNyt = false;
      (pb.subtitles || []).forEach(function (s) { if (s.index === Soitin.tekstiValinta && s.kind === 'burn') poltettuNyt = true; });
      if ((raita && raita.kind === 'burn') || poltettuNyt || (raita && !raita.url)) {
        // Kuvaan piirrettävä tekstitys (tai sen poisto): toisto avataan uudelleen samasta kohdasta.
        var uudet = { subtitleIndex: indeksi };
        if (Soitin.lisat && Soitin.lisat.audioIndex !== undefined) uudet.audioIndex = Soitin.lisat.audioIndex;
        Soitin.toista(it, kohta, uudet);
        return;
      }
      while (video.firstChild) video.removeChild(video.firstChild);
      Soitin.tekstiValinta = indeksi;
      if (raita && raita.url) Soitin.liitaTeksti(raita);
      Diag.loki('tekstitys', { indeksi: indeksi, kieli: raita ? raita.language : null, laji: raita ? raita.kind : null });
    },
    /** 0.3.5: "+0,50 s", "−1,25 s" tai "0,00 s". */
    siirtoTeksti: function () {
      var ms = Soitin.tekstiSiirto || 0, a = Math.abs(ms);
      return (ms > 0 ? '+' : ms < 0 ? '−' : '') + Math.floor(a / 1000) + ',' + kaksi(Math.floor(a % 1000 / 10)) + ' s';
    },
    /** 0.3.5: ajoituksen muutos: tallennus tälle laitteelle ja raidan lataus uudelleen siirrettynä (lista jää auki). */
    siirraTekstia: function (raita, ms) {
      Soitin.tekstiSiirto = Math.max(-60000, Math.min(60000, Math.round(ms)));
      if (Soitin.kohde) muisti('tekstisiirto.' + Soitin.kohde.id, Soitin.tekstiSiirto === 0 ? null : Soitin.tekstiSiirto);
      Soitin.liitaTeksti(raita);
      Diag.loki('tekstitys', { ajoitus: Soitin.tekstiSiirto, indeksi: raita.index });
    },
    liitaTeksti: function (raita) {
      while (video.firstChild) video.removeChild(video.firstChild);
      Soitin.tekstiValinta = raita.index;
      var t = document.createElement('track');
      t.kind = 'subtitles'; t.srclang = raita.language || 'fi'; t.label = raita.title || '';
      t.src = BASE + raita.url + (Soitin.tekstiSiirto ? (raita.url.indexOf('?') >= 0 ? '&' : '?') + 'siirto=' + Soitin.tekstiSiirto : '');
      t.default = true;
      t.addEventListener('error', function () { Diag.loki('tekstitys', { virhe: 'raita ei latautunut', indeksi: raita.index }); });
      t.addEventListener('load', function () { Diag.loki('tekstitys', { ladattu: raita.index, riveja: t.track && t.track.cues ? t.track.cues.length : null }); });
      video.appendChild(t);
      setTimeout(function () { if (video.textTracks && video.textTracks[0]) video.textTracks[0].mode = 'showing'; }, 300);
    },

    /** Jakson lopussa: seuraava jakso alkaa itsestään 10 sekunnin kuluttua (OK = heti, Takaisin = lopeta). */
    odotaSeuraavaa: function (jakso) {
      Soitin.seuraava = jakso;
      var jaljella = 10;
      Soitin.pb = null; // ei raportoida enää päättynyttä jaksoa
      function nayta() {
        Soitin.tilaEl.textContent = 'Seuraava jakso ' + jaljella + ' s: ' + (jakso.indexNumber ? jakso.indexNumber + '. ' : '') + jakso.name;
        Soitin.vihje.textContent = 'OK: aloita heti · Takaisin: lopeta';
        Soitin.osd(true);
      }
      nayta();
      clearInterval(Soitin.seuraavaAjastin);
      Soitin.seuraavaAjastin = setInterval(function () {
        if (!Soitin.auki || Soitin.seuraava !== jakso) return clearInterval(Soitin.seuraavaAjastin);
        if (--jaljella <= 0) { clearInterval(Soitin.seuraavaAjastin); Soitin.toista(jakso, 0); } else nayta();
      }, 1000);
    },

    nappain: function (k) {
      if (Soitin.seuraava && !Soitin.lista) {
        var j = Soitin.seuraava;
        if (k === 'ok' || k === 'toista' || k === 'toistatauko') { clearInterval(Soitin.seuraavaAjastin); Soitin.toista(j, 0); }
        else if (k === 'takaisin' || k === 'seis') { clearInterval(Soitin.seuraavaAjastin); Soitin.seuraava = null; Soitin.pysayta(false); }
        return;
      }
      if (Soitin.lista) {
        if (k === 'takaisin') Soitin.suljeLista();
        else if (k === 'ylos' || k === 'alas') liiku(k, Soitin.lista);
        else if (k === 'ok' && kohd && kohd._valitse) kohd._valitse();
        return;
      }
      if (k === 'takaisin' || k === 'seis') { Soitin.pysayta(false); return; }
      if (Soitin.suoraTila) {
        if (k === 'ylos' || k === 'kanava+') Soitin.vaihdaKanava(1);
        else if (k === 'alas' || k === 'kanava-') Soitin.vaihdaKanava(-1);
        else if (k === 'ok') {
          var pb = Soitin.pb;
          if (pb && pb.subtitles && pb.subtitles.available && soitinEl.className.indexOf('osdpois') < 0) {
            muisti('tvteksti', pb.subtitles.on ? '0' : '1');
            Soitin.suora(Soitin.kanava);
          } else Soitin.osd(false);
        } else Soitin.osd(false);
        return;
      }
      if (k === 'ok' || k === 'toistatauko') { if (video.paused) video.play(); else video.pause(); Soitin.osd(false); }
      else if (k === 'toista') { video.play(); Soitin.osd(false); }
      else if (k === 'tauko') { video.pause(); Soitin.osd(true); }
      else if (k === 'vasen' || k === 'kelaa-') Soitin.siirry(k === 'vasen' ? -10 : -60);
      else if (k === 'oikea' || k === 'kelaa+') Soitin.siirry(k === 'oikea' ? 10 : 60);
      else if (k === 'ylos' && Soitin.kohtaukset) Soitin.kohtauslista();
      else if (k === 'ylos' || k === 'alas') Soitin.tekstilista();
      else Soitin.osd(false);
    }
  };

  video.addEventListener('loadedmetadata', function () {
    Diag.loki('video', { tapahtuma: 'metatiedot', kesto: video.duration, koko: [video.videoWidth, video.videoHeight] });
    if (Soitin.odottavaKohta > 1 && video.currentTime < 1) { try { video.currentTime = Soitin.odottavaKohta; } catch (e) { Diag.loki('haku', { virhe: String(e) }); } }
  });
  video.addEventListener('playing', function () { if (Soitin.auki) { Soitin.toistui = true; Soitin.tilaEl.textContent = ''; Soitin.osd(false); Diag.loki('video', { tapahtuma: 'toistuu', kohta: Math.round(video.currentTime) }); } });
  video.addEventListener('waiting', function () { if (Soitin.auki) Soitin.tilaEl.textContent = 'Ladataan…'; });
  video.addEventListener('pause', function () { if (Soitin.auki && !Soitin.suoraTila) { Soitin.tilaEl.textContent = 'Tauko'; Soitin.osd(true); } });
  video.addEventListener('timeupdate', function () { Soitin.paivita(); });
  video.addEventListener('ended', function () {
    if (!Soitin.auki || Soitin.suoraTila) return;
    var it = Soitin.kohde;
    if (!it || it.type !== 'episode') return Soitin.pysayta(false);
    Soitin.raportoi('stop');
    var g = Soitin.sukupolvi;
    kutsu('GET', '/api/items/' + encodeURIComponent(it.id) + '/next').then(function (r) {
      if (g !== Soitin.sukupolvi || !Soitin.auki) return;
      if (!r || !r.next) return Soitin.pysayta(false);
      Soitin.odotaSeuraavaa(r.next);
    }, function () { if (g === Soitin.sukupolvi) Soitin.pysayta(false); });
  });
  video.addEventListener('error', function () {
    if (!Soitin.auki || !video.getAttribute('src')) return;
    var koodi = video.error ? video.error.code : 0;
    Diag.loki('video', { tapahtuma: 'virhe', koodi: koodi });
    var pb = Soitin.pb;
    if (Soitin.suoraTila && pb && pb.subtitles && pb.subtitles.on && Soitin.kanava) {
      // Tekstitetty lähetys ei toistu: kanava avataan kerran ilman tekstitystä.
      ilmoita('Tekstitys ei ole juuri nyt saatavilla tällä kanavalla.');
      Soitin.suora(Soitin.kanava, true);
      return;
    }
    if (!Soitin.suoraTila && Soitin.kokeilu && Soitin.kohde) {
      // Kokeiluasetus (alkuperäinen ääni tai kuva) ei toistunut tällä televisiolla: sama kohta yhteensopivana.
      Diag.loki('kokeilu', { toistui: false, koodi: koodi, aani: muisti('alkupaani'), kuva: muisti('alkupkuva') });
      ilmoita('Tämä ei toistunut alkuperäisenä. Vaihdoin yhteensopivaan muotoon.', 6000);
      var lisat = { varma: true };
      if (Soitin.lisat && Soitin.lisat.subtitleIndex !== undefined) lisat.subtitleIndex = Soitin.lisat.subtitleIndex;
      if (Soitin.lisat && Soitin.lisat.audioIndex !== undefined) lisat.audioIndex = Soitin.lisat.audioIndex;
      Soitin.toista(Soitin.kohde, Math.round((video.currentTime || Soitin.odottavaKohta || 0) * TICKS), lisat);
      return;
    }
    Soitin.virhe('Toisto keskeytyi (virhe ' + koodi + ').');
  });

  // ------------------------------------------------------------ näppäimet

  var NAPIT = { 37: 'vasen', 38: 'ylos', 39: 'oikea', 40: 'alas', 13: 'ok', 10009: 'takaisin', 8: 'takaisin', 27: 'takaisin', 461: 'takaisin',
    10252: 'toistatauko', 415: 'toista', 19: 'tauko', 413: 'seis', 417: 'kelaa+', 412: 'kelaa-', 427: 'kanava+', 428: 'kanava-', 10182: 'poistu' };
  function rekisteroi() {
    try {
      if (window.tizen && window.tizen.tvinputdevice) {
        window.tizen.tvinputdevice.registerKeyBatch(['MediaPlayPause', 'MediaPlay', 'MediaPause', 'MediaStop', 'MediaFastForward', 'MediaRewind', 'ChannelUp', 'ChannelDown',
          '0', '1', '2', '3', '4', '5', '6', '7', '8', '9']);
      }
    } catch (e) { Diag.loki('napit', { virhe: String(e && e.message || e) }); }
  }
  function poistu() {
    if (Soitin.auki) Soitin.pysayta(true);
    try { if (window.tizen) window.tizen.application.getCurrentApplication().exit(); } catch (e) { Diag.loki('poistu', { virhe: String(e) }); }
  }
  document.addEventListener('keydown', function (ev) {
    var koodi = ev.keyCode;
    var k = NAPIT[koodi];
    if (!k && koodi >= 48 && koodi <= 57) k = String(koodi - 48);
    if (!k && koodi >= 96 && koodi <= 105) k = String(koodi - 96);
    if (KOE) Diag.loki('nappain', { koodi: koodi, nimi: k || null });
    var ak = document.activeElement;
    if (ak && ak.tagName === 'INPUT') {
      // Tekstikenttä (haku): kirjoitus kuuluu kentälle. Valmis (OK tai television näppäimistön Valmis 65376),
      // Takaisin tai näppäimistön Peruuta (65385) sulkee kentän; alas siirtää tuloksiin.
      if (koodi === 13 || koodi === 65376 || koodi === 65385 || koodi === 10009 || koodi === 27 || koodi === 40) {
        ev.preventDefault();
        ak.blur();
        if (koodi === 40 || koodi === 13 || koodi === 65376) setTimeout(function () { var n0 = pino[pino.length - 1]; if (n0) liiku('alas', n0.el); }, 700);
      }
      return;
    }
    if (!k) return;
    ev.preventDefault();
    if (k === 'poistu') return poistu();
    if (Soitin.auki) return Soitin.nappain(k);
    var n = pino[pino.length - 1];
    if (!n) return;
    if (n.nappain && n.nappain(k)) return;
    if (k === 'ok') { if (kohd && kohd._valitse) kohd._valitse(); }
    else if (k === 'takaisin') { if (!takaisin()) poistu(); }
    else if (k === 'vasen' || k === 'oikea' || k === 'ylos' || k === 'alas') liiku(k, n.el);
  });
  document.addEventListener('visibilitychange', function () {
    if (document.hidden) { if (Soitin.auki) Soitin.pysayta(false); return; }
    // Televisio pitää sovelluksen joskus muistissa päiväkausia: palatessa ladataan uudelleen, jotta päivitys tulee käyttöön.
    if (Date.now() - KAYNNISTETTY > 3600000 && !Soitin.auki) location.reload();
  });

  // ------------------------------------------------------------ käynnistys

  function aloita() {
    if (Soitin.auki) Soitin.pysayta(false);
    token = muisti('token');
    if (!token) return nayta(Liitos(), true);
    kutsu('GET', '/api/me').then(function (m) {
      me = m;
      if (m.profile) nayta(Paa(), true); else nayta(Profiilit(), true);
    }, function (v) {
      if (v.status === 401) return; // kutsu() ohjasi jo liittämiseen
      var n = { nimi: 'virhe', el: el('div', 'keski') };
      var uudelleen = valittava(el('div', 'nappi', 'Yritä uudelleen'), aloita, 'Yritä uudelleen');
      lisaa(n.el, el('h1', null, 'Deplex ei vastaa'), el('div', 'himmea', virheteksti(v)), uudelleen);
      n.avattu = function () { kohdista(uudelleen); };
      nayta(n, true);
    });
  }

  rekisteroi();
  Diag.loki('kaynnistys', Diag.kyvyt());
  aloita();
  window.MediaKevyt = { Diag: Diag, versio: VERSIO, lahde: LAHDE };
  window.MEDIA_KEVYT_KAYNNISSA = true;
})();
/* MEDIA-KEVYT-LOPPU */
