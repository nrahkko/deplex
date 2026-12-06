#!/usr/bin/env python3
"""Testi-RomM (beta.44, pelivirta), portti 9950. Vastaa RomM 5.4:n `/api/roms`-rajapintaa siltä osin kuin ydin käyttää:
asiakasavain Bearer-otsakkeessa, `order_by=created_at`, `favorite=true`, `limit`; kansikuvat `/assets/romm/resources/…`.

Testiohjaus: POST /_test/romm {"delay": s, "fail": bool, "reset": true, "lisaa": [...]} · GET /_test/romm/log (pyynnöt: polku, avain ok).
"""
import base64
import json
import threading
import time
import urllib.parse
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

PORT = 9950
TOKEN = "testi-romm-avain"
LOCK = threading.Lock()

# 1×1 PNG (vihreä)
PNG = base64.b64decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==")

# id, nimi, alusta, luotu (päivä), suosikki, ikärajat
PELIT = [
    (101, "Super Mario Bros.", "Nintendo Entertainment System", 1, True, ["E"]),
    (102, "Tetris", "Game Boy", 2, True, ["E", "PEGI 3"]),
    (103, "The Legend of Zelda: A Link to the Past", "Super Nintendo Entertainment System", 3, False, ["E"]),
    (104, "Doom", "DOS", 4, True, ["M"]),
    (105, "Mortal Kombat", "Super Nintendo Entertainment System", 5, False, [{"rating": "M", "category": "ESRB"}, "PEGI 18"]),
    (106, "Street Fighter II", "Super Nintendo Entertainment System", 6, False, ["T"]),
    (107, "Lemmings", "DOS", 7, True, ["PEGI 3"]),
    (108, "Tuntematon peli", "Nintendo Entertainment System", 8, False, ["Not Rated"]),  # oikea RomM 7.11.: 222/400
    (109, "Kirby's Adventure", "Nintendo Entertainment System", 9, False, ["E"]),
    (110, "Poistunut peli", "Nintendo Entertainment System", 10, True, ["E"]),
]

S = {"delay": 0.0, "fail": False, "log": []}


def rom(p):
    rid, nimi, alusta, paiva, suosikki, ika = p
    return {
        "id": rid,
        "name": nimi,
        "fs_name_no_tags": nimi,
        "platform_display_name": alusta,
        "platform_custom_name": None,
        "platform_slug": alusta.lower().replace(" ", "-"),
        "created_at": f"2026-11-{paiva:02d}T12:00:00+00:00",
        # Oikea RomM 5.4.1 (7.11.2026): polun perässä välimuistinestäjä, jossa välilyönti.
        "path_cover_small": f"/assets/romm/resources/roms/1/{rid}/cover/small.png?ts=2026-10-20 04:07:17",
        "path_cover_large": f"/assets/romm/resources/roms/1/{rid}/cover/big.png?ts=2026-10-20 04:07:17",
        "metadatum": {"age_ratings": ika},
        "missing_from_fs": rid == 110,
        "rom_user": {"is_main_sibling": True},
        "_suosikki": suosikki,
    }


class H(BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def send(self, code, body=None, ctype="application/json", raw=None):
        data = raw if raw is not None else json.dumps(body if body is not None else {}).encode()
        self.send_response(code)
        self.send_header("Content-Type", ctype)
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def avain_ok(self):
        return self.headers.get("Authorization", "") == f"Bearer {TOKEN}"

    def do_POST(self):
        u = urllib.parse.urlparse(self.path)
        n = int(self.headers.get("Content-Length") or 0)
        b = json.loads(self.rfile.read(n) or b"{}")
        if u.path == "/_test/romm":
            with LOCK:
                if b.get("reset"):
                    S.update({"delay": 0.0, "fail": False, "log": []})
                if "delay" in b:
                    S["delay"] = float(b["delay"])
                if "fail" in b:
                    S["fail"] = bool(b["fail"])
                # 1.3: uusi peli ({"lisaa": [id, nimi, alusta, päivä, suosikki, ikärajat]}).
                if b.get("lisaa"):
                    PELIT.append(tuple(b["lisaa"]))
            return self.send(200, {k: v for k, v in S.items() if k != "log"})
        return self.send(404, {})

    def do_GET(self):
        u = urllib.parse.urlparse(self.path)
        q = dict(urllib.parse.parse_qsl(u.query))
        if u.path == "/_test/romm/log":
            return self.send(200, {"log": S["log"]})
        with LOCK:
            S["log"].append({"p": u.path, "q": sorted(q.items()), "avain": self.avain_ok()})
        if u.path == "/api/heartbeat":
            return self.send(200, {"SYSTEM": {"VERSION": "5.4.1"}})
        if S["delay"]:
            time.sleep(S["delay"])
        if S["fail"]:
            return self.send(503, {"detail": "huolto"})
        if not self.avain_ok():
            return self.send(401, {"detail": "Not authenticated"})
        if u.path == "/api/roms":
            lista = [rom(p) for p in PELIT]
            if q.get("favorite") == "true":
                lista = [r for r in lista if r["_suosikki"]]
            if q.get("order_by") == "created_at":
                lista.sort(key=lambda r: r["created_at"], reverse=q.get("order_dir") == "desc")
            elif q.get("order_by") == "name":
                lista.sort(key=lambda r: r["name"].lower(), reverse=q.get("order_dir") == "desc")
            lim = int(q.get("limit") or 50)
            for r in lista:
                r.pop("_suosikki", None)
            return self.send(200, {"items": lista[:lim], "total": len(lista), "limit": lim, "offset": 0})
        if u.path.startswith("/assets/romm/resources/roms/"):
            # Ydin poistaa ?ts=-osan (pelkkä välimuistinestäjä): kysely täällä = virhe ytimessä.
            if u.query:
                return self.send(404, {"detail": "kysely kansikuvapolussa"})
            return self.send(200, raw=PNG, ctype="image/png")
        return self.send(404, {"detail": "Not Found"})


if __name__ == "__main__":
    ThreadingHTTPServer(("127.0.0.1", PORT), H).serve_forever()
