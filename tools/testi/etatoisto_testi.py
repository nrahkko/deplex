#!/usr/bin/env python3
"""Etätoisto Media TV -sovellukseen (beta.23, cast vaihe 1; päätös 31.10.2026: C1 = A, C2 = a, C3 = a).

  E1. Komentokanava: vain laitteen tunnisteella; tyhjä vastaus odotuksen jälkeen
  E2. Löytäminen: päällä nyt, sama verkko (kotiverkko / sama osoite; ei mesh, ei Dockerin yhdyskäytävä),
      oikeus (oma tili tai ylläpitäjä); vihje (tilillä televisio); televisio ei näe televisioita
  E3. Toisto: komento televisioon pyytäjän nimellä ja kohteella; televisio ei vastaa → virhe 8 s jälkeen
  E4. Television toisto rajatulla tunnisteella: pyytäjän profiili Jellyfinissä, oma laite, striimi;
      väärä salaisuus, toinen televisio, selain, toinen kohde ja muu polku hylätään
  E5. Raportit: tila puhelimelle, tilastoihin pyytäjän profiili ja television nimi
  E6. Lopetus puhelimesta: komento televisioon, stop päättää etätoiston (tunniste ja striimi kuolevat,
      Jellyfin-tunniste mitätöidään)
  E7. Korvaus: uusi toisto päättää edellisen
  E8. Rajat: kanava 400, tauko 400, toisen tili 404, 7. toisto minuutissa 429
  E9. Läsnäolo vanhenee (DEPLEX_TV_PRESENT_S=3); laitteen poisto katkaisee kanavan
  E10. Yhteys katkeaa kesken kyselyn: televisio ei jää listalle (beta.23.1)
Ajetaan puhtaaseen tietokantaan (aja_testit.sh).
"""
import json
import os
import queue
import socket
import subprocess
import sys
import threading
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import CORE, FAILS, Browser, check, jf_log, jf_state, oidc_ctl, request, ydin_log_count  # noqa: E402

HOME_PHONE = "10.20.1.14"
HOME_TV = "10.20.3.17"
HDR = "X-Media-Etatoisto"


def psql(sql):
    out = subprocess.run(["su", "postgres", "-c", f"psql -d media -At -c \"{sql}\""], capture_output=True, text=True)
    return out.stdout.strip()


def tv(method, path, body=None, token=None, ip=HOME_TV, extra=None):
    h = {"Accept": "application/json", "X-Real-Ip": ip, "User-Agent": "MediaTV/0.1.0-beta.21 (Android 9; testi)"}
    if token:
        h["Authorization"] = f"Bearer {token}"
    h.update(extra or {})
    st, hd, raw = request(CORE, method, path, h, body)
    try:
        js = json.loads(raw) if raw else None
    except ValueError:
        js = None
    return st, js


def user(sub, name, groups):
    oidc_ctl("/_test/user", {"user": {"sub": sub, "name": name, "email": f"{sub}@example.test", "groups": groups,
                                      "matrix_localpart": None}, "reset_sso": True})


def login_owner():
    b = Browser()
    b.login()
    st, me, _ = b.api("GET", "/api/me")
    b.api("POST", "/api/session/profile", {"profileId": me["ownerId"]}, csrf=me["csrf"])
    return b, me


def pair(b, me, name):
    st, js = tv("POST", "/api/laite/pariliitos", {"name": name})
    code, pl = js["code"], js["poll"]
    st, _, _ = b.api("POST", "/api/laite/hyvaksy", {"code": code, "approve": True}, csrf=me["csrf"])
    st, js = tv("POST", "/api/laite/pariliitos/tila", {"poll": pl})
    return js["token"], js["deviceId"]


