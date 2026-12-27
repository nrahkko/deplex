#!/usr/bin/env python3
"""Ytimen rajapintatesti testi-OIDC:tä ja testi-Jellyfiniä vasten.

Käy läpi kirjautumisen, profiilit, PIN-lukituksen, uudelleenkirjautumisen,
lapsiprofiilin rajaukset, musiikin, toistopäätökset, striimien allekirjoituksen,
CSRF-suojan ja back-channel logoutin. Tulostaa jokaisen tarkistuksen.
"""
import base64
import http.client
import json
import os
import re
import struct
import sys
import time
import urllib.parse
import zlib
from datetime import datetime

CORE = ("127.0.0.1", 8080)
OIDC = ("127.0.0.1", 9100)
JF = ("127.0.0.1", 9200)
CAST_CTL = ("127.0.0.1", 9302)
MEDIA = os.path.join(os.path.dirname(os.path.abspath(__file__)), "media")
FAILS = []


def png_bytes(w, h, rgba=(200, 40, 40, 255)):
    """Yksivärinen PNG ilman lisäkirjastoja (profiilikuvan testit)."""
    raw = b"".join(b"\x00" + bytes(rgba) * w for _ in range(h))

    def chunk(t, d):
        return struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d) & 0xFFFFFFFF)

    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 6, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b""))


def jpeg_size(b):
    """JPEGin leveys ja korkeus SOF-lohkosta."""
    i = 2
    while i + 9 < len(b) and b[i] == 0xFF:
        m, ln = b[i + 1], struct.unpack(">H", b[i + 2:i + 4])[0]
        if m in (0xC0, 0xC1, 0xC2):
            h, w = struct.unpack(">HH", b[i + 5:i + 9])
            return w, h
        i += 2 + ln
    return None


def check(name, cond, detail=""):
    print(("  OK  " if cond else "  VIRHE ") + name + (f" — {detail}" if detail and not cond else ""))
    if not cond:
        FAILS.append(name)


# Pyynnön aikakatkaisu sekunteina; pitkään kestävät testit (beta.39: tekstityksen odotus 25 s) nostavat sitä hetkeksi.
TIMEOUT = 15


def request(host, method, path, headers=None, body=None):
    c = http.client.HTTPConnection(*host, timeout=TIMEOUT)
    data = None
    h = dict(headers or {})
    if body is not None:
        data = json.dumps(body).encode() if not isinstance(body, (bytes, str)) else (body.encode() if isinstance(body, str) else body)
        h.setdefault("Content-Type", "application/json")
    c.request(method, path, body=data, headers=h)
    r = c.getresponse()
    raw = r.read()
    return r.status, r.getheaders(), raw


class Browser:
    def __init__(self):
        self.cookies = {}

    def _store(self, headers):
        for k, v in headers:
            if k.lower() == "set-cookie":
                nv = v.split(";")[0]
                name, _, val = nv.partition("=")
                attrs = v.lower()
                # J3: Secure ja __Host--etuliite vain https-osoitteella; testipino toimii osoitteessa http://localhost:8080,
                # joten evästeet ovat media_session ja media_oidc.
                assert "httponly" in attrs and "samesite=lax" in attrs, f"evästeen attribuutit: {v}"
                if "max-age=0" in attrs or val == "":
                    self.cookies.pop(name, None)
                else:
                    self.cookies[name] = val

    def req(self, method, path, body=None, headers=None, host=CORE):
        h = dict(headers or {})
        if self.cookies and host == CORE:
            h["Cookie"] = "; ".join(f"{k}={v}" for k, v in self.cookies.items())
        st, hd, raw = request(host, method, path, h, body)
        if host == CORE:
            self._store(hd)
        return st, dict((k.lower(), v) for k, v in hd), raw

    def api(self, method, path, body=None, csrf=None, extra=None):
        h = {"Accept": "application/json"}
        if csrf:
            h["X-CSRF-Token"] = csrf
            h["Origin"] = "http://localhost:8080"
            # Selaimessa Origin ja Host ovat samaa alkuperää (Deplex 0.3: ilman osoitetta ydin vertaa niitä).
            h["Host"] = "localhost:8080"
        h.update(extra or {})
        st, hd, raw = self.req(method, path, body, h)
        try:
            js = json.loads(raw) if raw else None
        except ValueError:
            js = None
        return st, js, hd

    def login(self, reauth=False, next_path="/", provider=None):
        q = urllib.parse.urlencode({"next": next_path, **({"reauth": "1"} if reauth else {}), **({"provider": provider} if provider else {})})
        st, hd, _ = self.req("GET", f"/auth/login?{q}")
        assert st == 302, st
        loc = urllib.parse.urlparse(hd["location"])
        st2, hd2, raw2 = request(OIDC, "GET", loc.path + "?" + loc.query)
        if st2 != 302:
            return st2, None
        cb = urllib.parse.urlparse(hd2["Location"] if "Location" in hd2 else dict(hd2)["Location"])
        st3, hd3, raw3 = self.req("GET", cb.path + "?" + cb.query)
        return st3, hd3


def oidc_ctl(path, body):
    st, _, raw = request(OIDC, "POST", path, {}, body)
    return json.loads(raw)


def jf_state():
    st, _, raw = request(JF, "GET", "/_test/state")
    return json.loads(raw)


def jf_ctl(path, body):
    st, _, raw = request(JF, "POST", path, {}, body)
    return json.loads(raw)


def jf_log():
    st, _, raw = request(JF, "GET", "/_test/log")
    return json.loads(raw)


def cast_state():
    st, _, raw = request(CAST_CTL, "GET", "/_cast/state")
    return json.loads(raw)


def cast_ctl(path, body=None):
    st, _, raw = request(CAST_CTL, "POST", path, {}, body or {})
    return json.loads(raw)


def iso_ts(s):
    """Jellyfinin ja ytimen ISO-ajat (myös 7–9 desimaalia) → Unix-aika."""
    return datetime.fromisoformat(s.replace("Z", "+00:00")).timestamp()


def iso_now(offset=0):
    return time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime(time.time() + offset))


def ohita_velho():
    """J6: merkitsee asennuksen tehdyksi tuoreessa kannassa. Ilman tätä kirjautumaton etusivu ohjaa asennusvelhoon
    (ei tilejä eikä merkintää), eikä kirjautumissivua näe. Testit, joiden aihe on kirjautumaton näkymä, kutsuvat tätä."""
    import subprocess
    sql = "insert into app_setting (key, value) values ('setup_completed', '{\\\"how\\\": \\\"testi\\\"}') on conflict (key) do nothing"
    subprocess.run(["su", "postgres", "-c", f'psql -q -d media -c "{sql}"'], check=True)


def lower(headers):
    return {k.lower(): v for k, v in (headers.items() if isinstance(headers, dict) else headers)}


def ydin_log_count(fragment):
    """Ytimen lokin rivit, joissa on annettu merkkijono (kaynnista.sh kirjoittaa lokin).
    Kenttä haetaan lainausmerkkeineen ("yle-vara"), kuten palvelimen tarkistus tuotannon
    JSON-lokista: tekstimuodossa kentän nimen ja arvon välissä on värikoodeja."""
    path = os.path.join(os.environ.get("LOKI", "/tmp/media-testi"), "ydin.log")
    with open(path, encoding="utf-8", errors="replace") as f:
        return sum(1 for line in f if fragment in line)


def channel_gid(key):
    """Testi-Jellyfinin kanavatunniste (mock_jellyfin.gid)."""
    import hashlib
    return hashlib.md5(("ch:" + key).encode()).hexdigest()


def cast_devices(b, probe=False):
    st, dv, _ = b.api("GET", "/api/cast/devices" + ("?probe=true" if probe else ""))
    return st, ({d["id"]: d for d in dv["devices"]} if st == 200 else {})


