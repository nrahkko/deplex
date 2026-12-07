#!/usr/bin/env python3
"""Testi-Immich (1.10, Kuvat), portti 9980. Vastaa Immich 3.4:n rajapintaa siltä osin kuin ydin käyttää:
`x-api-key`, /api-keys/me, /users/me, /timeline/buckets + /timeline/bucket (sarakemuoto), /memories, /albums
(isOwned, assetId), /albums/{id}, /assets/{id}, /assets/{id}/thumbnail, /assets/{id}/video/playback (Range),
/people, /people/{id}/thumbnail.

Käyttäjät: Aino (u1) ja Mikko (u2). Mikko omistaa jaetun albumin Perhe, joka on jaettu Ainolle.
Avaimet: hyvä (u1), kaikki-oikeudet, kirjoitusoikeus, oikeus puuttuu, Mikon hyvä (u2).

Testiohjaus: POST /_test/immich {"reset": true, "delay": s} · GET /_test/immich/log (polku, avain).
"""
import json
import threading
import time
import struct
import urllib.parse
import zlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

PORT = 9980
LOCK = threading.Lock()
S = {"delay": 0.0, "log": [], "muistoja": 1}

U1 = "00000000-0000-4000-8000-0000000000u1".replace("u1", "a1")
U2 = "00000000-0000-4000-8000-0000000000b2"
LUKU = ["user.read", "asset.read", "asset.view", "album.read", "memory.read", "person.read"]
AVAIMET = {
    "testi-immich-aino-avain-0001": (U1, LUKU + ["timeline.read"]),
    "testi-immich-kaikki-avain-001": (U1, ["all"]),
    "testi-immich-kirjoitus-avain1": (U1, LUKU + ["asset.delete"]),
    "testi-immich-puuttuu-avain-01": (U1, ["user.read", "asset.read", "asset.view"]),
    "testi-immich-mikko-avain-0001": (U2, LUKU),
}
KAYTTAJAT = {U1: {"id": U1, "name": "Aino Immich", "email": "aino@example.test"},
             U2: {"id": U2, "name": "Mikko Immich", "email": "mikko@example.test"}}


def uid(n):
    return f"00000000-0000-4000-8000-{n:012d}"


# id-numero: (omistaja, tyyppi, aika, näkyvyys, roskissa)
KOHTEET = {
    1: (U1, "IMAGE", "2026-12-05T10:00:00.000Z", "timeline", False),
    2: (U1, "IMAGE", "2026-12-04T10:00:00.000Z", "timeline", False),
    3: (U1, "VIDEO", "2026-12-03T10:00:00.000Z", "timeline", False),
    4: (U1, "IMAGE", "2026-11-20T10:00:00.000Z", "timeline", False),
    5: (U1, "IMAGE", "2026-11-10T10:00:00.000Z", "timeline", False),
    6: (U1, "IMAGE", "2026-11-09T10:00:00.000Z", "archive", False),
    7: (U1, "IMAGE", "2026-11-08T10:00:00.000Z", "locked", False),
    8: (U1, "IMAGE", "2026-11-07T10:00:00.000Z", "timeline", True),
    9: (U1, "IMAGE", "2023-12-06T10:00:00.000Z", "timeline", False),
    20: (U2, "IMAGE", "2026-10-01T10:00:00.000Z", "timeline", False),
    21: (U2, "IMAGE", "2026-09-01T10:00:00.000Z", "timeline", False),
    22: (U2, "IMAGE", "2026-08-01T10:00:00.000Z", "timeline", False),
}
# albumi: (nimi, omistaja, jaettu käyttäjille, kohteet)
ALBUMIT = {
    uid(101): ("Mökki 2026", U1, [], [1, 2, 3]),
    uid(102): ("Perhe", U2, [U1], [20, 4]),
    uid(103): ("Yksityinen", U1, [], [5, 7]),
    uid(104): ("Mikon oma", U2, [], [21]),
    uid(105): ("Tyhjä", U1, [], []),
}
# henkilö: (nimi, piilotettu, kohteet)
HENKILOT = {
    uid(201): ("Onni", False, [1, 5]),
    uid(202): ("", False, [2]),
    uid(203): ("Piilo", True, [4]),
}


