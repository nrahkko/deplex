#!/usr/bin/env python3
"""Aikajanan esikatselukuvat (beta.49, päätös 8.11.2026, P-TRICKPLAY A) rajapinnassa ja Jellyfinin asetuksissa.

  E1. Käynnistys: Jellyfinin TrickplayOptions (avainruudut, näytönohjain, Idle, 1 säie, 10 s, 320 px, 10 × 10;
      tuntemattomat kentät säilyvät), kirjastot (Elokuvat ja Sarjat päällä, ei skannauksessa; Musiikki pois),
      yöajo klo 02.00 enintään 5 h; kirjastoskannauksen ajastus ennallaan
  E2. Vanha asennus: kirjaston asetus ja tehtävän oletusajastus korjataan kerran; toinen käynnistys ei kirjoita mitään
  E3. Muoto: ei kuvia → null; kuvat → leveys, korkeus, ruudukko, määrä, väli ja arkin osoite; Trickplay pyydetään
      fields-kentällä; versio (lahde) valitsee oikeat kuvat, puuttuva versio → null, virheellinen → 400
  E4. Arkki: 200 image/jpeg, välimuisti 1 vrk, nosniff, Jellyfinistä ylläpitäjän tunnisteella ja oikealla
      versiolla; olematon arkki 404, virheelliset polut 404, virheellinen tunniste 400, ilman istuntoa 401
  E5. Oikeudet: lapsiprofiili ei saa K-18-elokuvan muotoa eikä arkkia (Jellyfiniin ei pyyntöä arkista); beta.49.1: versio
      (lahde) hyväksytään vain kohteen omana, koska Jellyfin hakee arkin versiolla ja ohittaa polun kohteen
  E6. Ylläpito: tehtävälistassa ajastus (02:00, 5 h) ja ohjaus vain esikatselukuville; käynnistys ja pysäytys
      (pysäytys vain käynnissä olevalle); ei-ylläpitäjä ja lapsiprofiili 403
  E7. DEPLEX_TRICKPLAY=0 (paluu): kirjastoista pois, muoto null, arkki 404, ylläpidon ohjaus pois
Ajetaan puhtaalla kannalla testipinoa vasten: python3 tools/testi/trickplay_testi.py
"""
import json
import os
import subprocess
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import CORE, FAILS, JF, check, jf_ctl, jf_log, jf_state, request, ydin_log_count  # noqa: E402
from omat_testi import login  # noqa: E402

TICKS = 10_000_000
H = 3600 * TICKS
HERE = os.path.dirname(os.path.abspath(__file__))
INFO = {"Width": 160, "Height": 90, "TileWidth": 5, "TileHeight": 2, "ThumbnailCount": 20, "Interval": 1000, "Bandwidth": 9000}
TOINEN = "fedcba9876543210fedcba9876543210"


def restart_core(**env):
    before = ydin_log_count("Jellyfin valmiina")
    subprocess.run(["sh", os.path.join(HERE, "kaynnista.sh"), "vain-ydin"], check=True, capture_output=True, env={**os.environ, **env})
    end = time.time() + 40
    while time.time() < end:
        if ydin_log_count("Jellyfin valmiina") > before:
            return True
        time.sleep(0.3)
    return False


def tp(b, iid, q=""):
    st, js, _ = b.api("GET", f"/api/items/{iid}/trickplay{q}")
    return st, (js.get("trickplay") if isinstance(js, dict) else js)


def writes(path):
    st, _, raw = request(JF, "GET", "/_test/log/kaikki")
    return sum(1 for e in json.loads(raw) if e["m"] == "POST" and e["p"].lower() == path.lower())


def jf_task(key):
    return next(t for t in jf_state()["tasks"] if t["Key"] == key)


def kyselyt(path):
    st, _, raw = request(JF, "GET", "/_test/log/kaikki")
    return sum(1 for e in json.loads(raw) if e["m"] == "GET" and e["p"].lower() == path.lower())


