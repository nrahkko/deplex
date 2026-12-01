#!/usr/bin/env python3
"""Testi-OpenSubtitles (beta.39, tekstitysten haku): rajapinnan v1 pieni jäljitelmä portissa 9900.

  POST /api/v1/login      tunnukset ja Api-Key tarkistetaan; vastaa tunnisteella
  GET  /api/v1/subtitles  Bearer + Api-Key; tulokset TMDb-tunnuksen mukaan (elokuva 9001, sarja 7001 jakso 1x2)
  POST /api/v1/download   Bearer + Api-Key; kiintiö (oletus 20/vrk), 406 kun täynnä; link palvelimen omaan /dl-polkuun
  GET  /dl/<tiedosto>     tekstitystiedostot: 1001 Windows-1252, 1002 UTF-8 + BOM, 1003 ei tekstitys, 1004 liian suuri,
                          2001 jakson tekstitys, 1005 WebVTT
  GET  /_test/state, POST /_test/set {limit, used, bad_login, down, reset}
"""
import datetime
import json
import re
import sys
import threading
import urllib.parse
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

API_KEY = "testi-os-avain-123"
USER, PASSWORD = "testi-kayttaja", "testi-salasana-9"

STATE = {}


def reset():
    STATE.clear()
    STATE.update({"logins": 0, "searches": [], "downloads": [], "limit": 20, "used": 0, "bad_login": False, "down": False,
                  "headers": [], "dl_hits": 0, "reset_in": 86400, "hash_map": {}, "no_match_flag": False})


reset()
LOCK = threading.Lock()

SRT_FI = (
    "1\r\n00:00:01,000 --> 00:00:03,500\r\nHei, mitä kuuluu?\r\n\r\n"
    "2\r\n00:00:04,000 --> 00:00:06,000\r\n<i>Hyvää päivää, Äiti!</i>\r\n\r\n"
    "3\r\n00:00:07,000 --> 00:00:09,000\r\nÖljyä ja åkeria.\r\n\r\n"
)


def hit(file_id, release, downloads, trusted=False, hi=False, lang="fi", title="Revontulten yö", year=2024):
    return {"id": str(file_id), "type": "subtitle", "attributes": {
        "subtitle_id": str(file_id), "language": lang, "download_count": downloads, "new_download_count": downloads // 2,
        "hearing_impaired": hi, "hd": True, "format": "srt", "fps": 23.976, "votes": 3, "points": 4, "ratings": 8.0,
        "from_trusted": trusted, "foreign_parts_only": False, "ai_translated": False, "machine_translated": False,
        "release": release, "uploader": {"name": "joku"},
        "feature_details": {"title": title, "year": year, "tmdb_id": 9001},
        "files": [{"file_id": file_id, "file_name": release + ".srt"}]}}


def body_for(path):
    if path == "/dl/1001":
        return SRT_FI.encode("cp1252"), "application/x-subrip"
    if path == "/dl/1002":
        return b"\xef\xbb\xbf" + SRT_FI.encode("utf-8"), "application/x-subrip"
    if path == "/dl/1003":
        return b"<html><body>Not a subtitle</body></html>", "text/html"
    if path == "/dl/1004":
        return b"1\n00:00:01,000 --> 00:00:02,000\n" + b"x" * (3 * 1024 * 1024) + b"\n\n", "application/x-subrip"
    if path == "/dl/1005":
        return ("WEBVTT\n\n00:01.000 --> 00:02.500 align:start\nVTT-vihje, äiti\n\n").encode("utf-8"), "text/vtt"
    if path == "/dl/2001":
        return SRT_FI.replace("Hei, mitä kuuluu?", "Jakson tekstitys").encode("utf-8"), "application/x-subrip"
    return None, None