def png(w, h, rgb):
    """Yksivärinen PNG (oikea kuva, jotta selain piirtää sen) liukuvärillä."""
    rows = b"".join(b"\x00" + bytes(c for x in range(w) for c in (rgb[0], (rgb[1] + y) % 256, (rgb[2] + x // 4) % 256)) for y in range(h))

    def chunk(t, d):
        return struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d) & 0xFFFFFFFF)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b"")


VARIT = [(214, 120, 60), (60, 140, 200), (90, 170, 90), (200, 80, 140), (230, 190, 70), (120, 90, 200)]


def kuva(n, iso):
    return png(320 if iso else 160, 240 if iso else 120, VARIT[n % len(VARIT)])


JPEG = png(96, 96, (180, 150, 120))
MP4 = bytes(range(256)) * 40  # 10 240 tavua


def nakee(user, n):
    """Näkeekö käyttäjä kohteen: oma tai jaetussa albumissa."""
    if KOHTEET[n][0] == user:
        return True
    return any((a[1] == user or user in a[2]) and n in a[3] for a in ALBUMIT.values())


def kohde(n):
    o, t, aika, vis, rosk = KOHTEET[n]
    return {"id": uid(n), "type": t, "ownerId": o, "fileCreatedAt": aika, "localDateTime": aika, "width": 4000,
            "height": 3000, "duration": 12000 if t == "VIDEO" else None, "isFavorite": n == 1, "visibility": vis,
            "isTrashed": rosk, "isArchived": vis == "archive"}


def albumi_json(aid, user):
    nimi, o, jaettu, k = ALBUMIT[aid]
    nk = [n for n in k]
    ajat = sorted(KOHTEET[n][2] for n in nk) or [None]
    return {"id": aid, "albumName": nimi, "description": "", "assetCount": len(nk), "ownerId": o,
            "albumThumbnailAssetId": uid(nk[0]) if nk else None, "shared": bool(jaettu),
            "startDate": ajat[0], "endDate": ajat[-1], "albumUsers": [], "hasSharedLink": False}


def albumi_nakyy(aid, user):
    a = ALBUMIT.get(aid)
    return a is not None and (a[1] == user or user in a[2])


def kori_kohteet(user, q):
    albumi = q.get("albumId")
    henkilo = q.get("personId")
    vis = q.get("visibility")
    if albumi:
        if not albumi_nakyy(albumi, user):
            return None
        ns = list(ALBUMIT[albumi][3])
    elif henkilo:
        if henkilo not in HENKILOT:
            return None
        ns = [n for n in HENKILOT[henkilo][2] if KOHTEET[n][0] == user]
    else:
        ns = [n for n in KOHTEET if KOHTEET[n][0] == user]
    ns = [n for n in ns if not KOHTEET[n][4]]
    if vis:
        ns = [n for n in ns if KOHTEET[n][3] == vis]
    return sorted(ns, key=lambda n: KOHTEET[n][2], reverse=True)


class H(BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def send(self, code, body, ctype="application/json", extra=None):
        data = json.dumps(body).encode() if ctype == "application/json" else body
        self.send_response(code)
        self.send_header("Content-Type", ctype)
        self.send_header("Content-Length", str(len(data)))
        for k, v in (extra or {}).items():
            self.send_header(k, v)
        self.end_headers()
        self.wfile.write(data)

    def do_POST(self):
        n = int(self.headers.get("Content-Length") or 0)
        b = json.loads(self.rfile.read(n) or b"{}")
        if self.path == "/_test/immich":
            with LOCK:
                if b.get("reset"):
                    S["delay"] = 0.0
                    S["log"] = []
                    S["muistoja"] = 1
                if "muistoja" in b:
                    S["muistoja"] = int(b["muistoja"])
                if "delay" in b:
                    S["delay"] = float(b["delay"])
            return self.send(200, {"ok": True})
        self.send(404, {})

    def do_GET(self):
        u = urllib.parse.urlparse(self.path)
        q = dict(urllib.parse.parse_qsl(u.query))
        p = u.path
        if p == "/_test/immich/log":
            with LOCK:
                return self.send(200, {"log": S["log"]})
        avain = self.headers.get("x-api-key", "")
        with LOCK:
            S["log"].append({"p": p, "q": q, "avain": avain})
            viive = S["delay"]
        if viive:
            time.sleep(viive)
        if p == "/api/server/ping":
            return self.send(200, {"res": "pong"})
        if avain not in AVAIMET:
            return self.send(401, {"message": "Invalid API key"})
        user, oikeudet = AVAIMET[avain]
        if not p.startswith("/api/"):
            return self.send(404, {})
        p = p[4:]
        if p == "/api-keys/me":
            return self.send(200, {"id": "k", "name": "Media", "permissions": oikeudet, "createdAt": "x", "updatedAt": "x"})
        if p == "/users/me":
            return self.send(200, KAYTTAJAT[user])
        if p == "/timeline/buckets":
            ns = kori_kohteet(user, q)
            if ns is None:
                return self.send(400, {"message": "Not found or no album.read access"})
            maarat = {}
            for n in ns:
                kk = KOHTEET[n][2][:7] + "-01"
                maarat[kk] = maarat.get(kk, 0) + 1
            return self.send(200, [{"timeBucket": k, "count": v} for k, v in sorted(maarat.items(), reverse=True)])
        if p == "/timeline/bucket":
            ns = kori_kohteet(user, q)
            if ns is None:
                return self.send(400, {"message": "Not found or no album.read access"})
            kk = q.get("timeBucket", "")[:7]
            ns = [n for n in ns if KOHTEET[n][2][:7] == kk]
            return self.send(200, {
                "id": [uid(n) for n in ns], "ownerId": [KOHTEET[n][0] for n in ns], "ratio": [4 / 3 for n in ns],
                "isFavorite": [n == 1 for n in ns], "visibility": [KOHTEET[n][3] for n in ns],
                "isTrashed": [KOHTEET[n][4] for n in ns], "isImage": [KOHTEET[n][1] == "IMAGE" for n in ns],
                "thumbhash": [None for n in ns], "fileCreatedAt": [KOHTEET[n][2] for n in ns],
                "localOffsetHours": [2 for n in ns], "duration": [12000 if KOHTEET[n][1] == "VIDEO" else None for n in ns],
                "projectionType": [None for n in ns], "livePhotoVideoId": [None for n in ns],
                "createdAt": [KOHTEET[n][2] for n in ns]})
        if p == "/memories":
            if user != U1:
                return self.send(200, [])
            # Muisto "tänä päivänä 2023": kohde 9 ja lukittu kohde 7 (ydin jättää lukitun pois).
            # Lisämuistoja (selaintesti: monta korttia rivissä) samalla kuvalla eri vuosilta.
            out = [{"id": uid(301), "type": "on_this_day", "data": {"year": 2023}, "memoryAt": "2023-12-06",
                    "ownerId": U1, "isSaved": False, "assets": [kohde(9), kohde(7)]}]
            for i in range(1, S["muistoja"]):
                out.append({"id": uid(301 + i), "type": "on_this_day", "data": {"year": 2023 - i}, "memoryAt": f"{2023 - i}-12-06",
                            "ownerId": U1, "isSaved": False, "assets": [kohde(9)]})
            return self.send(200, out)
        if p == "/albums":
            if "assetId" in q:
                n = next((k for k in KOHTEET if uid(k) == q["assetId"]), None)
                return self.send(200, [albumi_json(a, user) for a, v in ALBUMIT.items() if albumi_nakyy(a, user) and n in v[3]])
            omat = q.get("isOwned")
            out = []
            for a, v in ALBUMIT.items():
                if not albumi_nakyy(a, user):
                    continue
                if omat == "false" and v[1] == user:
                    continue
                if omat == "true" and v[1] != user:
                    continue
                out.append(albumi_json(a, user))
            return self.send(200, out)
        if p.startswith("/albums/"):
            aid = p.split("/")[2]
            if not albumi_nakyy(aid, user):
                return self.send(400, {"message": "Not found or no album.read access"})
            return self.send(200, albumi_json(aid, user))
        if p.startswith("/assets/"):
            osat = p.split("/")
            n = next((k for k in KOHTEET if uid(k) == osat[2]), None)
            if n is None or not nakee(user, n):
                return self.send(400, {"message": "Not found or no asset.read access"})
            if len(osat) == 3:
                return self.send(200, kohde(n))
            if osat[3] == "thumbnail":
                # Oikea Immich: thumbnail = webp, preview = jpeg. Testissä PNG, tyyppi kertoo koon.
                pieni = q.get("size", "thumbnail") == "thumbnail"
                return self.send(200, kuva(n, not pieni), "image/webp" if pieni else "image/jpeg")
            if osat[3] == "video" and osat[4] == "playback":
                rng = self.headers.get("Range")
                if rng and rng.startswith("bytes="):
                    a, _, b = rng[6:].partition("-")
                    a = int(a or 0)
                    b = int(b) if b else len(MP4) - 1
                    return self.send(206, MP4[a:b + 1], "video/mp4",
                                     {"Content-Range": f"bytes {a}-{b}/{len(MP4)}", "Accept-Ranges": "bytes"})
                return self.send(200, MP4, "video/mp4", {"Accept-Ranges": "bytes"})
        if p == "/people":
            if user != U1:
                return self.send(200, {"total": 0, "hidden": 0, "people": []})
            ppl = [{"id": h, "name": v[0], "isHidden": v[1], "isFavorite": False, "birthDate": None, "thumbnailPath": "x"}
                   for h, v in HENKILOT.items() if not (v[1] and q.get("withHidden") == "false")]
            return self.send(200, {"total": len(ppl), "hidden": 1, "people": ppl})
        if p.startswith("/people/") and p.endswith("/thumbnail"):
            if p.split("/")[2] not in HENKILOT or user != U1:
                return self.send(400, {"message": "no access"})
            return self.send(200, JPEG, "image/png")
        self.send(404, {"message": "ei tunnettu"})


if __name__ == "__main__":
    ThreadingHTTPServer(("127.0.0.1", PORT), H).serve_forever()
