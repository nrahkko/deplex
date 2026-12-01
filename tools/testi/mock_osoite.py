#!/usr/bin/env python3
"""Testin osoitepalvelu (beta.26): sama allekirjoitus kuin tuotannon deploy/osoite/osoite.py.

Portti 9600. GET /v1/osoite palauttaa tunnisteen osoitteelle X-Real-Ip-otsakkeesta, tai jos sitä
ei ole (ydin hakee kodin osoitetta suoraan), "kodin julkiselle osoitteelle" (oletus 203.0.113.10).
POST /_test/koti {"osoite": "...", "alhaalla": false} vaihtaa kodin osoitteen tai kaataa palvelun.
Avain: $LOKI/osoite_avain (kaynnista.sh luo).
"""
import importlib.util
import json
import os
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

HERE = os.path.dirname(os.path.abspath(__file__))
spec = importlib.util.spec_from_file_location("osoite", os.path.join(HERE, "..", "..", "deploy", "osoite", "osoite.py"))
osoite = importlib.util.module_from_spec(spec)
spec.loader.exec_module(osoite)

AVAIN = osoite.lue_avain(os.path.join(os.environ.get("LOKI", "/tmp/media-testi"), "osoite_avain"))
TILA = {"koti": "203.0.113.10", "alhaalla": False, "haut": 0}


class K(BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def send(self, st, body):
        data = json.dumps(body).encode()
        self.send_response(st)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.send_header("Access-Control-Allow-Origin", "http://localhost:8080")
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self):  # noqa: N802
        if self.path.startswith("/_test/tila"):
            return self.send(200, TILA)
        if not self.path.startswith("/v1/osoite"):
            return self.send(404, {})
        if TILA["alhaalla"]:
            return self.send(503, {"error": "alhaalla"})
        TILA["haut"] += 1
        ip = self.headers.get("X-Real-Ip") or TILA["koti"]
        aika = int(time.time())
        self.send(200, {"osoite": ip, "aika": aika, "tunniste": osoite.tunniste(AVAIN, ip, aika)})

    def do_OPTIONS(self):  # noqa: N802
        # Testiselaimet lisäävät X-Real-Ip-otsakkeen kaikkiin pyyntöihin, jolloin selain tekee esikyselyn.
        # Oikea selain ei lisää otsakkeita (yksinkertainen GET, ei esikyselyä); tuotannon osoite.py: 405.
        self.send_response(204)
        self.send_header("Access-Control-Allow-Origin", "http://localhost:8080")
        self.send_header("Access-Control-Allow-Headers", "*")
        self.send_header("Access-Control-Allow-Methods", "GET")
        self.end_headers()

    def do_POST(self):  # noqa: N802
        n = int(self.headers.get("Content-Length") or 0)
        b = json.loads(self.rfile.read(n) or b"{}")
        if "osoite" in b:
            TILA["koti"] = b["osoite"]
        if "alhaalla" in b:
            TILA["alhaalla"] = bool(b["alhaalla"])
        self.send(200, TILA)


ThreadingHTTPServer(("127.0.0.1", 9600), K).serve_forever()