class H(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, fmt, *args):
        pass

    def send(self, code, obj=None, raw=None, ctype="application/json"):
        data = raw if raw is not None else json.dumps(obj if obj is not None else {}).encode()
        self.send_response(code)
        self.send_header("Content-Type", ctype)
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def body_json(self):
        n = int(self.headers.get("Content-Length") or 0)
        raw = self.rfile.read(n) if n else b""
        try:
            return json.loads(raw) if raw else {}
        except ValueError:
            return {}

    def authed(self):
        if self.headers.get("Api-Key") != API_KEY:
            self.send(401, {"message": "Invalid API key"})
            return False
        if not (self.headers.get("User-Agent") or "").startswith("Media v"):
            self.send(403, {"message": "User-Agent missing"})
            return False
        return True

    def bearer(self):
        a = self.headers.get("Authorization") or ""
        if not a.startswith("Bearer tok-"):
            self.send(401, {"message": "Unauthorized"})
            return False
        return True

    def do_GET(self):
        u = urllib.parse.urlparse(self.path)
        q = dict(urllib.parse.parse_qsl(u.query, keep_blank_values=True))
        with LOCK:
            if u.path == "/_test/state":
                return self.send(200, STATE)
            if u.path.startswith("/dl/"):
                STATE["dl_hits"] += 1
                data, ctype = body_for(u.path)
                if data is None:
                    return self.send(404, {})
                return self.send(200, raw=data, ctype=ctype)
            if STATE["down"]:
                return self.send(503, {"message": "huolto"})
            if u.path == "/api/v1/subtitles":
                if not self.authed() or not self.bearer():
                    return
                STATE["searches"].append({"query": u.query, "params": q})
                STATE["headers"].append({"user_agent": self.headers.get("User-Agent"), "auth": bool(self.headers.get("Authorization"))})
                data = []
                if q.get("moviehash"):
                    # beta.40: tiivistehaku. hash_map: {tiiviste: [[tiedosto, lataukset, luotettu, kuulovammaisille], ...]}
                    for fid, dl, trusted, hi in STATE["hash_map"].get(q["moviehash"], []):
                        h = hit(fid, f"Taesmaava.{fid}", dl, trusted=trusted, hi=hi)
                        if not STATE["no_match_flag"]:
                            h["attributes"]["moviehash_match"] = True
                        data.append(h)
                    return self.send(200, {"total_pages": 1, "total_count": len(data), "per_page": 60, "page": 1, "data": data})
                if q.get("tmdb_id") == "9001" and q.get("languages") == "fi":
                    data = [hit(1002, "Revontulten.yo.2024.1080p.WEB", 500),
                            hit(1001, "Revontulten.yo.2024.720p.BluRay", 800, trusted=True),
                            hit(1003, "Rikkinäinen", 100), hit(1004, "Liian.suuri", 50), hit(1005, "Vtt.versio", 30, hi=True)]
                elif q.get("tmdb_id") == "9001":
                    data = [hit(1002, "English", 900, lang="en")]
                elif q.get("parent_tmdb_id") == "7001" and q.get("season_number") == "1" and q.get("episode_number") == "2":
                    data = [hit(2001, "Sarja.S01E02", 70, title="Sarja")]
                return self.send(200, {"total_pages": 1, "total_count": len(data), "per_page": 60, "page": 1, "data": data})
        self.send(404, {})

    def do_POST(self):
        u = urllib.parse.urlparse(self.path)
        body = self.body_json()
        with LOCK:
            if u.path == "/_test/set":
                if body.get("reset"):
                    reset()
                for k in ("limit", "used", "bad_login", "down", "reset_in", "hash_map", "no_match_flag"):
                    if k in body:
                        STATE[k] = body[k]
                return self.send(200, STATE)
            if STATE["down"]:
                return self.send(503, {"message": "huolto"})
            if u.path == "/api/v1/login":
                if not self.authed():
                    return
                if STATE["bad_login"] or body.get("username") != USER or body.get("password") != PASSWORD:
                    return self.send(401, {"message": "invalid username/password"})
                STATE["logins"] += 1
                return self.send(200, {"user": {"allowed_downloads": STATE["limit"], "level": "Sub leecher"}, "token": f"tok-{STATE['logins']}",
                                       "status": 200, "base_url": "api.opensubtitles.com"})
            if u.path == "/api/v1/download":
                if not self.authed() or not self.bearer():
                    return
                fid = body.get("file_id")
                STATE["downloads"].append({"file_id": fid, "body": body})
                if STATE["used"] >= STATE["limit"]:
                    return self.send(406, {"message": f"You have downloaded your allowed {STATE['limit']} subtitles for 24h.",
                                           "remaining": 0, "reset_time_utc": "2999-01-01T00:00:00.000Z"})
                if not isinstance(fid, int) or not (1001 <= fid <= 2001):
                    return self.send(404, {"message": "file not found"})
                STATE["used"] += 1
                host = self.headers.get("Host")
                return self.send(200, {"link": f"http://{host}/dl/{fid}", "file_name": f"sub-{fid}.srt", "requests": STATE["used"],
                                       "remaining": STATE["limit"] - STATE["used"], "message": "ok",
                                       "reset_time": "23 hours",
                                       "reset_time_utc": (datetime.datetime.now(datetime.timezone.utc) + datetime.timedelta(seconds=STATE["reset_in"])).strftime("%Y-%m-%dT%H:%M:%S.000Z")})
        self.send(404, {})


if __name__ == "__main__":
    port = int(sys.argv[1]) if len(sys.argv) > 1 else 9900
    ThreadingHTTPServer(("127.0.0.1", port), H).serve_forever()
