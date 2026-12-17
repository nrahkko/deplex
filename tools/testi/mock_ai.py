#!/usr/bin/env python3
"""Testi-mallipalvelin (0.38.0): OpenAI-yhteensopiva /v1/embeddings ja /health, portti 9990.

Upotus on merkkikolmikoiden tiiviste (512 ulottuvuutta) sekä pieni synonyymilista, joten "revontulet" löytää
"Revontulten yö" -elokuvan ja "pohjoisen taivaan valot" myös. Ei oikeaa mallia: vain ytimen logiikan testaukseen.
/_test/tila: kutsujen määrä ja viimeisimmät tekstit; /_test/alas ja /_test/ylos: palvelin "kaatuu" ja palaa.

0.39.0: /v1/chat/completions (kielimalli). Vinkkipyyntöön (järjestelmäviestissä "picks") vastaa kahdella ensimmäisellä
ehdokkaalla k1 ja k2 koodiaidan sisällä, muuten "Testivastaus: <nimikkeen ensimmäinen rivi>". /_test/chat näyttää
viimeisimmän pyynnön (viestit ja Authorization-otsakkeen olemassaolon); /_test/chat-virhe?koodi=401 saa seuraavat
vastaukset epäonnistumaan, /_test/chat-ok palauttaa normaalin toiminnan.
"""
import hashlib
import json
import math
import re
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

DIM = 512
SYNONYYMIT = {
    "pohjoisen": "revontuli", "taivaan": "revontuli", "valot": "revontuli",
    "robotti": "kone", "avaruus": "tähti", "lapsille": "perhe", "piirretty": "animaatio",
}
S = {"kutsuja": 0, "tekstit": [], "alhaalla": False, "chat": None, "chatKutsuja": 0, "chatVirhe": 0}


def upota(t):
    v = [0.0] * DIM
    sanat = re.findall(r"\w+", t.lower())
    sanat += [SYNONYYMIT[s] for s in sanat if s in SYNONYYMIT]
    for s in sanat:
        s = f"#{s[:8]}#"
        for i in range(len(s) - 2):
            h = int(hashlib.md5(s[i:i + 3].encode()).hexdigest(), 16)
            v[h % DIM] += 1.0
    n = math.sqrt(sum(x * x for x in v)) or 1.0
    return [x / n for x in v]


class H(BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def laheta(self, koodi, data):
        b = json.dumps(data).encode()
        self.send_response(koodi)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(b)))
        self.end_headers()
        self.wfile.write(b)

    def do_GET(self):
        if self.path == "/health":
            return self.laheta(503 if S["alhaalla"] else 200, {"status": "ok"})
        if self.path == "/_test/tila":
            return self.laheta(200, {k: v for k, v in S.items() if k != "chat"})
        if self.path == "/_test/chat":
            return self.laheta(200, S["chat"] or {})
        if self.path.startswith("/_test/chat-virhe"):
            S["chatVirhe"] = int(self.path.rsplit("=", 1)[-1]) if "=" in self.path else 500
            return self.laheta(200, {})
        if self.path == "/_test/chat-ok":
            S["chatVirhe"] = 0
            return self.laheta(200, {})
        for p, arvo in (("/_test/alas", True), ("/_test/ylos", False)):
            if self.path == p:
                S["alhaalla"] = arvo
                return self.laheta(200, {})
        self.laheta(404, {})

    def chat(self, d):
        S["chatKutsuja"] += 1
        S["chat"] = {"messages": d.get("messages"), "model": d.get("model"), "auth": bool(self.headers.get("Authorization")),
                     "kentat": sorted(k for k in d if k not in ("messages", "model"))}
        if S["chatVirhe"]:
            return self.laheta(S["chatVirhe"], {"error": "testi"})
        # 0.40.2: OpenAI:n ajatteleva malli hylkää max_tokensin ja lämpötilan kuten api.openai.com.
        if d.get("model") == "o-malli" and ("max_tokens" in d or "temperature" in d):
            return self.laheta(400, {"error": {"message": "Unsupported parameter: 'max_tokens' is not supported with this model. Use 'max_completion_tokens' instead.",
                                               "type": "invalid_request_error", "param": "max_tokens", "code": "unsupported_parameter"}})
        viestit = d.get("messages") or []
        jarj = next((m["content"] for m in viestit if m.get("role") == "system"), "")
        kayt = next((m["content"] for m in reversed(viestit) if m.get("role") == "user"), "")
        if "picks" in jarj:
            vastaus = 'Tässä:\n```json\n{"picks":[{"k":"k1","reason":"Testiperuste yksi"},{"k":"k2","reason":"Testiperuste kaksi"},{"k":"k999","reason":"keksitty"}]}\n```'
        elif kayt.startswith("Reply with the single word"):
            vastaus = "ok"
        else:
            vastaus = "Testivastaus: " + kayt.split("\n", 1)[0]
        loppu = "stop"
        # 0.40.2: ajatteleva malli (Qwen3/R1 Ollamassa): ajattelu <think>-lohkona; liian pieni raja loppuu kesken ajattelun.
        if d.get("model") == "ajattelija":
            raja = d.get("max_tokens") or d.get("max_completion_tokens") or 0
            vastaus, loppu = (f"<think>Pohdin tätä pitkään.</think>\n\n{vastaus}", "stop") if raja >= 300 else ("<think>Pohdin tätä", "length")
        self.laheta(200, {"object": "chat.completion", "model": d.get("model"),
                          "choices": [{"index": 0, "message": {"role": "assistant", "content": vastaus}, "finish_reason": loppu}]})

    def do_POST(self):
        if self.path == "/v1/chat/completions":
            n = int(self.headers.get("Content-Length") or 0)
            return self.chat(json.loads(self.rfile.read(n) or b"{}"))
        if self.path != "/v1/embeddings" or S["alhaalla"]:
            return self.laheta(503 if S["alhaalla"] else 404, {})
        n = int(self.headers.get("Content-Length") or 0)
        d = json.loads(self.rfile.read(n) or b"{}")
        syote = d.get("input")
        tekstit = [syote] if isinstance(syote, str) else list(syote or [])
        S["kutsuja"] += 1
        S["tekstit"] = (S["tekstit"] + tekstit)[-50:]
        self.laheta(200, {"object": "list", "model": d.get("model"),
                          "data": [{"object": "embedding", "index": i, "embedding": upota(t)} for i, t in enumerate(tekstit)]})


if __name__ == "__main__":
    ThreadingHTTPServer(("127.0.0.1", 9990), H).serve_forever()
