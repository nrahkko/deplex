#!/usr/bin/env python3
"""Live-tilanne (beta.69, päätös 1.12.2026): toistot, paikalla olevat käyttäjät ja datavirta. Vain määriä.

  L1. Rakenne: tilanne nyt, tunnin näytteet 10 s välein, tämän päivän kertymä
  L2. Raportit: alku (muunnos) → toistossa ja muunnettu, tauko → tauolla, loppu → ei näy
  L3. Paikalla: eri tilit ja laitteet (istunnot) viiden minuutin sisällä
  L4. Datavirta: striimin tavut kotiverkosta ja internetistä erikseen, tämän päivän kertymä tarkasti
  L5. Raportiton toisto (suora TV, ilman raportteja): striimin liikenne pitää toiston näkyvissä 20 s
  L6. Historia: 5 min ja tunnin koosteet minuuttiriveistä, päivärivit, huiput aikoineen, vuorokauden tunnit, jaksot
  L7. Oikeudet: kirjautumaton 401, tavallinen käyttäjä ja lapsiprofiili 403, tuntematon jakso 400
  L8. Ei tunnisteita: vastauksissa ei tilejä, istuntoja, kohteita, nimiä eikä osoitteita
  L9. Minuuttikooste tallentuu tietokantaan ja päiväriville (myös päivän käyttäjät)
  L10. Telkkariin (cast): ytimen raportit ja televisioon menevä striimi ovat yksi toisto, ei kaksi
Ajetaan puhtaaseen tietokantaan (aja_testit.sh). Näytteet otetaan 10 s välein, joten testi odottaa.
"""
import os
import re
import subprocess
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import CAST_CTL, CORE, FAILS, Browser, check, oidc_ctl, request, ydin_log_count  # noqa: E402

HOME_IP = "10.20.1.12"
NET_IP = "203.0.113.7"
UUID = re.compile(r"[0-9a-f]{8}-?[0-9a-f]{4}-?[0-9a-f]{4}-?[0-9a-f]{4}-?[0-9a-f]{12}", re.I)


def psql(sql):
    out = subprocess.run(["su", "postgres", "-c", f"psql -d media -At -F '|' -c \"{sql}\""], capture_output=True, text=True)
    return out.stdout.strip()


def login(sub, name, groups):
    oidc_ctl("/_test/user", {"user": {"sub": sub, "name": name, "email": f"{sub}@example.test", "groups": groups}, "reset_sso": True})
    b = Browser()
    b.login()
    st, me, _ = b.api("GET", "/api/me")
    assert st == 200, (st, me)
    return b, me


