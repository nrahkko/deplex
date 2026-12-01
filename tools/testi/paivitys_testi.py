#!/usr/bin/env python3
"""TV-sovelluksen automaattinen päivitys ja jakelu (beta.25, 1.11.2026).

Päätös 1.11.2026: televisiot päivittävät Media TV -sovelluksen itse; uusi versio ensin
testitelevisioille (Philips), muille vasta ylläpitäjän julkaisusta.

  U1. Tarkistus: vain laitteen tunnisteella (selain 403, kirjautumaton 401); tyhjä kansio → ei päivitystä
  U2. Paketti jaossa: ei-testitelevisio ei saa ennen julkaisua; testitelevisio saa (versio, koko,
      tiiviste, osoite); sama tai uudempi versio ei saa; ilman versiota ei tarjota
  U3. Lataus: testitelevisio saa tiedoston (sisältö ja tiiviste täsmäävät); muu televisio ja selain 403
  U4. Ylläpito: televisiot versioineen (ilmoitettu ja käyttäjäagentista), testimerkintä;
      ei-ylläpitäjä, televisio ja kirjautumaton torjutaan; ilman CSRF:ää torjutaan
  U5. Julkaisu: väärä versio 409; oikea → kaikki televisiot saavat; tila säilyy kannassa
  U6. Pysäytys koskee myös testitelevisioita; jatko palauttaa
  U7. Tiiviste ei täsmää / apk puuttuu → pakettia ei jaeta lainkaan (tarkistus, lataus, julkaisu 409)
  U8. Uudempi paketti (13) julkaisun (12) jälkeen: vain testitelevisio; muut odottavat julkaisua
  U9. Testimerkintä: tuntematon televisio 404; merkinnän poisto
  U10. DELETE /api/laite/komennot: televisio poistuu puhelimen listalta heti, myös kesken kyselyn;
       uusi kysely palauttaa sen; selaimelta 403
  U11. (beta.34) Päivityskehotus komentokanavassa: Media palaa ruudulle ja testitelevisiolle on uudempi
       versio → komento "paivitys"; muulle ei; julkaisu kehottaa avoimet televisiot
Ajetaan puhtaaseen tietokantaan, DEPLEX_TV_JAKELU = TESTI_TV_JAKELU (aja_testit.sh).
"""
import hashlib
import json
import os
import shutil
import sys
import threading
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import CORE, FAILS, check, request, ydin_log_count  # noqa: E402
from etatoisto_testi import HOME_PHONE, HOME_TV, devices, login_owner, mediatv, pair, psql, tv, user  # noqa: E402

DIR = os.environ.get("TESTI_TV_JAKELU", "/tmp/media-testi/tv-jakelu")
UA = "MediaTV/0.1.0-beta.21 (Android 9; testi)"
_mtime = [time.time() - 1000]


def touch(path):
    # Välimuistin avain on koko ja muutosaika: jokainen kirjoitus saa eri ajan.
    _mtime[0] += 10
    os.utime(path, (_mtime[0], _mtime[0]))


def put(apk=None, manifest=None):
    os.makedirs(DIR, exist_ok=True)
    if apk is not None:
        with open(os.path.join(DIR, "media-tv.apk"), "wb") as f:
            f.write(apk)
        touch(os.path.join(DIR, "media-tv.apk"))
    if manifest is not None:
        with open(os.path.join(DIR, "media-tv.json"), "w", encoding="utf-8") as f:
            json.dump(manifest, f)
        touch(os.path.join(DIR, "media-tv.json"))


def package(code, name, body):
    put(body, {"versionCode": code, "versionName": name, "sha256": hashlib.sha256(body).hexdigest()})


def check_update(token, versio):
    q = f"?versio={versio}" if versio is not None else ""
    st, js = tv("GET", f"/api/laite/paivitys{q}", token=token)
    return st, (js or {}).get("paivitys"), js


def download(token):
    h = {"User-Agent": UA, "X-Real-Ip": HOME_TV}
    if token:
        h["Authorization"] = f"Bearer {token}"
    st, hd, raw = request(CORE, "GET", "/api/laite/paivitys/apk", h)
    return st, {k.lower(): v for k, v in hd}, raw


