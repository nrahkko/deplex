#!/usr/bin/env python3
"""Ohjelmaoppaan hakemisto omille kanaville (beta.35, päätös 2.11.2026: A).

Lukee iptv-org/epg-repon `sites/*/*.channels.xml`-tiedostot ja kirjoittaa yhden TSV-tiedoston,
josta ydin hakee opaslähteen kanavalle (Omat kanavat → Ohjelmaopas). Rivi:

    site <TAB> site_id <TAB> xmltv_id (voi olla tyhjä) <TAB> lang <TAB> nimi

Ensimmäinen rivi on otsake `# iptv-org/epg <commit> <päivä> rivejä=<n>`. Tiedosto menee kuvaan polkuun
`/app/epg_hakemisto.tsv` (rakenna_kuva.py) ja ytimelle `DEPLEX_LIVETV_OMAT_OPAS_HAKEMISTO`.

Käyttö (Macilla tai kehityskoneella, verkko GitHubiin):
    python3 tools/epg/hakemisto.py --repo /polku/iptv-org-epg --out crates/core-api/assets/epg_hakemisto.tsv
    python3 tools/epg/hakemisto.py --clone /tmp/iptv-epg --out crates/core-api/assets/epg_hakemisto.tsv

Hakija (ghcr.io/iptv-org/epg) tuntee vain tämän luettelon sivustot: ydin hylkää muut (SSRF-rajaus).
"""
import argparse
import glob
import os
import re
import subprocess
import sys
import xml.etree.ElementTree as ET

# site: vain verkkotunnuksen merkit (hakija valitsee sivuston tämän perusteella). site_id on sivuston oma
# tunniste (voi sisältää #, välilyöntejä ja muita kirjaimistoja); siitä kielletään vain ohjausmerkit ja
# XML:n erikoismerkit. xmltv_id saa puuttua: ydin antaa kanavalle oman tunnisteen channels.xml:ään.
SIVUSTO = re.compile(r"^[a-z0-9.-]{3,80}$")
TUNNISTE = re.compile(r"^[^\x00-\x1f<>\"'&\\]{1,200}$")


def kloonaa(polku):
    if not os.path.isdir(os.path.join(polku, ".git")):
        subprocess.run(["git", "clone", "-q", "--depth", "1", "--filter=blob:none", "--sparse",
                        "https://github.com/iptv-org/epg.git", polku], check=True)
        subprocess.run(["git", "-C", polku, "sparse-checkout", "set", "sites"], check=True, capture_output=True)
    return polku


def commit(polku):
    out = subprocess.run(["git", "-C", polku, "log", "-1", "--format=%h %cs"], capture_output=True, text=True)
    return out.stdout.strip() or "tuntematon"


def rivit(repo):
    nahty = set()
    ohitettu = 0
    for f in sorted(glob.glob(os.path.join(repo, "sites", "*", "*.channels.xml"))):
        try:
            root = ET.parse(f).getroot()
        except ET.ParseError as e:
            print(f"ohitettu {f}: {e}", file=sys.stderr)
            continue
        for c in root.iter("channel"):
            site, sid, xid, lang = (c.get("site") or "", c.get("site_id") or "", c.get("xmltv_id") or "", c.get("lang") or "")
            nimi = " ".join((c.text or "").split())[:120]
            if not (site and sid and nimi) or not SIVUSTO.match(site) or not TUNNISTE.match(sid) or (xid and not TUNNISTE.match(xid)) or not re.match(r"^[a-z]{2,3}$", lang):
                ohitettu += 1
                continue
            avain = (site, sid, xid)
            if avain in nahty:
                continue
            nahty.add(avain)
            yield site, sid, xid, lang, nimi
    if ohitettu:
        print(f"ohitettu {ohitettu} riviä (puuttuva tai kelvoton kenttä)", file=sys.stderr)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--repo", help="iptv-org/epg-repon kansio (sites/ riittää)")
    ap.add_argument("--clone", help="kloonaa tähän kansioon, jos --repo puuttuu")
    ap.add_argument("--out", required=True)
    a = ap.parse_args()
    repo = a.repo or kloonaa(a.clone or "/tmp/iptv-epg")
    kaikki = sorted(rivit(repo), key=lambda r: (r[4].lower(), r[0], r[1]))
    os.makedirs(os.path.dirname(os.path.abspath(a.out)), exist_ok=True)
    with open(a.out, "w", encoding="utf-8", newline="\n") as f:
        f.write(f"# iptv-org/epg {commit(repo)} rivejä={len(kaikki)}\n")
        for r in kaikki:
            f.write("\t".join(r) + "\n")
    sivustot = len({r[0] for r in kaikki})
    print(f"{a.out}: {len(kaikki)} kanavaa, {sivustot} sivustoa, {os.path.getsize(a.out) / 1e6:.1f} Mt")


if __name__ == "__main__":
    main()
