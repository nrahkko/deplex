#!/usr/bin/env python3
"""Mainoskatkot ja muut segmentit (beta.46, päätös 7.11.2026, P-MAINOS A) rajapinnassa.

  M1. Tallenne + deplex-adbreaks-kontin .edl (avain = sha256(suhteellinen polku + "\\n" + koko)): katkot, alle 5 s
      pois, leikkaus kestoon, comskipin tyypit 0 ja 3, muut tyypit ja roskarivit pois
  M2. Ei tulosta / väärä koko avaimessa / tiedosto kansion ulkopuolella → tyhjä lista (ei virhettä)
  M3. Jellyfinin segmentit (Intro, Outro, Recap, Commercial; Preview pois); tallenteen omat katkot voittavat
      Jellyfinin mainossegmentit
  M4. Oikeudet: lapsiprofiili, jolta kohde on rajattu, saa saman vastauksen kuin kohteen sivulla; virheellinen tunniste 400
  M5. Soitinasetukset: oletus ask/ask, tallennus, virheellinen arvo 400, vanha asiakas ilman kenttiä säilyttää arvot
Ajetaan puhtaalla kannalla testipinoa vasten: python3 tools/testi/segmentit_testi.py
"""
import hashlib
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import FAILS, JF, check, request  # noqa: E402
from omat_testi import login  # noqa: E402

KANSIO = os.environ.get("DEPLEX_MAINOKSET") or os.path.join(os.environ.get("LOKI", "/tmp/media-testi"), "mainokset")
KOKO = 200_000  # testi-Jellyfinin FILE_SIZE


def avain(rel, koko):
    return hashlib.sha256(f"{rel}\n{koko}".encode()).hexdigest()[:32]


def jf(path, body):
    st, _, _ = request(JF, "POST", path, {"Content-Type": "application/json"}, body)
    assert st == 200, (path, st)


def tallenne(nimi):
    import json
    rel = f"Other/{nimi}/{nimi} 2026_11_07_21_00_00.ts"
    st, _, raw = request(JF, "POST", "/_test/livetv/recording", {"Content-Type": "application/json"},
                         {"name": nimi, "path": f"/tallenteet/{rel}"})
    assert st == 200, st
    return json.loads(raw)["Id"], rel


def segmentit(b, iid):
    st, js, _ = b.api("GET", f"/api/items/{iid}/segmentit")
    return st, (js.get("segments") if isinstance(js, dict) else js)