def main():
    # 1.4 (5.12.2026): ydin luo kirjastot taustalla Jellyfinin valmistuttua; odotetaan, ettei kohdan 4 kirjastotarkistus
    # kilpaile luonnin kanssa (aiemmin satunnainen "kolme kirjastoa" -virhe).
    end = time.time() + 30
    while ydin_log_count("kirjastojen skannaus käynnistetty") < 1 and time.time() < end:
        time.sleep(0.2)
    b = Browser()
    print("1. Kirjautuminen")
    st, js, _ = b.api("GET", "/api/me")
    check("ilman istuntoa /api/me = 401", st == 401, st)
    st, hd, _ = b.req("GET", "/auth/login?next=//evil.example")
    check("login ohjaa IdP:hen", st == 302 and "127.0.0.1:9100/application/o/authorize/" in hd["location"])
    q = dict(urllib.parse.parse_qsl(urllib.parse.urlparse(hd["location"]).query))
    check("PKCE S256 ja nonce mukana", q.get("code_challenge_method") == "S256" and len(q.get("nonce", "")) > 20)
    check("oidc-eväste asetettu", "media_oidc" in b.cookies)
    st, hd = b.login(next_path="//evil.example")
    check("callback ohjaa sovellukseen, ei avointa uudelleenohjausta", st in (302, 303) and hd["location"] == "/", (st, hd.get("location")))
    check("istuntoeväste asetettu, oidc-eväste poistettu", "media_session" in b.cookies and "media_oidc" not in b.cookies)
    st, me, _ = b.api("GET", "/api/me")
    check("me: kirjautunut, ei profiilia", st == 200 and me["profile"] is None and me["account"]["isAdmin"] is True, me)
    check("me: pääprofiililla ei vielä PIN-koodia", me["ownerHasPin"] is False)
    csrf = me["csrf"]
    owner = me["ownerId"]

    print("2. CSRF")
    st, js, _ = b.api("POST", "/api/session/profile", {"profileId": owner})
    check("POST ilman CSRF-otsaketta = 403", st == 403, (st, js))
    st, js, _ = b.api("POST", "/api/session/profile", {"profileId": owner}, csrf=csrf, extra={"Origin": "https://evil.example"})
    check("POST väärällä originilla = 403", st == 403, (st, js))

    print("3. Pääprofiili ja PIN")
    st, me, _ = b.api("POST", "/api/session/profile", {"profileId": owner}, csrf=csrf)
    check("pääprofiili aukeaa ensimmäisellä kerralla ilman PIN-koodia", st == 200 and me["profile"]["kind"] == "owner", (st, me))
    st, mods, _ = b.api("GET", "/api/modules")
    got = [(m["id"], m["available"], m["visibility"]) for m in mods["modules"]]
    check("pääprofiili näkee omat palvelut ja pelit, alhaalla oleva merkitty",
          got == [("kuvat", True, "paaprofiili"), ("pilvi", False, "paaprofiili"), ("pelit", True, "kaikki")], got)
    # Kotiverkon palvelu (26.10.2026): kodin ulkopuolelta kortti ilman linkkiä, viesti mukana.
    VIESTI = "Pelit toimivat kotiverkossa, tulossa myöhemmin myös kodin ulkopuolelle."
    def tavoitettavat(ip=None):
        _, js, _ = b.api("GET", "/api/modules", extra={"X-Real-Ip": ip} if ip else None)
        return {m["id"]: (m["reachable"], m["homeOnly"], m.get("awayMessage")) for m in js["modules"]}
    ulkoa = tavoitettavat("203.0.113.10")
    check("kodin ulkopuolelta pelit ei tavoitettavissa, viesti mukana", ulkoa["pelit"] == (False, True, VIESTI), ulkoa)
    check("kodin ulkopuolelta muut palvelut linkkeinä", ulkoa["kuvat"][0] is True and ulkoa["kuvat"][1] is False, ulkoa)
    check("ilman osoitetta pelit tulkitaan kodin ulkopuoliseksi", tavoitettavat()["pelit"][0] is False)
    check("kotiverkosta pelit linkkinä", tavoitettavat("10.20.1.12")["pelit"][0] is True)
    check("meshistä pelit linkkinä", tavoitettavat("100.64.0.4")["pelit"][0] is True)
    st, js, _ = b.api("POST", f"/api/profiles/{owner}/pin", {"pin": "12"}, csrf=csrf)
    check("liian lyhyt PIN hylätään", st == 400, st)
    st, me, _ = b.api("POST", f"/api/profiles/{owner}/pin", {"pin": "2468"}, csrf=csrf)
    check("PIN asetettu", st == 200 and me["ownerHasPin"] and me["pinFresh"], (st, me))
    state = jf_state()
    names = [u["Name"] for u in state["users"].values()]
    check("pääprofiilille luotiin Jellyfin-käyttäjä", any(n.startswith("p-") for n in names), names)

    print("4. Media pääprofiilissa")
    st, libs, _ = b.api("GET", "/api/libraries")
    check("kolme kirjastoa, yksi musiikkia", st == 200 and len(libs["libraries"]) == 3
          and [l["type"] for l in libs["libraries"]].count("music") == 1, libs)
    lib = {l["name"]: l["id"] for l in libs["libraries"]}
    st, home, _ = b.api("GET", "/api/home")
    check("kotinäkymä: uusimmat-rivit ja nosto", st == 200 and len(home["rows"]) >= 2 and home["hero"] is not None, home and [r["id"] for r in home["rows"]])
    st, items, _ = b.api("GET", f"/api/items?parentId={lib['Elokuvat']}&type=movie&sort=name")
    check("pääprofiili näkee kaikki 4 elokuvaa", st == 200 and items["total"] == 4, items and items.get("total"))
    m1 = next(i for i in items["items"] if i["name"] == "Revontulten yö")
    m2 = next(i for i in items["items"] if i["name"] == "Vanha elokuva")
    check("kuvat kulkevat ytimen kautta", m1["images"]["poster"].startswith("/img/") and "api_key" not in json.dumps(items))
    st, hd, raw = b.req("GET", m1["images"]["poster"] + "&w=300")
    check("kuva latautuu istunnolla", st == 200 and hd.get("content-type") == "image/jpeg" and len(raw) > 1000, (st, hd.get("content-type")))
    st, hd, _ = request(CORE, "GET", m1["images"]["poster"])
    check("kuva ilman istuntoa = 401", st == 401, st)
    st, det, _ = b.api("GET", f"/api/items/{m1['id']}")
    check("kohteen tiedot ja tekniset tiedot", st == 200 and det["media"]["container"] == "webm" and det["people"], det and det.get("media"))
    st, js, _ = b.api("GET", "/api/items/..%2F..%2Fetc")
    check("virheellinen tunniste hylätään", st in (400, 404), st)
    st, res, _ = b.api("GET", "/api/search?q=revon")
    check("haku löytää", st == 200 and any(i["name"] == "Revontulten yö" for i in res["items"]), res)

    print("4b. Musiikki")
    mus = lib["Musiikki"]
    st, al, _ = b.api("GET", f"/api/music/albums?parentId={mus}")
    names = [a["name"] for a in al["items"]] if al else None
    check("albumit, uusin ensin", st == 200 and al["total"] == 3 and names == ["Ruoktu", "Talvi", "Kesä"], (st, names))
    ruoktu = al["items"][0]
    talvi = al["items"][1]
    kesa = al["items"][2]
    check("albumilla kansi, esittäjä ja tyyppi", ruoktu["type"] == "album" and ruoktu["albumArtist"] == "Gáisá"
          and ruoktu["images"]["poster"].startswith("/img/") and ruoktu["year"] == 2024, ruoktu)
    check("albumi ilman kantta: ei kuvaosoitetta", kesa["images"]["poster"] is None, kesa["images"])
    st, hd, raw = b.req("GET", ruoktu["images"]["poster"])
    check("albumin kansi latautuu", st == 200 and len(raw) > 1000, st)
    st, js, _ = b.api("GET", f"/api/music/albums?parentId={mus}&sort=name")
    check("albumit nimen mukaan", [a["name"] for a in js["items"]] == ["Kesä", "Ruoktu", "Talvi"], js and [a["name"] for a in js["items"]])
    st, js, _ = b.api("GET", f"/api/music/albums?parentId={mus}&sort=year")
    check("albumit vuoden mukaan, uusin ensin", [a["year"] for a in js["items"]] == [2024, 2021, 2019], js and [a["year"] for a in js["items"]])
    st, js, _ = b.api("GET", f"/api/music/albums?parentId={mus}&sort=artist")
    check("albumit esittäjän mukaan", [a["albumArtist"] for a in js["items"]] == ["Gáisá", "Gáisá", "Tunturikuoro"], js)
    st, js, _ = b.api("GET", f"/api/music/albums?parentId={mus}&limit=2&start=2")
    check("albumien sivutus", st == 200 and js["total"] == 3 and len(js["items"]) == 1 and js["start"] == 2, js)
    st, js, _ = b.api("GET", f"/api/music/albums?parentId={mus}&genre=Folk")
    check("albumit tyylilajin mukaan", sorted(a["name"] for a in js["items"]) == ["Kesä", "Ruoktu"], js and [a["name"] for a in js["items"]])
    st, js, _ = b.api("GET", f"/api/genres?parentId={mus}")
    check("musiikin tyylilajit", st == 200 and js["genres"] == ["Folk", "Joiku", "Kuoro"], js)
    st, js, _ = b.api("GET", "/api/music/albums?sort=huono")
    check("tuntematon lajittelu hylätään", st == 400, st)
    st, js, _ = b.api("GET", "/api/music/albums?artistId=..%2F..")
    check("virheellinen esittäjätunniste hylätään", st in (400, 404), st)
    st, ar, _ = b.api("GET", f"/api/music/artists?parentId={mus}")
    check("albumiesittäjät aakkosissa, pelkkä vierailija ei listalla", st == 200 and [a["name"] for a in ar["items"]] == ["Gáisá", "Tunturikuoro"], ar)
    gaisa = ar["items"][0]
    check("esittäjäkuva ja kuvaton esittäjä", gaisa["images"]["poster"] and ar["items"][1]["images"]["poster"] is None, ar["items"])
    st, ad, _ = b.api("GET", f"/api/music/artists/{gaisa['id']}")
    check("esittäjän sivu: albumit uusin ensin", st == 200 and ad["artist"]["name"] == "Gáisá" and [a["name"] for a in ad["albums"]] == ["Ruoktu", "Kesä"], ad)
    check("esittäjän kuvaus ja taustakuva", ad["artist"]["overview"] and ad["artist"]["images"]["backdrop"], ad["artist"])
    st, js, _ = b.api("GET", f"/api/music/artists/{ruoktu['id']}")
    check("albumi esittäjän osoitteessa = 404", st == 404, st)
    st, ad2, _ = b.api("GET", f"/api/music/albums/{talvi['id']}")
    tl = [(t["seasonNumber"], t["indexNumber"], t["name"]) for t in ad2["tracks"]] if st == 200 else None
    check("albumin kappaleet levy- ja raitajärjestyksessä", tl == [(1, 1, "Lumi"), (1, 2, "Pakkanen"), (2, 1, "Kaamos")], (st, tl))
    check("albumissa kaksi levyä ja kokonaiskesto", ad2["album"]["discs"] == 2 and ad2["album"]["totalTicks"] == 32 * 10_000_000, ad2["album"])
    check("kappaleen kansi tulee albumilta", ad2["tracks"][0]["images"]["poster"] == talvi["images"]["poster"], ad2["tracks"][0]["images"])
    check("albumin tyylilajit ja kuvaus", ad2["album"]["genres"] == ["Kuoro"] and ad2["album"]["overview"], ad2["album"])
    st, js, _ = b.api("GET", f"/api/music/albums/{m1['id']}")
    check("elokuva albumin osoitteessa = 404", st == 404, st)
    st, ra, _ = b.api("GET", f"/api/music/albums/{ruoktu['id']}")
    biegga = next(t for t in ra["tracks"] if t["name"] == "Biegga")
    song = next(t for t in ra["tracks"] if t["name"] == "Ruoktu")
    check("vieraileva esittäjä näkyy kappaleella", [x["name"] for x in biegga["artists"]] == ["Gáisá", "Vierailija"], biegga["artists"])
    check("kappaleella kesto, albumi ja tyyppi", song["type"] == "track" and song["runtimeTicks"] == 12 * 10_000_000
          and song["album"] == "Ruoktu" and song["albumId"] == ruoktu["id"], song)
    st, tr, _ = b.api("GET", f"/api/music/tracks?artistId={gaisa['id']}")
    check("esittäjän kaikki kappaleet albumeittain", st == 200 and [t["name"] for t in tr["items"]] == ["Yötön yö", "Ruoktu", "Biegga", "Čuovga"],
          tr and [t["name"] for t in tr["items"]])
    st, tr, _ = b.api("GET", f"/api/music/tracks?parentId={mus}&shuffle=true&limit=5")
    check("sekoitettu jono rajattuna", st == 200 and len(tr["items"]) == 5 and all(t["type"] == "track" for t in tr["items"]), tr)
    st, home, _ = b.api("GET", "/api/home")
    mrow = next((r for r in home["rows"] if r.get("libraryType") == "music"), None)
    check("kotinäkymässä uusimmat albumit", mrow is not None and [i["type"] for i in mrow["items"]] == ["album"] * 3, mrow)
    check("nostokuva ei ole musiikkia", home["hero"] is not None and home["hero"]["type"] in ("movie", "series"), home["hero"])
    st, res, _ = b.api("GET", "/api/search?q=ruoktu")
    check("haku: albumi ja kappale omissa ryhmissään", st == 200 and [a["name"] for a in res["albums"]] == ["Ruoktu"]
          and [t["name"] for t in res["tracks"]] == ["Ruoktu"] and res["items"] == [] and res["artists"] == [], res)
    st, res, _ = b.api("GET", "/api/search?q=" + urllib.parse.quote("gáis"))
    check("haku: esittäjä saamenkielisellä merkillä", st == 200 and [a["name"] for a in res["artists"]] == ["Gáisá"], res)
    st, res, _ = b.api("GET", "/api/search?q=vierai")
    check("haku löytää myös pelkän vierailijan", [a["name"] for a in res["artists"]] == ["Vierailija"], res)

    print("5. Toisto ja striimit")
    st, pb, _ = b.api("POST", f"/api/playback/{m1['id']}", {"caps": {"webm": True, "vp9": True, "opus": True}}, csrf=csrf)
    check("WebM: suora toisto", st == 200 and pb["kind"] == "direct" and pb["url"].startswith("/stream/v1."), (st, pb))
    check("striimiosoitteessa ei ole Jellyfinin tunnistetta", "api_key" not in json.dumps(pb).lower())
    st, hd, raw = b.req("GET", pb["url"], headers={"Range": "bytes=0-1023"})
    check("suora toisto Range-pyynnöllä = 206", st == 206 and len(raw) == 1024 and hd.get("content-range", "").startswith("bytes 0-1023/"), (st, hd))
    st, _, _ = request(CORE, "GET", pb["url"], {"Range": "bytes=0-10"})
    check("striimi toimii ilman evästettä (allekirjoitus riittää)", st == 206, st)
    tampered = pb["url"].replace("/stream/v1.", "/stream/v1.A", 1)
    st, _, _ = request(CORE, "GET", tampered)
    check("muokattu allekirjoitus = 403", st == 403, st)
    other = pb["url"].replace(m1["id"], m2["id"])
    st, _, _ = request(CORE, "GET", other)
    check("allekirjoitus ei kelpaa toiselle kohteelle", st in (403, 404), st)
    seg = pb["url"].split("/videos/")[0] + f"/videos/{m1['id']}/../../Users"
    st, _, _ = request(CORE, "GET", seg)
    check("polun ohitus estetty", st in (403, 404), st)
    subs = [s for s in pb["subtitles"] if s["kind"] == "text"]
    check("tekstitys tarjotaan allekirjoitettuna", subs and subs[0]["url"].startswith("/stream/"), pb["subtitles"])
    st, hd, raw = request(CORE, "GET", subs[0]["url"])
    check("VTT-tekstitys latautuu", st == 200 and raw.startswith(b"WEBVTT"), (st, raw[:20]))
    check("kuvatekstitys merkitty poltettavaksi", any(s["kind"] == "burn" for s in pb["subtitles"]))

    st, pb2, _ = b.api("POST", f"/api/playback/{m2['id']}", {"caps": {"webm": True}}, csrf=csrf)
    check("AVI: HLS-transkoodaus", st == 200 and pb2["kind"] == "hls" and "master.m3u8" in pb2["url"], (st, pb2))
    check("transkoodauksen syyt näkyvät", pb2.get("transcodeReasons") and "ContainerNotSupported" in pb2["transcodeReasons"])
    st, hd, raw = request(CORE, "GET", pb2["url"])
    master = raw.decode()
    check("master.m3u8 välittyy ilman tunnistetta", st == 200 and "main.m3u8" in master and "api_key" not in master.lower(), master)
    base = pb2["url"].split("master.m3u8")[0]
    main_rel = [l for l in master.splitlines() if l and not l.startswith("#")][0]
    st, hd, raw = request(CORE, "GET", base + main_rel)
    mainpl = raw.decode()
    check("main.m3u8 suhteellisilla osoitteilla", st == 200 and "hls1/main/0.mp4" in mainpl and dict((k.lower(), v) for k, v in hd).get("cache-control") == "no-store", (st, mainpl[:200]))
    segs = [l for l in mainpl.splitlines() if l and not l.startswith("#")]
    st, _, raw = request(CORE, "GET", base + segs[0])
    check("HLS-segmentti latautuu", st == 200 and len(raw) > 10000, (st, len(raw)))
    st, _, _ = b.api("POST", f"/api/playback/{m1['id']}", {"caps": {"webm": True}, "subtitleIndex": 4}, csrf=csrf)
    check("kuvatekstityksen poltto pakottaa transkoodauksen", st == 200, st)

    st, pb3, _ = b.api("POST", f"/api/playback/{m1['id']}", {"caps": {"webm": True}, "subtitleIndex": 4}, csrf=csrf)
    check("poltto: HLS ja SubtitleMethod=Encode", pb3["kind"] == "hls" and "SubtitleMethod=Encode" in pb3["url"], pb3.get("url"))

    st, _, _ = b.api("POST", "/api/playback/report", {"event": "progress", "itemId": m1["id"], "mediaSourceId": m1["id"],
                                                      "playSessionId": pb["playSessionId"], "positionTicks": 50_000_000,
                                                      "playMethod": "DirectPlay"}, csrf=csrf)
    check("edistymisen raportointi", st == 204, st)
    st, home, _ = b.api("GET", "/api/home")
    check("jatka katselua -rivi näkyy", any(r["kind"] == "resume" for r in home["rows"]))
    st, _, _ = b.api("POST", "/api/playback/report", {"event": "stop", "itemId": m1["id"], "playSessionId": pb["playSessionId"],
                                                      "positionTicks": 60_000_000}, csrf=csrf)
    check("pysäytyksen raportointi", st == 204, st)
    print("5b. Musiikin toisto")
    st, pa, _ = b.api("POST", f"/api/playback/{song['id']}", {"caps": {}}, csrf=csrf)
    check("mp3: suora toisto musiikin polusta", st == 200 and pa["kind"] == "direct" and f"/audio/{song['id']}/stream?" in pa["url"]
          and "static=true" in pa["url"], (st, pa))
    check("musiikin vastauksessa ei tunnistetta eikä tekstityksiä", "api_key" not in json.dumps(pa).lower() and pa["subtitles"] == [], pa)
    st, hd, raw = b.req("GET", pa["url"], headers={"Range": "bytes=0-1023"})
    check("kappale latautuu Range-pyynnöllä", st == 206 and len(raw) == 1024 and hd.get("content-type") == "audio/mpeg", (st, hd))
    st, hd, _ = b.req("HEAD", pa["url"])
    check("HEAD-pyyntö kertoo koon", st == 200 and hd.get("content-length") == "144891", (st, hd))
    st, pf, _ = b.api("POST", f"/api/playback/{biegga['id']}", {"caps": {"flac": True}}, csrf=csrf)
    check("FLAC: suora toisto, kun selain osaa", st == 200 and pf["kind"] == "direct", (st, pf))
    st, hd, raw = request(CORE, "GET", pf["url"], {"Range": "bytes=0-3"})
    check("FLAC-tiedosto välittyy", st == 206 and raw == b"fLaC", (st, raw))
    st, pt, _ = b.api("POST", f"/api/playback/{biegga['id']}", {"caps": {}, "startTicks": 30_000_000}, csrf=csrf)
    check("FLAC ilman tukea: muunnos mp3:ksi", st == 200 and pt["kind"] == "progressive" and f"/audio/{biegga['id']}/stream.mp3?" in pt["url"], (st, pt))
    check("muunnos alkaa pyydetystä kohdasta", "StartTimeTicks=30000000" in pt["url"], pt["url"])
    check("muunnoksen osoitteessa ei tunnistetta", "api_key" not in pt["url"].lower())
    check("muunnoksen syyt näkyvät", pt.get("transcodeReasons") and "AudioCodecNotSupported" in pt["transcodeReasons"], pt.get("transcodeReasons"))
    st, hd, raw = request(CORE, "GET", pt["url"])
    check("muunnettu kappale latautuu", st == 200 and raw[:3] == b"ID3" and len(raw) > 100_000, (st, raw[:4]))
    audio_base = pt["url"].split("stream.mp3")[0]
    for bad in (f"{biegga['id']}/Subtitles/0/Stream.vtt", "hls/x/y.ts", "Lyrics", "live.m3u8"):
        st, _, _ = request(CORE, "GET", audio_base + bad)
        check(f"musiikin striimillä ei pääse polkuun {bad}", st == 404, st)
    st, _, _ = request(CORE, "GET", pa["url"].replace(song["id"], biegga["id"]))
    check("kappaleen allekirjoitus ei kelpaa toiselle kappaleelle", st in (403, 404), st)
    for ev, pos in (("start", 0), ("progress", 60_000_000), ("stop", 115_000_000)):
        st, _, _ = b.api("POST", "/api/playback/report", {"event": ev, "itemId": song["id"], "mediaSourceId": song["id"],
                                                          "playSessionId": pa["playSessionId"], "positionTicks": pos,
                                                          "playMethod": "DirectPlay"}, csrf=csrf)
        check(f"kappaleen raportti {ev}", st == 204, st)
    st, ra2, _ = b.api("GET", f"/api/music/albums/{ruoktu['id']}")
    played = next(t for t in ra2["tracks"] if t["id"] == song["id"])
    check("loppuun kuunneltu kappale merkitty kuunnelluksi", played["userData"]["played"] is True, played["userData"])
    st, home, _ = b.api("GET", "/api/home")
    check("musiikki ei tule jatka katselua -riville", all(i["type"] != "track" for r in home["rows"] if r["kind"] == "resume" for i in r["items"]))
    state = jf_state()
    check("yhtään tunnistetta ei vuotanut Jellyfinille kyselyparametrina", not state["leaks"], state["leaks"][:3])
    check("Jellyfinin asetukset säilyttivät tuntemattomat kentät", state["server_config"].get("SomeFutureField") == "säilytä")
    check("kirjastoskannaus ajastettu", state["tasks"][0]["Triggers"][0]["Type"] == "DailyTrigger")
    check("NVENC asetettu", state["encoding"]["HardwareAccelerationType"] == "nvenc")
    # 0.10.2: muunnoksen jarru pois (lomitettu tallenne jumittui noin 6 minuutin kohdalla), palojen poisto päällä.
    check("muunnoksen jarru pois", state["encoding"].get("EnableThrottling") is False, state["encoding"].get("EnableThrottling"))
    check("vanhojen palojen poisto päällä", state["encoding"].get("EnableSegmentDeletion") is True)

    print("5c. Suora TV")
    caps = {"webm": True, "vp9": True, "opus": True}
    lt = state["livetv"]
    hosts = sorted((h["Type"], h["Url"], h["FriendlyName"], h["TunerCount"]) for h in lt["TunerHosts"])
    check("virittimet asetusten mukaan, kokeilun viritin poistettu",
          hosts == [("hdhomerun", "http://localhost:9200/_vbox", "Antenni", 2), ("m3u", "/livetv/yle.m3u", "Yle (netti)", 4)], hosts)
    provs = lt["ListingProviders"]
    check("XMLTV-opas suomalaisin luokin, kokeilun opas poistettu", len(provs) == 1 and provs[0]["Path"] == "/livetv/opas.xml"
          and "elokuvat" in provs[0]["MovieCategories"] and "urheilu" in provs[0]["SportsCategories"], provs)
    check("tallennuskansio ja etu-/jälkivara", lt["RecordingPath"] == "/tallenteet" and lt["EnableRecordingSubfolders"] is True
          and lt["PrePaddingSeconds"] == 120 and lt["PostPaddingSeconds"] == 300, lt)
    check("suoran TV:n tuntemattomat asetukset säilyivät", lt.get("SomeFutureLiveTvField") == "säilytä", lt)
    guide_task = next(t for t in state["tasks"] if t["Key"] == "RefreshGuide")
    check("oppaan päivitys kerran yössä klo 3.45", guide_task["Triggers"] == [{"Type": "DailyTrigger", "TimeOfDayTicks": 135_000_000_000}],
          guide_task["Triggers"])
    check("oppaan päivitys käynnistettiin asetusten muututtua", "RefreshGuide" in state["task_runs"], state["task_runs"])

    st, ls, _ = b.api("GET", "/api/livetv/status")
    check("suora TV käytössä, pääprofiili hallitsee tallennuksia", st == 200 and ls == {"enabled": True, "canManage": True}, (st, ls))
    st, ch, _ = b.api("GET", "/api/livetv/channels")
    chans = ch["channels"] if st == 200 else []
    check("kanavat numerojärjestyksessä", [c["number"] for c in chans] == ["1", "2", "3", "4", "5", "130"] and chans[0]["name"] == "Yle TV1",
          [(c["number"], c["name"]) for c in chans])
    # beta.24: muut kanavat (numerot 100–) merkitty, logo Jellyfinin kanavakuvasta.
    muu = chans[-1] if chans else {}
    check("muut kanavat: numero 100– merkitty, muut eivät", muu.get("other") is True and all(c["other"] is False for c in chans[:-1]),
          [(c["number"], c.get("other")) for c in chans])
    check("kanavan logo kuvaosoitteena, ilman logoa null", isinstance(muu.get("image"), str) and muu["image"].startswith("/img/")
          and all(c["image"] is None for c in chans[:-1]), [c.get("image") for c in chans])
    st_l, _, raw_l = b.req("GET", muu["image"]) if muu.get("image") else (0, None, b"")
    check("logo latautuu ytimen kautta", st_l == 200 and len(raw_l) > 100, (st_l, len(raw_l)))
    check("jokaisella kanavalla nyt-ohjelma ja kolme seuraavaa", all(c["now"] and len(c["upcoming"]) == 3 for c in chans),
          [(c["name"], bool(c["now"]), len(c["upcoming"])) for c in chans])
    t0 = time.time()
    check("nyt-ohjelma on käynnissä, seuraavat tulevia", all(iso_ts(c["now"]["start"]) <= t0 < iso_ts(c["now"]["end"])
                                                          and all(iso_ts(u["start"]) > t0 for u in c["upcoming"]) for c in chans))
    tv1, tv2, mtv3 = chans[0], chans[1], chans[2]

    st, g, _ = b.api("GET", "/api/livetv/guide")
    span = iso_ts(g["end"]) - iso_ts(g["start"]) if st == 200 else None
    check("opas: oletuksena kuusi tuntia puolesta tunnista taaksepäin", span == 6 * 3600 and abs(iso_ts(g["start"]) - (t0 - 1800)) < 120, (st, span))
    check("opas: kaikki kanavat ja vain ikkunan ohjelmat (muut kanavat merkitty)", g["channels"][-1]["other"] is True and len(g["channels"]) == 6 and g["programs"]
          and all(iso_ts(p["end"]) > iso_ts(g["start"]) and iso_ts(p["start"]) <= iso_ts(g["end"]) for p in g["programs"]), len(g["programs"]))
    check("opas: elokuvat ja urheilu merkitty", any(p["isMovie"] for p in g["programs"]) or any(p["isSports"] for p in g["programs"]))
    st, g2, _ = b.api("GET", f"/api/livetv/guide?start={iso_now(86400)}&hours=99")
    check("opas huomiselle, enintään 24 tuntia kerralla", st == 200 and iso_ts(g2["end"]) - iso_ts(g2["start"]) == 24 * 3600, st)
    st, _, _ = b.api("GET", f"/api/livetv/guide?start={iso_now(9 * 86400)}")
    check("opas ei ulotu yli 8 vuorokauden päähän", st == 400, st)
    st, _, _ = b.api("GET", "/api/livetv/guide?start=eilen")
    check("virheellinen aloitusaika hylätään", st == 400, st)
    nxt = tv1["upcoming"][0]
    st, pd, _ = b.api("GET", f"/api/livetv/programs/{nxt['id']}")
    check("ohjelman tiedot kanavan nimellä", st == 200 and pd["name"] == nxt["name"] and pd["channelName"] == "Yle TV1", (st, pd))
    st, _, _ = b.api("GET", "/api/livetv/programs/..%2F..%2FSystem")
    check("virheellinen ohjelmatunniste hylätään", st in (400, 404), st)

    st, rec, _ = b.api("POST", "/api/livetv/timers", {"programId": nxt["id"]}, csrf=csrf)
    check("tallennus ajastettu", st == 200 and rec["timerId"] and rec["id"] == nxt["id"], (st, rec))
    st, tm, _ = b.api("GET", "/api/livetv/timers")
    check("ajastus listalla kanavan nimellä", st == 200 and [x["programId"] for x in tm["timers"]] == [nxt["id"]]
          and tm["timers"][0]["channelName"] == "Yle TV1", tm)
    jt = jf_state()["timers"]
    check("ajastus Jellyfinissä etu- ja jälkivaroin", len(jt) == 1 and jt[0]["PrePaddingSeconds"] == 120 and jt[0]["PostPaddingSeconds"] == 300, jt)
    st, _, _ = b.api("POST", "/api/livetv/timers", {"programId": nxt["id"]})
    check("ajastus ilman CSRF-otsaketta = 403", st == 403, st)
    st, _, _ = b.api("DELETE", f"/api/livetv/timers/{rec['timerId']}", csrf=csrf)
    check("ajastuksen peruutus", st == 204 and jf_state()["timers"] == [], st)
    series = next(p for p in g2["programs"] if p["isSeries"] and p["channelId"] == tv1["id"])
    st, sp, _ = b.api("POST", "/api/livetv/series-timers", {"programId": series["id"]}, csrf=csrf)
    check("sarjan tallennus ajastettu", st == 200 and sp["seriesTimerId"] and sp["timerId"], (st, sp))
    stt = jf_state()["series_timers"]
    check("sarjasääntö: vain uudet jaksot, sama kanava, mihin aikaan tahansa", len(stt) == 1 and stt[0]["RecordNewOnly"] is True
          and stt[0]["RecordAnyChannel"] is False and stt[0]["RecordAnyTime"] is True, stt)
    st, tm, _ = b.api("GET", "/api/livetv/timers")
    check("sarjan jaksot ajastettu ja sääntö listalla", len(tm["seriesTimers"]) == 1 and tm["seriesTimers"][0]["channelName"] == "Yle TV1"
          and len(tm["timers"]) > 3 and all(x["seriesTimerId"] == sp["seriesTimerId"] for x in tm["timers"]), (len(tm["timers"]), tm["seriesTimers"]))
    st, _, _ = b.api("DELETE", f"/api/livetv/series-timers/{sp['seriesTimerId']}", csrf=csrf)
    _, tm, _ = b.api("GET", "/api/livetv/timers")
    check("sarjan peruutus poistaa myös jaksojen ajastukset", st == 204 and tm["timers"] == [] and tm["seriesTimers"] == [], (st, tm))

    rec_unrated = jf_ctl("/_test/livetv/recording", {"name": "Uutisvuoto"})["Id"]
    rec_rated = jf_ctl("/_test/livetv/recording", {"name": "Muumilaakson tarinoita", "rating": "S", "kind": "Episode", "channel": "tv2"})["Id"]
    jf_ctl("/_test/livetv/recording", {"name": "Myöhäisilta", "rating": "K-16", "in_progress": True})
    st, rl, _ = b.api("GET", "/api/livetv/recordings")
    check("tallenteet näkyvät aikuiselle, poisto sallittu", st == 200 and sorted(r["name"] for r in rl["items"]) == ["Muumilaakson tarinoita", "Myöhäisilta", "Uutisvuoto"]
          and rl["canDelete"] is True, (st, rl))
    late = next(r for r in rl["items"] if r["name"] == "Myöhäisilta")
    check("tallenteella kanava, aika ja keskeneräisyys", late["channelName"] == "Yle TV1" and late["recordedAt"] and late["inProgress"] is True, late)
    st, pr, _ = b.api("POST", f"/api/playback/{rec_unrated}", {"caps": caps}, csrf=csrf)
    check("tallenne toistuu kuten muutkin kohteet", st == 200 and pr["kind"] == "direct", (st, pr))
    st, _, _ = b.api("DELETE", f"/api/livetv/recordings/{late['id']}", csrf=csrf)
    _, rl2, _ = b.api("GET", "/api/livetv/recordings")
    check("tallenteen poisto", st == 204 and len(rl2["items"]) == 2, (st, len(rl2["items"])))

    yle_seen = len(jf_state()["yle_log"])
    st, lp, _ = b.api("POST", f"/api/livetv/play/{tv1['id']}", {"caps": caps}, csrf=csrf)
    check("Yle: läpivienti ytimen kautta", st == 200 and lp["mode"] == "passthrough" and lp["url"].startswith("/stream/v1.")
          and lp["url"].endswith(f"/ext/{tv1['id']}/playlist.m3u8"), (st, lp))
    st, hd, raw = request(CORE, "GET", lp["url"])
    hd = lower(hd)
    master = raw.decode()
    check("master-soittolista välittyy ilman evästettä", st == 200 and "#EXT-X-STREAM-INF" in master and "Käännöstekstitys" in master, (st, master[:120]))
    # beta.34: lähteen hakemiston absoluuttinen osoite → juurisuhteellinen läpiviennin reitti (ennen suhteellinen).
    check("absoluuttinen osoite ytimen reitiksi", "http://" not in master
          and "\n" + lp["url"].rsplit("/", 1)[0] + "/yletv_video360p.m3u8" in master, master[-200:])
    check("soittolistaa ei välimuisteta, CORS kaikille", hd.get("cache-control") == "no-store" and hd.get("access-control-allow-origin") == "*", hd)
    base = lp["url"].rsplit("/", 1)[0] + "/"
    st, _, raw = request(CORE, "GET", base + "yletv_video180p.m3u8")
    media = raw.decode()
    segs = [x for x in media.splitlines() if x and not x.startswith("#")]
    check("elävä soittolista: palat alihakemistoissa", st == 200 and len(segs) == 8 and segs[0].startswith("yletv_video180p/Seg_"), (st, media[:200]))
    init = re.search(r'URI="([^"]+)"', media).group(1)
    st, _, raw = request(CORE, "GET", base + init)
    check("alustuspala välittyy", st == 200 and raw == open(os.path.join(MEDIA, "suora/video/init.mp4"), "rb").read(), (st, len(raw)))
    seq = int(segs[-1].rsplit("_", 1)[1].split(".")[0])
    st, hd, raw = request(CORE, "GET", base + segs[-1])
    hd = lower(hd)
    check("pala välittyy tavu tavulta", st == 200 and raw == open(os.path.join(MEDIA, f"suora/video/seg_{seq % 30:03d}.m4s"), "rb").read(), (st, len(raw)))
    check("palat välimuistiin vain selaimessa", hd.get("cache-control") == "private, max-age=300", hd.get("cache-control"))
    st, hd, raw = request(CORE, "GET", base + segs[-1], {"Range": "bytes=0-99"})
    check("Range-pyyntö välittyy lähteelle", st == 206 and len(raw) == 100 and lower(hd).get("content-range", "").startswith("bytes 0-99/"), (st, len(raw)))
    st, _, raw = request(CORE, "GET", base + "yletv_audio_swe.m3u8")
    aseg = [x for x in raw.decode().splitlines() if x and not x.startswith("#")][-1]
    st2, _, raw2 = request(CORE, "GET", base + aseg)
    check("ruotsinkielinen ääniraita välittyy", st == 200 and st2 == 200 and len(raw2) > 1000, (st, st2, aseg))
    st, _, raw = request(CORE, "GET", base + "yletv_sub_fin.m3u8")
    vtt = [x for x in raw.decode().splitlines() if x and not x.startswith("#")][-1]
    st2, _, raw2 = request(CORE, "GET", base + vtt)
    check("tekstityspala välittyy", st == 200 and st2 == 200 and raw2.startswith(b"WEBVTT"), (st, st2, raw2[:20]))
    ylog = jf_state()["yle_log"][yle_seen:]
    check("lähteelle ei välity evästeitä eikä tunnisteita", ylog and all("cookie" not in e["h"] and "authorization" not in e["h"] for e in ylog),
          [e["h"] for e in ylog][:2])
    check("lähde näkee ytimen tunnisteen (user-agent)", all(e["h"].get("user-agent", "").startswith("deplex/") for e in ylog),
          {e["h"].get("user-agent") for e in ylog})
    for bad, why in ((base + "../622366/yletv2fin/playlist.m3u8", "toisen kanavan hakemisto"),
                     (base + "%2e%2e/622366/yletv2fin/playlist.m3u8", "koodattu .."),
                     (base + "yletv_video180p/../../x.m3u8", "..-polku alihakemistosta"),
                     (base + "x.php", "tuntematon pääte"),
                     (base + "yletv_video180p.m3u8?a=b;c", "kyselyn kielletty merkki")):
        st, _, _ = request(CORE, "GET", bad)
        check(f"läpivienti torjuu: {why}", st == 404, st)
    st, _, _ = request(CORE, "GET", lp["url"].replace(f"/ext/{tv1['id']}/", f"/ext/{tv2['id']}/"))
    check("allekirjoitus ei kelpaa toiselle kanavalle", st == 404, st)
    st, hd, raw = request(CORE, "GET", base + "ohjaa.m3u8")
    followed = any(e["p"] == "/_test/ohjauskohde" for e in jf_log())
    check("lähteen ohjausta lähiverkkoon ei seurata eikä välitetä", st != 200 and not followed and "location" not in lower(hd), (st, followed, raw[:60]))
    st, _, raw = request(CORE, "GET", base + "siirretty.m3u8")
    check("ohjaus sallitun palvelimen sisällä seurataan", st == 200 and b"#EXT-X-MEDIA-SEQUENCE" in raw, (st, raw[:60]))
    st, _, _ = request(CORE, "GET", base + "iso.m3u8")
    check("liian suuri soittolista torjutaan", st == 502, st)

    # beta.24: muu kanava läpivientinä; polussa `=` (ORF III:n tapaan), ääni TS-paloissa.
    st, lpm, _ = b.api("POST", f"/api/livetv/play/{muu['id']}", {"caps": caps}, csrf=csrf)
    check("muu kanava: läpivienti", st == 200 and lpm["mode"] == "passthrough" and lpm["url"].endswith(f"/ext/{muu['id']}/index.m3u8"), (st, lpm))
    basem = lpm["url"].rsplit("/", 1)[0] + "/"
    st, _, raw = request(CORE, "GET", lpm["url"])
    check("muu kanava: master välittyy", st == 200 and "uutiset-video=800000.m3u8" in raw.decode(), (st, raw[:120]))
    st, _, raw = request(CORE, "GET", basem + "uutiset-video=800000.m3u8")
    msegs = [x for x in raw.decode().splitlines() if x and not x.startswith("#")]
    check("muu kanava: `=` polussa kelpaa (soittolista)", st == 200 and len(msegs) == 6 and msegs[-1].startswith("uutiset-video=800000-"), (st, raw[:160]))
    st, _, raw = request(CORE, "GET", basem + msegs[-1]) if msegs else (0, None, b"")
    check("muu kanava: `=` polussa kelpaa (pala)", st == 200 and raw[:1] == b"\x47", (st, raw[:4]))
    for bad, why in ((basem + "=/../x.ts", "`=` ja .."), (basem + "x=y.php", "`=` ja tuntematon pääte")):
        st, _, _ = request(CORE, "GET", bad)
        check(f"läpivienti torjuu: {why}", st == 404, st)
    st, hd, _ = request(CORE, "OPTIONS", lp["url"], {"Origin": "https://www.gstatic.com", "Access-Control-Request-Method": "GET",
                                                     "Access-Control-Request-Headers": "range"})
    hd = lower(hd)
    check("CORS-esikysely hyväksytään (myös yksityisverkko)", st == 204 and hd.get("access-control-allow-origin") == "*"
          and "range" in hd.get("access-control-allow-headers", "").lower() and hd.get("access-control-allow-private-network") == "true", (st, hd))

    st, lj, _ = b.api("POST", f"/api/livetv/play/{mtv3['id']}", {"caps": caps}, csrf=csrf)
    check("antennikanava: Jellyfinin avaama ja muuntama", st == 200 and lj["mode"] == "jellyfin" and "master.m3u8" in lj["url"]
          and lj["liveStreamId"] and lj["playSessionId"], (st, lj))
    check("muunnososoitteessa ei tunnistetta", "api_key" not in lj["url"].lower(), lj["url"])
    st, _, raw = request(CORE, "GET", lj["url"])
    check("antennikanavan soittolista välittyy", st == 200 and b"main.m3u8" in raw, (st, raw[:80]))
    st, _, _ = b.api("POST", "/api/livetv/stop", {"liveStreamId": lj["liveStreamId"], "playSessionId": lj["playSessionId"]}, csrf=csrf)
    s = jf_state()
    check("katselun lopetus sulkee lähetyksen ja muunnoksen", st == 204 and lj["liveStreamId"] in s["closed_streams"]
          and lj["liveStreamId"] not in s["live_streams"] and any(k["ps"] == lj["playSessionId"] for k in s["killed"]), (st, s["killed"]))
    st, _, _ = request(CORE, "GET", lj["url"])
    check("suljetun lähetyksen osoite ei enää toimi", st == 404, st)
    closed_before = len(s["closed_streams"])
    st, _, _ = b.api("POST", "/api/livetv/stop", {"liveStreamId": "../x", "playSessionId": "a;b"}, csrf=csrf)
    check("lopetus ohittaa virheelliset tunnisteet", st == 204 and len(jf_state()["closed_streams"]) == closed_before, st)

    print("5c2. Varakanava: Ylen nettilähetys ei vastaa → sama kanava antennista")
    vara1, vara2 = channel_gid("tv1-vara"), channel_gid("tv2-vara")
    teema = chans[4]
    st, gg, _ = b.api("GET", "/api/livetv/guide?hours=12")
    check("varakanavat (901, 902) eivät näy kanavalistassa eivätkä oppaassa", st == 200 and [c["number"] for c in chans] == ["1", "2", "3", "4", "5", "130"]
          and vara1 not in [c["id"] for c in gg["channels"]] and len(gg["channels"]) == 6, [c["number"] for c in gg["channels"]])
    check("oppaassa ei varakanavan ohjelmia (sama opas kuin TV1:llä)", gg["programs"] and all(p["channelId"] != vara1 for p in gg["programs"]),
          sum(1 for p in gg["programs"] if p["channelId"] == vara1))
    log_mark = ydin_log_count('"yle-vara"')
    jf_ctl("/_test/yle", {"tila": "alas"})
    t1 = time.time()
    st, fb, _ = b.api("POST", f"/api/livetv/play/{tv1['id']}", {"caps": caps}, csrf=csrf)
    dt = time.time() - t1
    check("Yle alhaalla: TV1 aukeaa antennista", st == 200 and fb["mode"] == "jellyfin" and fb.get("fallback") is True
          and fb["channelId"] == tv1["id"] and fb.get("sourceChannelId") == vara1 and fb["liveStreamId"], (st, fb))
    check("vara aukeaa heti, kun lähde vastaa virheellä", dt < 3, round(dt, 1))
    check("varan osoitteessa ei tunnistetta", "api_key" not in fb["url"].lower(), fb["url"])
    st, _, raw = request(CORE, "GET", fb["url"])
    check("varakanavan soittolista välittyy", st == 200 and b"main.m3u8" in raw, (st, raw[:80]))
    st, _, _ = b.api("POST", "/api/livetv/stop", {"liveStreamId": fb["liveStreamId"], "playSessionId": fb["playSessionId"]}, csrf=csrf)
    s = jf_state()
    check("varakanavan katselun lopetus sulkee lähetyksen", st == 204 and fb["liveStreamId"] in s["closed_streams"] and not s["live_streams"],
          (st, s["live_streams"]))
    time.sleep(0.3)
    check("varan käyttö kirjattu lokiin (tapahtuma yle-vara)", ydin_log_count('"yle-vara"') == log_mark + 1,
          ydin_log_count('"yle-vara"') - log_mark)
    st, tm5, _ = b.api("POST", f"/api/livetv/play/{teema['id']}", {"caps": caps}, csrf=csrf)
    check("kanava ilman varakanavaa: läpivienti kuten ennen", st == 200 and tm5["mode"] == "passthrough" and "fallback" not in tm5, (st, tm5))
    jf_ctl("/_test/yle", {"tila": "hidas"})
    t1 = time.time()
    st, fb2, _ = b.api("POST", f"/api/livetv/play/{tv2['id']}", {"caps": caps}, csrf=csrf)
    dt = time.time() - t1
    check("Yle ei vastaa ajoissa: TV2 antennista noin neljässä sekunnissa", st == 200 and fb2.get("fallback") is True
          and fb2.get("sourceChannelId") == vara2 and 3.5 < dt < 7, (st, fb2.get("mode"), round(dt, 1)))
    b.api("POST", "/api/livetv/stop", {"liveStreamId": fb2.get("liveStreamId"), "playSessionId": fb2.get("playSessionId")}, csrf=csrf)
    jf_ctl("/_test/yle", {"tila": "ok"})
    st, ok1, _ = b.api("POST", f"/api/livetv/play/{tv1['id']}", {"caps": caps}, csrf=csrf)
    check("Yle palasi: TV1 taas läpivientinä", st == 200 and ok1["mode"] == "passthrough" and "fallback" not in ok1, (st, ok1))
    st, fz, _ = b.api("POST", f"/api/livetv/play/{tv1['id']}", {"caps": caps, "fallback": True}, csrf=csrf)
    check("ylläpitäjä voi pakottaa varakanavan (todennus)", st == 200 and fz.get("fallback") is True and fz.get("sourceChannelId") == vara1, (st, fz))
    b.api("POST", "/api/livetv/stop", {"liveStreamId": fz.get("liveStreamId"), "playSessionId": fz.get("playSessionId")}, csrf=csrf)
    time.sleep(0.3)
    check("pakotettu vara kirjataan omana tapahtumanaan (ei laske aamutarkistukseen)",
          ydin_log_count('"yle-vara"') == log_mark + 2 and ydin_log_count('"yle-vara-pakotettu"') >= 1,
          (ydin_log_count('"yle-vara"') - log_mark, ydin_log_count('"yle-vara-pakotettu"')))
    st, _, _ = b.api("POST", f"/api/livetv/play/{mtv3['id']}", {"caps": caps, "fallback": True}, csrf=csrf)
    check("pakotus antennikanavalle hylätään", st == 400, st)
    st, _, _ = b.api("POST", f"/api/livetv/play/{teema['id']}", {"caps": caps, "fallback": True}, csrf=csrf)
    check("pakotus kanavalle ilman varakanavaa hylätään", st == 400, st)
    check("Jellyfinissä ei jäänyt auki olevia lähetyksiä", not jf_state()["live_streams"], jf_state()["live_streams"])

    print("5d. Cast televisioon")
    st, devs = cast_devices(b)
    check("televisiot listalla, tila tuntematon ennen yhteyttä", st == 200 and list(devs) == ["olohuone", "keittio"]
          and devs["olohuone"]["reachable"] is False and devs["olohuone"]["session"] is None, devs)
    st, devs = cast_devices(b, probe=True)
    check("tavoitettava televisio vastaa", devs["olohuone"]["reachable"] is True and devs["olohuone"]["error"] is None
          and devs["olohuone"]["volume"] == 0.5, devs.get("olohuone"))
    check("sammunut televisio merkitään", devs["keittio"]["reachable"] is False and devs["keittio"]["error"], devs.get("keittio"))
    cs = cast_state()
    check("TLS-yhteys ja virtuaaliyhteys alustaan", cs["connections"] >= 1 and "receiver-0" in cs["connects"], cs["connects"])

    st, cl, _ = b.api("POST", "/api/cast/olohuone/play", {"channelId": tv1["id"]}, csrf=csrf)
    sess = cl.get("session") if st == 200 else None
    check("Yle TV1 televisioon", sess and sess["kind"] == "live" and sess["title"] == "Yle TV1" and sess["subtitle"] == "Suora lähetys", (st, cl))
    cs = cast_state()
    cm = cs["media"] or {}
    # beta.24: palamuoto lähteen soittolistoista. Testin Yle-jäljitelmä on fMP4 (oikea Yle:
    # MPEG-TS + AAC, ks. ytimen yksikkötesti chromecastin_palamuoto).
    check("vastaanotin käynnistetty, suora HLS lähteen palamuodoin", cs["app"] and cs["app"]["appId"] == "CC1AD845" and cm.get("streamType") == "LIVE"
          and cm.get("contentType") == "application/x-mpegurl" and cm.get("hlsSegmentFormat") == "fmp4"
          and cm.get("hlsVideoSegmentFormat") == "fmp4", (cs["app"], cm))
    kinds = [(f["kind"], f["status"], f["cors"]) for f in cs["fetches"]][-4:]
    check("televisio haki masterin, soittolistan, alustuksen ja palan ytimen kautta",
          [k for k, _, _ in kinds] == ["media", "variant", "init", "segment"] and all(x == 200 and c == "*" for _, x, c in kinds), kinds)
    check("television osoite on julkinen ja allekirjoitettu", cm.get("contentId", "").startswith("http://localhost:8080/stream/v1."), cm.get("contentId"))
    cast_ctl("/_cast/other-app")
    time.sleep(0.6)
    st, d, _ = b.api("GET", "/api/cast/olohuone")
    check("toinen sovellus televisiossa päättää istunnon", st == 200 and d["session"] is None and d["app"]["ours"] is False
          and d["app"]["name"] == "YouTube", d)

    st, ca, _ = b.api("POST", "/api/cast/olohuone/play", {"channelId": mtv3["id"]}, csrf=csrf)
    opened = jf_state()["live_streams"]
    check("antennikanava televisioon Jellyfinin avaamana", st == 200 and ca["session"]["kind"] == "live" and len(opened) == 1, (st, ca, opened))
    cm = cast_state()["media"] or {}
    check("televisio sai Jellyfinin MPEG-TS-muunnoksen", cm.get("hlsVideoSegmentFormat") == "mpeg2_ts" and cm.get("hlsSegmentFormat") == "ts", cm)
    st, d, _ = b.api("POST", "/api/cast/olohuone/control", {"action": "stop"}, csrf=csrf)
    time.sleep(0.5)
    s = jf_state()
    check("lopetus sulkee vastaanottimen ja lähetyksen", st == 200 and d["session"] is None and cast_state()["app"] is None
          and opened and opened[0] in s["closed_streams"], (st, d, s["closed_streams"][-2:]))
    st, _, _ = b.api("POST", "/api/cast/olohuone/control", {"action": "pause"}, csrf=csrf)
    check("ohjaus ilman toistoa = 409", st == 409, st)
    # beta.24: muu kanava televisioon: ääni TS-paloissa → hlsSegmentFormat ts.
    st, cu, _ = b.api("POST", "/api/cast/olohuone/play", {"channelId": muu["id"]}, csrf=csrf)
    cm = cast_state()["media"] or {}
    check("muu kanava televisioon: palamuoto lähteestä (ts + mpeg2_ts)", st == 200 and cu["session"]["title"] == "Testiuutiset"
          and cm.get("hlsSegmentFormat") == "ts" and cm.get("hlsVideoSegmentFormat") == "mpeg2_ts"
          and cm.get("contentId", "").endswith(f"/ext/{muu['id']}/index.m3u8"), (st, cm.get("hlsSegmentFormat"), cm.get("contentId")))
    st, d, _ = b.api("POST", "/api/cast/olohuone/control", {"action": "stop"}, csrf=csrf)
    time.sleep(0.5)
    check("muu kanava: lopetus", st == 200 and d["session"] is None, (st, d))
    jf_ctl("/_test/yle", {"tila": "alas"})
    st, cf, _ = b.api("POST", "/api/cast/olohuone/play", {"channelId": tv1["id"]}, csrf=csrf)
    cm = cast_state()["media"] or {}
    opened = jf_state()["live_streams"]
    check("Yle alhaalla: TV1 televisioon antennista", st == 200 and cf["session"]["title"] == "Yle TV1" and cm.get("hlsSegmentFormat") == "ts"
          and cm.get("hlsVideoSegmentFormat") == "mpeg2_ts" and len(opened) == 1, (st, cf.get("session"), cm.get("hlsSegmentFormat"), opened))
    st, d, _ = b.api("POST", "/api/cast/olohuone/control", {"action": "stop"}, csrf=csrf)
    time.sleep(0.5)
    check("varakanavan lopetus televisiossa sulkee lähetyksen", st == 200 and opened and opened[0] in jf_state()["closed_streams"], st)
    jf_ctl("/_test/yle", {"tila": "ok"})
    st, _, _ = b.api("POST", "/api/cast/olohuone/play", {"itemId": m1["id"], "fallback": True}, csrf=csrf)
    check("varakanavan pakotus elokuvalle hylätään", st == 403, st)

    tokens_before = jf_state()["tokens"]
    st, ck, _ = b.api("POST", "/api/cast/keittio/play", {"itemId": m1["id"]}, csrf=csrf)
    check("sammunut televisio: virhe", st == 502, (st, ck))
    st, _, _ = b.api("POST", "/api/cast/olohuone/play", {"itemId": m1["id"], "channelId": tv1["id"]}, csrf=csrf)
    check("itemId ja channelId yhtä aikaa hylätään", st == 400, st)
    st, _, _ = b.api("POST", "/api/cast/eiole/play", {"itemId": m1["id"]}, csrf=csrf)
    check("tuntematon televisio = 404", st == 404, st)
    cast_ctl("/_cast/config", {"fail_load": True})
    st, _, _ = b.api("POST", "/api/cast/olohuone/play", {"itemId": m1["id"]}, csrf=csrf)
    st2, d, _ = b.api("GET", "/api/cast/olohuone")
    check("televisio ei saanut mediaa: virhe eikä roikkuvaa istuntoa", st == 502 and d["session"] is None and d["error"], (st, d))
    time.sleep(0.4)
    check("epäonnistuneiden yritysten tunnisteet mitätöitiin", jf_state()["tokens"] == tokens_before, (tokens_before, jf_state()["token_devices"]))

    # Vastaanotin kiinni (edellinen yritys jätti sen auki), jotta seuraava toisto käynnistää sen.
    cast_ctl("/_cast/reset")
    cast_ctl("/_cast/config", {"fail_load": False, "launch_auth": "denied"})
    t_start = time.time()
    st, _, _ = b.api("POST", "/api/cast/olohuone/play", {"itemId": m1["id"]}, csrf=csrf)
    _, d, _ = b.api("GET", "/api/cast/olohuone")
    check("televisio kieltää käynnistyksen: virhe heti, ei odotusta", st == 502 and time.time() - t_start < 5
          and d["error"] == "Televisio ei sallinut toistoa.", (st, round(time.time() - t_start, 1), d.get("error")))
    cast_ctl("/_cast/config", {"launch_auth": "pending"})
    st, cp, _ = b.api("POST", "/api/cast/olohuone/play", {"channelId": tv1["id"]}, csrf=csrf)
    check("televisio kysyy lupaa ruudulla: toisto alkaa luvan jälkeen", st == 200 and cp["session"]["kind"] == "live", (st, cp))
    b.api("POST", "/api/cast/olohuone/control", {"action": "stop"}, csrf=csrf)
    time.sleep(0.4)
    cast_ctl("/_cast/config", {"launch_auth": "allowed", "launch_delay": 1.5})
    st, cp, _ = b.api("POST", "/api/cast/olohuone/play", {"itemId": m1["id"], "startTicks": 50_000_000, "subtitleIndex": 3}, csrf=csrf)
    sess = cp.get("session") if st == 200 else None
    check("elokuva televisioon (vastaanotin käynnistyy viiveellä kuten Philips)", sess and sess["title"] == "Revontulten yö" and sess["kind"] == "vod"
          and sess["mine"] is True and sess["subtitle"] == "2024", (st, cp))
    cast_ctl("/_cast/config", {"launch_delay": 0.3})
    cs = cast_state()
    cm = cs["media"] or {}
    cast_url = cm.get("contentId", "")
    check("WebM suoraan televisiolle", cm.get("contentType") == "video/webm" and cm.get("streamType") == "BUFFERED"
          and "/stream?static=true" in cast_url and "api_key" not in cast_url.lower(), cm)
    check("katselu jatkuu tallennetusta kohdasta", abs((cm.get("currentTime") or 0) - 5.0) < 0.01, cm.get("currentTime"))
    check("kesto ja otsikko televisiolle", cm.get("duration") == 20.0 and (cm.get("metadata") or {}).get("title") == "Revontulten yö", cm)
    fetched = {f["kind"]: f for f in cs["fetches"]}
    check("televisio haki elokuvan, taustakuvan ja tekstityksen", fetched.get("media", {}).get("status") == 200
          and fetched.get("image", {}).get("type") == "image/jpeg" and fetched.get("track", {}).get("status") == 200, cs["fetches"][-3:])
    check("tekstitys raitana ja valittuna", cm.get("tracks") and cm["tracks"][0]["trackContentType"] == "text/vtt" and cm.get("activeTrackIds") == [1], cm.get("tracks"))
    s = jf_state()
    check("cast-istunnolle oma Jellyfin-tunniste", s["tokens"] == tokens_before + 1
          and len([x for x in s["token_devices"] if x.startswith("media-cast-olohuone-")]) == 1, s["token_devices"])
    cu = urllib.parse.urlparse(cast_url)
    cast_path = cu.path + "?" + cu.query
    st, _, _ = request(CORE, "GET", cast_path, {"Range": "bytes=0-9"})
    check("cast-osoite toimii ilman evästettä", st == 206, st)
    st, d, _ = b.api("POST", "/api/cast/olohuone/control", {"action": "pause"}, csrf=csrf)
    check("tauko", st == 200 and d["session"]["playerState"] == "PAUSED" and cast_state()["media"]["playerState"] == "PAUSED", (st, d))
    st, d, _ = b.api("POST", "/api/cast/olohuone/control", {"action": "seek", "value": 12}, csrf=csrf)
    check("kelaus", st == 200 and abs(cast_state()["media"]["currentTime"] - 12) < 0.01 and abs(d["session"]["position"] - 12) < 1, (st, d and d.get("session")))
    st, d, _ = b.api("POST", "/api/cast/olohuone/control", {"action": "volume", "value": 0.3}, csrf=csrf)
    check("äänenvoimakkuus", st == 200 and d["volume"] == 0.3 and cast_state()["volume"]["level"] == 0.3, (st, d))
    st, d, _ = b.api("POST", "/api/cast/olohuone/control", {"action": "mute", "value": 1}, csrf=csrf)
    check("mykistys", st == 200 and d["muted"] is True, (st, d))
    b.api("POST", "/api/cast/olohuone/control", {"action": "mute", "value": 0}, csrf=csrf)
    st, _, _ = b.api("POST", "/api/cast/olohuone/control", {"action": "rewind"}, csrf=csrf)
    check("tuntematon toiminto hylätään", st == 400, st)
    st, _, _ = b.api("POST", "/api/cast/olohuone/control", {"action": "pause"})
    check("ohjaus ilman CSRF-otsaketta = 403", st == 403, st)
    reps = [r for r in jf_state()["reports"] if (r["device"] or "").startswith("media-cast-olohuone-")]
    check("katselukohta raportoitiin Jellyfiniin cast-istunnon nimissä", any(r["p"] == "/sessions/playing" for r in reps)
          and any(r["p"] == "/sessions/playing/progress" and r["body"]["IsPaused"] for r in reps), [(r["p"], r["body"].get("PositionTicks")) for r in reps])
    b.api("POST", "/api/cast/olohuone/control", {"action": "play"}, csrf=csrf)
    state = jf_state()
    check("yhtään tunnistetta ei vuotanut Jellyfinille (suora TV ja cast)", not state["leaks"], state["leaks"][:3])

    print("6. Lapsiprofiili")
    st, child, _ = b.api("POST", "/api/profiles", {"name": "Lapsi", "kind": "child", "maxRating": "7",
                                                   "allowedLibraries": [lib["Elokuvat"], lib["Musiikki"]], "avatarColor": "#4caf50"}, csrf=csrf)
    check("lapsiprofiili luotu", st == 200 and child["kind"] == "child" and child["maxRating"] == "7", (st, child))
    st, js, _ = b.api("POST", "/api/profiles", {"name": "Huono", "kind": "child", "allowedLibraries": ["0" * 32]}, csrf=csrf)
    check("tuntematon kirjasto hylätään", st == 400, st)
    st, me, _ = b.api("POST", "/api/session/profile", {"profileId": child["id"]}, csrf=csrf)
    check("lapsiprofiili aukeaa ilman PIN-koodia", st == 200 and me["profile"]["kind"] == "child", (st, me))
    st, mods, _ = b.api("GET", "/api/modules")
    check("lapsiprofiili näkee vain kaikille tarkoitetut moduulit", [m["id"] for m in mods["modules"]] == ["pelit"], mods)
    st, _, _ = request(CORE, "GET", pb["url"], {"Range": "bytes=0-10"})
    check("profiilin vaihto mitätöi vanhat striimiosoitteet", st == 403, st)
    st, libs, _ = b.api("GET", "/api/libraries")
    check("lapsi näkee vain sallitut kirjastot", st == 200 and [l["name"] for l in libs["libraries"]] == ["Elokuvat", "Musiikki"], libs)
    st, items, _ = b.api("GET", f"/api/items?parentId={lib['Elokuvat']}&type=movie")
    names = sorted(i["name"] for i in items["items"])
    check("lapsi näkee vain K-7-elokuvan (ei K-12, K-18 eikä luokittelematonta)", names == ["Revontulten yö"], names)
    st, js, _ = b.api("GET", f"/api/items/{m2['id']}")
    check("K-12-kohde suoralla tunnisteella = 404", st == 404, st)
    # beta.43.2 (T3): kuvareitti noudattaa profiilin rajausta — K-12-juliste ei aukea lapselle edes suoralla osoitteella.
    st, hd, raw = b.req("GET", m1["images"]["poster"] + "&w=120")
    check("lapsi saa K-7-elokuvan julisteen", st == 200 and hd.get("content-type") == "image/jpeg", (st, hd.get("content-type")))
    st, _, _ = b.req("GET", m2["images"]["poster"] + "&w=120")
    check("lapsi ei saa K-12-elokuvan julistetta (404)", st == 404, st)
    st, _, _ = b.req("GET", m2["images"]["poster"] + "&w=120")
    check("päätös tulee välimuistista samana (404)", st == 404, st)
    pol = next(u["Policy"] for u in jf_state()["users"].values() if u["Policy"].get("MaxParentalRating") == 7)
    check("lapsen politiikka ei estä luokittelematonta musiikkia", "Music" not in pol["BlockUnratedItems"] and "Movie" in pol["BlockUnratedItems"], pol["BlockUnratedItems"])
    st, js, _ = b.api("GET", f"/api/music/albums?parentId={lib['Musiikki']}")
    check("lapsi näkee musiikin", st == 200 and js["total"] == 3, (st, js and js.get("total")))
    st, js, _ = b.api("POST", f"/api/playback/{song['id']}", {"caps": {}}, csrf=csrf)
    check("lapsi voi kuunnella kappaleen", st == 200 and js["kind"] == "direct", (st, js))
    st, js, _ = b.api("GET", "/api/search?q=ruoktu")
    check("lapsen haku löytää musiikin", st == 200 and [a["name"] for a in js["albums"]] == ["Ruoktu"], js)
    st, js, _ = b.api("POST", "/api/profiles", {"name": "X"}, csrf=csrf)
    check("lapsi ei voi luoda profiileja", st == 403, st)
    st, js, _ = b.api("GET", "/api/admin/status")
    check("ylläpidon tila vaatii vain roolin (sama tili)", st == 200, st)
    st, _, _ = b.api("POST", "/api/admin/linkkikortit", {"nimi": "Lapsen kortti", "osoite": "https://x.example/", "nakyvyys": "kaikki"}, csrf=csrf)
    check("lapsiprofiili ei voi lisätä linkkikorttia (0.36.0)", st == 403, st)

    print("6b. Lapsi: suora TV oletuksena pois, telkkari käytössä (sama tili), cast jatkuu")
    st, ls6, _ = b.api("GET", "/api/livetv/status")
    check("lapsella ei oletuksena suoraa TV:tä", st == 200 and ls6 == {"enabled": False, "canManage": False}, (st, ls6))
    st, _, _ = b.api("GET", "/api/livetv/channels")
    check("lapsen kanavapyyntö = 403", st == 403, st)
    st, _, _ = b.api("POST", f"/api/livetv/play/{tv1['id']}", {"caps": {}}, csrf=csrf)
    check("lapsen suora toisto = 403", st == 403, st)
    # Päätös 20.10.2026: telkkari kaikille oman tilin profiileille (myös Lapset), ei muille tileille.
    st, dv, _ = b.api("GET", "/api/cast/devices")
    check("saman tilin lapsiprofiili näkee television", st == 200 and "olohuone" in [d["id"] for d in dv["devices"]], (st, dv))
    st, cs6, _ = b.api("GET", "/api/cast/olohuone")
    check("lapsiprofiilille sama toisto (saman tilin istunto)", st == 200 and (cs6.get("session") or {}).get("mine") is True, (st, cs6))
    st, _, _ = b.api("POST", "/api/cast/olohuone/play", {"channelId": tv1["id"]}, csrf=csrf)
    check("lapsi ei voi lähettää telkkariin suoraa TV:tä, jota sille ei ole sallittu", st == 403, st)
    check("lapsen Jellyfin-politiikka: ei suoraa TV:tä", pol.get("EnableLiveTvAccess") is False and pol.get("EnableLiveTvManagement") is False
          and "LiveTvChannel" in pol["BlockUnratedItems"], pol)
    cm = cast_state()["media"] or {}
    check("televisio toistaa yhä profiilin vaihdon jälkeen", cm.get("playerState") == "PLAYING", cm.get("playerState"))
    st, _, _ = b.api("POST", "/api/cast/olohuone/control", {"action": "pause"}, csrf=csrf)
    time.sleep(0.4)
    check("lapsiprofiili voi ohjata televisiota (tauko)", st == 200 and (cast_state()["media"] or {}).get("playerState") == "PAUSED",
          (st, (cast_state()["media"] or {}).get("playerState")))
    b.api("POST", "/api/cast/olohuone/control", {"action": "play"}, csrf=csrf)
    time.sleep(0.4)
    st, _, _ = request(CORE, "GET", cast_path, {"Range": "bytes=0-9"})
    check("cast-osoite ei sidu selaimen profiiliin", st == 206, st)
    cast_ctl("/_cast/finish")
    time.sleep(0.8)
    s = jf_state()
    reps = [r for r in s["reports"] if (r["device"] or "").startswith("media-cast-olohuone-")]
    stop = next((r for r in reps if r["p"] == "/sessions/playing/stopped"), None)
    check("loppuun katsottu raportoitiin kestolla", stop is not None and stop["body"]["PositionTicks"] == 20 * 10_000_000, stop)
    check("cast-istunnon tunniste mitätöitiin", not any(x.startswith("media-cast-") for x in s["token_devices"]), s["token_devices"])
    st, _, _ = request(CORE, "GET", cast_path)
    check("päättyneen cast-istunnon osoite ei toimi", st == 403, st)
    # 0.42.3: valittu ääniraita ja kuvaan poltettava tekstitys menevät television muunnokseen (lähde nimetty).
    st, _, _ = b.api("POST", "/api/cast/olohuone/play", {"itemId": m1["id"], "audioIndex": 2}, csrf=csrf)
    cu = (cast_state()["media"] or {}).get("contentId", "")
    check("televisioon valitulla ääniraidalla", st == 200 and "/master.m3u8" in cu and "AudioStreamIndex=2" in cu, (st, cu[-160:]))
    st, _, _ = b.api("POST", "/api/cast/olohuone/play", {"itemId": m1["id"], "subtitleIndex": 4}, csrf=csrf)
    cu = (cast_state()["media"] or {}).get("contentId", "")
    check("televisioon kuvatekstityksellä", st == 200 and "SubtitleStreamIndex=4" in cu and "SubtitleMethod=Encode" in cu, (st, cu[-160:]))
    b.api("POST", "/api/cast/olohuone/control", {"action": "stop"}, csrf=csrf)
    time.sleep(0.4)

    print("6c. Profiilikuva")
    img = {"Content-Type": "image/png"}
    st, _, _ = b.api("PUT", f"/api/profiles/{child['id']}/avatar", png_bytes(300, 200), csrf=csrf, extra=img)
    check("lapsi ei voi vaihtaa omaa kuvaansa", st == 403, st)
    st, me, _ = b.api("POST", "/api/session/profile", {"profileId": owner, "pin": "2468"}, csrf=csrf)
    check("pääprofiiliin kuvan vaihtoa varten", st == 200 and me["profile"]["avatar"] is None, (st, me and me.get("profile")))
    st, po, _ = b.api("PUT", f"/api/profiles/{owner}/avatar", png_bytes(300, 200), csrf=csrf, extra=img)
    check("oma kuva tallentuu", st == 200 and (po["avatar"] or "").startswith(f"/api/profiles/{owner}/avatar?v="), (st, po))
    st, hd, raw = b.req("GET", po["avatar"])
    check("kuva on uusi 256 × 256 JPEG ja välimuistiin pitkäksi aikaa", st == 200 and hd.get("content-type") == "image/jpeg"
          and raw[:2] == b"\xff\xd8" and jpeg_size(raw) == (256, 256) and "immutable" in hd.get("cache-control", "")
          and hd.get("x-content-type-options") == "nosniff", (st, hd.get("content-type"), jpeg_size(raw)))
    st, me, _ = b.api("GET", "/api/me")
    check("istunnon profiilissa kuvan osoite", me["profile"]["avatar"] == po["avatar"], me["profile"].get("avatar"))
    st, pc, _ = b.api("PUT", f"/api/profiles/{child['id']}/avatar", png_bytes(120, 160, (40, 160, 90, 255)), csrf=csrf, extra=img)
    check("pääprofiili vaihtaa lapsen kuvan", st == 200 and pc["avatar"] is not None and pc["kind"] == "child", (st, pc))
    st, pl, _ = b.api("GET", "/api/profiles")
    av = {p["id"]: p["avatar"] for p in pl["profiles"]}
    check("profiililistassa kuvien osoitteet", av[owner] == po["avatar"] and av[child["id"]] == pc["avatar"], av)
    for name, body, ctype, want in (("ei kuvaa", b"ei kuva", "image/png", 400), ("GIF", b"GIF89a\x50\x00\x50\x00\x00\x00\x00;", "image/png", 400),
                                    ("liian pieni", png_bytes(32, 32), "image/png", 400), ("väärä tyyppi", png_bytes(80, 80), "text/plain", 400),
                                    ("liian suuri lähetys", b"\x00" * 300_000, "image/png", 413)):
        st, js, _ = b.api("PUT", f"/api/profiles/{child['id']}/avatar", body, csrf=csrf, extra={"Content-Type": ctype})
        check(f"kuva hylätään: {name}", st == want, (st, js))
    st, _, _ = b.api("PUT", f"/api/profiles/{child['id']}/avatar", png_bytes(80, 80), extra=img)
    check("kuvan vaihto vaatii CSRF-tarkisteen", st == 403, st)
    st, dc, _ = b.api("DELETE", f"/api/profiles/{child['id']}/avatar", csrf=csrf)
    check("kuvan poisto", st == 200 and dc["avatar"] is None, (st, dc))
    st, _, _ = b.req("GET", pc["avatar"])
    check("poistettua kuvaa ei enää ole", st == 404, st)
    st, _, _ = b.api("POST", "/api/session/profile", {"profileId": child["id"]}, csrf=csrf)
    check("takaisin lapsiprofiiliin", st == 200, st)
    st, _, _ = b.req("GET", po["avatar"])
    check("saman tilin profiili näkee muiden kuvat (profiilivalinta)", st == 200, st)

    print("7. PIN-lukitus ja uudelleenkirjautuminen")
    st, js, _ = b.api("POST", "/api/session/profile", {"profileId": owner}, csrf=csrf)
    check("pääprofiili vaatii PIN-koodin", st == 403 and js["error"] == "pin_required", (st, js))
    results = [b.api("POST", "/api/session/profile", {"profileId": owner, "pin": "0000"}, csrf=csrf) for _ in range(5)]
    check("väärä PIN: jäljellä olevat yritykset laskevat", [r[1].get("remaining") for r in results[:4]] == [4, 3, 2, 1], [r[1] for r in results])
    check("viides väärä yritys lukitsee", results[4][0] == 423 and results[4][1]["error"] == "locked", results[4])
    st, js, _ = b.api("POST", "/api/session/profile", {"profileId": owner, "pin": "2468"}, csrf=csrf)
    check("lukittuna oikeakaan PIN ei kelpaa", st == 423, st)
    st, js, _ = b.api("POST", f"/api/profiles/{owner}/pin", {"pin": "1357"}, csrf=csrf)
    check("PIN-koodia ei voi vaihtaa ilman uutta kirjautumista", st == 403 and js["error"] == "reauth_required", (st, js))
    st, hd = b.login(reauth=True, next_path="/?pinreset=1")
    check("uudelleenkirjautuminen", st in (302, 303) and hd["location"] == "/?pinreset=1", (st, hd.get("location")))
    st, me, _ = b.api("GET", "/api/me")
    check("istunto uudelleenkirjautumisesta", me["reauthFresh"] is True, me)
    csrf = me["csrf"]
    st, me, _ = b.api("POST", f"/api/profiles/{owner}/pin", {"pin": "1357"}, csrf=csrf)
    check("uusi PIN ja lukitus pois", st == 200 and me["profile"]["kind"] == "owner" and me["pinFresh"], (st, me))
    b.api("DELETE", "/api/session/profile", None, csrf=csrf)
    st, me, _ = b.api("POST", "/api/session/profile", {"profileId": owner, "pin": "1357"}, csrf=csrf)
    check("uusi PIN kelpaa", st == 200 and me["profile"]["kind"] == "owner", (st, me))
    time.sleep(0.5)  # edellisen tunnisteen mitätöinti on taustatehtävä
    tokens_before = jf_state()["tokens"]
    st, js, _ = b.api("POST", "/api/session/pin", {"pin": "0000"}, csrf=csrf)
    check("PIN-vahvistus väärällä koodilla hylätään", st == 403 and js["error"] == "wrong_pin", (st, js))
    st, me, _ = b.api("POST", "/api/session/pin", {"pin": "1357"}, csrf=csrf)
    check("PIN-vahvistus oikealla koodilla", st == 200 and me["pinFresh"] and me["profile"]["kind"] == "owner", (st, me))
    time.sleep(0.5)
    check("PIN-vahvistus ei uusi Jellyfin-tunnistetta", jf_state()["tokens"] == tokens_before, (tokens_before, jf_state()["tokens"]))

    print("7b. Suora TV lapselle erikseen sallittuna")
    st, upd, _ = b.api("PATCH", f"/api/profiles/{child['id']}", {"name": "Lapsi", "maxRating": "7", "avatarColor": "#4caf50",
                                                                 "allowedLibraries": [lib["Elokuvat"], lib["Musiikki"]], "liveTv": True}, csrf=csrf)
    check("suora TV sallittu lapselle", st == 200 and upd["liveTv"] is True, (st, upd))
    pol = next(u["Policy"] for u in jf_state()["users"].values() if u["Policy"].get("MaxParentalRating") == 7)
    check("lapsen politiikka: katselu kyllä, hallinta ei, kanavat eivät piilossa", pol["EnableLiveTvAccess"] is True
          and pol["EnableLiveTvManagement"] is False and "LiveTvChannel" not in pol["BlockUnratedItems"]
          and "LiveTvProgram" not in pol["BlockUnratedItems"] and "Movie" in pol["BlockUnratedItems"], pol)
    st, me, _ = b.api("POST", "/api/session/profile", {"profileId": child["id"]}, csrf=csrf)
    st, ls7, _ = b.api("GET", "/api/livetv/status")
    check("lapsi näkee suoran TV:n ilman hallintaa", ls7 == {"enabled": True, "canManage": False}, ls7)
    st, ch7, _ = b.api("GET", "/api/livetv/channels")
    check("lapsi näkee kanavat", st == 200 and len(ch7["channels"]) == 6, (st, ch7 and len(ch7["channels"])))
    st, g7, _ = b.api("GET", "/api/livetv/guide?hours=24")
    ratings7 = {p["officialRating"] for p in g7["programs"]}
    check("lapsen oppaasta piilotetaan ikärajaa vanhemmille tarkoitetut", st == 200 and not ({"K-12", "K-16"} & ratings7) and None in ratings7, ratings7)
    st, _, _ = b.api("POST", "/api/livetv/timers", {"programId": ch7["channels"][0]["upcoming"][0]["id"]}, csrf=csrf)
    check("lapsi ei voi ajastaa tallennusta", st == 403, st)
    st, rl7, _ = b.api("GET", "/api/livetv/recordings")
    check("lapsi näkee vain ikärajaltaan sallitut tallenteet", st == 200 and [r["name"] for r in rl7["items"]] == ["Muumilaakson tarinoita"]
          and rl7["canDelete"] is False, rl7)
    st, _, _ = b.api("DELETE", f"/api/livetv/recordings/{rec_rated}", csrf=csrf)
    check("lapsi ei voi poistaa tallennetta", st == 403, st)
    st, lp7, _ = b.api("POST", f"/api/livetv/play/{tv2['id']}", {"caps": {}}, csrf=csrf)
    st2, _, _ = request(CORE, "GET", lp7["url"]) if st == 200 else (None, None, None)
    check("lapsi voi katsoa kanavaa", st == 200 and lp7["mode"] == "passthrough" and st2 == 200, (st, st2))
    st, me, _ = b.api("POST", "/api/session/profile", {"profileId": owner, "pin": "1357"}, csrf=csrf)
    check("takaisin pääprofiiliin", st == 200 and me["profile"]["kind"] == "owner", (st, me))
    st, _, _ = request(CORE, "GET", lp7["url"])
    check("lapsen suoran lähetyksen osoite lakkaa profiilin vaihtuessa", st == 403, st)

    print("8. Jellyfin-tunnisteen uusinta")
    request(JF, "POST", "/_test/revoke-all", {}, b"{}")
    st, libs, _ = b.api("GET", "/api/libraries")
    check("mitätöity Jellyfin-tunniste uusitaan itsestään", st == 200 and len(libs["libraries"]) == 3, (st, libs))

    print("9. Uloskirjautuminen ja back-channel logout")
    other = Browser()
    other.login()
    st, me2, _ = other.api("GET", "/api/me")
    check("toinen selain kirjautunut", st == 200)
    res = oidc_ctl("/_test/backchannel", {"forge": True})
    check("väärennetty logout_token hylätään", res["status"] == 400, res)
    st, _, _ = other.api("GET", "/api/me")
    check("istunto säilyi väärennöksestä huolimatta", st == 200, st)
    res = oidc_ctl("/_test/backchannel", {})
    check("aito logout_token hyväksytään", res["status"] == 200, res)
    st, _, _ = other.api("GET", "/api/me")
    check("back-channel logout päätti istunnot", st == 401, st)
    st, _, _ = b.api("GET", "/api/me")
    check("myös ensimmäinen selain (sama Authentik-istunto) kirjautui ulos", st == 401, st)

    print("9b. Toinen tili (perheenjäsen, role-user): ei televisiota")
    oidc_ctl("/_test/user", {"user": {"sub": "testi-sub-sisko", "name": "Sisko Testi", "email": "sisko@example.test", "groups": ["role-user"]}})
    sis = Browser()
    st, hd = sis.login()
    st, me_s, _ = sis.api("GET", "/api/me")
    check("perheenjäsen kirjautuu omalle tililleen", st == 200 and me_s["account"]["isAdmin"] is False, (st, me_s and me_s.get("account")))
    st, me_s, _ = sis.api("POST", "/api/session/profile", {"profileId": me_s["ownerId"]}, csrf=me_s["csrf"])
    st, dv, _ = sis.api("GET", "/api/cast/devices")
    check("perheenjäsenen pääprofiili ei näe televisiota", st == 200 and dv["devices"] == [], (st, dv))
    st, _, _ = sis.api("POST", "/api/cast/olohuone/play", {"itemId": m1["id"]}, csrf=me_s["csrf"])
    check("perheenjäsen ei voi käynnistää televisiota", st == 404, st)
    st, _, _ = sis.req("GET", po["avatar"])
    check("toisen tilin profiilikuvaa ei näytetä", st == 404, st)
    st, _, _ = sis.api("PUT", f"/api/profiles/{owner}/avatar", png_bytes(80, 80), csrf=me_s["csrf"], extra=img)
    check("toisen tilin profiilin kuvaa ei voi vaihtaa", st == 404, st)
    st, ls_s, _ = sis.api("GET", "/api/livetv/status")
    check("perheenjäsenellä suora TV muuten käytössä", st == 200 and ls_s["enabled"] is True, (st, ls_s))
    st, _, _ = sis.api("POST", f"/api/livetv/play/{tv1['id']}", {"caps": caps, "fallback": True}, csrf=me_s["csrf"])
    check("varakanavan pakotus vain ylläpitäjälle", st == 403, st)
    jf_ctl("/_test/yle", {"tila": "alas"})
    st, sf, _ = sis.api("POST", f"/api/livetv/play/{tv1['id']}", {"caps": caps}, csrf=me_s["csrf"])
    check("perheenjäsenellekin vara aukeaa itsestään", st == 200 and sf.get("fallback") is True and sf["channelId"] == tv1["id"], (st, sf))
    sis.api("POST", "/api/livetv/stop", {"liveStreamId": sf.get("liveStreamId"), "playSessionId": sf.get("playSessionId")}, csrf=me_s["csrf"])
    jf_ctl("/_test/yle", {"tila": "ok"})
    # Keittiön televisio: yllapitaja,ryhma:role-ydinperhe (kaynnista.sh). Puoliso on ryhmässä.
    oidc_ctl("/_test/user", {"user": {"sub": "testi-sub-puoliso", "name": "Puoliso Testi", "email": "puoliso@example.test",
                                      "groups": ["role-user", "role-ydinperhe"]}})
    pu = Browser()
    pu.login()
    st, me_p, _ = pu.api("GET", "/api/me")
    st, me_p, _ = pu.api("POST", "/api/session/profile", {"profileId": me_p["ownerId"]}, csrf=me_p["csrf"])
    st, dv, _ = pu.api("GET", "/api/cast/devices")
    check("ryhmän jäsen näkee vain ryhmälle sallitun television", st == 200 and [d["id"] for d in dv["devices"]] == ["keittio"], (st, dv))
    st, _, _ = pu.api("POST", "/api/cast/olohuone/play", {"itemId": m1["id"]}, csrf=me_p["csrf"])
    check("ryhmän jäsen ei voi käynnistää ylläpitäjien televisiota", st == 404, st)
    oidc_ctl("/_test/user", {"user": {"sub": "testi-sub-aino", "name": "Aino Testi", "email": "aino@example.test", "groups": ["role-admin"]}})

    print("10. Pääsy ilman sallittua ryhmää")
    oidc_ctl("/_test/user", {"user": {"sub": "vieras", "name": "Vieras", "groups": ["role-muu"]}})
    c = Browser()
    st, hd = c.login()
    check("ilman sallittua ryhmää ei istuntoa", st == 403 and "media_session" not in c.cookies, st)
    oidc_ctl("/_test/user", {"user": {"sub": "vain-ryhma", "name": "Vain Ryhmä", "groups": ["role-ydinperhe"]}})
    c2 = Browser()
    st, hd = c2.login()
    check("pelkkä television ryhmä ei anna pääsyä palveluun", st == 403 and "media_session" not in c2.cookies, st)
    oidc_ctl("/_test/user", {"user": {"sub": "testi-sub-aino", "name": "Aino Testi", "groups": ["role-admin"]}, "bad_nonce": True})
    d = Browser()
    st, hd = d.login()
    check("väärä nonce hylätään", st == 502 and "media_session" not in d.cookies, st)
    oidc_ctl("/_test/user", {"bad_nonce": False})

    print("11. Varakanavat lisätty, mutta Jellyfin ei ole lukenut kanavalistaa")
    import subprocess
    root = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))

    def restart_core():
        """Ydin uudelleen ja odotus, kunnes se on asettanut Jellyfinin (readyz ei odota sitä)."""
        ready_before = ydin_log_count("Jellyfin valmiina")
        out = subprocess.run(["sh", "tools/testi/kaynnista.sh", "vain-ydin"], cwd=root, capture_output=True, text=True)
        for _ in range(80):
            if ydin_log_count("Jellyfin valmiina") > ready_before:
                return "ydin valmis" in out.stdout
            time.sleep(0.25)
        return False

    jf_ctl("/_test/livetv/varat-lukematta", {})
    runs_before = jf_state()["task_runs"].count("RefreshGuide")
    ok = restart_core()
    s = jf_state()
    check("ydin huomaa puuttuvat varakanavat ja käynnistää kanavalistan lukemisen", ok
          and s["task_runs"].count("RefreshGuide") == runs_before + 1, (ok, s["task_runs"][-3:]))
    ok = restart_core()
    check("varakanavien ollessa paikallaan uutta lukemista ei käynnistetä", ok
          and jf_state()["task_runs"].count("RefreshGuide") == runs_before + 1, (ok, jf_state()["task_runs"][-3:]))

    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: " + "; ".join(FAILS))
        sys.exit(1)
    print("Kaikki tarkistukset läpi.")


if __name__ == "__main__":
    main()
