#!/usr/bin/env python3
"""Testi-Chromecast: Cast v2 -vastaanotin ytimen paikalliseen testaukseen.

Kuuntelee TLS:llä (itse allekirjoitettu varmenne kuten televisiolla) ja puhuu
CastMessage-kehyksiä: virtuaaliyhteydet, sydämenlyönti, oletusvastaanottimen
käynnistys (CC1AD845), LOAD/PLAY/PAUSE/SEEK/STOP ja äänenvoimakkuus.

Kuten oikea vastaanotin, LOAD hakee median osoitteen HTTP:llä (Origin
https://www.gstatic.com): HLS:stä master, ensimmäinen soittolista, alustuspala ja
ensimmäinen pala. Jos haku epäonnistuu tai HLS:ltä puuttuu CORS, vastaus on
LOAD_FAILED. Testit ohjaavat ja lukevat tilaa HTTP:llä (CAST_CTL_PORT):

  GET  /_cast/state        tila, viestiloki ja haut
  POST /_cast/finish       toisto päättyy (IDLE/FINISHED)
  POST /_cast/other-app    joku avaa televisiossa toisen sovelluksen
  POST /_cast/config       {"launch_delay": s, "launch_auth": allowed|pending|denied, "fail_load": bool}
  POST /_cast/reset
"""
import http.server
import json
import os
import socket
import ssl
import struct
import subprocess
import sys
import threading
import time
import urllib.error
import urllib.parse
import urllib.request
import uuid

PORT = int(os.environ.get("CAST_PORT", "9301"))
CTL_PORT = int(os.environ.get("CAST_CTL_PORT", "9302"))
CERT_DIR = os.environ.get("CAST_CERT_DIR", "/tmp/media-testi/cast")

NS_CONNECTION = "urn:x-cast:com.google.cast.tp.connection"
NS_HEARTBEAT = "urn:x-cast:com.google.cast.tp.heartbeat"
NS_RECEIVER = "urn:x-cast:com.google.cast.receiver"
NS_MEDIA = "urn:x-cast:com.google.cast.media"
DMR = "CC1AD845"

LOCK = threading.RLock()
CONNS = []


def fresh_state():
    return {"app": None, "volume": {"level": 0.5, "muted": False}, "media": None, "media_seq": 0, "transport_seq": 0,
            "log": [], "fetches": [], "connects": [], "config": {"launch_delay": 0.3, "launch_auth": "allowed", "fail_load": False}, "pings": 0}


S = fresh_state()


# ---------------------------------------------------------------- protobuf (CastMessage)

def varint(n):
    out = bytearray()
    while n >= 0x80:
        out.append((n & 0x7F) | 0x80)
        n >>= 7
    out.append(n)
    return bytes(out)


def field_str(num, s):
    b = s.encode()
    return varint(num << 3 | 2) + varint(len(b)) + b


def encode(src, dst, ns, payload):
    body = b"\x08\x00" + field_str(2, src) + field_str(3, dst) + field_str(4, ns) + b"\x28\x00" + field_str(6, json.dumps(payload))
    return struct.pack(">I", len(body)) + body


def read_varint(buf, pos):
    v, shift = 0, 0
    while True:
        b = buf[pos]
        pos += 1
        v |= (b & 0x7F) << shift
        if not b & 0x80:
            return v, pos
        shift += 7


def decode(buf):
    pos, out = 0, {}
    while pos < len(buf):
        key, pos = read_varint(buf, pos)
        num, wire = key >> 3, key & 7
        if wire == 0:
            v, pos = read_varint(buf, pos)
            out[num] = v
        elif wire == 2:
            n, pos = read_varint(buf, pos)
            out[num] = buf[pos:pos + n].decode()
            pos += n
        else:
            raise ValueError(f"kenttätyyppi {wire}")
    return {"src": out.get(2), "dst": out.get(3), "ns": out.get(4), "payload": json.loads(out.get(6) or "null")}


