#!/usr/bin/env python3
"""Kevyen TV-käyttöliittymän testipalvelin: tarjoaa tizen/-kansion ja välittää /api, /img ja /stream testiytimelle.
Korvaa js/koe.js:n niin, että sovellus puhuu samalle alkuperälle (MEDIA_BASE = '')."""
import http.server, sys, os, re, urllib.request, urllib.error
JUURI = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..')
YDIN = os.environ.get('YDIN', 'http://127.0.0.1:8080')
KOE = b"window.MEDIA_BASE='';window.MEDIA_KOE='/_koe';"
# 0.25.0: yleisen paketin jäljitelmä (osoite kysytään). POST /_koe/kysy?tila=pois|http|https
KYSY = {'pois': KOE, 'http': b"window.MEDIA_KYSY=true;window.MEDIA_KOE_HTTP=true;", 'https': b"window.MEDIA_KYSY=true;"}
TILA_KYSY = {'t': 'pois'}
LOKI = []
TILA = {'kevyt': 'ok'}
class K(http.server.SimpleHTTPRequestHandler):
    def __init__(self, *a, **k): super().__init__(*a, directory=JUURI, **k)
    def log_message(self, *a): pass
    def valita(self):
        n = int(self.headers.get('Content-Length') or 0)
        runko = self.rfile.read(n) if n else None
        if self.path.startswith('/_koe/kysy'):
            TILA_KYSY['t'] = self.path.split('tila=')[1]; self.send_response(204); self.end_headers(); return
        if self.path.startswith('/_koe/kevyt'):
            TILA['kevyt'] = self.path.split('tila=')[1]; self.send_response(204); self.end_headers(); return
        if self.path == '/_koe':
            LOKI.append(runko.decode()); self.send_response(204); self.end_headers(); return
        if self.path == '/_koe/loki':
            b = ('[' + ','.join(LOKI) + ']').encode()
            self.send_response(200); self.send_header('Content-Length', str(len(b))); self.end_headers(); self.wfile.write(b); return
        # Etätoiston tunniste mukaan; KEVYT_IP = television osoite ytimen näkökulmasta (välityspalvelimen X-Real-Ip).
        h = {k: v for k, v in self.headers.items() if k.lower() in ('authorization', 'content-type', 'accept', 'range', 'x-media-etatoisto')}
        if os.environ.get('KEVYT_IP'): h['X-Real-Ip'] = os.environ['KEVYT_IP']
        try:
            r = urllib.request.urlopen(urllib.request.Request(YDIN + self.path, data=runko, method=self.command, headers=h), timeout=60)
        except urllib.error.HTTPError as e:
            r = e
        b = r.read()
        self.send_response(r.status if hasattr(r, 'status') else r.code)
        for k in ('Content-Type', 'Content-Range', 'Accept-Ranges'):
            if r.headers.get(k): self.send_header(k, r.headers[k])
        self.send_header('Content-Length', str(len(b))); self.end_headers(); self.wfile.write(b)
    def kevyt(self):
        """Median palvelimen /kevyt/-jakelun jäljitelmä. Tila vaihdetaan: POST /_koe/kevyt?tila=ok|poissa|html|rikki|uusi"""
        nimi = self.path.split('?')[0].rsplit('/', 1)[1]
        if TILA['kevyt'] == 'poissa':
            self.send_response(503); self.send_header('Content-Length', '0'); self.end_headers(); return
        polku = os.path.join(JUURI, 'js' if nimi.endswith('.js') else 'css', nimi)
        b = open(polku, 'rb').read()
        tyyppi = 'application/javascript' if nimi.endswith('.js') else 'text/css'
        if TILA['kevyt'] == 'html':
            b, tyyppi = b'<!doctype html><html><body>Median verkkosivu</body></html>' * 50, 'text/html'
        elif nimi.endswith('.js') and TILA['kevyt'] == 'rikki':
            b = b.replace(b"var VERSIO = '", b"eiOleOlemassa(); var VERSIO = '")
        elif nimi.endswith('.js') and TILA['kevyt'] == 'uusi':
            b = re.sub(rb"var VERSIO = '[0-9.]+'", b"var VERSIO = '9.9.9'", b)
        self.send_response(200); self.send_header('Content-Type', tyyppi); self.send_header('Content-Length', str(len(b))); self.end_headers(); self.wfile.write(b)
    def do_GET(self):
        if self.path.startswith('/kevyt/'): return self.kevyt()
        if self.path == '/js/koe.js':
            b = KYSY[TILA_KYSY['t']]
            self.send_response(200); self.send_header('Content-Type', 'application/javascript'); self.send_header('Content-Length', str(len(b))); self.end_headers(); self.wfile.write(b); return
        if self.path.startswith(('/api/', '/img/', '/stream/', '/_koe')): return self.valita()
        super().do_GET()
    do_POST = do_DELETE = do_PUT = valita  # PUT: arviot
http.server.ThreadingHTTPServer(('127.0.0.1', int(sys.argv[1]) if len(sys.argv) > 1 else 8790), K).serve_forever()
