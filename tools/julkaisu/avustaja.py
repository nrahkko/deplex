#!/usr/bin/env python3
"""Tekoälyavustajan ohjeet (assistant/, 0.42.0): tarkistus CI:ssä ja paketointi julkaisuun.

  avustaja.py                 tarkistaa, ettei ohje ole vanhentunut: versio, asentimen valinnat, lisäosat, muuttujat,
                              valikkopolut, viitatut tiedostot ja koko
  avustaja.py --paketoi OUT   lisäksi kirjoittaa OUTiin deplex-assistant.md, deplex-assistant-full.md, deplex-assistant.zip
                              ja deplex-doctor.sh/.ps1
"""
import re
import sys
import tomllib
import zipfile
from pathlib import Path

JUURI = Path(__file__).resolve().parents[2]
A = JUURI / "assistant"
VIITTEET = ["install", "addons", "troubleshooting", "features", "feedback"]
MALLIT = ["project-instructions", "my-deplex"]
DOCS = ["install", "remote-access", "configuration", "libraries", "live-tv", "ai", "assistant", "radio", "offline",
        "mac-windows", "desktop-app", "mobile-app", "tv-app"]
# Muiden ohjelmien valinnat, joita ohje mainitsee.
MUUT = {"--tail", "--volumes", "--repo", "--state", "--search", "--title", "--body-file", "--dir"}
PIENI_MAX = 32_000  # merkkiä, noin 8 000 tokenia
VIRHEET: list[str] = []


def virhe(t: str) -> None:
    VIRHEET.append(t)
    print(f"::error::{t}")


def lue(p: str) -> str:
    return (JUURI / p).read_text(encoding="utf-8")


def ilman_alkutietoja(s: str) -> str:
    return re.sub(r"\A---\n.*?\n---\n", "", s, flags=re.S).strip()


def tekstit() -> dict[str, str]:
    t = {"SKILL.md": lue("assistant/SKILL.md")}
    t |= {f"references/{n}.md": lue(f"assistant/references/{n}.md") for n in VIITTEET}
    t |= {f"templates/{n}.md": lue(f"assistant/templates/{n}.md") for n in MALLIT}
    return t


def pieni(versio: str) -> str:
    """Kaikki yhdessä tiedostossa; tiedostoviittaukset luvuiksi."""
    t = tekstit()
    osat = [f"<!-- Deplex {versio}: guide for any AI assistant. Attach this file to a conversation or a project. -->", ilman_alkutietoja(t["SKILL.md"]),
            "*In this single file, the files named above are the parts below. The scripts are on the release page: "
            "https://github.com/nrahkko/deplex/releases/latest*"]
    for n in t:
        if n != "SKILL.md":
            osat.append(f"---\n\n<!-- {n} -->\n\n{t[n].strip()}")
    return "\n\n".join(osat) + "\n"


