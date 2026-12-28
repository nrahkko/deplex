#!/usr/bin/env python3
"""Elokuvat ja Sarjat -näkymä televisioihin: järjestys, kategoria ja ikäryhmä (0.43.0).

  N1. Järjestykset molempiin suuntiin, puuttuva tieto viimeisenä, sivutus ilman tuplia tai aukkoja
  N2. Kategoria ja yhdistelmä (molemmat lajityypit), ikäryhmät, valintojen määrät täsmäävät tuloksiin;
      lajityypit ja ikärajat myös muiden maiden tiedoilla (Komödie, Skräck, 科幻, FSK-16, GB-12A)
  N3. Virheelliset arvot 400, ilman istuntoa 401
  N4. Lapsiprofiili ei näe kiellettyä millään yhdistelmällä; ikärajan muutos näkyy heti
Ajetaan puhtaaseen tietokantaan (aja_testit.sh).
"""
import os
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import FAILS, Browser, check, jf_ctl, ydin_log_count  # noqa: E402
from henkilot_testi import gid, kirjaudu  # noqa: E402

TICKS = 10_000_000
UUDET = [
    # nimi, ikäraja, lajityypit, vuosi, minuutit, arvosana
    ("nk-ice", "Nk Jääkausi", "K-7", ["Animaatio", "Perhe"], 2002, 81, 7.5),
    ("nk-pg13", "Nk Rengas", "PG-13", ["Fantasia", "Seikkailu"], 2001, 208, 8.4),
    ("nk-r", "Nk Omen", "R", ["Kauhu"], 1976, 111, 7.3),
    ("nk-rk", "Nk Kauhukomedia", "R", ["Kauhu", "Comedy"], 1992, 85, None),
    ("nk-18", "Nk Saha", "K-18", ["Kauhu"], 2004, 103, 7.4),
    ("nk-ilman", "Nk Pieni merenneito 2", None, ["Animaatio", "Perhe"], None, 75, None),
    ("nk-scifi", "Nk Avaruuskomedia", "K-12", ["Science fiction", "Komedia"], 1999, 102, 7.2),
    ("nk-de", "Nk Weltraumkomödie", "FSK-16", ["Komödie", "Science Fiction"], 2010, 95, 6.1),
    ("nk-sv", "Nk Skräckfilmen", "GB-12A", ["Skräck"], 2011, 96, 6.2),
    ("nk-zh", "Nk Liulang diqiu", "PG-13", ["科幻", "冒险"], 2019, 125, 7.9),
]


def kaikki(b, lib, **q):
    """Selaa näkymän loppuun kuten televisio (`next`)."""
    out, alku, sivut = [], 0, 0
    while alku is not None and sivut < 200:
        osat = "&".join([f"start={alku}"] + [f"{k}={v}" for k, v in q.items()])
        st, r, _ = b.api("GET", f"/api/nakyma/{lib}?{osat}")
        if st != 200:
            return st, r
        out += r["items"]
        alku, sivut = r["next"], sivut + 1
    return r["total"], out


