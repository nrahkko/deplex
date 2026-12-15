#!/usr/bin/env python3
"""Ytimen kuormitus- ja muistitesti (15.12.2026).

Käynnistä testipino skaalatulla kirjastolla:
    JF_SKAALA=3000,60,20 sh tools/testi/kaynnista.sh
ja aja:
    python3 tools/testi/kuorma.py [sekunteja] [säikeitä]

Kirjautuu pääprofiiliin, käy selaimen tavalliset reitit läpi rinnakkain ja raportoi reittikohtaiset viiveet
(p50/p95/max) sekä ytimen muistin (RSS) ennen kuormaa, sen aikana ja levossa sen jälkeen.
"""
import collections
import json
import os
import random
import statistics
import sys
import threading
import time
import urllib.parse

import psutil

sys.path.insert(0, os.path.dirname(__file__))
from api_testi import Browser, ydin_log_count  # noqa: E402

KESTO = int(sys.argv[1]) if len(sys.argv) > 1 else 60
SAIKEET = int(sys.argv[2]) if len(sys.argv) > 2 else 12


def ydin_prosessi():
    for p in psutil.process_iter(["cmdline"]):
        c = " ".join(p.info["cmdline"] or [])
        if "target/" in c and ("core-api" in c or "media-ydin" in c or c.endswith("/deplex")):
            return p
    for c in psutil.net_connections("tcp"):
        if c.laddr and c.laddr.port == 8080 and c.status == "LISTEN" and c.pid:
            return psutil.Process(c.pid)
    raise SystemExit("ytimen prosessia ei löydy")


def kirjaudu():
    b = Browser()
    st, hd = b.login()
    assert st in (302, 303), st
    _, me, _ = b.api("GET", "/api/me")
    csrf = me["csrf"]
    st, me, _ = b.api("POST", "/api/session/profile", {"profileId": me["ownerId"]}, csrf=csrf)
    assert st == 200, (st, me)
    return b


def main():
    end = time.time() + 60
    while ydin_log_count("kirjastojen skannaus käynnistetty") < 1 and time.time() < end:
        time.sleep(0.5)
    proc = ydin_prosessi()
    b0 = kirjaudu()
    _, libs, _ = b0.api("GET", "/api/libraries")
    libs = libs if isinstance(libs, list) else libs.get("items", libs.get("libraries", []))
    lib_ids = [l.get("id") for l in libs if l.get("id")]
    _, items, _ = b0.api("GET", f"/api/items?parentId={lib_ids[0]}&limit=200")
    item_ids = [i["id"] for i in (items.get("items") if isinstance(items, dict) else items)]
    print(f"kirjastoja {len(lib_ids)}, esimerkkikohteita {len(item_ids)}; RSS alussa {proc.memory_info().rss / 2**20:.1f} MiB")

    sessiot = [kirjaudu() for _ in range(SAIKEET)]
    lajit = ["Draama", "Komedia", "Kauhu"]
    sorts = ["name", "added", "year", "rating", "random"]
    hakusanat = ["skaala", "elokuva 01", "sarja", "revontul", "x", "jakso", "tunturi"]

    def reitit():
        i = random.choice(item_ids)
        lib = random.choice(lib_ids)
        return random.choice([
            ("etusivu", "/api/me/etusivu"),
            ("home", "/api/home"),
            ("items", f"/api/items?parentId={lib}&sort={random.choice(sorts)}&startIndex={random.randrange(0, 2500 if len(item_ids) < 200 else 19000, 50)}&limit=60"),
            ("items-laji", f"/api/items?parentId={lib}&genres={random.choice(lajit)}&limit=60"),
            ("item", f"/api/items/{i}"),
            ("next", f"/api/items/{i}/next"),
            ("haku", f"/api/search?q={urllib.parse.quote(random.choice(hakusanat))}"),
            ("suodattimet", f"/api/suodattimet?parentId={lib}"),
            ("genres", f"/api/genres?parentId={lib}"),
            ("img", f"/img/{i}/Primary?w={random.choice([200, 300, 400])}"),
            ("uutuudet", "/api/me/uutuudet"),
            ("kokoelmat", "/api/kokoelmat"),
            ("me", "/api/me"),
        ])

    tulokset = collections.defaultdict(list)
    virheet = collections.Counter()
    lukko = threading.Lock()
    loppu = time.time() + KESTO
    rss = []

    def tyo(b):
        while time.time() < loppu:
            nimi, polku = reitit()
            t0 = time.perf_counter()
            st, _, raw = b.req("GET", polku, None, {"Accept": "application/json"})
            dt = (time.perf_counter() - t0) * 1000
            with lukko:
                tulokset[nimi].append(dt)
                if st >= 400:
                    virheet[(nimi, st)] += 1

    cpu0 = proc.cpu_times()
    saikeet = [threading.Thread(target=tyo, args=(s,), daemon=True) for s in sessiot]
    for t in saikeet:
        t.start()
    while any(t.is_alive() for t in saikeet):
        rss.append(proc.memory_info().rss / 2**20)
        time.sleep(1)
    cpu1 = proc.cpu_times()
    time.sleep(10)
    lepo = proc.memory_info().rss / 2**20

    yht = sum(len(v) for v in tulokset.values())
    print(f"\n{yht} pyyntöä {KESTO} s, {SAIKEET} säiettä = {yht / KESTO:.0f}/s; ytimen CPU {((cpu1.user + cpu1.system) - (cpu0.user + cpu0.system)) / KESTO * 100:.0f} %")
    print(f"RSS kuorman aikana max {max(rss):.1f} MiB, lopussa {rss[-1]:.1f} MiB, levossa 10 s jälkeen {lepo:.1f} MiB")
    print(f"{'reitti':14} {'n':>6} {'p50':>8} {'p95':>8} {'max':>8}  ms")
    for nimi, v in sorted(tulokset.items(), key=lambda kv: -statistics.quantiles(kv[1], n=20)[18] if len(kv[1]) > 20 else 0):
        q = statistics.quantiles(v, n=20) if len(v) > 20 else [0] * 19
        print(f"{nimi:14} {len(v):6} {statistics.median(v):8.1f} {q[18]:8.1f} {max(v):8.1f}")
    if virheet:
        print("virheet:", dict(virheet))
    json.dump({"rss": rss, "lepo": lepo, "tulokset": {k: v for k, v in tulokset.items()}}, open("/tmp/kuorma_tulos.json", "w"))


if __name__ == "__main__":
    main()
