// Samsung-sovelluksen läpikäynti Chromium 56:ssa. Käynnistetään: python3 tizen/testi/chromium56_e2e.py
// Node 7: ei async-funktioita, joten vaiheet ovat generaattoreita (yield odottaa lupausta).
'use strict';
const {app, BrowserWindow} = require('electron');
const fs = require('fs');
const OSOITE = process.env.KEVYT || 'http://127.0.0.1:8790', KUVAT = process.env.KUVAT || '/tmp/kevyt56';
const TOKEN = process.env.TV_TOKEN, LAITE = process.env.TV_LAITE;
if (!fs.existsSync(KUVAT)) fs.mkdirSync(KUVAT);
app.commandLine.appendSwitch('lang', process.env.KIELI || 'fi');
app.disableHardwareAcceleration();
if (process.env.PROFIILI) app.setPath('userData', process.env.PROFIILI); // tyhjä televisio joka ajolla
let w, virheita = 0;
const odota = ms => new Promise(ok => setTimeout(ok, ms));
const js = koodi => w.webContents.executeJavaScript(koodi, true);
function check(nimi, ehto, lisa) { if (!ehto) virheita++; console.log((ehto ? '  OK   ' : '  VIRHE ') + nimi + (ehto ? '' : ' -> ' + JSON.stringify(lisa))); }
function* paina(...napit) { for (const n of napit) { w.webContents.sendInputEvent({type: 'keyDown', keyCode: n}); w.webContents.sendInputEvent({type: 'keyUp', keyCode: n}); yield odota(140); } }
function* kuva(nimi) { const k = yield new Promise(ok => w.capturePage(ok)); fs.writeFileSync(KUVAT + '/' + nimi + '.png', k.toPNG ? k.toPNG() : k.toPng()); }
function* kunnes(ehto, ms) { const loppu = Date.now() + (ms || 15000); while (Date.now() < loppu) { if (yield js('!!(' + ehto + ')')) return true; yield odota(100); } check('odotettiin: ' + ehto.slice(0, 120), false); return false; }
const kohd = () => js("(function(){var e=document.querySelector('.kohd');return e?(e.getAttribute('data-nimi')||e.textContent):null})()");
const nakyma = () => js("window.MediaKevyt.Diag.rivit.filter(function(r){return r.laji==='nakyma'}).slice(-1)[0].d.nimi");
function* valikkoon(nimi) { for (let i = 0; i < 12; i++) { if ((yield kohd()) === 'valikko ' + nimi) return; yield* paina('Down'); } for (let i = 0; i < 12; i++) { if ((yield kohd()) === 'valikko ' + nimi) return; yield* paina('Up'); } check('valikko ' + nimi, false, yield kohd()); }

