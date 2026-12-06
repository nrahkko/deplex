#!/usr/bin/env python3
"""Omat arviot, suositukset ja yksityisyys (1.4, päätös 3.12.2026; suunnitelma 4.4, P1 = A).

  A1. Arvio: peukut, poisto, vain elokuvat ja sarjat, virheelliset arvot, lapsi ei arvioi näkymätöntä, versiot jakavat
      arvion, toinen profiili ei näe, pyyntölokissa ei kohteen tunnistetta
  A2. Suositukset: Sinulle (tykätyn kaltaiset; alas peukutetut ja arvioidut pois; enintään kaksi samalta ohjaajalta),
      Koska tykkäsit -rivi, vanhentunut tulos heti ja uusi taustalla (1.4.1), lapsi: katselu ilman arvioita
      (Koska katsoit), ikäraja ja kirjastot
  A3. Keruu pois: ei rivejä, ei katselukirjauksia, piilotettu ylläpidon tilastoista ja Jellyfin-historiasta,
      ylläpitäjä näkee vain määrän; takaisin päälle
  A4. Poista katseludata: tilastorivit ja suositusten nollaus (Jellyfin-historia alkaa alusta), arviot valinnaisesti,
      katselukohdat taustalla (jaksot sarjoittain), Oma lista säilyy
  A5. Lapsiprofiili: pääprofiili muuttaa, lapsi ei itse; aikuisen asetuksia pääprofiili ei muuta
  A6. Profiilin poisto poistaa arviot ja asetukset; omien etusivumääritysten migraatio (Sinulle ja Koska)
Ajetaan puhtaaseen tietokantaan ympäristössä, jossa suositusten piirteet kootaan tiheään (aja_v140_osajoukko.sh):
DEPLEX_SUOSITUS_ALKU_S=1 DEPLEX_SUOSITUS_VALI_S=2 DEPLEX_SUOSITUS_VAIHTELU=0 DEPLEX_SUOSITUS_VALIMUISTI_S=0.
"""
import datetime
import hashlib
import json
import os
import subprocess
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import FAILS, check, jf_ctl, jf_state, ydin_log_count  # noqa: E402
from etatoisto_testi import login_owner, psql, user  # noqa: E402

JUURI = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
LOKI = os.path.join(os.environ.get("LOKI", "/tmp/media-testi"), "ydin.log")
IPHONE = ("Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) "
          "Version/18.0 Mobile/15E148 Safari/604.1")


def gid(key):
    return hashlib.md5(key.encode()).hexdigest()


def odota(ehto, timeout=15, vali=0.3):
    end = time.time() + timeout
    while time.time() < end:
        if ehto():
            return True
        time.sleep(vali)
    return False


def nyt_iso(delta_s=0):
    t = datetime.datetime.now(datetime.timezone.utc) + datetime.timedelta(seconds=delta_s)
    return t.strftime("%Y-%m-%dT%H:%M:%S.0000000Z")


def jf_kayttaja(profiili_id):
    return "p-" + profiili_id.replace("-", "")[:12]


def katsottu(profiili_id, item, delta_s=0, **muut):
    jf_ctl("/_test/userdata", {"user": jf_kayttaja(profiili_id), "id": item,
                               "fields": {"Played": True, "PlayCount": 1, "LastPlayedDate": nyt_iso(delta_s), **muut}})


def elokuva(avain, nimi, tmdb, genret, ohjaaja, nayttelijat, vuosi, ika="K-12", kieli=None, arvosana=7.0):
    kentat = {"Name": nimi, "Type": "Movie", "Library": "Elokuvat", "ProductionYear": vuosi, "OfficialRating": ika,
              "CommunityRating": arvosana, "RunTimeTicks": 20 * 60 * 10_000_000, "Container": "webm", "Media": "webm",
              "DateCreated": "2026-12-01T10:00:00Z", "Genres": genret, "ProviderIds": {"Tmdb": tmdb},
              "AudioLangs": [kieli] if kieli else []}
    ihmiset = [[ohjaaja, "Director", None]] + [[n, "Actor", "Rooli"] for n in nayttelijat]
    jf_ctl("/_test/lisaa", {"avain": avain, "kentat": kentat, "ihmiset": ihmiset})
    return gid(avain)


