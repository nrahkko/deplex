#!/usr/bin/env python3
"""Kuvat (1.10, päätös 6.12.2026: B) testi-Immichiä vasten.

  K1. Ilman avainta: tila (käytössä, ei avainta, ei näy), osio 404, etusivulla ei kuvariviä, valikoimassa ei kuvia
  K2. Avaimen liitto: vaatii pääprofiilin; muoto, tuntematon avain, kaikki oikeudet, kirjoitusoikeus, puuttuva oikeus
      hylätään; hyvä avain tallentuu salattuna, ei näy vastauksissa; oma etusivumääritys saa kuvarivin
  K3. Pääprofiili: aikajana (lukittu, piilotettu ja roskakori pois), kuukausi, muistot (lukittu pois), albumit (omat
      ja jaettu Perhe, tyhjä pois), henkilöt (vain nimetyt), kuva- ja videovälitys (Range), avain x-api-key-otsakkeessa
  K4. Etusivu: kuvarivi Seuraavaksi-rivin perään oletuksessa, muistot otsikkona
  K5. Muu profiili: ei näy ennen albumilupaa; luvan jälkeen vain sallittu albumi (myös jaettu), ei henkilöitä eikä
      muistoja; sallimattoman albumin ja kuvan haku 404; etusivulla Uusimmat kuvat
  K6. Immich hidas: etusivu ei odota
  K7. Avaimen poisto: muiden profiilien luvat pois, osio 404
  K8. Ilman Immichiä (DEPLEX_IMMICH_URL puuttuu): tila kaytossa=false
Ajetaan puhtaalla kannalla testipinoa vasten (TESTI_IMMICH=1): python3 tools/testi/kuvat_testi.py
"""
import json
import os
import subprocess
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import CORE, FAILS, check, request  # noqa: E402
from omat_testi import login  # noqa: E402
from peruutus_testi import core  # noqa: E402

IMMICH = ("127.0.0.1", 9980)
HYVA = "testi-immich-aino-avain-0001"


def uid(n):
    return f"00000000-0000-4000-8000-{n:012d}"


def immich(body):
    request(IMMICH, "POST", "/_test/immich", {"Content-Type": "application/json"}, body)


def immich_log():
    _, _, raw = request(IMMICH, "GET", "/_test/immich/log")
    return json.loads(raw)["log"]


def psql(sql):
    out = subprocess.run(["su", "postgres", "-c", f"psql -d media -At -c \"{sql}\""], capture_output=True, text=True)
    return out.stdout.strip()


def kuvarivi(b):
    st, home, _ = b.api("GET", "/api/home")
    assert st == 200, (st, home)
    return next((r for r in home["rows"] if r["kind"] == "kuvat"), None), home


def ids(kuvat):
    return [k["id"] for k in kuvat]


def otsake(hd, nimi):
    pairs = hd.items() if isinstance(hd, dict) else hd
    return next((v for k, v in pairs if k.lower() == nimi), None)


