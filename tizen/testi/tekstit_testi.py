#!/usr/bin/env python3
"""Samsung-sovelluksen (tizen/js/app.js) käännösten eheys: jokaisella koodin tekstillä on rivi TEKSTIT-taulukossa,
rivejä ei jää käyttämättä, muut kielet kuin pohjoissaame ovat täydet ja {x}-kohdat ovat samat joka kielessä. Lisäksi
etsitään suomenkielisiä näkyviä tekstejä, jotka eivät kulje _()-funktion kautta. Ei tarvitse palvelinta."""
import json
import re
import subprocess
import sys
from pathlib import Path

APP = Path(__file__).resolve().parents[1] / 'js' / 'app.js'
KIELET = ['en', 'se', 'sv', 'nb', 'de', 'zh']
virheita = 0


def ok(nimi: str, ehto: object, lisa: object = '') -> None:
    global virheita
    if not ehto:
        virheita += 1
    print(('OK ' if ehto else 'VIRHE ') + nimi + (f' {lisa}' if lisa != '' and not ehto else ''))


koodi = APP.read_text()
alku = koodi.index('  var TEKSTIT = {')
loppu = koodi.index('\n  };', alku) + 5
nimet_alku = koodi.index('  var KIELINIMET = [')
nimet_loppu = koodi.index('\n  ];', nimet_alku) + 5
js = koodi[alku:loppu] + koodi[nimet_alku:nimet_loppu] + '\nconsole.log(JSON.stringify([TEKSTIT, KIELINIMET]));'
taulu, nimet = json.loads(subprocess.run(['node', '-e', js], check=True, capture_output=True, text=True).stdout)
muu = koodi[:alku] + koodi[loppu:nimet_alku] + koodi[nimet_loppu:]

avain = r"'((?:[^'\\]|\\.)*)'"
kaytetyt = {m.replace("\\'", "'") for m in re.findall(r"\b_\(" + avain, muu)}
# jaksonPaikka(it, 'K{k} J{j}') välittää tekstin eteenpäin.
kaytetyt |= set(re.findall(r"jaksonPaikka\(it, " + avain, muu))
ok('jokaisella tekstillä on käännösrivi', kaytetyt <= set(taulu), sorted(kaytetyt - set(taulu)))
ok('käännösrivejä ei jää käyttämättä', set(taulu) <= kaytetyt, sorted(set(taulu) - kaytetyt))
ok('rivillä on kuusi kieltä', all(len(r) == 6 for r in taulu.values()), [k for k, r in taulu.items() if len(r) != 6])
for i, k in enumerate(KIELET):
    puuttuu = [t for t, r in taulu.items() if not r[i]]
    if k == 'se':
        print(f'   pohjoissaame: {len(taulu) - len(puuttuu)}/{len(taulu)} tekstiä, muut suomeksi')
    else:
        ok(f'{k}: kaikki tekstit käännetty', not puuttuu, puuttuu)
kohdat = lambda t: sorted(re.findall(r'\{\w+\}', t))
ok('samat {x}-kohdat joka kielessä', not [t for t, r in taulu.items() for x in r if x and kohdat(x) != kohdat(t)],
   [(t, x) for t, r in taulu.items() for x in r if x and kohdat(x) != kohdat(t)])
ok('kielten nimet: suomi ja muut kielet pohjoissaamea lukuun ottamatta', all(len(r) == 8 and all(r[i] for i in (0, 1, 2, 4, 5, 6, 7)) for r in nimet))
tunnisteet = [k for r in nimet for k in r[0].split()]
ok('kielitunniste vain kerran', len(tunnisteet) == len(set(tunnisteet)))

# Näkyvä suomi ilman _()-kutsua: el(…, 'teksti'), textContent = 'teksti', ilmoita('teksti').
suorat = re.findall(r"(?:textContent = |ilmoita\(|el\('\w+', (?:null|'[\w ]*'), )" + avain, muu)
epailyt = [t for t in suorat if re.search(r'[A-Za-zÅÄÖåäö]{3,}', t) and t not in ('Deplex',)]
ok('ei näkyvää tekstiä käännösten ohi', not epailyt, epailyt)

print('TULOS:', 'OK' if not virheita else f'{virheita} virhettä')
sys.exit(1 if virheita else 0)