def main():
    end = time.time() + 30
    while ydin_log_count("Jellyfin valmiina") < 1 and time.time() < end:
        time.sleep(0.3)
    a, me = login("testi-sub-aino", "Aino Testi", ["role-admin"])
    csrf, owner = me["csrf"], me["ownerId"]
    a.api("POST", "/api/session/profile", {"profileId": owner}, csrf=csrf)
    st, items, _ = a.api("GET", "/api/items?kind=movie&sort=name")
    nimet = {i["name"]: i["id"] for i in items["items"]}
    m1, m4 = nimet["Revontulten yö"], nimet["Luokittelematon dokumentti"]

    def live():
        st, js, _ = a.api("GET", "/api/admin/live", extra={"X-Real-Ip": HOME_IP})
        assert st == 200, (st, js)
        return js

    def odota(ehto, alkaen, timeout=25):
        """Odottaa näytettä, joka on otettu hetken `alkaen` jälkeen ja täyttää ehdon. Palauttaa viimeisen vastauksen."""
        js = None
        loppu = time.time() + timeout
        while time.time() < loppu:
            js = live()
            if js["nyt"]["t"] >= alkaen and ehto(js):
                return js, True
            time.sleep(1)
        return js, False

    def raportti(tapahtuma, kohde, tauolla=False, tapa="DirectPlay"):
        st, _, _ = a.api("POST", "/api/playback/report", {"event": tapahtuma, "itemId": kohde, "positionTicks": 0, "isPaused": tauolla,
                                                          "playMethod": tapa}, csrf=csrf, extra={"X-Real-Ip": HOME_IP})
        return st

    print("L1. Rakenne")
    js = live()
    check("tilanne, näytteet ja tämän päivän kertymä", set(js) >= {"nyt", "naytteet", "valiS", "tanaan"} and js["valiS"] == 10, list(js))
    check("tilanteen kentät", set(js["nyt"]) == {"t", "toistot", "tauolla", "muunnokset", "kayttajat", "laitteet", "kotiKbps", "ulosKbps"}, js["nyt"])
    check("tämän päivän kentät", set(js["tanaan"]) == {"kotiTavut", "ulosTavut", "toistoS", "kayttajat", "huippuToistot", "huippuToistotAika"}, js["tanaan"])
    js, ok = odota(lambda j: len(j["naytteet"]) >= 1, 0, timeout=15)
    check("näytteitä kertyy", ok and all(set(n) == set(js["nyt"]) for n in js["naytteet"]), len(js["naytteet"]))

    print("L2. Toistoraportit")
    t0 = int(time.time())
    check("alku 204", raportti("start", m1, tapa="Transcode") == 204)
    js, ok = odota(lambda j: j["nyt"]["toistot"] == 1, t0)
    check("toistossa 1, muunnettu 1", ok and js["nyt"]["muunnokset"] == 1 and js["nyt"]["tauolla"] == 0, js["nyt"])
    t0 = int(time.time())
    raportti("progress", m1, tauolla=True, tapa="Transcode")
    js, ok = odota(lambda j: j["nyt"]["tauolla"] == 1, t0)
    check("tauolla 1, toistossa 0", ok and js["nyt"]["toistot"] == 0, js["nyt"])
    t0 = int(time.time())
    raportti("stop", m1)
    js, ok = odota(lambda j: j["nyt"]["tauolla"] == 0 and j["nyt"]["toistot"] == 0, t0)
    check("loppu: ei toistoja", ok, js["nyt"])
    check("huippu tänään (1) ja sen aika", js["tanaan"]["huippuToistot"] >= 1, js["tanaan"])

    print("L3. Paikalla")
    b, meb = login("testi-sub-maija", "Liisa Testi", ["role-user"])
    a2, _ = login("testi-sub-aino", "Aino Testi", ["role-admin"])
    t0 = int(time.time())
    b.api("GET", "/api/me")
    a2.api("GET", "/api/me")
    js, ok = odota(lambda j: j["nyt"]["kayttajat"] == 2 and j["nyt"]["laitteet"] == 3, t0)
    check("kaksi tiliä, kolme laitetta (Ainolla kaksi kirjautumista)", ok, js["nyt"])
    check("tänään paikalla olleet tilit: 2", js["tanaan"]["kayttajat"] == 2, js["tanaan"])

    print("L4. Datavirta")
    alku = live()["tanaan"]
    st, pb, _ = a.api("POST", f"/api/playback/{m4}", {"caps": {"webm": True, "vp9": True, "opus": True}}, csrf=csrf, extra={"X-Real-Ip": HOME_IP})
    check("suora toisto", st == 200 and pb["kind"] == "direct", (st, pb and pb.get("kind")))
    t0 = int(time.time())
    st1, _, koti = a.req("GET", pb["url"], headers={"X-Real-Ip": HOME_IP})
    st2, _, ulos = a.req("GET", pb["url"], headers={"X-Real-Ip": NET_IP})
    check("striimi kotiverkkoon ja internetiin", st1 == 200 and st2 == 200 and len(koti) > 10_000 and len(ulos) == len(koti), (st1, st2, len(koti)))
    js, ok = odota(lambda j: j["nyt"]["kotiKbps"] > 0 and j["nyt"]["ulosKbps"] > 0, t0)
    check("datavirta molempiin suuntiin (kbit/s)", ok, js["nyt"])
    # L5 samasta näytteestä: striimin liikenne ilman raportteja on toisto (alle 20 s).
    l5 = js["nyt"]
    odotettu = (alku["kotiTavut"] + len(koti), alku["ulosTavut"] + len(ulos))
    js, ok = odota(lambda j: (j["tanaan"]["kotiTavut"], j["tanaan"]["ulosTavut"]) == odotettu, 0, timeout=15)
    check("tämän päivän tavut täsmälleen", ok, (js["tanaan"]["kotiTavut"], js["tanaan"]["ulosTavut"], odotettu))

    print("L5. Raportiton toisto")
    check("striimin liikenne = toistossa (ei muunnosta)", l5["toistot"] == 1 and l5["muunnokset"] == 0, l5)
    t0 = int(time.time())
    js, ok = odota(lambda j: j["nyt"]["toistot"] == 0, t0 + 15, timeout=35)
    check("ilman liikennettä 20 s → ei toistoa", ok, js["nyt"])

    print("L6. Historia")
    nyt = int(time.time())
    b5 = (nyt - 7200) // 300 * 300
    psql("insert into live_minuutti (aika, toistot, tauolla, muunnokset, kayttajat, laitteet, tavut_koti, tavut_ulos, huippu_kbps, toisto_s) values "
         f"(to_timestamp({b5}), 2, 1, 0, 2, 3, 1000, 500, 4000, 120), (to_timestamp({b5 + 60}), 7, 0, 2, 4, 5, 2000, 700, 800000, 420), "
         f"(to_timestamp({nyt - 25 * 3600}), 5, 0, 0, 1, 1, 30000, 0, 100, 60)")
    psql("insert into live_paiva (paiva, toistot, toistot_aika, tauolla, muunnokset, kayttajat, paivan_kayttajat, laitteet, tavut_koti, tavut_ulos, "
         "huippu_kbps, huippu_kbps_aika, toisto_s, minuutteja) values "
         "((now() at time zone 'Europe/Helsinki')::date - 1, 9, now() - interval '1 day', 1, 1, 3, 6, 4, 5000000, 1000000, 900000, now() - interval '1 day', 3600, 1440), "
         "((now() at time zone 'Europe/Helsinki')::date - 40, 3, now() - interval '40 days', 0, 0, 2, 2, 2, 7000000, 0, 800, now() - interval '40 days', 600, 1440)")
    st, h, _ = a.api("GET", "/api/admin/live/historia?jakso=24h", extra={"X-Real-Ip": HOME_IP})
    rivi = next((r for r in (h or {}).get("rivit", []) if r["t"] == b5), None)
    check("24 h: 5 min kooste (huiput enintään, tavut ja aika summana)",
          st == 200 and h["valiS"] == 300 and not h["paivittain"] and rivi is not None and rivi["toistot"] == 7 and rivi["tauolla"] == 1
          and rivi["muunnokset"] == 2 and rivi["kayttajat"] == 4 and rivi["laitteet"] == 5 and rivi["kotiTavut"] == 3000
          and rivi["ulosTavut"] == 1200 and rivi["huippuKbps"] == 800000 and rivi["toistoS"] == 540 and rivi["minuutteja"] == 2, rivi)
    check("24 h: yli vuorokauden vanha rivi ei mukana", all(r["kotiTavut"] != 30000 for r in h["rivit"]), "")
    y = h["yhteenveto"]
    check("24 h: huiput aikoineen", y["huippuToistot"] == 7 and y["huippuToistotAika"] and y["huippuKbps"] == 800000 and y["huippuKbpsAika"]
          and y["huippuKayttajat"] >= 4 and y["kotiTavut"] >= 3000, y)
    tunti = int(subprocess.run(["date", "-d", f"@{b5 + 60}", "+%-H"], capture_output=True, text=True, env={**os.environ, "TZ": "Europe/Helsinki"}).stdout)
    t_rivi = next((r for r in h["tunneittain"] if r["tunti"] == tunti), None)
    check("vuorokauden tunnit: keskiarvo ja enintään", t_rivi is not None and t_rivi["enintaan"] == 7 and 0 < t_rivi["keskiarvo"] <= 7, (tunti, h["tunneittain"]))
    st, h7, _ = a.api("GET", "/api/admin/live/historia?jakso=7d", extra={"X-Real-Ip": HOME_IP})
    check("7 vrk: tunnin koosteet, myös eilinen rivi", st == 200 and h7["valiS"] == 3600 and any(r["kotiTavut"] == 30000 for r in h7["rivit"])
          and any(r["toistot"] == 7 and r["minuutteja"] == 2 for r in h7["rivit"]), [r for r in h7["rivit"] if r["kotiTavut"]])
    st, h30, _ = a.api("GET", "/api/admin/live/historia?jakso=30d", extra={"X-Real-Ip": HOME_IP})
    eilen = [r for r in h30["rivit"] if r["kotiTavut"] == 5000000]
    check("30 vrk: päivärivit, eilinen mukana, 40 vrk vanha ei",
          st == 200 and h30["paivittain"] and h30["valiS"] == 86400 and len(eilen) == 1 and eilen[0]["paivanKayttajat"] == 6
          and all(r["kotiTavut"] != 7000000 for r in h30["rivit"]), [(r["t"], r["kotiTavut"]) for r in h30["rivit"]])
    check("30 vrk: huippu ja päivän käyttäjät", h30["yhteenveto"]["huippuToistot"] == 9 and h30["yhteenveto"]["paivanKayttajat"] == 6
          and h30["yhteenveto"]["huippuKbps"] == 900000, h30["yhteenveto"])
    st, h12, _ = a.api("GET", "/api/admin/live/historia?jakso=12kk", extra={"X-Real-Ip": HOME_IP})
    check("12 kk: myös 40 vrk vanha", st == 200 and any(r["kotiTavut"] == 7000000 for r in h12["rivit"]), "")

    print("L7. Oikeudet")
    tyhja = Browser()
    st, _, _ = tyhja.api("GET", "/api/admin/live")
    check("kirjautumaton 401", st == 401, st)
    st, _, _ = b.api("GET", "/api/admin/live")
    check("tavallinen käyttäjä 403", st == 403, st)
    st, lapsi, _ = a.api("POST", "/api/profiles", {"name": "Lapset", "kind": "child", "maxRating": "7", "avatarColor": "#4caf50"}, csrf=csrf)
    a.api("POST", "/api/session/profile", {"profileId": lapsi["id"]}, csrf=csrf)
    st, _, _ = a.api("GET", "/api/admin/live/historia")
    check("lapsiprofiili 403", st == 403, st)
    a.api("POST", "/api/session/profile", {"profileId": owner}, csrf=csrf)
    st, _, _ = a.api("GET", "/api/admin/live/historia?jakso=viikko")
    check("tuntematon jakso 400", st == 400, st)

    print("L8. Ei tunnisteita")
    raaka = [request(CORE, "GET", p, {"Cookie": "; ".join(f"{k}={v}" for k, v in a.cookies.items()), "Accept": "application/json"})[2].decode()
             for p in ("/api/admin/live", "/api/admin/live/historia?jakso=24h", "/api/admin/live/historia?jakso=12kk")]
    kaikki = " ".join(raaka)
    kiellettyja = [x for x in (m1, m4, owner, meb.get("ownerId"), "Aino", "Liisa", HOME_IP, NET_IP, "Revontulten") if x and x in kaikki]
    check("ei tilejä, profiileja, kohteita, nimiä eikä osoitteita", not kiellettyja and not UUID.search(kaikki), kiellettyja)

    print("L9. Minuuttikooste tietokantaan")
    loppu = time.time() + 75
    while time.time() < loppu and psql("select count(*) from live_minuutti where tavut_koti > 0 and tavut_ulos > 0 and aika > now() - interval '10 minutes'") == "0":
        time.sleep(2)
    rivi = psql("select tavut_koti, tavut_ulos from live_minuutti where tavut_koti > 0 and tavut_ulos > 0 and aika > now() - interval '10 minutes'")
    check("minuuttirivi: striimin tavut kotiverkosta ja internetistä", rivi == f"{len(koti)}|{len(ulos)}", rivi)
    paiva = psql("select paivan_kayttajat >= 2, toistot >= 1, minuutteja >= 1, tavut_koti >= "
                 f"{len(koti)} from live_paiva where paiva = (now() at time zone 'Europe/Helsinki')::date")
    check("päivärivi: käyttäjät, huippu, minuutit ja tavut", paiva == "t|t|t|t", paiva)
    sarakkeet = psql("select string_agg(column_name, ',' order by column_name) from information_schema.columns where table_name in ('live_minuutti', 'live_paiva')")
    sarakkeet = set(sarakkeet.split(","))
    check("tauluissa vain määriä ja aikoja", not any(c.endswith("_id") or c in {"ip", "tili", "kohde", "profiili", "laite", "nimi", "istunto"}
                                                    for c in sarakkeet), sarakkeet)

    print("L10. Telkkariin (cast)")
    request(CAST_CTL, "POST", "/_cast/reset", {}, {})
    request(CAST_CTL, "POST", "/_cast/config", {}, {"launch_auth": "allowed", "launch_delay": 0.2, "fail_load": False})
    t0 = int(time.time())
    st, cp, _ = a.api("POST", "/api/cast/olohuone/play", {"itemId": m1}, csrf=csrf)
    check("cast alkoi", st == 200, (st, cp))
    suurin, dataa = 0, False
    loppu = time.time() + 25
    while time.time() < loppu:
        n = live()["nyt"]
        if n["t"] > t0:
            suurin = max(suurin, n["toistot"])
            dataa = dataa or n["kotiKbps"] + n["ulosKbps"] > 0
        time.sleep(1)
    check("striimi televisioon kulkee ytimen läpi", dataa)
    check("raportit ja striimi samaksi toistoksi (enintään 1, ei 2)", suurin == 1, suurin)
    a.api("POST", "/api/cast/olohuone/control", {"action": "stop"}, csrf=csrf)

    print()
    if FAILS:
        print(f"VIRHEITÄ {len(FAILS)}: " + "; ".join(FAILS))
        sys.exit(1)
    print("Kaikki Live-tarkistukset OK")


if __name__ == "__main__":
    main()
