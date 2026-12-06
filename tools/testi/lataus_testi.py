#!/usr/bin/env python3
"""Lataa tiedostona (beta.50, päätös 8.11.2026) rajapinnassa ja striimiproxyssä.

  L1. Aikuinen: GET /api/items/{id}/lataus → allekirjoitettu osoite, tiedostonimi (nimi + vuosi + pääte), koko;
      polkua ei palauteta
  L2. Osoite lataa alkuperäisen tiedoston: 200, Content-Disposition: attachment (ASCII-varanimi + UTF-8-nimi),
      ei välimuistia; `lataus`-parametri ei mene Jellyfinille; Range-pyyntö 206 ja liite säilyy
  L3. Tavallinen toisto ei muutu: osoite ilman `lataus`-parametria ei lisää liitettä
  L4. Oikeudet: lapsiprofiili 403 (myös sallitulle elokuvalle), ilman istuntoa 401, virheellinen tunniste 400,
      virheellinen versio 400, olematon versio 404, kansio/sarja 400
Ajetaan puhtaalla kannalla testipinoa vasten: python3 tools/testi/lataus_testi.py
"""
import os
import sys
import time
import urllib.parse

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import CORE, FAILS, check, request, ydin_log_count  # noqa: E402
from omat_testi import login  # noqa: E402

TOINEN = "fedcba9876543210fedcba9876543210"


def main():
    # Kirjastot syntyvät Jellyfiniin käynnistyksen jälkeen: odotetaan, ettei lista ole vielä tyhjä (6.12.2026).
    end = time.time() + 30
    while ydin_log_count("Jellyfin valmiina") < 1 and time.time() < end:
        time.sleep(0.3)
    a, me = login("testi-sub-lataus", "Lataus Testi", ["role-admin"])
    ac = me["csrf"]
    import time
    by_name = {}
    for _ in range(30):  # profiilin Jellyfin-käyttäjän kirjasto-oikeudet voivat valmistua hetken kirjautumisen jälkeen
        _, items, _ = a.api("GET", "/api/items?type=movie&limit=50")
        by_name = {i["name"]: i["id"] for i in (items or {}).get("items", [])}
        if "Revontulten yö" in by_name:
            break
        time.sleep(0.5)
    if "Revontulten yö" not in by_name:
        print("  /api/items:", str(items)[:300])
    m1, m3 = by_name["Revontulten yö"], by_name["Aikuisten elokuva"]

    print("L1. Tiedot")
    s, js, _ = a.api("GET", f"/api/items/{m1}/lataus")
    check("200 ja osoite", s == 200 and js.get("url", "").startswith("/stream/v1."), (s, js))
    nimi = js.get("fileName", "")
    check("tiedostonimi: nimi ja pääte", nimi.startswith("Revontulten yö") and "." in nimi and "/" not in nimi, nimi)
    check("polkua ei palauteta", "Path" not in js and "/media" not in str(js), js)
    check("osoitteessa alkuperäinen tiedosto", f"videos/{m1}/stream?" in js["url"] and "static=true" in js["url"], js["url"])

    print("L2. Lataus")
    s, hd, raw = a.req("GET", js["url"])
    cd = hd.get("content-disposition", "")
    check("200 ja sisältöä", s == 200 and len(raw) > 1000, (s, len(raw)))
    check("Content-Disposition: attachment, ASCII-nimi ja UTF-8-nimi", cd.startswith("attachment;") and 'filename="' in cd and "filename*=UTF-8''" in cd, cd)
    check("UTF-8-nimi purkautuu tiedostonimeksi", urllib.parse.unquote(cd.split("filename*=UTF-8''", 1)[1]) == nimi, cd)
    check("ei välimuistia", "no-store" in hd.get("cache-control", ""), hd.get("cache-control"))
    s2, hd2, raw2 = a.req("GET", js["url"], headers={"Range": "bytes=0-99"})
    check("Range: 206 ja liite säilyy", s2 == 206 and len(raw2) == 100 and hd2.get("content-disposition", "").startswith("attachment;"), (s2, len(raw2), hd2.get("content-disposition")))

    print("L3. Tavallinen toisto")
    plain = js["url"].split("&lataus=")[0]
    s, hd, raw = a.req("GET", plain)
    check("ilman parametria ei liitettä", s == 200 and not hd.get("content-disposition", "").startswith("attachment"), (s, hd.get("content-disposition")))

    print("L4. Oikeudet ja virheet")
    s, _, _ = request(CORE, "GET", f"/api/items/{m1}/lataus")
    check("ilman istuntoa 401", s == 401, s)
    check("virheellinen tunniste 400", a.api("GET", "/api/items/abc/lataus")[0] == 400)
    check("virheellinen versio 400", a.api("GET", f"/api/items/{m1}/lataus?lahde=..%2F")[0] == 400)
    check("olematon versio 404", a.api("GET", f"/api/items/{m1}/lataus?lahde={TOINEN}")[0] == 404)
    s, js2, _ = a.api("GET", f"/api/items/{m1}/lataus?lahde={m1}")
    check("oma versio nimettynä 200", s == 200 and js2.get("fileName") == nimi, (s, js2))
    _, libs, _ = a.api("GET", "/api/libraries")
    lib = [x["id"] for x in libs.get("libraries", [])]
    s, lapsi, _ = a.api("POST", "/api/profiles", {"name": "Lapsi Lataus", "kind": "child", "maxRating": "7", "allowedLibraries": lib,
                                                  "avatarColor": "#4caf50"}, csrf=ac)
    assert s == 200, (s, lapsi)
    k, kme = login("testi-sub-lataus", "Lataus Testi", ["role-admin"])
    k.api("POST", "/api/session/profile", {"profileId": lapsi["id"]}, csrf=kme["csrf"])
    check("lapsi: sallittu elokuva 403", k.api("GET", f"/api/items/{m1}/lataus")[0] == 403)
    check("lapsi: K-18-elokuva 403", k.api("GET", f"/api/items/{m3}/lataus")[0] == 403)
    _, ser, _ = a.api("GET", "/api/items?type=series&limit=5")
    if ser.get("items"):
        check("sarja (ei tiedostoa) 400", a.api("GET", f"/api/items/{ser['items'][0]['id']}/lataus")[0] == 400)

    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: {FAILS}")
        sys.exit(1)
    print("Kaikki lataustestit läpi.")


if __name__ == "__main__":
    main()
