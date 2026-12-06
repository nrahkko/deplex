#!/usr/bin/env python3
"""Liitännäiset API-avaimilla ja palvelinriippumaton OIDC (Deplex 0.3).

  L1. Sonarr-tyyppinen liitännäinen: oikea avain X-Api-Key-otsakkeessa → toimii, `hasKey`, ei `keyRejected`
  L2. RomM-tyyppinen liitännäinen: avain Bearer-otsakkeessa; väärä avain → `keyRejected`, ei toimi
  L3. Avainta ei koskaan palauteta rajapinnasta (ylläpito eikä käyttäjän moduulilista)
  L4. Ylläpidon liitännäisissä RomM-rivi: käytössä, vastaa, pelien määrä
  L5. OIDC: ryhmät väitteestä realm_access.roles (DEPLEX_OIDC_GROUPS_CLAIM) → ylläpitäjä
  L6. OIDC: DEPLEX_ALLOWED_GROUPS=* → tunnus ilman ryhmiä kirjautuu käyttäjänä, ei ylläpitäjänä
  L7. OIDC: palvelin tukee vain client_secret_post → token-pyyntö lomakkeella
  L8. Jellyfin-avain Sonarrille: luonti näyttää avaimen kerran, lista ilman avainta, sama nimi korvaa, poisto;
      käyttäjä ei saa luoda; virheellinen nimi 400
Ajetaan puhtaalla kannalla testipinoa vasten: python3 tools/testi/liitannaiset_testi.py
"""
import http.server
import json
import os
import sys
import threading
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import FAILS, JF, Browser, check, oidc_ctl, request  # noqa: E402
from omat_testi import login  # noqa: E402
from ydin import core  # noqa: E402

ARR_PORT = 9961  # 9960 = testi-Sonarr (kaynnista.sh)
SONARR_KEY = "testi-sonarr-avain-0123456789"
ROMM_KEY = "testi-romm-moduuliavain"
SEEN = []


