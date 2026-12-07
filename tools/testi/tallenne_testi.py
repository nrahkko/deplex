#!/usr/bin/env python3
"""Tallenteiden tunnistus elokuviksi ja tunnistuksen korjaus (beta.61, päätös 11.11.2026).

  T1. Lista: nimi siistitään heti; tunnistus taustalla (täsmälleen vastaava nimi → auto, muuten ei_loytynyt)
  T2. Tunnistettu tallenne: nimi, vuosi, kuvaus, lajityypit, juliste listassa; kohdesivulla tekijät ja taustakuva
  T3. Kuvat ytimen kautta (/img/tmdb/…): istunto vaaditaan, koko leveydestä, virheellinen nimi 404
  T4. Korjaus: haku, valinta käsin, väärä tunniste, poisto; automaatti ei korvaa käsin tehtyä
  T5. Oikeudet: lapsiprofiili ei voi korjata; tavallinen kirjaston elokuva ei ole tallenne (404)
  T6. Tallenteen poisto poistaa tunnistuksen
Ajetaan puhtaaseen tietokantaan (aja_testit.sh).
"""
import os
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import CORE, FAILS, Browser, check, jf_ctl, jf_state, request, ydin_log_count  # noqa: E402
from etatoisto_testi import login_owner, psql, user  # noqa: E402


def lista(b):
    st, js, _ = b.api("GET", "/api/livetv/recordings")
    return {i["id"].replace("-", ""): i for i in (js or {}).get("items", [])} if st == 200 else {}


def odota(b, rid, tila, s=10):
    end = time.time() + s
    while time.time() < end:
        it = lista(b).get(rid)
        if it and it.get("tunnistus") == tila:
            return it
        time.sleep(0.3)
    return lista(b).get(rid)


