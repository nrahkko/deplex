#!/usr/bin/env python3
"""Sopimustestin lähde (1.9): podcast-syöte, jaksot, kansikuva ja suora lähetys oikealle Radiopajalle.

Portti 9972, vain kehitys. Radiopaja saa käyttää osoitetta 127.0.0.1 vain, kun sen asetus allowed_hosts sallii sen.
  GET /syote.xml       RSS (iTunes): kaksi jaksoa, kansikuva
  GET /jakso1.mp3, /jakso2.mp3  audio/mpeg (64 kt, Range)
  GET /kansi.png       image/png
  GET /suora.mp3       audio/mpeg, virtaa n. 6 s
"""
import re
import struct
import time
import zlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

AANI = bytes((i * 7) % 256 for i in range(65536))


def png():
    def chunk(t, d):
        return struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d) & 0xFFFFFFFF)
    raw = b"".join(b"\x00" + b"\xd0\x90\x30" * 4 for _ in range(4))
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", 4, 4, 8, 2, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b"")


KANSI = png()
SYOTE = """<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0" xmlns:itunes="http://www.itunes.com/dtds/podcast-1.0.dtd">
<channel>
<title>Sopimuspodcast</title><itunes:author>Testaaja</itunes:author><description>Testisyöte</description>
<itunes:image href="http://127.0.0.1:9972/kansi.png"/>
<item><title>Toinen jakso</title><guid>s-2</guid><pubDate>Sat, 05 Dec 2026 10:00:00 +0200</pubDate><itunes:duration>00:30:00</itunes:duration>
<enclosure url="http://127.0.0.1:9972/jakso2.mp3" type="audio/mpeg" length="65536"/></item>
<item><title>Ensimmäinen jakso</title><guid>s-1</guid><pubDate>Fri, 04 Dec 2026 10:00:00 +0200</pubDate><itunes:duration>1200</itunes:duration>
<enclosure url="http://127.0.0.1:9972/jakso1.mp3" type="audio/mpeg" length="65536"/></item>
</channel></rss>""".encode()


class H(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *a):  # noqa: D102
        pass

    def body(self, code, ctype, data, extra=None):
        self.send_response(code)
        self.send_header("Content-Type", ctype)
        self.send_header("Content-Length", str(len(data)))
        for k, v in (extra or {}).items():
            self.send_header(k, v)
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self):  # noqa: N802
        if self.path == "/syote.xml":
            return self.body(200, "application/rss+xml", SYOTE)
        if self.path == "/kansi.png":
            return self.body(200, "image/png", KANSI)
        if re.fullmatch(r"/jakso[12]\.mp3", self.path):
            return self.body(200, "audio/mpeg", AANI, {"Accept-Ranges": "bytes"})
        if self.path.startswith("/suora.mp3"):
            self.send_response(200)
            self.send_header("Content-Type", "audio/mpeg")
            self.send_header("Transfer-Encoding", "chunked")
            self.end_headers()
            try:
                for _ in range(30):
                    c = AANI[:8192]
                    self.wfile.write(b"%x\r\n" % len(c) + c + b"\r\n")
                    self.wfile.flush()
                    time.sleep(0.2)
                self.wfile.write(b"0\r\n\r\n")
            except OSError:
                pass
            return None
        return self.body(404, "text/plain", b"ei")


if __name__ == "__main__":
    ThreadingHTTPServer(("127.0.0.1", 9972), H).serve_forever()
