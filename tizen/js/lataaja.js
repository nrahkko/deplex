/* Deplex kevyt: lataaja. Hakee käyttöliittymän (app.js + app.css) Deplex-palvelimelta, jotta sovellus päivittyy
   ilman asennusta televisioon. Jos palvelin ei vastaa tai haettu versio ei käynnisty, käytetään viimeksi toiminutta
   versiota television muistista ja viime kädessä paketin mukana tullutta versiota. ES5. */
(function () {
  'use strict';
  // 0.25.0: yleinen paketti (julkaisun .wgt) ei sisällä palvelimen osoitetta: MEDIA_KYSY = true, ja osoite kysytään
  // ensimmäisellä käynnistyksellä ja tallennetaan television muistiin.
  var BASE = typeof window.MEDIA_BASE === 'string' ? window.MEDIA_BASE : '';
  var ALKU = '/* Media kevyt', LOPPU = '/* MEDIA-KEVYT-LOPPU */';
  var valmis = false;

  function muisti(k, v) {
    try {
      if (v === undefined) return window.localStorage.getItem('media.kevyt.' + k);
      if (v === null) window.localStorage.removeItem('media.kevyt.' + k);
      else window.localStorage.setItem('media.kevyt.' + k, v);
    } catch (e) { /* muisti täynnä tai pois käytöstä: toimitaan ilman välimuistia */ }
    return null;
  }
  function tiiviste(s) {
    var h = 5381;
    for (var i = 0; i < s.length; i++) h = ((h << 5) + h + s.charCodeAt(i)) | 0;
    return s.length + ':' + (h >>> 0).toString(16);
  }
  function kelpaa(js) {
    return typeof js === 'string' && js.length > 2000 && js.indexOf(ALKU) === 0 && js.indexOf(LOPPU) > js.length - 200;
  }
  function hae(polku, ok, virhe) {
    var x = new XMLHttpRequest(), loppu = false;
    function paata(f, a) { if (!loppu) { loppu = true; f(a); } }
    try {
      x.open('GET', BASE + polku + '?t=' + Date.now(), true);
      x.timeout = 5000;
      x.onload = function () { if (x.status === 200) paata(ok, x.responseText); else paata(virhe); };
      x.onerror = x.ontimeout = function () { paata(virhe); };
      x.send();
    } catch (e) { paata(virhe); }
  }
  function tyylit(css) {
    var vanha = document.getElementById('kevyt-tyylit');
    if (vanha) vanha.parentNode.removeChild(vanha);
    var s = document.createElement('style');
    s.id = 'kevyt-tyylit';
    s.appendChild(document.createTextNode(css));
    document.head.appendChild(s);
  }
  function siivoa() {
    var j = document.getElementById('juuri');
    while (j && j.firstChild) j.removeChild(j.firstChild);
    var vanha = document.getElementById('kevyt-tyylit');
    if (vanha) vanha.parentNode.removeChild(vanha);
  }
  /** Ajaa haetun version. Palauttaa true, jos sovellus käynnistyi (kutsui MEDIA_KEVYT_OK). */
  function aja(js, css, lahde) {
    window.MEDIA_KEVYT_LAHDE = lahde;
    window.MEDIA_KEVYT_KAYNNISSA = false;
    tyylit(css);
    try { (0, eval)(js); } catch (e) { window.MEDIA_KEVYT_VIRHE = String(e && e.message || e); }
    if (window.MEDIA_KEVYT_KAYNNISSA) return true;
    siivoa();
    return false;
  }
  function paketista(syy) {
    if (valmis) return;
    valmis = true;
    window.MEDIA_KEVYT_LAHDE = 'paketti' + (syy ? ' (' + syy + ')' : '');
    var l = document.createElement('link');
    l.rel = 'stylesheet'; l.href = 'css/app.css';
    document.head.appendChild(l);
    var s = document.createElement('script');
    s.src = 'js/app.js';
    document.body.appendChild(s);
  }
  function muistista(syy) {
    var js = muisti('js'), css = muisti('css');
    if (kelpaa(js) && css && tiiviste(js) !== muisti('huono') && aja(js, css, 'muisti' + (syy ? ' (' + syy + ')' : ''))) { valmis = true; return; }
    paketista(syy);
  }

  /** Kelvollinen palvelimen osoite: vain https (sovellus ajaa palvelimelta haetun koodin). Testipaketti voi sallia
      http:n (MEDIA_KOE_HTTP), jota tuotantopaketissa ei ole. Palauttaa normalisoidun osoitteen tai null. */
  function osoiteKelpaa(s) {
    s = String(s || '').replace(/^\s+|\s+$/g, '').replace(/\/+$/, '');
    if (s && s.indexOf('://') < 0) s = 'https://' + s;
    var kaava = window.MEDIA_KOE_HTTP ? /^https?:\/\/[A-Za-z0-9]([A-Za-z0-9.-]*[A-Za-z0-9])?(:[0-9]{1,5})?(\/[A-Za-z0-9._~\/-]*)?$/
      : /^https:\/\/[A-Za-z0-9]([A-Za-z0-9.-]*[A-Za-z0-9])?(:[0-9]{1,5})?(\/[A-Za-z0-9._~\/-]*)?$/;
    return kaava.test(s) ? s : null;
  }

  // Osoitteen kyselyn tekstit (samat kuin Android TV -sovelluksessa). Muut tekstit ovat app.js:ssä, joka tulee palvelimelta.
  var TEKSTIT = {
    fi: { ohje: 'Kirjoita Deplex-palvelimesi osoite, sama jolla avaat Deplexin selaimessa.', muoto: 'Osoite ei kelpaa. Käytä muotoa deplex.example.org (https).',
      yhteys: 'Yhdistetään…', muu: 'Osoitteessa ei vastaa Deplex-palvelin.', verkko: 'Palvelin ei vastannut. Tarkista osoite ja television verkkoyhteys.' },
    en: { ohje: 'Enter the address of your Deplex server, the one you open Deplex with in a browser.', muoto: 'That address is not valid. Use the form deplex.example.org (https).',
      yhteys: 'Connecting…', muu: 'No Deplex server answered at that address.', verkko: 'The server did not respond. Check the address and the TV\'s network connection.' },
    se: { ohje: 'Čále iežat Deplex-bálvá čujuhusa, ovdamearkka dihte deplex.example.org.', muoto: 'Čujuhus ii dohkke. Geavat hámi deplex.example.org (https).',
      yhteys: 'Laktása…', muu: 'Čujuhusas ii vástit Deplex-bálvá.', verkko: 'Čujuhusas ii vástit Deplex-bálvá.' },
    sv: { ohje: 'Skriv adressen till din Deplex-server, samma som du öppnar Deplex med i webbläsaren.', muoto: 'Adressen är inte giltig. Använd formen deplex.example.org (https).',
      yhteys: 'Ansluter…', muu: 'Ingen Deplex-server svarar på adressen.', verkko: 'Servern svarade inte. Kontrollera adressen och tv:ns nätverksanslutning.' },
    nb: { ohje: 'Skriv inn adressen til Deplex-serveren din, den samme som du åpner Deplex med i nettleseren.', muoto: 'Adressen er ugyldig. Bruk formen deplex.example.org (https).',
      yhteys: 'Kobler til…', muu: 'Ingen Deplex-server svarer på adressen.', verkko: 'Serveren svarte ikke. Sjekk adressen og nettverkstilkoblingen til TV-en.' },
    de: { ohje: 'Gib die Adresse deines Deplex-Servers ein, dieselbe, mit der du Deplex im Browser öffnest.', muoto: 'Die Adresse ist ungültig. Verwende die Form deplex.example.org (https).',
      yhteys: 'Verbinde…', muu: 'Unter dieser Adresse antwortet kein Deplex-Server.', verkko: 'Der Server hat nicht geantwortet. Prüfe die Adresse und die Netzwerkverbindung des Fernsehers.' },
    zh: { ohje: '输入你的 Deplex 服务器地址，与在浏览器中打开 Deplex 的地址相同。', muoto: '地址无效。请使用 deplex.example.org (https) 格式。',
      yhteys: '正在连接…', muu: '该地址没有 Deplex 服务器响应。', verkko: '服务器没有响应。请检查地址和电视的网络连接。' }
  };
  /** Kieli kuten app.js:ssä: tallennettu valinta → television valikkokieli → englanti. */
  function tekstit() {
    var k = null, tv = String(navigator.language || '').toLowerCase();
    try { k = window.localStorage.getItem('media.kieli'); } catch (e) { /* ei muistia */ }
    if (/^(nn|no)(-|$)/.test(tv)) tv = 'nb';
    return TEKSTIT[k] || TEKSTIT[tv.split('-')[0]] || TEKSTIT.en;
  }

  /** Palvelimen osoitteen kysely (yleinen paketti). Kaukosäätimellä: OK avaa näppäimistön, valmis-näppäin tallentaa. */
  function kysyPalvelin(valmisF) {
    var t = tekstit();
    siivoa();
    var j = document.getElementById('juuri');
    var laatikko = document.createElement('div');
    laatikko.setAttribute('style', 'position:absolute;left:260px;top:250px;width:1400px;font:40px sans-serif;color:#e8e8e8');
    laatikko.innerHTML = '<div style="font:700 72px sans-serif;color:#e0bc68;margin-bottom:40px">Deplex</div><div style="margin-bottom:24px"></div>';
    laatikko.lastChild.textContent = t.ohje;
    var kentta = document.createElement('input');
    kentta.type = 'url';
    kentta.id = 'palvelin';
    kentta.placeholder = 'deplex.example.org';
    kentta.setAttribute('style', 'width:1300px;font:44px sans-serif;padding:18px;border:3px solid #e0bc68;background:#161b28;color:#fff');
    var tila = document.createElement('div');
    tila.id = 'palvelin-tila';
    tila.setAttribute('style', 'margin-top:24px;min-height:50px;color:#c9a7a7');
    laatikko.appendChild(kentta);
    laatikko.appendChild(tila);
    j.appendChild(laatikko);
    var kesken = false;
    function tarkista() {
      if (kesken) return;
      var o = osoiteKelpaa(kentta.value);
      if (!o) { tila.textContent = t.muoto; return; }
      kesken = true;
      tila.textContent = t.yhteys;
      var vanha = BASE;
      BASE = o;
      hae('/kevyt/app.js', function (js) {
        kesken = false;
        if (!kelpaa(js)) { BASE = vanha; tila.textContent = t.muu; return; }
        muisti('palvelin', o);
        window.MEDIA_BASE = o;
        siivoa();
        valmisF();
      }, function () {
        kesken = false;
        BASE = vanha;
        tila.textContent = t.verkko;
      });
    }
    kentta.addEventListener('keydown', function (e) {
      if (e.keyCode === 13 || e.keyCode === 65376) { e.preventDefault(); tarkista(); }
    });
    kentta.addEventListener('change', tarkista);
    kentta.focus();
  }

  if (window.MEDIA_KEVYT_PAIKALLINEN) return paketista('paikallinen');
  if (window.MEDIA_KYSY) {
    var tallennettu = osoiteKelpaa(muisti('palvelin'));
    if (!tallennettu) return kysyPalvelin(kaynnista);
    BASE = window.MEDIA_BASE = tallennettu;
  }
  kaynnista();

  function kaynnista() {
  var saatu = {}, odottaa = 2, epaonnistui = false;
  function osa(nimi) {
    return function (teksti) {
      saatu[nimi] = teksti;
      if (--odottaa > 0) return;
      if (epaonnistui || !kelpaa(saatu.js) || !saatu.css || saatu.css.length < 200) return muistista('palvelin ei vastannut');
      var t = tiiviste(saatu.js);
      if (t === muisti('huono')) return muistista('palvelimen versio ei käynnistynyt aiemmin');
      if (aja(saatu.js, saatu.css, 'palvelin')) {
        valmis = true;
        if (muisti('tiiviste') !== t + '|' + tiiviste(saatu.css)) { muisti('js', saatu.js); muisti('css', saatu.css); muisti('tiiviste', t + '|' + tiiviste(saatu.css)); }
      } else {
        muisti('huono', t);
        muistista('palvelimen versio ei käynnistynyt');
      }
    };
  }
  function virhe(nimi) { return function () { epaonnistui = true; osa(nimi)(null); }; }
  hae('/kevyt/app.js', osa('js'), virhe('js'));
  hae('/kevyt/app.css', osa('css'), virhe('css'));
  }
})();
