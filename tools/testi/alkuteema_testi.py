#!/usr/bin/env python3
"""Alkuteema rajapinnassa (beta.48, päätös 7.11.2026; suunnitelma osa 4, P-SKRIPTI A, P-TOISTO A).

  A1. Oletukset: profiilin valinta "oletus", tiedotteet päällä, ylläpitäjän oletus "pois" → ei alkuteemaa
  A2. Ylläpitäjän oletus Deplex-tunnus aikuisille: elokuva → tunnus; sama elokuva uudelleen → katselukerta;
      sarjan toinen jakso → katselukerta; ikkunan jälkeen taas; musiikki/sarja-laji → ei; lapselle oletus pois;
      virheellinen oletus 400; staattinen tunnus 200 ja Range 206
  A3. Oma video: kelpaava MP4 (H.264 + AAC) ja äänetön hyväksytään; liian pitkä, MPEG-4 Part 2, WebM, teksti,
      tyhjä nimi ja väärä kohde 400; lapsiprofiili ja ei-ylläpitäjä 403; jako 200 ja Range 206; tuntematon 404
  A4. Profiilin valinta: tietty video, satunnainen, pois, virheellinen 400, vanha asiakas säilyttää valinnan;
      aikuisten video lapselle → Deplex-tunnus eikä lapsi saa tiedostoa; pois käytöstä → Deplex-tunnus
  A5. Tiedotekortit: voimassa oleva näkyy (myös kun alkuteema pois), tuleva ja vanhentunut ei, väärä kohde ei,
      tiedotteet pois → ei; tarkistukset 400; muokkaus ja poisto
  A6. Videon poisto: tiedosto ja rivi pois, valinta → Deplex-tunnus
Ajetaan puhtaalla kannalla testipinoa vasten, katselukerta lyhyenä:
  DEPLEX_ALKUTEEMA_IKKUNA_S=3 (kaynnista.sh) ja python3 tools/testi/alkuteema_testi.py
"""
import datetime
import os
import secrets
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import FAILS, check  # noqa: E402
from omat_testi import login  # noqa: E402

KANSIO = os.environ.get("DEPLEX_ALKUTEEMAT") or os.path.join(os.environ.get("LOKI", "/tmp/media-testi"), "alkuteemat")
IKKUNA = int(os.environ.get("DEPLEX_ALKUTEEMA_IKKUNA_S", "3"))
VALMIS = "/alkuteema/tunnus.mp4"


def uusi_id():
    return secrets.token_hex(16)


def ffmpeg(polku, *args):
    subprocess.run(["ffmpeg", "-y", "-loglevel", "error", *args, polku], check=True)
    return open(polku, "rb").read()


def videot(tmp):
    v = {}
    v["ok"] = ffmpeg(f"{tmp}/ok.mp4", "-f", "lavfi", "-i", "testsrc=size=320x180:rate=25:duration=3",
                     "-f", "lavfi", "-i", "sine=frequency=440:duration=3", "-c:v", "libx264", "-pix_fmt", "yuv420p",
                     "-c:a", "aac", "-shortest", "-movflags", "+faststart")
    v["hiljainen"] = ffmpeg(f"{tmp}/hiljainen.mp4", "-f", "lavfi", "-i", "color=c=navy:size=160x90:rate=10:duration=2",
                            "-c:v", "libx264", "-pix_fmt", "yuv420p")
    v["pitka"] = ffmpeg(f"{tmp}/pitka.mp4", "-f", "lavfi", "-i", "color=c=black:size=64x36:rate=2:duration=35",
                        "-c:v", "libx264", "-pix_fmt", "yuv420p")
    v["mpeg4"] = ffmpeg(f"{tmp}/mpeg4.mp4", "-f", "lavfi", "-i", "testsrc=size=160x90:rate=10:duration=2", "-c:v", "mpeg4")
    v["webm"] = ffmpeg(f"{tmp}/v.webm", "-f", "lavfi", "-i", "testsrc=size=160x90:rate=10:duration=2", "-c:v", "libvpx-vp9", "-b:v", "50k")
    return v


def paatos(b, laji="movie", sarja=None, kohde=None):
    q = f"laji={laji}" + (f"&sarja={sarja}" if sarja else "")
    st, js, _ = b.api("GET", f"/api/items/{kohde or uusi_id()}/alkuteema?{q}")
    assert st == 200, (st, js)
    return js


