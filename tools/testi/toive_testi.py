#!/usr/bin/env python3
"""Toiveet (Seerr) ja trailerit rajapinnassa (beta.18, 31.10.2026).

  T1. /api/config kertoo, että toiveet ovat käytössä; CSP sallii vain YouTuben evästeettömän upotuksen
  T2. Haku Seerrin kautta: henkilöt ja aikuisviihde pois, tilat, juliste ytimen kautta, tiukka koodaus
  T3. Toive: pääprofiili omalla Seerr-käyttäjällään (sähköposti), lapsiprofiili toivekäyttäjällä
      (odottaa hyväksyntää), sarjasta kaikki kaudet, tuplatoive = "exists", virheelliset 400, CSRF
  T4. Lapsiprofiilin haku: kirjastossa olevat pois, ei kohdetunnisteita
  T5. Toiveita enintään 10 tunnissa tiliä kohden (429)
  T6. Juliste: vaatii istunnon, vain sallitut koot ja tiedostonimet, ei muuta kuin kuvia
  T7. Traileri: Jellyfin ensin, sitten Seerr (muistissa), sarjat, ei lapsille, ei jaksoille
  T8. Seerr alhaalla: haku 502, traileri null; API-avain ei näy lokissa
  T9. Ilman Seerriä toiveet pois (config false, haku 404), traileri yhä Jellyfinistä
  T10. DEPLEX_SEERR_ADMIN_USER: ylläpitäjän pääprofiili tällä käyttäjällä (ohittaa sähköpostin),
       ylläpitäjän lapsiprofiili ja tavallisen tilin tunnistamaton pääprofiili toivekäyttäjällä
Ajetaan puhtaaseen tietokantaan (aja_testit.sh).
"""
import hashlib
import json
import os
import re
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import subprocess  # noqa: E402

from api_testi import FAILS, Browser, check, jf_ctl, oidc_ctl, request, ydin_log_count  # noqa: E402
from toisto_testi import restart_core  # noqa: E402

SEERR = ("127.0.0.1", 9400)


def gid(key):
    return hashlib.md5(key.encode()).hexdigest()


def seerr_state():
    st, _, raw = request(SEERR, "GET", "/_test/state")
    return json.loads(raw)


def seerr_ctl(path, body=None):
    request(SEERR, "POST", path, {}, body or {})


def log_text():
    with open("/tmp/media-testi/ydin.log", encoding="utf-8", errors="replace") as f:
        return re.sub(r"\x1b\[[0-9;]*m", "", f.read())


