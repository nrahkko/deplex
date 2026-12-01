#!/usr/bin/env python3
"""Testi-Matrix (beta.21): bottitunnuksen asiakasrajapinta Median ilmoituksille.

Portti 9500. Vain kehitys. Hyväksyy vain pääsytunnuksen TOKEN (muuten 401 M_UNKNOWN_TOKEN).
  GET  /_matrix/client/v3/account/whoami
  POST /_matrix/client/v3/createRoom                              kirjaa rungon, kutsuttu = invite
  GET  /_matrix/client/v3/rooms/{huone}/state/m.room.member/{käyttäjä}
  PUT  /_matrix/client/v3/rooms/{huone}/send/m.room.message/{txn}  sama txn = sama tapahtuma
Ohjaus:
  GET  /_test/state   huoneet, viestit, laskurit
  POST /_test/reset   tila alkuun
  POST /_test/fail    {"on": true} = kaikki kutsut 500
  POST /_test/member  {"room": "!h1:example.test", "user": "@x:example.test", "membership": "leave"}
  POST /_test/user    {"user": "@x:example.test"} = tunnus syntyy (profiili löytyy)
Tunnetut tunnukset alussa: aino, onni, helmi (GET /profile/{käyttäjä}: muut 404).
"""
import json
import re
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import unquote, urlsplit

TOKEN = "testi-matrix-avain"


def fresh():
    return {"rooms": {}, "messages": [], "txns": {}, "calls": 0, "bad_tokens": 0, "fail": False, "seq": 0,
            "users": ["@media:example.test", "@aino:example.test", "@onni:example.test", "@helmi:example.test"],
            "invite_errors": 0}


S = fresh()


class H(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, fmt, *args):
        pass

    def send(self, code, body):
        data = json.dumps(body).encode()
        self.send_response(code)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def body(self):
        n = int(self.headers.get("Content-Length") or 0)
        return json.loads(self.rfile.read(n) or b"null") if n else None

    def authorized(self):
        S["calls"] += 1
        if self.headers.get("Authorization") != f"Bearer {TOKEN}":
            S["bad_tokens"] += 1
            self.send(401, {"errcode": "M_UNKNOWN_TOKEN", "error": "Invalid access token"})
            return False
        if S["fail"]:
            self.send(500, {"errcode": "M_UNKNOWN", "error": "testivika"})
            return False
        return True

    def do_GET(self):
        path = urlsplit(self.path).path
        if path == "/_test/state":
            return self.send(200, S)
        if not self.authorized():
            return None
        if path == "/_matrix/client/v3/account/whoami":
            return self.send(200, {"user_id": "@media:example.test", "device_id": "MEDIAYDIN"})
        m = re.fullmatch(r"/_matrix/client/v3/profile/([^/]+)", path)
        if m:
            u = unquote(m.group(1))
            if u not in S["users"]:
                return self.send(404, {"errcode": "M_NOT_FOUND", "error": "Profile was not found"})
            return self.send(200, {"displayname": u[1:].split(":")[0]})
        m = re.fullmatch(r"/_matrix/client/v3/rooms/([^/]+)/state/m\.room\.member/([^/]+)", path)
        if m:
            room, user = unquote(m.group(1)), unquote(m.group(2))
            r = S["rooms"].get(room)
            if not r or user not in r["members"]:
                return self.send(404, {"errcode": "M_NOT_FOUND", "error": "Event not found."})
            return self.send(200, {"membership": r["members"][user]})
        return self.send(404, {"errcode": "M_UNRECOGNIZED"})

    def do_POST(self):
        path = urlsplit(self.path).path
        b = self.body()
        if path == "/_test/reset":
            S.clear()
            S.update(fresh())
            return self.send(200, {"ok": True})
        if path == "/_test/fail":
            S["fail"] = bool((b or {}).get("on"))
            return self.send(200, {"ok": True})
        if path == "/_test/user":
            S["users"].append(b["user"])
            return self.send(200, {"ok": True})
        if path == "/_test/member":
            S["rooms"][b["room"]]["members"][b["user"]] = b["membership"]
            return self.send(200, {"ok": True})
        if not self.authorized():
            return None
        if path == "/_matrix/client/v3/createRoom":
            # Kuten Synapse: huone syntyy ensin, kutsu olemattomalle tunnukselle epäonnistuu sen jälkeen.
            S["seq"] += 1
            if any(u not in S["users"] for u in (b or {}).get("invite", [])):
                S["invite_errors"] += 1
                S["rooms"][f"!orpo{S['seq']}:example.test"] = {"body": b, "members": {}}
                return self.send(404, {"errcode": "M_NOT_FOUND", "error": "Profile not found"})
            room = f"!h{S['seq']}:example.test"
            S["rooms"][room] = {"body": b, "members": {u: "invite" for u in (b or {}).get("invite", [])}}
            return self.send(200, {"room_id": room})
        return self.send(404, {"errcode": "M_UNRECOGNIZED"})

    def do_PUT(self):
        path = urlsplit(self.path).path
        b = self.body()
        if not self.authorized():
            return None
        m = re.fullmatch(r"/_matrix/client/v3/rooms/([^/]+)/send/m\.room\.message/([^/]+)", path)
        if m:
            room, txn = unquote(m.group(1)), unquote(m.group(2))
            if room not in S["rooms"]:
                return self.send(403, {"errcode": "M_FORBIDDEN"})
            key = f"{room}|{txn}"
            if key not in S["txns"]:
                S["txns"][key] = f"$e{len(S['messages']) + 1}"
                S["messages"].append({"room": room, "txn": txn, "content": b})
            return self.send(200, {"event_id": S["txns"][key]})
        return self.send(404, {"errcode": "M_UNRECOGNIZED"})


if __name__ == "__main__":
    ThreadingHTTPServer(("127.0.0.1", 9500), H).serve_forever()