# ---------------------------------------------------------------- yhteydet

class Conn:
    def __init__(self, sock):
        self.sock = sock
        self.wlock = threading.Lock()
        self.alive = True
        self.virtual = set()  # (lähettäjä, kohde)

    def send(self, src, dst, ns, payload):
        try:
            with self.wlock:
                self.sock.sendall(encode(src, dst, ns, payload))
        except OSError:
            self.alive = False


def broadcast(src, ns, payload, only_transport=None):
    for c in list(CONNS):
        if not c.alive:
            continue
        if only_transport and not any(d == only_transport for _, d in c.virtual):
            continue
        c.send(src, "*", ns, payload)


def receiver_status(request_id=0):
    app = S["app"]
    apps = []
    if app:
        apps = [{"appId": app["appId"], "displayName": app["displayName"], "sessionId": app["sessionId"],
                 "transportId": app["transportId"], "statusText": app["statusText"], "isIdleScreen": False,
                 "namespaces": [{"name": NS_MEDIA}] if app["appId"] == DMR else []}]
    return {"type": "RECEIVER_STATUS", "requestId": request_id,
            "status": {"applications": apps, "volume": dict(S["volume"], controlType="attenuation", stepInterval=0.05),
                       "isActiveInput": True, "isStandBy": False}}


def position(m):
    if m["playerState"] == "PLAYING":
        return m["currentTime"] + (time.time() - m["at"])
    return m["currentTime"]


def media_status(request_id=0, extra=None):
    m = S["media"]
    st = []
    if m:
        item = {"mediaSessionId": m["mediaSessionId"], "playbackRate": 1, "playerState": m["playerState"],
                "currentTime": position(m), "supportedMediaCommands": 274447, "volume": S["volume"]}
        if m.get("idleReason"):
            item["idleReason"] = m["idleReason"]
        if m["playerState"] != "IDLE":
            item["media"] = {"contentId": m["contentId"], "contentType": m["contentType"], "streamType": m["streamType"],
                             "duration": m.get("duration"), "metadata": m.get("metadata")}
        item.update(extra or {})
        st.append(item)
    return {"type": "MEDIA_STATUS", "requestId": request_id, "status": st}


# ---------------------------------------------------------------- median haku (kuten vastaanotin)

def fetch(url, kind):
    req = urllib.request.Request(url, headers={"Origin": "https://www.gstatic.com", "User-Agent": "Testi-Chromecast"})
    rec = {"kind": kind, "url": url, "status": None, "cors": None, "type": None, "bytes": 0}
    try:
        with urllib.request.urlopen(req, timeout=8) as r:
            data = r.read(2_000_000)
            rec.update(status=r.status, cors=r.headers.get("Access-Control-Allow-Origin"), type=r.headers.get("Content-Type"), bytes=len(data))
            S["fetches"].append(rec)
            return rec, data
    except urllib.error.HTTPError as e:
        rec.update(status=e.code, cors=e.headers.get("Access-Control-Allow-Origin"))
    except Exception as e:  # noqa: BLE001
        rec.update(status=0, error=str(e))
    S["fetches"].append(rec)
    return rec, b""


def first_uri(text, tag_prefix=None):
    lines = text.splitlines()
    for i, line in enumerate(lines):
        if tag_prefix and line.startswith(tag_prefix):
            for nxt in lines[i + 1:]:
                if nxt and not nxt.startswith("#"):
                    return nxt
        if not tag_prefix and line and not line.startswith("#"):
            return line
    return None


