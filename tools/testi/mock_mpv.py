"""0.22.0: mpv-jäljitelmä työpöytäsovelluksen testiin (tyopoyta_e2e.py). Kirjaa komentorivin tiedostoon
$MOCK_MPV_LOKI (JSON) ja vastaa JSON-IPC-pistokkeessa get_property-kyselyihin kuten mpv: kohta etenee
aloituskohdasta, kesto 600 s, ei taukoa. Päättyy SIGTERM:iin tai $MOCK_MPV_KESTO sekunnin jälkeen (koodi 0)."""
import json
import os
import signal
import socket
import sys
import threading
import time

args = sys.argv[1:]
loki = os.environ.get("MOCK_MPV_LOKI", "/tmp/mock_mpv.json")
with open(loki, "w") as f:
    json.dump({"args": args, "pid": os.getpid()}, f)
pistoke = next((a.split("=", 1)[1] for a in args if a.startswith("--input-ipc-server=")), None)
alku = float(next((a.split("=", 1)[1] for a in args if a.startswith("--start=")), "0"))
t0 = time.time()
signal.signal(signal.SIGTERM, lambda *_: os._exit(0))


def palvele(c):
    with c:
        f = c.makefile("rwb")
        for rivi in f:
            try:
                k = json.loads(rivi)
            except ValueError:
                continue
            p = k.get("command", [None, None])[1]
            data = {"time-pos": alku + (time.time() - t0), "duration": 600.0, "pause": False}.get(p)
            f.write((json.dumps({"event": "property-change", "name": "x"}) + "\n").encode())
            f.write((json.dumps({"data": data, "request_id": k.get("request_id"), "error": "success"}) + "\n").encode())
            f.flush()


if pistoke:
    s = socket.socket(socket.AF_UNIX)
    s.bind(pistoke)
    s.listen(4)
    threading.Thread(target=lambda: [threading.Thread(target=palvele, args=(s.accept()[0],), daemon=True).start() for _ in iter(int, 1)], daemon=True).start()
time.sleep(float(os.environ.get("MOCK_MPV_KESTO", "3600")))
sys.exit(0)
