#!/usr/bin/env python3
"""Testi-Sonarr media-arr-sillan takaa (1.6): sarjat, jaksot, latausjono ja jaksohaku.

Portti 9960. Vain kehitys. Vastaa kuten silta: ei API-avainta (silta lisää sen tuotannossa), ja jaksohaku on
POST /api/v3/command?episodeIds=1,2,3 ilman runkoa (silta rakentaa rungon). Muut polut = 403 kuten sillassa.
Ohjaus:
  GET  /_test/state   {"komennot": [[1, 2], ...], "kutsut": {"series": n, "episode": n, "queue": n}}
  POST /_test/reset   tila alkuun
  POST /_test/aseta   {"sarjat": [...], "jaksot": {"<sarjan id>": [...]}, "jono": {"<sarjan id>": [jakson id, ...]}}
  POST /_test/fail    {"on": true} = kaikki Sonarr-kutsut vastaavat 500
"""
import json
import re
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qs, urlsplit


def fresh():
    return {"sarjat": [], "jaksot": {}, "jono": {}, "komennot": [], "kutsut": {"series": 0, "episode": 0, "queue": 0}, "fail": False}


S = fresh()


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

    def do_GET(self):  # noqa: N802
        u = urlsplit(self.path)
        q = parse_qs(u.query)
        if u.path == "/_test/state":
            return self.send(200, {"komennot": S["komennot"], "kutsut": S["kutsut"]})
        if S["fail"]:
            return self.send(500, {"message": "testivirhe"})
        if u.path == "/api/v3/series":
            S["kutsut"]["series"] += 1
            return self.send(200, S["sarjat"])
        if u.path == "/api/v3/episode":
            S["kutsut"]["episode"] += 1
            return self.send(200, S["jaksot"].get((q.get("seriesId") or [""])[0], []))
        if u.path == "/api/v3/queue/details":
            S["kutsut"]["queue"] += 1
            return self.send(200, [{"episodeId": e} for e in S["jono"].get((q.get("seriesId") or [""])[0], [])])
        return self.send(403, {})

    def do_POST(self):  # noqa: N802
        global S
        u = urlsplit(self.path)
        q = parse_qs(u.query)
        if u.path == "/_test/reset":
            self.body()
            S = fresh()
            return self.send(200, {})
        if u.path == "/_test/aseta":
            b = self.body()
            for k in ("sarjat", "jaksot", "jono"):
                if k in b:
                    S[k] = b[k]
            return self.send(200, {})
        if u.path == "/_test/fail":
            S["fail"] = bool(self.body().get("on"))
            return self.send(200, {})
        self.body()
        if S["fail"]:
            return self.send(500, {"message": "testivirhe"})
        if u.path == "/api/v3/command":
            ids = (q.get("episodeIds") or [""])[0]
            # Sama ehto kuin sillassa: 1–100 numeroa pilkuilla erotettuna.
            if not re.fullmatch(r"[0-9]{1,9}(,[0-9]{1,9}){0,99}", ids):
                return self.send(400, {})
            S["komennot"].append([int(x) for x in ids.split(",")])
            return self.send(201, {"name": "EpisodeSearch", "status": "queued"})
        return self.send(403, {})


if __name__ == "__main__":
    ThreadingHTTPServer(("127.0.0.1", 9960), H).serve_forever()
