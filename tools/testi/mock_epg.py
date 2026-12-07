#!/usr/bin/env python3
"""Testi-media-epg (beta.35, omien kanavien opas): jäljittelee media-epg-konttia, portti 9800.

Lukee ytimen kirjoittaman channels.xml:n (TESTI_EPG_KANAVAT, oletus /tmp/media-testi/epg/channels.xml)
ja rakentaa siitä guide.xml:n jokaisella pyynnöllä, kuten kääre hakisi oppaan:

  site nhl.com         ohjelmat tunnin välein, 2 h taaksepäin – 30 h eteenpäin, luokka Sports, ajat -0500
  site tyhja.example   ei ohjelmia
  muut sivustot        ohjelmat puolen tunnin välein, luokka ei, kuvaus = otsikko + " kuvaus"
  tuntematon avain     (ei channels.xml:ssä) ei koskaan oppaaseen

  GET  /guide.xml      opas (ETag sisällöstä; If-None-Match → 304)
  GET  /tila.json      {"tulos":"ok", ...}
  GET  /_test/state    {"haut": n, "kanavat": [...viimeksi luetut avaimet]}
  POST /_test/reset
"""
import hashlib
import json
import os
import re
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

PORT = 9800
KANAVAT = os.environ.get("TESTI_EPG_KANAVAT", "/tmp/media-testi/epg/channels.xml")
TILA = {"haut": 0, "kanavat": []}
LUKKO = threading.Lock()
RIVI = re.compile(r'<channel\s+site="([^"]*)"\s+lang="([^"]*)"\s+xmltv_id="([^"]*)"\s+site_id="([^"]*)">([^<]*)</channel>')


def lue_kanavat():
    try:
        with open(KANAVAT, encoding="utf-8") as f:
            return RIVI.findall(f.read())
    except OSError:
        return []


def xmltv(t, siirto="+0000"):
    tz = int(siirto[1:3]) * 3600 + int(siirto[3:5]) * 60
    if siirto[0] == "-":
        tz = -tz
    return time.strftime("%Y%m%d%H%M%S", time.gmtime(t + tz)) + " " + siirto


def opas():
    kanavat = lue_kanavat()
    nyt = int(time.time())
    rivit = ['<?xml version="1.0" encoding="UTF-8"?>', '<tv generator-info-name="testi-epg">']
    for site, lang, avain, site_id, nimi in kanavat:
        rivit.append(f'  <channel id="{avain}"><display-name>{nimi}</display-name></channel>')
    for site, lang, avain, site_id, nimi in kanavat:
        if site == "tyhja.example":
            continue
        if site == "nhl.com":
            askel, siirto, luokka = 3600, "-0500", "Sports"
        else:
            askel, siirto, luokka = 1800, "+0000", None
        alku = nyt - (nyt % askel) - 2 * 3600
        n = 0
        if site_id == "kotikokki":
            # 1.12.0: sarja. Joka toinen lähetys on Kotikokki, jaksoja kolme (A, B, C) kiertäen = uusintoja;
            # välissä vaihtuvanimisiä ohjelmia.
            while alku < nyt + 30 * 3600:
                n += 1
                if n % 2:
                    jakso = "ABC"[(n // 2) % 3]
                    rivit.append(f'  <programme start="{xmltv(alku)}" stop="{xmltv(alku + askel)}" channel="{avain}">')
                    rivit.append(f'    <title lang="{lang}">Kotikokki</title>')
                    rivit.append(f'    <desc lang="{lang}">Jakso {jakso}: kotikokki valmistaa ruokaa koko perheelle {jakso * 3}.</desc>')
                else:
                    rivit.append(f'  <programme start="{xmltv(alku)}" stop="{xmltv(alku + askel)}" channel="{avain}">')
                    rivit.append(f'    <title lang="{lang}">Välissä {n}</title>')
                rivit.append("  </programme>")
                alku += askel
            continue
        while alku < nyt + 30 * 3600:
            n += 1
            rivit.append(f'  <programme start="{xmltv(alku, siirto)}" stop="{xmltv(alku + askel, siirto)}" channel="{avain}">')
            rivit.append(f'    <title lang="{lang}">{nimi} ohjelma {n}</title>')
            if luokka:
                rivit.append(f'    <desc lang="{lang}">Kuvaus &amp; lisätiedot {n}</desc><category lang="{lang}">{luokka}</category>')
            else:
                rivit.append(f'    <desc lang="{lang}">{nimi} ohjelma {n} kuvaus</desc>')
            rivit.append("  </programme>")
            alku += askel
    rivit.append("</tv>")
    with LUKKO:
        TILA["haut"] += 1
        TILA["kanavat"] = [k[2] for k in kanavat]
    return ("\n".join(rivit) + "\n").encode("utf-8")


class H(BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def _send(self, code, body, ctype="application/json", extra=None):
        self.send_response(code)
        self.send_header("Content-Type", ctype)
        self.send_header("Content-Length", str(len(body)))
        for k, v in (extra or {}).items():
            self.send_header(k, v)
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        if self.path == "/guide.xml":
            body = opas()
            etag = '"' + hashlib.sha1(body).hexdigest() + '"'
            if self.headers.get("If-None-Match") == etag:
                self.send_response(304)
                self.send_header("ETag", etag)
                self.end_headers()
                return
            self._send(200, body, "application/xml", {"ETag": etag})
        elif self.path == "/tila.json":
            self._send(200, json.dumps({"tulos": "ok", "haettu": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()), "kanavia": len(lue_kanavat())}).encode())
        elif self.path == "/_test/state":
            with LUKKO:
                self._send(200, json.dumps(TILA).encode())
        else:
            self._send(404, b"{}")

    def do_POST(self):
        if self.path == "/_test/reset":
            with LUKKO:
                TILA["haut"] = 0
                TILA["kanavat"] = []
            self._send(200, b"{}")
        else:
            self._send(404, b"{}")


if __name__ == "__main__":
    ThreadingHTTPServer(("127.0.0.1", PORT), H).serve_forever()
