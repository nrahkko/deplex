#!/usr/bin/env python3
"""Media-puhelinsovelluksen automaattinen päivitys (beta.57, päätös 10.11.2026) ja App Links -tiedosto.

  P1. Puhelin saa puhelimen paketin, televisio television paketin (sama osoite, tunniste ratkaisee)
  P2. Ennen julkaisua vain testipuhelin; julkaisu ?laji=mobiili → kaikki puhelimet; televisioiden jakelu ennallaan
  P3. Lataus: puhelin saa media-mobiili.apk:n (tiiviste täsmää); televisio ei saa puhelimen pakettia
  P4. Ylläpitonäkymä: puhelimet ?laji=mobiili, televisiot ilman puhelimia
  P5. /.well-known/assetlinks.json: paketti ja varmenteen sormenjälki
Ajetaan puhtaaseen tietokantaan, DEPLEX_TV_JAKELU = TESTI_TV_JAKELU (aja_testit.sh).
"""
import hashlib
import json
import os
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import CORE, FAILS, check, request, ydin_log_count  # noqa: E402
from etatoisto_testi import HOME_PHONE, HOME_TV, login_owner, pair, tv, user  # noqa: E402

DIR = os.environ.get("TESTI_TV_JAKELU", "/tmp/media-testi/tv-jakelu")
UA_MOB = "MediaMobiili/0.1.0-alpha.5 (Android 14; testi)"
_mtime = [time.time() - 1000]


def kirjoita(nimi, body, code, versio):
    os.makedirs(DIR, exist_ok=True)
    with open(os.path.join(DIR, f"{nimi}.apk"), "wb") as f:
        f.write(body)
    with open(os.path.join(DIR, f"{nimi}.json"), "w", encoding="utf-8") as f:
        json.dump({"versionCode": code, "versionName": versio, "sha256": hashlib.sha256(body).hexdigest()}, f)
    for e in ("apk", "json"):
        _mtime[0] += 10
        os.utime(os.path.join(DIR, f"{nimi}.{e}"), (_mtime[0], _mtime[0]))


def puhelin(b, me):
    st, js = tv("POST", "/api/laite/pariliitos", {"name": "Puhelin"}, ip=HOME_PHONE, extra={"User-Agent": UA_MOB})
    b.api("POST", "/api/laite/hyvaksy", {"code": js["code"], "approve": True}, csrf=me["csrf"])
    st, t = tv("POST", "/api/laite/pariliitos/tila", {"poll": js["poll"]}, ip=HOME_PHONE, extra={"User-Agent": UA_MOB})
    return t["token"], t["deviceId"]


def tarkista(token, versio, mob=True):
    extra = {"User-Agent": UA_MOB} if mob else None
    st, js = tv("GET", f"/api/laite/paivitys?versio={versio}", token=token, ip=HOME_PHONE if mob else HOME_TV, extra=extra)
    return st, (js or {}).get("paivitys")


def lataa(token, mob=True):
    h = {"User-Agent": UA_MOB if mob else "MediaTV/0.1.0-beta.46 (Android 9; testi)", "X-Real-Ip": HOME_PHONE, "Authorization": f"Bearer {token}"}
    st, hd, raw = request(CORE, "GET", "/api/laite/paivitys/apk", h)
    return st, {k.lower(): v for k, v in hd}, raw


