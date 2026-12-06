#!/usr/bin/env python3
"""Kappaletoiveet Radiopajaan (1.8, päätös 5.12.2026: P-RADIO1–5 = B, B, B, A, A).

  R1. Asetus ja ylläpitäjän toive: lupa heti, Radiopajaan esittäjä, kappale, lupa ja lähde; sama toive = exists
  R2. Syötteen tarkistus: tyhjä, ohjausmerkit, liian pitkä
  R3. Lapsiprofiili ei voi toivoa (kirjasto ei näy lapsille); tavallisen tilin toive ilman lupaa
  R4. Ylläpito: lista (luvatta), oikeudet, lupa Radiopajaan, toinen lupa ei muuta mitään
  R5. Hylkäys syineen: toive pois Radiopajasta, ilmoitus toivojalle, kuittaus
  R6. Tila Radiopajasta: vaihe, valmis → kirjastossa, albumi Jellyfinistä kirjaston päivityksen jälkeen, ilmoitus
  R7. Epäonnistunut → ei löytynyt syineen; päättynyttä ei voi enää sallia
  R8. Radiopaja alhaalla: toive tallessa, lähtee myöhemmin; lupa 502 eikä muutu
  R9. Raja: 10 toivetta tunnissa tiliä kohden
Ajetaan puhtaaseen tietokantaan Radiopaja-kirjaston kanssa (aja_testit.sh, TESTI_RADIO=1).
"""
import hashlib
import json
import os
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import FAILS, Browser, check, jf_ctl, oidc_ctl, request, ydin_log_count  # noqa: E402

RADIO = ("127.0.0.1", 9970)
JF = ("127.0.0.1", 9200)


def gid(key):
    return hashlib.md5(key.encode()).hexdigest()


def rp(path, body=None):
    st, _, raw = request(RADIO, "GET" if body is None else "POST", path, {}, body)
    return json.loads(raw or b"{}")


def rp_wish(n):
    return next((w for w in rp("/_test/state")["wishes"] if w["id"] == n), None)


def odota(ehto, s=12.0):
    end = time.time() + s
    while time.time() < end:
        v = ehto()
        if v:
            return v
        time.sleep(0.3)
    return ehto()


