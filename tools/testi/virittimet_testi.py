#!/usr/bin/env python3
"""0.42.3: ydin sulkee unohtuneet antennilähetykset (kanavaa ei saanut auki, koska virittimen paikat olivat täynnä
kanavia, joita kukaan ei katsonut).

Ydin käynnistetään ympäristömuuttujalla DEPLEX_VIRITIN_HILJAA_S=4 (katsomaton lähetys suljetaan 4 s jälkeen).

V1. Kanavan vaihto ilman lopetuspyyntöä sulkee edellisen lähetyksen.
V2. Korvattu avaus (toinen kanava pyydettiin ennen kuin ensimmäinen aukesi) suljetaan heti, vastaus 409.
V3. Soittimen katkaisema avaus kirjataan silti ja suljetaan, kun sitä ei katsota.
V4. Katsottua lähetystä ei suljeta; katselun loputtua se suljetaan.
V5. Selaimen välilehdet ovat eri soittimia; lopetus sulkee lähetyksen täsmälleen kerran.
"""
import os
import socket
import sys
import threading
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import CORE, FAILS, check, jf_ctl, jf_state, request  # noqa: E402
from kioski_testi import CAPS, kirjaudu, liita, tv  # noqa: E402

HILJAA = 4


def kanavat(token):
    st, ch = tv("GET", "/api/livetv/channels", token=token)
    assert st == 200, (st, ch)
    return {c["name"]: c for c in ch["channels"]}


def auki(ls):
    return ls in jf_state()["live_streams"]


def suljettu(ls):
    return jf_state()["closed_streams"].count(ls)


def katkaistu_avaus(token, channel_id):
    """Lähettää avauspyynnön ja katkaisee yhteyden ennen vastausta (televisio vaihtoi kanavaa)."""
    import json
    body = json.dumps({"caps": CAPS}).encode()
    s = socket.create_connection(CORE)
    req = (f"POST /api/livetv/play/{channel_id} HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {token}\r\n"
           f"X-Real-Ip: 203.0.113.9\r\nUser-Agent: MediaTV/0.1.0-beta.52 (Android 9; testi)\r\n"
           f"Content-Type: application/json\r\nContent-Length: {len(body)}\r\n\r\n").encode() + body
    s.sendall(req)
    time.sleep(0.4)
    s.close()