class TestiTv:
    """Television sovellus: kysyy komentoja taustalla ja kerää ne jonoon."""

    def __init__(self, token, ip=HOME_TV):
        self.token, self.ip = token, ip
        self.q = queue.Queue()
        self.running = False
        self.statuses = []

    def start(self):
        self.running = True
        self.t = threading.Thread(target=self.loop, daemon=True)
        self.t.start()
        time.sleep(0.4)

    def loop(self):
        while self.running:
            try:
                st, js = tv("GET", "/api/laite/komennot?odota=3", token=self.token, ip=self.ip)
            except Exception:  # noqa: BLE001
                time.sleep(0.2)
                continue
            self.statuses.append(st)
            if st == 200 and js and js.get("komento"):
                self.q.put(js["komento"])
            elif st not in (200, 204):
                time.sleep(0.3)

    def stop(self):
        self.running = False
        self.t.join(timeout=6)

    def next(self, timeout=6):
        try:
            return self.q.get(timeout=timeout)
        except queue.Empty:
            return None


def devices(b, ip):
    st, js, _ = b.api("GET", "/api/cast/devices", extra={"X-Real-Ip": ip})
    return st, js


def mediatv(js, name=None):
    return [d for d in (js or {}).get("devices", []) if d.get("kind") == "mediatv" and (name is None or d["name"] == name)]


def cast_play(b, me, handle, body, ip=HOME_PHONE):
    return b.api("POST", f"/api/cast/{handle}/play", body, csrf=me["csrf"], extra={"X-Real-Ip": ip})


