#!/usr/bin/env python3
"""Toiveiden hallinta Mediassa (beta.19, päätös 31.10.2026).

  H1. Toiveet tauluun: ylläpitäjän oma toive hyväksytty heti, lapsen toive odottaa (oma pyyntö),
      jo toivottu (toisen pyyntö) odottaa ilman omaa pyyntöä; nimi ja juliste Seerristä, ei asiakkaalta
  H2. Ylläpitolista: suodatin, määrät, Tarkastele-linkki Seerriin, kuka toivoi; vain ylläpitäjä
  H3. Hyväksy: Seerrin pyyntö hyväksytään ylläpitäjän avaimella, rivi hyväksytty, toinen kerta 409
  H4. Hylkää syyllä: Seerrin (toisen) pyyntö hylätään, syy tallessa, liian pitkä syy 400
  H5. Toivojan ilmoitukset ja omat toiveet: hylkäys syineen, kuittaus, toisen profiilin ilmoitusta ei voi kuitata
  H6. Kirjastoon tulo: Seerr kertoo saatavaksi → kirjastossa, Jellyfinin kohde TMDb-tunnisteella, ilmoitus
  H7. Seerrissä tehty päätös näkyy Mediassa (hylkäys "Hylätty Seerrissä", hyväksyntä)
  H8. Seerr ei vastaa päätökseen: 502 ja toive odottaa yhä
Ajetaan puhtaaseen tietokantaan (aja_testit.sh).
"""
import hashlib
import json
import os
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import FAILS, Browser, check, jf_ctl, oidc_ctl, request, ydin_log_count  # noqa: E402

SEERR = ("127.0.0.1", 9400)


def gid(key):
    return hashlib.md5(key.encode()).hexdigest()


def seerr_state():
    st, _, raw = request(SEERR, "GET", "/_test/state")
    return json.loads(raw)


def seerr_ctl(path, body=None):
    request(SEERR, "POST", path, {}, body or {})


def by_tmdb(lst, tmdb):
    return next((w for w in lst if w["tmdbId"] == tmdb), None)