def walk(media):
    """Hakee median kuten vastaanotin. Palauttaa True, jos toisto voisi alkaa."""
    url = media["contentId"]
    hls = "mpegurl" in media.get("contentType", "").lower()
    rec, data = fetch(url, "media")
    if rec["status"] not in (200, 206):
        return False
    if not hls:
        ok = True
    else:
        # MSE-toisto vaatii CORSin jokaiselle haulle.
        ok = rec["cors"] is not None
        text = data.decode(errors="replace")
        if "#EXT-X-STREAM-INF" in text:
            variant = urllib.parse.urljoin(url, first_uri(text, "#EXT-X-STREAM-INF"))
            rec, data = fetch(variant, "variant")
            ok = ok and rec["status"] == 200 and rec["cors"] is not None
            text = data.decode(errors="replace")
            url = variant
        for line in text.splitlines():
            if line.startswith("#EXT-X-MAP:"):
                init = line.split('URI="', 1)[1].split('"', 1)[0]
                rec, _ = fetch(urllib.parse.urljoin(url, init), "init")
                ok = ok and rec["status"] == 200 and rec["cors"] is not None
                break
        seg = first_uri(text)
        if seg:
            rec, _ = fetch(urllib.parse.urljoin(url, seg), "segment")
            ok = ok and rec["status"] == 200 and rec["cors"] is not None
        else:
            ok = False
    for img in (media.get("metadata") or {}).get("images") or []:
        fetch(img["url"], "image")
    for tr in media.get("tracks") or []:
        fetch(tr["trackContentId"], "track")
    return ok


# ---------------------------------------------------------------- viestit

def launch_app():
    S["transport_seq"] += 1
    S["app"] = {"appId": DMR, "displayName": "Default Media Receiver", "sessionId": str(uuid.uuid4()),
                "transportId": f"web-{S['transport_seq']}", "statusText": "Ready To Cast"}


def handle(conn, msg):
    src, dst, ns, p = msg["src"], msg["dst"], msg["ns"], msg["payload"] or {}
    kind = p.get("type")
    rid = p.get("requestId", 0)
    with LOCK:
        if ns != NS_HEARTBEAT:
            S["log"].append({"ns": ns.rsplit(".", 1)[-1], "type": kind, "dst": dst, "t": round(time.time(), 2)})
            del S["log"][:-400]
        if ns == NS_HEARTBEAT:
            if kind == "PING":
                S["pings"] += 1
                conn.send(dst, src, NS_HEARTBEAT, {"type": "PONG"})
            return
        if ns == NS_CONNECTION:
            if kind == "CONNECT":
                conn.virtual.add((src, dst))
                S["connects"].append(dst)
            elif kind == "CLOSE":
                conn.virtual.discard((src, dst))
            return
        if ns == NS_RECEIVER and dst == "receiver-0":
            receiver_message(conn, src, kind, rid, p)
            return
        app = S["app"]
        if ns != NS_MEDIA or not app or dst != app["transportId"]:
            return
        m = S["media"]
        if kind == "GET_STATUS":
            conn.send(dst, src, NS_MEDIA, media_status(rid))
            return
        if kind != "LOAD":
            if not m or p.get("mediaSessionId") != m["mediaSessionId"]:
                conn.send(dst, src, NS_MEDIA, {"type": "INVALID_REQUEST", "requestId": rid, "reason": "INVALID_MEDIA_SESSION_ID"})
                return
            if kind == "PLAY":
                m.update(currentTime=position(m), playerState="PLAYING", at=time.time())
            elif kind == "PAUSE":
                m.update(currentTime=position(m), playerState="PAUSED", at=time.time())
            elif kind == "SEEK":
                m.update(currentTime=float(p.get("currentTime", 0)), at=time.time())
            elif kind == "STOP":
                m.update(currentTime=position(m), playerState="IDLE", idleReason="CANCELLED", at=time.time())
            conn.send(dst, src, NS_MEDIA, media_status(rid))
            return
        if p.get("sessionId") != app["sessionId"]:
            conn.send(dst, src, NS_MEDIA, {"type": "INVALID_REQUEST", "requestId": rid, "reason": "INVALID_SESSION_ID"})
            return
        # Edellinen media päättyy keskeytettynä (oma tunnisteensa).
        if m and m["playerState"] != "IDLE":
            m.update(playerState="IDLE", idleReason="INTERRUPTED", currentTime=position(m), at=time.time())
            broadcast(dst, NS_MEDIA, media_status(), only_transport=dst)
    # LOAD: median haku ilman lukkoa (ydin palvelee samaan aikaan).
    media = p.get("media") or {}
    ok = walk(media) and not S["config"]["fail_load"]
    with LOCK:
        if not ok:
            conn.send(dst, src, NS_MEDIA, {"type": "LOAD_FAILED", "requestId": rid, "detailedErrorCode": 104})
            return
        S["media_seq"] += 1
        S["media"] = {"mediaSessionId": S["media_seq"], "contentId": media.get("contentId"), "contentType": media.get("contentType"),
                      "streamType": media.get("streamType"), "duration": media.get("duration"), "metadata": media.get("metadata"),
                      "hlsSegmentFormat": media.get("hlsSegmentFormat"), "hlsVideoSegmentFormat": media.get("hlsVideoSegmentFormat"),
                      "tracks": media.get("tracks"), "activeTrackIds": p.get("activeTrackIds"),
                      "currentTime": float(p.get("currentTime") or 0), "playerState": "PLAYING", "at": time.time(), "idleReason": None}
        conn.send(dst, src, NS_MEDIA, media_status(rid))
        broadcast(dst, NS_MEDIA, media_status(), only_transport=dst)


