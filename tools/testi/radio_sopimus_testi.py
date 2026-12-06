#!/usr/bin/env python3
"""Sopimustesti (1.8–1.9): ydin oikeaa Radiopajaa vasten, ei jäljitelmää.

Käynnistää Radiopajan (RADIOPAJA_KOODI, oletus ../radiopaja) moottoritilassa portissa 9971 omalla avaimella ja
väliaikaisella datalla, ja ytimen osoittamaan siihen. Tarkistaa, että ytimen kutsut ovat Radiopajan rajapinnan
mukaisia: toive (esittäjä, kappale, lupa, lähde), lista ja vaihe, lupa ja poisto.

  S1. Ylläpitäjän toive: Radiopajassa odottaa radiota, nettihaun lupa, lähde media
  S2. Tavallisen tilin toive ilman lupaa; ylläpitäjän lupa menee Radiopajaan
  S3. Vaihe Radiopajan omasta tekstistä
  S4. Hylkäys poistaa toiveen Radiopajasta
  S5. Väärä avain: Radiopaja hylkää (ydin ei pääse ohi)
  S6. (1.9) Kanava paikallisesta lähteestä: lisäys, ohjelmaopas, suora lähetys ytimen kautta; Radiopajan 400 läpi
  S7. (1.9) Podcast: syöte, ladatut jaksot, kansi, ääni (Range), poisto
Käyttö: RADIOPAJA_PYTHON=/polku/python3 python3 tools/testi/radio_sopimus_testi.py (ydin käynnissä TESTI_RADIO_OIKEA=1).
"""
import json
import os
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import FAILS, Browser, check, oidc_ctl, request, ydin_log_count  # noqa: E402

RP = ("127.0.0.1", 9971)
AVAIN = os.environ.get("TESTI_RADIO_AVAIN", "testi-radio-avain-123456")


def rp(method, path, body=None, avain=AVAIN):
    st, _, raw = request(RP, method, path, {"X-Radiopaja-Avain": avain} if avain else {}, body)
    try:
        return st, json.loads(raw or b"{}")
    except ValueError:
        return st, {}


def rp_wish(n):
    st, js = rp("GET", f"/api/wishes/{n}")
    return js if st == 200 else None


def odota(ehto, s=15.0):
    end = time.time() + s
    while time.time() < end:
        v = ehto()
        if v:
            return v
        time.sleep(0.4)
    return ehto()


def oma(b, wid):
    st, js, _ = b.api("GET", "/api/radiotoiveet/omat")
    return next((w for w in (js or {}).get("wishes", []) if w["id"] == wid), None)