def main():
    end = time.time() + 30
    while ydin_log_count("Jellyfin valmiina") < 1 and time.time() < end:
        time.sleep(0.3)
    m1, m2, m4, s1, e1 = gid("m1"), gid("m2"), gid("m4"), gid("s1"), gid("e1")
    seerr_ctl("/_test/reset", {"library_item": m1})
    oidc_ctl("/_test/user", {"user": {"sub": "testi-sub-aino", "name": "Aino Testi", "email": "aino@example.test",
                                      "groups": ["role-admin"]}, "reset_sso": True})
    b = Browser()
    b.login()
    st, me, _ = b.api("GET", "/api/me")
    csrf = me["csrf"]
    owner = me["ownerId"]

    print("T1. Asetukset ja CSP")
    st, cfg, _ = b.api("GET", "/api/config")
    check("config: wishes = true", st == 200 and cfg.get("wishes") is True, cfg)
    st, hd, _ = b.req("GET", "/")
    csp = hd.get("content-security-policy", "")
    check("CSP: frame-src vain YouTuben evästeetön upotus", "frame-src https://www.youtube-nocookie.com" in csp, csp)
    check("CSP: oma sivu ei upotettavissa (frame-ancestors 'none')", "frame-ancestors 'none'" in csp, csp)
    check("CSP: kuvat yhä vain omasta osoitteesta", "img-src 'self' data: blob:" in csp, csp)

    print("T2. Haku")
    st, js, _ = b.api("GET", "/api/toiveet/haku?q=testi")
    check("ilman profiilia ei hakua", st in (401, 403, 409, 428) and st != 200, st)
    st, _, _ = b.api("POST", "/api/session/profile", {"profileId": owner}, csrf=csrf)
    check("pääprofiili valittu", st == 200, st)
    st, js, _ = b.api("GET", "/api/toiveet/haku?q=Pohjoinen%20sarja!")
    res = js.get("results", []) if js else []
    check("haku 200, henkilö ja aikuisviihde pois", st == 200 and [r["tmdbId"] for r in res] == [1001, 2002, 1003, 1004], (st, js))
    by = {r["tmdbId"]: r for r in res}
    check("elokuva: tyyppi, nimi, alkuperäinen nimi, vuosi",
          by[1001]["type"] == "movie" and by[1001]["title"] == "Toivottu elokuva" and by[1001]["originalTitle"] == "Wished Film" and by[1001]["year"] == 2023,
          by.get(1001))
    check("juliste ytimen kautta", by[1001]["poster"] == "/api/toiveet/kuva/w342/abcDEF123.jpg", by[1001]["poster"])
    check("sarja: tyyppi series, sama alkuperäinen nimi pois, ei julistetta",
          by[2002]["type"] == "series" and by[2002]["originalTitle"] is None and by[2002]["poster"] is None, by.get(2002))
    check("tilat: none, partial, requested, available",
          [by[i]["status"] for i in (1001, 2002, 1003, 1004)] == ["none", "partial", "requested", "available"], [by[i]["status"] for i in by])
    check("kirjastossa olevalla kohdetunniste", by[1004]["itemId"] == m1, by[1004]["itemId"])
    q = seerr_state()["queries"][-1]
    check("Seerrille tiukka koodaus (välilyönti %20, ! %21) ja suomi", "query=Pohjoinen%20sarja%21" in q and "language=fi" in q, q)
    st, _, _ = b.api("GET", "/api/toiveet/haku?q=a")
    check("liian lyhyt hakusana 400", st == 400, st)
    st, _, _ = b.api("GET", "/api/toiveet/haku?q=" + "x" * 101)
    check("liian pitkä hakusana 400", st == 400, st)
    st, js, _ = b.api("GET", "/api/toiveet/haku?q=tyhj%C3%A4")
    check("tyhjä tulos", st == 200 and js["results"] == [], js)

    print("T3. Toive")
    st, js, _ = b.api("POST", "/api/toiveet", {"type": "movie", "tmdbId": 1001, "title": "Toivottu elokuva"}, csrf=csrf)
    check("pääprofiilin toive: hyväksytty heti (oma Seerr-käyttäjä on ylläpitäjä)", st == 200 and js.get("status") == "approved", (st, js))
    reqs = seerr_state()["requests"]
    check("Seerrille X-Api-User = 1 (sähköposti kirjainkoosta riippumatta)", reqs and reqs[-1]["user"] == "1", reqs[-1:])
    check("elokuvan runko: mediaType movie, mediaId, ei kausia",
          reqs[-1]["body"] == {"mediaType": "movie", "mediaId": 1001}, reqs[-1]["body"])
    st, js, _ = b.api("POST", "/api/toiveet", {"type": "movie", "tmdbId": 1001}, csrf=csrf)
    check("sama toive uudelleen: exists (beta.19: Media tietää, ei uutta pyyntöä Seerriin)",
          st == 200 and js.get("status") == "exists" and len(seerr_state()["requests"]) == 1, (st, js))
    calls = seerr_state()["user_calls"]
    check("Seerrin käyttäjälista muistissa (yksi haku)", calls == 1, calls)
    st, _, _ = b.api("POST", "/api/toiveet", {"type": "music", "tmdbId": 1}, csrf=csrf)
    check("tuntematon tyyppi 400", st == 400, st)
    st, _, _ = b.api("POST", "/api/toiveet", {"type": "movie", "tmdbId": 0}, csrf=csrf)
    check("tmdbId 0 → 400", st == 400, st)
    st, _, _ = b.api("POST", "/api/toiveet", {"type": "movie", "tmdbId": 1002})
    check("ilman CSRF-tunnistetta 403", st == 403, st)

    st, libs, _ = b.api("GET", "/api/libraries")
    lib = {l["name"]: l["id"] for l in libs["libraries"]}
    st, child, _ = b.api("POST", "/api/profiles", {"name": "Lapsi", "kind": "child", "maxRating": "7",
                                                   "allowedLibraries": [lib["Elokuvat"], lib["Sarjat"]], "avatarColor": "#4caf50"}, csrf=csrf)
    check("lapsiprofiili luotu", st in (200, 201) and child.get("id"), (st, child))
    st, me2, _ = b.api("POST", "/api/session/profile", {"profileId": child["id"]}, csrf=csrf)
    check("lapsiprofiili valittu", st == 200 and me2["profile"]["kind"] == "child", st)
    st, js, _ = b.api("POST", "/api/toiveet", {"type": "series", "tmdbId": 2002, "title": "Pohjoinen sarja"}, csrf=csrf)
    check("lapsen toive odottaa hyväksyntää", st == 200 and js.get("status") == "pending", (st, js))
    r = seerr_state()["requests"][-1]
    check("lapsen toive toivekäyttäjällä (7) ja sarjasta kaikki kaudet",
          r["user"] == "7" and r["body"] == {"mediaType": "tv", "mediaId": 2002, "seasons": "all"}, r)
    check("loki: toive lähetetty Seerriin", "toive lähetetty Seerriin" in log_text())

    print("T4. Lapsiprofiilin haku")
    st, js, _ = b.api("GET", "/api/toiveet/haku?q=testi")
    ids = [x["tmdbId"] for x in js["results"]]
    check("kirjastossa oleva pois lapselta, muut näkyvät", st == 200 and ids == [1001, 2002, 1003], ids)
    check("lapselle ei kohdetunnisteita", all(x["itemId"] is None for x in js["results"]), js["results"])

    print("T5. Toiveiden enimmäismäärä")
    codes = []
    for i in range(10):
        st, js, _ = b.api("POST", "/api/toiveet", {"type": "movie", "tmdbId": 3000 + i}, csrf=csrf)
        codes.append(st)
    # Tähän mennessä 2 kirjattua toivetta (1 pääprofiililta, 1 lapselta; tuplatoive ei kirjaudu): 8 menee läpi, sitten 429.
    check("tilin 10 toivetta tunnissa, sitten 429", codes == [200] * 8 + [429] * 2, codes)
    st, js, _ = b.api("POST", "/api/toiveet", {"type": "movie", "tmdbId": 3999}, csrf=csrf)
    check("429-vastauksessa selitys", st == 429 and js.get("error") == "too_many", (st, js))
    sent = len(seerr_state()["requests"])
    check("rajan ylittäneet eivät menneet Seerriin", sent == 2 + 8, sent)

    print("T6. Juliste")
    st, hd, raw = b.req("GET", "/api/toiveet/kuva/w342/abcDEF123.jpg")
    check("juliste 200 image/jpeg", st == 200 and hd.get("content-type") == "image/jpeg" and raw[:3] == b"\xff\xd8\xff", (st, hd.get("content-type")))
    check("juliste: private-välimuisti ja nosniff", "private" in hd.get("cache-control", "") and hd.get("x-content-type-options") == "nosniff", hd)
    st, _, _ = request(("127.0.0.1", 8080), "GET", "/api/toiveet/kuva/w342/abcDEF123.jpg")
    check("ilman istuntoa 401", st == 401, st)
    st, _, _ = b.req("GET", "/api/toiveet/kuva/original/abcDEF123.jpg")
    check("muu koko 404", st == 404, st)
    st, _, _ = b.req("GET", "/api/toiveet/kuva/w342/..%2Fpasswd.jpg")
    check("polku tiedostonimessä 404", st == 404, st)
    st, _, _ = b.req("GET", "/api/toiveet/kuva/w342/abc.svg")
    check("svg ei kelpaa 404", st == 404, st)
    st, _, _ = b.req("GET", "/api/toiveet/kuva/w342/html.jpg")
    check("HTML-vastaus ei mene läpi (502)", st == 502, st)
    st, _, _ = b.req("GET", "/api/toiveet/kuva/w185/puuttuu.jpg")
    check("puuttuva juliste 404", st == 404, st)

    print("T7. Traileri")
    jf_ctl("/_test/patch", {"id": m1, "fields": {"RemoteTrailers": [{"Url": "https://vimeo.com/1"},
                                                                    {"Url": "https://www.youtube.com/watch?v=n9xhJrPXop4", "Name": "Trailer"}],
                                                 "ProviderIds": {"Tmdb": "4242"}}})
    jf_ctl("/_test/patch", {"id": m4, "fields": {"ProviderIds": {"Tmdb": "4242"}}})
    jf_ctl("/_test/patch", {"id": s1, "fields": {"ProviderIds": {"Tmdb": "5151"}}})
    st, js, _ = b.api("GET", f"/api/items/{m1}/trailer")
    check("lapsiprofiilille ei traileria", st == 200 and js == {"trailer": None}, (st, js))
    b.api("POST", "/api/session/profile", {"profileId": owner}, csrf=csrf)
    st, js, _ = b.api("GET", f"/api/items/{m1}/trailer")
    check("Jellyfinin RemoteTrailers ensin (YouTube, vimeo ohitetaan)",
          st == 200 and js["trailer"]["youtubeId"] == "n9xhJrPXop4" and js["source"] == "jellyfin", (st, js))
    check("Jellyfinin traileri ei kysy Seerriltä", seerr_state()["movie_calls"].get("4242") is None, seerr_state()["movie_calls"])
    st, js, _ = b.api("GET", f"/api/items/{m4}/trailer")
    check("Seerrin traileri (Trailer ennen Teaseria)",
          st == 200 and js["trailer"] == {"youtubeId": "bbbbbbbbbbb", "name": "Virallinen traileri"} and js["source"] == "seerr", (st, js))
    b.api("GET", f"/api/items/{m4}/trailer")
    check("Seerrin traileri muistissa (yksi kutsu)", seerr_state()["movie_calls"].get("4242") == 1, seerr_state()["movie_calls"])
    st, js, _ = b.api("GET", f"/api/items/{s1}/trailer")
    check("sarjan traileri Seerrin tv-tiedoista", st == 200 and (js["trailer"] or {}).get("youtubeId") == "ccccccccccc", (st, js))
    st, js, _ = b.api("GET", f"/api/items/{m2}/trailer")
    check("ilman TMDb-tunnistetta null", st == 200 and js["trailer"] is None, (st, js))
    st, js, _ = b.api("GET", f"/api/items/{e1}/trailer")
    check("jaksolle null", st == 200 and js["trailer"] is None, (st, js))
    st, _, _ = b.api("GET", "/api/items/ei-tunniste/trailer")
    check("virheellinen tunniste 400", st == 400, st)

    print("T8. Seerr alhaalla")
    seerr_ctl("/_test/fail", {"on": True})
    st, js, _ = b.api("GET", "/api/toiveet/haku?q=testi")
    check("haku 502 engine_unavailable", st == 502 and js.get("error") == "engine_unavailable", (st, js))
    jf_ctl("/_test/patch", {"id": m2, "fields": {"ProviderIds": {"Tmdb": "999"}}})
    st, js, _ = b.api("GET", f"/api/items/{m2}/trailer")
    check("traileri null, kun Seerr ei vastaa (ei virhettä käyttäjälle)", st == 200 and js["trailer"] is None, (st, js))
    seerr_ctl("/_test/fail", {"on": False})
    b.api("GET", f"/api/items/{m2}/trailer")
    # Testi-Seerr laskee vain onnistuneet kutsut: 1 = uusi haku tehtiin, eli virhettä ei muistettu.
    check("epäonnistunutta trailerihakua ei muisteta", seerr_state()["movie_calls"].get("999") == 1, seerr_state()["movie_calls"])
    check("API-avain ei näy lokissa", "testi-seerr-avain" not in log_text())
    check("Seerr ei saanut vääriä avaimia", seerr_state()["bad_keys"] == 0, seerr_state()["bad_keys"])

    print("T9. Ilman Seerriä")
    os.environ["TESTI_SEERR"] = ""
    try:
        check("ydin käynnistyy ilman Seerriä", restart_core())
        st, me3, _ = b.api("GET", "/api/me")
        csrf = me3["csrf"]
        b.api("POST", "/api/session/profile", {"profileId": owner}, csrf=csrf)
        st, cfg, _ = b.api("GET", "/api/config")
        check("config: wishes = false", cfg.get("wishes") is False, cfg)
        st, _, _ = b.api("GET", "/api/toiveet/haku?q=testi")
        check("haku 404", st == 404, st)
        st, _, _ = b.api("POST", "/api/toiveet", {"type": "movie", "tmdbId": 1}, csrf=csrf)
        check("toive 404", st == 404, st)
        st, js, _ = b.api("GET", f"/api/items/{m1}/trailer")
        check("traileri yhä Jellyfinistä", st == 200 and (js["trailer"] or {}).get("youtubeId") == "n9xhJrPXop4", (st, js))
        st, js, _ = b.api("GET", f"/api/items/{m4}/trailer")
        check("ilman Seerriä ei Seerrin traileria", st == 200 and js["trailer"] is None, (st, js))
    finally:
        del os.environ["TESTI_SEERR"]

    print("T10. Ylläpitäjän omat toiveet suoraan (DEPLEX_SEERR_ADMIN_USER)")
    # Tuntiraja täyttyi T5:ssä: tyhjennetään toivekirjaukset, jotta testi mittaa vain käyttäjävalintaa.
    subprocess.run(["su", "postgres", "-c", "psql -d media -q -c \"delete from audit_log where event = 'toive'\""], check=True)
    os.environ["TESTI_SEERR_ADMIN"] = "3"
    try:
        check("ydin käynnistyy ylläpitäjän Seerr-käyttäjällä", restart_core())
        st, me4, _ = b.api("GET", "/api/me")
        csrf = me4["csrf"]
        b.api("POST", "/api/session/profile", {"profileId": owner}, csrf=csrf)
        st, js, _ = b.api("POST", "/api/toiveet", {"type": "movie", "tmdbId": 6001}, csrf=csrf)
        r = seerr_state()["requests"][-1]
        check("ylläpitäjän pääprofiili: asetettu käyttäjä 3 (ohittaa sähköpostin 1)", st == 200 and r["user"] == "3", (st, js, r))
        b.api("POST", "/api/session/profile", {"profileId": child["id"]}, csrf=csrf)
        st, js, _ = b.api("POST", "/api/toiveet", {"type": "movie", "tmdbId": 6002}, csrf=csrf)
        r = seerr_state()["requests"][-1]
        check("ylläpitäjän lapsiprofiili yhä toivekäyttäjällä (odottaa)", st == 200 and r["user"] == "7" and js["status"] == "pending", (st, js, r))
        oidc_ctl("/_test/user", {"user": {"sub": "testi-sub-vieras", "name": "Vieras Testi", "email": "vieras@example.test",
                                          "groups": ["role-user"]}, "reset_sso": True})
        g = Browser()
        g.login()
        st, gme, _ = g.api("GET", "/api/me")
        st, _, _ = g.api("POST", "/api/session/profile", {"profileId": gme["ownerId"]}, csrf=gme["csrf"])
        check("tavallinen tili: pääprofiili valittu", st == 200, st)
        st, js, _ = g.api("POST", "/api/toiveet", {"type": "movie", "tmdbId": 6003}, csrf=gme["csrf"])
        r = seerr_state()["requests"][-1]
        check("tavallisen tilin pääprofiili ilman sähköpostivastinetta: toivekäyttäjä", st == 200 and r["user"] == "7", (st, js, r))
    finally:
        del os.environ["TESTI_SEERR_ADMIN"]
        restart_core()

    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: " + "; ".join(FAILS))
        sys.exit(1)
    print("Toiveet ja trailerit: kaikki läpi.")


if __name__ == "__main__":
    main()
