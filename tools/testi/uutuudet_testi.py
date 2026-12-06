#!/usr/bin/env python3
"""Uutuusilmoitukset ja Uutta sinulle -rivi (1.3, päätös 3.12.2026; suunnitelma 4.3, P2 = A).

  U1. Alustus: nykyiset kohteet kirjataan Jellyfinin päiväyksellä, niistä ei ilmoiteta
  U2. Puhelimen tilaus profiilille; taustakysely ei päivitä istunnon käyttöaikaa
  U3. Uusi elokuva kerran; toinen versio (sama TMDb) ei ole uutuus
  U4. Tunnistetiedot: odotetaan; versioksi paljastuva ei uutuus
  U5. Sarjat: uudet jaksot seuratusta sarjasta koottuna, uusi sarja, seuraamaton sarja vain valinnalla Kaikista
  U6. Valinnat: laji pois (merkitään käsitellyksi), hiljainen aika (odottaa), virheelliset valinnat
  U7. Lapsiprofiili: ikäraja ja kirjastot pätevät; kaksi profiilia samassa puhelimessa
  U8. Albumit, pelit ja kooste (yli neljä ilmoitusta)
  U9. Etusivun Uutta sinulle -rivi: kortit, jaksojen määrä, katsottu pois, laadun päivitys
  U10. Selaimesta: puhelimen poisto, tilaus vain puhelimesta; laitteen poisto poistaa tilauksen
  U11. Omien etusivumääritysten migraatio
Ajetaan puhtaaseen tietokantaan ympäristössä, jossa havainnointi on nopea (aja_testit.sh / aja_v130_osajoukko.sh):
DEPLEX_UUTUUS_ALKU_S=1 DEPLEX_UUTUUS_KIERROS_S=1 DEPLEX_UUTUUS_ASETTUMINEN_S=0 DEPLEX_UUTUUS_METATIEDOT_S=4.
"""
import hashlib
import json
import os
import subprocess
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import CORE, FAILS, check, jf_ctl, request, ydin_log_count  # noqa: E402
from etatoisto_testi import HOME_PHONE, login_owner, psql, tv, user  # noqa: E402

UA_MOB = "MediaMobiili/0.1.0-alpha.9 (Android 14; testi)"
TZ = os.environ.get("TZ") or "Europe/Helsinki"
JUURI = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))


def gid(key):
    return hashlib.md5(key.encode()).hexdigest()


def mob(method, path, token, body=None):
    return tv(method, path, body, token=token, ip=HOME_PHONE, extra={"User-Agent": UA_MOB})


def puhelin(b, me, nimi):
    st, js = tv("POST", "/api/laite/pariliitos", {"name": nimi}, ip=HOME_PHONE, extra={"User-Agent": UA_MOB})
    b.api("POST", "/api/laite/hyvaksy", {"code": js["code"], "approve": True}, csrf=me["csrf"])
    st, t = tv("POST", "/api/laite/pariliitos/tila", {"poll": js["poll"]}, ip=HOME_PHONE, extra={"User-Agent": UA_MOB})
    return t["token"]


def valitse(token, kind, pin=None):
    st, ps = mob("GET", "/api/profiles", token)
    p = next(p for p in ps["profiles"] if p.get("kind") == kind)
    body = {"profileId": p["id"]}
    if pin:
        body["pin"] = pin
    st, js = mob("POST", "/api/session/profile", token, body)
    assert st == 200, (st, js)
    return p["id"]


def odota(ehto, timeout=12, vali=0.3):
    end = time.time() + timeout
    while time.time() < end:
        if ehto():
            return True
        time.sleep(vali)
    return False


def rivi(item_id):
    return psql(f"select laji || '|' || coalesce(avain, '-') || '|' || uusi from uutuus where item_id = '{item_id}'")


def lisaa(avain, kentat):
    jf_ctl("/_test/lisaa", {"avain": avain, "kentat": kentat})
    return gid(avain)


