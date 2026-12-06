#!/usr/bin/env python3
"""Henkilösivut, kirjaston suodattimet ja kokoelmat (1.2, päätös 3.12.2026).

  H1. Kohdesivu: henkilöillä tunniste (linkki henkilösivulle)
  H2. Henkilösivu: tiedot, nimikkeet rooleineen uusin ensin
  H3. Lapsiprofiili: ikärajan ylittävät nimikkeet pois; aikuisnäyttelijällä ei nimikkeitä
  H4. Haku löytää henkilöt, joilla on profiilille näkyviä nimikkeitä
  H5. Virheet: muu kohde kuin henkilö 404, virheellinen tunniste 400
  S1. Suodattimien vaihtoehdot (vuodet, vuosikymmenet, ikärajat, lajityypit, studiot)
  S2. Suodattimet Jellyfinille ja tulokset: vuosikymmen, vuosi, ikäraja, laatu, kielet, studio, useampi lajityyppi
  S3. Virheelliset suodattimet 400
  K1. Kokoelmat: nimet TMDb:stä (Seerr), vain profiilille näkyvät, vähintään kaksi; kokoelman sivu
Ajetaan puhtaaseen tietokantaan (aja_testit.sh).
"""
import hashlib
import os
import subprocess
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import FAILS, Browser, check, jf_ctl, oidc_ctl, ydin_log_count  # noqa: E402

HERE = os.path.dirname(os.path.abspath(__file__))


def gid(key):
    return hashlib.md5(key.encode()).hexdigest()


def kirjaudu(sub, name, groups):
    oidc_ctl("/_test/user", {"user": {"sub": sub, "name": name, "email": f"{sub}@example.test", "groups": groups}, "reset_sso": True})
    b = Browser()
    b.login()
    st, me, _ = b.api("GET", "/api/me")
    b.api("POST", "/api/session/profile", {"profileId": me["ownerId"]}, csrf=me["csrf"])
    return b, me


def seerr_state():
    import json
    from api_testi import request
    st, _, raw = request(("127.0.0.1", 9400), "GET", "/_test/state")
    return json.loads(raw)


def jf_kyselyt():
    from api_testi import jf_state
    return jf_state()["item_queries"] if "item_queries" in jf_state() else []


def nimet(lista):
    return sorted(i["name"] for i in lista)


