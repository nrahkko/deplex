#!/usr/bin/env python3
"""docs/releases.json: julkaisun vaikutukset päivitysten tarkistukselle (0.18.0). Ajetaan CI:ssä.

Tarkistaa rakenteen ja sen, että nykyisen version (Cargo.toml) merkintä on olemassa. Lisäksi verrataan edelliseen
julkaisutagiin ja vaaditaan varoitus, jota ei voi unohtaa:
  - uusi tietokantamigraatio          → kind "database", level "warning"
  - poistunut lisätiedosto (compose.*.yaml) tai asennusohjelman valinta → kind "removed", level "warning"
Käyttö: tarkista_julkaisutiedot.py [--edellinen vX.Y.Z]   (oletus: uusin tagi, joka on pienempi kuin nykyinen versio)
"""
import json
import re
import subprocess
import sys
import tomllib
from pathlib import Path

JUURI = Path(__file__).resolve().parents[2]
KINDS = {"database", "removed", "media", "action", "changed"}
LEVELS = {"warning", "notice"}
VIRHEET: list[str] = []


def virhe(t: str) -> None:
    VIRHEET.append(t)
    print(f"::error::{t}")


def versio(v: str) -> tuple[int, int, int]:
    m = re.fullmatch(r"v?(\d+)\.(\d+)\.(\d+)", v)
    if not m:
        raise ValueError(v)
    return tuple(int(x) for x in m.groups())


def git(*a: str) -> str:
    return subprocess.run(["git", *a], cwd=JUURI, capture_output=True, text=True, check=True).stdout


def valinnat(sisalto: str) -> set[str]:
    return set(re.findall(r"^\s+(--[a-z][a-z-]+)\)", sisalto, re.M))


def main() -> int:
    nykyinen = tomllib.loads((JUURI / "Cargo.toml").read_text())["workspace"]["package"]["version"]
    d = json.loads((JUURI / "docs/releases.json").read_text())
    if d.get("schema") != 1:
        virhe("docs/releases.json: schema must be 1")
    rel = d.get("releases", [])
    nahty = []
    for r in rel:
        v = r.get("version", "")
        try:
            versio(v)
        except ValueError:
            virhe(f"invalid version {v!r}")
            continue
        if not re.fullmatch(r"\d{4}-\d{2}-\d{2}", r.get("date", "")):
            virhe(f"{v}: date must be YYYY-MM-DD")
        s = r.get("summary") or {}
        if not s.get("en") or not s.get("fi"):
            virhe(f"{v}: summary needs en and fi")
        for w in r.get("warnings", []):
            if w.get("kind") not in KINDS or w.get("level") not in LEVELS or not w.get("en") or not w.get("fi"):
                virhe(f"{v}: warning needs kind {sorted(KINDS)}, level {sorted(LEVELS)}, en and fi: {w}")
        nahty.append(versio(v))
    if nahty != sorted(nahty, reverse=True) or len(set(nahty)) != len(nahty):
        virhe("releases must be newest first, each version once")
    oma = next((r for r in rel if r.get("version") == nykyinen), None)
    if not oma:
        virhe(f"docs/releases.json has no entry for {nykyinen} (Cargo.toml)")
        return 1

    # 0.40.2: Flatpakin kuvaustiedoston uusin julkaisu = nykyinen versio (ohjelmistokeskukset ja `flatpak info`
    # näyttävät sen; 0.40.2 julkaistiin vielä numerolla 0.40.1).
    meta = (JUURI / "desktop/flatpak/io.github.nrahkko.deplex.desktop.metainfo.xml").read_text()
    m = re.search(r'<release version="([^"]+)"', meta)
    if not m or m.group(1) != nykyinen:
        virhe(f"desktop/flatpak/...metainfo.xml: newest <release> is {m.group(1) if m else None}, expected {nykyinen}")

    if "--edellinen" in sys.argv:
        edellinen = sys.argv[sys.argv.index("--edellinen") + 1]
    else:
        tagit = [t for t in git("tag", "--list", "v*").split() if re.fullmatch(r"v\d+\.\d+\.\d+", t)]
        pienemmat = sorted((t for t in tagit if versio(t) < versio(nykyinen)), key=versio)
        if not pienemmat:
            print("no earlier release tag: comparison skipped")
            return 1 if VIRHEET else 0
        edellinen = pienemmat[-1]
    print(f"{nykyinen}: compared with {edellinen}")
    lajit = {(w["kind"], w["level"]) for w in oma.get("warnings", [])}
    muutokset = git("diff", "--name-status", "--no-renames", edellinen, "HEAD", "--", "crates/core-api/migrations", "deploy").splitlines()
    uudet = [l.split("\t")[1] for l in muutokset if l.startswith("A\t") and l.split("\t")[1].startswith("crates/core-api/migrations/")]
    if uudet and ("database", "warning") not in lajit:
        virhe(f"{nykyinen} adds database migrations ({', '.join(Path(u).name for u in uudet)}): add a warning with kind 'database' to docs/releases.json")
    poistetut = [l.split("\t")[1] for l in muutokset if l.startswith("D\t") and re.fullmatch(r"deploy/compose\.[a-z0-9-]+\.yaml", l.split("\t")[1])]
    vanhat = valinnat(git("show", f"{edellinen}:deploy/install.sh"))
    pois = sorted(vanhat - valinnat((JUURI / "deploy/install.sh").read_text()))
    if (poistetut or pois) and ("removed", "warning") not in lajit:
        virhe(f"{nykyinen} removes {', '.join(poistetut + pois)}: add a warning with kind 'removed' to docs/releases.json")
    if not VIRHEET:
        print(f"docs/releases.json OK ({len(rel)} releases; migrations {len(uudet)}, removed {len(poistetut) + len(pois)})")
    return 1 if VIRHEET else 0


if __name__ == "__main__":
    sys.exit(main())