def lisaa_ja_odota(avain, kentat, avaimella=True):
    iid = lisaa(avain, kentat)
    ok = odota(lambda: rivi(iid) != "" and (not avaimella or "|-|" not in rivi(iid)))
    check(f"havaittu: {kentat.get('Name')}", ok, rivi(iid))
    return iid


def elokuva(avain, nimi, tmdb=None, ika="K-7", vuosi=2026):
    k = {"Name": nimi, "Type": "Movie", "Library": "Elokuvat", "ProductionYear": vuosi, "OfficialRating": ika, "RunTimeTicks": 20 * 60 * 10_000_000,
         "Container": "webm", "Media": "webm", "DateCreated": "2026-12-04T10:00:00Z", "Genres": ["Draama"]}
    if tmdb:
        k["ProviderIds"] = {"Tmdb": tmdb}
    return k


def jakso(sarja, nimi, kausi, n, ika="K-7"):
    return {"Name": nimi, "Type": "Episode", "Library": "Sarjat", "SeriesId": sarja, "SeriesName": "?", "ParentIndexNumber": kausi,
            "IndexNumber": n, "OfficialRating": ika, "RunTimeTicks": 24 * 60 * 10_000_000, "Container": "mkv", "Media": "mkv",
            "DateCreated": "2026-12-04T10:00:00Z"}


def sarja(nimi, tvdb, ika="K-7"):
    return {"Name": nimi, "Type": "Series", "Library": "Sarjat", "ProductionYear": 2026, "OfficialRating": ika, "IsFolder": True,
            "DateCreated": "2026-12-04T10:00:00Z", "ProviderIds": {"Tvdb": tvdb}}


def kysy(token):
    st, js = mob("GET", "/api/laite/uutuudet", token)
    assert st == 200, (st, js)
    return js


def ilmoitukset(js, profiili=None):
    for p in js["profiilit"]:
        if profiili is None or p["id"] == profiili:
            return p["ilmoitukset"]
    return None