def main():
    end = time.time() + 30
    while ydin_log_count("Jellyfin valmiina") < 1 and time.time() < end:
        time.sleep(0.3)
    for avain, nimi, raja, lajit, vuosi, kesto, arvo in UUDET:
        jf_ctl("/_test/lisaa", dict(avain=avain, kentat=dict(Name=nimi, SortName=nimi, Type="Movie", Library="Elokuvat", ProductionYear=vuosi,
                                    OfficialRating=raja, CommunityRating=arvo, RunTimeTicks=kesto * 60 * TICKS, Container="webm", Media="webm",
                                    Overview="", Genres=lajit, DateCreated="2026-12-01T10:00:00Z")))
    a, me = kirjaudu("testi-sub-aino", "Aino Testi", ["role-admin"])
    csrf = me["csrf"]
    _, libs, _ = a.api("GET", "/api/libraries")
    lib = {l["name"]: l["id"] for l in libs["libraries"]}
    ELO, SAR = lib["Elokuvat"], lib["Sarjat"]
    nk = lambda l: [i["name"][3:] for i in l if i["name"].startswith("Nk ")]

    print("N1. Järjestys")
    n, l = kaikki(a, ELO)
    ids = [i["id"] for i in l]
    check("koko kirjasto kerran", n == len(ids) == len(set(ids)) and n >= len(UUDET), (n, len(ids)))
    check("oletus nimi A–Ö", nk(l) == sorted(nk(l), key=str.lower), nk(l))
    _, l2 = kaikki(a, ELO, limit=2)
    check("pieni sivukoko: sama järjestys", [i["id"] for i in l2] == ids)
    check("nimi Ö–A", [i["id"] for i in kaikki(a, ELO, order="desc")[1]] == ids[::-1])
    check("pituus: pisin ensin", nk(kaikki(a, ELO, sort="length")[1])[:3] == ["Rengas", "Liulang diqiu", "Omen"])
    check("pituus: lyhin ensin", nk(kaikki(a, ELO, sort="length", order="asc")[1])[0] == "Pieni merenneito 2")
    vuosi = nk(kaikki(a, ELO, sort="year")[1])
    check("vuosi: uusin ensin, puuttuva viimeisenä", vuosi[0] == "Liulang diqiu" and vuosi[-1] == "Pieni merenneito 2", vuosi)
    vuosi = nk(kaikki(a, ELO, sort="year", order="asc")[1])
    check("vuosi: vanhin ensin, puuttuva yhä viimeisenä", vuosi[0] == "Omen" and vuosi[-1] == "Pieni merenneito 2", vuosi)
    arvo = nk(kaikki(a, ELO, sort="rating")[1])
    check("arvostelu: paras ensin", arvo[0] == "Rengas" and set(arvo[-2:]) == {"Pieni merenneito 2", "Kauhukomedia"}, arvo)
    st, r, _ = a.api("GET", f"/api/nakyma/{ELO}?start=99999")
    check("alku lopun yli: tyhjä", st == 200 and r["items"] == [] and r["next"] is None, (st, r))
    n, s = kaikki(a, SAR, sort="length")
    check("sarjat: vain sarjoja, pituus jaksoista", n == len(s) > 0 and all(i["type"] == "series" for i in s), n)

    print("N2. Kategoria ja ikä")
    check("scifi-komedia: molemmat, myös saksaksi", nk(kaikki(a, ELO, kategoria="scifi-komedia")[1]) == ["Avaruuskomedia", "Weltraumkomödie"])
    check("scifi: suomi, saksa ja kiina", nk(kaikki(a, ELO, kategoria="scifi")[1]) == ["Avaruuskomedia", "Liulang diqiu", "Weltraumkomödie"])
    check("kauhu: suomi ja ruotsi", nk(kaikki(a, ELO, kategoria="kauhu")[1]) == ["Kauhukomedia", "Omen", "Saha", "Skräckfilmen"])
    check("englanninkielinen lajityyppi mukana", nk(kaikki(a, ELO, kategoria="kauhukomedia")[1]) == ["Kauhukomedia"])
    check("lapset", nk(kaikki(a, ELO, ika="lapset")[1]) == ["Jääkausi"])
    check("perhe ilman R-elokuvia", nk(kaikki(a, ELO, ika="perhe")[1]) == ["Jääkausi"])
    check("aikuisen kanssa", nk(kaikki(a, ELO, ika="aikuisen-kanssa")[1]) == ["Kauhukomedia", "Omen"])
    check("k18", "Saha" in nk(kaikki(a, ELO, ika="k18")[1]) and "Omen" not in nk(kaikki(a, ELO, ika="k18")[1]))
    check("kaikki yhdessä", nk(kaikki(a, ELO, ika="aikuisen-kanssa", kategoria="kauhu", sort="year")[1]) == ["Kauhukomedia", "Omen"])
    st, v, _ = a.api("GET", f"/api/nakyma/{ELO}/valinnat")
    check("valintojen määrät täsmäävät", st == 200 and v["total"] == len(ids)
          and all(kaikki(a, ELO, kategoria=k["id"])[0] == k["count"] > 0 for k in v["kategoriat"])
          and all(kaikki(a, ELO, ika=k["id"])[0] == k["count"] > 0 for k in v["iat"]), v)
    check("tyhjiä ei tarjota", "romanttinen-komedia" not in [k["id"] for k in v["kategoriat"]])

    print("N3. Virheet")
    for q in ("sort=random", "order=ylos", "kategoria=olematon", "ika=vauvat"):
        st, _, _ = a.api("GET", f"/api/nakyma/{ELO}?{q}")
        check(f"{q} → 400", st == 400, st)
    check("huono kirjasto → 400", a.api("GET", "/api/nakyma/..%2f")[0] in (400, 404))
    check("ilman istuntoa 401", Browser().api("GET", f"/api/nakyma/{ELO}")[0] == 401)

    print("N4. Lapsiprofiili")
    runko = {"name": "Lapsi Näkymä", "kind": "child", "maxRating": "7", "allowedLibraries": [ELO, SAR]}
    st, lapsi, _ = a.api("POST", "/api/profiles", runko, csrf=csrf)
    check("lapsiprofiili luotu", st == 200, (st, lapsi))
    oid = me["ownerId"]

    def lapsena():
        a.api("POST", "/api/session/profile", {"profileId": lapsi["id"]}, csrf=csrf)
        _, l = kaikki(a, ELO)
        yhd = set()
        for k in ("kauhu", "kauhukomedia", "fantasia", "animaatio", "scifi"):
            yhd |= set(nk(kaikki(a, ELO, kategoria=k)[1]))
        for k in ("lapset", "teinit", "perhe", "aikuisen-kanssa", "k18"):
            yhd |= set(nk(kaikki(a, ELO, ika=k)[1]))
        _, v, _ = a.api("GET", f"/api/nakyma/{ELO}/valinnat")
        kohde = a.api("GET", f"/api/items/{gid('nk-r')}")[0]
        a.api("POST", "/api/session/profile", {"profileId": oid}, csrf=csrf)
        return set(nk(l)), yhd, [k["id"] for k in v["iat"]], v["total"], kohde

    nak, yhd, iat, yht, kohde = lapsena()
    check("raja 7: vain Jääkausi", nak == {"Jääkausi"} and yhd <= nak, (nak, yhd))
    check("K-18 ja aikuisen kanssa eivät ole valikossa", not {"k18", "aikuisen-kanssa"} & set(iat), iat)
    check("määrä on lapsen oma, ei koko kirjaston", 0 < yht < len(ids), (yht, len(ids)))
    check("R-elokuvan sivu ei aukea", kohde in (403, 404), kohde)
    st, p, _ = a.api("PATCH", f"/api/profiles/{lapsi['id']}", {**runko, "maxRating": "12"}, csrf=csrf)
    check("ikäraja 12", st == 200 and p["maxRating"] == "12", (st, p))
    nak, yhd, iat, _, _ = lapsena()
    check("ikärajan muutos näkyy heti (luettelo ei jää muistiin)", "Avaruuskomedia" in nak and "Omen" not in nak | yhd, (nak, yhd))
    _, l = kaikki(a, ELO)
    check("pääprofiilin luettelo ennallaan", [i["id"] for i in l] == ids)

    print(f"\n{len(FAILS)} virhettä")
    sys.exit(1 if FAILS else 0)


if __name__ == "__main__":
    main()
