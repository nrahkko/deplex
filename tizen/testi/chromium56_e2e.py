#!/usr/bin/env python3
"""Samsung-sovellus oikealla vanhalla moottorilla: Electron 1.6.11 = Chromium 56.0.2924.87, sama kuin Tizen 4.0 -televisiossa.

Käy päänäkymät läpi näppäimillä, tarkistaa ettei JavaScript-virheitä tule ja ottaa kuvat (KUVAT, oletus /tmp/kevyt56).
Video ei toistu: työpöytä-Chromium 56:ssa ei ole HLS-soitinta, televisiossa on oma. Muut testit ajetaan nykyisellä
Chromiumilla, joten tämä on ainoa, joka näkee vanhan moottorin puutteet ilman televisiota.

Ajetaan käsin (ei aja_testit.sh:ssa): testiympäristö ja välityspalvelin kuten muissa (ks. apurit.py), x86-64 Linux, xvfb,
cc ja GTK 2 (Ubuntu 24.04: libgtk2.0-0t64). Electron haetaan GitHubista kerran välimuistiin ja tarkistetaan SHA-256:lla."""
import hashlib
import io
import os
import struct
import subprocess
import sys
import tempfile
import urllib.request
import zipfile

VERSIO = "1.6.11"
SHA256 = "b3b5151f047657fbb26b812d1b02117f526455f39b353d476b9afddc2849d448"
OSOITE = f"https://github.com/electron/electron/releases/download/v{VERSIO}/electron-v{VERSIO}-linux-x64.zip"
KANSIO = os.path.join(os.environ.get("XDG_CACHE_HOME", os.path.expanduser("~/.cache")), f"deplex-electron-{VERSIO}")
GCONF = ("gconf_client_add_dir gconf_client_get gconf_client_get_bool gconf_client_get_default gconf_client_get_int gconf_client_get_list "
         "gconf_client_get_string gconf_client_notify_add gconf_client_notify_remove gconf_client_remove_dir gconf_entry_get_key "
         "gconf_entry_get_value gconf_value_free gconf_value_get_bool gconf_value_get_string").split()


def piilota(data: bytearray, alku: str) -> int:
    """Poistaa ohjelman viedyt `alku`-alkuiset symbolit dynaamisesta taulusta: ohjelman oma vanha HarfBuzz menisi muuten
    järjestelmän Pangon edelle ja kaataisi sen."""
    shoff = struct.unpack_from("<Q", data, 0x28)[0]
    koko, maara = struct.unpack_from("<HH", data, 0x3A)
    osat = [struct.unpack_from("<IIQQQQIIQQ", data, shoff + i * koko) for i in range(maara)]
    dynsym = next(o for o in osat if o[1] == 11)
    nimet, n = osat[dynsym[6]][4], 0
    for o in range(dynsym[4], dynsym[4] + dynsym[5], 24):
        nimi, info, muu, osa, _, pituus = struct.unpack_from("<IBBHQQ", data, o)
        if osa and data[nimet + nimi:nimet + nimi + len(alku)] == alku.encode():
            struct.pack_into("<IBBHQQ", data, o, nimi, info, muu, 0, 0, 0)
            n += 1
    return n


def valmistele() -> str:
    ohjelma = os.path.join(KANSIO, "electron")
    if os.path.exists(os.path.join(KANSIO, "libgconf-2.so.4")):
        return ohjelma
    print(f"Haetaan Electron {VERSIO}…")
    data = urllib.request.urlopen(OSOITE, timeout=180).read()
    if hashlib.sha256(data).hexdigest() != SHA256:
        sys.exit("Electronin tarkistussumma ei täsmää")
    os.makedirs(KANSIO, exist_ok=True)
    zipfile.ZipFile(io.BytesIO(data)).extractall(KANSIO)
    with open(ohjelma, "rb") as f:
        elf = bytearray(f.read())
    piilota(elf, "hb_")
    with open(ohjelma, "wb") as f:
        f.write(elf)
    os.chmod(ohjelma, 0o755)
    # Poistunut GConf-kirjasto (välityspalvelimen asetukset): tyhjät funktiot riittävät.
    subprocess.run(["cc", "-shared", "-fPIC", "-Wl,-soname,libgconf-2.so.4", "-x", "c", "-", "-o", os.path.join(KANSIO, "libgconf-2.so.4")],
                   input="".join(f"void *{f}(void) {{ return 0; }}\n" for f in GCONF), text=True, check=True)
    return ohjelma


def main():
    from apurit import liita, tili
    ohjelma = valmistele()
    b, me = tili("testi-sub-aino", "Aino Testi")
    tunniste, laite = liita(b, me)
    sovellus = os.path.join(os.path.dirname(os.path.abspath(__file__)), "chromium56")
    with tempfile.TemporaryDirectory(prefix="kevyt56-") as profiili:
        r = subprocess.run(["xvfb-run", "-a", "-s", "-screen 0 1920x1080x24", ohjelma, "--no-sandbox", "--disable-gpu", sovellus], timeout=240, env={
            **os.environ, "LD_LIBRARY_PATH": KANSIO, "TV_TOKEN": tunniste, "TV_LAITE": laite, "KUVAT": os.environ.get("KUVAT", "/tmp/kevyt56"),
            "PROFIILI": profiili})
    sys.exit(r.returncode)


if __name__ == "__main__":
    main()