def admin(b, me, method, path, body=None):
    st, js, _ = b.api(method, path, body, csrf=me["csrf"] if method != "GET" else None)
    return st, js


def tvs(b):
    st, js, _ = b.api("GET", "/api/admin/tv")
    return st, js or {}


def by_id(js, did):
    return next((x for x in js.get("laitteet", []) if x["id"] == did), {})


def main():
    end = time.time() + 30
    while ydin_log_count("Jellyfin valmiina") < 1 and time.time() < end:
        time.sleep(0.3)
    shutil.rmtree(DIR, ignore_errors=True)
    os.makedirs(DIR)

    user("testi-sub-aino", "Aino Testi", ["role-admin"])
    a, me = login_owner()
    user("testi-sub-onni", "Onni Testi", ["role-user"])
    j, jme = login_owner()
    t1, d1 = pair(a, me, "Olohuoneen TV")
    t2, d2 = pair(j, jme, "Onnin TV")
    t3, d3 = pair(a, me, "Mökin TV")
    check("kolme televisiota liitetty", bool(t1) and bool(t2) and bool(t3))

    print("U1. Tarkistus")
    st, p, js = check_update(t1, 11)
    check("tyhjä kansio: 200 eikä päivitystä", st == 200 and p is None, (st, js))
    check("tarkista uudelleen 6 h välein", (js or {}).get("tarkistaUudelleen") == 21600, js)
    st, _, _ = a.api("GET", "/api/laite/paivitys?versio=11")
    check("selain ei saa tarkistaa (403)", st == 403, st)
    st, _ = tv("GET", "/api/laite/paivitys?versio=11")
    check("kirjautumaton 401", st == 401, st)
    st, s = tvs(a)
    check("ylläpito: jakelu käytössä, ei pakettia", st == 200 and s.get("jakelu") is True and s.get("paketti") is None, s)

    print("U2. Paketti jaossa, vain testitelevisiolle")
    apk12 = os.urandom(300_000)
    package(12, "0.1.0-beta.23", apk12)
    st, p, _ = check_update(t1, 11)
    check("ei testitelevisio: ei päivitystä ennen julkaisua", st == 200 and p is None, p)
    st, js = admin(a, me, "POST", "/api/admin/tv/testilaite", {"laite": d1, "testi": True})
    check("olohuoneen TV testitelevisioksi", st == 200 and d1 in js.get("testilaitteet", []), js)
    st, p, _ = check_update(t1, 11)
    ok = st == 200 and p and p["versionCode"] == 12 and p["versionName"] == "0.1.0-beta.23"
    check("testitelevisio saa version 12", ok, p)
    if p:
        check("koko ja tiiviste", p["koko"] == len(apk12) and p["sha256"] == hashlib.sha256(apk12).hexdigest(), p)
        check("latausosoite", p["osoite"] == "/api/laite/paivitys/apk", p)
    st, p, _ = check_update(t1, 12)
    check("sama versio: ei päivitystä", p is None, p)
    st, p, _ = check_update(t1, 14)
    check("uudempi asennettu: ei paluuta vanhempaan", p is None, p)
    st, p, _ = check_update(t1, None)
    check("ilman versiota ei tarjota", st == 200 and p is None, p)
    st, p, _ = check_update(t2, 11)
    check("toinen televisio: ei päivitystä", p is None, p)

    print("U3. Lataus")
    st, hd, raw = download(t1)
    check("testitelevisio lataa (200)", st == 200, st)
    check("sisältö täsmää", raw == apk12, len(raw))
    check("tiiviste otsakkeessa", hd.get("x-media-tv-sha256") == hashlib.sha256(apk12).hexdigest(), hd.get("x-media-tv-sha256"))
    check("Android-pakettityyppi", hd.get("content-type") == "application/vnd.android.package-archive", hd.get("content-type"))
    check("ei välimuistiin", hd.get("cache-control") == "no-store", hd.get("cache-control"))
    st, _, _ = download(t2)
    check("muu televisio ei lataa ennen julkaisua (403)", st == 403, st)
    st, _, _ = a.req("GET", "/api/laite/paivitys/apk")
    check("selain ei lataa (403)", st == 403, st)
    st, _, _ = download(None)
    check("kirjautumaton ei lataa (401)", st == 401, st)

    print("U4. Ylläpito")
    check_update(t1, 11)
    # Mökin TV: vanha sovellus, joka ei tarkista päivityksiä (vain komentokanava).
    tv("GET", "/api/laite/komennot?odota=0", token=t3)
    st, s = tvs(a)
    x1, x2 = by_id(s, d1), by_id(s, d3)
    check("paketti näkyy", (s.get("paketti") or {}).get("versionCode") == 12, s.get("paketti"))
    check("kolme televisiota", len(s.get("laitteet", [])) == 3, s.get("laitteet"))
    check("olohuone: nimi, tili, testi", x1.get("nimi") == "Olohuoneen TV" and x1.get("tili") == "Aino Testi" and x1.get("testi") is True, x1)
    check("olohuone: versio 11 ilmoitettu, automaattinen, ei ajan tasalla",
          x1.get("versionCode") == 11 and x1.get("automaattinen") is True and x1.get("ajanTasalla") is False, x1)
    check("olohuone: versionimi käyttäjäagentista", x1.get("versio") == "0.1.0-beta.21", x1.get("versio"))
    check("Mökin TV: vanha sovellus (ei tarkista), versio käyttäjäagentista",
          x2.get("automaattinen") is False and x2.get("versionCode") is None and x2.get("versio") == "0.1.0-beta.21" and x2.get("testi") is False, x2)
    check("ajat RFC 3339 -muodossa", isinstance(x1.get("nahty"), str) and "T" in x1["nahty"]
          and isinstance(x1.get("versioIlmoitettu"), str), (x1.get("nahty"), x1.get("versioIlmoitettu")))
    st, _, _ = j.api("GET", "/api/admin/tv")
    check("ei-ylläpitäjä 403", st == 403, st)
    st, _ = tv("GET", "/api/admin/tv", token=t1)
    check("televisio ei näe ylläpitoa (403)", st == 403, st)
    st, _ = tv("GET", "/api/admin/tv")
    check("kirjautumaton 401", st == 401, st)
    st, _, _ = a.api("POST", "/api/admin/tv/julkaise", {"versionCode": 12})
    check("julkaisu ilman CSRF:ää torjutaan", st == 403, st)
    st, _, _ = j.api("POST", "/api/admin/tv/julkaise", {"versionCode": 12}, csrf=jme["csrf"])
    check("ei-ylläpitäjä ei julkaise", st == 403, st)

    print("U5. Julkaisu")
    st, js = admin(a, me, "POST", "/api/admin/tv/julkaise", {"versionCode": 11})
    check("väärä versio 409", st == 409, (st, js))
    st, js = admin(a, me, "POST", "/api/admin/tv/julkaise", {"versionCode": 12})
    check("julkaisu 12", st == 200 and js.get("vakaa") == 12, (st, js))
    st, p, _ = check_update(t2, 11)
    check("Onnin TV saa nyt version 12", p and p["versionCode"] == 12, p)
    st, _, raw = download(t2)
    check("Onnin TV lataa", st == 200 and raw == apk12, st)
    kv = psql("select value from kv where key = 'tv_jakelu'")
    try:
        kvj = json.loads(kv)
    except ValueError:
        kvj = {}
    check("tila kannassa", kvj.get("vakaa") == 12 and d1 in kvj.get("testilaitteet", []) and kvj.get("pysaytetty") is False, kv)
    check("julkaisu kirjattu tarkastuslokiin", psql("select count(*) from audit_log where event = 'tv_julkaisu'") == "1",
          psql("select count(*) from audit_log where event = 'tv_julkaisu'"))
    st, s = tvs(a)
    check("ylläpito: vakaa 12", s.get("vakaa") == 12, s.get("vakaa"))

    print("U6. Pysäytys")
    st, js = admin(a, me, "POST", "/api/admin/tv/pysayta", {"pysaytetty": True})
    check("pysäytetty", st == 200 and js.get("pysaytetty") is True, js)
    check("testitelevisio ei saa", check_update(t1, 11)[1] is None)
    check("muu ei saa", check_update(t2, 11)[1] is None)
    check("lataus 403 pysäytettynä", download(t1)[0] == 403)
    st, js = admin(a, me, "POST", "/api/admin/tv/pysayta", {"pysaytetty": False})
    check("jakelu jatkuu", st == 200 and js.get("pysaytetty") is False, js)
    check("taas jaossa", (check_update(t2, 11)[1] or {}).get("versionCode") == 12)

    print("U7. Viallinen paketti")
    n0 = ydin_log_count("tiiviste ei täsmää")
    put(os.urandom(1000), None)  # apk vaihtuu, manifesti ei: tiiviste ei täsmää
    st, p, _ = check_update(t1, 11)
    check("tiiviste ei täsmää: ei tarjota", st == 200 and p is None, p)
    check("tiiviste ei täsmää: lataus 404", download(t1)[0] == 404)
    st, s = tvs(a)
    check("ylläpito: ei pakettia", s.get("paketti") is None, s.get("paketti"))
    st, _ = admin(a, me, "POST", "/api/admin/tv/julkaise", {"versionCode": 12})
    check("julkaisu ilman kelvollista pakettia 409", st == 409, st)
    check("varoitus lokissa", ydin_log_count("tiiviste ei täsmää") > n0)
    os.remove(os.path.join(DIR, "media-tv.apk"))
    check("apk puuttuu: ei tarjota", check_update(t1, 11)[1] is None)
    put(b"x", {"versionCode": 0, "versionName": "nolla", "sha256": hashlib.sha256(b"x").hexdigest()})
    check("versio 0 hylätään", check_update(t1, -1)[1] is None)
    put(None, {"versionName": "puuttuu"})
    check("puutteellinen manifesti hylätään", check_update(t1, 1)[1] is None)

    print("U8. Uudempi paketti julkaisun jälkeen")
    apk13 = os.urandom(200_000)
    package(13, "0.1.0-beta.23.1", apk13)
    st, p, _ = check_update(t1, 12)
    check("testitelevisio saa 13", p and p["versionCode"] == 13, p)
    check("muu (12) ei saa 13 ennen julkaisua", check_update(t2, 12)[1] is None)
    check("muu (11) ei saa 13 ennen julkaisua", check_update(t2, 11)[1] is None)
    st, hd, raw = download(t1)
    check("testitelevisio lataa 13", st == 200 and raw == apk13 and hd.get("x-media-tv-sha256") == hashlib.sha256(apk13).hexdigest(), st)
    check("muu ei lataa 13", download(t2)[0] == 403)
    st, s = tvs(a)
    check("ylläpito: olohuone ajan tasalla vasta 13:lla", by_id(s, d1).get("ajanTasalla") is False and by_id(s, d1).get("versionCode") == 12, by_id(s, d1))
    check_update(t1, 13)
    st, s = tvs(a)
    check("olohuone 13 = ajan tasalla", by_id(s, d1).get("ajanTasalla") is True, by_id(s, d1))

    print("U9. Testimerkintä")
    st, _ = admin(a, me, "POST", "/api/admin/tv/testilaite", {"laite": "00000000-0000-4000-8000-000000000000", "testi": True})
    check("tuntematon televisio 404", st == 404, st)
    st, js = admin(a, me, "POST", "/api/admin/tv/testilaite", {"laite": d1, "testi": False})
    check("merkintä pois", st == 200 and js.get("testilaitteet") == [], js)
    check("entinen testitelevisio ei saa julkaisematonta", check_update(t1, 12)[1] is None)
    admin(a, me, "POST", "/api/admin/tv/testilaite", {"laite": d1, "testi": True})
    admin(a, me, "POST", "/api/admin/tv/testilaite", {"laite": d1, "testi": True})
    check("ei kaksoismerkintää", json.loads(psql("select value from kv where key = 'tv_jakelu'")).get("testilaitteet") == [d1])

    print("U10. Televisio poistuu ruudulta")
    tv("GET", "/api/laite/komennot?odota=0", token=t1)
    st, js = devices(a, HOME_PHONE)
    check("olohuoneen TV listalla", len(mediatv(js, "Olohuoneen TV")) == 1, js)
    st, _ = tv("DELETE", "/api/laite/komennot", token=t1)
    check("poistuminen 204", st == 204, st)
    st, js = devices(a, HOME_PHONE)
    check("poistui listalta heti", mediatv(js, "Olohuoneen TV") == [], js)
    tv("GET", "/api/laite/komennot?odota=0", token=t1)
    st, js = devices(a, HOME_PHONE)
    check("uusi kysely palauttaa listalle", len(mediatv(js, "Olohuoneen TV")) == 1, js)
    res = {}

    def long_poll():
        t0 = time.time()
        res["st"] = tv("GET", "/api/laite/komennot?odota=12", token=t1)[0]
        res["s"] = time.time() - t0

    th = threading.Thread(target=long_poll, daemon=True)
    th.start()
    time.sleep(0.6)
    st, js = devices(a, HOME_PHONE)
    check("kyselyn aikana listalla", len(mediatv(js, "Olohuoneen TV")) == 1, js)
    tv("DELETE", "/api/laite/komennot", token=t1)
    th.join(timeout=8)
    check("käynnissä oleva kysely päättyy heti (204)", res.get("st") == 204 and res.get("s", 99) < 4, res)
    st, js = devices(a, HOME_PHONE)
    check("poistui listalta kesken kyselyn", mediatv(js, "Olohuoneen TV") == [], js)
    st, _, _ = a.api("DELETE", "/api/laite/komennot", csrf=me["csrf"])
    check("selain ei voi poistaa (403)", st == 403, st)
    st, _ = tv("DELETE", "/api/laite/komennot", token=t2)
    check("poistuminen ilman avointa kanavaa 204", st == 204, st)

    print("U11. Päivityskehotus (beta.34)")
    check_update(t1, 12)
    tv("DELETE", "/api/laite/komennot", token=t1)
    st, js = tv("GET", "/api/laite/komennot?odota=0", token=t1)
    check("testitelevisio palaa ruudulle: komento paivitys", st == 200 and (js or {}).get("komento", {}).get("tyyppi") == "paivitys", (st, js))
    st, js = tv("GET", "/api/laite/komennot?odota=0", token=t1)
    check("kehotus vain kerran", st == 204, (st, js))
    check_update(t3, 12)
    tv("DELETE", "/api/laite/komennot", token=t3)
    st, js = tv("GET", "/api/laite/komennot?odota=0", token=t3)
    check("muu televisio (versio 13 julkaisematta): ei kehotusta", st == 204, (st, js))
    kuuntelu = {}

    def kuuntele():
        kuuntelu["r"] = tv("GET", "/api/laite/komennot?odota=10", token=t3)

    th = threading.Thread(target=kuuntele, daemon=True)
    th.start()
    time.sleep(0.6)
    st, _ = admin(a, me, "POST", "/api/admin/tv/julkaise", {"versionCode": 13})
    th.join(timeout=8)
    st, js = kuuntelu.get("r", (0, None))
    check("julkaisu kehottaa kuuntelevaa televisiota heti", st == 200 and (js or {}).get("komento", {}).get("tyyppi") == "paivitys", (st, js))
    check_update(t3, 13)
    tv("DELETE", "/api/laite/komennot", token=t3)
    st, js = tv("GET", "/api/laite/komennot?odota=0", token=t3)
    check("ajan tasalla oleva televisio: ei kehotusta", st == 204, (st, js))

    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}:")
        for f in FAILS:
            print("  -", f)
        sys.exit(1)
    print("Kaikki päivitystestit OK")


if __name__ == "__main__":
    main()