def main():
    end = time.time() + 30
    while ydin_log_count("Jellyfin valmiina") < 1 and time.time() < end:
        time.sleep(0.3)
    st, js = rp("GET", "/api/health", avain=None)
    check("oikea Radiopaja vastaa (0.3)", st == 200 and js.get("version") == "0.3", (st, js))
    st, _ = rp("GET", "/api/status", avain=None)
    check("S5. ilman avainta Radiopaja hylkää: 401", st == 401, st)
    st, _ = rp("GET", "/api/status", avain="vaara-avain-123456")
    check("S5. väärällä avaimella 401", st == 401, st)
    st, tila = rp("GET", "/api/status")
    check("moottoritila", st == 200 and tila.get("engine") is True, tila)

    oidc_ctl("/_test/user", {"user": {"sub": "testi-sub-aino", "name": "Aino Testi", "email": "aino@example.test",
                                      "groups": ["role-admin"]}, "reset_sso": True})
    a = Browser()
    a.login()
    st, me, _ = a.api("GET", "/api/me")
    csrf = me["csrf"]
    a.api("POST", "/api/session/profile", {"profileId": me["ownerId"]}, csrf=csrf)

    print("S1. Ylläpitäjän toive")
    st, js, _ = a.api("POST", "/api/radiotoiveet", {"artist": "Mirel Wagner", "title": "The Dirt"}, csrf=csrf)
    check("ydin: radiossa, lupa", st == 200 and js.get("lupa") is True, (st, js))
    w1 = js.get("id")
    r1 = odota(lambda: rp_wish(1))
    check("Radiopajassa: esittäjä, kappale, lupa, lähde", r1 and r1["artist"] == "Mirel Wagner" and r1["title"] == "The Dirt"
          and r1["allow_download"] == 1 and r1["origin"] == "media", r1)
    check("Radiopajassa radio-odotus (ei nettihakua heti)", r1 and r1["radio_until"] > time.time() + 3600, r1)

    print("S2. Tavallisen tilin toive ja lupa")
    oidc_ctl("/_test/user", {"user": {"sub": "testi-sub-vieras", "name": "Vieras", "email": "vieras@example.test",
                                      "groups": ["role-user"]}, "reset_sso": True})
    g = Browser()
    g.login()
    st, gme, _ = g.api("GET", "/api/me")
    g.api("POST", "/api/session/profile", {"profileId": gme["ownerId"]}, csrf=gme["csrf"])
    st, js, _ = g.api("POST", "/api/radiotoiveet", {"artist": "Elton John", "title": "Your Song"}, csrf=gme["csrf"])
    w2 = js.get("id")
    r2 = odota(lambda: rp_wish(2))
    check("Radiopajassa ilman lupaa", r2 and r2["allow_download"] == 0, r2)
    st, js, _ = a.api("POST", f"/api/admin/radiotoiveet/{w2}/salli", {}, csrf=csrf)
    check("ydin: lupa annettu", st == 200, (st, js))
    check("Radiopajassa lupa", (rp_wish(2) or {}).get("allow_download") == 1, rp_wish(2))

    print("S3. Vaihe")
    v = odota(lambda: (oma(a, w1) or {}).get("phase", "").startswith(("Haetaan netistä", "Odottaa radiosta")) and oma(a, w1), 20)
    check("vaihe Radiopajan tekstistä", v, oma(a, w1))

    print("S4. Hylkäys")
    st, js, _ = a.api("POST", f"/api/admin/radiotoiveet/{w2}/hylkaa", {"reason": "Testi"}, csrf=csrf)
    check("ydin: hylätty", st == 200, (st, js))
    check("Radiopajasta poistettu", rp_wish(2) is None, rp_wish(2))

    print("S6. Kanava ja ohjelmaopas")
    st, js, _ = a.api("POST", "/api/radio/kanavat", {"url": "http://127.0.0.1:9972/suora.mp3", "name": "Sopimus FM"}, csrf=csrf)
    check("ydin: kanava lisätty Radiopajaan", st == 200 and js.get("status") == "lisatty" and js.get("radioId"), (st, js))
    st, ch = rp("GET", "/api/channels")
    check("Radiopajassa kanava nimineen", any(c["name"] == "Sopimus FM" for c in ch.get("channels", [])), ch)
    st, js, _ = a.api("GET", "/api/radio/opas")
    sop = next((c for c in (js or {}).get("channels", []) if c["name"] == "Sopimus FM"), None)
    check("opas: kanava mukana (oletuskanavien lisäksi), ei osoitteita", st == 200 and sop and "9972" not in json.dumps(js)
          and "yle.fi" not in json.dumps(js), (st, js))
    st, hd, raw = a.req("GET", f"/api/radio/kanavat/{(sop or {}).get('id', 0)}/kuuntele")
    check("suora lähetys ytimen kautta: audio/mpeg ja ääntä", st == 200 and hd.get("content-type") == "audio/mpeg" and len(raw) > 8192,
          (st, hd.get("content-type"), len(raw)))
    st, js, _ = a.api("POST", "/api/radio/kanavat", {"url": "http://10.1.2.3/x"}, csrf=csrf)
    check("Radiopajan hylkäys viesteineen (sisäverkko)", st == 400 and "sisäverkko" in (js or {}).get("message", ""), (st, js))

    print("S7. Podcast")
    st, js, _ = a.api("POST", "/api/radio/podcastit", {"url": "http://127.0.0.1:9972/syote.xml"}, csrf=csrf)
    check("ydin: podcast lisätty", st == 200 and js.get("status") == "lisatty" and js.get("name") == "Sopimuspodcast", (st, js))
    pid = js.get("radioId")
    pods = odota(lambda: (lambda r: r if r[1] and r[1]["podcasts"] and r[1]["podcasts"][0]["ready"] == 2 else None)(a.api("GET", "/api/radio/podcastit")), 30)
    check("kaksi jaksoa ladattu, kansi", pods and pods[1]["podcasts"][0]["hasCover"] is True, pods and pods[1])
    st, js, _ = a.api("GET", f"/api/radio/podcastit/{pid}/jaksot")
    eps = (js or {}).get("episodes", [])
    check("jaksot uusin ensin, kestot", st == 200 and [e["title"] for e in eps] == ["Toinen jakso", "Ensimmäinen jakso"]
          and [e["duration"] for e in eps] == [1800, 1200] and all(e["ready"] for e in eps), eps)
    st, hd, raw = a.req("GET", f"/api/radio/podcastit/{pid}/kansi")
    check("kansi image/png", st == 200 and hd.get("content-type") == "image/png" and raw.startswith(b"\x89PNG"), (st, hd))
    e1 = eps[0]["id"] if eps else 0
    st, hd, raw = a.req("GET", f"/api/radio/jaksot/{e1}/aani", headers={"Range": "bytes=10-19"})
    check("jakson ääni: Range 206", st == 206 and raw == bytes((i * 7) % 256 for i in range(10, 20))
          and hd.get("content-range") == "bytes 10-19/65536", (st, len(raw), hd.get("content-range")))
    st, js, _ = a.api("PUT", f"/api/radio/jaksot/{e1}/kohta", {"position": 300, "duration": 1800}, csrf=csrf)
    st, js, _ = a.api("GET", f"/api/radio/podcastit/{pid}/jaksot")
    check("kuuntelukohta", js["episodes"][0]["position"] == 300, js)
    st, js, _ = a.api("DELETE", f"/api/admin/radio/podcastit/{pid}", csrf=csrf)
    st2, lst = rp("GET", "/api/podcasts")
    check("poisto Radiopajasta", st == 200 and lst.get("podcasts") == [], (st, lst))

    print()
    if FAILS:
        print(f"{len(FAILS)} VIRHETTÄ")
        sys.exit(1)
    print("Kaikki sopimustestin tarkistukset läpäisty.")


if __name__ == "__main__":
    main()