def main():
    end = time.time() + 30
    while ydin_log_count("Jellyfin valmiina") < 1 and time.time() < end:
        time.sleep(0.3)
    user("testi-sub-aino", "Aino Testi", ["role-admin"])
    a, me = login_owner()
    csrf = me["csrf"]
    _, libs, _ = a.api("GET", "/api/libraries")
    lib = {l["name"]: l["id"] for l in libs["libraries"]}

    print("U1. Alustus")
    ok = odota(lambda: psql("select value ? 'jellyfin' from kv where key = 'uutuus-alustus'") == "t", timeout=20)
    check("alustus tehty", ok, psql("select value from kv where key = 'uutuus-alustus'"))
    check("pelit alustettu RomM:stä", odota(lambda: psql("select value ? 'pelit' from kv where key = 'uutuus-alustus'") == "t"))
    check("elokuva Jellyfinin päiväyksellä", psql(f"select nahty = '2026-10-01T10:00:00Z' from uutuus where item_id = '{gid('m1')}'") == "t",
          psql(f"select nahty from uutuus where item_id = '{gid('m1')}'"))
    check("jaksot, sarja ja albumit kirjattu", psql(
        f"select count(*) from uutuus where item_id in ('{gid('e1')}', '{gid('e2')}', '{gid('s1')}', '{gid('al1')}', '{gid('al2')}', '{gid('al3')}')") == "6")
    check("jakson avain sarjasta ja numerosta", rivi(gid("e2")) == f"episode|jakso:{gid('s1')}:1:2|true", rivi(gid("e2")))
    check("albumin avain esittäjästä ja nimestä", rivi(gid("al1")) == "album|albumi:nimi:gáisá|ruoktu|true", rivi(gid("al1")))
    check("pelit ilman päiväystä eivät ole uutuuksia", psql("select count(*) filter (where uusi) || '|' || count(*) from uutuus where laji = 'game'")
          .startswith("0|"), psql("select count(*) from uutuus where laji = 'game'"))
    check("lokiin alustus", ydin_log_count("uutuuksien seuranta alustettu") >= 1)

    print("U2. Puhelimen tilaus")
    a.api("POST", f"/api/profiles/{me['ownerId']}/pin", {"pin": "2468"}, csrf=csrf)
    np = puhelin(a, me, "Ainon puhelin")
    st, js = mob("GET", "/api/laite/uutuudet", np)
    check("ilman tilausta: ei profiileja", st == 200 and js["profiilit"] == [] and js["tarkistus"] == 10800, (st, js))
    st, js = mob("PUT", "/api/me/uutuudet/laite", np)
    check("ilman profiilia: 409", st == 409, (st, js))
    omistaja = valitse(np, "owner", "2468")
    st, js = mob("GET", "/api/me/uutuudet", np)
    check("puhelin: oletukset, ei tilattu", st == 200 and js["tamaLaite"] is False and js["asetukset"] == {
        "elokuvat": True, "sarjat": True, "jaksot": "seuratut", "musiikki": True, "pelit": True, "hiljaaAlku": 22, "hiljaaLoppu": 8}
          and js["valikoima"] == {"musiikki": True, "pelit": True}, js)
    st, js = mob("PUT", "/api/me/uutuudet/laite", np)
    check("tilaus", st == 200 and js["tamaLaite"] is True and len(js["laitteet"]) == 1 and js["laitteet"][0]["nimi"] == "Ainon puhelin"
          and js["laitteet"][0]["tama"] is True and js["laitteet"][0]["tarkistettu"] is None, js)
    laite_id = js["laitteet"][0]["id"]
    st, js = mob("PUT", "/api/me/uutuudet/laite", np)
    check("tilaus uudelleen: yksi", st == 200 and len(js["laitteet"]) == 1, js)
    # Taustakysely ei pidä istuntoa auki (last_seen_at ennallaan).
    psql(f"update session set last_seen_at = now() - interval '2 hours' where id = '{laite_id}'")
    ennen = psql(f"select last_seen_at from session where id = '{laite_id}'")
    js = kysy(np)
    check("vanhoista ei ilmoiteta", ilmoitukset(js, omistaja) == [] and js["profiilit"][0]["hiljaista"] in (True, False), js)
    check("kysely ei päivitä käyttöaikaa", psql(f"select last_seen_at from session where id = '{laite_id}'") == ennen)
    check("tarkistusaika kirjattu", psql(f"select kysytty is not null from uutuus_laite where session_id = '{laite_id}'") == "t")
    st, js = tv("GET", "/api/laite/uutuudet", token=None, ip=HOME_PHONE)
    check("ilman tunnistetta 401", st == 401, st)
    # Hiljainen aika pois, jotta testi ei riipu kellonajasta.
    oletus = {"elokuvat": True, "sarjat": True, "jaksot": "seuratut", "musiikki": True, "pelit": True, "hiljaaAlku": 0, "hiljaaLoppu": 0}
    st, js = mob("PUT", "/api/me/uutuudet", np, oletus)
    check("valinnat puhelimesta", st == 200 and js["asetukset"] == oletus and js["hiljaistaNyt"] is False, js)

    print("U3. Uusi elokuva ja versio")
    m9 = lisaa_ja_odota("m9", elokuva("m9", "Uusi testielokuva", "7777"))
    js = kysy(np)
    il = ilmoitukset(js, omistaja)
    check("yksi ilmoitus elokuvasta", len(il) == 1 and il[0]["laji"] == "elokuva" and il[0]["nimi"] == "Uusi testielokuva"
          and il[0]["vuosi"] == 2026 and il[0]["kohde"] == m9 and il[0]["kuva"].startswith(f"/img/{m9}/Primary")
          and il[0]["otsikko"] == "Uusi elokuva" and il[0]["teksti"] == "Uusi testielokuva (2026)", il)
    check("vain kerran", ilmoitukset(kysy(np), omistaja) == [])
    m10 = lisaa_ja_odota("m10", elokuva("m10", "Uusi testielokuva", "7777"))
    check("toinen versio ei uutuus", rivi(m10) == "movie|elokuva:tmdb:7777|false", rivi(m10))
    check("versiosta ei ilmoitusta", ilmoitukset(kysy(np), omistaja) == [])

    print("U4. Tunnistetiedot")
    m11 = lisaa_ja_odota("m11", elokuva("m11", "Ilman tunnisteita"), avaimella=False)
    m12 = lisaa_ja_odota("m12", elokuva("m12", "Paljastuu versioksi"), avaimella=False)
    check("ilman tunnisteita odottaa", ilmoitukset(kysy(np), omistaja) == [])
    jf_ctl("/_test/patch", {"id": m11, "fields": {"ProviderIds": {"Tmdb": "8888"}}})
    jf_ctl("/_test/patch", {"id": m12, "fields": {"ProviderIds": {"Tmdb": "7777"}}})
    check("tunnisteet tulivat", odota(lambda: rivi(m11) == "movie|elokuva:tmdb:8888|true" and rivi(m12) == "movie|elokuva:tmdb:7777|false"),
          (rivi(m11), rivi(m12)))
    il = ilmoitukset(kysy(np), omistaja)
    check("tunnisteiden jälkeen ilmoitus, versiosta ei", [i["nimi"] for i in il] == ["Ilman tunnisteita"], il)
    m13 = lisaa_ja_odota("m13", elokuva("m13", "Ei koskaan tunnisteita"), avaimella=False)
    time.sleep(4.5)
    il = ilmoitukset(kysy(np), omistaja)
    check("ilman tunnisteita odotusajan jälkeen", [i["nimi"] for i in il] == ["Ei koskaan tunnisteita"], il)

    print("U5. Sarjat")
    s1 = gid("s1")
    st, _, _ = a.api("POST", f"/api/items/{gid('e1')}/played", csrf=csrf)
    check("jakso 1 katsottu", st in (200, 204), st)
    e3 = lisaa_ja_odota("e3", {**jakso(s1, "Jakso 3", 1, 3), "SeriesName": "Tunturin tarinat"})
    e4 = lisaa_ja_odota("e4", {**jakso(s1, "Jakso 4", 1, 4), "SeriesName": "Tunturin tarinat"})
    il = ilmoitukset(kysy(np), omistaja)
    check("seuratun sarjan jaksot yhtenä", len(il) == 1 and il[0]["laji"] == "jaksot" and il[0]["nimi"] == "Tunturin tarinat"
          and il[0]["maara"] == 2 and il[0]["kohde"] == s1 and il[0]["jaksot"] == [{"kausi": 1, "jakso": 3, "nimi": "Jakso 3"}, {"kausi": 1, "jakso": 4, "nimi": "Jakso 4"}]
          and il[0]["otsikko"] == "2 uutta jaksoa: Tunturin tarinat" and il[0]["teksti"] == "Kausi 1, jaksot 3–4"
          and il[0]["kuva"].startswith(f"/img/{s1}/Primary"), il)
    s2 = lisaa_ja_odota("s2", sarja("Uusi sarja", "5551"))
    lisaa_ja_odota("s2e1", {**jakso(s2, "Alku", 1, 1), "SeriesName": "Uusi sarja"})
    lisaa_ja_odota("s2e2", {**jakso(s2, "Jatko", 1, 2), "SeriesName": "Uusi sarja"})
    il = ilmoitukset(kysy(np), omistaja)
    check("uusi sarja, ei jaksoja erikseen", [(i["laji"], i["nimi"]) for i in il] == [("sarja", "Uusi sarja")], il)
    lisaa_ja_odota("s2e3", {**jakso(s2, "Kolmas", 1, 3), "SeriesName": "Uusi sarja"})
    check("seuraamaton sarja: ei ilmoitusta", ilmoitukset(kysy(np), omistaja) == [])
    st, js = mob("PUT", "/api/me/uutuudet", np, {**oletus, "jaksot": "kaikki"})
    lisaa_ja_odota("s2e4", {**jakso(s2, "Neljäs", 1, 4), "SeriesName": "Uusi sarja"})
    il = ilmoitukset(kysy(np), omistaja)
    check("Kaikista sarjoista: uusi jakso (käsiteltyä ei uudelleen)", len(il) == 1 and il[0]["laji"] == "jaksot" and il[0]["maara"] == 1
          and il[0]["teksti"] == "Kausi 1, jakso 4", il)
    st, js = mob("PUT", "/api/me/uutuudet", np, {**oletus, "jaksot": "ei"})
    lisaa_ja_odota("e5", {**jakso(s1, "Jakso 5", 1, 5), "SeriesName": "Tunturin tarinat"})
    check("jaksot pois", ilmoitukset(kysy(np), omistaja) == [])
    mob("PUT", "/api/me/uutuudet", np, oletus)

    print("U6. Valinnat")
    st, js = mob("PUT", "/api/me/uutuudet", np, {**oletus, "elokuvat": False})
    m14 = lisaa_ja_odota("m14", elokuva("m14", "Elokuvat pois", "1414"))
    check("laji pois: ei ilmoitusta", ilmoitukset(kysy(np), omistaja) == [])
    check("laji pois: käsitelty", psql(f"select count(*) from uutuus_ilmoitettu where item_id = '{m14}'") == "1")
    tunti = int(psql(f"select extract(hour from now() at time zone '{TZ}')::int"))
    hiljaa = {**oletus, "hiljaaAlku": tunti, "hiljaaLoppu": (tunti + 1) % 24}
    st, js = mob("PUT", "/api/me/uutuudet", np, hiljaa)
    check("hiljainen aika nyt", st == 200 and js["hiljaistaNyt"] is True, js)
    m15 = lisaa_ja_odota("m15", elokuva("m15", "Hiljaisen ajan elokuva", "1515"))
    js = kysy(np)
    check("hiljaisena aikana ei ilmoituksia", js["profiilit"][0]["hiljaista"] is True and ilmoitukset(js, omistaja) == [], js)
    check("hiljaisena aikana ei merkitä", psql(f"select count(*) from uutuus_ilmoitettu where item_id = '{m15}'") == "0")
    mob("PUT", "/api/me/uutuudet", np, oletus)
    il = ilmoitukset(kysy(np), omistaja)
    check("hiljaisen ajan jälkeen", [i["nimi"] for i in il] == ["Hiljaisen ajan elokuva"], il)
    st, js = mob("PUT", "/api/me/uutuudet", np, {**oletus, "hiljaaAlku": 24})
    check("tunti 24: 400", st == 400, (st, js))
    st, js = mob("PUT", "/api/me/uutuudet", np, {**oletus, "jaksot": "joskus"})
    check("tuntematon jaksovalinta hylätään", st in (400, 422), (st, js))
    st, js = mob("PUT", "/api/me/uutuudet", np, {**oletus, "muu": 1})
    check("tuntematon kenttä hylätään", st in (400, 422), (st, js))

    print("U7. Lapsiprofiili")
    st, lapsi, _ = a.api("POST", "/api/profiles", {"name": "Lapsi U", "kind": "child", "maxRating": "7",
                                                   "allowedLibraries": [lib["Elokuvat"]]}, csrf=csrf)
    check("lapsiprofiili", st in (200, 201), (st, lapsi))
    lp = puhelin(a, me, "Lapsen puhelin")
    valitse(lp, "child")
    st, js = mob("PUT", "/api/me/uutuudet/laite", lp)
    check("lapsi tilaa", st == 200 and js["tamaLaite"] is True and js["valikoima"]["musiikki"] is False, js)
    mob("PUT", "/api/me/uutuudet", lp, oletus)
    # Sama puhelin myös omistajalle: kaksi profiilia samassa puhelimessa.
    valitse(lp, "owner", "2468")
    mob("PUT", "/api/me/uutuudet/laite", lp)
    mob("PUT", "/api/me/uutuudet", lp, oletus)
    kysy(lp)
    lisaa_ja_odota("m16", elokuva("m16", "Lapsille sopimaton", "1616", ika="K-18"))
    lisaa_ja_odota("m17", elokuva("m17", "Lastenelokuva", "1717", ika="K-7"))
    lisaa_ja_odota("e6", {**jakso(s1, "Jakso 6", 1, 6), "SeriesName": "Tunturin tarinat"})
    js = kysy(lp)
    check("kaksi profiilia", len(js["profiilit"]) == 2, js)
    il_l = ilmoitukset(js, lapsi["id"])
    il_o = ilmoitukset(js, omistaja)
    check("lapsi: vain ikärajan sallima elokuva, ei sarjoja", [i["nimi"] for i in il_l] == ["Lastenelokuva"], il_l)
    check("omistaja: kaikki", sorted(i["nimi"] for i in il_o) == ["Lapsille sopimaton", "Lastenelokuva", "Tunturin tarinat"], il_o)
    il = ilmoitukset(kysy(np), omistaja)
    check("toinen puhelin saa omansa", sorted(i["nimi"] for i in il) == ["Lapsille sopimaton", "Lastenelokuva", "Tunturin tarinat"], il)

    print("U8. Albumit, pelit ja kooste")
    ar = gid("ar1")
    for n, nimi in enumerate(["Uusi albumi"]):
        lisaa_ja_odota(f"al-u{n}", {"Name": nimi, "Type": "MusicAlbum", "Library": "Musiikki", "ProductionYear": 2026, "AlbumArtist": "Gáisá",
                                    "AlbumArtists": [{"Name": "Gáisá", "Id": ar}], "IsFolder": True, "DateCreated": "2026-12-04T10:00:00Z"})
    il = ilmoitukset(kysy(np), omistaja)
    check("albumi", len(il) == 1 and il[0]["laji"] == "albumi" and il[0]["tekija"] == "Gáisá" and il[0]["teksti"] == "Gáisá – Uusi albumi", il)
    for n in range(1, 5):
        lisaa_ja_odota(f"al-u{n}", {"Name": f"Albumi {n}", "Type": "MusicAlbum", "Library": "Musiikki", "ProductionYear": 2026, "AlbumArtist": "Gáisá",
                                    "AlbumArtists": [{"Name": "Gáisá", "Id": ar}], "IsFolder": True, "DateCreated": "2026-12-04T10:00:00Z"})
    il = ilmoitukset(kysy(np), omistaja)
    check("albumit yhtenä", len(il) == 1 and il[0]["laji"] == "albumit" and il[0]["maara"] == 4 and len(il[0]["nimet"]) == 4, il)
    for n in range(5):
        lisaa_ja_odota(f"mk{n}", elokuva(f"mk{n}", f"Kooste {n}", str(9100 + n)))
    lisaa_ja_odota("e7", {**jakso(s1, "Jakso 7", 1, 7), "SeriesName": "Tunturin tarinat"})
    il = ilmoitukset(kysy(np), omistaja)
    check("kooste", len(il) == 1 and il[0]["laji"] == "kooste" and il[0]["maarat"] == {"elokuva": 5, "jakso": 1}
          and il[0]["teksti"] == "5 elokuvaa, 1 jakso" and len(il[0]["nimet"]) == 6, il)
    kysy(lp)
    # Peli: RomM:n välimuisti 5 min, joten ydin käynnistetään uudelleen.
    request(("127.0.0.1", 9950), "POST", "/_test/romm", {"Content-Type": "application/json"},
            {"lisaa": [120, "Uusi testipeli", "Game Boy", 20, False, ["E"]]})
    request(("127.0.0.1", 9950), "POST", "/_test/romm", {"Content-Type": "application/json"},
            {"lisaa": [121, "Aikuisten peli", "DOS", 21, False, ["M"]]})
    subprocess.run(["sh", "tools/testi/kaynnista.sh", "vain-ydin"], cwd=JUURI, check=True, capture_output=True)
    check("pelit havaittu", odota(lambda: psql("select count(*) from uutuus where item_id in ('peli-120', 'peli-121') and uusi") == "2", timeout=30),
          psql("select item_id, uusi from uutuus where laji = 'game' order by nahty desc limit 3"))
    js = kysy(lp)
    il_o, il_l = ilmoitukset(js, omistaja), ilmoitukset(js, lapsi["id"])
    pelit_o = [i for i in il_o if i["laji"] == "peli"]
    check("omistaja: kaksi peliä", sorted(i["nimi"] for i in pelit_o) == ["Aikuisten peli", "Uusi testipeli"]
          and all(i["url"] and i["kuva"].startswith("/pelikuva/") for i in pelit_o), il_o)
    check("lapsi: vain ikärajan sallima peli", [i["nimi"] for i in il_l if i["laji"] == "peli"] == ["Uusi testipeli"], il_l)

    print("U9. Etusivun rivi")
    st, home, _ = a.api("GET", "/api/home")
    r = next((x for x in home["rows"] if x["kind"] == "uutuudet"), None)
    check("Uutta sinulle -rivi", st == 200 and r is not None and r["title"] == "Uutta sinulle", [x["kind"] for x in home["rows"]])
    kortit = {k["name"]: k for k in (r or {}).get("items", [])}
    check("uusi elokuva rivillä", "Uusi testielokuva" in kortit and kortit["Uusi testielokuva"]["uutuus"] == {"laji": "elokuva"}, list(kortit))
    check("ei versiota kahdesti", sum(1 for k in r["items"] if k["name"] == "Uusi testielokuva") == 1)
    check("seurattu sarja: uudet jaksot", kortit.get("Tunturin tarinat", {}).get("uutuus") == {"laji": "jaksot", "maara": 5},
          kortit.get("Tunturin tarinat"))
    check("uusi sarja", kortit.get("Uusi sarja", {}).get("uutuus", {}).get("laji") == "sarja", kortit.get("Uusi sarja"))
    check("ei albumeita rivillä", not any(k["type"] == "album" for k in r["items"]), [k["type"] for k in r["items"]])
    check("alustetut (lokakuu) eivät rivillä", "Revontulten yö" not in kortit)
    a.api("POST", f"/api/items/{m9}/played", csrf=csrf)
    st, home, _ = a.api("GET", "/api/home")
    r = next((x for x in home["rows"] if x["kind"] == "uutuudet"), {"items": []})
    check("katsottu pois rivistä", "Uusi testielokuva" not in {k["name"] for k in r["items"]})
    # Laadun päivitys: uutuudeksi kirjattu tiedosto korvautuu (vanha pois, uusi versio samalla TMDb:llä).
    jf_ctl("/_test/poista", {"id": m11})
    lisaa_ja_odota("m11b", elokuva("m11b", "Ilman tunnisteita", "8888"))
    st, home, _ = a.api("GET", "/api/home")
    r = next((x for x in home["rows"] if x["kind"] == "uutuudet"), {"items": []})
    k = next((k for k in r["items"] if k["name"] == "Ilman tunnisteita"), None)
    check("laadun päivitys: uusi versio rivillä", k is not None and k["id"] == gid("m11b"), k)
    st, me2, _ = a.api("PUT", "/api/me/uutuudet", {**oletus, "elokuvat": False}, csrf=csrf)
    st, home, _ = a.api("GET", "/api/home")
    r = next((x for x in home["rows"] if x["kind"] == "uutuudet"), {"items": []})
    check("valinnat koskevat riviä", not any(k["type"] == "movie" for k in r["items"]), [k["name"] for k in r["items"]])
    a.api("PUT", "/api/me/uutuudet", oletus, csrf=csrf)
    # Uusi käynti yli tunnin tauon jälkeen: raja = edellisen käynnin loppu, kuitenkin vähintään kaksi päivää.
    psql(f"update uutuus_kaynti set viimeksi = now() - interval '3 hours', edellinen = now() - interval '10 days' where profile_id = '{omistaja}'")
    psql(f"update uutuus set nahty = now() - interval '5 hours' where item_id = '{gid('mk0')}'")
    psql(f"update uutuus set nahty = now() - interval '6 days' where item_id = '{gid('mk1')}'")
    st, home, _ = a.api("GET", "/api/home")
    r = next((x for x in home["rows"] if x["kind"] == "uutuudet"), {"items": []})
    nimet = {k["name"] for k in r["items"]}
    check("käynnin raja: kahden päivän sisällä näkyy, vanhempi ei", "Kooste 0" in nimet and "Kooste 1" not in nimet, nimet)
    check("käynti siirtyi", psql(f"select edellinen > now() - interval '4 hours' from uutuus_kaynti where profile_id = '{omistaja}'") == "t")

    print("U10. Selaimesta")
    st, js, _ = a.api("GET", "/api/me/uutuudet")
    check("selain: puhelimet näkyvät", st == 200 and js["tamaLaite"] is None and {l["nimi"] for l in js["laitteet"]} == {"Ainon puhelin", "Lapsen puhelin"}
          and all(l["tama"] is False for l in js["laitteet"]), js)
    st, js, _ = a.api("PUT", "/api/me/uutuudet/laite", csrf=csrf)
    check("selain ei voi tilata", st == 400, (st, js))
    st, js, _ = a.api("DELETE", f"/api/me/uutuudet/laitteet/{laite_id}", csrf=csrf)
    check("puhelin pois selaimesta", st == 200 and [l["nimi"] for l in js["laitteet"]] == ["Lapsen puhelin"], js)
    st, js, _ = a.api("DELETE", f"/api/me/uutuudet/laitteet/{laite_id}", csrf=csrf)
    check("toisen kerran 404", st == 404, st)
    check("puhelin ilman tilauksia", kysy(np)["profiilit"] == [])
    st, js = mob("DELETE", "/api/me/uutuudet/laite", lp)
    check("puhelin perui omistajan tilauksen", st == 200 and js["tamaLaite"] is False, js)
    lapsen_laite = psql("select session_id from uutuus_laite limit 1")
    st, _, _ = a.api("DELETE", f"/api/laitteet/{lapsen_laite}", csrf=csrf)
    check("laitteen poisto poistaa tilauksen", psql("select count(*) from uutuus_laite") == "0", (st, psql("select count(*) from uutuus_laite")))

    print("U11. Etusivumääritysten migraatio")
    st, js, _ = a.api("PUT", "/api/me/etusivu", {"rows": [{"kind": "services"}, {"kind": "resume"}, {"kind": "nextup"}, {"kind": "favorites"}]}, csrf=csrf)
    check("oma määritys ilman Uutta sinulle", st == 200, (st, js))
    sql = open(os.path.join(JUURI, "crates/core-api/migrations/0033_uutuudet.sql")).read()
    paivitys = sql[sql.index("update profile_home"):]
    with open("/tmp/uutuus_migraatio.sql", "w") as f:
        f.write(paivitys)
    subprocess.run(["su", "postgres", "-c", "psql -q -d media -f /tmp/uutuus_migraatio.sql"], check=True, capture_output=True)
    st, js, _ = a.api("GET", "/api/me/etusivu")
    check("migraatio lisää rivin Seuraavaksi-rivin perään", [r["kind"] for r in js["rows"]] == ["services", "resume", "nextup", "uutuudet", "favorites"],
          js["rows"])
    subprocess.run(["su", "postgres", "-c", "psql -q -d media -f /tmp/uutuus_migraatio.sql"], check=True, capture_output=True)
    st, js, _ = a.api("GET", "/api/me/etusivu")
    check("migraatio ei lisää toista kertaa", [r["kind"] for r in js["rows"]].count("uutuudet") == 1, js["rows"])

    if FAILS:
        print(f"\n{len(FAILS)} EPÄONNISTUI")
        sys.exit(1)
    print("\nKaikki uutuustestit OK")


if __name__ == "__main__":
    main()
