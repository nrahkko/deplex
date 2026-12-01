/* Media kevyt: lataaja. Hakee käyttöliittymän (app.js + app.css) Median palvelimelta, jotta sovellus päivittyy
   ilman asennusta televisioon. Jos palvelin ei vastaa tai haettu versio ei käynnisty, käytetään viimeksi toiminutta
   versiota television muistista ja viime kädessä paketin mukana tullutta versiota. ES5. */
(function () {
  'use strict';
  var BASE = typeof window.MEDIA_BASE === 'string' ? window.MEDIA_BASE : 'https://media.example.org';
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

  if (window.MEDIA_KEVYT_PAIKALLINEN) return paketista('paikallinen');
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
})();
