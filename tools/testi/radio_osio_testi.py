#!/usr/bin/env python3
"""Radiopaja-osio (1.9, päätös 6.12.2026: P-RADIO6–9 = A, A, A, A).

  O1. Kirjastot: Radiopaja merkitty (radio: true), Musiikki ei
  O2. Musiikki näyttää myös Radiopajan kappaleet aikuiselle; lapsiprofiilille ei (EnabledFolders)
  O3. Ohjelmaopas: kanavat, nyt soi, historia, ei osoitteita; kuunteluvuokra enintään kerran minuutissa; lapsi 403
  O4. Suora lähetys Median kautta: äänityyppi, nosniff, ei välimuistia; täysi = 429; tuntematon = 404
  O5. Kanavan lisäys: tunnettu palvelin heti, uusi odottaa; sama uudelleen = exists; osoitteen tarkistus; Radiopajan 400 läpi
  O6. Kanavahaku: hyväksytyn palvelimen merkintä
  O7. Ylläpito: lista ja oikeudet, hyväksyntä vie kaikki saman palvelimen pyynnöt, hylkäys syineen, kanavan poisto
  O8. Podcastit: lisäys ja hyväksyntä, jaksot, kansi, ääni (Range), kuuntelukohta profiilikohtaisesti, syötevirhe, poisto
  O9. Raja: 10 lisäystä tunnissa tiliä kohden
  O10. Radiopaja alhaalla: opas 502, suora lisäys 502 ilman riviä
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


def gid(key):
    return hashlib.md5(key.encode()).hexdigest()


def rp(path, body=None):
    st, _, raw = request(RADIO, "GET" if body is None else "POST", path, {}, body)
    return json.loads(raw or b"{}")


def kirjaudu(sub, name, groups):
    oidc_ctl("/_test/user", {"user": {"sub": sub, "name": name, "email": f"{sub}@example.test", "groups": groups}, "reset_sso": True})
    b = Browser()
    b.login()
    st, me, _ = b.api("GET", "/api/me")
    b.api("POST", "/api/session/profile", {"profileId": me["ownerId"]}, csrf=me["csrf"])
    return b, me["csrf"], me["ownerId"]


def main():
    end = time.time() + 30
    while ydin_log_count("Jellyfin valmiina") < 1 and time.time() < end:
        time.sleep(0.3)
    rp("/_test/reset", {})
    a, csrf, owner = kirjaudu("testi-sub-aino", "Aino Testi", ["role-admin"])

    print("O1. Kirjastot")
    st, libs, _ = a.api("GET", "/api/libraries")
    by = {l["name"]: l for l in (libs or {}).get("libraries", [])}
    check("Radiopaja: radio true", by.get("Radiopaja", {}).get("radio") is True, by.get("Radiopaja"))
    check("Musiikki: radio false", by.get("Musiikki", {}).get("radio") is False, by.get("Musiikki"))
    rlib, mlib = by["Radiopaja"]["id"], by["Musiikki"]["id"]

    print("O2. Musiikki ja Radiopajan kappaleet")
    jf_ctl("/_test/lisaa", {"avain": "rp-osio-album", "kentat": {"Name": "Radiolevy", "Type": "MusicAlbum", "Library": "Radiopaja",
                                                                  "AlbumArtist": "Radioyhtye", "ProductionYear": 2026}})
    jf_ctl("/_test/lisaa", {"avain": "rp-osio-kappale", "kentat": {"Name": "Radiokappale", "Type": "Audio", "MediaType": "Audio",
                                                                    "Library": "Radiopaja", "Artists": ["Radioyhtye"],
                                                                    "AlbumArtist": "Radioyhtye", "Album": "Radiolevy",
                                                                    "AlbumId": gid("rp-osio-album"), "Container": "mp3",
                                                                    "Media": "mp3", "RunTimeTicks": 1800000000}})
    st, js, _ = a.api("GET", f"/api/music/albums?parentId={mlib}&limit=200")
    names = [i["name"] for i in (js or {}).get("items", [])]
    check("aikuinen: Musiikki sisältää Radiopajan levyn", st == 200 and "Radiolevy" in names, (st, names))
    check("Musiikin omat levyt yhä mukana", len(names) > 1, names)
    st, js, _ = a.api("GET", f"/api/music/albums?parentId={rlib}&limit=200")
    rnames = [i["name"] for i in (js or {}).get("items", [])]
    check("Radiopaja-kirjasto: vain Radiopajan levyt", st == 200 and rnames == ["Radiolevy"], rnames)
    st, js, _ = a.api("GET", f"/api/music/tracks?parentId={mlib}&limit=300")
    check("kappaleet: Musiikki sisältää Radiopajan kappaleen", st == 200 and any(i["name"] == "Radiokappale" for i in js["items"]), st)
    st, child, _ = a.api("POST", "/api/profiles", {"name": "Lapsi", "kind": "child", "maxRating": "7",
                                                   "allowedLibraries": [by["Elokuvat"]["id"], mlib]}, csrf=csrf)
    a.api("POST", "/api/session/profile", {"profileId": child["id"]}, csrf=csrf)
    st, js, _ = a.api("GET", f"/api/music/albums?parentId={mlib}&limit=200")
    cnames = [i["name"] for i in (js or {}).get("items", [])]
    check("lapsi: Musiikki ilman Radiopajaa", st == 200 and "Radiolevy" not in cnames and len(cnames) > 0, (st, cnames))
    st, js, _ = a.api("GET", f"/api/music/tracks?parentId={mlib}&limit=300")
    check("lapsi: kappaleissa ei Radiopajaa", st == 200 and all(i["name"] != "Radiokappale" for i in js["items"]), st)

    print("O3. Ohjelmaopas")
    st, js, _ = a.api("GET", "/api/radio/opas")
    check("lapsi: opas 403", st == 403, (st, js))
    for path in ("/api/radio/podcastit", "/api/radio/pyynnot", "/api/radio/kanavat/1/kuuntele"):
        st, _, _ = a.api("GET", path)
        check(f"lapsi: {path} 403", st == 403, st)
    st, _, _ = a.api("POST", "/api/radio/kanavat", {"url": "http://radio.esimerkki.fi/x"}, csrf=csrf)
    check("lapsi: kanavan lisäys 403", st == 403, st)
    a.api("POST", "/api/session/profile", {"profileId": owner}, csrf=csrf)
    st, _, _ = Browser().api("GET", "/api/radio/opas")
    check("ilman istuntoa 401", st == 401, st)
    st, g1, _ = a.api("GET", "/api/radio/opas?rows=5")
    chs = (g1 or {}).get("channels", [])
    c1 = next((c for c in chs if c["id"] == 1), {})
    check("opas: kaksi kanavaa", st == 200 and [c["name"] for c in chs] == ["Testi FM", "Testi Rock"], (st, g1))
    check("nyt soi ja historia", (c1.get("now") or {}).get("title") == "Testikappale" and len(c1.get("history", [])) == 2, c1)
    check("oppaassa ei osoitteita", "radio.esimerkki.fi" not in json.dumps(g1), None)
    check("ylläpitäjän pääprofiili: admin true", g1.get("admin") is True, g1.get("admin"))
    a.api("GET", "/api/radio/opas")
    check("kuunteluvuokra kerran minuutissa", rp("/_test/state")["demand"] == 1, rp("/_test/state")["demand"])

    print("O4. Suora lähetys")
    st, hd, raw = a.req("GET", "/api/radio/kanavat/1/kuuntele")
    check("200 ja ääntä", st == 200 and len(raw) >= 8 * 4096, (st, len(raw)))
    check("audio/mpeg, nosniff, no-store", hd.get("content-type") == "audio/mpeg" and hd.get("x-content-type-options") == "nosniff"
          and hd.get("cache-control") == "no-store", hd)
    st, _, _ = a.req("GET", "/api/radio/kanavat/99/kuuntele")
    check("tuntematon kanava 404", st == 404, st)
    rp("/_test/taysi", {"on": True})
    st, _, _ = a.api("GET", "/api/radio/kanavat/1/kuuntele")
    check("täysi: 429", st == 429, st)
    rp("/_test/taysi", {"on": False})

    print("O5. Kanavan lisäys")
    g, gcsrf, gowner = kirjaudu("testi-sub-vieras", "Vieras", ["role-user"])
    st, js, _ = g.api("POST", "/api/radio/kanavat", {"url": "http://radio.esimerkki.fi/kolmas.mp3", "name": " Kolmas   kanava "}, csrf=gcsrf)
    check("tunnettu palvelin: lisätty heti", st == 200 and js.get("status") == "lisatty" and js.get("radioId") == 3
          and js.get("name") == "Kolmas kanava", (st, js))
    check("Radiopajassa uusi kanava", any(c["name"] == "Kolmas kanava" for c in rp("/_test/state")["channels"]), None)
    st, js, _ = g.api("POST", "/api/radio/kanavat", {"url": "https://uusi.example.org/live", "name": "Uusi"}, csrf=gcsrf)
    check("uusi palvelin: odottaa", st == 200 and js.get("status") == "odottaa" and js.get("radioId") is None, (st, js))
    p1 = js.get("id")
    check("ei Radiopajassa ennen hyväksyntää", all("uusi.example.org" not in c["url"] for c in rp("/_test/state")["channels"]), None)
    st, js, _ = g.api("POST", "/api/radio/kanavat", {"url": "https://uusi.example.org/live"}, csrf=gcsrf)
    check("sama uudelleen: exists", st == 200 and js.get("exists") is True and js.get("id") == p1, (st, js))
    st, js, _ = g.api("POST", "/api/radio/kanavat", {"url": "https://uusi.example.org/toinen", "name": "Uusi 2"}, csrf=gcsrf)
    p2 = js.get("id")
    for body, nimi in (({"url": "ftp://x.example/a"}, "ftp"), ({"url": "http://k:s@x.example/a"}, "tunnukset"),
                       ({"url": "http://x.example/a\u0007"}, "ohjausmerkki"), ({"url": "http://" + "a" * 2000 + ".fi"}, "liian pitkä"),
                       ({"url": "http://x.example/a", "name": "n" * 121}, "liian pitkä nimi"), ({}, "osoite puuttuu")):
        st, _, _ = g.api("POST", "/api/radio/kanavat", body, csrf=gcsrf)
        check(f"{nimi}: 400/422", st in (400, 422), st)
    st, _, _ = g.api("POST", "/api/radio/kanavat", {"url": "http://radio.esimerkki.fi/x"})
    check("ilman CSRF-tunnistetta hylätään", st in (400, 403), st)
    st, js, _ = a.api("POST", "/api/radio/kanavat", {"url": "http://localhost/sisa"}, csrf=csrf)
    check("Radiopajan 400 viesteineen (sisäverkko)", st == 400 and "sisäverkko" in (js or {}).get("message", ""), (st, js))
    st, js, _ = g.api("GET", "/api/radio/pyynnot")
    rows = (js or {}).get("requests", [])
    check("omat lisäykset: 3, uusin ensin", st == 200 and [r["status"] for r in rows] == ["odottaa", "odottaa", "lisatty"], rows)
    st, js, _ = a.api("GET", "/api/radio/pyynnot")
    check("toisen tilin lisäykset eivät näy", st == 200 and js["requests"] == [], js)

    print("O6. Kanavahaku")
    st, js, _ = g.api("POST", "/api/radio/kanavat/haku", {"term": "Testi"}, csrf=gcsrf)
    res = {r["url"]: r for r in (js or {}).get("results", [])}
    check("kaksi tulosta", st == 200 and len(res) == 2, (st, js))
    check("tunnettu palvelin merkitty", res.get("http://radio.esimerkki.fi/tunnettu.mp3", {}).get("approvedHost") is True, res)
    check("uusi palvelin ei hyväksytty", res.get("https://uusi.example.org/live", {}).get("approvedHost") is False, res)
    st, _, _ = g.api("POST", "/api/radio/kanavat/haku", {"term": "x"}, csrf=gcsrf)
    check("liian lyhyt hakusana 400", st == 400, st)

    print("O7. Ylläpito")
    st, _, _ = g.api("GET", "/api/admin/radiolahteet")
    check("tavallinen tili: lista 403", st == 403, st)
    st, _, _ = g.api("POST", f"/api/admin/radiolahteet/{p1}/hyvaksy", {}, csrf=gcsrf)
    check("tavallinen tili ei hyväksy: 403", st == 403, st)
    st, _, _ = g.api("DELETE", "/api/admin/radio/kanavat/3", csrf=gcsrf)
    check("tavallinen tili ei poista kanavaa: 403", st == 403, st)
    st, lst, _ = a.api("GET", "/api/admin/radiolahteet")
    ids = [x["id"] for x in (lst or {}).get("sources", [])]
    check("odottavat: 2", st == 200 and sorted(ids) == sorted([p1, p2]), (st, lst))
    x1 = next((x for x in lst["sources"] if x["id"] == p1), {})
    check("kuka ja mitä", x1.get("profileName") == "Vieras" and x1.get("host") == "uusi.example.org" and x1.get("kind") == "kanava", x1)
    check("hyväksytyt palvelimet siemennetty", {"radio.esimerkki.fi", "stream.esimerkki.fi"} <= set(lst.get("hosts", [])), lst.get("hosts"))
    st, _, _ = a.api("GET", "/api/admin/radiolahteet?tila=outo")
    check("tuntematon suodatin 400", st == 400, st)
    st, js, _ = a.api("POST", f"/api/admin/radiolahteet/{p1}/hyvaksy", {}, csrf=csrf)
    check("hyväksyntä: molemmat saman palvelimen pyynnöt", st == 200 and js.get("status") == "lisatty" and js.get("added") == 2, (st, js))
    urls = [c["url"] for c in rp("/_test/state")["channels"]]
    check("molemmat Radiopajassa", "https://uusi.example.org/live" in urls and "https://uusi.example.org/toinen" in urls, urls)
    st, js, _ = a.api("POST", f"/api/admin/radiolahteet/{p2}/hyvaksy", {}, csrf=csrf)
    check("käsiteltyä ei voi hyväksyä: 409", st == 409, st)
    st, js, _ = g.api("POST", "/api/radio/kanavat", {"url": "https://uusi.example.org/kolmas"}, csrf=gcsrf)
    check("hyväksytyltä palvelimelta nyt suoraan", st == 200 and js.get("status") == "lisatty", (st, js))
    st, js, _ = g.api("POST", "/api/radio/kanavat", {"url": "http://huono.example.net/a", "name": "Huono"}, csrf=gcsrf)
    p3 = js.get("id")
    st, js, _ = a.api("POST", f"/api/admin/radiolahteet/{p3}/hylkaa", {"reason": "x" * 501}, csrf=csrf)
    check("liian pitkä syy 400", st == 400, st)
    st, js, _ = a.api("POST", f"/api/admin/radiolahteet/{p3}/hylkaa", {"reason": " Osoite ei toimi "}, csrf=csrf)
    check("hylätty", st == 200 and js == {"status": "hylatty"}, (st, js))
    st, js, _ = a.api("POST", f"/api/admin/radiolahteet/{p3}/hylkaa", {}, csrf=csrf)
    check("toinen hylkäys 409", st == 409, st)
    st, js, _ = a.api("POST", "/api/admin/radiolahteet/00000000-0000-0000-0000-000000000000/hylkaa", {}, csrf=csrf)
    check("tuntematon 404", st == 404, st)
    st, js, _ = g.api("GET", "/api/radio/pyynnot")
    r3 = next((r for r in js["requests"] if r["id"] == p3), {})
    check("toivoja näkee hylkäyksen syyn", r3.get("status") == "hylatty" and r3.get("reason") == "Osoite ei toimi", r3)
    check("palvelinta ei hyväksytty", "huono.example.net" not in a.api("GET", "/api/admin/radiolahteet?tila=kaikki")[1]["hosts"], None)
    st, js, _ = a.api("POST", "/api/radio/kanavat", {"url": "https://oma.example.com/stream", "name": "Oma"}, csrf=csrf)
    check("ylläpitäjän pääprofiili: uusi palvelin hyväksytään samalla", st == 200 and js.get("status") == "lisatty", (st, js))
    st, js, _ = a.api("DELETE", "/api/admin/radio/kanavat/3", csrf=csrf)
    check("kanavan poisto", st == 200 and all(c["id"] != 3 for c in rp("/_test/state")["channels"]), (st, js))
    st, js, _ = a.api("DELETE", "/api/admin/radio/kanavat/3", csrf=csrf)
    check("poistettu uudelleen: 404", st == 404, st)

    print("O8. Podcastit")
    st, js, _ = g.api("POST", "/api/radio/podcastit", {"url": "https://pod.example.fi/feed.xml"}, csrf=gcsrf)
    check("uusi palvelin: odottaa", st == 200 and js.get("status") == "odottaa", (st, js))
    pp = js.get("id")
    st, js, _ = a.api("POST", f"/api/admin/radiolahteet/{pp}/hyvaksy", {}, csrf=csrf)
    check("hyväksytty → Radiopajaan", st == 200 and js.get("status") == "lisatty" and js.get("added") == 1, (st, js))
    st, js, _ = g.api("GET", "/api/radio/pyynnot")
    rpp = next((r for r in js["requests"] if r["id"] == pp), {})
    check("pyynnön nimeksi syötteen otsikko", rpp.get("name") == "Testipodcast 1" and rpp.get("radioId") == 1, rpp)
    st, js, _ = g.api("GET", "/api/radio/podcastit")
    pods = (js or {}).get("podcasts", [])
    check("lista: yksi podcast, 2 valmista jaksoa, kansi", st == 200 and len(pods) == 1 and pods[0]["ready"] == 2 and pods[0]["hasCover"] is True, js)
    check("tavallinen tili: admin false", js.get("admin") is False, js.get("admin"))
    st, js, _ = g.api("GET", "/api/radio/podcastit/1/jaksot")
    eps = (js or {}).get("episodes", [])
    check("jaksot uusin ensin, kohta 0", st == 200 and [e["title"] for e in eps] == ["Jakso 1", "Jakso 2", "Jakso 3"]
          and all(e["position"] == 0 and e["played"] is False for e in eps), eps)
    check("ladattava jakso ei valmis", [e["ready"] for e in eps] == [True, True, False], eps)
    e1 = eps[0]["id"]
    st, hd, raw = g.req("GET", "/api/radio/podcastit/1/kansi")
    check("kansi: image/png", st == 200 and hd.get("content-type") == "image/png" and raw.startswith(b"\x89PNG"), (st, hd))
    st, _, _ = g.req("GET", "/api/radio/podcastit/9/kansi")
    check("tuntematon kansi 404", st == 404, st)
    st, hd, raw = g.req("GET", f"/api/radio/jaksot/{e1}/aani")
    check("ääni kokonaan", st == 200 and len(raw) == 102400 and hd.get("content-type") == "audio/mpeg"
          and hd.get("accept-ranges") == "bytes", (st, len(raw), hd))
    st, hd, raw = g.req("GET", f"/api/radio/jaksot/{e1}/aani", headers={"Range": "bytes=100-199"})
    check("Range: 206 ja oikea osa", st == 206 and raw == bytes(range(100, 200)) and hd.get("content-range") == "bytes 100-199/102400",
          (st, len(raw), hd.get("content-range")))
    st, _, _ = g.req("GET", f"/api/radio/jaksot/{eps[2]['id']}/aani")
    check("lataamaton jakso 404", st == 404, st)
    st, js, _ = g.api("PUT", f"/api/radio/jaksot/{e1}/kohta", {"position": 600, "duration": 1800}, csrf=gcsrf)
    check("kohta tallennettu", st == 200 and js.get("played") is False, (st, js))
    st, js, _ = g.api("GET", "/api/radio/podcastit/1/jaksot")
    check("jatka-kohta näkyy", next(e for e in js["episodes"] if e["id"] == e1)["position"] == 600, js)
    st, js, _ = a.api("GET", "/api/radio/podcastit/1/jaksot")
    check("toisen profiilin kohta ei näy", next(e for e in js["episodes"] if e["id"] == e1)["position"] == 0, js)
    st, js, _ = g.api("PUT", f"/api/radio/jaksot/{e1}/kohta", {"position": 1770, "duration": 1800}, csrf=gcsrf)
    check("alle minuutti jäljellä: kuunneltu", st == 200 and js.get("played") is True, (st, js))
    for body in ({"position": -1}, {"position": 1e9}, {"position": 10, "duration": -5}):
        st, _, _ = g.api("PUT", f"/api/radio/jaksot/{e1}/kohta", body, csrf=gcsrf)
        check(f"virheellinen kohta {body}: 400", st == 400, st)
    st, js, _ = g.api("POST", "/api/radio/podcastit", {"url": "https://pod.example.fi/ei-syote"}, csrf=gcsrf)
    check("syötevirhe viesteineen, ei riviä", st == 400 and "podcast-syöte" in (js or {}).get("message", ""), (st, js))
    st, js, _ = g.api("POST", "/api/radio/podcastit", {"url": "https://pod.example.fi/feed.xml"}, csrf=gcsrf)
    check("sama syöte uudelleen: lisätty (Radiopajassa jo)", st == 200 and js.get("status") == "lisatty" and js.get("radioId") == 1, (st, js))
    st, _, _ = g.api("DELETE", "/api/admin/radio/podcastit/1", csrf=gcsrf)
    check("tavallinen tili ei poista podcastia: 403", st == 403, st)
    st, js, _ = a.api("DELETE", "/api/admin/radio/podcastit/1", csrf=csrf)
    check("podcastin poisto", st == 200 and rp("/_test/state")["podcasts"] == [], (st, js))

    print("O9. Raja")
    # Vieraan tili on lisännyt tunnin sisällä 7 (kolmas, uusi, toinen, kolmas, huono, podcast, sama podcast);
    # exists-vastaukset ja hylätyt syötteet eivät kuluta rajaa.
    tulokset = []
    for i in range(5):
        st, js, _ = g.api("POST", "/api/radio/kanavat", {"url": f"http://raja{i}.example.org/a"}, csrf=gcsrf)
        tulokset.append(st)
    check("10 tunnissa, sitten 429", tulokset == [200, 200, 200, 429, 429], tulokset)
    check("hylätty sisäverkko-osoite ei jäänyt hyväksytyksi", "localhost" not in a.api("GET", "/api/admin/radiolahteet")[1]["hosts"], None)

    print("O10. Radiopaja alhaalla")
    rp("/_test/fail", {"on": True})
    st, _, _ = a.api("GET", "/api/radio/opas")
    check("opas: 502", st == 502, st)
    ennen = len(a.api("GET", "/api/radio/pyynnot")[1]["requests"])
    st, _, _ = a.api("POST", "/api/radio/kanavat", {"url": "http://radio.esimerkki.fi/alhaalla"}, csrf=csrf)
    check("suora lisäys: 502", st == 502, st)
    check("ei riviä epäonnistuneesta", len(a.api("GET", "/api/radio/pyynnot")[1]["requests"]) == ennen, None)
    rp("/_test/fail", {"on": False})

    check("ytimen lokissa ei avainta", ydin_log_count("testi-radio-avain") == 0, None)
    print()
    if FAILS:
        print(f"{len(FAILS)} VIRHETTÄ")
        sys.exit(1)
    print("Kaikki Radiopaja-osion tarkistukset läpäisty.")


if __name__ == "__main__":
    main()
