#!/usr/bin/env python3
"""Testi-OIDC-palvelin, joka käyttäytyy Authentikin tavoin (vain paikalliseen testaukseen).

- per-provider issuer: http://127.0.0.1:9100/application/o/media/
- authorize kirjaa sisään automaattisesti testikäyttäjän (SSO-istunto)
- prompt=login + max_age=0 päivittää auth_time-väitteen
- token: client_secret_basic, PKCE S256, RS256-allekirjoitettu id_token (kid)
- /_test/user asettaa käyttäjän, /_test/backchannel lähettää logout_tokenin
"""
import base64
import hashlib
import json
import os
import secrets
import sys
import threading
import time
import urllib.parse
import urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

import jwt
from cryptography.hazmat.primitives.asymmetric import rsa

PORT = int(os.environ.get("OIDC_PORT", "9100"))
BASE = os.environ.get("OIDC_BASE", f"http://127.0.0.1:{PORT}").rstrip("/")
# Issuer: oletuksena Authentik-muoto (loppukauttaviiva). OIDC_ISSUER_STYLE=plain antaa
# Keycloak/Pocket ID -muodon ilman kauttaviivaa, jotta kummankin tuki voidaan testata.
ISSUER = f"{BASE}/application/o/media/" if os.environ.get("OIDC_ISSUER_STYLE", "authentik") == "authentik" else f"{BASE}/oidc"
BIND = os.environ.get("OIDC_BIND", "127.0.0.1")
CLIENT_ID = os.environ.get("OIDC_CLIENT_ID", "media-testi")
CLIENT_SECRET = os.environ.get("OIDC_CLIENT_SECRET", "testisalaisuus-testisalaisuus-1234")
REDIRECT = os.environ.get("OIDC_REDIRECT", "http://localhost:8080/auth/callback")
BACKCHANNEL = os.environ.get("OIDC_BACKCHANNEL", "http://localhost:8080/auth/backchannel-logout")

KEY = rsa.generate_private_key(public_exponent=65537, key_size=2048)
KID = "testiavain-1"
# Väärennöstesti: toinen avain samalla kid:llä. Luodaan kerran, ettei RSA-generointi venytä pyyntöä.
FORGE_KEY = rsa.generate_private_key(public_exponent=65537, key_size=2048)

STATE = {
    "user": {"sub": "testi-sub-aino", "name": "Aino Testi", "email": "aino@example.test", "groups": ["role-admin"]},
    "sso_auth_time": None,  # ensimmäinen kirjautuminen asettaa
    "sid": secrets.token_hex(16),
    "codes": {},
    "log": [],
}
LOCK = threading.Lock()


