#!/usr/bin/env python3
"""Koeajon kuuntelija (ajetaan lähiverkon koneella television kanssa samassa lähiverkossa): ottaa vastaan koepaketin
raportit ja kirjoittaa ne riveittäin tiedostoon. Ei tallenna tunnisteita: sovellus ei lähetä niitä.
Käyttö: python3 koekuuntelija.py 8765 /tmp/media_tv_koe.jsonl"""
import http.server, sys, time
PORTTI = int(sys.argv[1]) if len(sys.argv) > 1 else 8765
ULOS = sys.argv[2] if len(sys.argv) > 2 else '/tmp/media_tv_koe.jsonl'
class K(http.server.BaseHTTPRequestHandler):
    def log_message(self, *a): pass
    def cors(self):
        self.send_header('Access-Control-Allow-Origin', '*'); self.send_header('Access-Control-Allow-Headers', 'content-type')
    def do_OPTIONS(self):
        self.send_response(204); self.cors(); self.end_headers()
    def do_POST(self):
        n = min(int(self.headers.get('Content-Length') or 0), 65536)
        rivi = self.rfile.read(n).decode('utf-8', 'replace').replace('\n', ' ')
        with open(ULOS, 'a') as f: f.write('%d %s %s\n' % (time.time(), self.client_address[0], rivi))
        self.send_response(204); self.cors(); self.end_headers()
http.server.ThreadingHTTPServer(('0.0.0.0', PORTTI), K).serve_forever()
