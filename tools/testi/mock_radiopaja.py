#!/usr/bin/env python3
"""Testi-Radiopaja (1.8, 1.9): kappaletoiveiden moottori moottoritilassa.

Portti 9970. Vain kehitys. Vastaa kuten Radiopaja 0.2 (`radiopaja/api.py`): avain otsakkeessa X-Radiopaja-Avain
(väärä tai puuttuva = 401), toive POST /api/wishes, lista GET /api/wishes?limit=, lupa POST /api/wishes/{id}/allow,
poisto DELETE /api/wishes/{id}. Rajapinnan muoto on tarkistettu oikeaa Radiopajaa vasten (radio_sopimus_testi.py).
Ohjaus (ilman avainta):
  GET  /_test/state   {"wishes": [...], "kutsut": [["POST", "/api/wishes"], ...]}
  POST /_test/reset   tila alkuun
  POST /_test/aseta   {"id": 1, "state": "done", "last_error": "...", "wait_text": "...", "progress": "..."}
  POST /_test/fail    {"on": true} = kaikki Radiopaja-kutsut vastaavat 500
1.9 (Radiopaja 0.3): ohjelmaopas GET /api/guide, kuunteluvuokra POST /api/demand, suora lähetys
GET /api/channels/{id}/listen (audio/mpeg; täysi = 429), kanavat GET/POST /api/channels, haku POST /api/channels/search,
poisto DELETE /api/channels/{id}, podcastit GET/POST /api/podcasts (osoite, jossa "ei-syote" = 400), DELETE,
jaksot GET /api/podcasts/{id}/episodes, kansi GET /api/podcasts/{id}/cover, ääni GET /api/episodes/{id}/audio (Range).
  POST /_test/taysi   {"on": true} = kuuntelu vastaa 429
"""
import json
import re
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qs, urlsplit

AVAIN = "testi-radio-avain-123456"


AANI = bytes(range(256)) * 400  # 102 400 tavua "ääntä"
KANSI = (b"\x89PNG\r\n\x1a\n" + b"\x00" * 64)


def fresh():
    now = time.time()
    return {
        "wishes": [], "seq": 0, "kutsut": [], "fail": False, "taysi": False, "demand": 0, "kuuntelut": 0,
        "channels": [
            {"id": 1, "name": "Testi FM", "url": "http://radio.esimerkki.fi/fm.mp3", "genre": "pop", "enabled": 1, "priority": 60},
            {"id": 2, "name": "Testi Rock", "url": "https://stream.esimerkki.fi/rock", "genre": "rock", "enabled": 1, "priority": 50},
        ],
        "cseq": 2,
        "now": {1: {"title": "Testikappale", "artist": "Testiyhtye", "source": "icy", "age": 42}},
        "history": {1: [{"artist": "Testiyhtye", "title": "Testikappale", "source": "icy", "started_at": now - 42},
                        {"artist": "Toinen", "title": "Aiempi", "source": "shazam", "started_at": now - 400}]},
        "podcasts": [], "pseq": 0, "episodes": [], "eseq": 0,
    }


S = fresh()


def wish_of(i):
    return next((w for w in S["wishes"] if w["id"] == i), None)