def b64u(n: int) -> str:
    raw = n.to_bytes((n.bit_length() + 7) // 8, "big")
    return base64.urlsafe_b64encode(raw).rstrip(b"=").decode()


def jwks():
    pub = KEY.public_key().public_numbers()
    return {"keys": [{"kty": "RSA", "kid": KID, "use": "sig", "alg": "RS256", "n": b64u(pub.n), "e": b64u(pub.e)}]}


def sign(claims):
    return jwt.encode(claims, KEY, algorithm="RS256", headers={"kid": KID})


class H(BaseHTTPRequestHandler):
    def log_message(self, fmt, *args):
        pass

    def send_json(self, obj, status=200):
        body = json.dumps(obj).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        u = urllib.parse.urlparse(self.path)
        q = dict(urllib.parse.parse_qsl(u.query))
        with LOCK:
            STATE["log"].append({"m": "GET", "p": u.path, "q": q})
        if u.path in ("/application/o/media/.well-known/openid-configuration", "/oidc/.well-known/openid-configuration"):
            return self.send_json({
                "issuer": ISSUER,
                "authorization_endpoint": f"{BASE}/application/o/authorize/",
                "token_endpoint": f"{BASE}/application/o/token/",
                "jwks_uri": f"{BASE}/application/o/media/jwks/",
                "end_session_endpoint": f"{BASE}/application/o/media/end-session/",
                "response_types_supported": ["code"],
                "id_token_signing_alg_values_supported": ["RS256"],
                **({"token_endpoint_auth_methods_supported": ["client_secret_post"]} if STATE.get("post_auth") else {}),
            })
        if u.path == "/application/o/media/jwks/":
            return self.send_json(jwks())
        if u.path == "/application/o/media/end-session/":
            body = "<!doctype html><meta charset=utf-8><title>Kirjauduttu ulos</title><p>Kirjauduttu ulos.</p>".encode()
            self.send_response(200)
            self.send_header("Content-Type", "text/html; charset=utf-8")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)
            return
        if u.path == "/application/o/authorize/":
            if q.get("client_id") != CLIENT_ID or q.get("redirect_uri") != REDIRECT:
                return self.send_json({"error": "invalid_client"}, 400)
            if q.get("code_challenge_method") != "S256" or not q.get("code_challenge"):
                return self.send_json({"error": "pkce_required"}, 400)
            if STATE.get("deny"):
                loc = f"{REDIRECT}?error=access_denied&state={urllib.parse.quote(q.get('state', ''))}"
                self.send_response(302)
                self.send_header("Location", loc)
                self.end_headers()
                return
            now = int(time.time())
            with LOCK:
                if STATE["sso_auth_time"] is None or q.get("prompt") == "login" or q.get("max_age") == "0":
                    STATE["sso_auth_time"] = now
                code = secrets.token_urlsafe(24)
                STATE["codes"][code] = {
                    "nonce": q.get("nonce"),
                    "challenge": q["code_challenge"],
                    "auth_time": STATE["sso_auth_time"],
                    "user": dict(STATE["user"]),
                    "redirect_uri": q["redirect_uri"],
                    "scope": q.get("scope", ""),
                }
            loc = f"{REDIRECT}?code={code}&state={urllib.parse.quote(q.get('state', ''))}"
            self.send_response(302)
            self.send_header("Location", loc)
            self.end_headers()
            return
        if u.path == "/application/o/media/end-session/":
            body = b"<html><body><h1>Uloskirjattu (testi-IdP)</h1></body></html>"
            with LOCK:
                STATE["sso_auth_time"] = None
            self.send_response(200)
            self.send_header("Content-Type", "text/html")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)
            return
        if u.path == "/_test/log":
            return self.send_json(STATE["log"][-200:])
        self.send_json({"error": "not_found"}, 404)

    def do_POST(self):
        u = urllib.parse.urlparse(self.path)
        length = int(self.headers.get("Content-Length") or 0)
        raw = self.rfile.read(length) if length else b""
        if u.path == "/application/o/token/":
            auth = self.headers.get("Authorization", "")
            ok_basic = False
            if auth.startswith("Basic "):
                cid, _, csec = base64.b64decode(auth[6:]).decode().partition(":")
                ok_basic = cid == CLIENT_ID and csec == CLIENT_SECRET
            form = dict(urllib.parse.parse_qsl(raw.decode()))
            # Deplex: client_secret_post-tila (palvelin ilmoittaa vain sen; Basic hylätään).
            if STATE.get("post_auth"):
                ok_basic = not auth and form.get("client_id") == CLIENT_ID and form.get("client_secret") == CLIENT_SECRET
            if not ok_basic:
                return self.send_json({"error": "invalid_client"}, 401)
            with LOCK:
                entry = STATE["codes"].pop(form.get("code", ""), None)
            if not entry or form.get("redirect_uri") != entry["redirect_uri"]:
                return self.send_json({"error": "invalid_grant"}, 400)
            verifier = form.get("code_verifier", "")
            challenge = base64.urlsafe_b64encode(hashlib.sha256(verifier.encode()).digest()).rstrip(b"=").decode()
            if challenge != entry["challenge"]:
                return self.send_json({"error": "invalid_grant", "error_description": "pkce"}, 400)
            now = int(time.time())
            user = entry["user"]
            claims = {
                "iss": ISSUER, "aud": CLIENT_ID, "sub": user["sub"], "iat": now, "exp": now + 300,
                "auth_time": entry["auth_time"], "nonce": entry["nonce"], "sid": STATE["sid"],
                "name": user["name"], "email": user["email"], "groups": user["groups"],
                "preferred_username": user["name"].split()[0].lower(),
            }
            # Deplex: ryhmät muussa väitteessä (esim. Keycloakin realm_access.roles) tai ei ryhmiä lainkaan.
            if user.get("groups") is None:
                claims.pop("groups")
            claims.update(user.get("extra") or {})
            if user.get("matrix_localpart") is not None:  # beta.21: Authentikin scope matrix
                claims["matrix_localpart"] = user["matrix_localpart"]
            if STATE.get("bad_nonce"):
                claims["nonce"] = "väärä"
            return self.send_json({
                "access_token": secrets.token_urlsafe(32), "token_type": "Bearer", "expires_in": 3600,
                "id_token": sign(claims),
            })
        if u.path == "/_test/user":
            data = json.loads(raw or b"{}")
            with LOCK:
                STATE["user"].update(data.get("user", {}))
                STATE["deny"] = bool(data.get("deny", False))
                STATE["bad_nonce"] = bool(data.get("bad_nonce", False))
                STATE["post_auth"] = bool(data.get("post_auth", False))
                if "extra" not in data.get("user", {}):
                    STATE["user"].pop("extra", None)
                if data.get("reset_sso"):
                    STATE["sso_auth_time"] = None
                if data.get("age_sso"):
                    STATE["sso_auth_time"] = int(time.time()) - int(data["age_sso"])
            return self.send_json({"ok": True})
        if u.path == "/_test/backchannel":
            data = json.loads(raw or b"{}")
            now = int(time.time())
            claims = {
                "iss": ISSUER, "aud": CLIENT_ID, "iat": now, "exp": now + 120, "jti": secrets.token_hex(8),
                "events": {"http://schemas.openid.net/event/backchannel-logout": {}},
            }
            if data.get("sid", True):
                claims["sid"] = STATE["sid"]
            if data.get("sub"):
                claims["sub"] = STATE["user"]["sub"]
            if data.get("forge"):
                token = jwt.encode(claims, FORGE_KEY, algorithm="RS256", headers={"kid": KID})
            else:
                token = sign(claims)
            req = urllib.request.Request(
                BACKCHANNEL, data=urllib.parse.urlencode({"logout_token": token}).encode(),
                headers={"Content-Type": "application/x-www-form-urlencoded"}, method="POST",
            )
            try:
                with urllib.request.urlopen(req, timeout=30) as r:  # debug-käännöksen RSA-tarkistus voi viedä sekunteja
                    status = r.status
            except urllib.error.HTTPError as e:
                status = e.code
            except Exception as e:  # aikakatkaisu tai katkennut yhteys: kerro testille, älä kaada pyyntöä
                return self.send_json({"status": None, "error": repr(e)})
            return self.send_json({"status": status})
        self.send_json({"error": "not_found"}, 404)


if __name__ == "__main__":
    srv = ThreadingHTTPServer((BIND, PORT), H)
    print(f"testi-OIDC {ISSUER}", file=sys.stderr, flush=True)
    srv.serve_forever()