def main():
    os.makedirs(KANSIO, exist_ok=True)
    print("M1. Tallenteen mainoskatkot")
    b, me = login("testi-sub-segmentit", "Segmentit Testi", ["role-admin"])
    csrf = me["csrf"]
    rid, rel = tallenne("Mainoselokuva")
    with open(os.path.join(KANSIO, avain(rel, KOKO) + ".edl"), "w") as f:
        f.write("2.00\t9.50\t3\n10.0 11.5 3\n12 30 0\n6 8 1\nroskaa\n")
    st, s = segmentit(b, rid)
    check("katkot .edl:stä: alle 5 s pois, leikattu kestoon (20 s), tyyppi 1 pois",
          st == 200 and s == [{"kind": "mainos", "start": 2.0, "end": 9.5}, {"kind": "mainos", "start": 12.0, "end": 20.0}], (st, s))

    print("M2. Ei tulosta")
    rid2, rel2 = tallenne("Ilman tulosta")
    check("ei .edl:ää → tyhjä", segmentit(b, rid2) == (200, []), segmentit(b, rid2))
    with open(os.path.join(KANSIO, avain(rel2, KOKO + 1) + ".edl"), "w") as f:
        f.write("2 9 3\n")
    check("väärä koko avaimessa (muuttunut tiedosto) → tyhjä", segmentit(b, rid2) == (200, []), segmentit(b, rid2))
    st, items, _ = b.api("GET", "/api/items?type=movie&limit=1")
    elokuva = items["items"][0]["id"]
    check("elokuva kirjastosta (ei tallennekansiossa) → tyhjä", segmentit(b, elokuva) == (200, []), segmentit(b, elokuva))

    print("M3. Jellyfinin segmentit")
    T = 10_000_000
    jf("/_test/segmentit", {"id": elokuva, "items": [
        {"Type": "Intro", "StartTicks": 0, "EndTicks": 6 * T}, {"Type": "Preview", "StartTicks": 0, "EndTicks": 3 * T},
        {"Type": "Outro", "StartTicks": 15 * T, "EndTicks": 20 * T}, {"Type": "Recap", "StartTicks": 7 * T, "EndTicks": 9 * T}]})
    st, s = segmentit(b, elokuva)
    check("alkutunnus, kertaus, lopputekstit; esikatselu pois",
          [x["kind"] for x in s] == ["alkutunnus", "kertaus", "lopputekstit"] and s[0] == {"kind": "alkutunnus", "start": 0.0, "end": 6.0}, s)
    jf("/_test/segmentit", {"id": rid, "items": [{"Type": "Commercial", "StartTicks": 3 * T, "EndTicks": 18 * T},
                                                 {"Type": "Intro", "StartTicks": 0, "EndTicks": 2 * T}]})
    st, s = segmentit(b, rid)
    check("tallenteen omat katkot voittavat Jellyfinin mainossegmentin, alkutunnus mukana",
          [x["kind"] for x in s] == ["alkutunnus", "mainos", "mainos"] and s[1]["start"] == 2.0, s)

    print("M4. Oikeudet")
    st, _ = segmentit(b, "zzz")
    check("virheellinen tunniste 400", st == 400, st)
    st, libs, _ = b.api("GET", "/api/libraries")
    musiikki = [l["id"] for l in libs["libraries"] if l.get("type") == "music"]
    st, child, _ = b.api("POST", "/api/profiles", {"name": "Lapsi Segmentit", "kind": "child", "maxRating": "7",
                                                   "allowedLibraries": musiikki, "avatarColor": "#4caf50"}, csrf=csrf)
    c, cme = login("testi-sub-segmentit", "Segmentit Testi", ["role-admin"])
    c.api("POST", "/api/session/profile", {"profileId": child["id"]}, csrf=cme["csrf"])
    st_item, _, _ = c.api("GET", f"/api/items/{elokuva}")
    st, s = segmentit(c, elokuva)
    check("rajattu kohde: sama tila kuin kohteen sivulla, ei segmenttejä", st == st_item and st != 200 and not s, (st, st_item, s))

    print("M5. Soitinasetukset")
    st, p, _ = b.api("GET", "/api/me/soitin")
    check("oletus ask/ask ja vaihtoehdot", p.get("skipAds") == "ask" and p.get("skipIntros") == "ask" and p["options"].get("skips") == ["ask", "skip", "off"], p)
    perus = {k: v for k, v in p.items() if k not in ("options", "subtitleSize")}
    st, p2, _ = b.api("PUT", "/api/me/soitin", {**perus, "skipAds": "skip", "skipIntros": "off"}, csrf=csrf)
    check("tallennus", st == 200 and (p2["skipAds"], p2["skipIntros"]) == ("skip", "off"), (st, p2))
    st, js, _ = b.api("PUT", "/api/me/soitin", {**perus, "skipAds": "maybe"}, csrf=csrf)
    check("virheellinen arvo 400", st == 400, (st, js))
    vanha = {k: v for k, v in perus.items() if k not in ("skipAds", "skipIntros")}
    st, p3, _ = b.api("PUT", "/api/me/soitin", {**vanha, "nextCountdown": 10}, csrf=csrf)
    check("vanha asiakas ilman kenttiä: arvot säilyvät", st == 200 and (p3["skipAds"], p3["skipIntros"], p3["nextCountdown"]) == ("skip", "off", 10), (st, p3))

    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: " + "; ".join(FAILS))
        sys.exit(1)
    print("Segmentit toimivat.")


if __name__ == "__main__":
    main()