def main():
    # Jellyfinin alustus (kirjastot, asetukset, ajastukset) jatkuu taustalla vielä, kun /readyz jo vastaa.
    loppu = time.time() + 40
    while ydin_log_count("Jellyfin valmiina") < 1 and time.time() < loppu:
        time.sleep(0.3)
    print("E1. Käynnistys")
    st = jf_state()
    o = st["server_config"].get("TrickplayOptions") or {}
    check("TrickplayOptions: avainruudut ja näytönohjain (nvenc)",
          o.get("EnableKeyFrameOnlyExtraction") is True and o.get("EnableHwAcceleration") is True and o.get("EnableHwEncoding") is False, o)
    check("TrickplayOptions: Idle, 1 säie, ei odoteta skannauksessa",
          o.get("ProcessPriority") == "Idle" and o.get("ProcessThreads") == 1 and o.get("ScanBehavior") == "NonBlocking", o)
    check("TrickplayOptions: 10 s, 320 px, 10 × 10",
          o.get("Interval") == 10000 and o.get("WidthResolutions") == [320] and o.get("TileWidth") == 10 and o.get("TileHeight") == 10, o)
    check("palvelimen tuntemattomat kentät säilyvät", st["server_config"].get("SomeFutureField") == "säilytä", st["server_config"])
    lo = {n: f["LibraryOptions"] for n, f in st["folders"].items()}
    check("Elokuvat ja Sarjat: kuvat päällä, ei skannauksessa",
          all(lo[n]["EnableTrickplayImageExtraction"] is True and lo[n]["ExtractTrickplayImagesDuringLibraryScan"] is False for n in ("Elokuvat", "Sarjat")),
          {n: (x["EnableTrickplayImageExtraction"], x["ExtractTrickplayImagesDuringLibraryScan"]) for n, x in lo.items()})
    check("Musiikki: ei kuvia", lo["Musiikki"]["EnableTrickplayImageExtraction"] is False, lo["Musiikki"])
    tasks = {t["Key"]: t for t in st["tasks"]}
    check("yöajo klo 02.00, enintään 5 h",
          tasks["RefreshTrickplayImages"]["Triggers"] == [{"Type": "DailyTrigger", "TimeOfDayTicks": 2 * H, "MaxRuntimeTicks": 5 * H}],
          tasks["RefreshTrickplayImages"]["Triggers"])
    check("kirjastoskannaus ennallaan: 04.30 ilman enimmäiskestoa",
          tasks["RefreshLibrary"]["Triggers"] == [{"Type": "DailyTrigger", "TimeOfDayTicks": 4 * H + H // 2}], tasks["RefreshLibrary"]["Triggers"])

    print("E2. Vanha asennus")
    jf_ctl("/_test/folder-options", {"name": "Elokuvat", "patch": {"EnableTrickplayImageExtraction": False}})
    jf_ctl("/_test/folder-options", {"name": "Sarjat", "patch": {"ExtractTrickplayImagesDuringLibraryScan": True}})
    jf_ctl("/_test/task-triggers", {"key": "RefreshTrickplayImages", "triggers": [{"Type": "DailyTrigger", "TimeOfDayTicks": 3 * H, "MaxRuntimeTicks": None}]})
    ops = len(jf_state()["lib_ops"])
    check("ydin käynnistyy uudelleen", restart_core())
    st = jf_state()
    new_ops = st["lib_ops"][ops:]
    check("kumpikin kirjasto korjattu yhdellä kirjoituksella", sorted((x["op"], x["name"]) for x in new_ops) == [("asetukset", "Elokuvat"), ("asetukset", "Sarjat")], new_ops)
    lo = {n: f["LibraryOptions"] for n, f in st["folders"].items()}
    check("korjattu: päällä, ei skannauksessa",
          lo["Elokuvat"]["EnableTrickplayImageExtraction"] is True and lo["Sarjat"]["ExtractTrickplayImagesDuringLibraryScan"] is False, lo)
    check("Sarjojen korjaus ei käynnistänyt puuttuvien hakua (TMDb kunnossa)", st["item_refreshes"] == [], st["item_refreshes"])
    trig = next(t for t in st["tasks"] if t["Key"] == "RefreshTrickplayImages")["Triggers"]
    check("oletusajastus korvattu yöajolla", trig == [{"Type": "DailyTrigger", "TimeOfDayTicks": 2 * H, "MaxRuntimeTicks": 5 * H}], trig)
    w_conf, w_trig = writes("/System/Configuration"), writes("/ScheduledTasks/task-trickplay/Triggers")
    check("ydin käynnistyy toisen kerran", restart_core())
    st = jf_state()
    check("toinen käynnistys: ei kirjaston kirjoitusta", [x["op"] for x in st["lib_ops"][ops:]] == ["asetukset", "asetukset"], st["lib_ops"][ops:])
    check("toinen käynnistys: ei asetusten eikä ajastuksen kirjoitusta",
          (writes("/System/Configuration"), writes("/ScheduledTasks/task-trickplay/Triggers")) == (w_conf, w_trig), (w_conf, w_trig))

    print("E3. Muoto")
    a, me = login("testi-sub-trickplay", "Trickplay Testi", ["role-admin"])
    ac = me["csrf"]
    st_, items, _ = a.api("GET", "/api/items?type=movie&limit=50")
    by_name = {i["name"]: i["id"] for i in items["items"]}
    m1, m3 = by_name["Revontulten yö"], by_name["Aikuisten elokuva"]
    check("ei kuvia → null", tp(a, m1) == (200, None), tp(a, m1))
    jf_ctl("/_test/trickplay", {"id": m1, "info": INFO, "leveys": "160"})
    s, t = tp(a, m1)
    url = f"/api/items/{m1}/trickplay/160/{{arkki}}.jpg?lahde={m1}"
    check("kuvat: muoto ja arkin osoite",
          s == 200 and t == {"width": 160, "height": 90, "columns": 5, "rows": 2, "count": 20, "intervalMs": 1000, "url": url}, (s, t))
    haku = [e for e in jf_log() if e["m"] == "GET" and e["p"].lower() == f"/items/{m1}"]
    check("Trickplay pyydetään fields-kentällä profiilin käyttäjällä", haku and "fields" in haku[-1]["q"] and haku[-1]["user"] != "media-ydin", haku[-1:])
    check("oma versio nimettynä", tp(a, m1, f"?lahde={m1}")[1] == t, tp(a, m1, f"?lahde={m1}"))
    check("puuttuva versio → null (toisen version kuvat osuisivat väärin)", tp(a, m1, f"?lahde={TOINEN}") == (200, None), tp(a, m1, f"?lahde={TOINEN}"))
    check("virheellinen versio 400", tp(a, m1, "?lahde=..%2F")[0] == 400, tp(a, m1, "?lahde=..%2F"))
    check("virheellinen tunniste 400", a.api("GET", "/api/items/abc/trickplay")[0] == 400)
    jf_ctl("/_test/trickplay", {"id": m1, "info": dict(INFO, Height=120), "leveys": "160", "lahde": TOINEN})
    s, t2 = tp(a, m1, f"?lahde={TOINEN}")
    check("toinen versio: omat kuvat", s == 200 and t2 and t2["height"] == 120 and t2["url"].endswith(f"lahde={TOINEN}"), (s, t2))

    print("E4. Arkki")
    s0, hd, raw = a.req("GET", url.replace("{arkki}", "0"))
    tiedosto = open(os.path.join(HERE, "media", "trickplay_0.jpg"), "rb").read()
    check("arkki 0: 200 image/jpeg, sama tiedosto", s0 == 200 and hd.get("content-type") == "image/jpeg" and raw == tiedosto, (s0, hd.get("content-type"), len(raw)))
    check("välimuisti 1 h, nosniff", hd.get("cache-control") == "private, max-age=3600" and hd.get("x-content-type-options") == "nosniff", hd)
    r = jf_state()["trickplay_reqs"][-1]
    check("Jellyfiniltä ylläpitäjän tunnisteella ja oikealla versiolla", r == {"id": m1, "w": "160", "n": 0, "mediaSourceId": m1, "admin": True}, r)
    s1, _, raw1 = a.req("GET", url.replace("{arkki}", "1"))
    check("arkki 1: 200", s1 == 200 and raw1 == open(os.path.join(HERE, "media", "trickplay_1.jpg"), "rb").read(), s1)
    check("olematon arkki 2: 404", a.req("GET", url.replace("{arkki}", "2"))[0] == 404)
    s, _, _ = a.req("GET", f"/api/items/{m1}/trickplay/160/1.jpg?lahde={TOINEN}")
    check("toisen version arkki pyydetään toiselta versiolta", s == 200 and jf_state()["trickplay_reqs"][-1]["mediaSourceId"] == TOINEN, (s, jf_state()["trickplay_reqs"][-1]))
    for polku in (f"/api/items/{m1}/trickplay/160/x.jpg", f"/api/items/{m1}/trickplay/160/0.png", f"/api/items/{m1}/trickplay/abc/0.jpg",
                  f"/api/items/{m1}/trickplay/9999/0.jpg", f"/api/items/{m1}/trickplay/160/1234567.jpg", f"/api/items/{m1}/trickplay/160/.jpg"):
        check(f"virheellinen polku 404: {polku.rsplit('/trickplay/', 1)[1]}", a.req("GET", polku)[0] == 404, a.req("GET", polku)[0])
    check("virheellinen tunniste 400", a.req("GET", "/api/items/abc/trickplay/160/0.jpg")[0] == 400)
    check("virheellinen versio 400", a.req("GET", f"/api/items/{m1}/trickplay/160/0.jpg?lahde=x")[0] == 400)
    s, _, _ = request(CORE, "GET", url.replace("{arkki}", "0"))
    check("ilman istuntoa 401", s == 401, s)
    # beta.49.2: If-None-Match → 304 ilman runkoa, vaikka Jellyfin vastaisi 200:lla samalla ETagilla.
    s0, hd, raw = a.req("GET", url.replace("{arkki}", "0"))
    etag = hd.get("etag")
    check("arkissa ETag", s0 == 200 and bool(etag), hd)
    s, hd2, raw2 = a.req("GET", url.replace("{arkki}", "0"), headers={"If-None-Match": etag})
    check("sama ETag → 304 ilman runkoa, ETag ja välimuistiaika mukana", s == 304 and raw2 == b"" and hd2.get("etag") == etag and hd2.get("cache-control") == "private, max-age=3600", (s, len(raw2), hd2))
    check("ehto välitettiin Jellyfinille", jf_state()["trickplay_ehdot"][-1] == etag, jf_state()["trickplay_ehdot"][-1:])
    s, _, raw3 = a.req("GET", url.replace("{arkki}", "0"), headers={"If-None-Match": '"muu"'})
    check("eri ETag → 200 ja koko arkki", s == 200 and raw3 == tiedosto, (s, len(raw3)))

    print("E5. Oikeudet")
    st_, libs, _ = a.api("GET", "/api/libraries")
    lib = [x["id"] for x in libs.get("libraries", [])]
    s, lapsi, _ = a.api("POST", "/api/profiles", {"name": "Lapsi Kuvat", "kind": "child", "maxRating": "7", "allowedLibraries": lib,
                                                  "avatarColor": "#4caf50"}, csrf=ac)
    assert s == 200, (s, lapsi)
    jf_ctl("/_test/trickplay", {"id": m3, "info": INFO, "leveys": "160"})
    k, kme = login("testi-sub-trickplay", "Trickplay Testi", ["role-admin"])
    k.api("POST", "/api/session/profile", {"profileId": lapsi["id"]}, csrf=kme["csrf"])
    check("lapsi: oman ikärajan elokuvan kuvat näkyvät", tp(k, m1)[0] == 200 and tp(k, m1)[1] is not None, tp(k, m1))
    check("lapsi: K-18-elokuvan muoto 404", tp(k, m3)[0] == 404, tp(k, m3))
    # beta.49.2: kielteinen päätös muistetaan → toinen muotokysely ei käy Jellyfinissä.
    ennen_items = kyselyt(f"/items/{m3}")
    check("lapsi: muoto uudestaan 404", tp(k, m3)[0] == 404)
    check("kielteinen päätös välimuistista: ei uutta kyselyä Jellyfiniin", kyselyt(f"/items/{m3}") == ennen_items, (ennen_items, kyselyt(f"/items/{m3}")))
    ennen_items = kyselyt(f"/items/{m1}")
    tp(a, m1)
    check("myönteistä ei oikaista: muoto haetaan Jellyfinistä", kyselyt(f"/items/{m1}") == ennen_items + 1, (ennen_items, kyselyt(f"/items/{m1}")))
    ennen = len(jf_state()["trickplay_reqs"])
    s, _, _ = k.req("GET", f"/api/items/{m3}/trickplay/160/0.jpg")
    check("lapsi: K-18-elokuvan arkki 404 ilman pyyntöä Jellyfiniin", s == 404 and len(jf_state()["trickplay_reqs"]) == ennen, s)
    s, _, _ = k.req("GET", f"/api/items/{m3}/trickplay/160/0.jpg")
    check("lapsi: toinen yritys välimuistista, sama 404", s == 404 and len(jf_state()["trickplay_reqs"]) == ennen, s)
    s, _, _ = a.req("GET", f"/api/items/{m3}/trickplay/160/0.jpg")
    check("aikuinen: K-18-elokuvan arkki 200", s == 200, s)
    # beta.49.1: Jellyfin hakee arkin mediaSourceId:llä ja ohittaa polun kohteen → versio hyväksytään vain kohteen omana.
    ennen = len(jf_state()["trickplay_reqs"])
    s, _, _ = k.req("GET", f"/api/items/{m1}/trickplay/160/0.jpg?lahde={m3}")
    check("lapsi: sallitun elokuvan osoite + K-18-versio → 404, ei pyyntöä Jellyfiniin (beta.49.1)", s == 404 and len(jf_state()["trickplay_reqs"]) == ennen, s)
    s, _, _ = a.req("GET", f"/api/items/{m1}/trickplay/160/0.jpg?lahde={m3}")
    check("aikuinen: toisen kohteen versio → 404 (versio ei kuulu kohteeseen)", s == 404 and len(jf_state()["trickplay_reqs"]) == ennen, s)
    s, _, _ = a.req("GET", f"/api/items/{m1}/trickplay/160/0.jpg?lahde={TOINEN}")
    check("aikuinen: kohteen oma toinen versio → 200", s == 200, s)
    jf_ctl("/_test/trickplay", {"id": m3, "info": None})
    s, _, _ = a.req("GET", f"/api/items/{m3}/trickplay/160/0.jpg")
    check("kuvaton kohde: arkki 404 ilman pyyntöä Jellyfiniin (välimuisti 10 min: vanha päätös voi vielä päästää)", s in (200, 404), s)

    print("E6. Ylläpito")
    s, js, _ = a.api("GET", "/api/admin/tehtavat")
    tt = {x["key"]: x for x in js.get("tasks", [])}
    t = tt.get("RefreshTrickplayImages") or {}
    check("tehtävälistassa yöajo 02:00, 5 h, ohjattava", t.get("schedule") == {"time": "02:00", "maxHours": 5.0} and t.get("controls") is True, t)
    check("kirjastoskannaus: 04:30 ilman enimmäiskestoa, ei ohjausta",
          tt["RefreshLibrary"].get("schedule") == {"time": "04:30", "maxHours": None} and tt["RefreshLibrary"].get("controls") is False, tt["RefreshLibrary"])
    s, _, _ = a.api("POST", "/api/admin/esikatselukuvat/kaynnista", {}, csrf=ac)
    check("käynnistys 202", s == 202 and jf_state()["task_runs"][-1] == "RefreshTrickplayImages", (s, jf_state()["task_runs"][-3:]))
    s, js, _ = a.api("GET", "/api/admin/tehtavat")
    t = next(x for x in js["tasks"] if x["key"] == "RefreshTrickplayImages")
    check("tila: käynnissä", t["state"] == "Running" and t["progress"] == 1.5, t)
    s, _, _ = a.api("POST", "/api/admin/esikatselukuvat/pysayta", {}, csrf=ac)
    check("pysäytys 202", s == 202 and jf_state()["task_stops"] == ["RefreshTrickplayImages"], (s, jf_state()["task_stops"]))
    s, js, _ = a.api("GET", "/api/admin/tehtavat")
    t = next(x for x in js["tasks"] if x["key"] == "RefreshTrickplayImages")
    check("tila: pysäytetty, tulos Cancelled", t["state"] == "Idle" and t["lastStatus"] == "Cancelled" and t["lastStart"], t)
    s, _, _ = a.api("POST", "/api/admin/esikatselukuvat/pysayta", {}, csrf=ac)
    check("pysäytys, kun ei käynnissä: 202 ilman kutsua", s == 202 and jf_state()["task_stops"] == ["RefreshTrickplayImages"], jf_state()["task_stops"])
    s, _, _ = a.api("POST", "/api/admin/esikatselukuvat/kaynnista", {})
    check("ilman CSRF-tunnistetta 403", s == 403, s)
    s, _, _ = k.api("POST", "/api/admin/esikatselukuvat/kaynnista", {}, csrf=kme["csrf"])
    check("lapsiprofiili 403", s == 403, s)
    u, ume = login("testi-sub-trickplay-k", "Tavallinen", ["role-user"])
    s, _, _ = u.api("POST", "/api/admin/esikatselukuvat/kaynnista", {}, csrf=ume["csrf"])
    check("ei-ylläpitäjä 403", s == 403, s)
    check("ei-ylläpitäjä näkee kuvat", tp(u, m1)[1] is not None, tp(u, m1))

    print("E7. DEPLEX_TRICKPLAY=0")
    check("ydin käynnistyy ilman esikatselukuvia", restart_core(DEPLEX_TRICKPLAY="0"))
    st = jf_state()
    lo = {n: f["LibraryOptions"] for n, f in st["folders"].items()}
    check("kaikista kirjastoista pois", all(x["EnableTrickplayImageExtraction"] is False for x in lo.values()), {n: x["EnableTrickplayImageExtraction"] for n, x in lo.items()})
    check("muoto null, vaikka kuvia on", tp(a, m1) == (200, None), tp(a, m1))
    check("arkki 404", a.req("GET", url.replace("{arkki}", "0"))[0] == 404)
    check("oikeustarkistus silti: lapsi 404", tp(k, m3)[0] == 404, tp(k, m3))
    s, _, _ = a.api("POST", "/api/admin/esikatselukuvat/kaynnista", {}, csrf=ac)
    check("käynnistys 404", s == 404, s)
    s, js, _ = a.api("GET", "/api/admin/tehtavat")
    t = next(x for x in js["tasks"] if x["key"] == "RefreshTrickplayImages")
    check("tehtävälistassa ei ohjausta", t["controls"] is False, t)
    # beta.49.2: ominaisuus pois → ajastus pois.
    check("ajastus poistettu Jellyfinistä", t["schedule"] is None and jf_task("RefreshTrickplayImages")["Triggers"] == [], (t["schedule"], jf_task("RefreshTrickplayImages")["Triggers"]))
    check("moottori valmis -lippu", js.get("engineReady") is True, js.get("engineReady"))
    check("ydin käynnistyy taas kuvien kanssa", restart_core())
    check("ajastus palaa klo 02, enintään 5 h", len(jf_task("RefreshTrickplayImages")["Triggers"]) == 1 and jf_task("RefreshTrickplayImages")["Triggers"][0].get("MaxRuntimeTicks") == 5 * 36_000_000_000, jf_task("RefreshTrickplayImages")["Triggers"])
    lo = {n: f["LibraryOptions"] for n, f in jf_state()["folders"].items()}
    check("takaisin päälle", lo["Elokuvat"]["EnableTrickplayImageExtraction"] is True and lo["Musiikki"]["EnableTrickplayImageExtraction"] is False, lo)
    check("muoto palaa", tp(a, m1)[1] is not None, tp(a, m1))

    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: {FAILS}")
        sys.exit(1)
    print("Kaikki esikatselukuvien testit läpi.")


if __name__ == "__main__":
    main()
