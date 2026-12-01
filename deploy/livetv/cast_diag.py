#!/usr/bin/env python3
"""Deplex: Cast v2 -vianetsintä (vain luku, paitsi --launch / --stop).

Tulostaa television kaikki viestit tiiviisti: tyyppi, requestId, sovellukset,
äänenvoimakkuus, valmiustila. Ei salaisuuksia, ei tallenna mitään.
Käyttö: python3 cast_diag.py 10.20.3.17 [--launch] [--stop] [--aika 25]
"""
import json, socket, ssl, struct, sys, threading, time

NS_CONN = "urn:x-cast:com.google.cast.tp.connection"
NS_HB = "urn:x-cast:com.google.cast.tp.heartbeat"
NS_RCV = "urn:x-cast:com.google.cast.receiver"
NS_MEDIA = "urn:x-cast:com.google.cast.media"

def varint(n):
    out = bytearray()
    while n >= 0x80:
        out.append((n & 0x7F) | 0x80); n >>= 7
    out.append(n); return bytes(out)

def fstr(num, s):
    b = s.encode(); return varint(num << 3 | 2) + varint(len(b)) + b

def enc(src, dst, ns, payload):
    body = b"\x08\x00" + fstr(2, src) + fstr(3, dst) + fstr(4, ns) + b"\x28\x00" + fstr(6, json.dumps(payload))
    return struct.pack(">I", len(body)) + body

def rvar(buf, pos):
    v = sh = 0
    while True:
        b = buf[pos]; pos += 1; v |= (b & 0x7F) << sh
        if not b & 0x80: return v, pos
        sh += 7

def dec(buf):
    pos, out = 0, {}
    while pos < len(buf):
        k, pos = rvar(buf, pos); f, w = k >> 3, k & 7
        if w == 0: v, pos = rvar(buf, pos); out[f] = v
        elif w == 2:
            n, pos = rvar(buf, pos); out[f] = buf[pos:pos + n]; pos += n
        else: raise ValueError(w)
    p = out.get(6, b"").decode(errors="replace")
    try: p = json.loads(p)
    except Exception: pass
    return out.get(2, b"").decode(), out.get(3, b"").decode(), out.get(4, b"").decode(), p

def tiivis(p):
    if not isinstance(p, dict): return str(p)[:200]
    t = p.get("type"); rid = p.get("requestId")
    s = f"{t} rid={rid}"
    st = p.get("status")
    if isinstance(st, dict):
        apps = [(a.get("appId"), a.get("displayName"), a.get("transportId"), (a.get("sessionId") or "")[:8], a.get("statusText"), a.get("isIdleScreen")) for a in st.get("applications") or []]
        s += f" apps={apps} vol={st.get('volume')} standby={st.get('isStandBy')} activeInput={st.get('isActiveInput')}"
    elif isinstance(st, list):
        s += " media=" + json.dumps([{k: x.get(k) for k in ("mediaSessionId", "playerState", "idleReason", "currentTime")} for x in st])
    if t == "LAUNCH_STATUS":
        s += " koko=" + json.dumps(p, ensure_ascii=False)
    for k in ("reason", "detailedErrorCode", "appId"):
        if k in p: s += f" {k}={p[k]}"
    return s

host, _, port = sys.argv[1].partition(":")
port = int(port or 8009)
launch = "--launch" in sys.argv
stop = "--stop" in sys.argv
aika = float(sys.argv[sys.argv.index("--aika") + 1]) if "--aika" in sys.argv else 20
ctx = ssl.create_default_context(); ctx.check_hostname = False; ctx.verify_mode = ssl.CERT_NONE
raw = socket.create_connection((host, port), timeout=5)
s = ctx.wrap_socket(raw, server_hostname=host); s.settimeout(1.0)
lock = threading.Lock()
def send(dst, ns, p):
    with lock: s.sendall(enc("sender-diag", dst, ns, p))
t0 = time.time()
def log(m): print(f"{time.time() - t0:6.2f}s {m}", flush=True)
send("receiver-0", NS_CONN, {"type": "CONNECT", "origin": {}})
send("receiver-0", NS_RCV, {"type": "GET_STATUS", "requestId": 1})
log("-> GET_STATUS rid=1")
buf = b""; sent_launch = sent_stop = False; last_ping = time.time(); session = None
while time.time() - t0 < aika:
    if time.time() - last_ping > 5:
        send("receiver-0", NS_HB, {"type": "PING"}); last_ping = time.time()
    try:
        chunk = s.recv(65536)
        if not chunk: log("yhteys suljettiin"); break
        buf += chunk
    except socket.timeout:
        pass
    while len(buf) >= 4:
        n = struct.unpack(">I", buf[:4])[0]
        if len(buf) < 4 + n: break
        src, dst, ns, p = dec(buf[4:4 + n]); buf = buf[4 + n:]
        if ns == NS_HB:
            if isinstance(p, dict) and p.get("type") == "PING": send(src, NS_HB, {"type": "PONG"})
            continue
        log(f"<- {src}->{dst} {ns.rsplit('.', 1)[-1]} {tiivis(p)}")
        if isinstance(p, dict) and isinstance(p.get("status"), dict):
            for a in p["status"].get("applications") or []:
                if a.get("appId") == "CC1AD845": session = a.get("sessionId")
        if launch and not sent_launch and isinstance(p, dict) and p.get("requestId") == 1:
            send("receiver-0", NS_RCV, {"type": "LAUNCH", "appId": "CC1AD845", "requestId": 2}); sent_launch = True
            log("-> LAUNCH CC1AD845 rid=2")
        if stop and not sent_stop and session:
            send("receiver-0", NS_RCV, {"type": "STOP", "sessionId": session, "requestId": 3}); sent_stop = True
            log("-> STOP rid=3")
send("receiver-0", NS_CONN, {"type": "CLOSE"})
s.close(); log("valmis")