def main():
    n, nme = kirjaudu("testi-sub-aino", "Aino Testi", ["role-admin"])
    t = liita(n, nme, "Eeron TV")
    st, aik, _ = n.api("POST", "/api/profiles", {"name": "Viritin", "kind": "adult", "avatarColor": "#2196f3"}, csrf=nme["csrf"])
    assert st == 200, (st, aik)
    st, js = tv("POST", "/api/session/profile", {"profileId": aik["id"]}, token=t["token"])
    assert st in (200, 204), (st, js)
    k = kanavat(t["token"])
    mtv3, nelonen, tv2 = k["MTV3"], k["Nelonen"], k["Yle TV2"]

    print("V1. Kanavan vaihto ilman lopetusta")
    st, p1 = tv("POST", f"/api/livetv/play/{mtv3['id']}", {"caps": CAPS}, token=t["token"])
    check("MTV3 aukeaa antennista", st == 200 and p1["mode"] == "jellyfin" and p1["liveStreamId"], (st, p1))
    st, p2 = tv("POST", f"/api/livetv/play/{nelonen['id']}", {"caps": CAPS}, token=t["token"])
    check("Nelonen aukeaa", st == 200 and p2["mode"] == "jellyfin", (st, p2))
    check("MTV3:n lähetys suljettiin vaihdossa", not auki(p1["liveStreamId"]) and suljettu(p1["liveStreamId"]) == 1, jf_state()["closed_streams"][-3:])
    check("Nelonen on auki", auki(p2["liveStreamId"]))
    st, p3 = tv("POST", f"/api/livetv/play/{tv2['id']}", {"caps": CAPS}, token=t["token"])
    check("Ylen nettikanava: läpivienti", st == 200 and p3["mode"] == "passthrough", (st, p3))
    check("Nelosen lähetys suljettiin, kun vaihdettiin Ylelle", suljettu(p2["liveStreamId"]) == 1)

    print("V2. Korvattu avaus")
    # Kanavan PlaybackInfo hidas (2 × 1,5 s): MTV3:n avaus on yhä kesken, kun televisio pyytää Nelosta.
    jf_ctl("/_test/hidas", {"path": f"/Items/{mtv3['id']}/PlaybackInfo", "s": 1.5, "kertaa": 2})
    tulos = {}

    def hidas():
        tulos["mtv3"] = tv("POST", f"/api/livetv/play/{mtv3['id']}", {"caps": CAPS}, token=t["token"])

    th = threading.Thread(target=hidas)
    th.start()
    time.sleep(0.5)
    st, p4 = tv("POST", f"/api/livetv/play/{nelonen['id']}", {"caps": CAPS}, token=t["token"])
    check("Nelonen aukeaa heti", st == 200 and p4["mode"] == "jellyfin", (st, p4))
    th.join(15)
    st, js = tulos["mtv3"]
    check("myöhästynyt MTV3-avaus → 409", st == 409, (st, js))
    jf_ctl("/_test/hidas", {"path": None})
    avoimet = jf_state()["live_streams"]
    check("vain Nelonen jäi auki (MTV3 suljettiin heti)", list(avoimet) == [p4["liveStreamId"]], avoimet)

    print("V3. Katkaistu avaus")
    tv("POST", "/api/livetv/stop", {"liveStreamId": p4["liveStreamId"], "playSessionId": p4["playSessionId"]}, token=t["token"])
    check("lopetus sulki Nelosen", not jf_state()["live_streams"], jf_state()["live_streams"])
    jf_ctl("/_test/hidas", {"path": f"/Items/{mtv3['id']}/PlaybackInfo", "s": 1.0, "kertaa": 2})
    katkaistu_avaus(t["token"], mtv3["id"])
    time.sleep(3)
    jf_ctl("/_test/hidas", {"path": None})
    avoimet = list(jf_state()["live_streams"])
    check("katkaistun pyynnön lähetys aukesi ja on kirjanpidossa", len(avoimet) == 1, avoimet)
    time.sleep(HILJAA + 2)
    check("katsomaton lähetys suljettiin hiljaisuuden jälkeen", not jf_state()["live_streams"] and suljettu(avoimet[0]) == 1,
          (jf_state()["live_streams"], avoimet))

    print("V4. Katsottu lähetys pysyy auki")
    st, p5 = tv("POST", f"/api/livetv/play/{mtv3['id']}", {"caps": CAPS}, token=t["token"])
    check("MTV3 aukeaa", st == 200 and p5["mode"] == "jellyfin", (st, p5))
    url = p5["url"]
    loppu = time.time() + HILJAA * 2.5
    tilat = set()
    while time.time() < loppu:
        st, _, _ = request(CORE, "GET", url, {"User-Agent": "MediaTV/0.1.0-beta.52 (Android 9; testi)"})
        tilat.add(st)
        time.sleep(1)
    check("striimi vastasi katselun ajan", tilat == {200}, tilat)
    check("katsottu lähetys on yhä auki", auki(p5["liveStreamId"]))
    time.sleep(HILJAA + 2)
    check("katselun loputtua (ei lopetuspyyntöä) lähetys suljettiin", not auki(p5["liveStreamId"]) and suljettu(p5["liveStreamId"]) == 1)

    print("V5. Selaimen välilehdet ja lopetus")
    st, b1, _ = n.api("POST", f"/api/livetv/play/{mtv3['id']}", {"caps": CAPS, "soitin": "valilehti-1"}, csrf=nme["csrf"])
    st2, b2, _ = n.api("POST", f"/api/livetv/play/{nelonen['id']}", {"caps": CAPS, "soitin": "valilehti-2"}, csrf=nme["csrf"])
    check("kaksi välilehteä, kaksi lähetystä", st == 200 and st2 == 200 and auki(b1["liveStreamId"]) and auki(b2["liveStreamId"]), (st, st2))
    st, _, _ = n.api("POST", "/api/livetv/stop", {"liveStreamId": b1["liveStreamId"], "playSessionId": b1["playSessionId"]}, csrf=nme["csrf"])
    check("välilehti 1 lopettaa: suljettu kerran", st == 204 and suljettu(b1["liveStreamId"]) == 1 and auki(b2["liveStreamId"]))
    st, b3, _ = n.api("POST", f"/api/livetv/play/{mtv3['id']}", {"caps": CAPS, "soitin": "valilehti-2"}, csrf=nme["csrf"])
    check("välilehti 2 vaihtaa kanavaa: sen edellinen suljetaan", st == 200 and suljettu(b2["liveStreamId"]) == 1, (st, b3))
    n.api("POST", "/api/livetv/stop", {"liveStreamId": b3["liveStreamId"], "playSessionId": b3["playSessionId"]}, csrf=nme["csrf"])
    time.sleep(HILJAA + 2)
    check("lopetettuja ei suljeta uudelleen", suljettu(b1["liveStreamId"]) == 1 and suljettu(b3["liveStreamId"]) == 1,
          jf_state()["closed_streams"][-5:])
    check("ei avoimia lähetyksiä", not jf_state()["live_streams"], jf_state()["live_streams"])

    print(f"\n{'OK' if not FAILS else f'{len(FAILS)} VIRHETTÄ'}")
    sys.exit(1 if FAILS else 0)


if __name__ == "__main__":
    main()