def koti(b):
    st, js, _ = b.api("GET", "/api/home")
    assert st == 200, (st, js)
    return js


def rivi(home, kind):
    return next((r for r in home["rows"] if r["kind"] == kind), None)


def ids(r):
    return [i["id"] for i in (r or {}).get("items", [])]


def arvioi(b, csrf, item, arvo):
    st, js, _ = b.api("PUT", "/api/me/arvio", {"itemId": item, "arvo": arvo}, csrf=csrf)
    return st, js


def report(b, csrf, event, item, pos_s=0):
    st, _, _ = b.api("POST", "/api/playback/report", {"event": event, "itemId": item, "positionTicks": pos_s * 10_000_000,
                                                      "isPaused": False, "playMethod": "DirectPlay"},
                     csrf=csrf, extra={"User-Agent": IPHONE, "X-Real-Ip": "198.51.100.34"})
    return st


def indeksi_uusittu():
    """Odottaa, että suositusten piirteet kootaan kahdesti tästä hetkestä (testikohteet varmasti mukana)."""
    alku = ydin_log_count("suositusten piirteet koottu")
    return odota(lambda: ydin_log_count("suositusten piirteet koottu") >= alku + 2, timeout=20)


def main():
    end = time.time() + 30
    while ydin_log_count("Jellyfin valmiina") < 1 and time.time() < end:
        time.sleep(0.3)
    user("testi-sub-aino", "Aino Testi", ["role-admin"])
    a, me = login_owner()
    csrf, omistaja = me["csrf"], me["ownerId"]
    _, libs, _ = a.api("GET", "/api/libraries")
    lib = {l["name"]: l["id"] for l in libs["libraries"]}

    def valitse(profiili):
        st, js, _ = a.api("POST", "/api/session/profile", {"profileId": profiili}, csrf=csrf)
        assert st == 200, (st, js)

    # Testikirjasto: kauhu (1980-luku, korea) ja romantiikka (2010-luku, ranska), yksi kauhusarja ja versiot.
    k1 = elokuva("t-k1", "Kauhu A", "9101", ["Kauhu", "Jännitys"], "ohjaaja-k", ["nayttelija-k1", "nayttelija-k2"], 1984, kieli="kor")
    k2 = elokuva("t-k2", "Kauhu B", "9102", ["Kauhu", "Jännitys"], "ohjaaja-k", ["nayttelija-k1"], 1986, kieli="kor")
    k3 = elokuva("t-k3", "Kauhu C", "9103", ["Kauhu"], "ohjaaja-k2", ["nayttelija-k2"], 1987, kieli="kor")
    k4 = elokuva("t-k4", "Kauhu D", "9104", ["Kauhu", "Jännitys"], "ohjaaja-k", ["nayttelija-k2"], 1985, ika="K-18", kieli="kor",
                 arvosana=5.0)
    r1 = elokuva("t-r1", "Romanssi A", "9201", ["Romantiikka", "Komedia"], "ohjaaja-r", ["nayttelija-r1"], 2010, kieli="fra")
    r2 = elokuva("t-r2", "Romanssi B", "9202", ["Romantiikka", "Komedia"], "ohjaaja-r", ["nayttelija-r1", "nayttelija-r2"], 2012, kieli="fra")
    r3 = elokuva("t-r3", "Romanssi C", "9203", ["Romantiikka"], "ohjaaja-r2", ["nayttelija-r2"], 2014, kieli="fra")
    v1 = elokuva("t-v1", "Versioelokuva", "9401", ["Seikkailu"], "ohjaaja-v", ["nayttelija-v"], 2001)
    v2 = elokuva("t-v2", "Versioelokuva", "9401", ["Seikkailu"], "ohjaaja-v", ["nayttelija-v"], 2001)
    jf_ctl("/_test/lisaa", {"avain": "t-ks", "kentat": {"Name": "Kauhusarja", "Type": "Series", "Library": "Sarjat", "ProductionYear": 1990,
                                                        "OfficialRating": "K-12", "IsFolder": True, "Genres": ["Kauhu"],
                                                        "ProviderIds": {"Tvdb": "9301"}, "DateCreated": "2026-12-01T10:00:00Z"},
                            "ihmiset": [["ohjaaja-k", "Director", None], ["nayttelija-k1", "Actor", "Rooli"]]})
    ks = gid("t-ks")
    m1, m2, m3, m4, e1, s1 = gid("m1"), gid("m2"), gid("m3"), gid("m4"), gid("e1"), gid("s1")
    check("suositusten piirteet koottu testikirjastosta", indeksi_uusittu(), ydin_log_count("suositusten piirteet koottu"))

    print("A1. Arvio")
    st, js = arvioi(a, csrf, k1, 2)
    check("rakastin", st == 200 and js == {"itemId": k1, "arvo": 2}, (st, js))
    st, js, _ = a.api("GET", f"/api/items/{k1}")
    check("kohteen sivulla oma arvio", st == 200 and js.get("omaArvio") == 2, js.get("omaArvio"))
    st, js, _ = a.api("GET", f"/api/items/{e1}")
    check("jaksolla ei arviokenttää", st == 200 and "omaArvio" not in js, list(js))
    st, js, _ = a.api("GET", f"/api/items/{s1}")
    check("sarjalla arviokenttä (ei arviota)", st == 200 and "omaArvio" in js and js["omaArvio"] is None, js.get("omaArvio"))
    check("jaksoa ei arvioida", arvioi(a, csrf, e1, 1)[0] == 400)
    check("arvo 3 ei kelpaa", arvioi(a, csrf, k1, 3)[0] == 400)
    check("arvo 0 ei kelpaa", arvioi(a, csrf, k1, 0)[0] == 400)
    check("virheellinen tunniste", arvioi(a, csrf, "../x", 1)[0] == 400)
    st, _ = arvioi(a, csrf, k1, None)
    st2, js, _ = a.api("GET", f"/api/items/{k1}")
    check("arvio pois", st == 200 and js["omaArvio"] is None and psql(f"select count(*) from arvio where item_id = '{k1}'") == "0", js.get("omaArvio"))
    arvioi(a, csrf, v1, 1)
    st, js, _ = a.api("GET", f"/api/items/{v2}")
    check("saman elokuvan toinen versio näyttää arvion", js.get("omaArvio") == 1, js.get("omaArvio"))
    arvioi(a, csrf, v2, -1)
    check("teoksella yksi arvio", psql("select count(*) || '|' || min(arvo) from arvio where avain = 'elokuva:tmdb:9401'") == "1|-1",
          psql("select item_id, arvo from arvio where avain = 'elokuva:tmdb:9401'"))
    st, js, _ = a.api("GET", f"/api/items/{v1}")
    check("ensimmäinen versio näyttää uuden arvion", js.get("omaArvio") == -1, js.get("omaArvio"))
    check("arvo sarjalle", arvioi(a, csrf, ks, 1)[0] == 200 and psql(f"select laji from arvio where item_id = '{ks}'") == "sarja")
    arvioi(a, csrf, ks, None)
    arvioi(a, csrf, k1, 2)
    arvioi(a, csrf, r1, -1)
    with open(LOKI, encoding="utf-8", errors="replace") as f:
        rivit = [r for r in f if "/api/me/arvio" in r]
    check("pyyntölokissa vain polku ilman kohdetta", rivit and not any(k1 in r or r1 in r or v1 in r for r in rivit), rivit[:2])

    _, maija, _ = a.api("POST", "/api/profiles", {"name": "Liisa", "kind": "adult", "avatarColor": "#5b8def", "allowedLibraries": []}, csrf=csrf)
    _, lapsi, _ = a.api("POST", "/api/profiles", {"name": "Lapsi", "kind": "child", "maxRating": "12", "avatarColor": "#4caf50",
                                                   "allowedLibraries": [lib["Elokuvat"]]}, csrf=csrf)
    valitse(maija["id"])
    st, js, _ = a.api("GET", f"/api/items/{k1}")
    check("toinen profiili ei näe arviota", st == 200 and js["omaArvio"] is None, js.get("omaArvio"))
    home = koti(a)
    check("ilman arvioita ja katselua ei suositusrivejä", rivi(home, "sinulle") is None and rivi(home, "koska") is None
          and {"row": {"kind": "sinulle"}, "reason": "empty"} in home["hidden"], [r["kind"] for r in home["rows"]])
    valitse(lapsi["id"])
    check("lapsi ei arvioi ikärajan ylittävää", arvioi(a, csrf, k4, 1)[0] == 404, arvioi(a, csrf, k4, 1))
    valitse(omistaja)

    print("A2. Suositukset")
    home = koti(a)
    sinulle = ids(rivi(home, "sinulle"))
    check("Sinulle: tykätyn kaltaisin ensin", sinulle[:1] == [k2], sinulle)
    check("Sinulle: arvioidut pois", k1 not in sinulle and r1 not in sinulle, sinulle)
    check("Sinulle: alas peukutetun kaltaiset pois", not ({r2, r3, m2} & set(sinulle)), sinulle)
    check("Sinulle: muut kauhuelokuvat (pääprofiilille myös K-18)", {k3, k4} <= set(sinulle), sinulle)
    check("Sinulle: enintään kaksi samalta ohjaajalta", ks not in sinulle, sinulle)
    check("Sinulle-rivin otsikko ja tyyppi", rivi(home, "sinulle")["title"] == "Sinulle", rivi(home, "sinulle"))
    ko = rivi(home, "koska")
    check("Koska tykkäsit: siemen ja otsikko", ko and ko["seed"] == {"id": k1, "name": "Kauhu A", "type": "movie", "syy": "tykkasit"}
          and ko["title"] == "Koska tykkäsit: Kauhu A", ko and {k: ko[k] for k in ("title", "seed")})
    check("Koska tykkäsit: samankaltaiset, sarja mukana", ko and ids(ko)[:1] == [k2] and ks in ids(ko) and k1 not in ids(ko), ids(ko))
    order = [r["kind"] for r in home["rows"]]
    check("oletusjärjestys: Sinulle ennen Oma listaa, Koska sen jälkeen", order.index("sinulle") < order.index("koska"), order)
    # 1.4.1: vanhentunut tulos heti, uusi taustalla (välimuisti 0 s testissä). Katselu ei tyhjennä välimuistia.
    katsottu(omistaja, k3)
    check("katselun jälkeen ensin edellinen tulos (etusivu ei odota laskentaa)", k3 in ids(rivi(koti(a), "sinulle")))
    time.sleep(1.0)
    check("taustalla laskettu tulos seuraavalla latauksella", k3 not in ids(rivi(koti(a), "sinulle")))
    katsottu(omistaja, k3, Played=False, PlayCount=0, LastPlayedDate=None)  # muut osat olettavat k3:n katsomattomaksi

    valitse(lapsi["id"])
    katsottu(lapsi["id"], k1)
    home = koti(a)
    lsinulle = ids(rivi(home, "sinulle"))
    check("lapsi: katsotun kaltaiset", k2 in lsinulle and k3 in lsinulle, lsinulle)
    check("lapsi: ikäraja pätee", k4 not in lsinulle and m3 not in lsinulle, lsinulle)
    check("lapsi: vain sallitut kirjastot (ei sarjoja)", ks not in lsinulle, lsinulle)
    check("lapsi: katsottu ei suosituksissa", k1 not in lsinulle, lsinulle)
    lko = rivi(home, "koska")
    check("lapsi: Koska katsoit", lko and lko["seed"]["syy"] == "katsoit" and lko["title"] == "Koska katsoit: Kauhu A"
          and k4 not in ids(lko) and ks not in ids(lko), lko and (lko["title"], ids(lko)))
    st, js = arvioi(a, csrf, k2, 1)
    check("lapsi arvioi oman", st == 200)
    valitse(omistaja)
    st, js, _ = a.api("GET", f"/api/items/{k2}")
    check("lapsen arvio ei näy pääprofiilille", js["omaArvio"] is None, js.get("omaArvio"))

    print("A3. Keruu pois")
    check("katselu kirjataan", report(a, csrf, "start", m1) == 204 and odota(
        lambda: psql(f"select count(*) from katselu where profile_id = '{omistaja}'") == "1"))
    report(a, csrf, "stop", m1, 90)
    st, tila, _ = a.api("GET", "/api/me/yksityisyys")
    check("oletus: keruu päällä", st == 200 and tila["keruuPois"] is False and tila["muokattavissa"] is True and tila["lapsi"] is False
          and tila["maarat"]["arviot"] == 3 and tila["maarat"]["tilastot"] == 1 and tila["poisto"] is None, tila)
    _, stats, _ = a.api("GET", "/api/admin/tilastot?jakso=kaikki")
    check("tilastoissa profiili", any(p["profiili"] == "Aino Testi" for p in stats["profiilit"]) and stats["tallennus"]["keruuPois"] == 0,
          stats["profiilit"])
    katsottu(omistaja, m4, -3600)
    _, hist, _ = a.api("GET", "/api/admin/tilastot/historia")
    check("Jellyfin-historiassa profiili", any(p["profiili"] == "Aino Testi" for p in hist["profiilit"]), hist["profiilit"])
    st, tila, _ = a.api("PUT", "/api/me/yksityisyys", {"keruuPois": True}, csrf=csrf)
    check("keruu pois", st == 200 and tila["keruuPois"] is True, (st, tila))
    home = koti(a)
    check("ei suosituksia", rivi(home, "sinulle") is None and rivi(home, "koska") is None, [r["kind"] for r in home["rows"]])
    report(a, csrf, "start", m2)
    time.sleep(1.0)
    report(a, csrf, "stop", m2, 30)
    time.sleep(0.6)
    check("katselua ei kirjata", psql(f"select count(*) from katselu where profile_id = '{omistaja}'") == "1"
          and psql(f"select count(*) from katselu where item_id = '{m2}'") == "0")
    _, stats, _ = a.api("GET", "/api/admin/tilastot?jakso=kaikki")
    check("tilastoissa ei profiilia, ei aiempiakaan", not any(p["profiili"] == "Aino Testi" for p in stats["profiilit"])
          and not any(x["profiili"] == "Aino Testi" for x in stats["aikajana"]) and stats["yhteenveto"]["kerrat"] == 0, stats["profiilit"])
    check("ylläpitäjä näkee vain määrän", stats["tallennus"]["keruuPois"] == 1, stats["tallennus"])
    _, hist, _ = a.api("GET", "/api/admin/tilastot/historia")
    check("Jellyfin-historiassa ei profiilia", not any(p["profiili"] == "Aino Testi" for p in hist["profiilit"]) and hist["keruuPois"] == 1,
          hist["profiilit"])
    st, tila, _ = a.api("PUT", "/api/me/yksityisyys", {"keruuPois": False}, csrf=csrf)
    _, stats, _ = a.api("GET", "/api/admin/tilastot?jakso=kaikki")
    check("keruu takaisin: profiili näkyy taas", tila["keruuPois"] is False and any(p["profiili"] == "Aino Testi" for p in stats["profiilit"]),
          stats["profiilit"])
    takaisin = ids(rivi(koti(a), "sinulle"))
    check("keruu takaisin: suositukset", takaisin[:1] == [k2], takaisin)

    print("A4. Poista katseludata")
    a.api("POST", f"/api/items/{m4}/favorite", csrf=csrf)
    a.api("POST", f"/api/items/{e1}/played", csrf=csrf)
    report(a, csrf, "start", m1)
    report(a, csrf, "stop", m1, 120)
    # Kirjaus tehdään taustajonossa: odotetaan rivi ennen määriä.
    odota(lambda: psql(f"select count(*) from katselu where profile_id = '{omistaja}'") == "2")
    st, tila, _ = a.api("GET", "/api/me/yksityisyys")
    check("määrät ikkunaan", tila["maarat"]["tilastot"] == 2 and tila["maarat"]["arviot"] == 3 and (tila["maarat"]["katselukohdat"] or 0) >= 3,
          tila["maarat"])
    st, js, _ = a.api("POST", "/api/me/yksityisyys/poista", {}, csrf=csrf)
    check("poisto: tilastorivit", st == 200 and js["poistettu"] == {"tilastot": 2, "arviot": 0} and js["katselukohdat"] is None, (st, js))
    check("tilastorivit poissa, arviot jäivät", psql(f"select count(*) from katselu where profile_id = '{omistaja}'") == "0"
          and psql(f"select count(*) from arvio where profile_id = '{omistaja}'") == "3")
    check("nollaushetki kirjattu", psql(f"select nollattu is not null from yksityisyys where profile_id = '{omistaja}'") == "t")
    _, hist, _ = a.api("GET", "/api/admin/tilastot/historia")
    oma = next((p for p in hist["profiilit"] if p["profiili"] == "Aino Testi"), None)
    check("Jellyfin-historia alkaa alusta", oma is not None and oma["elokuvia"] == 0 and oma["jaksoja"] == 0, oma)
    katsottu(omistaja, m2, 60)
    a.api("PUT", "/api/me/yksityisyys", {"keruuPois": False}, csrf=csrf)  # tyhjentää historian välimuistin
    _, hist, _ = a.api("GET", "/api/admin/tilastot/historia")
    oma = next((p for p in hist["profiilit"] if p["profiili"] == "Aino Testi"), None)
    check("nollauksen jälkeen katsottu näkyy", oma is not None and oma["elokuvia"] == 1, oma)
    check("arviot jäivät: suositukset jatkuvat", ids(rivi(koti(a), "sinulle"))[:1] == [k2])
    st, js, _ = a.api("POST", "/api/me/yksityisyys/poista", {"arviot": True, "katselukohdat": True}, csrf=csrf)
    check("poisto: arviot ja katselukohdat", st == 200 and js["poistettu"]["arviot"] == 3 and js["katselukohdat"] is True, (st, js))
    check("nollaus valmistuu", odota(lambda: (a.api("GET", "/api/me/yksityisyys")[1]["poisto"] or {}).get("kaynnissa") is False))
    st, tila, _ = a.api("GET", "/api/me/yksityisyys")
    p = tila["poisto"]
    check("nollauksen tila", p["tehty"] == p["yhteensa"] and p["yhteensa"] >= 3 and p["virheita"] == 0 and p["valmis"], p)
    log = jf_state()["unplayed_log"]
    nollatut = {x["id"] for x in log}
    check("jaksot sarjoittain, elokuvat itse", s1 in nollatut and e1 not in nollatut and {m1, m2, m4} <= nollatut, log[-10:])
    _, i1, _ = a.api("GET", f"/api/items/{m1}")
    _, i2, _ = a.api("GET", f"/api/items/{m2}")
    _, j1, _ = a.api("GET", f"/api/items/{e1}")
    _, i4, _ = a.api("GET", f"/api/items/{m4}")
    check("katsottu-merkinnät ja kohdat pois", not i2["userData"]["played"] and not j1["userData"]["played"]
          and not i1["userData"].get("positionTicks"), (i2["userData"], j1["userData"], i1["userData"]))
    check("Oma lista säilyi", i4["userData"]["favorite"] is True, i4["userData"])
    check("arviot poissa", psql(f"select count(*) from arvio where profile_id = '{omistaja}'") == "0" and i1.get("omaArvio") is None)
    check("ei signaaleja: ei suosituksia", rivi(koti(a), "sinulle") is None)
    check("lokissa ei profiilin tietoja", ydin_log_count("profiilin katseludata poistettu") == 2)

    print("A5. Lapsiprofiili")
    st, js, _ = a.api("GET", f"/api/profiles/{lapsi['id']}/yksityisyys")
    check("pääprofiili näkee lapsen asetuksen", st == 200 and js["lapsi"] is True and js["muokattavissa"] is True
          and js["maarat"]["arviot"] == 1, (st, js))
    st, js, _ = a.api("PUT", f"/api/profiles/{lapsi['id']}/yksityisyys", {"keruuPois": True}, csrf=csrf)
    check("pääprofiili kytkee lapsen keruun pois", st == 200 and js["keruuPois"] is True, (st, js))
    st, js, _ = a.api("GET", f"/api/profiles/{maija['id']}/yksityisyys")
    check("aikuisen asetusta pääprofiili ei muuta", st == 403, (st, js))
    st, js, _ = a.api("POST", f"/api/profiles/{maija['id']}/yksityisyys/poista", {}, csrf=csrf)
    check("aikuisen dataa pääprofiili ei poista", st == 403, (st, js))
    valitse(lapsi["id"])
    st, js, _ = a.api("GET", "/api/me/yksityisyys")
    check("lapsi näkee tilan, ei muuta", st == 200 and js["keruuPois"] is True and js["muokattavissa"] is False, js)
    check("lapsi ei muuta itse", a.api("PUT", "/api/me/yksityisyys", {"keruuPois": False}, csrf=csrf)[0] == 403)
    check("lapsi ei poista itse", a.api("POST", "/api/me/yksityisyys/poista", {}, csrf=csrf)[0] == 403)
    check("lapsella ei suosituksia", rivi(koti(a), "sinulle") is None)
    st, js, _ = a.api("GET", f"/api/profiles/{lapsi['id']}/yksityisyys")
    check("lapsi ei pääse hallintaan", st == 403, st)
    valitse(maija["id"])
    st, js, _ = a.api("PUT", "/api/me/yksityisyys", {"keruuPois": True}, csrf=csrf)
    check("aikuinen muuttaa omansa", st == 200 and js["keruuPois"] is True, (st, js))
    valitse(omistaja)
    st, js, _ = a.api("POST", f"/api/profiles/{lapsi['id']}/yksityisyys/poista", {"arviot": True}, csrf=csrf)
    check("pääprofiili poistaa lapsen arviot", st == 200 and js["poistettu"]["arviot"] == 1, (st, js))

    print("A6. Profiilin poisto ja migraatio")
    valitse(maija["id"])
    arvioi(a, csrf, k3, 2)
    valitse(omistaja)
    st, _, _ = a.api("DELETE", f"/api/profiles/{maija['id']}", csrf=csrf)
    check("profiilin poisto poistaa arviot ja asetuksen", st == 200
          and psql(f"select count(*) from arvio where profile_id = '{maija['id']}'") == "0"
          and psql(f"select count(*) from yksityisyys where profile_id = '{maija['id']}'") == "0")
    st, js, _ = a.api("PUT", "/api/me/etusivu", {"rows": [{"kind": "resume"}, {"kind": "uutuudet"}, {"kind": "favorites"},
                                                         {"kind": "latest", "library": lib["Elokuvat"]}]}, csrf=csrf)
    check("oma määritys ilman suosituksia", st == 200, (st, js))
    sql = open(os.path.join(JUURI, "crates/core-api/migrations/0034_arviot.sql")).read()
    with open("/tmp/arviot_migraatio.sql", "w") as f:
        f.write(sql[sql.index("update profile_home"):])
    for _ in range(2):
        subprocess.run(["su", "postgres", "-c", "psql -q -d media -f /tmp/arviot_migraatio.sql"], check=True, capture_output=True)
    st, js, _ = a.api("GET", "/api/me/etusivu")
    check("migraatio: Sinulle Uutta sinulle -rivin perään, Koska Oma listan perään, kerran",
          [r["kind"] for r in js["rows"]] == ["resume", "uutuudet", "sinulle", "favorites", "koska", "latest"], js["rows"])
    st, js, _ = a.api("PUT", "/api/me/etusivu", {"rows": [{"kind": "koska"}, {"kind": "sinulle"}]}, csrf=csrf)
    check("rivit voi valita itse", st == 200 and [r["kind"] for r in js["rows"]] == ["koska", "sinulle"], (st, js))

    if FAILS:
        print(f"\n{len(FAILS)} EPÄONNISTUI")
        sys.exit(1)
    print("\nKaikki arvio- ja suositustestit OK")


if __name__ == "__main__":
    main()