class Arr(http.server.BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def do_GET(self):
        SEEN.append((self.path, self.headers.get("X-Api-Key"), self.headers.get("Authorization")))
        if self.path == "/api/v3/system/status":
            ok = self.headers.get("X-Api-Key") == SONARR_KEY
        elif self.path == "/api/heartbeat":
            ok = self.headers.get("Authorization") == f"Bearer {ROMM_KEY}"
        else:
            ok = False
        self.send_response(200 if ok else 401)
        self.send_header("Content-Type", "application/json")
        self.end_headers()
        self.wfile.write(b'{"ok":true}' if ok else b'{"error":"unauthorized"}')


MODULES = (
    f"sonarr|Sarjat|https://sonarr.example.test|http://127.0.0.1:{ARR_PORT}/api/v3/system/status|paaprofiili|tyyppi=sonarr;"
    f"romm|Pelit|https://pelit.example.test|http://127.0.0.1:{ARR_PORT}/api/heartbeat|kaikki|tyyppi=romm"
)


def odota_moduulit(b, ehto, sekunnit=8):
    loppu = time.time() + sekunnit
    while True:
        st, js, _ = b.api("GET", "/api/admin/liitannaiset")
        mods = {m["id"]: m for m in js.get("modules", [])} if st == 200 else {}
        if ehto(mods) or time.time() > loppu:
            return st, js, mods
        time.sleep(0.5)


def main():
    srv = http.server.ThreadingHTTPServer(("127.0.0.1", ARR_PORT), Arr)
    threading.Thread(target=srv.serve_forever, daemon=True).start()

    print("L1–L2. Liitännäiset avaimilla")
    check("ydin käynnistyy liitännäisillä", core(extra_env={"TESTI_MODULES": MODULES, "DEPLEX_MODULE_KEY_SONARR": SONARR_KEY,
                                                          "DEPLEX_MODULE_KEY_ROMM": ROMM_KEY}))
    b, me = login("testi-sub-aino", "Aino Testi", ["role-admin"])
    st, js, mods = odota_moduulit(b, lambda m: m.get("sonarr", {}).get("available") and m.get("romm", {}).get("available"))
    s, r = mods.get("sonarr", {}), mods.get("romm", {})
    check("sonarr: toimii avaimella", s.get("available") is True and s.get("hasKey") is True and s.get("keyRejected") is False, s)
    check("sonarr: avain X-Api-Key-otsakkeessa", any(p == "/api/v3/system/status" and k == SONARR_KEY for p, k, _ in SEEN), SEEN[-3:])
    check("romm: toimii Bearer-avaimella", r.get("available") is True and r.get("kind") == "romm", r)
    check("romm: avain Authorization-otsakkeessa", any(p == "/api/heartbeat" and a == f"Bearer {ROMM_KEY}" for p, _, a in SEEN), SEEN[-3:])

    print("L3. Avain ei näy rajapinnassa")
    st2, mlist, _ = b.api("GET", "/api/modules")
    teksti = json.dumps(js) + json.dumps(mlist)
    check("ei avaimia vastauksissa", SONARR_KEY not in teksti and ROMM_KEY not in teksti, "avain vuoti")

    print("L4. RomM-pelirivien tila ylläpidossa")
    romm = js.get("romm", {})
    check("RomM käytössä ja vastaa", romm.get("configured") is True and romm.get("reachable") is True and (romm.get("games") or 0) > 0, romm)

    print("L2. Väärä avain")
    check("ydin uudelleen väärällä Sonarr-avaimella", core(extra_env={"TESTI_MODULES": MODULES, "DEPLEX_MODULE_KEY_SONARR": "väärä",
                                                                    "DEPLEX_MODULE_KEY_ROMM": ROMM_KEY}))
    b, me = login("testi-sub-aino", "Aino Testi", ["role-admin"])
    st, js, mods = odota_moduulit(b, lambda m: m.get("sonarr", {}).get("keyRejected"))
    s = mods.get("sonarr", {})
    check("sonarr: avain hylätty, ei toimi", s.get("keyRejected") is True and s.get("available") is False, s)

    print("L5. Ryhmät realm_access.roles-väitteestä")
    check("ydin: DEPLEX_OIDC_GROUPS_CLAIM=realm_access.roles", core(extra_env={"DEPLEX_OIDC_GROUPS_CLAIM": "realm_access.roles"}))
    oidc_ctl("/_test/user", {"user": {"sub": "testi-sub-kc", "name": "Keycloak Testi", "email": "kc@example.test", "groups": None,
                                      "extra": {"realm_access": {"roles": ["role-admin", "offline_access"]}}}, "reset_sso": True})
    k = Browser()
    k.login()
    st, kme, _ = k.api("GET", "/api/me")
    check("kirjautuu ylläpitäjänä", st == 200 and kme["account"]["isAdmin"] is True, (st, kme and kme.get("account")))

    print("L6. DEPLEX_ALLOWED_GROUPS=*")
    check("ydin: kaikki tunnukset käyttäjiä", core(extra_env={"DEPLEX_ALLOWED_GROUPS": "*"}))
    oidc_ctl("/_test/user", {"user": {"sub": "testi-sub-google", "name": "Helmi Testi", "email": "helmi@example.test", "groups": None},
                             "reset_sso": True})
    h = Browser()
    st_login, _ = h.login()
    st, hme, _ = h.api("GET", "/api/me")
    check("ilman ryhmiä: käyttäjä, ei ylläpitäjä", st == 200 and hme["account"]["isAdmin"] is False, (st_login, st, hme and hme.get("account")))
    check("ydin oletusasetuksin", core())
    oidc_ctl("/_test/user", {"user": {"sub": "testi-sub-google2", "name": "Helmi Kaksi", "email": "helmi2@example.test", "groups": None},
                             "reset_sso": True})
    h2 = Browser()
    st_login, _ = h2.login()
    check("oletuksena ilman ryhmiä hylätään", st_login == 403, st_login)

    print("L7. client_secret_post")
    oidc_ctl("/_test/user", {"user": {"sub": "testi-sub-aino", "name": "Aino Testi", "email": "aino@example.test", "groups": ["role-admin"]},
                             "reset_sso": True, "post_auth": True})
    check("ydin uudelleen (discovery luetaan uudelleen)", core())
    p = Browser()
    st_login, _ = p.login()
    st, pme, _ = p.api("GET", "/api/me")
    check("kirjautuminen lomakkeen tunnuksilla", st == 200 and pme["account"]["isAdmin"] is True, (st_login, st))
    oidc_ctl("/_test/user", {"user": {"sub": "testi-sub-aino", "name": "Aino Testi", "email": "aino@example.test", "groups": ["role-admin"]},
                             "reset_sso": True})
    check("ydin takaisin oletuksiin", core())

    print("L8. Jellyfin-avaimet Sonarrille ja Radarrille")
    a, ame = login("testi-sub-aino", "Aino Testi", ["role-admin"])
    csrf = ame["csrf"]
    st, js, _ = a.api("POST", "/api/admin/jellyfin-avaimet", {"app": "Sonarr"}, csrf=csrf)
    key1 = (js or {}).get("key", "")
    check("avain luotu ja näytetään", st == 200 and len(key1) >= 16 and js.get("app") == "Sonarr", (st, js))
    _, _, raw = request(JF, "GET", "/_test/api-keys")
    jf_keys = json.loads(raw)["keys"]
    check("Jellyfinissä nimellä Deplex-Sonarr", any(k["AppName"] == "Deplex-Sonarr" and k["AccessToken"] == key1 for k in jf_keys), jf_keys)
    st, lista, _ = a.api("GET", "/api/admin/jellyfin-avaimet")
    check("lista ilman avainta", st == 200 and [k["app"] for k in lista["keys"]] == ["Sonarr"] and key1 not in json.dumps(lista), lista)
    st, js2, _ = a.api("POST", "/api/admin/jellyfin-avaimet", {"app": "Sonarr"}, csrf=csrf)
    _, _, raw = request(JF, "GET", "/_test/api-keys")
    jf_keys = json.loads(raw)["keys"]
    check("sama nimi korvaa vanhan", st == 200 and js2["key"] != key1 and [k["AccessToken"] for k in jf_keys if k["AppName"] == "Deplex-Sonarr"] == [js2["key"]], jf_keys)
    st, _, _ = a.api("POST", "/api/admin/jellyfin-avaimet", {"app": "Sonarr/../x"}, csrf=csrf)
    check("virheellinen nimi 400", st == 400, st)
    st, _, _ = a.api("POST", "/api/admin/jellyfin-avaimet", {"app": "Radarr"}, csrf=csrf)
    st, _, _ = a.api("DELETE", "/api/admin/jellyfin-avaimet/Sonarr", csrf=csrf)
    st2, lista, _ = a.api("GET", "/api/admin/jellyfin-avaimet")
    check("poisto: vain Radarr jää", st == 204 and [k["app"] for k in lista["keys"]] == ["Radarr"], (st, lista))
    st, _, _ = a.api("DELETE", "/api/admin/jellyfin-avaimet/Sonarr", csrf=csrf)
    check("poistettu uudelleen 404", st == 404, st)
    u, ume = login("testi-sub-onni", "Onni Testi", ["role-user"])
    st, _, _ = u.api("POST", "/api/admin/jellyfin-avaimet", {"app": "Sonarr"}, csrf=ume["csrf"])
    check("käyttäjä ei saa luoda avainta", st in (401, 403), st)

    srv.shutdown()
    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: " + "; ".join(FAILS))
        sys.exit(1)
    print("Liitännäiset ja OIDC toimivat.")


if __name__ == "__main__":
    main()
