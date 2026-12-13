#!/usr/bin/env python3
"""Varmuuskopio ylläpidosta ja palautus palvelimen komennolla (Deplex 0.33.0), ilman ympäristön integraatioita.

  V1. Lataus: vain ylläpitäjä; tiedosto on tar.gz, jossa tiedot.json, taulut ja data-kansion avaimet
  V2. Tila: viimeisin lataus näkyy vasta latauksen jälkeen
  V3. Komento `deplex backup`: sama sisältö; kertakäyttöinen asennustunniste ei tule mukaan
  V4. Palautus tyhjään kantaan: ilman --yes ei muuta mitään; --yes palauttaa tilit, profiilit, lokin ja avaimet;
      uudelleenkäynnistyksen jälkeen sama salasana kelpaa ja uudet lokirivit syntyvät (sekvenssit);
      palautus onnistuu myös käynnissä olevan palvelimen kannan päälle (vakiosyötteestä)
  V5. Vioittunut tiedosto ja uudemman version kopio hylätään koskematta kantaan
  V6. Vanhemman version kopio (0.18.0:n migraatiot) palautuu ja kanta päivittyy nykyiseen
"""
import io
import json
import os
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import FAILS, Browser, check  # noqa: E402
from tili_testi import SALASANA, csrf_of, login, token_lokista  # noqa: E402
from ydin import ROOT, core, psql  # noqa: E402

MIGRAATIOT = os.path.join(ROOT, "crates/core-api/migrations")
# 0.18.0:n jälkeen lisätyt migraatiot: ilman näitä kanta on siinä tilassa, jossa 0.18.0 sen jätti.
UUDEMMAT = ["0037_kuvat.sql", "0038_omat_tallennus.sql", "0039_omat_sarjat.sql", "0041_matka.sql"]


def ytimen_ymparisto():
    pid = subprocess.run(["pgrep", "-x", "deplex"], capture_output=True, text=True).stdout.split()[0]
    env = dict(e.split("=", 1) for e in open(f"/proc/{pid}/environ", encoding="utf-8", errors="replace").read().split("\0") if "=" in e)
    return os.readlink(f"/proc/{pid}/exe"), env


def pg(kanta, sql, tiedostot=()):
    """psql pääkäyttäjänä (kantojen luonti ja tarkistukset). Lauseet tiedostosta, ettei kuori tulkitse niitä."""
    with tempfile.NamedTemporaryFile("w", suffix=".sql", delete=False, encoding="utf-8") as f:
        f.write(sql)
    os.chmod(f.name, 0o644)
    osat_ = " ".join(f"-f {t}" for t in tiedostot)
    out = subprocess.run(["su", "postgres", "-c", f"psql -At -q -v ON_ERROR_STOP=1 -d {kanta} {osat_} -f {f.name}"], capture_output=True, text=True)
    os.unlink(f.name)
    return out.returncode, out.stdout.strip(), out.stderr.strip()


def uusi_kanta(nimi):
    pg("postgres", f"drop database if exists {nimi} with (force);\ncreate database {nimi} owner media;\n")


def osat(tavut):
    with tarfile.open(fileobj=io.BytesIO(tavut), mode="r:gz") as t:
        return {m.name: t.extractfile(m).read() for m in t.getmembers() if m.isfile()}


def pakkaa(o):
    buf = io.BytesIO()
    with tarfile.open(fileobj=buf, mode="w:gz") as t:
        for nimi, sisalto in o.items():
            ti = tarfile.TarInfo(nimi)
            ti.size = len(sisalto)
            t.addfile(ti, io.BytesIO(sisalto))
    return buf.getvalue()


