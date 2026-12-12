#!/usr/bin/env python3
"""Matkaversiot offline-katseluun (Deplex 0.28.0, Median 1.14.0:sta).

Ytimen asetukset (kaynnista.sh): DEPLEX_MATKA=$LOKI/matka, DEPLEX_MATKA_VALI_S=1. Testi tekee oikeat
mediatiedostot ffmpegillä, lisää ne testi-Jellyfiniin ja käynnistää oikean tekijän (`deplex-matka`, libx264).

  M1. Kopio: H.264 + AC-3 (MKV) → MP4, kuva kopioituna, ääni AAC-stereona; Range 206 ja HEAD; config.matka
  M2. Muunnos ja tekstitykset: VP9 + kaksi Opus-raitaa (WebM) → H.264, valittu ääniraita; suomenkielinen SRT
      WebVTT:nä (kuvatekstitys PGS ei mukana); olematon tekstitys 404
  M3. Oikeudet: ilman istuntoa 401, lapsiprofiili 403 (pyyntö ja tiedosto), kelvoton avain 404, olematon ääniraita 400,
      televisio 403, puhelinsovellus (Android, Sailfish) saa ladata
  M4. Virhe: puuttuva tiedosto → virhe ja syy; uusi pyyntö yrittää uudelleen
  M5. Ylläpito: lista, tekijä elossa, käyttö; poisto vie tiedostot ja tilan
"""
import json
import os
import shutil
import subprocess
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import CORE, FAILS, check, jf_ctl, request, ydin_log_count  # noqa: E402
from omat_testi import login  # noqa: E402
from laite_testi import poll, start, tv  # noqa: E402

LOKI = os.environ.get("LOKI", "/tmp/media-testi")
JUURI = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
KANSIO = os.path.join(LOKI, "matka")
MEDIA = os.path.join(LOKI, "matka-media")
FFMPEG = shutil.which("ffmpeg") or "/usr/local/bin/ffmpeg"


def ff(*args):
    subprocess.run([FFMPEG, "-loglevel", "error", "-y", *args], check=True)


def probe(polku):
    out = subprocess.run(["ffprobe", "-v", "error", "-show_streams", "-show_format", "-of", "json", polku], capture_output=True, text=True)
    return json.loads(out.stdout or "{}")


def odota(ehto, s=60):
    end = time.time() + s
    while time.time() < end:
        v = ehto()
        if v:
            return v
        time.sleep(0.5)
    return ehto()


def tiedostot():
    os.makedirs(os.path.join(MEDIA, "Kopio"), exist_ok=True)
    os.makedirs(os.path.join(MEDIA, "Muunnos"), exist_ok=True)
    kopio = os.path.join(MEDIA, "Kopio", "Kopio.mkv")
    muunnos = os.path.join(MEDIA, "Muunnos", "Muunnos.mkv")
    ff("-f", "lavfi", "-i", "testsrc=size=640x360:rate=25", "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000",
       "-t", "8", "-map", "0:v", "-map", "1:a", "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p",
       "-c:a", "ac3", "-ac", "6", "-b:a", "384k", kopio)
    ff("-f", "lavfi", "-i", "testsrc2=size=640x360:rate=25", "-f", "lavfi", "-i", "sine=frequency=300", "-f", "lavfi", "-i", "sine=frequency=900",
       "-t", "8", "-map", "0:v", "-map", "1:a", "-map", "2:a", "-c:v", "libvpx-vp9", "-deadline", "realtime", "-cpu-used", "8", "-b:v", "300k",
       "-c:a", "libopus", "-b:a", "48k", muunnos)
    return kopio, muunnos


