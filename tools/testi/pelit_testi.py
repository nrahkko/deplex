#!/usr/bin/env python3
"""Pelivirta (beta.44, päätös 7.11.2026: P-PELI1 A, P-PELI2 kyllä / ei / iän mukaan) testi-RomM:ää vasten.

  G1. RomM hidas (4 s): etusivu valmistuu alle 3,5 s:ssa ilman pelirivejä, syy `error`
  G2. Pääprofiili: oletuksessa rivit Uusimmat pelit ja Suosikkipelit kirjastojen jälkeen; järjestys, linkki, kansikuva;
      tiedostoton peli pois; RomM:lle avain Bearerina
  G3. Kansikuva: 200 image/png; tuntematon peli 404; ilman istuntoa 401
  G4. Lapsiprofiili (oletus iän mukaan, ikäraja 7): vain luokitellut ≤ 7 v; M/T/luokittelematon pois; kansikuva 404 kielletylle
  G5. Lapsen tila `no`: ei pelirivejä, valikoimassa ei pelejä, pelirivin tallennus 400; tila `yes`: kaikki pelit
  G6. Ilman RomM:ää (TESTI_ILMAN_ROMM=1): ei pelirivejä, valikoimassa ei pelejä, kansikuva 404
Ajetaan puhtaalla kannalla testipinoa vasten: python3 tools/testi/pelit_testi.py
"""
import json
import os
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import CORE, FAILS, check, request  # noqa: E402
from omat_testi import login  # noqa: E402
from peruutus_testi import core  # noqa: E402

ROMM = ("127.0.0.1", 9950)


def romm(body):
    request(ROMM, "POST", "/_test/romm", {"Content-Type": "application/json"}, body)


def romm_log():
    _, _, raw = request(ROMM, "GET", "/_test/romm/log")
    return json.loads(raw)["log"]


def pelirivit(b):
    st, home, _ = b.api("GET", "/api/home")
    assert st == 200, (st, home)
    return {r["list"]: r for r in home["rows"] if r["kind"] == "games"}, home


def nimet(rivi):
    return [i["name"] for i in rivi["items"]]


