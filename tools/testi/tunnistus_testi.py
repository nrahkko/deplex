#!/usr/bin/env python3
"""Kirjaston tunnistuksen korjaus (1.1, päätös 3.12.2026).

  K1. Kohdesivu: aikuisella tunnistus-kenttä, lapsella ei
  K2. Haku: oletushaku tiedoston nimestä, hakusana ja vuosi, tunnisteella, toisen tarjoajan tupla pois, kuvat ytimen kautta
  K3. Korjaus: taustalla, Jellyfin saa oikeat tunnisteet, uudet tiedot, kanta ja tapahtumaloki, versiot kootaan heti
  K4. Matrix-ilmoitus ylläpitäjälle (ei tekijälle itselleen)
  K5. Peruminen: vanhat tunnisteet takaisin, uusi peruminen 409, ilmoitus
  K6. Oikeudet ja virheet: lapsi 403, CSRF, virheelliset tunnisteet, sama tunniste, ikäraja 404, jakso 400, yksi kerrallaan
  K7. Jellyfin-virhe: epäonnistui, peruttavissa
  K8. Sarja
  K9. Ylläpidon lista
  K10. Vahti: Jellyfin loi kohteen uudelleen → korjaus uudelle kohteelle; Jellyfinissä tehtyyn ei kosketa
Ajetaan puhtaaseen tietokantaan (aja_testit.sh).
"""
import hashlib
import json
import os
import subprocess
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import CORE, FAILS, Browser, check, jf_ctl, jf_state, oidc_ctl, request, ydin_log_count  # noqa: E402
from etatoisto_testi import psql  # noqa: E402

MATRIX = ("127.0.0.1", 9500)


def gid(key):
    return hashlib.md5(key.encode()).hexdigest()


def mx():
    st, _, raw = request(MATRIX, "GET", "/_test/state")
    return json.loads(raw)


def mx_ctl(path, body):
    request(MATRIX, "POST", path, {}, body)


def kirjaudu(sub, name, groups, matrix=None):
    oidc_ctl("/_test/user", {"user": {"sub": sub, "name": name, "email": f"{sub}@example.test", "groups": groups,
                                      "matrix_localpart": matrix}, "reset_sso": True})
    b = Browser()
    b.login()
    st, me, _ = b.api("GET", "/api/me")
    b.api("POST", "/api/session/profile", {"profileId": me["ownerId"]}, csrf=me["csrf"])
    return b, me


def kohde(b, iid):
    st, d, _ = b.api("GET", f"/api/items/{iid}")
    return d if st == 200 else None


def odota_tila(b, iid, tila, s=10):
    end = time.time() + s
    while time.time() < end:
        d = kohde(b, iid)
        v = ((d or {}).get("tunnistus") or {}).get("viimeisin") or {}
        if v.get("tila") == tila:
            return d
        time.sleep(0.25)
    return kohde(b, iid)


def odota_viestit(n, s=8):
    end = time.time() + s
    while time.time() < end:
        m = mx()
        if len(m.get("messages", [])) >= n:
            return m
        time.sleep(0.25)
    return mx()


