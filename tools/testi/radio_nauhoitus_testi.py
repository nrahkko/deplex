#!/usr/bin/env python3
"""Deplex 0.14–0.15: Radiopajan osat kytkiminä ja kirjaston luonti (Niila 6.12.2026).

  N1. Kirjasto Radiopaja luodaan Jellyfiniin itse (musiikki, /radiopaja), kun sitä ei ole
  N2. DEPLEX_RADIO_RECORDING=0: asetus kertoo Radiopajan olevan käytössä mutta kappaletoiveet pois
  N3. Kappaletoive 403 eikä mitään lähde Radiopajaan; live-radio ja podcastit vastaavat
  N4. 0.15: live-radio ja podcastit erikseen (DEPLEX_RADIO_LIVE, DEPLEX_RADIO_PODCASTS): pois = 403 ja asetus kertoo
Ajetaan: TESTI_RADIO=1 DEPLEX_RADIO_RECORDING=0 ilman Radiopaja-kirjastoa (oletuskirjastot), ja lisäksi
DEPLEX_RADIO_LIVE=0 tai DEPLEX_RADIO_PODCASTS=0.
"""
import json
import os
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import FAILS, Browser, check, jf_state, oidc_ctl, request, ydin_log_count  # noqa: E402

RADIO = ("127.0.0.1", 9970)


def rp(path, body=None):
    st, _, raw = request(RADIO, "GET" if body is None else "POST", path, {}, body)
    return json.loads(raw or b"{}")


def main():
    end = time.time() + 30
    while ydin_log_count("Jellyfin valmiina") < 1 and time.time() < end:
        time.sleep(0.3)
    rp("/_test/reset", {})
    oidc_ctl("/_test/user", {"user": {"sub": "testi-sub-aino", "name": "Aino Testi", "email": "aino@example.test",
                                      "groups": ["role-admin"]}, "reset_sso": True})
    a = Browser()
    a.login()
    st, me, _ = a.api("GET", "/api/me")
    csrf, owner = me["csrf"], me["ownerId"]
    a.api("POST", "/api/session/profile", {"profileId": owner}, csrf=csrf)

    print("N1. Kirjasto luodaan itse")
    lib = None
    end = time.time() + 40
    while time.time() < end:
        st, libs, _ = a.api("GET", "/api/libraries")
        lib = next((l for l in (libs or {}).get("libraries", []) if l["name"] == "Radiopaja"), None)
        if lib:
            break
        time.sleep(1)
    check("kirjasto Radiopaja näkyy aikuiselle", lib is not None and lib.get("radio") is True, lib)
    rp_folder = jf_state()["folders"].get("Radiopaja")
    check("Jellyfinissä musiikkikirjasto kansiossa /radiopaja", rp_folder is not None
          and rp_folder["CollectionType"] == "music" and rp_folder["Locations"] == ["/radiopaja"], rp_folder)

    print("N2. Asetus")
    st, cfg, _ = a.api("GET", "/api/config")
    check("Radiopaja käytössä, kappaletoiveet pois", st == 200 and cfg.get("radio") is True and cfg.get("songWishes") is False, cfg)

    print("N3. Toive ja muut osat")
    kutsuja = len(rp("/_test/state").get("kutsut", []))
    st, js, _ = a.api("POST", "/api/radiotoiveet", {"artist": "Esittäjä", "title": "Kappale"}, csrf=csrf)
    check("kappaletoive 403", st == 403, (st, js))
    check("Radiopajaan ei lähtenyt toivetta", not rp("/_test/state")["wishes"]
          and len(rp("/_test/state").get("kutsut", [])) == kutsuja, rp("/_test/state"))
    live = os.environ.get("DEPLEX_RADIO_LIVE", "1") != "0"
    pod = os.environ.get("DEPLEX_RADIO_PODCASTS", "1") != "0"
    print(f"N4. Osat: live-radio {'päällä' if live else 'pois'}, podcastit {'päällä' if pod else 'pois'}")
    check("asetus kertoo osat", cfg.get("radioLive") is live and cfg.get("radioPodcasts") is pod, cfg)
    st, js, _ = a.api("GET", "/api/radio/opas")
    check("live-radion opas " + ("vastaa" if live else "403"), st == (200 if live else 403), (st, js))
    st, js, _ = a.api("GET", "/api/radio/kanavat/1/kuuntele")
    check("kuuntelu " + ("ei 403" if live else "403"), (st != 403) if live else st == 403, st)
    st, js, _ = a.api("GET", "/api/radio/podcastit")
    check("podcastit " + ("vastaavat" if pod else "403"), st == (200 if pod else 403), (st, js))
    st, js, _ = a.api("POST", "/api/radio/podcastit", {"url": "https://example.org/syote.xml", "name": "Testi"}, csrf=csrf)
    check("podcastin lisäys " + ("ei 403" if pod else "403"), (st != 403) if pod else st == 403, (st, js))

    if FAILS:
        print(f"\n{len(FAILS)} VIRHETTÄ")
        sys.exit(1)
    print("\nRadiopajan nauhoituksen kytkin: kaikki läpi.")


if __name__ == "__main__":
    main()
