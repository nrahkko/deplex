#!/usr/bin/env python3
"""Testi-IPTV (beta.27, omat kanavat): M3U-listat ja HLS-lähetykset, portti 9700, nimi `localhost`.

  GET  /lista.m3u          viisi kelvollista kanavaa + kolme ohitettavaa (paljas IP, VLC-asetus, kodin
                           verkkotunnus). Versio 2 (/_test/versio): Uutisten osoite vaihtuu, Urheilu poistuu.
  GET  /ohjaa_lista.m3u    302 → http://10.0.0.1/lista.m3u (uudelleenohjaus sisäverkkoon)
  GET  /ohjaa_sama.m3u     302 → /lista.m3u (sama palvelin: sallittu)
  GET  /iso.m3u            yli 5 Mt
  GET  /sivu.html          HTML, ei M3U
  GET  /tyhja.m3u          vain kelvottomia rivejä
  GET  /hls/uutiset/...    master → v1/index.m3u8 → v1/seg0.ts (MPEG-TS-alku 0x47)
  GET  /hls/uutiset2/...   sama sisältö toisessa hakemistossa (versio 2)
  GET  /hls/urheilu/...    suoraan palojen soittolista
  GET  /hls/ohjaa/master.m3u8   302 → /hls/uutiset/master.m3u8 (läpivienti ei tue)
  GET  /hls/salattu/...    SAMPLE-AES (DRM; beta.34: AES-128 avoimella avaimella kulkee läpi)
  GET  /hls/muualla/...    palat toisella palvelimella (beta.34: cdn.testi, /etc/hosts → 127.0.0.1)
  GET  /lista_pluto.m3u    (beta.34) Pluto-tyyppinen kanava: /hls/pluto/kanava.m3u8 302 → ohjaus.testi
                           (master, ~2 400 merkin kysely) → suhteellinen laatu → palat siloh.testi, mainoskatkon
                           pala mainos.testi; lisäksi palat sisäverkon nimellä (sisainen.testi)
  GET  /_test/pluto_mainos  {"paalla": true|false} mainoskatko laadun soittolistaan
  GET  /_test/state        pyynnöt
  POST /_test/reset | /_test/versio {"versio": 2}
"""
import json
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

PORT = 9700
B = f"http://localhost:{PORT}"
TILA = {"versio": 1, "pyynnot": []}
LUKKO = threading.Lock()
PALA = bytes([0x47, 0x40, 0x00, 0x10]) + bytes(184) * 1 + bytes([0x47]) + bytes(187) * 10


def lista():
    uutiset = f"{B}/hls/uutiset/master.m3u8" if TILA["versio"] == 1 else f"{B}/hls/uutiset2/master.m3u8"
    rivit = [
        '#EXTM3U url-tvg="https://epg.example.invalid/x.xml"',
        '#EXTINF:-1 tvg-id="Uutiset.fi" group-title="Uutiset",Testi Uutiset', uutiset,
    ]
    if TILA["versio"] == 1:
        rivit += ['#EXTINF:-1 group-title="Urheilu",Testi Urheilu', f"{B}/hls/urheilu/index.m3u8"]
    rivit += [
        '#EXTINF:-1 group-title="Muut",Ohjaava', f"{B}/hls/ohjaa/master.m3u8",
        '#EXTINF:-1 group-title="Muut",Salattu', f"{B}/hls/salattu/index.m3u8",
        '#EXTINF:-1 group-title="Muut",Muualla', f"{B}/hls/muualla/index.m3u8",
        '#EXTINF:-1,Paljas', "http://10.0.0.1/live/1.m3u8",
        '#EXTINF:-1,VLC', '#EXTVLCOPT:http-user-agent=Mozilla', f"{B}/hls/vlc/index.m3u8",
        '#EXTINF:-1,Kotipalvelu', "https://media.example.test/live/x.m3u8",
    ]
    if TILA["versio"] == 2:
        rivit += ['#EXTINF:-1 group-title="Urheilu",Uusi kanava', f"{B}/hls/uusi/index.m3u8"]
    return "\n".join(rivit) + "\n"


PLUTO_Q = "sid=" + "a1b2-c3_d4." * 200 + "&deviceId=1"
PLUTO_BASE = f"http://ohjaus.testi:{PORT}/v2/stitch/hls/channel/5ddbf866/"


def pluto_media():
    rivit = ["#EXTM3U", "#EXT-X-VERSION:3", "#EXT-X-TARGETDURATION:6", "#EXT-X-MEDIA-SEQUENCE:7",
             f'#EXT-X-KEY:METHOD=AES-128,URI="http://siloh.testi:{PORT}/lilo/production/x/key_1.key",IV=0x00000000000000000000000000000001',
             "#EXTINF:6.0,", f"http://siloh.testi:{PORT}/lilo/production/x/1/2/3/4/5/seg_00001-abc.ts"]
    if TILA.get("mainos"):
        rivit += ["#EXT-X-DISCONTINUITY", "#EXTINF:6.0,", f"http://mainos.testi:{PORT}/ad/v1/jit/rev(1)/p(%2Fx%2Fy)/seg_1.ts"]
    return "\n".join(rivit) + "\n"


MASTER = "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=2000000,RESOLUTION=1280x720,CODECS=\"avc1.64001f,mp4a.40.2\"\nv1/index.m3u8\n"
MEDIA = "#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-TARGETDURATION:6\n#EXT-X-MEDIA-SEQUENCE:100\n#EXTINF:6.0,\nseg0.ts\n#EXTINF:6.0,\nseg1.ts\n"