def main():
    end = time.time() + 30
    while ydin_log_count("Jellyfin valmiina") < 1 and time.time() < end:
        time.sleep(0.3)
    mx_ctl("/_test/reset", {})
    mx_ctl("/_test/user", {"user": "@aino:example.test"})
    m1, m2, m3, s1, e1 = gid("m1"), gid("m2"), gid("m3"), gid("s1"), gid("e1")
    # Lähtötilanne: m1 on tunnistettu väärin (samanniminen kauhuelokuva vuodelta 1987).
    jf_ctl("/_test/patch", {"id": m1, "fields": {"ProviderIds": {"Tmdb": "700002", "Imdb": "tt7000002"}, "ProductionYear": 1987,
                                                 "Overview": "Vanha kauhuelokuva samalla nimellä.",
                                                 "Path": "/media/elokuvat/Revontulten yö (2024)/Revontulten.yo.2024.1080p.webm"}})
    jf_ctl("/_test/patch", {"id": m2, "fields": {"Name": "Väärä nimi", "Path": "/media/elokuvat/Vanha.Elokuva.1999.720p.avi"}})
    jf_ctl("/_test/patch", {"id": s1, "fields": {"ProviderIds": {"Tmdb": "800002"}, "ProductionYear": 1979, "Path": "/media/sarjat/Tunturin tarinat (2025)"}})

    a, ame = kirjaudu("testi-sub-aino", "Aino Testi", ["role-admin"], matrix="aino")
    acsrf = ame["csrf"]
    b, bme = kirjaudu("testi-sub-helmi", "Helmi Testi", ["role-user"])
    bcsrf = bme["csrf"]

    print("K1. Kohdesivu")
    d = kohde(b, m1)
    check("aikuisella tunnistus-kenttä, ei korjauksia", d and d.get("tunnistus") == {"voiKorjata": True, "viimeisin": None}, (d or {}).get("tunnistus"))
    check("jaksolla ei kenttää", "tunnistus" not in (kohde(b, e1) or {"tunnistus": 1}))
    _, libs, _ = a.api("GET", "/api/libraries")
    kirjastot = [l["id"] for l in libs["libraries"] if l["name"] in ("Elokuvat", "Sarjat")]
    st, child, _ = a.api("POST", "/api/profiles", {"name": "Lapsi Korjaus", "kind": "child", "maxRating": "16", "allowedLibraries": kirjastot,
                                                    "avatarColor": "#4caf50"}, csrf=acsrf)
    c = Browser()
    oidc_ctl("/_test/user", {"user": {"sub": "testi-sub-aino", "name": "Aino Testi", "email": "testi-sub-aino@example.test",
                                      "groups": ["role-admin"], "matrix_localpart": "aino"}, "reset_sso": True})
    c.login()
    _, cme, _ = c.api("GET", "/api/me")
    c.api("POST", "/api/session/profile", {"profileId": child["id"]}, csrf=cme["csrf"])
    dc = kohde(c, m1)
    check("lapsiprofiililla ei kenttää", dc is not None and "tunnistus" not in dc, (st, child, dc and dc.get("tunnistus"), dc is None))

    print("K2. Haku")
    st, h, _ = b.api("GET", f"/api/items/{m1}/tunnistus/haku")
    check("oletushaku kansion nimestä (nimi ja vuosi)", st == 200 and h["q"] == "Revontulten yö" and h["vuosi"] == 2024 and h["laji"] == "movie", (st, h))
    tunn = [t["tunnisteet"] for t in (h or {}).get("tulokset", [])]
    check("oikea vuosi ensin, toisen tarjoajan tuplat pois", tunn == [{"Tmdb": "700001", "Imdb": "tt7000001"}, {"Tmdb": "700002", "Imdb": "tt7000002"}], tunn)
    t0 = h["tulokset"][0]
    check("tulos: nimi, vuosi, kuvaus, kuva ytimen kautta, nykyinen merkitty", t0["nimi"] == "Revontulten yö" and t0["vuosi"] == 2024
          and t0["kuvaus"] == "Oikea revontulielokuva." and t0["kuva"] == "/img/tmdb/rev1.jpg?tag=t" and t0["nykyinen"] is False
          and h["tulokset"][1]["nykyinen"] is True, h["tulokset"])
    haku = jf_state()["tunnistus_haut"][-1]
    check("Jellyfinille nimi, vuosi ja kohde", haku["SearchInfo"] == {"Name": "Revontulten yö", "Year": 2024} and haku["ItemId"] == m1, haku)
    st, h, _ = b.api("GET", f"/api/items/{m2}/tunnistus/haku")
    check("oletushaku tiedoston nimestä, ei Jellyfinin (väärää) nimeä", st == 200 and h["q"] == "Vanha Elokuva" and h["vuosi"] == 1999
          and [t["tunnisteet"]["Tmdb"] for t in h["tulokset"]] == ["700003"], (st, h))
    st, h, _ = b.api("GET", f"/api/items/{m1}/tunnistus/haku?q=revontulten&vuosi=1987")
    check("hakusana ja vuosi", st == 200 and [t["tunnisteet"]["Tmdb"] for t in h["tulokset"]] == ["700002", "700001"], (st, h))
    st, h, _ = b.api("GET", f"/api/items/{m1}/tunnistus/haku?q=https%3A%2F%2Fwww.imdb.com%2Ftitle%2Ftt7000001%2F")
    haku = jf_state()["tunnistus_haut"][-1]
    check("IMDb-osoitteella", st == 200 and [t["tunnisteet"]["Tmdb"] for t in h["tulokset"]] == ["700001"]
          and haku["SearchInfo"].get("ProviderIds") == {"Imdb": "tt7000001"}, (st, h, haku))
    st, _, _ = b.api("GET", f"/api/items/{m1}/tunnistus/haku?q=x")
    check("liian lyhyt hakusana 400", st == 400, st)
    st, h, _ = b.api("GET", f"/api/items/{m1}/tunnistus/haku?q=eioleolemassa")
    check("ei osumia: tyhjä lista", st == 200 and h["tulokset"] == [], (st, h))

    print("K3. Korjaus")
    versiot_ennen = ydin_log_count("elokuvien versiot koottu")
    st, js, _ = b.api("POST", f"/api/items/{m1}/tunnistus", {"tunnisteet": {"Tmdb": "700001", "Imdb": "tt7000001"}, "nimi": "Revontulten yö",
                                                             "vuosi": 2024}, csrf=bcsrf)
    check("korjaus alkaa (kaynnissa)", st == 200 and js["tila"] == "kaynnissa" and js["korjaus"], (st, js))
    d = odota_tila(b, m1, "valmis")
    check("valmis: uusi vuosi ja kuvaus", d["year"] == 2024 and d["overview"] == "Oikea revontulielokuva.", (d.get("year"), d.get("overview")))
    v = d["tunnistus"]["viimeisin"]
    check("viimeisin: tekijä, vanha nimi ja vuosi, peruttavissa", v["tekija"] == "Helmi Testi" and v["vanhaNimi"] == "Revontulten yö"
          and v["vanhaVuosi"] == 1987 and v["uusiVuosi"] == 2024 and v["voiPerua"] is True and v["peruminen"] is False, v)
    ap = jf_state()["tunnistus_apply"][-1]
    check("Jellyfin: Apply, tunnisteet ja kuvat uusiksi", ap["id"] == m1 and ap["body"]["ProviderIds"] == {"Tmdb": "700001", "Imdb": "tt7000001"}
          and ap["body"]["Name"] == "Revontulten yö" and ap["body"]["ProductionYear"] == 2024 and ap["q"].get("replaceAllImages") == "true", ap)
    r = psql(f"select tila || '|' || (vanhat_tunnisteet->>'Tmdb') || '|' || (uudet_tunnisteet->>'Tmdb') || '|' || polku from tunnistus_korjaus where item_id = '{m1}'")
    check("kannassa vanhat ja uudet tunnisteet sekä polku", r == "valmis|700002|700001|/media/elokuvat/Revontulten yö (2024)/Revontulten.yo.2024.1080p.webm", r)
    a1 = psql("select count(*) from audit_log where event = 'tunnistus_korjaus'")
    check("tapahtumalokissa", a1 == "1", a1)
    end = time.time() + 5
    while ydin_log_count("elokuvien versiot koottu") <= versiot_ennen and time.time() < end:
        time.sleep(0.2)
    check("versiot koottiin heti uudelleen", ydin_log_count("elokuvien versiot koottu") > versiot_ennen)

    print("K4. Matrix-ilmoitus")
    m = odota_viestit(1)
    viestit = m.get("messages", [])
    check("ylläpitäjä sai viestin", len(viestit) == 1 and "Tunnistus korjattu: Revontulten yö (1987) → Revontulten yö (2024)" in json.dumps(viestit[0], ensure_ascii=False)
          and "Helmi Testi" in json.dumps(viestit[0], ensure_ascii=False), viestit)
    ilm = psql(f"select count(*) from tunnistus_korjaus where item_id = '{m1}' and matrix_ilmoitettu_at is not null")
    check("merkitty ilmoitetuksi", ilm == "1", ilm)

    print("K5. Peruminen")
    st, js, _ = b.api("DELETE", f"/api/items/{m1}/tunnistus", csrf=bcsrf)
    check("peruminen alkaa", st == 200 and js["tila"] == "kaynnissa", (st, js))
    d = odota_tila(b, m1, "valmis")
    v = d["tunnistus"]["viimeisin"]
    check("vanhat tiedot takaisin", d["year"] == 1987 and v["peruminen"] is True and v["voiPerua"] is False, (d.get("year"), v))
    ap = jf_state()["tunnistus_apply"][-1]
    check("Jellyfin: vanhat tunnisteet", ap["body"]["ProviderIds"] == {"Tmdb": "700002", "Imdb": "tt7000002"} and ap["body"]["ProductionYear"] == 1987, ap)
    r = psql(f"select count(*) from tunnistus_korjaus where item_id = '{m1}' and peruu is null and peruttu_at is not null")
    check("alkuperäinen korjaus merkitty perutuksi", r == "1", r)
    st, _, _ = b.api("DELETE", f"/api/items/{m1}/tunnistus", csrf=bcsrf)
    check("toinen peruminen 409", st == 409, st)
    m = odota_viestit(2)
    check("perumisesta ilmoitus", len(m["messages"]) == 2 and "peruttu" in json.dumps(m["messages"][1], ensure_ascii=False), m.get("messages"))

    print("K6. Oikeudet ja virheet")
    st1, _, _ = c.api("GET", f"/api/items/{m1}/tunnistus/haku")
    st2, _, _ = c.api("POST", f"/api/items/{m1}/tunnistus", {"tunnisteet": {"Tmdb": "700001"}}, csrf=cme["csrf"])
    st3, _, _ = c.api("DELETE", f"/api/items/{m1}/tunnistus", csrf=cme["csrf"])
    check("lapsiprofiili 403", (st1, st2, st3) == (403, 403, 403), (st1, st2, st3))
    st, _, _ = b.api("POST", f"/api/items/{m1}/tunnistus", {"tunnisteet": {"Tmdb": "700001"}})
    check("ilman CSRF-tunnistetta 403", st == 403, st)
    sts = [b.api("POST", f"/api/items/{m1}/tunnistus", {"tunnisteet": t}, csrf=bcsrf)[0]
           for t in ({}, {"Tmdb": "abc"}, {"Imdb": "nm123"}, {"Muu": "1"}, "700001")]
    check("virheelliset tunnisteet 400 (422 tyypille)", sts[:4] == [400, 400, 400, 400] and sts[4] in (400, 422), sts)
    st, _, _ = b.api("POST", f"/api/items/{m1}/tunnistus", {"tunnisteet": {"Tmdb": "700002"}}, csrf=bcsrf)
    check("sama tunniste kuin nyt 409", st == 409, st)
    st, nuori, _ = a.api("POST", "/api/profiles", {"name": "Nuori Aikuinen", "kind": "adult", "maxRating": "12", "allowedLibraries": [],
                                                   "avatarColor": "#2196f3"}, csrf=acsrf)
    n = Browser()
    n.login()
    _, nme, _ = n.api("GET", "/api/me")
    n.api("POST", "/api/session/profile", {"profileId": nuori["id"]}, csrf=nme["csrf"])
    st, _, _ = n.api("GET", f"/api/items/{m3}/tunnistus/haku")
    check("ikärajan takainen kohde 404", st == 404, st)
    st, _, _ = b.api("GET", f"/api/items/{e1}/tunnistus/haku")
    check("jakso 400", st == 400, st)
    st, _, _ = b.api("GET", "/api/items/ei-tunniste/tunnistus/haku")
    check("virheellinen tunniste 400", st == 400, st)
    jf_ctl("/_test/tunnistus", {"viive": 1.5})
    st, js, _ = b.api("POST", f"/api/items/{m1}/tunnistus", {"tunnisteet": {"Tmdb": "700001"}}, csrf=bcsrf)
    st2, _, _ = a.api("POST", f"/api/items/{m1}/tunnistus", {"tunnisteet": {"Tmdb": "700001"}}, csrf=acsrf)
    d = kohde(b, m1)
    check("yksi kerrallaan: toinen 409, kesken näkyy", st == 200 and st2 == 409 and d["tunnistus"]["viimeisin"]["tila"] == "kaynnissa"
          and d["tunnistus"]["viimeisin"]["voiPerua"] is False, (st, st2, d["tunnistus"]))
    st3, _, _ = b.api("DELETE", f"/api/items/{m1}/tunnistus", csrf=bcsrf)
    check("keskeneräistä ei voi perua (409)", st3 == 409, st3)
    odota_tila(b, m1, "valmis")
    jf_ctl("/_test/tunnistus", {})

    print("K7. Jellyfin-virhe")
    viesteja = len(mx()["messages"])
    jf_ctl("/_test/tunnistus", {"tila": "virhe"})
    st, _, _ = a.api("POST", f"/api/items/{m2}/tunnistus", {"tunnisteet": {"Tmdb": "700003"}, "nimi": "Vanha elokuva", "vuosi": 1999}, csrf=acsrf)
    d = odota_tila(a, m2, "epaonnistui")
    v = d["tunnistus"]["viimeisin"]
    check("epäonnistui, peruttavissa", st == 200 and v["tila"] == "epaonnistui" and v["voiPerua"] is True, (st, v))
    virhe = psql(f"select virhe from tunnistus_korjaus where item_id = '{m2}'")
    check("syy kannassa", "500" in virhe, virhe)
    jf_ctl("/_test/tunnistus", {})
    time.sleep(1)
    check("ylläpitäjän oma korjaus: ei viestiä itselle", len(mx()["messages"]) == viesteja, mx()["messages"][viesteja:])

    print("K8. Sarja")
    st, h, _ = b.api("GET", f"/api/items/{s1}/tunnistus/haku")
    check("sarjahaku kansion nimestä", st == 200 and h["laji"] == "series" and h["q"] == "Tunturin tarinat" and h["vuosi"] == 2025
          and [t["tunnisteet"]["Tmdb"] for t in h["tulokset"]] == ["800001", "800002"] and jf_state()["tunnistus_haut"][-1]["SearchInfo"]["Year"] == 2025, (st, h))
    st, _, _ = b.api("POST", f"/api/items/{s1}/tunnistus", {"tunnisteet": h["tulokset"][0]["tunnisteet"], "nimi": "Tunturin tarinat", "vuosi": 2025}, csrf=bcsrf)
    d = odota_tila(b, s1, "valmis")
    check("sarja korjattu", st == 200 and d["year"] == 2025 and jf_state()["tunnistus_apply"][-1]["body"]["ProviderIds"] == {"Tmdb": "800001", "Tvdb": "900001"},
          (st, d.get("year")))

    print("K9. Ylläpidon lista")
    st, lst, _ = a.api("GET", "/api/admin/tunnistukset")
    rivit = (lst or {}).get("korjaukset", [])
    check("lista uusin ensin", st == 200 and len(rivit) == 5 and rivit[0]["itemId"] == s1 and rivit[0]["uusi"] == "Tunturin tarinat (2025)"
          and any(r["peruminen"] for r in rivit) and any(r["tila"] == "epaonnistui" for r in rivit), (st, rivit[:2]))
    st, _, _ = b.api("GET", "/api/admin/tunnistukset")
    check("muu kuin ylläpitäjä 403", st == 403, st)

    print("K10. Vahti")
    # Jellyfinissä tehty tunnistus olemassa olevalle kohteelle: vahti ei kumoa.
    jf_ctl("/_test/patch", {"id": s1, "fields": {"ProviderIds": {"Tmdb": "800002"}}})
    # Radarr vaihtoi m1:n tiedoston: Jellyfin loi uuden kohteen samaan kansioon ja tunnisti sen taas väärin.
    # Viimeisin korjaus on K6:n {"Tmdb": "700001"}.
    uusi = jf_ctl("/_test/uudelleenluo", {"id": m1, "uusi": "m1-uusi", "path": "/media/elokuvat/Revontulten yö (2024)/Revontulten.yo.2024.2160p.webm",
                                         "tunnisteet": {"Tmdb": "700002"}})["Id"]
    applyt = len(jf_state()["tunnistus_apply"])
    os.environ.update({"DEPLEX_TUNNISTUS_KIERROS_S": "1", "DEPLEX_TUNNISTUS_VAHTI_ALKU_S": "1"})
    subprocess.run(["sh", "tools/testi/kaynnista.sh", "vain-ydin"], check=True, capture_output=True,
                   cwd=os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))
    # Korjaus heti käynnistyksen jälkeen: käynnistyksen siivous ei saa merkitä sitä epäonnistuneeksi (4.12. löydös).
    jf_ctl("/_test/tunnistus", {"viive": 7.0})
    st, _, _ = b.api("POST", f"/api/items/{m2}/tunnistus", {"tunnisteet": {"Tmdb": "700003"}, "nimi": "Vanha elokuva", "vuosi": 1999}, csrf=bcsrf)
    d = odota_tila(b, m2, "valmis", s=25)
    check("käynnistyksen siivous ei koske käynnissä olevaan korjaukseen", st == 200 and d["tunnistus"]["viimeisin"]["tila"] == "valmis",
          (st, d and d["tunnistus"]["viimeisin"]))
    jf_ctl("/_test/tunnistus", {})
    end = time.time() + 30
    while time.time() < end and psql(f"select count(*) from tunnistus_korjaus where item_id = '{uusi}' and tila = 'valmis' and tekija = 'automaattinen palautus'") != "1":
        time.sleep(0.5)
    tila = jf_state()
    uudet_applyt = [x for x in tila["tunnistus_apply"][applyt:] if x["id"] != m2]
    check("uudelle kohteelle sama korjaus", [x["id"] for x in uudet_applyt] == [uusi] and uudet_applyt[0]["body"]["ProviderIds"] == {"Tmdb": "700001"},
          uudet_applyt)
    hist = psql(f"select count(*) from tunnistus_korjaus where item_id = '{uusi}'")
    check("historia siirtyi uudelle kohteelle", int(hist or 0) >= 4, hist)
    check("Jellyfinissä tehtyyn ei kosketa", not any(x["id"] == s1 for x in uudet_applyt), uudet_applyt)

    print()
    if FAILS:
        print(f"EPÄONNISTUI: {len(FAILS)}")
        for f in FAILS:
            print("  -", f)
        sys.exit(1)
    print("Kaikki tunnistuksen korjauksen testit läpi.")


if __name__ == "__main__":
    main()