def main():
    os.environ["TESTI_VAPAA"] = "1"
    check("ydin käynnistyy ilman integraatioita", core())
    tyo = tempfile.mkdtemp(prefix="varmuuskopio-")

    b = Browser()
    st, js, _ = b.api("POST", "/api/setup/admin", {"name": "Aino", "username": "aino", "password": SALASANA}, extra={"X-Setup-Token": token_lokista()})
    check("ylläpitäjä luotu", st in (200, 201), (st, js))
    csrf = csrf_of(b)

    print("V1. Lataus")
    st, _, _ = Browser().api("POST", "/api/admin/backup", {})
    check("ilman istuntoa ei varmuuskopiota", st in (401, 403), st)
    st, _, _ = Browser().api("GET", "/api/admin/backup")
    check("ilman istuntoa ei tilaa", st in (401, 403), st)
    st, js, _ = b.api("GET", "/api/admin/backup")
    check("aluksi ei latauksia", st == 200 and js.get("last") is None and js.get("dbBytes", 0) > 0, (st, js))
    st, hd, raw = b.req("POST", "/api/admin/backup", None, {"X-CSRF-Token": csrf, "Origin": "http://localhost:8080", "Host": "localhost:8080"})
    hd = {k.lower(): v for k, v in dict(hd).items()}
    check("lataus onnistuu", st == 200 and hd.get("content-type") == "application/gzip", (st, hd.get("content-type")))
    check("tiedoston nimi ja välimuistikielto", re.search(r'filename="deplex-backup-\d{4}-\d\d-\d\d\.tar\.gz"', hd.get("content-disposition", "")) is not None
          and hd.get("cache-control") == "no-store", hd)
    o = osat(raw)
    tiedot = json.loads(o["tiedot.json"])
    taulut = {t["nimi"]: t for t in tiedot["taulut"]}
    check("tiedot: muoto, versio ja migraatiot", tiedot["muoto"] == 1 and re.match(r"^\d+\.\d+\.\d+", tiedot["versio"]) is not None
          and len(tiedot["migraatiot"]) == len(os.listdir(MIGRAATIOT)), (tiedot["muoto"], tiedot["versio"], len(tiedot["migraatiot"])))
    check("taulut mukana, migraatiotaulu ei", {"account", "profile", "session", "audit_log"} <= set(taulut) and "_sqlx_migrations" not in taulut, sorted(taulut)[:8])
    check("jokaisella taululla tiedosto ja rivimäärä täsmää", all(o.get(f"kanta/{n}.copy", b"").count(b"\n") == t["rivit"] for n, t in taulut.items()))
    check("tili on kopiossa", taulut["account"]["rivit"] == 1 and b"aino" in o["kanta/account.copy"], taulut["account"])
    check("lokin sekvenssi mukana", any(s["nimi"] == "audit_log_id_seq" and s["arvo"] >= 1 for s in tiedot["sekvenssit"]), tiedot["sekvenssit"])

    print("V2. Tila")
    st, js, _ = b.api("GET", "/api/admin/backup")
    check("viimeisin lataus näkyy", st == 200 and re.match(r"^\d{4}-\d\d-\d\dT", js.get("last") or "") is not None, (st, js))

    print("V3. Komento")
    exe, env = ytimen_ymparisto()
    data = os.path.join(tyo, "data")
    os.makedirs(os.path.join(data, "secrets"))
    open(os.path.join(data, "secrets", "testiavain"), "w").write("avain-123\n")
    open(os.path.join(data, "secrets", "setup-token"), "w").write("kertakayttoinen\n")
    env_data = dict(env, DEPLEX_DATA_DIR=data)
    kopio = os.path.join(tyo, "kopio.tar.gz")
    out = subprocess.run([exe, "backup", kopio], capture_output=True, text=True, env=env_data, timeout=120)
    check("komento kirjoittaa tiedoston", out.returncode == 0 and os.path.getsize(kopio) > 500, (out.returncode, out.stderr[:300]))
    ko = osat(open(kopio, "rb").read())
    kt = json.loads(ko["tiedot.json"])
    check("avain mukana, asennustunniste ei", ko.get("data/secrets/testiavain") == b"avain-123\n" and "data/secrets/setup-token" not in ko
          and kt["tiedostot"] == ["secrets/testiavain"], (sorted(k for k in ko if k.startswith("data/")), kt["tiedostot"]))
    out = subprocess.run([exe, "backup"], capture_output=True, env=env_data, timeout=120)
    check("ilman nimeä vakiotulosteeseen, selitys virhetulosteeseen", out.returncode == 0 and out.stdout[:2] == b"\x1f\x8b" and b"Varmuuskopio" in out.stderr, out.stderr[:200])
    rc, loki_ennen, _ = pg("media", "select count(*) from audit_log")
    rc, suurin_ennen, _ = pg("media", "select max(id) from audit_log")

    print("V4. Palautus tyhjään kantaan")
    out = subprocess.run([exe, "restore-backup", kopio], capture_output=True, text=True, env=env_data, timeout=120)
    rc, n, _ = pg("media", "select count(*) from account")
    check("ilman --yes: kertoo sisällön, ei muuta mitään", out.returncode == 0 and "--yes" in out.stdout and n == "1", (out.returncode, out.stdout[:300], n))
    uusi_kanta("media")
    data2 = os.path.join(tyo, "data2")
    out = subprocess.run([exe, "restore-backup", kopio, "--yes"], capture_output=True, text=True, env=dict(env, DEPLEX_DATA_DIR=data2), timeout=180)
    check("palautus onnistuu", out.returncode == 0 and "Palautettu" in out.stdout, (out.returncode, out.stdout[:300], out.stderr[:500]))
    rc, n, _ = pg("media", "select count(*) from account where username = 'aino'")
    rc, p, _ = pg("media", "select count(*) from profile")
    rc, loki, _ = pg("media", "select count(*) from audit_log")
    check("tili, profiili ja loki palasivat", n == "1" and p == "1" and loki == loki_ennen, (n, p, loki, loki_ennen))
    polku = os.path.join(data2, "secrets", "testiavain")
    check("avain palasi data-kansioon vain omistajan luettavaksi", os.path.exists(polku) and open(polku).read() == "avain-123\n" and (os.stat(polku).st_mode & 0o077) == 0,
          oct(os.stat(polku).st_mode) if os.path.exists(polku) else "puuttuu")
    check("ydin käynnistyy palautetulla kannalla", core())
    st, js = login("aino", SALASANA, ip="203.0.113.120")
    check("sama salasana kelpaa palautuksen jälkeen", st == 200, (st, js))
    rc, suurin, _ = pg("media", "select max(id) from audit_log")
    check("uudet lokirivit jatkavat numerointia (sekvenssi palautui)", suurin.isdigit() and suurin_ennen.isdigit() and int(suurin) > int(suurin_ennen), (suurin_ennen, suurin))

    # Palautus käynnissä olevan palvelimen kannan päälle (docker exec -i deplex /deplex restore-backup - --yes < tiedosto).
    out = subprocess.run([exe, "restore-backup", "-", "--yes"], stdin=open(kopio, "rb"), capture_output=True, env=dict(env, DEPLEX_DATA_DIR=data2), timeout=180)
    rc, loki, _ = pg("media", "select count(*) from audit_log")
    rc, ist, _ = pg("media", "select count(*) from session")
    check("palautus vakiosyötteestä käytössä olevan kannan päälle: kopion jälkeiset rivit poistuvat", out.returncode == 0 and loki == loki_ennen,
          (out.returncode, out.stderr[:300], loki, loki_ennen, ist))
    check("ydin käynnistyy uudelleen", core())
    st, js = login("aino", SALASANA, ip="203.0.113.121")
    check("kirjautuminen toimii toisenkin palautuksen jälkeen", st == 200, (st, js))

    print("V5. Vioittunut ja liian uusi kopio")
    rikki = os.path.join(tyo, "rikki.tar.gz")
    open(rikki, "wb").write(open(kopio, "rb").read()[:400])
    out = subprocess.run([exe, "restore-backup", rikki, "--yes"], capture_output=True, text=True, env=env_data, timeout=120)
    rc, n, _ = pg("media", "select count(*) from account")
    check("katkennut tiedosto hylätään, kanta ennallaan", out.returncode != 0 and n == "1", (out.returncode, out.stderr[:200], n))
    vaje = dict(ko)
    vaje["kanta/account.copy"] = b""
    open(rikki, "wb").write(pakkaa(vaje))
    out = subprocess.run([exe, "restore-backup", rikki, "--yes"], capture_output=True, text=True, env=env_data, timeout=120)
    rc, n, _ = pg("media", "select count(*) from account")
    check("puuttuvat rivit huomataan, kanta ennallaan", out.returncode != 0 and "rivimäärä" in out.stderr and n == "1", (out.returncode, out.stderr[:200], n))
    uudempi = dict(ko)
    uudempi["tiedot.json"] = json.dumps(dict(kt, versio="9.0.0", migraatiot=kt["migraatiot"] + [999999])).encode()
    open(rikki, "wb").write(pakkaa(uudempi))
    out = subprocess.run([exe, "restore-backup", rikki, "--yes"], capture_output=True, text=True, env=env_data, timeout=120)
    rc, n, _ = pg("media", "select count(*) from account")
    check("uudemman version kopio hylätään, kanta ennallaan", out.returncode != 0 and "9.0.0" in out.stderr and n == "1", (out.returncode, out.stderr[:200], n))
    paha = dict(ko)
    paha["tiedot.json"] = json.dumps(dict(kt, tiedostot=["../ulos"])).encode()
    paha["data/../ulos"] = b"x"
    open(rikki, "wb").write(pakkaa(paha))
    out = subprocess.run([exe, "restore-backup", rikki, "--yes"], capture_output=True, text=True, env=dict(env, DEPLEX_DATA_DIR=data2), timeout=120)
    check("polku data-kansion ulkopuolelle hylätään", out.returncode != 0 and not os.path.exists(os.path.join(tyo, "ulos")), (out.returncode, out.stderr[:200]))

    print("V6. Vanhemman version kopio")
    tiedostot = sorted(os.listdir(MIGRAATIOT))
    check("uudemmat migraatiot ovat olemassa", all(u in tiedostot for u in UUDEMMAT), tiedostot[-6:])
    vanhat = [t for t in tiedostot if t not in UUDEMMAT]
    uusi_kanta("varmuus_vanha")
    # Migraatiot media-roolina (taulut sen omistukseen), sitten migraatiotaulu ja yksi tili.
    rc, _, err = pg("varmuus_vanha", "set role media;\n" + "".join(f"\\i {os.path.join(MIGRAATIOT, t)}\n" for t in vanhat)
                    + "create table _sqlx_migrations (version bigint primary key, description text not null, installed_on timestamptz not null default now(), "
                    "success boolean not null, checksum bytea not null, execution_time bigint not null);\n"
                    + "insert into _sqlx_migrations (version, description, success, checksum, execution_time) values "
                    + ", ".join(f"({int(t.split('_', 1)[0])}, 'x', true, '\\x00', 0)" for t in vanhat) + ";\n"
                    + "insert into account (oidc_sub, display_name, email) values ('vanha-sub', 'Vanha Tili', 'vanha@example.test');\n")
    check("0.18.0:n tilainen kanta luotu", rc == 0, err[-300:])
    rc, on_matka, _ = pg("varmuus_vanha", "select to_regclass('matka') is null")
    check("vanhassa kannassa ei ole uudempia tauluja", on_matka == "t", on_matka)
    vanha = os.path.join(tyo, "vanha.tar.gz")
    out = subprocess.run([exe, "backup", vanha], capture_output=True, text=True, env=dict(env_data, DEPLEX_DB_NAME="varmuus_vanha"), timeout=120)
    vt = json.loads(osat(open(vanha, "rb").read())["tiedot.json"]) if out.returncode == 0 else {}
    check("vanhan kannan kopio", out.returncode == 0 and len(vt.get("migraatiot", [])) == len(vanhat), (out.returncode, out.stderr[:300]))
    uusi_kanta("varmuus_uusi")
    data3 = os.path.join(tyo, "data3")
    out = subprocess.run([exe, "restore-backup", vanha, "--yes"], capture_output=True, text=True, env=dict(env, DEPLEX_DB_NAME="varmuus_uusi", DEPLEX_DATA_DIR=data3), timeout=180)
    check("vanhan kopion palautus onnistuu", out.returncode == 0, (out.returncode, out.stdout[:200], out.stderr[:500]))
    rc, nimi, _ = pg("varmuus_uusi", "select display_name from account where oidc_sub = 'vanha-sub'")
    rc, mig, _ = pg("varmuus_uusi", "select count(*) from _sqlx_migrations where success")
    rc, on_matka, _ = pg("varmuus_uusi", "select to_regclass('matka') is not null")
    check("tili palasi ja kanta päivittyi nykyiseen", nimi == "Vanha Tili" and mig == str(len(tiedostot)) and on_matka == "t", (nimi, mig, on_matka))
    pg("postgres", "drop database if exists varmuus_vanha with (force);\ndrop database if exists varmuus_uusi with (force);\n")
    shutil.rmtree(tyo, ignore_errors=True)

    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: {FAILS}")
        sys.exit(1)
    print("Varmuuskopio ja palautus toimivat.")


if __name__ == "__main__":
    main()
