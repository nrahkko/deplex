// beta.63: kanavalogon tunnistuksen yksikkötesti (web/src/lib/logo.ts) keinotekoisella kuvalla.
// Oikeilla tallenteilla tehty tarkistus: <kehityskone> (node_tarkistus.mjs, logo_proto2.py).
// Ajo: node --experimental-strip-types tools/testi/logo_testi.mjs
import { Logomalli, reunat, LEVEYS, KORKEUS, KYPSA, RAJA } from '../../web/src/lib/logo.ts';

globalThis.btoa ??= (s) => Buffer.from(s, 'binary').toString('base64');
globalThis.atob ??= (s) => Buffer.from(s, 'base64').toString('binary');
let virheita = 0;
const check = (nimi, ehto, lisa = '') => {
  console.log((ehto ? '  OK  ' : '  VIRHE ') + nimi + (ehto ? '' : `  [${lisa}]`));
  if (!ehto) virheita++;
};
let siemen = 7;
const rnd = () => ((siemen = (siemen * 1103515245 + 12345) & 0x7fffffff) / 0x7fffffff);

/** Kohinakuva (ohjelma tai mainos); logo = kiinteä kehys ja vinoviiva; palkki = kuvasuhteen mustan palkin reuna. */
function kuva({ logo = false, palkki = false, haalea = false } = {}) {
  const g = new Uint8Array(LEVEYS * KORKEUS);
  // Vaihtuva tausta kuten oikeassa kuvassa: kuvakohtainen kirkkaus ja lievä paikallinen vaihtelu.
  const pohja = 30 + rnd() * 170;
  for (let y = 0; y < KORKEUS; y += 4) for (let x = 0; x < LEVEYS; x += 4) {
    const v = Math.floor(pohja + (rnd() - 0.5) * 50);
    for (let dy = 0; dy < 4; dy++) for (let dx = 0; dx < 4; dx++) g[(y + dy) * LEVEYS + x + dx] = v;
  }
  if (palkki) for (let y = 0; y < 40; y++) for (let x = 0; x < LEVEYS; x++) g[y * LEVEYS + x] = 0;
  if (logo) {
    const k = haalea ? 90 : 255;
    for (let y = 12; y < 32; y++) for (let x = 100; x < 130; x++) {
      const reuna = y < 14 || y > 29 || x < 102 || x > 127 || Math.abs((y - 12) * 1.5 - (x - 100)) < 1.5;
      const i = y * LEVEYS + x;
      g[i] = reuna ? Math.min(255, g[i] * (haalea ? 0.6 : 0) + k) : palkki ? 0 : g[i];
    }
  }
  return reunat(g);
}

console.log('L1. Oppiminen');
const m = new Logomalli();
for (let i = 0; i < KYPSA - 1; i++) m.opi(kuva({ logo: true }));
check('ei valmis ennen 60 näytettä', !m.valmis());
m.opi(kuva({ logo: true }));
check('valmis 60 näytteen jälkeen', m.valmis() && m.laatu() > 14, m.laatu());
const ilman = Array.from({ length: 200 }, () => m.osuma(kuva()));
const kanssa = Array.from({ length: 200 }, () => m.osuma(kuva({ logo: true })));
check('ilman logoa osuma jää alle rajan', Math.max(...ilman) < RAJA - 0.2, Math.max(...ilman).toFixed(2));
check('logon kanssa osuma ylittää rajan', Math.min(...kanssa) > RAJA + 0.1, Math.min(...kanssa).toFixed(2));

console.log('L2. Mainokset eivät pilaa valmista mallia');
const ennen = m.n;
for (let i = 0; i < 250; i++) m.opi(kuva());
check('malli ei päivity mainoskuvista', m.n === ennen && m.valmis());
check('logo tunnistuu pitkän katkon jälkeen', m.osuma(kuva({ logo: true })) > RAJA);
for (let i = 0; i < 100; i++) m.opi(kuva());
check('yli 10 min ilman logoa nollaa mallin (kanavan logo vaihtui tai malli oli väärä)', m.n < KYPSA && !m.valmis(), m.n);

console.log('L3. Kuvasuhteen musta palkki (viiva) ei aiheuta osumaa');
const p = new Logomalli();
for (let i = 0; i < KYPSA; i++) p.opi(kuva({ logo: true, palkki: true }));
check('malli valmis palkin kanssa', p.valmis());
const mainosPalkilla = Array.from({ length: 100 }, () => p.osuma(kuva({ palkki: true })));
check('mainos, jossa sama palkki mutta ei logoa: ei osumaa', Math.max(...mainosPalkilla) < RAJA - 0.15, Math.max(...mainosPalkilla).toFixed(2));
check('ohjelma palkilla ja logolla: osuma', p.osuma(kuva({ logo: true, palkki: true })) > RAJA);

console.log('L4. Kulma ilman logoa ja tallennus');
const tyhja = new Logomalli();
for (let i = 0; i < KYPSA * 2; i++) tyhja.opi(kuva());
check('pelkkä vaihtuva kuva: malli ei valmistu', !tyhja.valmis() && tyhja.laatu() === 0);
for (let i = 0; i < KYPSA * 5; i++) tyhja.opi(kuva());
check('valmistumaton malli aloittaa alusta', tyhja.n < KYPSA * 6);
const m2 = new Logomalli();
for (let i = 0; i < KYPSA + 20; i++) m2.opi(kuva({ logo: true }));
const vienti = m2.vie();
const m3 = Logomalli.tuo(vienti);
check('tallennus ja lataus säilyttävät mallin', m3.valmis() && m3.n === m2.n && Math.abs(m3.osuma(kuva({ logo: true })) - m2.osuma(kuva({ logo: true }))) < 0.1
  && m3.osuma(kuva()) < RAJA - 0.2, vienti.length);
check('tallennusmuodon koko alle 25 kt', vienti.length < 25000, vienti.length);
check('rikkinäinen tallenne = tyhjä malli', !Logomalli.tuo('xyz').valmis() && !Logomalli.tuo(null).valmis() && !Logomalli.tuo('5:AAAA').valmis());

console.log();
if (virheita) { console.log(`VIRHEITÄ ${virheita}`); process.exit(1); }
console.log('Logon tunnistus OK');