def main():
    end = time.time() + 30
    while ydin_log_count("Jellyfin valmiina") < 1 and time.time() < end:
        time.sleep(0.3)
    kopio, muunnos = tiedostot()
    ik = jf_ctl("/_test/lisaa", {"avain": "matka-kopio", "kentat": {"Name": "Matka kopio", "Type": "Movie", "Library": "Elokuvat", "ProductionYear": 2020,
                                                               "OfficialRating": "K-7", "RunTimeTicks": 8 * 10_000_000, "Container": "mkv", "Media": "mkv", "Path": kopio,
                                                               "DateCreated": "2026-12-08T10:00:00Z"}})["Id"]
    im = jf_ctl("/_test/lisaa", {"avain": "matka-muunnos", "kentat": {"Name": "Matka muunnos", "Type": "Movie", "Library": "Elokuvat", "ProductionYear": 2021,
                                                                 "OfficialRating": "K-7", "RunTimeTicks": 8 * 10_000_000, "Container": "webm", "Media": "webm",
                                                                 "Path": muunnos, "DateCreated": "2026-12-08T10:00:00Z"}})["Id"]
    ip = jf_ctl("/_test/lisaa", {"avain": "matka-puuttuu", "kentat": {"Name": "Matka puuttuu", "Type": "Movie", "Library": "Elokuvat", "ProductionYear": 2022,
                                                                 "OfficialRating": "K-7", "RunTimeTicks": 8 * 10_000_000, "Container": "mkv", "Media": "mkv",
                                                                 "Path": os.path.join(MEDIA, "Ei", "Ei.mkv"), "DateCreated": "2026-12-08T10:00:00Z"}})["Id"]
    env = dict(os.environ, MATKA_KANSIO=KANSIO, MATKA_JUURET=MEDIA, MATKA_FFMPEG=FFMPEG, MATKA_KOODERI="libx264")
    tekija = subprocess.Popen([os.environ.get("MATKA_BIN", os.path.join(JUURI, "target", "debug", "deplex-matka"))], env=env,
                              stdout=open(os.path.join(LOKI, "matka-tekija.log"), "w"), stderr=subprocess.STDOUT)
    try:
        aja(ik, im, ip)
    finally:
        tekija.terminate()
        tekija.wait(10)
    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: {FAILS}")
        sys.exit(1)
    print("Kaikki matkaversiotestit läpi.")


def valmis(a, iid, body=None):
    s, js, _ = a.api("GET", f"/api/items/{iid}/matka" + (f"?aani={body['aani']}" if body and "aani" in body else ""))
    return js if s == 200 and js.get("tila") in ("valmis", "virhe") else None


def lataa(a, polku, alue=None):
    h = {"Range": alue} if alue else {}
    return a.req("GET", polku, headers=h)