def main():
    end = time.time() + 30
    while ydin_log_count("Jellyfin valmiina") < 1 and time.time() < end:
        time.sleep(0.3)

    user("testi-sub-aino", "Aino Testi", ["role-admin"])
    a, me = login_owner()
    user("testi-sub-onni", "Onni Testi", ["role-user"])
    j, jme = login_owner()
    user("testi-sub-helmi", "Helmi Testi", ["role-user"])
    r, rme = login_owner()
    t1, d1 = pair(a, me, "Olohuoneen TV")
    t2, d2 = pair(j, jme, "Onnin TV")
    check("kaksi televisiota liitetty", bool(t1) and bool(t2))
    st, items, _ = a.api("GET", "/api/home")
    st, lib, _ = a.api("GET", "/api/libraries")
    libs = {l["name"]: l["id"] for l in lib["libraries"]}
    st, movies, _ = a.api("GET", f"/api/items?parentId={libs['Elokuvat']}&limit=10")
    ms = [m["id"] for m in movies["items"]]
    m1, m2 = ms[0], ms[1]
    owner_jf = "p-" + me["ownerId"].replace("-", "")[:12]

    print("E1. Komentokanava")
    st, _ = tv("GET", "/api/laite/komennot?odota=1")
    check("ilman tunnistetta 401", st == 401, st)
    st, _, _ = a.api("GET", "/api/laite/komennot?odota=1")
    check("selaimen istunnolla 403", st == 403, st)
    t0 = time.time()
    st, js = tv("GET", "/api/laite/komennot?odota=1", token=t1)
    check("tyhjä vastaus (204) odotuksen jälkeen", st == 204 and 0.9 <= time.time() - t0 < 3, (st, round(time.time() - t0, 2)))

    print("E2. Löytäminen")
    tv1 = TestiTv(t1)
    tv1.start()
    st, js = devices(a, HOME_PHONE)
    found = mediatv(js, "Olohuoneen TV")
    check("kotiverkossa: oma televisio listalla", st == 200 and len(found) == 1 and found[0]["reachable"] and found[0]["id"].startswith("mtv-"),
          js)
    h1 = found[0]["id"] if found else "mtv-puuttuu"
    check("tunniste ei paljasta istuntoa", d1.replace("-", "") not in h1 and d1 not in h1, h1)
    check("kaukosäädin vaiheessa 1: vain lopetus", found and found[0]["controls"] == ["stop"], found)
    check("vihje: tilillä on televisio", js.get("tvHint") is True, js.get("tvHint"))
    st, js = devices(a, "100.64.0.7")
    check("meshistä ei kotitelkkaria", mediatv(js) == [], js)
    st, js = devices(a, "203.0.113.50")
    check("muusta verkosta ei", mediatv(js) == [], js)
    st, js = devices(j, HOME_PHONE)
    # beta.55: toisen tilin televisio näkyy samassa verkossa (toisto lupakyselyllä, ks. lupa_testi.py).
    check("beta.55: toisen tilin televisio näkyy samassa verkossa", len(mediatv(js, "Olohuoneen TV")) == 1, js)
    check("Onnilla on televisio: vihje", js.get("tvHint") is True, js)
    st, js = devices(r, HOME_PHONE)
    # beta.55: vihje koskee omaa televisiota; muiden televisiot näkyvät samassa verkossa (lupakysely).
    check("ei omaa televisiota: ei vihjettä, toisen tilin televisio näkyy", js.get("tvHint") is False and len(mediatv(js, "Olohuoneen TV")) == 1, js)
    st, js = tv("GET", "/api/cast/devices", token=t1)
    check("televisio ei näe televisioita", st in (200, 409) and mediatv(js) == [], (st, js))
    tv2 = TestiTv(t2, ip="203.0.113.9")
    tv2.start()
    st, js = devices(j, "203.0.113.9")
    check("muualla sama osoite (sama reititin): oma televisio", len(mediatv(js, "Onnin TV")) == 1, js)
    st, js = devices(j, "203.0.113.10")
    check("eri osoite: ei", mediatv(js) == [], js)
    st, js = devices(a, "203.0.113.9")
    check("ylläpitäjä samassa verkossa näkee toisen tilin television", len(mediatv(js, "Onnin TV")) == 1, js)

    print("E3. Toisto")
    t0 = time.time()
    st, js, _ = cast_play(a, me, h1, {"itemId": m1, "startTicks": 50_000_000})
    cmd = tv1.next()
    check("puhelin: 200 ja toisto alkamassa", st == 200 and js["session"] and js["session"]["mine"] and js["session"]["playerState"] == "BUFFERING"
          and js["session"]["itemId"] == m1.replace("-", ""), (st, js))
    check("vastaus heti kun televisio noutaa (< 3 s)", time.time() - t0 < 3, round(time.time() - t0, 2))
    check("komento televisiolle: kohde, alkukohta, nimi, pyytäjä", cmd and cmd["tyyppi"] == "toista" and cmd["itemId"] == m1.replace("-", "")
          and cmd["startTicks"] == 50_000_000 and cmd["nimi"] and cmd["pyytaja"] == "Aino Testi" and "." in cmd["tunniste"], cmd)
    tunniste = cmd["tunniste"] if cmd else "x.y"
    check("salaisuus ei lokissa", ydin_log_count(tunniste.split(".")[1]) == 0)
    st, js = tv("POST", f"/api/playback/{m1}", {"caps": {}, "startTicks": 50_000_000}, token=t1)
    check("television oma toisto ilman profiilia: 409 (ei etätoistoa)", st == 409, st)

    print("E4. Television toisto tunnisteella")
    st, pb = tv("POST", f"/api/playback/{m1}", {"caps": {"hevc": True}, "startTicks": 50_000_000}, token=t1, extra={HDR: tunniste})
    check("toisto pyytäjän nimissä", st == 200 and pb["url"].startswith("/stream/v1."), (st, pb))
    log = [x for x in jf_log() if x["p"].lower().endswith("/playbackinfo")]
    check("Jellyfinissä pyytäjän profiilin käyttäjä ja etätoiston oma laite",
          log and log[-1]["user"] == owner_jf and (log[-1]["device"] or "").startswith("media-etatoisto-"), log[-1:] if log else None)
    st, _, raw = request(CORE, "GET", pb["url"], {"Range": "bytes=0-99"})
    check("striimi toimii", st in (200, 206), st)
    bad = tunniste.split(".")[0] + ".vaara"
    st, _ = tv("POST", f"/api/playback/{m1}", {"caps": {}}, token=t1, extra={HDR: bad})
    check("väärä salaisuus 403", st == 403, st)
    st, _ = tv("POST", f"/api/playback/{m1}", {"caps": {}}, token=t2, ip="203.0.113.9", extra={HDR: tunniste})
    check("toinen televisio 403", st == 403, st)
    st, _, _ = a.api("POST", f"/api/playback/{m1}", {"caps": {}}, csrf=me["csrf"], extra={HDR: tunniste})
    check("selaimen istunnolla 403", st == 403, st)
    st, _ = tv("POST", f"/api/playback/{m2}", {"caps": {}}, token=t1, extra={HDR: tunniste})
    check("toinen kohde 403", st == 403, st)
    st, _ = tv("GET", f"/api/items/{m1}", token=t1, extra={HDR: tunniste})
    check("muu polku 403", st == 403, st)
    st, _ = tv("GET", "/api/home", token=t1, extra={HDR: tunniste})
    check("kotinäkymä 403", st == 403, st)

    print("E5. Raportit")
    rep = {"itemId": m1, "mediaSourceId": pb["mediaSourceId"], "playSessionId": pb["playSessionId"], "playMethod": pb["playMethod"]}
    st, _ = tv("POST", "/api/playback/report", {**rep, "event": "start", "positionTicks": 50_000_000}, token=t1, extra={HDR: tunniste})
    check("start 204", st == 204, st)
    st, _ = tv("POST", "/api/playback/report", {**rep, "event": "progress", "positionTicks": 100_000_000, "isPaused": False},
               token=t1, extra={HDR: tunniste})
    check("progress 204", st == 204, st)
    st, _ = tv("POST", "/api/playback/report", {**rep, "itemId": m2, "event": "progress", "positionTicks": 1}, token=t1, extra={HDR: tunniste})
    check("raportti toisesta kohteesta 403", st == 403, st)
    reps = [x for x in jf_state()["reports"] if (x.get("device") or "").startswith("media-etatoisto-")]
    check("Jellyfiniin pyytäjän profiilin raportit", len(reps) == 2 and all(x["user"] == owner_jf for x in reps), reps)
    st, js, _ = a.api("GET", f"/api/cast/{h1}", extra={"X-Real-Ip": HOME_PHONE})
    s = (js or {}).get("session") or {}
    check("puhelimelle tila: toistaa, kohta ja kesto", st == 200 and s.get("playerState") == "PLAYING" and 10 <= s.get("position", 0) < 13
          and s.get("duration"), js)
    time.sleep(1.2)
    row = psql("select profile_name || '|' || laite || '|' || laite_laji || '|' || koti from katselu order by started_at desc limit 1")
    check("tilastoissa pyytäjän profiili ja television nimi", row == "Aino Testi|Olohuoneen TV|tv|true", row)

    print("E6. Lopetus puhelimesta")
    st, js, _ = a.api("POST", f"/api/cast/{h1}/control", {"action": "stop"}, csrf=me["csrf"], extra={"X-Real-Ip": HOME_PHONE})
    cmd2 = tv1.next()
    check("lopetuskomento televisioon", st == 200 and cmd2 and cmd2["tyyppi"] == "lopeta" and cmd2["id"] == cmd["id"], (st, cmd2))
    check("puhelimelle tila: lopetetaan", js and js["session"] and js["session"]["playerState"] == "IDLE", js)
    tokens_before = jf_state()["tokens"]
    st, _ = tv("POST", "/api/playback/report", {**rep, "event": "stop", "positionTicks": 110_000_000}, token=t1, extra={HDR: tunniste})
    check("television stop 204", st == 204, st)
    time.sleep(0.8)
    st, js, _ = a.api("GET", f"/api/cast/{h1}", extra={"X-Real-Ip": HOME_PHONE})
    check("etätoisto päättyi", st == 200 and js["session"] is None, js)
    st, _ = tv("POST", f"/api/playback/{m1}", {"caps": {}}, token=t1, extra={HDR: tunniste})
    check("tunniste ei enää kelpaa", st == 403, st)
    st, _, _ = request(CORE, "GET", pb["url"], {"Range": "bytes=0-99"})
    check("striimi ei enää toimi", st == 403, st)
    check("Jellyfin-tunniste mitätöity", jf_state()["tokens"] == tokens_before - 1, (tokens_before, jf_state()["tokens"]))
    check("lokissa päättyminen", ydin_log_count("etätoisto päättyi") >= 1)

    print("E7. Korvaus")
    cast_play(a, me, h1, {"itemId": m1})
    c1 = tv1.next()
    st, js, _ = cast_play(a, me, h1, {"itemId": m2})
    c2 = tv1.next()
    check("toinen toisto", st == 200 and c2 and c2["itemId"] == m2.replace("-", ""), (st, c2))
    time.sleep(0.5)
    st, _ = tv("POST", f"/api/playback/{m1}", {"caps": {}}, token=t1, extra={HDR: c1["tunniste"]})
    check("edellinen tunniste kuoli", st == 403, st)
    st, _ = tv("POST", f"/api/playback/{m2}", {"caps": {}}, token=t1, extra={HDR: c2["tunniste"]})
    check("uusi tunniste kelpaa", st == 200, st)

    print("E8. Rajat")
    st, js, _ = cast_play(a, me, h1, {"channelId": m1})
    check("kanava 400 (suora TV myöhemmin)", st == 400, (st, js))
    st, js, _ = a.api("POST", f"/api/cast/{h1}/control", {"action": "pause"}, csrf=me["csrf"], extra={"X-Real-Ip": HOME_PHONE})
    check("tauko 400 (kaukosäädin vaiheessa 2)", st == 400, st)
    st, js, _ = j.api("POST", f"/api/cast/{h1}/control", {"action": "stop"}, csrf=jme["csrf"], extra={"X-Real-Ip": HOME_PHONE})
    check("beta.55: toisen tilin toistoa ei voi lopettaa (403)", st == 403, (st, js))
    codes = []
    for _ in range(6):
        st, _, _ = cast_play(a, me, h1, {"itemId": m1})
        codes.append(st)
        if st == 200:
            tv1.next(timeout=3)
    # Aiemmat 3 toistoa (E3, E7) samalla minuutilla: 3 lisää, sitten 429.
    check("enintään 6 toistoa minuutissa", codes[0] == 200 and 429 in codes and codes.count(200) <= 3, codes)

    print("E9. Läsnäolo ja laitteen poisto")
    tv1.stop()
    tv2.stop()
    time.sleep(0.3)
    time.sleep(3.5)
    st, js = devices(a, HOME_PHONE)
    check("ei kyselyä: televisio katoaa listalta", mediatv(js) == [] and js.get("tvHint") is True, js)
    st, js, _ = cast_play(a, me, h1, {"itemId": m1})
    check("toisto kadonneeseen televisioon 404", st == 404, st)
    st, _, _ = a.api("DELETE", f"/api/laitteet/{d1}", csrf=me["csrf"])
    st, _ = tv("GET", "/api/laite/komennot?odota=1", token=t1)
    check("poistettu laite: 401", st == 401, st)
    tv3 = TestiTv(t2, ip=HOME_TV)
    tv3.start()
    st, js, _ = cast_play(j, jme, mediatv(devices(j, HOME_PHONE)[1], "Onnin TV")[0]["id"], {"itemId": m1})
    c = tv3.next()
    tv3.stop()
    check("Onni omaan televisioonsa kotona", st == 200 and c and c["pyytaja"] == "Onni Testi", (st, c))

    print("E10. Yhteys katkeaa kesken kyselyn (beta.23.1)")
    time.sleep(3.5)
    check("ei kyselyä: Onnin televisio ei listalla", mediatv(devices(j, HOME_PHONE)[1]) == [])
    sock = socket.create_connection(("127.0.0.1", 8080))
    sock.sendall((f"GET /api/laite/komennot?odota=12 HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {t2}\r\n"
                  f"X-Real-Ip: {HOME_TV}\r\n\r\n").encode())
    time.sleep(0.8)
    check("kysely käynnissä: televisio listalla", len(mediatv(devices(j, HOME_PHONE)[1], "Onnin TV")) == 1)
    sock.close()
    time.sleep(4.5)
    check("katkennut yhteys ei jätä televisiota listalle", mediatv(devices(j, HOME_PHONE)[1]) == [], devices(j, HOME_PHONE)[1])

    print()
    if FAILS:
        print(f"VIRHEITÄ {len(FAILS)}: {FAILS}")
        sys.exit(1)
    print("Kaikki etätoistotestit OK")


if __name__ == "__main__":
    main()