def tarkista(versio: str) -> None:
    kaikki = tekstit()
    yhteensa = "\n".join(kaikki.values()) + lue("docs/assistant.md")
    m = re.search(r'^\s*deplex-version: "([^"]+)"', kaikki["SKILL.md"], re.M)
    if not m or m.group(1) != versio:
        virhe(f"assistant/SKILL.md: deplex-version is not {versio}")
    alku = re.match(r"---\nname: ([a-z0-9-]+)\ndescription: (.+)\n", kaikki["SKILL.md"])
    if not alku or alku.group(1) != "deplex-assistant" or len(alku.group(2)) > 1024:
        virhe("assistant/SKILL.md: name deplex-assistant and a description of at most 1024 characters")

    sh, ps = lue("deploy/install.sh"), lue("deploy/install.ps1")
    valinnat = set(re.findall(r"^\s+(--[a-z][a-z-]+)(?:\|[-\w]+)*\)", sh, re.M)) | MUUT
    for v in sorted(set(re.findall(r"(?<![\w-])--[a-z][a-z-]+", yhteensa)) - valinnat - {"--transport", "--header"}):
        virhe(f"assistant: option {v} is not in deploy/install.sh")
    psv = {x.lower() for x in re.findall(r"\$([A-Za-z]+)\s*[=,)]", ps[:ps.index("$ErrorActionPreference")])} | {"homenetwork"}
    for v in sorted(set(re.findall(r"`-([A-Z][A-Za-z]+)(?: [^`]*)?`", yhteensa))):
        if v.lower() not in psv:
            virhe(f"assistant: parameter -{v} is not in deploy/install.ps1")
    osat = set(re.search(r'^OVERLAYS="(.*)"$', sh, re.M).group(1).split())
    mainitut = set(re.findall(r"--add-overlay ([a-z-]+)", yhteensa))
    for v in sorted(mainitut - osat):
        virhe(f"assistant: overlay {v} is not in install.sh OVERLAYS")
    for v in sorted(osat - set(re.findall(r"--add-overlay ([a-z-]+)", kaikki["references/addons.md"]))):
        virhe(f"assistant/references/addons.md: overlay {v} is missing")

    lahde = "\n".join(p.read_text(encoding="utf-8", errors="ignore") for p in
                      [*(JUURI / "deploy").glob("compose*.yaml"), JUURI / "deploy/install.sh", *(JUURI / "docs").glob("*.md")]
                      if p.name != "assistant.md")
    for v in sorted(set(re.findall(r"DEPLEX_[A-Z0-9_]+", yhteensa))):
        if v not in lahde:
            virhe(f"assistant: variable {v} is not in deploy/ or docs/")

    # Valikkopolut: jokaisen osan pitää olla englanninkielisissä teksteissä.
    i18n = lue("web/src/lib/i18n.ts") + lue("web/src/lib/i18n/setup.ts")
    nimet = set(re.findall(r"'([^'\n]{2,60})'", i18n))
    for polku in set(re.findall(r"(?:Administration|Settings) → [A-Z][^|*;.:`\n]*", yhteensa.replace("Server\n   settings", "Server settings"))):
        if "Emby" in polku or "Connect" in polku:
            continue  # Sonarrin oma valikko
        osat_ = [o.strip() for o in polku.split("→")]
        for i, osa in enumerate(osat_):
            # Viimeisen osan perässä voi jatkua lause: riittää, että se alkaa valikon nimellä.
            viimeinen = i == len(osat_) - 1 and any(re.match(re.escape(n) + r"(?!\w)", osa) for n in nimet)
            if osa and osa not in nimet and not viimeinen:
                virhe(f"assistant: menu '{osa}' in '{polku.strip()}' is not in the English texts")

    for v in set(re.findall(r"`(docs/[a-z-]+\.md)`", yhteensa)) | set(f"assistant/{x}" for x in re.findall(r"`((?:references|templates)/[a-z-]+\.md)`", yhteensa)):
        if not (JUURI / v).is_file():
            virhe(f"assistant: file {v} does not exist")
    if (n := len(pieni(versio))) > PIENI_MAX:
        virhe(f"deplex-assistant.md is {n} characters, at most {PIENI_MAX} (small local models)")


def paketoi(versio: str, ulos: Path) -> None:
    ulos.mkdir(parents=True, exist_ok=True)
    p = pieni(versio)
    (ulos / "deplex-assistant.md").write_text(p, encoding="utf-8")
    koko = p + "\n---\n\n# The documentation of Deplex " + versio + "\n"
    for n in DOCS:
        koko += f"\n<!-- docs/{n}.md -->\n\n" + lue(f"docs/{n}.md").strip() + "\n"
    (ulos / "deplex-assistant-full.md").write_text(koko, encoding="utf-8")
    skriptit = {f"scripts/deplex-doctor.{x}": lue(f"assistant/scripts/deplex-doctor.{x}") for x in ("sh", "ps1")}
    with zipfile.ZipFile(ulos / "deplex-assistant.zip", "w", zipfile.ZIP_DEFLATED) as z:
        for nimi, s in {**tekstit(), **skriptit, "LICENSE": lue("LICENSE")}.items():
            i = zipfile.ZipInfo(f"deplex-assistant/{nimi}", (2026, 1, 1, 0, 0, 0))
            i.compress_type, i.external_attr = zipfile.ZIP_DEFLATED, (0o755 if nimi.endswith(".sh") else 0o644) << 16
            z.writestr(i, s)
    for nimi, s in skriptit.items():
        (ulos / Path(nimi).name).write_text(s, encoding="utf-8")
    print(f"deplex-assistant.md {len(p)} merkkiä, deplex-assistant-full.md {len(koko)} merkkiä")


def main() -> int:
    versio = tomllib.loads(lue("Cargo.toml"))["workspace"]["package"]["version"]
    tarkista(versio)
    if VIRHEET:
        return 1
    if "--paketoi" in sys.argv:
        paketoi(versio, Path(sys.argv[sys.argv.index("--paketoi") + 1]))
    print(f"assistant/ OK ({versio})")
    return 0


if __name__ == "__main__":
    sys.exit(main())
