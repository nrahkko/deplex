#!/usr/bin/env python3
"""Paluu 1.3 → 1.2.1 (deploy/0033_uutuudet_peruutus.sql) ja takaisin 1.3:een.

  P1. 1.3: oma etusivu Uutta sinulle -rivillä, puhelimen tilaus, alustus
  P2. Ydin pois, peruutus-SQL, vanha ydin (YDIN_VANHA): migraatio 33 pois, oma etusivu säilyy ilman riviä
  P3. Uusi ydin uudelleen: migraatio 33 ja alustus uudelleen, etusivu ja oletukset kunnossa
Ajetaan puhtaaseen tietokantaan: YDIN_VANHA=/polku/1.2.1/media-ydin ja nopea havainnointi
(DEPLEX_UUTUUS_ALKU_S=1 DEPLEX_UUTUUS_KIERROS_S=1).
"""
import os
import subprocess
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import CORE, FAILS, check, request, ydin_log_count  # noqa: E402
from etatoisto_testi import HOME_PHONE, login_owner, psql, tv, user  # noqa: E402

JUURI = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
UA_MOB = "MediaMobiili/0.1.0-alpha.9 (Android 14; testi)"


def odota(ehto, timeout=20):
    end = time.time() + timeout
    while time.time() < end:
        if ehto():
            return True
        time.sleep(0.3)
    return False


def ydin(binaari):
    env = dict(os.environ, YDIN_BIN=binaari)
    subprocess.run(["sh", "tools/testi/kaynnista.sh", "vain-ydin"], cwd=JUURI, check=True, capture_output=True, env=env)


def versio():
    st, hd, raw = request(CORE, "GET", "/api/config", {"Accept": "application/json"})
    import json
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

    print("P1. 1.3")
    rivit = [{"kind": "resume"}, {"kind": "uutuudet"}, {"kind": "favorites"}]
    st, js, _ = a.api("PUT", "/api/me/etusivu", {"rows": rivit}, csrf=me["csrf"])
    check("oma etusivu Uutta sinulle -rivillä", st == 200, (st, js))
    a.api("POST", f"/api/profiles/{me['ownerId']}/pin", {"pin": "2468"}, csrf=me["csrf"])
    st, p = tv("POST", "/api/laite/pariliitos", {"name": "Puhelin"}, ip=HOME_PHONE, extra={"User-Agent": UA_MOB})
    a.api("POST", "/api/laite/hyvaksy", {"code": p["code"], "approve": True}, csrf=me["csrf"])
    st, t = tv("POST", "/api/laite/pariliitos/tila", {"poll": p["poll"]}, ip=HOME_PHONE, extra={"User-Agent": UA_MOB})
    tok = t["token"]
    tv("POST", "/api/session/profile", {"profileId": me["ownerId"], "pin": "2468"}, token=tok, ip=HOME_PHONE, extra={"User-Agent": UA_MOB})
    st, js = tv("PUT", "/api/me/uutuudet/laite", token=tok, ip=HOME_PHONE, extra={"User-Agent": UA_MOB})
    check("puhelin tilasi", st == 200 and js["tamaLaite"] is True, (st, js))
    check("alustus", odota(lambda: psql("select value ? 'jellyfin' from kv where key = 'uutuus-alustus'") == "t"))
    check("migraatio 33", psql("select max(version) from _sqlx_migrations") == "33")

    print("P2. Paluu 1.2.1:een")
    subprocess.run(["sh", "-c", f"kill $(cat {os.environ.get('LOKI', '/tmp/media-testi')}/ydin.pid)"], check=False)
    time.sleep(1)
    r = subprocess.run(["su", "postgres", "-c", f"psql -d media -v ON_ERROR_STOP=1 -f {JUURI}/deploy/0033_uutuudet_peruutus.sql"],
                       capture_output=True, text=True)
    check("peruutus-SQL", r.returncode == 0 and "peruutettu|" in r.stdout, (r.returncode, r.stdout[-300:], r.stderr[-300:]))
    check("migraatio 33 pois", psql("select max(version) from _sqlx_migrations") == "32")
    check("taulut pois", psql("select count(*) from pg_tables where tablename like 'uutuus%'") == "0")
    ydin(vanha)
    check("vanha ydin käynnissä", versio() == "1.2.1", versio())
    st, js, _ = a.api("GET", "/api/me/etusivu")
    check("oma etusivu säilyi ilman Uutta sinulle -riviä", st == 200 and js["custom"] is True
          and [r["kind"] for r in js["rows"]] == ["resume", "favorites"], js)
    st, home, _ = a.api("GET", "/api/home")
    check("etusivu toimii", st == 200 and home.get("custom") is True, (st, home.get("custom") if isinstance(home, dict) else home))
    st, js = tv("GET", "/api/laite/uutuudet", token=tok, ip=HOME_PHONE, extra={"User-Agent": UA_MOB})
    check("puhelimen kysely vanhaan ytimeen: 404 (ei kaadu)", st == 404, st)

    print("P3. Takaisin 1.3:een")
    ydin(uusi)
    check("uusi ydin", versio() == "1.3.0", versio())
    check("migraatio 33 uudelleen", psql("select max(version) from _sqlx_migrations") == "33")
    check("alustus uudelleen", odota(lambda: psql("select value ? 'jellyfin' from kv where key = 'uutuus-alustus'") == "t"))
    st, js, _ = a.api("GET", "/api/me/etusivu")
    check("oma etusivu: rivi lisätty takaisin Jatka katselua -rivin perään", [r["kind"] for r in js["rows"]] == ["resume", "uutuudet", "favorites"], js)
    st, js = tv("GET", "/api/laite/uutuudet", token=tok, ip=HOME_PHONE, extra={"User-Agent": UA_MOB})
    check("puhelin: tilaus poistui paluussa (tilataan uudelleen sovelluksesta)", st == 200 and js["profiilit"] == [], (st, js))

    if FAILS:
        print(f"\n{len(FAILS)} EPÄONNISTUI")
        sys.exit(1)
    print("\nPaluu ja uudelleenkäyttöönotto OK")


if __name__ == "__main__":
    main()