def main():
    immich({"reset": True})
    loki_alku = open(os.path.join(os.environ.get("LOKI", "/tmp/media-testi"), "ydin.log")).read()
    check("käynnistyksessä: Immich vastaa", "Immich vastaa" in loki_alku)
    b, me = login("testi-sub-kuvat", "Kuvat Testi", ["role-admin"])
    csrf, owner = me["csrf"], me["ownerId"]

    print("K1. Ilman avainta")
    st, t, _ = b.api("GET", "/api/kuvat")
    check("tila: käytössä, ei avainta, ei näy", st == 200 and t["kaytossa"] and not t["avain"] and not t["nakyy"]
          and t["immichUrl"] == "https://kuvat.example.test" and "memory.read" in t["oikeudet"], t)
    st, m, _ = b.api("GET", "/api/me")
    check("/api/me: kuvat ei näy", m["kuvat"] == {"kaytossa": True, "avain": False, "nakyy": False}, m.get("kuvat"))
    st, _, _ = b.api("GET", "/api/kuvat/aikajana")
    check("osio 404 ilman avainta", st == 404, st)
    rivi, _ = kuvarivi(b)
    check("etusivulla ei kuvariviä", rivi is None)
    st, et, _ = b.api("GET", "/api/me/etusivu")
    check("valikoimassa ei kuvia, oletuksessa ei kuvariviä", et["options"]["photos"] is False and all(r["kind"] != "kuvat" for r in et["rows"]), et["options"])
    st, c, _ = b.api("GET", "/api/config")
    check("config: photos", c.get("photos") is True, c)
    # Oma etusivumääritys ilman kuvariviä; kuvarivi ei kelpaa vielä.
    oma = [{"kind": "resume"}, {"kind": "nextup"}, {"kind": "favorites"}]
    st, js, _ = b.api("PUT", "/api/me/etusivu", {"rows": oma + [{"kind": "kuvat"}]}, csrf=csrf)
    check("kuvarivin tallennus ilman avainta 400", st == 400, (st, js))
    st, js, _ = b.api("PUT", "/api/me/etusivu", {"rows": oma}, csrf=csrf)
    check("oma etusivumääritys tallennettu", st == 200, (st, js))

    print("K2. Avaimen liitto")
    st, _, _ = b.api("POST", f"/api/profiles/{owner}/pin", {"pin": "2468"}, csrf=csrf)
    for avain, odotus, nimi in [
        ("lyhyt", "kuvat:muoto", "muoto"),
        ("testi-immich-tuntematon-avain", "kuvat:hylatty", "tuntematon avain"),
        ("testi-immich-kaikki-avain-001", "kuvat:kaikki", "kaikki oikeudet"),
        ("testi-immich-kirjoitus-avain1", "kuvat:kirjoitus:asset.delete", "kirjoitusoikeus"),
        ("testi-immich-puuttuu-avain-01", "kuvat:puuttuu:album.read,memory.read,person.read", "puuttuva oikeus"),
    ]:
        st, js, _ = b.api("PUT", "/api/kuvat/avain", {"avain": avain}, csrf=csrf)
        check(f"hylätään: {nimi}", st == 400 and js.get("message") == odotus, (st, js))
    st, t, _ = b.api("PUT", "/api/kuvat/avain", {"avain": HYVA}, csrf=csrf)
    check("hyvä avain liitetty", st == 200 and t["avain"] and t["nakyy"] and t["nimi"] == "Aino Immich", (st, t))
    check("avain ei näy vastauksessa", HYVA not in json.dumps(t))
    raaka = psql("select encode(avain, 'escape') from immich_avain")
    check("avain kannassa salattuna", raaka and HYVA not in raaka, raaka[:40])
    st, et, _ = b.api("GET", "/api/me/etusivu")
    check("oma etusivu sai kuvarivin Seuraavaksi-rivin perään", [r["kind"] for r in et["rows"]] == ["resume", "nextup", "kuvat", "favorites"], et["rows"])
    b.api("DELETE", "/api/me/etusivu", csrf=csrf)

    print("K3. Pääprofiili")
    st, a, _ = b.api("GET", "/api/kuvat/aikajana")
    kk = [x["kk"] for x in a["kuukaudet"]]
    check("aikajana: kuukaudet uusin ensin", st == 200 and kk == ["2026-12-01", "2026-11-01", "2023-12-01"], a)
    check("aikajana: arkistoitu, lukittu ja roskakori pois määristä", a["kuukaudet"][1]["maara"] == 2, a["kuukaudet"])
    st, k, _ = b.api("GET", "/api/kuvat/aikajana/kuukausi?kk=2026-12-01")
    check("kuukausi: uusin ensin, video merkitty", st == 200 and ids(k["kuvat"]) == [uid(1), uid(2), uid(3)] and k["kuvat"][2]["video"] and k["kuvat"][2]["kesto"] == 12000, k)
    st, _, _ = b.api("GET", "/api/kuvat/aikajana/kuukausi?kk=2026-12-02")
    check("virheellinen kuukausi 400", st == 400, st)
    st, m, _ = b.api("GET", "/api/kuvat/muistot")
    check("muistot: 2023, lukittu kohde pois", st == 200 and len(m["muistot"]) == 1 and m["muistot"][0]["vuosi"] == 2023
          and ids(m["muistot"][0]["kuvat"]) == [uid(9)] and m["muistot"][0]["vuottaSitten"] >= 3, m)
    st, al, _ = b.api("GET", "/api/kuvat/albumit")
    nimet = [x["nimi"] for x in al["albumit"]]
    check("albumit: omat ja jaettu Perhe, tyhjä pois, Mikon oma ei", st == 200 and set(nimet) == {"Mökki 2026", "Perhe", "Yksityinen"}, nimet)
    st, ak, _ = b.api("GET", f"/api/kuvat/aikajana/kuukausi?kk=2026-10-01&albumi={uid(102)}")
    check("jaetun albumin toisen omistama kuva näkyy", st == 200 and ids(ak["kuvat"]) == [uid(20)], ak)
    st, ya, _ = b.api("GET", f"/api/kuvat/aikajana/kuukausi?kk=2026-11-01&albumi={uid(103)}")
    check("albumista lukittu kohde pois", st == 200 and ids(ya["kuvat"]) == [uid(5)], ya)
    st, h, _ = b.api("GET", "/api/kuvat/henkilot")
    check("henkilöt: vain nimetyt ja näkyvät", st == 200 and [x["nimi"] for x in h["henkilot"]] == ["Onni"], h)
    st, hk, _ = b.api("GET", f"/api/kuvat/aikajana?henkilo={uid(201)}")
    check("henkilön aikajana", st == 200 and hk["yhteensa"] == 2, hk)
    st, _, hd = b.api("GET", f"/api/kuvat/kuva/{uid(1)}?koko=pieni")
    check("pikkukuva 200 image/webp, nosniff", st == 200 and otsake(hd, "content-type") == "image/webp" and otsake(hd, "x-content-type-options") == "nosniff", (st, hd))
    st, _, hd = b.api("GET", f"/api/kuvat/kuva/{uid(1)}?koko=iso")
    check("esikatselukuva 200 image/jpeg", st == 200 and otsake(hd, "content-type") == "image/jpeg", (st, hd))
    st, _, _ = b.api("GET", f"/api/kuvat/kuva/{uid(1)}?koko=alkuperainen")
    check("alkuperäistä ei välitetä", st == 400, st)
    st, _, hd = b.api("GET", f"/api/kuvat/video/{uid(3)}", extra={"Range": "bytes=0-99"})
    check("video Range 206", st == 206 and otsake(hd, "content-range") == "bytes 0-99/10240" and otsake(hd, "content-type") == "video/mp4", (st, hd))
    st, _, _ = b.api("GET", f"/api/kuvat/kuva/{uid(7)}?koko=pieni")
    check("lukitun kohteen kuva 404 (Immich vahvistaa)", st == 404, st)
    st, _, _ = b.api("GET", f"/api/kuvat/kuva/{uid(21)}?koko=pieni")
    check("toisen käyttäjän jakamaton kuva 404", st == 404, st)
    st, _, _ = b.api("GET", f"/api/kuvat/kuva/{uid(4)}?koko=pieni")
    check("listaamaton mutta näkyvä kohde 200 (Immich vahvistaa)", st == 200, st)
    st, _, _ = b.api("GET", "/api/kuvat/kuva/..%2Fusers%2Fme")
    check("virheellinen tunniste 404", st == 404, st)
    st, _, _ = request(CORE, "GET", f"/api/kuvat/kuva/{uid(1)}")
    check("ilman istuntoa 401", st == 401, st)
    st, _, hd = b.api("GET", f"/api/kuvat/henkilot/{uid(201)}/kuva")
    check("henkilön kasvokuva 200", st == 200, st)
    loki = immich_log()
    check("Immichille avain x-api-key-otsakkeessa", loki and all(r["avain"] for r in loki if r["p"].startswith("/api/") and r["p"] != "/api/server/ping"), loki[-1:])
    check("alkuperäistä tiedostoa ei koskaan haeta", not any("/original" in r["p"] for r in loki))

    print("K4. Etusivu")
    rivi, home = kuvarivi(b)
    kinds = [r["kind"] for r in home["rows"]]
    check("kuvarivi: muistot otsikkona", rivi and rivi["title"] == "Muistoja tältä päivältä" and rivi["memories"] and ids(rivi["items"]) == [uid(9)], rivi)
    check("kuvarivin kuvat ytimen kautta", rivi and rivi["items"][0]["image"] == f"/api/kuvat/kuva/{uid(9)}?koko=pieni", rivi)
    st, et, _ = b.api("GET", "/api/me/etusivu")
    ek = [r["kind"] for r in et["rows"]]
    check("oletuksessa kuvarivi Seuraavaksi-rivin perään", et["options"]["photos"] and ek[ek.index("nextup") + 1] == "kuvat", ek)
    check("etusivun järjestys", "kuvat" in kinds, kinds)

    print("K5. Muu profiili")
    st, libs, _ = b.api("GET", "/api/libraries")
    lib = {l["name"]: l["id"] for l in libs["libraries"]}
    st, lapsi, _ = b.api("POST", "/api/profiles", {"name": "Lapsi Kuvat", "kind": "child", "maxRating": "7",
                                                   "allowedLibraries": [lib["Elokuvat"]]}, csrf=csrf)
    check("lapsiprofiili luotu", st == 200, (st, lapsi))
    c, me2 = login("testi-sub-kuvat", "Kuvat Testi", ["role-admin"])
    c.api("POST", "/api/session/profile", {"profileId": lapsi["id"]}, csrf=me2["csrf"])
    st, t2, _ = c.api("GET", "/api/kuvat")
    check("lapsi ennen lupaa: ei näy", st == 200 and t2["avain"] and not t2["nakyy"] and t2["nimi"] is None, t2)
    st, _, _ = c.api("GET", "/api/kuvat/aikajana")
    check("lapsi ennen lupaa: osio 404", st == 404, st)
    st, _, _ = c.api("PUT", f"/api/kuvat/profiilit/{lapsi['id']}", {"albumit": [uid(102)]}, csrf=me2["csrf"])
    check("lapsi ei voi sallia itselleen", st == 403, st)
    st, pr, _ = b.api("GET", "/api/kuvat/profiilit")
    check("pääprofiili: profiilit ja albumit valittaviksi", st == 200 and [p["nimi"] for p in pr["profiilit"]] == ["Lapsi Kuvat"]
          and len(pr["albumit"]) == 3, pr)
    st, js, _ = b.api("PUT", f"/api/kuvat/profiilit/{lapsi['id']}", {"albumit": [uid(104)]}, csrf=csrf)
    check("näkymätöntä albumia ei voi sallia", st == 400, (st, js))
    st, js, _ = b.api("PUT", f"/api/kuvat/profiilit/{owner}", {"albumit": [uid(101)]}, csrf=csrf)
    check("pääprofiilille ei sallita albumeita", st == 400, (st, js))
    st, js, _ = b.api("PUT", f"/api/kuvat/profiilit/{lapsi['id']}", {"albumit": [uid(102), uid(102).upper()]}, csrf=csrf)
    check("Perhe sallittu lapselle (kahdentuma pois)", st == 200 and js["albumit"] == [{"id": uid(102), "nimi": "Perhe"}], (st, js))
    st, m2, _ = c.api("GET", "/api/me")
    check("lapsi: kuvat näkyy", m2["kuvat"]["nakyy"] is True, m2["kuvat"])
    st, a2, _ = c.api("GET", "/api/kuvat/aikajana")
    check("lapsi: aikajana vain Perheestä", st == 200 and a2["yhteensa"] == 2 and [x["kk"] for x in a2["kuukaudet"]] == ["2026-11-01", "2026-10-01"], a2)
    st, k2, _ = c.api("GET", "/api/kuvat/aikajana/kuukausi?kk=2026-12-01")
    check("lapsi: Ainon joulukuun kuvia ei", st == 200 and k2["kuvat"] == [], k2)
    st, _, _ = c.api("GET", f"/api/kuvat/aikajana?albumi={uid(101)}")
    check("lapsi: sallimaton albumi 404", st == 404, st)
    st, _, _ = c.api("GET", f"/api/kuvat/albumit/{uid(101)}")
    check("lapsi: sallimattoman albumin tiedot 404", st == 404, st)
    st, al2, _ = c.api("GET", "/api/kuvat/albumit")
    check("lapsi: albumilista = Perhe", st == 200 and [x["nimi"] for x in al2["albumit"]] == ["Perhe"], al2)
    st, _, _ = c.api("GET", "/api/kuvat/henkilot")
    check("lapsi: henkilöt 404", st == 404, st)
    st, _, _ = c.api("GET", f"/api/kuvat/aikajana?henkilo={uid(201)}")
    check("lapsi: henkilön aikajana 404", st == 404, st)
    st, m3, _ = c.api("GET", "/api/kuvat/muistot")
    check("lapsi: ei muistoja", st == 200 and m3["muistot"] == [], m3)
    st, _, _ = c.api("GET", f"/api/kuvat/kuva/{uid(1)}?koko=pieni")
    check("lapsi: sallimattoman albumin kuva 404", st == 404, st)
    st, _, _ = c.api("GET", f"/api/kuvat/kuva/{uid(5)}?koko=pieni")
    check("lapsi: Ainon albumittoman kuvan haku 404", st == 404, st)
    st, _, _ = c.api("GET", f"/api/kuvat/kuva/{uid(20)}?koko=pieni")
    check("lapsi: Perheen kuva 200", st == 200, st)
    st, _, _ = c.api("GET", f"/api/kuvat/kuva/{uid(4)}?koko=iso")
    check("lapsi: Perheen kuva (Ainon oma) 200", st == 200, st)
    st, _, _ = c.api("GET", f"/api/kuvat/henkilot/{uid(201)}/kuva")
    check("lapsi: kasvokuva 404", st == 404, st)
    rivi2, _ = kuvarivi(c)
    check("lapsi: etusivulla Uusimmat kuvat Perheestä", rivi2 and rivi2["title"] == "Uusimmat kuvat" and ids(rivi2["items"]) == [uid(4), uid(20)], rivi2)
    st, js, _ = b.api("PUT", f"/api/kuvat/profiilit/{lapsi['id']}", {"albumit": []}, csrf=csrf)
    st, _, _ = c.api("GET", "/api/kuvat/aikajana")
    check("luvan poisto: lapselta osio 404", st == 404, st)
    rivi2, _ = kuvarivi(c)
    check("luvan poisto: ei kuvariviä", rivi2 is None, rivi2)
    b.api("PUT", f"/api/kuvat/profiilit/{lapsi['id']}", {"albumit": [uid(102)]}, csrf=csrf)

    print("K6. Immich hidas")
    # Kuvarivi on muistissa 2 min; uusi profiili (aikuinen) ilman muistia.
    st, aik, _ = b.api("POST", "/api/profiles", {"name": "Aikuinen", "kind": "adult", "allowedLibraries": [lib["Elokuvat"]]}, csrf=csrf)
    b.api("PUT", f"/api/kuvat/profiilit/{aik['id']}", {"albumit": [uid(101)]}, csrf=csrf)
    d, me3 = login("testi-sub-kuvat", "Kuvat Testi", ["role-admin"])
    d.api("POST", "/api/session/profile", {"profileId": aik["id"]}, csrf=me3["csrf"])
    immich({"delay": 4})
    t0 = time.time()
    rivi3, home3 = kuvarivi(d)
    kesto = time.time() - t0
    immich({"delay": 0})
    check("etusivu alle 3,5 s ilman kuvariviä", kesto < 3.5 and rivi3 is None, round(kesto, 2))
    check("kuvarivi merkitty syyllä error", any(h["row"].get("kind") == "kuvat" and h["reason"] == "error" for h in home3.get("hidden", [])), home3.get("hidden"))

    print("K7. Avaimen poisto")
    st, t, _ = b.api("DELETE", "/api/kuvat/avain", csrf=csrf)
    check("avain poistettu", st == 200 and not t["avain"] and not t["nakyy"], (st, t))
    check("muiden profiilien luvat pois", psql("select count(*) from profile_kuva_albumi") == "0")
    st, _, _ = c.api("GET", "/api/kuvat/aikajana")
    check("lapselta osio 404", st == 404, st)
    st, _, _ = b.api("GET", f"/api/kuvat/kuva/{uid(1)}?koko=pieni")
    check("pääprofiililta kuvat 404", st == 404, st)
    rivi, _ = kuvarivi(b)
    check("etusivulla ei kuvariviä", rivi is None)

    print("K8. Ilman Immichiä")
    saved = os.environ.pop("TESTI_IMMICH", None)
    check("ydin käynnistyy ilman Immichiä", core(os.environ.get("YDIN_BIN")))
    e, _ = login("testi-sub-kuvat", "Kuvat Testi", ["role-admin"])
    st, t, _ = e.api("GET", "/api/kuvat")
    check("tila: ei käytössä", st == 200 and t == {"kaytossa": False}, t)
    st, m, _ = e.api("GET", "/api/me")
    check("/api/me: kuvat ei käytössä", m["kuvat"] == {"kaytossa": False}, m.get("kuvat"))
    if saved is not None:
        os.environ["TESTI_IMMICH"] = saved

    print()
    print("VIRHEITÄ:", len(FAILS))
    for f in FAILS:
        print("  -", f)
    sys.exit(1 if FAILS else 0)


if __name__ == "__main__":
    main()