def oma(b, wid):
    st, js, _ = b.api("GET", "/api/radiotoiveet/omat")
    return next((w for w in (js or {}).get("wishes", []) if w["id"] == wid), None)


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

    print("R1. Asetus ja ylläpitäjän toive")
    st, cfg, _ = a.api("GET", "/api/config")
    check("asetus: kappaletoiveet käytössä", st == 200 and cfg.get("songWishes") is True, cfg)
    st, libs, _ = a.api("GET", "/api/libraries")
    lib = {l["name"]: l["id"] for l in libs["libraries"]}
    check("kirjasto Radiopaja luotu Jellyfiniin", "Radiopaja" in lib, list(lib))
    st, js, _ = a.api("POST", "/api/radiotoiveet", {"artist": "  Mirel   Wagner ", "title": "The Dirt"}, csrf=csrf)
    check("ylläpitäjän toive: radiossa, lupa heti", st == 200 and js.get("status") == "radiossa" and js.get("lupa") is True, (st, js))
    w1 = js.get("id")
    r1 = odota(lambda: rp_wish(1))
    check("Radiopajaan: esittäjä, kappale, haku, lupa, lähde media", r1 and r1["artist"] == "Mirel Wagner" and r1["title"] == "The Dirt"
          and r1["query"] == "Mirel Wagner - The Dirt" and r1["allow_download"] == 1 and r1["origin"] == "media", r1)
    st, js, _ = a.api("POST", "/api/radiotoiveet", {"artist": "mirel wagner", "title": "THE DIRT"}, csrf=csrf)
    check("sama toive uudelleen (kirjainkoko eri): exists, sama rivi", st == 200 and js == {"status": "exists", "id": w1}, (st, js))
    check("Radiopajaan ei toista toivetta", len(rp("/_test/state")["wishes"]) == 1, None)
    st, _, _ = a.api("POST", "/api/radiotoiveet", {"artist": "A", "title": "B"})
    check("ilman CSRF-tunnistetta hylätään", st in (400, 403), st)

    print("R2. Syötteen tarkistus")
    for body, nimi in (({"artist": " ", "title": "x"}, "tyhjä esittäjä"), ({"artist": "a\u0007", "title": "x"}, "ohjausmerkki"),
                       ({"artist": "a", "title": "x" * 161}, "liian pitkä kappale"), ({"artist": "a"}, "kappale puuttuu")):
        st, _, _ = a.api("POST", "/api/radiotoiveet", body, csrf=csrf)
        check(f"{nimi}: 400/422", st in (400, 422), st)

    print("R3. Lapsiprofiili ja tavallinen tili")
    st, child, _ = a.api("POST", "/api/profiles", {"name": "Lapsi", "kind": "child", "maxRating": "7",
                                                   "allowedLibraries": [lib["Elokuvat"], lib["Musiikki"]]}, csrf=csrf)
    a.api("POST", "/api/session/profile", {"profileId": child["id"]}, csrf=csrf)
    st, js, _ = a.api("POST", "/api/radiotoiveet", {"artist": "Lapsen", "title": "Toive"}, csrf=csrf)
    check("lapsiprofiili: 403", st == 403, (st, js))
    st, _, _ = a.api("GET", "/api/admin/radiotoiveet")
    check("ylläpitäjätilin lapsiprofiili: ylläpitolista 403", st == 403, st)
    st, js, _ = a.api("POST", "/api/session/profile", {"profileId": owner}, csrf=csrf)
    check("takaisin pääprofiiliin", st == 200, (st, js))
    oidc_ctl("/_test/user", {"user": {"sub": "testi-sub-vieras", "name": "Vieras", "email": "vieras@example.test",
                                      "groups": ["role-user"]}, "reset_sso": True})
    g = Browser()
    g.login()
    st, gme, _ = g.api("GET", "/api/me")
    g.api("POST", "/api/session/profile", {"profileId": gme["ownerId"]}, csrf=gme["csrf"])
    gcsrf = gme["csrf"]
    st, js, _ = g.api("POST", "/api/radiotoiveet", {"artist": "Foster the People", "title": "Don't Stop"}, csrf=gcsrf)
    check("tavallinen tili: radiossa ilman lupaa", st == 200 and js.get("status") == "radiossa" and js.get("lupa") is False, (st, js))
    w2 = js.get("id")
    r2 = odota(lambda: rp_wish(2))
    check("Radiopajaan ilman nettihaun lupaa", r2 and r2["allow_download"] == 0, r2)
    st, js, _ = g.api("POST", "/api/radiotoiveet", {"artist": "Elton John", "title": "Your Song"}, csrf=gcsrf)
    w3 = js.get("id")
    st, _, _ = g.api("GET", "/api/admin/radiotoiveet")
    check("tavallinen tili: ylläpitolista 403", st == 403, st)
    st, _, _ = g.api("POST", f"/api/admin/radiotoiveet/{w2}/salli", {}, csrf=gcsrf)
    check("tavallinen tili ei voi antaa lupaa: 403", st == 403, st)

    print("R4. Ylläpito ja lupa")
    st, lst, _ = a.api("GET", "/api/admin/radiotoiveet")
    ids = [x["id"] for x in (lst or {}).get("wishes", [])]
    check("oletus: luvattomat (2), ei ylläpitäjän omaa", st == 200 and sorted(ids) == sorted([w2, w3]), (st, lst))
    x2 = next((x for x in lst["wishes"] if x["id"] == w2), {})
    check("kuka toivoi ja mitä", x2.get("profileName") == "Vieras" and x2.get("accountName") == "Vieras"
          and x2.get("title") == "Foster the People – Don't Stop" and x2.get("type") == "music", x2)
    check("määrät: radiossa 3, luvatta 2", lst["counts"].get("radiossa") == 3 and lst["counts"].get("luvatta") == 2, lst["counts"])
    st, _, _ = a.api("GET", "/api/admin/radiotoiveet?tila=outo")
    check("tuntematon suodatin 400", st == 400, st)
    st, js, _ = a.api("POST", f"/api/admin/radiotoiveet/{w2}/salli", {}, csrf=csrf)
    check("lupa annettu", st == 200 and js == {"lupa": True}, (st, js))
    check("Radiopajassa nettihaun lupa", rp_wish(2)["allow_download"] == 1, rp_wish(2))
    kutsuja = len(rp("/_test/state")["kutsut"])
    st, js, _ = a.api("POST", f"/api/admin/radiotoiveet/{w2}/salli", {}, csrf=csrf)
    check("toinen lupa: ok, ei uutta Radiopaja-kutsua", st == 200 and len(rp("/_test/state")["kutsut"]) == kutsuja, (st, js))
    st, js, _ = a.api("POST", f"/api/admin/radiotoiveet/{gid('ei')[:8]}-0000-0000-0000-000000000000/salli", {}, csrf=csrf)
    check("tuntematon toive 404", st == 404, (st, js))

    print("R5. Hylkäys")
    st, js, _ = a.api("POST", f"/api/admin/radiotoiveet/{w3}/hylkaa", {"reason": "x" * 501}, csrf=csrf)
    check("liian pitkä syy 400", st == 400, st)
    st, js, _ = a.api("POST", f"/api/admin/radiotoiveet/{w3}/hylkaa", {"reason": " Löytyy jo Musiikista. "}, csrf=csrf)
    check("hylätty", st == 200 and js == {"status": "hylatty"}, (st, js))
    check("toive poistettu Radiopajasta", rp_wish(3) is None, rp("/_test/state")["wishes"])
    st, js, _ = a.api("POST", f"/api/admin/radiotoiveet/{w3}/hylkaa", {}, csrf=csrf)
    check("toinen hylkäys 409", st == 409, st)
    st, nt, _ = g.api("GET", "/api/toiveet/ilmoitukset")
    n3 = next((n for n in (nt or {}).get("notices", []) if n["id"] == w3), None)
    check("toivojan ilmoitus: hylätty syineen", n3 and n3["status"] == "hylatty" and n3["reason"] == "Löytyy jo Musiikista."
          and n3["type"] == "music", nt)
    st, js, _ = a.api("POST", "/api/toiveet/ilmoitukset/kuittaa", {"ids": [w3]}, csrf=csrf)
    check("toisen profiilin ilmoitusta ei voi kuitata", st == 200 and js["acknowledged"] == 0, (st, js))
    st, js, _ = g.api("POST", "/api/toiveet/ilmoitukset/kuittaa", {"ids": [w3]}, csrf=gcsrf)
    check("kuittaus", st == 200 and js["acknowledged"] == 1, (st, js))
    st, nt, _ = g.api("GET", "/api/toiveet/ilmoitukset")
    check("kuitattu ei näy", all(n["id"] != w3 for n in nt["notices"]), nt)

    print("R6. Tila Radiopajasta ja kirjastoon tulo")
    rp("/_test/aseta", {"id": 2, "state": "recording"})
    v = odota(lambda: (oma(g, w2) or {}).get("phase") == "Nauhoitetaan radiosta" and oma(g, w2))
    check("vaihe: Nauhoitetaan radiosta", v, oma(g, w2))
    # Kappale on Radiopajan kansiossa, mutta Jellyfin näkee sen vasta Radiopaja-kirjaston päivityksessä.
    jf_ctl("/_test/lisaa", {"avain": "rp-ft", "kentat": {"Name": "Don't Stop", "Type": "Audio", "MediaType": "Audio",
                                                         "Library": "Ei vielä", "Artists": ["Foster the People"],
                                                         "AlbumArtist": "Foster the People", "Album": "Torches",
                                                         "AlbumId": gid("rp-album"), "Container": "m4a", "Media": "aac",
                                                         "RunTimeTicks": 1750000000}})
    jf_ctl("/_test/on-refresh", {"lib": "Radiopaja", "id": gid("rp-ft"), "fields": {"Library": "Radiopaja"}})
    rp("/_test/aseta", {"id": 2, "state": "done", "progress": "Valmis"})
    v = odota(lambda: (oma(g, w2) or {}).get("itemId") and oma(g, w2), 15)
    w = oma(g, w2) or {}
    check("valmis → kirjastossa, albumi löytyi päivityksen jälkeen", w.get("status") == "kirjastossa" and w.get("itemId") == gid("rp-album")
          and w.get("availableAt"), w)
    _, _, jst = request(JF, "GET", "/_test/state")
    refr = json.loads(jst or b"{}").get("item_refreshes", [])
    check("päivitettiin vain Radiopaja-kirjasto", refr and all(r["id"] == lib["Radiopaja"] for r in refr), refr)
    st, nt, _ = g.api("GET", "/api/toiveet/ilmoitukset")
    n2 = next((n for n in nt["notices"] if n["id"] == w2), None)
    check("ilmoitus: kirjastossa, Kuuntele-linkin kohde", n2 and n2["status"] == "kirjastossa" and n2["itemId"] == gid("rp-album"), nt)

    print("R7. Ei löytynyt")
    rp("/_test/aseta", {"id": 1, "state": "failed", "last_error": "Ei soinut radiossa 14 vuorokaudessa"})
    v = odota(lambda: (oma(a, w1) or {}).get("status") == "ei_loytynyt" and oma(a, w1))
    check("epäonnistunut → ei löytynyt syineen", v and v["reason"] == "Ei soinut radiossa 14 vuorokaudessa", oma(a, w1))
    st, _, _ = a.api("POST", f"/api/admin/radiotoiveet/{w1}/salli", {}, csrf=csrf)
    check("päättynyttä ei voi sallia: 409", st == 409, st)
    st, lst, _ = a.api("GET", "/api/admin/radiotoiveet?tila=kaikki")
    check("kaikki: 3 toivetta", st == 200 and len(lst["wishes"]) == 3, lst)

    print("R8. Radiopaja alhaalla")
    rp("/_test/fail", {"on": True})
    st, js, _ = g.api("POST", "/api/radiotoiveet", {"artist": "Sade", "title": "Smooth Operator"}, csrf=gcsrf)
    check("toive tallessa, vaikka Radiopaja ei vastaa", st == 200 and js.get("status") == "radiossa", (st, js))
    w4 = js.get("id")
    check("vaihe: Lähetetään", (oma(g, w4) or {}).get("phase") == "Lähetetään", oma(g, w4))
    st, _, _ = a.api("POST", f"/api/admin/radiotoiveet/{w4}/salli", {}, csrf=csrf)
    check("lupa ilman Radiopajan numeroa: tallentuu", st == 200, st)
    rp("/_test/fail", {"on": False})
    r4 = odota(lambda: next((x for x in rp("/_test/state")["wishes"] if x["artist"] == "Sade"), None), 15)
    check("lähti Radiopajaan myöhemmin, lupa mukana", r4 and r4["allow_download"] == 1, r4)
    v = odota(lambda: (oma(g, w4) or {}).get("phase") == "Haetaan netistä huomenna, jos kappale ei sitä ennen soi radiossa" and oma(g, w4))
    check("vaihe Radiopajan tekstistä", v, oma(g, w4))

    print("R9. Raja")
    tulokset = []
    for i in range(12):
        st, js, _ = a.api("POST", "/api/radiotoiveet", {"artist": "Raja", "title": f"Kappale {i}"}, csrf=csrf)
        tulokset.append(st)
    # Ylläpitäjän tili on toivonut 1 + 12; raja 10 tunnissa.
    check("10 tunnissa, sitten 429", tulokset.count(200) == 9 and tulokset[-1] == 429, tulokset)

    check("ytimen lokissa ei avainta", ydin_log_count("testi-radio-avain") == 0, None)
    print()
    if FAILS:
        print(f"{len(FAILS)} VIRHETTÄ")
        sys.exit(1)
    print("Kaikki kappaletoiveiden tarkistukset läpäisty.")


if __name__ == "__main__":
    main()