def receiver_message(conn, src, kind, rid, p):
    if kind == "GET_STATUS":
        conn.send("receiver-0", src, NS_RECEIVER, receiver_status(rid))
    elif kind == "LAUNCH":
        if p.get("appId") != DMR:
            conn.send("receiver-0", src, NS_RECEIVER, {"type": "LAUNCH_ERROR", "requestId": rid, "reason": "NOT_FOUND"})
            return
        # Kuten Philips (20.10.2026): heti LAUNCH_STATUS ja tila ilman sovellusta, sovellus
        # vasta käynnistyttyään yleislähetyksenä pyynnön tunnisteella.
        auth = S["config"].get("launch_auth", "allowed")
        first = {"allowed": "USER_ALLOWED", "pending": "USER_PENDING_AUTHORIZATION", "denied": "USER_DENIED"}[auth]
        conn.send("receiver-0", src, NS_RECEIVER, {"type": "LAUNCH_STATUS", "launchRequestId": rid, "status": first})
        broadcast("receiver-0", NS_RECEIVER, receiver_status())
        if auth == "denied":
            return
        delay = float(S["config"].get("launch_delay", 0.3))

        def later():
            if auth == "pending":
                time.sleep(1.0)
                conn.send("receiver-0", src, NS_RECEIVER, {"type": "LAUNCH_STATUS", "launchRequestId": rid, "status": "USER_ALLOWED"})
            time.sleep(delay)
            with LOCK:
                launch_app()
                broadcast("receiver-0", NS_RECEIVER, receiver_status(rid))
        threading.Thread(target=later, daemon=True).start()
    elif kind == "STOP":
        old = S["app"]
        if old and p.get("sessionId") == old["sessionId"]:
            S["app"] = None
            S["media"] = None
            broadcast(old["transportId"], NS_CONNECTION, {"type": "CLOSE"}, only_transport=old["transportId"])
        conn.send("receiver-0", src, NS_RECEIVER, receiver_status(rid))
    elif kind == "SET_VOLUME":
        v = p.get("volume") or {}
        if "level" in v:
            S["volume"]["level"] = max(0.0, min(1.0, float(v["level"])))
        if "muted" in v:
            S["volume"]["muted"] = bool(v["muted"])
        conn.send("receiver-0", src, NS_RECEIVER, receiver_status(rid))


def read_exact(sock, n):
    buf = b""
    while len(buf) < n:
        chunk = sock.recv(n - len(buf))
        if not chunk:
            raise ConnectionError
        buf += chunk
    return buf