def soitin(b):
    st, js, _ = b.api("GET", "/api/me/soitin")
    assert st == 200, (st, js)
    return js


def aseta(b, csrf, **m):
    p = soitin(b)
    perus = {k: v for k, v in p.items() if k not in ("options", "subtitleSize", "alkuteema", "tiedotteet")}
    return b.api("PUT", "/api/me/soitin", {**perus, **m}, csrf=csrf)


def iso(dt):
    return dt.astimezone(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def main():
    tmp = tempfile.mkdtemp(prefix="alkuteema-")
    v = videot(tmp)
    a, ame = login("testi-sub-alku", "Alku Testi", ["role-admin"])
    ac = ame["csrf"]

    print("A1. Oletukset")
    p = soitin(a)
    check("profiilin valinta oletus, tiedotteet päällä", (p.get("alkuteema"), p.get("tiedotteet")) == ("oletus", True), p)
    check("ylläpitäjän oletus pois, ei omia videoita", p["options"].get("alkuteemaOletus") == "pois" and p["options"].get("alkuteemat") == [], p["options"])
    js = paatos(a)
    check("ei alkuteemaa eikä korttia", js["video"] is None and js["kortti"] is None and js["syy"] == "pois", js)
    st, t, _ = a.api("GET", "/api/admin/alkuteemat")
    check("ylläpito: oletukset pois, omat videot käytössä, valmis tunnus", st == 200 and t["oletus"] == {"aikuiset": "pois", "lapset": "pois"}
          and t["omatVideot"] is True and t["valmis"]["url"] == VALMIS and t["videot"] == [] and t["kortit"] == [], (st, t))

    print("A2. Deplex-tunnus oletuksena aikuisille")
    st, t, _ = a.api("PUT", "/api/admin/alkuteemat/oletus", {"aikuiset": "valmis", "lapset": "pois"}, csrf=ac)
    check("oletus tallentui", st == 200 and t["oletus"] == {"aikuiset": "valmis", "lapset": "pois"}, (st, t))
    for arvo in ("oletus", "mainos", "video:123", ""):
        st, _, _ = a.api("PUT", "/api/admin/alkuteemat/oletus", {"aikuiset": arvo, "lapset": "pois"}, csrf=ac)
        check(f"virheellinen oletus {arvo!r} 400", st == 400, st)
    elokuva = uusi_id()
    js = paatos(a, kohde=elokuva)
    check("elokuva: Deplex-tunnus 5 s", js["video"] and js["video"]["url"] == VALMIS and js["video"]["kesto"] == 5.0 and js["video"]["id"] == "valmis", js)
    js = paatos(a, kohde=elokuva)
    check("sama elokuva heti uudelleen: katselukerta", js["video"] is None and js["syy"] == "katselukerta", js)
    sarja = uusi_id()
    js = paatos(a, "episode", sarja)
    check("sarjan jakso: tunnus", js["video"] is not None, js)
    js = paatos(a, "episode", sarja)
    check("saman sarjan toinen jakso: katselukerta", js["video"] is None and js["syy"] == "katselukerta", js)
    js = paatos(a, "episode", uusi_id())
    check("toisen sarjan jakso: tunnus", js["video"] is not None, js)
    for laji in ("series", "audio", "musicvideo", "tvchannel", ""):
        js = paatos(a, laji)
        check(f"laji {laji!r}: ei alkuteemaa", js["video"] is None and js["syy"] == "laji", js)
    st, _, _ = a.api("GET", "/api/items/..%2Fx/alkuteema?laji=movie")
    check("virheellinen tunniste 400/404", st in (400, 404), st)
    time.sleep(IKKUNA + 0.5)
    js = paatos(a, kohde=elokuva)
    check(f"katselukerran ({IKKUNA} s) jälkeen taas tunnus", js["video"] is not None, js)
    st, hd, raw = a.req("GET", VALMIS)
    check("tunnus jaetaan: 200 video/mp4", st == 200 and hd.get("content-type") == "video/mp4" and len(raw) > 100_000, (st, hd.get("content-type"), len(raw)))
    st, hd, raw = a.req("GET", VALMIS, headers={"Range": "bytes=0-99"})
    check("tunnus: Range 206", st == 206 and len(raw) == 100, (st, len(raw)))

    st, libs, _ = a.api("GET", "/api/libraries")
    lib = [l["id"] for l in libs.get("libraries", [])][:1]
    st, lapsi, _ = a.api("POST", "/api/profiles", {"name": "Lapsi Alku", "kind": "child", "maxRating": "7", "allowedLibraries": lib,
                                                   "avatarColor": "#4caf50"}, csrf=ac)
    assert st == 200, (st, lapsi)
    k, kme = login("testi-sub-alku", "Alku Testi", ["role-admin"])
    kc = kme["csrf"]
    k.api("POST", "/api/session/profile", {"profileId": lapsi["id"]}, csrf=kc)
    js = paatos(k)
    check("lapselle oletus pois: ei alkuteemaa", js["video"] is None and js["syy"] == "pois", js)
    check("lapsen asetuksissa oletus pois", soitin(k)["options"].get("alkuteemaOletus") == "pois", soitin(k)["options"])

    print("A3. Omat videot")
    def lataa(b, csrf, data, nimi="Joulu", kohde="kaikki"):
        from urllib.parse import quote
        return b.api("POST", f"/api/admin/alkuteemat/videot?nimi={quote(nimi)}&kohde={kohde}", data, csrf=csrf,
                     extra={"Content-Type": "application/octet-stream"})
    st, t, _ = lataa(a, ac, v["ok"])
    ok = t["videot"][0] if st == 200 and t.get("videot") else {}
    check("kelpaava MP4 hyväksytään", st == 200 and ok.get("nimi") == "Joulu" and abs(ok.get("kesto", 0) - 3.0) < 0.2
          and (ok.get("leveys"), ok.get("korkeus"), ok.get("aani")) == (320, 180, True) and ok.get("koko") == len(v["ok"]), (st, t))
    check("tiedosto kansiossa", os.path.getsize(os.path.join(KANSIO, f"{ok.get('id')}.mp4")) == len(v["ok"]), os.listdir(KANSIO))
    st, t, _ = lataa(a, ac, v["hiljainen"], "Hiljainen", "aikuiset")
    hiljainen = next((x for x in t.get("videot", []) if x["nimi"] == "Hiljainen"), {})
    check("äänetön MP4 hyväksytään (aikuisille)", st == 200 and hiljainen.get("aani") is False and hiljainen.get("kohde") == "aikuiset", (st, t))
    for nimi, data, sana in (("pitka", v["pitka"], "pitkä"), ("mpeg4", v["mpeg4"], "H.264"), ("webm", v["webm"], "MP4"),
                             ("teksti", b"<script>alert(1)</script>", "MP4"), ("tyhja", b"", "MP4")):
        st, js, _ = lataa(a, ac, data, nimi)
        check(f"{nimi}: 400 ({sana})", st == 400 and sana in (js or {}).get("message", js.get("error") if js else ""), (st, js))
    st, js, _ = lataa(a, ac, v["ok"], " ")
    check("tyhjä nimi 400", st == 400, (st, js))
    st, js, _ = lataa(a, ac, v["ok"], "X", "muut")
    check("väärä kohde 400", st == 400, (st, js))
    st, js, _ = lataa(k, kc, v["ok"], "Lapsen")
    check("lapsiprofiili ei voi ladata (403)", st == 403, (st, js))
    m, mme = login("testi-sub-alku-perhe", "Perhe Alku", ["role-user"])
    st, js, _ = lataa(m, mme["csrf"], v["ok"], "Perhe")
    check("ei-ylläpitäjä ei voi ladata (403)", st == 403, (st, js))
    st, hd, raw = a.req("GET", f"/api/alkuteemat/{ok['id']}/video")
    check("oma video jaetaan: 200 video/mp4", st == 200 and hd.get("content-type") == "video/mp4" and raw == v["ok"], (st, hd.get("content-type"), len(raw)))
    st, hd, raw = a.req("GET", f"/api/alkuteemat/{ok['id']}/video", headers={"Range": "bytes=10-19"})
    check("oma video: Range 206", st == 206 and raw == v["ok"][10:20], (st, len(raw)))
    st, _, _ = a.req("GET", f"/api/alkuteemat/{uusi_id()[:8]}-0000-4000-8000-000000000000/video")
    check("tuntematon video 404", st == 404, st)
    st, _, _ = m.req("GET", f"/api/alkuteemat/{ok['id']}/video")
    check("perheen aikuinen saa kaikille tarkoitetun videon", st == 200, st)

    print("A4. Profiilin valinta")
    p = soitin(a)
    nimet = sorted(x["nimi"] for x in p["options"]["alkuteemat"])
    check("aikuisen valinnoissa molemmat videot", nimet == ["Hiljainen", "Joulu"], p["options"])
    st, js, _ = aseta(a, ac, alkuteema=f"video:{ok['id']}")
    check("valinta tallentui", st == 200 and js["alkuteema"] == f"video:{ok['id']}", (st, js))
    js = paatos(a)
    check("valittu video", js["video"] and js["video"]["url"] == f"/api/alkuteemat/{ok['id']}/video" and js["video"]["nimi"] == "Joulu", js)
    st, js, _ = aseta(a, ac)
    check("vanha asiakas (ei kenttää) säilyttää valinnan", st == 200 and js["alkuteema"] == f"video:{ok['id']}", (st, js))
    st, js, _ = aseta(a, ac, alkuteema="satunnainen")
    nahdyt = {paatos(a)["video"]["nimi"] for _ in range(12)}
    check("satunnainen: omista videoista", st == 200 and nahdyt <= {"Joulu", "Hiljainen"} and nahdyt, nahdyt)
    for arvo in ("video:123", "mainos", "javascript:alert(1)"):
        st, _, _ = aseta(a, ac, alkuteema=arvo)
        check(f"virheellinen valinta {arvo!r} 400", st == 400, st)
    check("lapsen valinnoissa vain kaikille tarkoitettu", [x["nimi"] for x in soitin(k)["options"]["alkuteemat"]] == ["Joulu"], soitin(k)["options"])
    st, js, _ = aseta(k, kc, alkuteema=f"video:{hiljainen['id']}")
    js = paatos(k)
    check("aikuisten video lapsen valintana → Deplex-tunnus", st == 200 and js["video"] and js["video"]["url"] == VALMIS, (st, js))
    st, _, _ = k.req("GET", f"/api/alkuteemat/{hiljainen['id']}/video")
    check("lapsi ei saa aikuisten videotiedostoa (404)", st == 404, st)
    st, t, _ = a.api("PATCH", f"/api/admin/alkuteemat/videot/{ok['id']}", {"aktiivinen": False}, csrf=ac)
    check("video pois käytöstä", st == 200 and next(x for x in t["videot"] if x["id"] == ok["id"])["aktiivinen"] is False, (st, t))
    st, js, _ = aseta(a, ac, alkuteema=f"video:{ok['id']}")
    js = paatos(a)
    check("pois käytöstä oleva valinta → Deplex-tunnus", js["video"]["url"] == VALMIS, js)
    st, _, _ = m.req("GET", f"/api/alkuteemat/{ok['id']}/video")
    check("pois käytöstä oleva video ei jaeta muille (404)", st == 404, st)
    st, _, _ = a.req("GET", f"/api/alkuteemat/{ok['id']}/video")
    check("pääprofiili esikatselee pois käytöstä olevan (200)", st == 200, st)
    a.api("PATCH", f"/api/admin/alkuteemat/videot/{ok['id']}", {"aktiivinen": True, "nimi": "Joulutunnus"}, csrf=ac)
    st, js, _ = aseta(a, ac, alkuteema="pois")
    js = paatos(a)
    check("profiili pois: ei alkuteemaa", js["video"] is None and js["kortti"] is None, js)

    print("A5. Tiedotekortit")
    nyt = datetime.datetime.now(datetime.timezone.utc)
    kortti = {"otsikko": "Perheen leffailta", "teksti": "Pe klo 19\nPopparit mukaan", "kohde": "kaikki",
              "alkaa": iso(nyt - datetime.timedelta(hours=1)), "paattyy": iso(nyt + datetime.timedelta(days=1)), "kesto": 8}
    st, t, _ = a.api("POST", "/api/admin/alkuteemat/kortit", kortti, csrf=ac)
    check("kortti lisätty", st == 200 and len(t["kortit"]) == 1 and t["kortit"][0]["nimi"] == "Perheen leffailta", (st, t))
    kid = t["kortit"][0]["id"]
    js = paatos(a)
    check("voimassa oleva kortti näkyy, vaikka alkuteema on pois", js["video"] is None and js["kortti"]
          and (js["kortti"]["otsikko"], js["kortti"]["teksti"], js["kortti"]["kesto"]) == ("Perheen leffailta", "Pe klo 19\nPopparit mukaan", 8), js)
    js = paatos(k)
    check("kaikille tarkoitettu kortti näkyy lapselle", js["kortti"] is not None, js)
    st, _, _ = aseta(a, ac, tiedotteet=False)
    js = paatos(a)
    check("tiedotteet pois: ei korttia", st == 200 and js["kortti"] is None, js)
    aseta(a, ac, tiedotteet=True)
    for nimi, muutos in (("tuleva", {"alkaa": iso(nyt + datetime.timedelta(days=1)), "paattyy": None}),
                         ("vanhentunut", {"alkaa": None, "paattyy": iso(nyt - datetime.timedelta(minutes=1))}),
                         ("lapsille", {"kohde": "lapset"}), ("pois käytöstä", {"aktiivinen": False})):
        st, t, _ = a.api("PUT", f"/api/admin/alkuteemat/kortit/{kid}", {**kortti, **muutos}, csrf=ac)
        js = paatos(a)
        check(f"{nimi}: ei korttia aikuiselle", st == 200 and js["kortti"] is None, (st, js))
    js = paatos(k)
    check("pois käytöstä: ei korttia lapsellekaan", js["kortti"] is None, js)
    st, t, _ = a.api("PUT", f"/api/admin/alkuteemat/kortit/{kid}", {**kortti, "alkaa": None, "paattyy": None, "kohde": "lapset"}, csrf=ac)
    js = paatos(k)
    check("lapsille tarkoitettu ilman aikarajaa näkyy lapselle", st == 200 and js["kortti"] is not None and t["kortit"][0]["alkaa"] is None, (st, js))
    for nimi, rikki in (("kesto 2", {"kesto": 2}), ("kesto 20", {"kesto": 20}), ("tyhjä otsikko", {"otsikko": "  "}),
                        ("päättyy ennen alkua", {"alkaa": iso(nyt), "paattyy": iso(nyt - datetime.timedelta(hours=1))}),
                        ("väärä kohde", {"kohde": "kaikki ja kissat"}), ("liian pitkä teksti", {"teksti": "x" * 501})):
        st, js, _ = a.api("POST", "/api/admin/alkuteemat/kortit", {**kortti, **rikki}, csrf=ac)
        check(f"{nimi}: 400", st == 400, (st, js))
    st, js, _ = k.api("POST", "/api/admin/alkuteemat/kortit", kortti, csrf=kc)
    check("lapsiprofiili ei voi lisätä korttia (403)", st == 403, (st, js))
    st, t, _ = a.api("DELETE", f"/api/admin/alkuteemat/kortit/{kid}", csrf=ac)
    check("kortti poistettu", st == 200 and t["kortit"] == [], (st, t))
    st, _, _ = a.api("DELETE", f"/api/admin/alkuteemat/kortit/{kid}", csrf=ac)
    check("poistettu uudelleen 404", st == 404, st)

    print("A6. Videon poisto")
    aseta(a, ac, alkuteema=f"video:{ok['id']}")
    st, t, _ = a.api("DELETE", f"/api/admin/alkuteemat/videot/{ok['id']}", csrf=ac)
    check("video poistettu", st == 200 and [x["nimi"] for x in t["videot"]] == ["Hiljainen"], (st, t))
    check("tiedosto poistettu kansiosta", not os.path.exists(os.path.join(KANSIO, f"{ok['id']}.mp4")), os.listdir(KANSIO))
    check("ei keskeneräisiä tiedostoja", not [f for f in os.listdir(KANSIO) if f.endswith(".osa")], os.listdir(KANSIO))
    js = paatos(a)
    check("poistettu valinta → Deplex-tunnus", js["video"]["url"] == VALMIS, js)
    st, _, _ = a.req("GET", f"/api/alkuteemat/{ok['id']}/video")
    check("poistettu video 404", st == 404, st)
    st, t, _ = a.api("PUT", "/api/admin/alkuteemat/oletus", {"aikuiset": f"video:{hiljainen['id']}", "lapset": "satunnainen"}, csrf=ac)
    check("oletukseksi oma video ja satunnainen", st == 200 and t["oletus"]["lapset"] == "satunnainen", (st, t))
    st, _, _ = aseta(k, kc, alkuteema="oletus")
    js = paatos(k)
    check("lapsen satunnainen ilman lapsille sopivia videoita → Deplex-tunnus", js["video"]["url"] == VALMIS, js)

    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: " + "; ".join(FAILS))
        sys.exit(1)
    print("Alkuteema rajapinnassa toimii.")


if __name__ == "__main__":
    main()