function* testi() {
  check('moottori on Chromium 56', process.versions.chrome.indexOf('56.') === 0, process.versions.chrome);
  yield new Promise(ok => { w.webContents.once('did-finish-load', ok); w.loadURL(OSOITE + '/index.html'); });
  yield* kunnes("document.querySelector('.koodi') && /-/.test(document.querySelector('.koodi').textContent)");
  yield odota(300);
  check('liittäminen: koodi ja seitsemän lippua', (yield js("document.querySelectorAll('.kielinappi .lippu svg').length")) === 7);
  check('kieli moottorin kielestä', (yield js('window.MediaKevyt.kieli')) === 'en', yield js('[window.MediaKevyt.kieli, navigator.language]'));
  yield* kuva('01_liitos');
  yield js(`localStorage.setItem('media.token', '${TOKEN}'); localStorage.setItem('media.laite', '${LAITE}'); localStorage.setItem('media.kieli', 'fi')`);
  yield new Promise(ok => { w.webContents.once('did-finish-load', ok); w.webContents.reload(); });
  yield* kunnes("document.querySelectorAll('.valikko .rivi').length >= 7");
  yield odota(1200);
  yield* kuva('02_koti');
  yield* valikkoon('Suora TV');
  yield* kunnes("document.querySelector('.opasrivi')");
  yield* paina('Right', 'Up');
  check('ohjelmaopas listan ylimpänä', (yield kohd()) === 'Ohjelmaopas', yield kohd());
  yield* kuva('03_kanavat');
  yield* paina('Return');
  yield* kunnes("document.querySelector('.opasSolu.nyt.valittu')");
  yield* paina('Right', 'Down');
  check('opas piirtyy', (yield js("document.querySelectorAll('.opasSolu:not(.tyhja)').length")) > 6);
  yield* kuva('04_opas');
  yield* paina('Escape', 'Escape');
  yield* valikkoon('Elokuvat');
  yield* kunnes("document.querySelector('.ruudukko .kortti')");
  yield odota(800);
  yield* kuva('05_elokuvat');
  yield* paina('Right', 'Up');
  while ((yield kohd()) !== 'suodatin järjestys') yield* paina('Left');
  yield* paina('Return');
  check('järjestyslista', (yield nakyma()) === 'valinta', yield nakyma());
  yield* kuva('06_jarjestys');
  yield* paina('Down', 'Return');
  yield odota(700);
  check('järjestys vaihtui', (yield js("document.querySelector('.suodatin .nappi').textContent")).indexOf('Julkaisuvuosi') > 0);
  yield js("(function(){var l=document.querySelectorAll('.ruudukko .kortti');for(var i=0;i<l.length;i++)if(l[i].textContent.indexOf('Revontulten')>=0){l[i]._valitse();return}})()");
  yield* kunnes("document.querySelector('.kohde .nappi.kohd')");
  yield odota(1200);
  yield* paina('Down');
  check('äänen ja tekstityksen valinta', ['Ääni', 'Tekstitys'].indexOf(yield kohd()) >= 0, yield kohd());
  yield* kuva('07_elokuva');
  yield* paina('Up');
  yield* paina('Return');
  yield* kunnes("document.body.classList.contains('toisto')");
  yield odota(3000);
  // Tässä moottorissa ei ole HLS-soitinta (televisiossa on oma), joten vain osoite tarkistetaan.
  check('video sai osoitteen', ((yield js("document.getElementById('video').getAttribute('src')")) || '').indexOf('/stream/') === 0);
  yield* paina('Down');
  yield odota(300);
  check('tekstitys- ja äänilista', (yield js("document.querySelectorAll('#soitin .lista .jakso').length")) >= 3);
  yield* kuva('08_lista');
  yield* paina('Down', 'Return');
  yield odota(800);
  yield* kuva('09_tekstitys');
  check('tekstitysraita liitetty', yield js("!!document.querySelector('#video track') || !!document.querySelector('#soitin .tila')"));
  yield* paina('Escape');
  yield odota(900);
  yield* paina('Escape', 'Escape');
  yield* valikkoon('Sarjat');
  yield* kunnes("document.querySelector('.ruudukko .kortti')");
  yield odota(500);
  yield* paina('Right', 'Return');
  yield* kunnes("document.querySelector('.jaksorivi')");
  yield odota(1000);
  yield* kuva('10_sarja');
  yield* paina('Down');
  check('kaudelta jaksoon', ((yield kohd()) || '').indexOf('jakso ') === 0, yield kohd());
  yield* paina('Escape', 'Escape');
  yield* valikkoon('Asetukset');
  yield* kunnes("document.querySelector('.sisalto .kielinappi')");
  yield* paina('Right');
  check('otsikko ei nouse ruudun reunaan', (yield js("document.querySelector('.sisalto h2').getBoundingClientRect().top")) >= 48);
  yield* kuva('11_asetukset');
  yield js("(function(){var l=document.querySelectorAll('.kielinappi');for(var i=0;i<l.length;i++)if(l[i].getAttribute('lang')==='de')l[i]._valitse()})()");
  yield odota(300);
  check('kielen vahvistus', (yield js("document.querySelectorAll('.kielivahvistus h2').length")) === 2);
  yield* kuva('12_kielivahvistus');
  yield* paina('Return');
  yield odota(1500);
  yield* kunnes("document.querySelectorAll('.valikko .rivi').length >= 7");
  yield odota(1000);
  check('saksaksi', (yield js("document.querySelector('.valikko .rivi').textContent")) === 'Start');
  yield* kuva('13_koti_de');
  const virheet = yield js("window.MediaKevyt.Diag.rivit.filter(function(r){return r.laji==='virhe'})");
  check('ei JavaScript-virheitä', virheet.length === 0, virheet);
}
function aja(g) { return new Promise((ok, ei) => { (function askel(m, a) { let r; try { r = g[m](a); } catch (e) { return ei(e); } if (r.done) return ok(r.value); Promise.resolve(r.value).then(x => askel('next', x), e => askel('throw', e)); })('next'); }); }
app.on('ready', () => {
  w = new BrowserWindow({width: 1920, height: 1080, frame: false, show: true, webPreferences: {nodeIntegration: false, backgroundThrottling: false}});
  w.webContents.on('console-message', (e, taso, viesti) => { if (taso >= 2) console.log('  konsoli: ' + viesti.slice(0, 200)); });
  aja(testi()).then(() => 0, e => { console.log('  VIRHE ' + (e && e.stack || e)); virheita++; }).then(() => { console.log(virheita ? `EPÄONNISTUI ${virheita}` : 'Chromium 56: kaikki tarkistukset läpi.'); app.exit(virheita ? 1 : 0); });
});