class H(BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def send(self, code, body=b"", ctype="text/plain", headers=None):
        if isinstance(body, str):
            body = body.encode()
        self.send_response(code)
        self.send_header("Content-Type", ctype)
        self.send_header("Content-Length", str(len(body)))
        for k, v in (headers or {}).items():
            self.send_header(k, v)
        self.end_headers()
        if self.command != "HEAD":
            self.wfile.write(body)

    def do_HEAD(self):
        self.do_GET()

    def do_GET(self):
        p = self.path
        with LUKKO:
            if not p.startswith("/_test"):
                TILA["pyynnot"].append(p)
        if p == "/_test/state":
            return self.send(200, json.dumps(TILA), "application/json")
        if p == "/lista.m3u":
            return self.send(200, lista(), "audio/x-mpegurl")
        if p == "/ohjaa_lista.m3u":
            return self.send(302, headers={"Location": "http://10.0.0.1/lista.m3u"})
        if p == "/ohjaa_sama.m3u":
            return self.send(302, headers={"Location": "/lista.m3u"})
        if p == "/iso.m3u":
            return self.send(200, "#EXTM3U\n" + ("#" * 1023 + "\n") * (6 * 1024), "audio/x-mpegurl")
        if p == "/sivu.html":
            return self.send(200, "<html><body>ei lista</body></html>", "text/html")
        if p == "/tyhja.m3u":
            return self.send(200, "#EXTM3U\n#EXTINF:-1,X\nhttp://10.0.0.1/a.m3u8\n#EXTINF:-1,Y\nrtmp://x.example/live\n", "audio/x-mpegurl")
        for kanava in ("uutiset", "uutiset2"):
            if p == f"/hls/{kanava}/master.m3u8":
                return self.send(200, MASTER, "application/vnd.apple.mpegurl")
            if p == f"/hls/{kanava}/v1/index.m3u8":
                return self.send(200, MEDIA, "application/vnd.apple.mpegurl")
            if p.startswith(f"/hls/{kanava}/v1/seg"):
                return self.send(200, PALA, "video/mp2t")
        if p == "/hls/urheilu/index.m3u8":
            return self.send(200, MEDIA, "application/vnd.apple.mpegurl")
        if p.startswith("/hls/urheilu/seg"):
            return self.send(200, PALA, "video/mp2t")
        if p == "/hls/ohjaa/master.m3u8":
            return self.send(302, headers={"Location": f"{B}/hls/uutiset/master.m3u8"})
        if p == "/hls/salattu/index.m3u8":
            return self.send(200, MEDIA.replace("#EXTINF:6.0,\nseg0", '#EXT-X-KEY:METHOD=SAMPLE-AES,URI="skd://avain"\n#EXTINF:6.0,\nseg0', 1),
                             "application/vnd.apple.mpegurl")
        if p == "/hls/muualla/index.m3u8":
            return self.send(200, MEDIA.replace("seg0.ts", f"http://cdn.testi:{PORT}/cdn/seg0.ts"), "application/vnd.apple.mpegurl")
        if p == "/lilo/production/x/key_1.key":
            return self.send(200, bytes(range(16)), "application/octet-stream")
        if p.startswith("/cdn/seg") or p.startswith("/lilo/production/") or p.startswith("/ad/"):
            return self.send(200, PALA, "video/mp2t")
        if p == "/lista_pluto.m3u":
            return self.send(200, "#EXTM3U\n#EXTINF:-1 group-title=\"Pluto\",Pluto Testi\n"
                             f"{B}/hls/pluto/kanava.m3u8\n#EXTINF:-1,Sisäverkko\n{B}/hls/sisaan/index.m3u8\n"
                             f"#EXTINF:-1,HTML-pala\n{B}/hls/html/index.m3u8\n", "audio/x-mpegurl")
        if p == "/hls/pluto/kanava.m3u8":
            return self.send(302, headers={"Location": PLUTO_BASE + "master.m3u8?" + PLUTO_Q})
        if p.startswith("/v2/stitch/hls/channel/5ddbf866/master.m3u8"):
            return self.send(200, "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=2000000,RESOLUTION=1280x720\nplaylist.m3u8?" + PLUTO_Q + "\n",
                             "application/x-mpegURL")
        if p.startswith("/v2/stitch/hls/channel/5ddbf866/playlist.m3u8"):
            return self.send(200, pluto_media(), "application/x-mpegURL")
        if p == "/hls/sisaan/index.m3u8":
            return self.send(200, MEDIA.replace("seg0.ts", f"http://sisainen.testi:{PORT}/cdn/seg0.ts"), "application/vnd.apple.mpegurl")
        if p == "/hls/html/index.m3u8":
            return self.send(200, MEDIA.replace("seg0.ts", "seg0.ts"), "application/vnd.apple.mpegurl")
        if p.startswith("/hls/html/seg"):
            return self.send(200, "<script>alert(1)</script>", "text/html")
        return self.send(404, "ei löydy")

    def do_POST(self):
        n = int(self.headers.get("Content-Length") or 0)
        body = json.loads(self.rfile.read(n) or b"{}")
        if self.path == "/_test/reset":
            with LUKKO:
                TILA.update({"versio": 1, "pyynnot": [], "mainos": False})
            return self.send(200, "{}", "application/json")
        if self.path == "/_test/pluto_mainos":
            with LUKKO:
                TILA["mainos"] = bool(body.get("paalla"))
            return self.send(200, json.dumps({"ok": True}), "application/json")
        if self.path == "/_test/versio":
            with LUKKO:
                TILA["versio"] = int(body.get("versio", 1))
            return self.send(200, "{}", "application/json")
        return self.send(404)


if __name__ == "__main__":
    ThreadingHTTPServer(("127.0.0.1", PORT), H).serve_forever()