class H(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *a):  # noqa: D102
        pass

    def send(self, code, body):
        raw = json.dumps(body).encode()
        self.send_response(code)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(raw)))
        self.end_headers()
        self.wfile.write(raw)

    def body(self):
        n = int(self.headers.get("Content-Length") or 0)
        return json.loads(self.rfile.read(n) or b"{}") if n else {}

    def guard(self, path):
        """None = jatka, muuten vastaus on lähetetty."""
        if self.headers.get("X-Radiopaja-Avain") != AVAIN:
            return self.send(401, {"detail": "Avain puuttuu tai on väärä"}) or True
        S["kutsut"].append([self.command, path])
        if S["fail"]:
            return self.send(500, {"detail": "testivirhe"}) or True
        return None

    def do_GET(self):  # noqa: N802
        u = urlsplit(self.path)
        q = parse_qs(u.query)
        if u.path == "/_test/state":
            return self.send(200, {"wishes": S["wishes"], "kutsut": S["kutsut"], "channels": S["channels"],
                                   "podcasts": S["podcasts"], "demand": S["demand"], "kuuntelut": S["kuuntelut"]})
        if self.guard(u.path):
            return
        if u.path == "/api/wishes":
            limit = int((q.get("limit") or ["60"])[0])
            rows = sorted(S["wishes"], key=lambda w: -w["id"])[:limit]
            return self.send(200, {"wishes": rows, "queue": {"queued": 0, "running": 0},
                                   "downloads": {"installed": True, "enabled": True, "limit": 5, "used": 0, "left": 5}})
        if u.path == "/api/guide":
            rows = int((q.get("rows") or ["8"])[0])
            out = []
            for c in S["channels"]:
                if not c["enabled"]:
                    continue
                out.append({"id": c["id"], "name": c["name"], "genre": c["genre"], "hls": ".m3u8" in c["url"],
                            "now": S["now"].get(c["id"]), "history": S["history"].get(c["id"], [])[:rows]})
            return self.send(200, {"channels": out, "listening": S["demand"] > 0})
        if u.path == "/api/channels":
            return self.send(200, {"channels": S["channels"], "monitor": True, "listening": False})
        m = re.fullmatch(r"/api/channels/(\d+)/listen", u.path)
        if m:
            if not any(c["id"] == int(m.group(1)) for c in S["channels"]):
                return self.send(404, {"detail": "Kanavaa ei ole"})
            if S["taysi"]:
                return self.send(429, {"detail": "Liian monta kuuntelijaa yhtä aikaa"})
            S["kuuntelut"] += 1
            self.send_response(200)
            self.send_header("Content-Type", "audio/mpeg")
            self.send_header("Cache-Control", "no-store")
            self.send_header("Transfer-Encoding", "chunked")
            self.end_headers()
            try:
                for _ in range(8):
                    chunk = AANI[:4096]
                    self.wfile.write(b"%x\r\n" % len(chunk) + chunk + b"\r\n")
                    self.wfile.flush()
                    time.sleep(0.05)
                self.wfile.write(b"0\r\n\r\n")
            except OSError:
                pass
            return None
        if u.path == "/api/podcasts":
            return self.send(200, {"podcasts": [self.pod_json(p) for p in S["podcasts"]]})
        m = re.fullmatch(r"/api/podcasts/(\d+)/episodes", u.path)
        if m:
            pid = int(m.group(1))
            if not any(p["id"] == pid for p in S["podcasts"]):
                return self.send(404, {"detail": "Podcastia ei ole"})
            eps = sorted((e for e in S["episodes"] if e["podcast_id"] == pid), key=lambda e: -e["published"])
            return self.send(200, {"episodes": eps})
        m = re.fullmatch(r"/api/podcasts/(\d+)/cover", u.path)
        if m:
            p = next((p for p in S["podcasts"] if p["id"] == int(m.group(1))), None)
            if not p or not p["has_cover"]:
                return self.send(404, {"detail": "Ei kansikuvaa"})
            self.send_response(200)
            self.send_header("Content-Type", "image/png")
            self.send_header("Content-Length", str(len(KANSI)))
            self.end_headers()
            self.wfile.write(KANSI)
            return None
        m = re.fullmatch(r"/api/episodes/(\d+)/audio", u.path)
        if m:
            e = next((e for e in S["episodes"] if e["id"] == int(m.group(1))), None)
            if not e or e["state"] != "ready":
                return self.send(404, {"detail": "Jakso ei ole ladattu"})
            rng = re.fullmatch(r"bytes=(\d+)-(\d*)", self.headers.get("Range") or "")
            alku, loppu, koodi = 0, len(AANI) - 1, 200
            if rng:
                alku = int(rng.group(1))
                loppu = min(int(rng.group(2)), len(AANI) - 1) if rng.group(2) else len(AANI) - 1
                if alku >= len(AANI):
                    self.send_response(416)
                    self.send_header("Content-Range", f"bytes */{len(AANI)}")
                    self.send_header("Content-Length", "0")
                    self.end_headers()
                    return None
                koodi = 206
            osa = AANI[alku:loppu + 1]
            self.send_response(koodi)
            self.send_header("Content-Type", "audio/mpeg")
            self.send_header("Accept-Ranges", "bytes")
            if koodi == 206:
                self.send_header("Content-Range", f"bytes {alku}-{loppu}/{len(AANI)}")
            self.send_header("Content-Length", str(len(osa)))
            self.end_headers()
            self.wfile.write(osa)
            return None
        return self.send(404, {"detail": "Not Found"})

    @staticmethod
    def pod_json(p):
        ready = sum(1 for e in S["episodes"] if e["podcast_id"] == p["id"] and e["state"] == "ready")
        return {k: p[k] for k in ("id", "url", "title", "author", "description", "has_cover", "added_at", "checked_at", "last_error")} | {
            "ready": ready, "keep": 10}

    def do_POST(self):  # noqa: N802
        global S
        u = urlsplit(self.path)
        if u.path == "/_test/reset":
            self.body()
            S = fresh()
            return self.send(200, {})
        if u.path == "/_test/aseta":
            b = self.body()
            w = wish_of(b.pop("id"))
            if not w:
                return self.send(404, {})
            w.update(b)
            w["updated_at"] = time.time()
            return self.send(200, w)
        if u.path == "/_test/fail":
            S["fail"] = bool(self.body().get("on"))
            return self.send(200, {})
        if u.path == "/_test/taysi":
            S["taysi"] = bool(self.body().get("on"))
            return self.send(200, {})
        b = self.body()
        if self.guard(u.path):
            return
        if u.path == "/api/wishes":
            if not str(b.get("query") or "").strip():
                return self.send(400, {"detail": "query puuttuu"})
            S["seq"] += 1
            now = time.time()
            w = {"id": S["seq"], "query": b["query"], "title": b.get("title", ""), "artist": b.get("artist", ""),
                 "state": "waiting", "progress": "Odottaa radiosta", "last_error": "", "attempts": 0,
                 "allow_download": 1 if b.get("allow_download") else 0, "origin": b.get("origin", ""),
                 "radio_until": now + 86400, "created_at": now, "updated_at": now, "track_id": None,
                 "wait_text": "Haetaan netistä huomenna, jos kappale ei sitä ennen soi radiossa" if b.get("allow_download") else "Odottaa radiosta"}
            S["wishes"].append(w)
            return self.send(200, w)
        if u.path == "/api/demand":
            S["demand"] += 1
            return self.send(200, {"listening": True, "seconds": max(30, min(float(b.get("seconds", 300)), 900))})
        if u.path == "/api/channels":
            url = str(b.get("url") or "").strip()
            if not url.startswith(("http://", "https://")):
                return self.send(400, {"detail": "Kanavan osoite pitää alkaa http"})
            if "127.0.0.1" in url or "localhost" in url:
                return self.send(400, {"detail": "Osoite osoittaa sisäverkkoon"})
            old = next((c for c in S["channels"] if c["url"] == url), None)
            if old:
                old["enabled"] = 1
                return self.send(200, old | {"existing": True, "renamed": False})
            S["cseq"] += 1
            c = {"id": S["cseq"], "name": str(b.get("name") or "").strip() or url.rsplit("/", 1)[-1], "url": url,
                 "genre": "", "enabled": 1, "priority": 50}
            S["channels"].append(c)
            return self.send(200, c | {"existing": False, "renamed": False})
        if u.path == "/api/channels/search":
            term = str(b.get("term") or "").strip()
            if len(term) < 2:
                return self.send(400, {"detail": "Hakusana liian lyhyt"})
            known = {c["url"] for c in S["channels"]}
            res = [
                {"name": f"{term} Tunnettu", "url": "http://radio.esimerkki.fi/tunnettu.mp3", "country": "FI", "codec": "MP3", "bitrate": 128},
                {"name": f"{term} Uusi", "url": "https://uusi.example.org/live", "country": "SE", "codec": "AAC", "bitrate": 96},
            ]
            for r in res:
                r["added"] = r["url"] in known
                r["same_name"] = None
            return self.send(200, {"results": res})
        if u.path == "/api/podcasts":
            url = str(b.get("url") or "").strip()
            if not url.startswith(("http://", "https://")):
                return self.send(400, {"detail": "Syötteen osoite pitää alkaa http:// tai https://"})
            old = next((p for p in S["podcasts"] if p["url"] == url), None)
            if old:
                return self.send(200, self.pod_json(old) | {"existing": True})
            if "ei-syote" in url:
                return self.send(400, {"detail": "Osoite ei ole podcast-syöte"})
            S["pseq"] += 1
            now = time.time()
            p = {"id": S["pseq"], "url": url, "title": f"Testipodcast {S['pseq']}", "author": "Testaaja",
                 "description": "Kuvaus", "has_cover": 1, "added_at": now, "checked_at": now, "last_error": ""}
            S["podcasts"].append(p)
            for n, tila in ((1, "ready"), (2, "ready"), (3, "downloading")):
                S["eseq"] += 1
                S["episodes"].append({"id": S["eseq"], "podcast_id": p["id"], "title": f"Jakso {n}", "description": "",
                                      "published": now - n * 86400, "duration": 1800.0, "size": len(AANI),
                                      "state": tila, "error": ""})
            return self.send(200, self.pod_json(p) | {"existing": False, "episodes": 3})
        m = re.fullmatch(r"/api/wishes/(\d+)/allow", u.path)
        if m:
            w = wish_of(int(m.group(1)))
            if not w:
                return self.send(404, {"detail": "Toivetta ei ole"})
            w["allow_download"] = 1 if b.get("allow") else 0
            return self.send(200, w)
        return self.send(404, {"detail": "Not Found"})

    def do_DELETE(self):  # noqa: N802
        u = urlsplit(self.path)
        if self.guard(u.path):
            return
        m = re.fullmatch(r"/api/channels/(\d+)", u.path)
        if m:
            i = int(m.group(1))
            if not any(c["id"] == i for c in S["channels"]):
                return self.send(404, {"detail": "Kanavaa ei ole"})
            S["channels"] = [c for c in S["channels"] if c["id"] != i]
            return self.send(200, {"ok": True})
        m = re.fullmatch(r"/api/podcasts/(\d+)", u.path)
        if m:
            i = int(m.group(1))
            if not any(p["id"] == i for p in S["podcasts"]):
                return self.send(404, {"detail": "Podcastia ei ole"})
            S["podcasts"] = [p for p in S["podcasts"] if p["id"] != i]
            S["episodes"] = [e for e in S["episodes"] if e["podcast_id"] != i]
            return self.send(200, {"ok": True})
        m = re.fullmatch(r"/api/wishes/(\d+)", u.path)
        if m and wish_of(int(m.group(1))):
            S["wishes"] = [w for w in S["wishes"] if w["id"] != int(m.group(1))]
            return self.send(200, {"ok": True})
        return self.send(404, {"detail": "Toivetta ei ole"})


if __name__ == "__main__":
    ThreadingHTTPServer(("127.0.0.1", 9970), H).serve_forever()
