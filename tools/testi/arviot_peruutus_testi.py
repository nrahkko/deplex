#!/usr/bin/env python3
"""Paluu 1.4 → 1.3.0 (deploy/0034_arviot_peruutus.sql) ja takaisin 1.4:ään.

  P1. 1.4: arvio, keruu pois, oma etusivu Sinulle- ja Koska-riveillä
  P2. Ydin pois, peruutus-SQL, vanha ydin (YDIN_VANHA): migraatio 34 pois, oma etusivu säilyy ilman rivejä,
      taulut ja niiden tiedot jäävät talteen
  P3. Uusi ydin uudelleen: migraatio 34 uudelleen (taulut olivat jo), arvio ja valinta säilyivät, rivit takaisin
Ajetaan puhtaaseen tietokantaan: YDIN_VANHA=/polku/1.3.0/media-ydin.
"""
import hashlib
import json
import os
import subprocess
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import CORE, FAILS, check, request, ydin_log_count  # noqa: E402
from etatoisto_testi import login_owner, psql, user  # noqa: E402

JUURI = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))


def gid(key):
    return hashlib.md5(key.encode()).hexdigest()


def ydin(binaari):
    env = dict(os.environ, YDIN_BIN=binaari)
    subprocess.run(["sh", "tools/testi/kaynnista.sh", "vain-ydin"], cwd=JUURI, check=True, capture_output=True, env=env)


def versio():
    st, hd, raw = request(CORE, "GET", "/api/config", {"Accept": "application/json"})
    return json.loads(raw).get("version")


def main():
    vanha = os.environ.get("YDIN_VANHA")
    uusi = os.environ.get("YDIN_BIN", "./target/release/media-ydin")
    assert vanha and os.path.exists(vanha), "YDIN_VANHA puuttuu"
    end = time.time() + 30
    while ydin_log_count("Jellyfin valmiina") < 1 and time.time() < end:
        time.sleep(0.3)
    user("testi-sub-aino", "Aino Testi", ["role-admin"])
    a, me = login_owner()
    csrf, omistaja, m1 = me["csrf"], me["ownerId"], gid("m1")

    print("P1. 1.4")
    st, js, _ = a.api("PUT", "/api/me/arvio", {"itemId": m1, "arvo": 2}, csrf=csrf)
    check("arvio", st == 200, (st, js))
    st, js, _ = a.api("PUT", "/api/me/yksityisyys", {"keruuPois": True}, csrf=csrf)
    check("keruu pois", st == 200 and js["keruuPois"] is True, (st, js))
    rivit = [{"kind": "resume"}, {"kind": "sinulle"}, {"kind": "favorites"}, {"kind": "koska"}]
    st, js, _ = a.api("PUT", "/api/me/etusivu", {"rows": rivit}, csrf=csrf)
    check("oma etusivu suositusriveillä", st == 200, (st, js))
    check("migraatio 34", psql("select max(version) from _sqlx_migrations") == "34")

    print("P2. Paluu 1.3.0:aan")
    subprocess.run(["sh", "-c", f"kill $(cat {os.environ.get('LOKI', '/tmp/media-testi')}/ydin.pid)"], check=False)
    time.sleep(1)
    r = subprocess.run(["su", "postgres", "-c", f"psql -d media -v ON_ERROR_STOP=1 -f {JUURI}/deploy/0034_arviot_peruutus.sql"],
                       capture_output=True, text=True)
    check("peruutus-SQL", r.returncode == 0 and "peruutettu|" in r.stdout, (r.returncode, r.stdout[-300:], r.stderr[-300:]))
    check("migraatio 34 pois", psql("select max(version) from _sqlx_migrations") == "33")
    check("taulut ja tiedot talteen", psql(f"select count(*) from arvio where profile_id = '{omistaja}'") == "1"
          and psql(f"select keruu_pois from yksityisyys where profile_id = '{omistaja}'") == "t")
    ydin(vanha)
    check("vanha ydin käynnissä", versio() == "1.3.0", versio())
    st, js, _ = a.api("GET", "/api/me/etusivu")
    check("oma etusivu säilyi ilman suositusrivejä", st == 200 and js["custom"] is True
          and [r["kind"] for r in js["rows"]] == ["resume", "favorites"], js)
    st, home, _ = a.api("GET", "/api/home")
    check("etusivu toimii", st == 200 and home.get("custom") is True, st)
    st, js, _ = a.api("GET", f"/api/items/{m1}")
    check("kohde toimii (ei arviokenttää)", st == 200 and "omaArvio" not in js, st)

    print("P3. Takaisin 1.4:ään")
    ydin(uusi)
    check("uusi ydin", versio() == "1.4.0", versio())
    check("migraatio 34 uudelleen", psql("select max(version) from _sqlx_migrations") == "34")
    st, js, _ = a.api("GET", f"/api/items/{m1}")
    check("arvio säilyi", js.get("omaArvio") == 2, js.get("omaArvio"))
    st, js, _ = a.api("GET", "/api/me/yksityisyys")
    check("keruu pois säilyi", st == 200 and js["keruuPois"] is True, js)
    st, js, _ = a.api("GET", "/api/me/etusivu")
    check("suositusrivit takaisin omaan etusivuun", [r["kind"] for r in js["rows"]] == ["resume", "sinulle", "favorites", "koska"], js["rows"])

    if FAILS:
        print(f"\n{len(FAILS)} EPÄONNISTUI")
        sys.exit(1)
    print("\nPaluu ja uudelleenkäyttöönotto OK")


if __name__ == "__main__":
    main()