def main():
    print("G1. RomM hidas: etusivu ei odota")
    romm({"reset": True, "delay": 4})
    b, me = login("testi-sub-pelit", "Pelit Testi", ["role-admin"])
    csrf = me["csrf"]
    t0 = time.time()
    rivit, home = pelirivit(b)
    kesto = time.time() - t0
    check("etusivu alle 3,5 s ilman pelirivejä", kesto < 3.5 and not rivit, (round(kesto, 2), list(rivit)))
    syyt = [h for h in home.get("hidden", []) if h["row"].get("kind") == "games"]
    check("pelirivit merkitty syyllä error", len(syyt) == 2 and all(h["reason"] == "error" for h in syyt), syyt)
    romm({"delay": 0})

    print("G2. Pääprofiili")
    st, et, _ = b.api("GET", "/api/me/etusivu")
    kinds = [r["kind"] for r in et["rows"]]
    check("valikoimassa pelit", st == 200 and et["options"]["games"] is True, et.get("options"))
    check("oletuksessa pelirivit kirjastojen jälkeen", kinds[-2:] == ["games", "games"] and [r["list"] for r in et["rows"][-2:]] == ["latest", "favorites"], kinds)
    rivit, home = pelirivit(b)
    uus = nimet(rivit.get("latest", {"items": []}))
    check("uusimmat: uusin ensin, tiedostoton pois, luokittelematon mukana aikuiselle",
          uus[:3] == ["Kirby's Adventure", "Tuntematon peli", "Lemmings"] and "Poistunut peli" not in uus and len(uus) == 9, uus)
    suos = nimet(rivit.get("favorites", {"items": []}))
    check("suosikit: avaimen omistajan ♡, aakkosjärjestys", suos == ["Doom", "Lemmings", "Super Mario Bros.", "Tetris"], suos)
    eka = rivit["latest"]["items"][0]
    check("kortti: RomM-linkki, kansikuva ytimen kautta, alusta",
          eka["url"] == "http://127.0.0.1:9950/rom/109" and eka["image"] == "/pelikuva/109" and eka["platform"] == "Nintendo Entertainment System", eka)
    check("rivin otsikko ja Näytä kaikki", rivit["latest"]["title"] == "Uusimmat pelit" and rivit["latest"]["moreUrl"] == "http://127.0.0.1:9950", rivit["latest"])
    loki = [r for r in romm_log() if r["p"] == "/api/roms"]
    check("RomM:lle avain Bearerina, lista haetaan created_at-järjestyksessä", loki and all(r["avain"] for r in loki)
          and any(["order_by", "created_at"] in r["q"] for r in loki), loki[-2:])

    print("G3. Kansikuva")
    st, _, hd = b.api("GET", "/pelikuva/101")
    ct = dict((k.lower(), v) for k, v in hd).get("content-type") if isinstance(hd, list) else hd.get("content-type")
    check("kansikuva 200 image/png", st == 200 and ct == "image/png", (st, ct))
    st, _, _ = request(CORE, "GET", "/pelikuva/101")
    check("ilman istuntoa 401", st == 401, st)
    st, _, _ = b.api("GET", "/pelikuva/999")
    check("tuntematon peli 404", st == 404, st)

    print("G4. Lapsiprofiili (iän mukaan, ikäraja 7)")
    st, libs, _ = b.api("GET", "/api/libraries")
    lib = {l["name"]: l["id"] for l in libs["libraries"]}
    st, child, _ = b.api("POST", "/api/profiles", {"name": "Lapsi Pelit", "kind": "child", "maxRating": "7",
                                                   "allowedLibraries": [lib["Elokuvat"]], "avatarColor": "#4caf50"}, csrf=csrf)
    check("lapsiprofiili luotu, pelitila oletuksena age", st == 200 and child.get("games") == "age", (st, child))
    st, plist, _ = b.api("GET", "/api/profiles")
    check("profiililistassa lapsen pelitila", any(p.get("games") == "age" for p in plist["profiles"] if p["id"] == child["id"]), plist)
    c, me2 = login("testi-sub-pelit", "Pelit Testi", ["role-admin"])
    st, _, _ = c.api("POST", "/api/session/profile", {"profileId": child["id"]}, csrf=me2["csrf"])
    rivit, _ = pelirivit(c)
    uus = nimet(rivit.get("latest", {"items": []}))
    check("lapsi: vain ≤ 7 v luokitellut", uus == ["Kirby's Adventure", "Lemmings", "The Legend of Zelda: A Link to the Past", "Tetris", "Super Mario Bros."], uus)
    check("lapsi: suosikeista Doom pois", nimet(rivit.get("favorites", {"items": []})) == ["Lemmings", "Super Mario Bros.", "Tetris"], nimet(rivit.get("favorites", {"items": []})))
    st, _, _ = c.api("GET", "/pelikuva/104")
    check("lapsi: kielletyn pelin kansikuva 404", st == 404, st)
    st, _, _ = c.api("GET", "/pelikuva/101")
    check("lapsi: sallitun pelin kansikuva 200", st == 200, st)

    print("G5. Lapsen tila no ja yes")
    st, p2, _ = b.api("PATCH", f"/api/profiles/{child['id']}", {"name": "Lapsi Pelit", "maxRating": "7", "allowedLibraries": [lib["Elokuvat"]],
                                                            "games": "no"}, csrf=csrf)
    check("tila no tallentuu", st == 200 and p2.get("games") == "no", (st, p2))
    rivit, _ = pelirivit(c)
    check("no: ei pelirivejä", not rivit, list(rivit))
    st, et, _ = c.api("GET", "/api/me/etusivu")
    check("no: valikoimassa ei pelejä eikä oletuksessa pelirivejä", et["options"]["games"] is False and all(r["kind"] != "games" for r in et["rows"]), et["options"])
    rivilista = [r for r in et["rows"]] + [{"kind": "games", "list": "latest"}]
    st, js, _ = c.api("PUT", "/api/me/etusivu", {"rows": rivilista}, csrf=me2["csrf"])
    check("no: pelirivin tallennus 400", st == 400, (st, js))
    st, p2, _ = b.api("PATCH", f"/api/profiles/{child['id']}", {"name": "Lapsi Pelit", "maxRating": "7", "allowedLibraries": [lib["Elokuvat"]],
                                                            "games": "maybe"}, csrf=csrf)
    check("tuntematon tila 400", st == 400, st)
    st, p2, _ = b.api("PATCH", f"/api/profiles/{child['id']}", {"name": "Lapsi Pelit", "maxRating": "7", "allowedLibraries": [lib["Elokuvat"]],
                                                            "games": "yes"}, csrf=csrf)
    rivit, _ = pelirivit(c)
    check("yes: kaikki pelit (myös M ja luokittelematon)", len(rivit.get("latest", {"items": []})["items"]) == 9, nimet(rivit.get("latest", {"items": []})))
    st, p2, _ = b.api("PATCH", f"/api/profiles/{child['id']}", {"name": "Lapsi Pelit", "maxRating": "7", "allowedLibraries": [lib["Elokuvat"]]}, csrf=csrf)
    check("ilman games-kenttää tila ennallaan", st == 200 and p2.get("games") == "yes", p2)

    print("G6. Ilman RomM:ää")
    os.environ["TESTI_ILMAN_ROMM"] = "1"
    check("ydin käynnistyy ilman RomM:ää", core(os.environ.get("YDIN_BIN")))
    del os.environ["TESTI_ILMAN_ROMM"]
    time.sleep(1)
    rivit, _ = pelirivit(b)
    st, et, _ = b.api("GET", "/api/me/etusivu")
    check("ei pelirivejä eikä valikoimassa pelejä", not rivit and et["options"]["games"] is False and all(r["kind"] != "games" for r in et["rows"]), (list(rivit), et["options"]))
    st, _, _ = b.api("GET", "/pelikuva/101")
    check("kansikuva 404", st == 404, st)
    check("ydin takaisin RomM:n kanssa", core(os.environ.get("YDIN_BIN")))

    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: " + "; ".join(FAILS))
        sys.exit(1)
    print("Pelivirta toimii.")


if __name__ == "__main__":
    main()