def main():
    end = time.time() + 30
    while ydin_log_count("Jellyfin valmiina") < 1 and time.time() < end:
        time.sleep(0.3)
    user("testi-sub-aino", "Aino Testi", ["role-admin"])
    b, me = login_owner()
    csrf = me["csrf"]
    tg = jf_ctl("/_test/livetv/recording", {"name": "Elokuva: Top Gun: Maverick (12)", "channel": "tv1"})["Id"]
    beck = jf_ctl("/_test/livetv/recording", {"name": "Elokuva: Beck: Kartelli (11) (16)", "channel": "tv2"})["Id"]
    uv = jf_ctl("/_test/livetv/recording", {"name": "Uutisvuoto"})["Id"]
    kesken = jf_ctl("/_test/livetv/recording", {"name": "Elokuva: Top Gun (12)", "in_progress": True})["Id"]

    print("T1. Lista ja taustatunnistus")
    l = lista(b)
    check("nimi siistitty heti", l[tg]["name"] == "Top Gun: Maverick" and l[beck]["name"] == "Beck: Kartelli" and l[uv]["name"] == "Uutisvuoto",
          [i["name"] for i in l.values()])
    it = odota(b, tg, "auto")
    check("täsmälleen vastaava nimi tunnistetaan (ei vanhempaa Top Gunia eikä sarjaa)", it and it["tunnistus"] == "auto", it)
    check("ei varmaa osumaa → ei_loytynyt", odota(b, beck, "ei_loytynyt")["tunnistus"] == "ei_loytynyt" and odota(b, uv, "ei_loytynyt")["tunnistus"] == "ei_loytynyt")
    check("keskeneräistä tallennetta ei tunnisteta", lista(b)[kesken]["tunnistus"] is None and lista(b)[kesken]["name"] == "Top Gun")
    r = psql("select tila || '|' || coalesce(tmdb_id::text, '-') from tallenne_tunnistus order by alkuperainen")
    check("kannassa kolme riviä", sorted(r.split()) == sorted(["ei_loytynyt|-", "auto|613001", "ei_loytynyt|-"]), r)

    print("T2. Tunnistetun tallenteen tiedot")
    it = lista(b)[tg]
    check("lista: vuosi, kuvaus, lajityypit, arvosana, juliste", it["year"] == 2022 and "Maverick kouluttaa" in it["overview"]
          and it["genres"] == ["Toiminta", "Draama"] and it["communityRating"] == 8.2
          and it["images"]["poster"] == "/img/tmdb/tgm1.jpg?tag=t" and it["channelName"], it)
    check("tunnistamaton: oppaan kuvaus ja ei julistetta", "Tallenne:" in lista(b)[beck]["overview"] and lista(b)[beck]["images"]["poster"] is None)
    st, d, _ = b.api("GET", f"/api/items/{tg}")
    check("kohdesivu: nimi, taustakuva, tekijät, tila", st == 200 and d["name"] == "Top Gun: Maverick"
          and d["images"]["backdrop"] == "/img/tmdb/tgmtausta.jpg?tag=t" and d["tagline"] == "Tunne tarve."
          and [(p["name"], p["type"]) for p in d["people"]] == [("Joseph Kosinski", "Director"), ("Tom Cruise", "Actor"), ("Miles Teller", "Actor")]
          and d["people"][1]["image"] == "/img/tmdb/tc1.jpg?tag=t" and d["people"][2]["image"] is None
          and d["tallenne"] == {"tila": "auto", "laji": "movie", "tmdbId": 613001, "alkuperainen": "Elokuva: Top Gun: Maverick (12)", "voiKorjata": True}, (st, d))
    st, d2, _ = b.api("GET", f"/api/items/{beck}")
    check("tunnistamaton kohdesivu: siistitty nimi ja tila", d2["name"] == "Beck: Kartelli" and d2["tallenne"]["tila"] == "ei_loytynyt", d2.get("tallenne"))

    print("T3. Kuvat")
    st, hd, raw = b.req("GET", "/img/tmdb/tgm1.jpg?tag=t&w=320")
    check("juliste ytimen kautta", st == 200 and hd.get("content-type") == "image/jpeg" and raw[:2] == b"\xff\xd8"
          and "private" in hd.get("cache-control", ""), (st, hd))
    st, _, _ = b.req("GET", "/img/tmdb/tgmtausta.jpg?tag=t&w=1600")
    check("taustakuva isona", st == 200, st)
    st, _, _ = request(CORE, "GET", "/img/tmdb/tgm1.jpg", {})
    check("ilman istuntoa 401", st == 401, st)
    st, _, _ = b.req("GET", "/img/tmdb/..%2Fsalainen")
    st2, _, _ = b.req("GET", "/img/tmdb/puuttuu.jpg")
    st3, _, _ = b.req("GET", "/img/tmdb/html.jpg")
    check("virheellinen nimi 404, puuttuva 404, ei-kuva 502", (st, st2, st3) == (404, 404, 502), (st, st2, st3))

    print("T4. Korjaus")
    st, h, _ = b.api("GET", f"/api/livetv/recordings/{beck}/tunnistus/haku")
    check("haku ilman sanaa: tallenteen siistitty nimi", st == 200 and h["q"] == "Beck: Kartelli" and [t["tmdbId"] for t in h["tulokset"]] == [613003], (st, h))
    st, h, _ = b.api("GET", f"/api/livetv/recordings/{beck}/tunnistus/haku?q=top%20gun")
    # 1.12.0: myös sarjat (Top Gun: Maverick -sarja 613009).
    check("haku sanalla: elokuvat ja sarjat", st == 200 and [(t["type"], t["tmdbId"]) for t in h["tulokset"]] == [("movie", 613002), ("movie", 613001), ("series", 613009)], (st, h))
    st, _, _ = b.api("GET", f"/api/livetv/recordings/{beck}/tunnistus/haku?q=x")
    check("liian lyhyt hakusana 400", st == 400, st)
    st, js, _ = b.api("PUT", f"/api/livetv/recordings/{beck}/tunnistus", {"tmdbId": 613003}, csrf=csrf)
    check("valinta käsin", st == 200 and js["tila"] == "kasin" and js["title"] == "Beck 31 – Kartelli", (st, js))
    it = lista(b)[beck]
    check("lista näyttää valitun elokuvan", it["name"] == "Beck 31 – Kartelli" and it["tunnistus"] == "kasin" and it["year"] == 2015
          and it["images"]["poster"] == "/img/tmdb/beck31.jpg?tag=t", it)
    st, d, _ = b.api("GET", f"/api/items/{beck}")
    check("kohdesivu: alkuperäinen nimi talteen", d["originalTitle"] == "Beck 31 - Steinar" and d["tallenne"]["alkuperainen"] == "Elokuva: Beck: Kartelli (11) (16)", d)
    st, _, _ = b.api("PUT", f"/api/livetv/recordings/{beck}/tunnistus", {"tmdbId": 613003})
    check("ilman CSRF-tunnistetta 403", st == 403, st)
    st, _, _ = b.api("PUT", f"/api/livetv/recordings/{beck}/tunnistus", {"tmdbId": 613999}, csrf=csrf)
    st2, _, _ = b.api("PUT", f"/api/livetv/recordings/{beck}/tunnistus", {"tmdbId": 0}, csrf=csrf)
    check("tuntematon elokuva ei muuta mitään", st in (404, 502) and st2 == 400 and lista(b)[beck]["tunnistus"] == "kasin", (st, st2))
    st, js, _ = b.api("PUT", f"/api/livetv/recordings/{tg}/tunnistus", {"tmdbId": 613002}, csrf=csrf)
    check("väärän automaattitunnistuksen vaihto", st == 200 and lista(b)[tg]["name"] == "Top Gun" and lista(b)[tg]["year"] == 1986, (st, js))
    st, js, _ = b.api("DELETE", f"/api/livetv/recordings/{tg}/tunnistus", csrf=csrf)
    it = lista(b)[tg]
    check("tunnistuksen poisto: oppaan tiedot, siistitty nimi", st == 200 and it["tunnistus"] == "ei" and it["name"] == "Top Gun: Maverick"
          and it["images"]["poster"] is None and "Tallenne:" in it["overview"], (st, it))
    # Automaatti ei korvaa käsin tehtyä: uusi tallenne käynnistää tunnistuksen, tg pysyy tilassa ei.
    uusi = jf_ctl("/_test/livetv/recording", {"name": "Elokuva: Top Gun (12)"})["Id"]
    check("uusi tallenne tunnistuu", odota(b, uusi, "auto")["name"] == "Top Gun", lista(b).get(uusi))
    check("käsin tehdyt ennallaan", lista(b)[tg]["tunnistus"] == "ei" and lista(b)[beck]["tunnistus"] == "kasin")
    a = psql("select count(*) from audit_log where event = 'tallenne_tunnistus'")
    check("muutokset lokissa (3)", a.strip() == "3", a)

    print("T5. Oikeudet")
    st, child, _ = b.api("POST", "/api/profiles", {"name": "Lapsi Tallenne", "kind": "child", "maxRating": "16", "allowedLibraries": [],
                                                    "liveTv": True, "avatarColor": "#4caf50"}, csrf=csrf)
    if st != 200 and st != 201:
        st, child, _ = b.api("POST", "/api/profiles", {"name": "Lapsi Tallenne", "kind": "child", "maxRating": "16", "allowedLibraries": [],
                                                        "avatarColor": "#4caf50"}, csrf=csrf)
    c = Browser()
    c.login()
    _, cme, _ = c.api("GET", "/api/me")
    c.api("POST", "/api/session/profile", {"profileId": child["id"]}, csrf=cme["csrf"])
    st, _, _ = c.api("PUT", f"/api/livetv/recordings/{beck}/tunnistus", {"tmdbId": 613001}, csrf=cme["csrf"])
    st2, _, _ = c.api("GET", f"/api/livetv/recordings/{beck}/tunnistus/haku")
    st3, _, _ = c.api("DELETE", f"/api/livetv/recordings/{beck}/tunnistus", csrf=cme["csrf"])
    check("lapsiprofiili ei voi korjata (403)", (st, st2, st3) == (403, 403, 403), (st, st2, st3))
    st, items, _ = b.api("GET", "/api/items?type=movie&limit=1")
    elokuva = (items or {}).get("items", [{}])[0].get("id")
    st, _, _ = b.api("PUT", f"/api/livetv/recordings/{elokuva}/tunnistus", {"tmdbId": 613001}, csrf=csrf)
    st2, d, _ = b.api("GET", f"/api/items/{elokuva}")
    check("kirjaston elokuva ei ole tallenne (404) eikä saa tallennetietoa", st == 404 and st2 == 200 and "tallenne" not in d, (st, elokuva))
    st, _, _ = b.api("PUT", "/api/livetv/recordings/ei-tunniste/tunnistus", {"tmdbId": 613001}, csrf=csrf)
    check("virheellinen tunniste 400", st == 400, st)

    print("T6. Tallenteen poisto")
    st, _, _ = b.api("DELETE", f"/api/livetv/recordings/{beck}", csrf=csrf)
    r = psql(f"select count(*) from tallenne_tunnistus where item_id = '{beck}'")
    check("poisto vie tunnistuksen", st == 204 and r.strip() == "0", (st, r))

    print("T7. Poisto poistaa myös tiedoston (beta.65)")
    tila = jf_state()
    check("poisto tehtiin kohdepoistolla, joka poistaa tiedoston", len(tila["poistetut_tiedostot"]) >= 1 and not tila["jaaneet_tiedostot"],
          (tila["poistetut_tiedostot"], tila["jaaneet_tiedostot"]))
    oma = jf_ctl("/_test/livetv/recording", {"name": "Poistokoe", "path": "/tallenteet/Series/Poistokoe/Season 1/Poistokoe S01E01.ts"})["Id"]
    ennen = len(jf_state()["poistetut_tiedostot"])
    st, _, _ = b.api("DELETE", f"/api/livetv/recordings/{oma}", csrf=csrf)
    tila = jf_state()
    check("tallennuskansion tallenne: 204 ja tiedosto poistettu", st == 204 and tila["poistetut_tiedostot"][ennen:] == ["/tallenteet/Series/Poistokoe/Season 1/Poistokoe S01E01.ts"],
          (st, tila["poistetut_tiedostot"][ennen:]))
    st, _, _ = b.api("DELETE", f"/api/livetv/recordings/{oma}", csrf=csrf)
    check("sama tallenne toistamiseen: 404", st == 404, st)
    vieras = jf_ctl("/_test/livetv/recording", {"name": "Väärä kansio", "path": "/media/elokuvat/Vaara/Vaara.mkv"})["Id"]
    ennen = len(jf_state()["poistetut_tiedostot"])
    st, _, _ = b.api("DELETE", f"/api/livetv/recordings/{vieras}", csrf=csrf)
    _, rl, _ = b.api("GET", "/api/livetv/recordings")
    check("tiedosto tallennuskansion ulkopuolella: ei poisteta, tallenne jää näkyviin",
          st >= 500 and len(jf_state()["poistetut_tiedostot"]) == ennen and any(r["id"] == vieras for r in rl["items"]), st)
    st, _, _ = b.api("DELETE", f"/api/livetv/recordings/{elokuva}", csrf=csrf)
    st2, _, _ = b.api("GET", f"/api/items/{elokuva}")
    check("kirjaston elokuvaa ei voi poistaa tallenteena (404, elokuva tallella)", st == 404 and st2 == 200, (st, st2))
    kielto = jf_ctl("/_test/livetv/recording", {"name": "Kieltokoe", "path": "/tallenteet/Movies/Kieltokoe/Kieltokoe.ts"})["Id"]
    jf_ctl("/_test/livetv/poisto-kielto", {"on": True})
    st, _, _ = b.api("DELETE", f"/api/livetv/recordings/{kielto}", csrf=csrf)
    _, rl, _ = b.api("GET", "/api/livetv/recordings")
    check("Jellyfin kieltää poiston: virhe, tallenne jää näkyviin eikä jää orvoksi levylle",
          st >= 500 and any(r["id"] == kielto for r in rl["items"]) and not jf_state()["jaaneet_tiedostot"], st)
    jf_ctl("/_test/livetv/poisto-kielto", {"on": False})
    st, _, _ = b.api("DELETE", f"/api/livetv/recordings/{kielto}", csrf=csrf)
    check("kiellon poistuttua poisto onnistuu", st == 204, st)

    print("T8. Sarjatallenteen tyhjä kansio siivotaan (beta.67)")
    j1 = jf_ctl("/_test/livetv/recording", {"name": "Koesarja S01E01", "kind": "Episode", "series": "Koesarja", "path": "/tallenteet/Series/Koesarja/Season 1/Koesarja S01E01.ts"})["Id"]
    j2 = jf_ctl("/_test/livetv/recording", {"name": "Koesarja S01E02", "kind": "Episode", "series": "Koesarja", "path": "/tallenteet/Series/Koesarja/Season 1/Koesarja S01E02.ts"})["Id"]
    st, _, _ = b.api("DELETE", f"/api/livetv/recordings/{j1}", csrf=csrf)
    check("ensimmäinen jakso poistuu, sarjakansio jää (toinen jakso on tallessa)", st == 204 and jf_state()["poistetut_kansiot"] == [], jf_state()["poistetut_kansiot"])
    st, _, _ = b.api("DELETE", f"/api/livetv/recordings/{j2}", csrf=csrf)
    check("viimeisen jakson jälkeen tyhjä sarjakansio poistetaan", st == 204 and jf_state()["poistetut_kansiot"] == ["/tallenteet/Series/Koesarja"], jf_state()["poistetut_kansiot"])
    v1 = jf_ctl("/_test/livetv/recording", {"name": "Muualla S01E01", "kind": "Episode", "series": "Muualla", "path": "/media/sarjat/Muualla/Season 1/Muualla S01E01.mkv"})["Id"]
    st, _, _ = b.api("DELETE", f"/api/livetv/recordings/{v1}", csrf=csrf)
    check("tallennuskansion ulkopuolista sarjaa ei poisteta", st >= 500 and jf_state()["poistetut_kansiot"] == ["/tallenteet/Series/Koesarja"], (st, jf_state()["poistetut_kansiot"]))

    print()
    if FAILS:
        print(f"VIRHEITÄ {len(FAILS)}: {FAILS}")
        sys.exit(1)
    print("Tallenteiden tunnistus OK")


if __name__ == "__main__":
    main()