def main():
    end = time.time() + 30
    while ydin_log_count("Jellyfin valmiina") < 1 and time.time() < end:
        time.sleep(0.3)
    m1, m2, m3, m4, s1 = gid("m1"), gid("m2"), gid("m3"), gid("m4"), gid("s1")
    p1, p2, p3 = gid("p1"), gid("p2"), gid("p3")
    a, ame = kirjaudu("testi-sub-aino", "Aino Testi", ["role-admin"])
    acsrf = ame["csrf"]
    _, libs, _ = a.api("GET", "/api/libraries")
    lib = {l["name"]: l["id"] for l in libs["libraries"]}

    print("H1. Kohdesivu")
    st, d, _ = a.api("GET", f"/api/items/{m1}")
    check("henkilöillä tunniste", st == 200 and [(p["id"], p["type"]) for p in d["people"]] == [(p1, "Actor"), (p2, "Director")], d.get("people"))

    print("H2. Henkilösivu")
    st, h, _ = a.api("GET", f"/api/people/{p1}")
    check("tiedot", st == 200 and h["name"] == "Testi Näyttelijä" and h["born"] == 1970 and h["died"] is None and h["birthplace"] == "Inari, Suomi"
          and h["overview"] == "Testinäyttelijän esittely." and h["image"] == f"/img/{p1}/Primary?tag=pp", h)
    rivit = [(i["name"], i["year"], i["tehtavat"], i["rooli"]) for i in h["items"]]
    check("nimikkeet rooleineen uusin ensin (ylläpitäjä näkee kaikki)", rivit[:2] == [("Tunturin tarinat", 2025, ["Actor"], "Kertoja"), ("Revontulten yö", 2024, ["Actor"], "Pääosa")]
          and ("Aikuisten elokuva", 2010, ["Actor"], "Cameo") in rivit and ("Vanha elokuva", 1999, ["Actor"], "Sivuosa") in rivit
          and [r[1] for r in rivit] == sorted([r[1] for r in rivit], reverse=True), rivit)
    st, h2, _ = a.api("GET", f"/api/people/{p2}")
    check("ohjaaja ja käsikirjoittaja, kuollut", st == 200 and h2["died"] == 2020 and [(i["name"], i["tehtavat"], i["rooli"]) for i in h2["items"]]
          == [("Revontulten yö", ["Director"], None), ("Vanha elokuva", ["Writer"], None)], h2)
    st, h3, _ = a.api("GET", f"/api/people/{p3}")
    check("ilman kuvaa", st == 200 and h3["image"] is None and nimet(h3["items"]) == ["Aikuisten elokuva"], h3)

    print("H3. Lapsiprofiili")
    st, child, _ = a.api("POST", "/api/profiles", {"name": "Lapsi Henkilöt", "kind": "child", "maxRating": "7",
                                                    "allowedLibraries": [lib["Elokuvat"], lib["Sarjat"]], "avatarColor": "#4caf50"}, csrf=acsrf)
    c = Browser()
    c.login()
    _, cme, _ = c.api("GET", "/api/me")
    c.api("POST", "/api/session/profile", {"profileId": child["id"]}, csrf=cme["csrf"])
    st, hc, _ = c.api("GET", f"/api/people/{p1}")
    check("lapsi näkee vain sallitut", st == 200 and nimet(hc["items"]) == ["Revontulten yö", "Tunturin tarinat"], (st, hc and nimet(hc["items"])))
    st, hc3, _ = c.api("GET", f"/api/people/{p3}")
    check("aikuisnäyttelijä: ei nimikkeitä lapselle", st == 200 and hc3["items"] == [], (st, hc3))

    print("H4. Haku")
    st, r, _ = a.api("GET", "/api/search?q=testi")
    check("ylläpitäjä löytää molemmat", st == 200 and sorted(p["name"] for p in r["people"]) == ["Testi Näyttelijä", "Testi Ohjaaja"]
          and next(p for p in r["people"] if p["id"] == p1)["image"] == f"/img/{p1}/Primary?tag=pp", r.get("people"))
    st, r, _ = c.api("GET", "/api/search?q=n%C3%A4yttelij%C3%A4")
    check("lapsi: ei henkilöä, jolla vain K-18-nimikkeitä", st == 200 and [p["name"] for p in r["people"]] == ["Testi Näyttelijä"], r.get("people"))
    st, r, _ = a.api("GET", "/api/search?q=aikuisn%C3%A4yttelij%C3%A4")
    check("ylläpitäjä löytää aikuisnäyttelijän", st == 200 and [p["name"] for p in r["people"]] == ["Aikuisnäyttelijä"], r.get("people"))

    print("H5. Virheet")
    st1, _, _ = a.api("GET", f"/api/people/{m1}")
    st2, _, _ = a.api("GET", f"/api/people/{gid('eiole')}")
    st3, _, _ = a.api("GET", "/api/people/ei-tunniste")
    check("elokuva 404, tuntematon 404, virheellinen 400", (st1, st2, st3) == (404, 404, 400), (st1, st2, st3))

    print("S1. Suodattimien vaihtoehdot")
    st, f, _ = a.api("GET", f"/api/suodattimet?parentId={lib['Elokuvat']}&type=movie")
    check("vuodet, vuosikymmenet, ikärajat, lajityypit, studiot", st == 200 and f["years"] == [2024, 2021, 2010, 1999] and f["decades"] == [2020, 2010, 1990]
          and f["ratings"] == ["S", "7", "12", "16", "18"] and "Draama" in f["genres"] and "Komedia" in f["genres"]
          and [s["name"] for s in f["studios"]] == ["Testistudio", "Toinen studio"], f)
    st, fc, _ = c.api("GET", f"/api/suodattimet?parentId={lib['Elokuvat']}&type=movie")
    check("lapsen vaihtoehdot omasta näkymästä", st == 200 and fc["years"] == [2024], fc)
    st, fs, _ = a.api("GET", f"/api/suodattimet?parentId={lib['Sarjat']}&type=series")
    check("sarjojen kanavat", st == 200 and [s["name"] for s in fs["studios"]] == ["Yle"], fs)

    print("S2. Suodattimet")
    jf_ctl("/_test/patch", {"id": m2, "fields": {"Width": 1920}})
    tapaukset = [
        ("vuosikymmen=2020", ["Luokittelematon dokumentti", "Revontulten yö"], {"years": ",".join(str(y) for y in range(2020, 2030))}),
        ("vuosi=1999", ["Vanha elokuva"], {"years": "1999"}),
        ("ikaraja=7", ["Revontulten yö"], {"maxOfficialRating": "FI-K-7"}),
        ("laatu=hd", ["Vanha elokuva"], {"isHd": "true"}),
        ("laatu=4k", [], {"is4K": "true"}),
        ("tekstitys=fin", ["Aikuisten elokuva", "Luokittelematon dokumentti", "Revontulten yö"], {"subtitleLanguages": "fin"}),
        ("aani=eng", ["Aikuisten elokuva", "Luokittelematon dokumentti", "Revontulten yö"], {"audioLanguages": "eng"}),
        (f"studio={gid('st2')}", ["Vanha elokuva"], {"studioIds": gid("st2")}),
        ("genre=Draama%7CKomedia", ["Revontulten yö", "Vanha elokuva"], {"genres": "Draama|Komedia"}),
    ]
    for qs, odotus, parametrit in tapaukset:
        st, r, _ = a.api("GET", f"/api/items?parentId={lib['Elokuvat']}&type=movie&{qs}")
        viimeisin = jf_kyselyt()[-1]
        check(f"{qs}: tulos ja Jellyfinin parametrit", st == 200 and nimet(r["items"]) == odotus
              and all(viimeisin.get(k) == v for k, v in parametrit.items()), (st, r and nimet(r["items"]), {k: viimeisin.get(k) for k in parametrit}))
    st, r, _ = a.api("GET", f"/api/items?parentId={lib['Elokuvat']}&type=movie&vuosikymmen=2020&ikaraja=7&tekstitys=fin")
    check("suodattimet yhdessä", st == 200 and nimet(r["items"]) == ["Revontulten yö"], r and nimet(r["items"]))

    print("S3. Virheelliset suodattimet")
    huonot = ["ikaraja=13", "laatu=8k", "tekstitys=suomi", "aani=f1n", "vuosi=1500", "vuosikymmen=1995", "studio=xyz",
              "genre=" + "%7C".join(f"g{i}" for i in range(11))]
    sts = [a.api("GET", f"/api/items?parentId={lib['Elokuvat']}&type=movie&{h}")[0] for h in huonot]
    check("400 kaikille", sts == [400] * len(huonot), list(zip(huonot, sts)))

    print("K1. Kokoelmat")
    st, k0, _ = a.api("GET", "/api/kokoelmat")
    check("ei kokoelmia ennen TMDb-kokoelmia", st == 200 and k0["kokoelmat"] == [], k0)
    jf_ctl("/_test/collection", {"ids": [m1, m2], "collection": "4242"})
    jf_ctl("/_test/collection", {"ids": [m3, m4], "collection": "777"})
    ennen = ydin_log_count("kokoelmien tiedot haettu")
    subprocess.run(["sh", os.path.join(HERE, "kaynnista.sh"), "vain-ydin"], check=True, capture_output=True)
    end = time.time() + 40
    while ydin_log_count("kokoelmien tiedot haettu") <= ennen and time.time() < end:
        time.sleep(0.5)
    check("nimet haettu taustalla", ydin_log_count("kokoelmien tiedot haettu") > ennen)
    st, k, _ = a.api("GET", "/api/kokoelmat")
    kortit = {x["id"]: x for x in (k or {}).get("kokoelmat", [])}
    check("ylläpitäjä: kaksi kokoelmaa; TMDb-nimi tai (Seerr 500) ensimmäinen elokuva", st == 200 and set(kortit) == {"4242", "777"}
          and kortit["4242"]["name"] == "Testikokoelma 4242" and kortit["777"]["name"] == "Aikuisten elokuva"
          and kortit["4242"]["count"] == 2 and kortit["4242"]["years"] == "1999–2024" and kortit["4242"]["poster"] == "/img/tmdb/kok1.jpg?tag=t", k)
    time.sleep(12)
    kutsut = seerr_state().get("collection_calls", {})
    check("puuttuvaa kokoelmaa ei kysytä Seerriltä uudelleen (1.2.1)", kutsut.get("777") == 1 and kutsut.get("4242") == 1, kutsut)
    st, kd, _ = a.api("GET", "/api/kokoelmat/4242")
    check("kokoelman sivu: vanhin ensin, kuvaus, tausta", st == 200 and [i["name"] for i in kd["items"]] == ["Vanha elokuva", "Revontulten yö"]
          and kd["overview"] == "Kokoelman kuvaus." and kd["backdrop"] == "/img/tmdb/koktausta.jpg?tag=t", kd)
    c2 = Browser()
    c2.login()
    _, c2me, _ = c2.api("GET", "/api/me")
    c2.api("POST", "/api/session/profile", {"profileId": child["id"]}, csrf=c2me["csrf"])
    st, kc, _ = c2.api("GET", "/api/kokoelmat")
    check("lapsi: ei kokoelmaa, jossa alle kaksi sille näkyvää", st == 200 and kc["kokoelmat"] == [], kc)
    st, _, _ = c2.api("GET", "/api/kokoelmat/4242")
    st2, _, _ = a.api("GET", "/api/kokoelmat/abc")
    st3, _, _ = a.api("GET", "/api/kokoelmat/123")
    check("lapsi 404, virheellinen 400, tuntematon 404", (st, st2, st3) == (404, 400, 404), (st, st2, st3))

    print()
    if FAILS:
        print(f"EPÄONNISTUI: {len(FAILS)}")
        for x in FAILS:
            print("  -", x)
        sys.exit(1)
    print("Henkilöt, suodattimet ja kokoelmat: kaikki läpi.")


if __name__ == "__main__":
    main()