def main():
    end = time.time() + 30
    while ydin_log_count("Jellyfin valmiina") < 1 and time.time() < end:
        time.sleep(0.3)
    m1 = gid("m1")
    seerr_ctl("/_test/reset", {})
    oidc_ctl("/_test/user", {"user": {"sub": "testi-sub-aino", "name": "Aino Testi", "email": "aino@example.test",
                                      "groups": ["role-admin"]}, "reset_sso": True})
    a = Browser()
    a.login()
    st, me, _ = a.api("GET", "/api/me")
    csrf = me["csrf"]
    owner = me["ownerId"]
    a.api("POST", "/api/session/profile", {"profileId": owner}, csrf=csrf)
    st, libs, _ = a.api("GET", "/api/libraries")
    lib = {l["name"]: l["id"] for l in libs["libraries"]}
    st, child, _ = a.api("POST", "/api/profiles", {"name": "Lapsi", "kind": "child", "maxRating": "7",
                                                   "allowedLibraries": [lib["Elokuvat"], lib["Sarjat"]], "avatarColor": "#4caf50"}, csrf=csrf)

    print("H1. Toiveet tauluun")
    st, js, _ = a.api("POST", "/api/toiveet", {"type": "movie", "tmdbId": 1001, "title": "Väärä nimi asiakkaalta"}, csrf=csrf)
    check("ylläpitäjän oma toive: approved, tila hyvaksytty", st == 200 and js["status"] == "approved" and js["state"] == "hyvaksytty", (st, js))
    a.api("POST", "/api/session/profile", {"profileId": child["id"]}, csrf=csrf)
    st, js, _ = a.api("POST", "/api/toiveet", {"type": "series", "tmdbId": 2002}, csrf=csrf)
    check("lapsen toive: pending, tila odottaa", st == 200 and js["status"] == "pending" and js["state"] == "odottaa", (st, js))
    st, js, _ = a.api("POST", "/api/toiveet", {"type": "movie", "tmdbId": 1003}, csrf=csrf)
    check("jo toivottu (toisen pyyntö 900): exists, tila odottaa", st == 200 and js["status"] == "exists" and js["state"] == "odottaa", (st, js))
    st, js, _ = a.api("POST", "/api/toiveet", {"type": "movie", "tmdbId": 1003}, csrf=csrf)
    check("sama profiili toivoo uudelleen: exists ilman uutta riviä", st == 200 and js["status"] == "exists" and "id" not in js, js)
    st, own, _ = a.api("GET", "/api/toiveet/omat")
    check("lapsen omat toiveet: 2 kpl uusin ensin", st == 200 and [w["tmdbId"] for w in own["wishes"]] == [1003, 2002], own)
    a.api("POST", "/api/session/profile", {"profileId": owner}, csrf=csrf)
    st, own, _ = a.api("GET", "/api/toiveet/omat")
    w = own["wishes"][0]
    check("nimi ja juliste Seerristä (ei asiakkaan nimeä)", w["title"] == "Toivottu elokuva" and w["year"] == 2023
          and w["poster"] == "/api/toiveet/kuva/w185/abcDEF123.jpg", w)

    print("H2. Ylläpitolista")
    st, lst, _ = a.api("GET", "/api/admin/toiveet")
    check("oletus: odottavat (2)", st == 200 and sorted(x["tmdbId"] for x in lst["wishes"]) == [1003, 2002], (st, lst))
    check("määrät tiloittain", lst["counts"] == {"odottaa": 2, "hyvaksytty": 1}, lst.get("counts"))
    s2002 = by_tmdb(lst["wishes"], 2002)
    check("Tarkastele-linkki Seerriin (tv/2002)", s2002["seerrUrl"] == "https://seerr.example.test/tv/2002", s2002["seerrUrl"])
    check("kuka toivoi: profiili ja tili, toivekäyttäjä 7", s2002["profileName"] == "Lapsi" and s2002["accountName"] == "Aino Testi"
          and s2002["seerrUser"] == 7, s2002)
    st, alls, _ = a.api("GET", "/api/admin/toiveet?tila=kaikki")
    auto = by_tmdb(alls["wishes"], 1001)
    check("kaikki: 3; oma toive hyväksytty heti (ei päättäjää)", len(alls["wishes"]) == 3 and auto["status"] == "hyvaksytty"
          and auto["decidedBy"] is None and auto["decidedAt"], auto)
    st, _, _ = a.api("GET", "/api/admin/toiveet?tila=outo")
    check("tuntematon suodatin 400", st == 400, st)
    a.api("POST", "/api/session/profile", {"profileId": child["id"]}, csrf=csrf)
    st, _, _ = a.api("GET", "/api/admin/toiveet")
    check("ylläpitäjätilin lapsiprofiili: lista 403", st == 403, st)
    st, _, _ = a.api("POST", f"/api/admin/toiveet/{s2002['id']}/hyvaksy", {}, csrf=csrf)
    check("lapsiprofiili ei voi hyväksyä omaa toivettaan: 403", st == 403, st)
    st, js, _ = a.api("POST", "/api/session/profile", {"profileId": owner}, csrf=csrf)
    check("takaisin pääprofiiliin (PIN tuore)", st == 200, (st, js))
    oidc_ctl("/_test/user", {"user": {"sub": "testi-sub-vieras", "name": "Vieras", "email": "vieras@example.test",
                                      "groups": ["role-user"]}, "reset_sso": True})
    g = Browser()
    g.login()
    st, _, _ = g.api("GET", "/api/admin/toiveet")
    check("tavallinen tili: 403", st == 403, st)
    st, gme, _ = g.api("GET", "/api/me")
    st, _, _ = g.api("POST", f"/api/admin/toiveet/{s2002['id']}/hyvaksy", {}, csrf=gme["csrf"])
    check("tavallinen tili ei voi hyväksyä: 403", st == 403, st)

    print("H3. Hyväksy")
    st, js, _ = a.api("POST", f"/api/admin/toiveet/{s2002['id']}/hyvaksy", {})
    check("ilman CSRF-tunnistetta 403", st == 403, st)
    st, js, _ = a.api("POST", f"/api/admin/toiveet/{s2002['id']}/hyvaksy", {}, csrf=csrf)
    check("hyväksytty: 1 toive", st == 200 and js == {"status": "hyvaksytty", "updated": 1}, (st, js))
    dec = seerr_state()["decisions"]
    req2002 = next(r for r in seerr_state()["req"].values() if r["key"] == "tv:2002")
    check("Seerrissä lapsen pyyntö hyväksytty (ylläpitäjän avaimella)", dec[-1] == {"id": req2002["id"], "what": "approve"}
          and req2002["status"] == 2, (dec, req2002))
    st, js, _ = a.api("POST", f"/api/admin/toiveet/{s2002['id']}/hyvaksy", {}, csrf=csrf)
    check("uudelleen: 409 jo käsitelty", st == 409, (st, js))
    st, lst, _ = a.api("GET", "/api/admin/toiveet?tila=hyvaksytty")
    s2002 = by_tmdb(lst["wishes"], 2002)
    check("hyväksytyissä päättäjä Aino Testi", s2002 and s2002["decidedBy"] == "Aino Testi", s2002)

    print("H4. Hylkää syyllä")
    st, lst, _ = a.api("GET", "/api/admin/toiveet")
    w1003 = by_tmdb(lst["wishes"], 1003)
    st, _, _ = a.api("POST", f"/api/admin/toiveet/{w1003['id']}/hylkaa", {"reason": "x" * 501}, csrf=csrf)
    check("liian pitkä syy 400", st == 400, st)
    st, js, _ = a.api("POST", f"/api/admin/toiveet/{w1003['id']}/hylkaa", {"reason": "  Ei sovi ikärajaan.  "}, csrf=csrf)
    check("hylätty", st == 200 and js["status"] == "hylatty", (st, js))
    check("Seerrissä toisen pyyntö 900 hylätty", seerr_state()["decisions"][-1] == {"id": 900, "what": "decline"}
          and seerr_state()["req"]["900"]["status"] == 3, seerr_state()["decisions"])
    st, lst, _ = a.api("GET", "/api/admin/toiveet?tila=hylatty")
    check("syy tallessa siistittynä", by_tmdb(lst["wishes"], 1003)["reason"] == "Ei sovi ikärajaan.", lst)
    st, lst, _ = a.api("GET", "/api/admin/toiveet")
    check("ei enää odottavia", st == 200 and lst["wishes"] == [] and lst["counts"].get("odottaa") is None, lst)

    print("H5. Toivojan ilmoitukset")
    a.api("POST", "/api/session/profile", {"profileId": child["id"]}, csrf=csrf)
    st, nt, _ = a.api("GET", "/api/toiveet/ilmoitukset")
    check("lapselle 1 ilmoitus: hylkäys syineen", st == 200 and len(nt["notices"]) == 1 and nt["notices"][0]["status"] == "hylatty"
          and nt["notices"][0]["reason"] == "Ei sovi ikärajaan." and nt["notices"][0]["title"] == "Jo pyydetty", nt)
    st, own, _ = a.api("GET", "/api/toiveet/omat")
    check("omat toiveet: hylätty ja hyväksytty", [w["status"] for w in own["wishes"]] == ["hylatty", "hyvaksytty"], own)
    notice_id = nt["notices"][0]["id"]
    a.api("POST", "/api/session/profile", {"profileId": owner}, csrf=csrf)
    st, js, _ = a.api("POST", "/api/toiveet/ilmoitukset/kuittaa", {"ids": [notice_id]}, csrf=csrf)
    check("toisen profiilin ilmoitusta ei voi kuitata", st == 200 and js["acknowledged"] == 0, (st, js))
    a.api("POST", "/api/session/profile", {"profileId": child["id"]}, csrf=csrf)
    st, js, _ = a.api("POST", "/api/toiveet/ilmoitukset/kuittaa", {"ids": [notice_id]}, csrf=csrf)
    check("kuittaus", st == 200 and js["acknowledged"] == 1, (st, js))
    st, nt, _ = a.api("GET", "/api/toiveet/ilmoitukset")
    check("kuitattu ei näy", nt["notices"] == [], nt)
    st, _, _ = a.api("POST", "/api/toiveet/ilmoitukset/kuittaa", {"ids": []}, csrf=csrf)
    check("tyhjä kuittaus 400", st == 400, st)

    print("H6. Kirjastoon tulo")
    jf_ctl("/_test/patch", {"id": m1, "fields": {"ProviderIds": {"Tmdb": "1001"}}})
    seerr_ctl("/_test/media", {"key": "movie:1001", "status": 5})
    a.api("POST", "/api/session/profile", {"profileId": owner}, csrf=csrf)
    st, lst, _ = a.api("GET", "/api/admin/toiveet?tila=kirjastossa")
    w1001 = by_tmdb(lst["wishes"], 1001)
    check("synkronointi: kirjastossa", w1001 is not None and w1001["availableAt"], lst)
    check("Jellyfinin kohde TMDb-tunnisteella (nimi eri kuin Seerrissä)", w1001 and (w1001["itemId"] or "").replace("-", "") == m1, w1001)
    st, nt, _ = a.api("GET", "/api/toiveet/ilmoitukset")
    check("toivojalle ilmoitus kirjastoon tulosta linkkeineen", len(nt["notices"]) == 1 and nt["notices"][0]["status"] == "kirjastossa"
          and (nt["notices"][0]["itemId"] or "").replace("-", "") == m1, nt)

    print("H7. Seerrissä tehty päätös")
    a.api("POST", "/api/session/profile", {"profileId": child["id"]}, csrf=csrf)
    a.api("POST", "/api/toiveet", {"type": "movie", "tmdbId": 3001}, csrf=csrf)
    a.api("POST", "/api/toiveet", {"type": "movie", "tmdbId": 3002}, csrf=csrf)
    reqs = {r["key"]: r["id"] for r in seerr_state()["req"].values()}
    seerr_ctl("/_test/decide", {"id": reqs["movie:3001"], "status": 3})
    seerr_ctl("/_test/decide", {"id": reqs["movie:3002"], "status": 2})
    a.api("POST", "/api/session/profile", {"profileId": owner}, csrf=csrf)
    st, lst, _ = a.api("GET", "/api/admin/toiveet?tila=kaikki")
    w3001, w3002 = by_tmdb(lst["wishes"], 3001), by_tmdb(lst["wishes"], 3002)
    check("Seerrissä hylätty → hylatty, syy 'Hylätty Seerrissä'", w3001["status"] == "hylatty" and w3001["reason"] == "Hylätty Seerrissä", w3001)
    check("Seerrissä hyväksytty → hyvaksytty", w3002["status"] == "hyvaksytty", w3002)

    print("H8. Seerr ei vastaa päätökseen")
    a.api("POST", "/api/session/profile", {"profileId": child["id"]}, csrf=csrf)
    a.api("POST", "/api/toiveet", {"type": "movie", "tmdbId": 3003}, csrf=csrf)
    a.api("POST", "/api/session/profile", {"profileId": owner}, csrf=csrf)
    st, lst, _ = a.api("GET", "/api/admin/toiveet")
    w3003 = by_tmdb(lst["wishes"], 3003)
    seerr_ctl("/_test/fail_decide", {"on": True})
    st, js, _ = a.api("POST", f"/api/admin/toiveet/{w3003['id']}/hyvaksy", {}, csrf=csrf)
    check("502, kun Seerr ei hyväksy", st == 502, (st, js))
    seerr_ctl("/_test/fail_decide", {"on": False})
    st, lst, _ = a.api("GET", "/api/admin/toiveet")
    check("toive odottaa yhä", by_tmdb(lst["wishes"], 3003)["status"] == "odottaa", lst)
    st, js, _ = a.api("POST", f"/api/admin/toiveet/{w3003['id']}/hyvaksy", {}, csrf=csrf)
    check("uusi yritys onnistuu", st == 200 and js["status"] == "hyvaksytty", (st, js))

    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: " + "; ".join(FAILS))
        sys.exit(1)
    print("Toiveiden hallinta: kaikki läpi.")


if __name__ == "__main__":
    main()