def aja(ik, im, ip):
    a, me = login("testi-sub-matka", "Matka Testi", ["role-admin"])
    ac = me["csrf"]
    uat = {}
    aikuinen = {}

    def laite(nimi, ua):
        """Paritettu laite (tunniste) aikuisprofiililla; sovellustunniste `ua`."""
        if not aikuinen:
            _, libs, _ = a.api("GET", "/api/libraries")
            st, p, _ = a.api("POST", "/api/profiles", {"name": "Aikuinen Matka", "kind": "adult", "allowedLibraries": [x["id"] for x in libs.get("libraries", [])],
                                                       "avatarColor": "#2196f3"}, csrf=ac)
            assert st == 200, (st, p)
            aikuinen.update(p)
        _, js, _ = start(nimi)
        st, js2, _ = a.api("POST", "/api/laite/hyvaksy", {"code": js["code"], "approve": True, "name": nimi}, csrf=ac)
        assert st == 200, (st, js2)
        token = poll(js["poll"])[1]["token"]
        uat[token] = ua
        st, js3, _ = tv("POST", "/api/session/profile", {"profileId": aikuinen["id"]}, token=token, extra={"User-Agent": ua})
        assert st == 200, (st, js3)
        return token

    def laite_pyynto(token, method, path, body=None, extra=None):
        h = {"User-Agent": uat[token]}
        h.update(extra or {})
        if method == "GET" and "Range" in h:
            st, hd, raw = request(CORE, method, path, dict(h, Authorization=f"Bearer {token}"))
            return st, hd, raw
        return tv(method, path, body, token=token, extra=h)

    print("M1. Kopio")
    s, cfg, _ = a.api("GET", "/api/config")
    check("config.matka", s == 200 and cfg.get("matka") is True, cfg)
    s, js, _ = a.api("GET", f"/api/items/{ik}/matka")
    check("ennen pyyntöä tila ei", s == 200 and js["tila"] == "ei" and js["tapa"] == "kopio", (s, js))
    s, js, _ = a.api("POST", f"/api/items/{ik}/matka", {}, csrf=ac)
    check("pyyntö jonoon", s == 200 and js["tila"] in ("jonossa", "tekeilla") and len(js["avain"]) == 24, (s, js))
    avain_k = js["avain"]
    s2, js2, _ = a.api("POST", f"/api/items/{ik}/matka", {}, csrf=ac)
    check("toinen pyyntö palauttaa saman", s2 == 200 and js2["avain"] == avain_k, (s2, js2))
    v = odota(lambda: valmis(a, ik))
    check("kopio valmis", v and v["tila"] == "valmis" and v["video"] == f"/api/matka/{avain_k}/video" and v["koko"] > 0, v)
    st, hd, raw = lataa(a, f"/api/matka/{avain_k}/video")
    check("video 200 ja mp4", st == 200 and hd.get("content-type") == "video/mp4" and len(raw) == v["koko"], (st, hd.get("content-type"), len(raw)))
    tied = os.path.join(LOKI, "matka-kopio.mp4")
    open(tied, "wb").write(raw)
    p = probe(tied)
    koodekit = sorted((x["codec_type"], x["codec_name"], x.get("channels")) for x in p.get("streams", []))
    check("kuva kopioituna H.264, ääni AAC-stereo", koodekit == [("audio", "aac", 2), ("video", "h264", None)], koodekit)
    check("mp4 alkaa moov-osalla (faststart)", raw[:64].find(b"ftyp") >= 0 and raw.find(b"moov") < raw.find(b"mdat"), raw[:32])
    st, hd, raw = lataa(a, f"/api/matka/{avain_k}/video", "bytes=100-199")
    check("Range 206", st == 206 and len(raw) == 100 and hd.get("content-range", "").startswith("bytes 100-199/"), (st, hd.get("content-range")))
    st, hd, raw = a.req("HEAD", f"/api/matka/{avain_k}/video")
    check("HEAD 200", st == 200 and hd.get("accept-ranges") == "bytes", (st, hd))

    print("M2. Muunnos ja tekstitykset")
    s, js, _ = a.api("POST", f"/api/items/{im}/matka", {"aani": 2}, csrf=ac)
    check("muunnos jonoon", s == 200 and js["tapa"] == "muunnos" and js["avain"] != avain_k, (s, js))
    avain_m = js["avain"]
    v = odota(lambda: valmis(a, im, {"aani": 2}), 120)
    check("muunnos valmis", v and v["tila"] == "valmis", v)
    tekstit = (v or {}).get("tekstit", [])
    check("yksi tekstitys (suomi), ei PGS:ää", len(tekstit) == 1 and tekstit[0]["kieli"] == "fin", tekstit)
    st, hd, raw = lataa(a, f"/api/matka/{avain_m}/teksti/0")
    check("tekstitys WebVTT", st == 200 and raw.startswith(b"WEBVTT") and "text/vtt" in hd.get("content-type", ""), (st, raw[:20]))
    check("olematon tekstitys 404", lataa(a, f"/api/matka/{avain_m}/teksti/1")[0] == 404)
    st, _, raw = lataa(a, f"/api/matka/{avain_m}/video")
    tied = os.path.join(LOKI, "matka-muunnos.mp4")
    open(tied, "wb").write(raw)
    p = probe(tied)
    koodekit = sorted((x["codec_type"], x["codec_name"]) for x in p.get("streams", []))
    check("VP9 → H.264, yksi AAC-raita", st == 200 and koodekit == [("audio", "aac"), ("video", "h264")], koodekit)
    s, js, _ = a.api("GET", f"/api/items/{im}/matka?aani=1")
    check("toinen ääniraita on eri versio", s == 200 and js["tila"] == "ei", js)

    print("M3. Oikeudet")
    check("ilman istuntoa: tila 401", request(CORE, "GET", f"/api/items/{ik}/matka")[0] == 401)
    check("ilman istuntoa: video 401", request(CORE, "GET", f"/api/matka/{avain_k}/video")[0] == 401)
    check("kelvoton avain 404", a.api("GET", "/api/matka/..%2F..%2Fetc/video")[0] == 404)
    check("olematon avain 404", a.api("GET", "/api/matka/" + "0" * 24 + "/video")[0] == 404)
    check("olematon ääniraita 400", a.api("POST", f"/api/items/{im}/matka", {"aani": 9}, csrf=ac)[0] == 400)
    _, libs, _ = a.api("GET", "/api/libraries")
    lib = [x["id"] for x in libs.get("libraries", [])]
    s, lapsi, _ = a.api("POST", "/api/profiles", {"name": "Lapsi Matka", "kind": "child", "maxRating": "7", "allowedLibraries": lib, "avatarColor": "#4caf50"}, csrf=ac)
    assert s == 200, (s, lapsi)
    k, kme = login("testi-sub-matka", "Matka Testi", ["role-admin"])
    k.api("POST", "/api/session/profile", {"profileId": lapsi["id"]}, csrf=kme["csrf"])
    check("lapsi: pyyntö 403", k.api("POST", f"/api/items/{ik}/matka", {}, csrf=kme["csrf"])[0] == 403)
    check("lapsi: video 403", k.api("GET", f"/api/matka/{avain_k}/video")[0] == 403)
    # Laiteistunto: televisio ei saa matkaversiota, puhelinsovellus (Android, Sailfish) saa.
    telkka = laite("Olohuoneen TV", "MediaTV/0.28.0")
    check("televisio: pyyntö 403", laite_pyynto(telkka, "POST", f"/api/items/{ik}/matka", {})[0] == 403)
    check("televisio: video 403", laite_pyynto(telkka, "GET", f"/api/matka/{avain_k}/video")[0] == 403)
    for ua in ("MediaMobiili/0.28.0", "DeplexSailfish/0.28.0"):
        puh = laite("Puhelin " + ua, ua)
        s, js = laite_pyynto(puh, "GET", f"/api/items/{ik}/matka")[:2]
        check(f"{ua}: tila 200", s == 200 and js.get("tila") == "valmis", (s, js))
        st, hd, raw = laite_pyynto(puh, "GET", f"/api/matka/{avain_k}/video", None, {"Range": "bytes=0-9"})
        check(f"{ua}: video 206", st == 206 and len(raw) == 10, st)

    print("M4. Virhe")
    s, js, _ = a.api("POST", f"/api/items/{ip}/matka", {}, csrf=ac)
    check("puuttuva tiedosto jonoon", s == 200, (s, js))
    v = odota(lambda: valmis(a, ip))
    check("puuttuva tiedosto → virhe ja syy", v and v["tila"] == "virhe" and "löydy" in (v.get("syy") or ""), v)
    s, js, _ = a.api("POST", f"/api/items/{ip}/matka", {}, csrf=ac)
    check("uusi pyyntö yrittää uudelleen", s == 200 and js["tila"] in ("jonossa", "tekeilla"), js)
    odota(lambda: valmis(a, ip))

    print("M5. Ylläpito")
    s, adm, _ = a.api("GET", "/api/admin/matka")
    check("lista ja tekijä elossa", s == 200 and adm["kaytossa"] and adm["tekijaElossa"] and len(adm["versiot"]) >= 3 and adm["raja"] == 200_000_000_000, (s, adm and {k: adm[k] for k in ("kaytossa", "tekijaElossa", "raja")}))
    check("käyttö = valmiiden koko", adm["kaytetty"] == sum(x["koko"] or 0 for x in adm["versiot"] if x["tila"] == "valmis"), adm["kaytetty"])
    check("pyytäjä näkyy", any(x.get("pyytaja") == "Matka Testi" for x in adm["versiot"]), [x.get("pyytaja") for x in adm["versiot"]])
    check("lapsi ei näe ylläpitoa", k.api("GET", "/api/admin/matka")[0] in (401, 403))
    s, js, _ = a.api("DELETE", f"/api/admin/matka/{avain_k}", csrf=ac)
    check("poisto", s == 200, (s, js))
    check("tiedosto pois levyltä", not os.path.exists(os.path.join(KANSIO, "valmis", f"{avain_k}.mp4")))
    s, js, _ = a.api("GET", f"/api/items/{ik}/matka")
    check("tila poiston jälkeen ei", s == 200 and js["tila"] == "ei", js)
    check("video poiston jälkeen 404", a.api("GET", f"/api/matka/{avain_k}/video")[0] == 404)
    check("tekijän lokissa valmis", "deplex-matka: valmis" in open(os.path.join(LOKI, "matka-tekija.log")).read())


if __name__ == "__main__":
    main()