def main():
    end = time.time() + 30
    while ydin_log_count("Jellyfin valmiina") < 1 and time.time() < end:
        time.sleep(0.3)
    user("testi-sub-aino", "Aino Testi", ["role-admin"])
    a, me = login_owner()
    p1, p1id = puhelin(a, me)
    p2, p2id = puhelin(a, me)
    t1, t1id = pair(a, me, "Olohuone")
    mob_apk = b"puhelin-apk-5"
    kirjoita("media-mobiili", mob_apk, 5, "0.1.0-alpha.5")
    kirjoita("media-tv", b"tv-apk-25", 25, "0.1.0-beta.47")

    print("P1. Oikea paketti oikealle sovellukselle")
    st, js, _ = a.api("POST", "/api/admin/tv/testilaite?laji=mobiili", {"laite": p1id, "testi": True}, csrf=me["csrf"])
    check("testipuhelin merkitty", st == 200, (st, js))
    st, pv = tarkista(p1, 4)
    check("testipuhelin saa alpha.5:n", st == 200 and pv and pv["versionCode"] == 5 and pv["versionName"] == "0.1.0-alpha.5", (st, pv))
    st, pv = tarkista(p2, 4)
    check("muu puhelin ei saa ennen julkaisua", st == 200 and pv is None, (st, pv))
    st, pv = tarkista(t1, 24, mob=False)
    check("televisio ei saa puhelimen pakettia (ei testi-TV)", st == 200 and pv is None, (st, pv))
    a.api("POST", "/api/admin/tv/testilaite", {"laite": t1id, "testi": True}, csrf=me["csrf"])
    st, pv = tarkista(t1, 24, mob=False)
    check("testitelevisio saa TV-paketin", pv and pv["versionCode"] == 25, pv)
    st, pv = tarkista(p1, 5)
    check("sama versio: ei päivitystä", pv is None, pv)

    print("P2. Julkaisu")
    st, js, _ = a.api("POST", "/api/admin/tv/julkaise?laji=mobiili", {"versionCode": 4}, csrf=me["csrf"])
    check("väärä versio 409", st == 409, (st, js))
    st, js, _ = a.api("POST", "/api/admin/tv/julkaise?laji=mobiili", {"versionCode": 5}, csrf=me["csrf"])
    check("julkaisu puhelimille", st == 200 and js["vakaa"] == 5, (st, js))
    st, pv = tarkista(p2, 4)
    check("kaikki puhelimet saavat", pv and pv["versionCode"] == 5, pv)
    st, js, _ = a.api("GET", "/api/admin/tv")
    check("televisioiden julkaisu ennallaan", js["vakaa"] is None, js.get("vakaa"))

    print("P3. Lataus")
    st, hd, raw = lataa(p2)
    check("puhelin lataa puhelimen paketin", st == 200 and raw == mob_apk and hd.get("x-media-tv-sha256") == hashlib.sha256(mob_apk).hexdigest(), st)
    st, hd, raw = lataa(t1, mob=False)
    check("testitelevisio lataa TV-paketin", st == 200 and raw == b"tv-apk-25", st)

    print("P6. Ensiasennus selaimesta (beta.60)")
    st, js, _ = a.api("GET", "/api/me/mobiilisovellus")
    check("selain: sovellus tarjolla (versio ja koko)", st == 200 and js["sovellus"] and js["sovellus"]["versionName"] == "0.1.0-alpha.5"
          and js["sovellus"]["koko"] == len(mob_apk), (st, js))
    st, hd, raw = a.req("GET", "/api/me/mobiilisovellus/apk")
    check("selain lataa paketin liitteenä", st == 200 and raw == mob_apk and "media-0.1.0-alpha.5.apk" in hd.get("content-disposition", "")
          and hd.get("content-type") == "application/vnd.android.package-archive", (st, hd))
    st, _, _ = request(CORE, "GET", "/api/me/mobiilisovellus/apk", {"X-Real-Ip": HOME_PHONE})
    check("ilman kirjautumista 401", st == 401, st)
    st, _, _ = request(CORE, "GET", "/api/me/mobiilisovellus/apk", {"X-Real-Ip": HOME_PHONE, "Authorization": f"Bearer {p2}", "User-Agent": UA_MOB})
    check("laiteistunto ei saa ensiasennusta (403)", st == 403, st)
    a.api("POST", "/api/admin/tv/pysayta?laji=mobiili", {"pysaytetty": True}, csrf=me["csrf"])
    st, js, _ = a.api("GET", "/api/me/mobiilisovellus")
    st2, _, _ = a.req("GET", "/api/me/mobiilisovellus/apk")
    check("jakelu pysäytetty: ei tarjolla, lataus 404", st == 200 and js["sovellus"] is None and st2 == 404, (st, js, st2))
    a.api("POST", "/api/admin/tv/pysayta?laji=mobiili", {"pysaytetty": False}, csrf=me["csrf"])
    st, js, _ = a.api("GET", "/api/me/mobiilisovellus")
    check("jakelu jatkuu: tarjolla taas", js["sovellus"] is not None, js)

    print("P4. Ylläpitonäkymä")
    st, js, _ = a.api("GET", "/api/admin/tv?laji=mobiili")
    nimet = sorted(l["id"] for l in js["laitteet"])
    check("puhelinlista: kaksi puhelinta, versio tunnisteesta", st == 200 and nimet == sorted([p1id, p2id])
          and all(l["versio"] == "0.1.0-alpha.5" for l in js["laitteet"]) and js["paketti"]["versionCode"] == 5, js)
    st, js, _ = a.api("GET", "/api/admin/tv")
    check("televisiolista ilman puhelimia", [l["id"] for l in js["laitteet"]] == [t1id], js["laitteet"])

    print("P5. App Links")
    st, hd, raw = request(CORE, "GET", "/.well-known/assetlinks.json", {"Accept": "application/json"})
    js = json.loads(raw) if st == 200 else None
    check("assetlinks: paketti ja sormenjälki", st == 200 and js[0]["target"]["package_name"] == "io.github.nrahkko.deplex.mobile"
          and js[0]["target"]["sha256_cert_fingerprints"][0].replace(":", "").lower().startswith("3a5d04ac")
          and dict((k.lower(), v) for k, v in hd).get("content-type", "").startswith("application/json"), (st, raw[:200]))

    print()
    if FAILS:
        print(f"VIRHEITÄ {len(FAILS)}: {FAILS}")
        sys.exit(1)
    print("Puhelinsovelluksen päivitys OK")


if __name__ == "__main__":
    main()