def serve_conn(raw, ctx):
    try:
        sock = ctx.wrap_socket(raw, server_side=True)
    except (ssl.SSLError, OSError):
        raw.close()
        return
    conn = Conn(sock)
    with LOCK:
        CONNS.append(conn)
    try:
        while True:
            n = struct.unpack(">I", read_exact(sock, 4))[0]
            if n > 65536:
                break
            handle(conn, decode(read_exact(sock, n)))
    except (OSError, ConnectionError, ValueError):
        pass
    finally:
        conn.alive = False
        with LOCK:
            if conn in CONNS:
                CONNS.remove(conn)
        try:
            sock.close()
        except OSError:
            pass


def ensure_cert():
    os.makedirs(CERT_DIR, exist_ok=True)
    crt, key = os.path.join(CERT_DIR, "tv.crt"), os.path.join(CERT_DIR, "tv.key")
    if not os.path.exists(crt):
        subprocess.run(["openssl", "req", "-x509", "-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:prime256v1", "-nodes",
                        "-keyout", key, "-out", crt, "-days", "2", "-subj", "/CN=Testi-Chromecast"],
                       check=True, capture_output=True)
    return crt, key


class Ctl(http.server.BaseHTTPRequestHandler):
    def log_message(self, fmt, *args):
        pass

    def reply(self, obj, status=200):
        body = json.dumps(obj, default=str).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        if self.path == "/_cast/state":
            with LOCK:
                m = dict(S["media"]) if S["media"] else None
                if m:
                    m["position"] = position(S["media"])
                return self.reply({"app": S["app"], "volume": S["volume"], "media": m, "log": S["log"][-120:],
                                   "fetches": S["fetches"][-40:], "connections": len([c for c in CONNS if c.alive]),
                                   "pings": S["pings"], "connects": S["connects"][-20:]})
        self.reply({}, 404)

    def do_POST(self):
        n = int(self.headers.get("Content-Length") or 0)
        body = json.loads(self.rfile.read(n) or b"{}") if n else {}
        with LOCK:
            if self.path == "/_cast/finish":
                m = S["media"]
                if m:
                    m.update(currentTime=m.get("duration") or position(m), playerState="IDLE", idleReason="FINISHED", at=time.time())
                    broadcast(S["app"]["transportId"], NS_MEDIA, media_status(), only_transport=S["app"]["transportId"])
                return self.reply({"ok": bool(m)})
            if self.path == "/_cast/other-app":
                S["transport_seq"] += 1
                S["app"] = {"appId": "233637DE", "displayName": "YouTube", "sessionId": str(uuid.uuid4()),
                            "transportId": f"web-{S['transport_seq']}", "statusText": "YouTube"}
                S["media"] = None
                broadcast("receiver-0", NS_RECEIVER, receiver_status())
                return self.reply({"ok": True})
            if self.path == "/_cast/config":
                S["config"].update(body)
                return self.reply(S["config"])
            if self.path == "/_cast/reset":
                cfg = S["config"]
                S.clear()
                S.update(fresh_state())
                S["config"] = cfg
                return self.reply({"ok": True})
        self.reply({}, 404)


def main():
    crt, key = ensure_cert()
    ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    ctx.load_cert_chain(crt, key)
    srv = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    srv.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    srv.bind(("127.0.0.1", PORT))
    srv.listen(8)
    ctl = http.server.ThreadingHTTPServer(("127.0.0.1", CTL_PORT), Ctl)
    threading.Thread(target=ctl.serve_forever, daemon=True).start()
    print(f"testi-Chromecast tls://127.0.0.1:{PORT}, ohjaus http://127.0.0.1:{CTL_PORT}", file=sys.stderr, flush=True)
    while True:
        raw, _ = srv.accept()
        threading.Thread(target=serve_conn, args=(raw, ctx), daemon=True).start()


if __name__ == "__main__":
    main()
