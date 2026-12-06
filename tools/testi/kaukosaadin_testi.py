#!/usr/bin/env python3
"""Media-television kaukosäädin puhelimesta ja selaimesta (1.7, cast vaihe 2; päätös 5.12.2026).

  O1. Vanha sovellus (ei ohjaus=1): vain lopetus, tauko 400
  O2. Uusi sovellus (ohjaus=1): toiminnot tarjolla; ennen toistoa ohjaus 409
  O3. Raidat ja valinnat tilassa television aloitettua toiston (ei osoitteita)
  O4. Tauko, jatko ja kelaus: komento televisiolle ja tila puhelimelle heti; kelaus rajataan kestoon
  O5. Tekstitys ja ääniraita: komento, tila; väärä raita 400. Television välissä lähettämä stop (jatkuu) ei
      päätä etätoistoa, ja sama tunniste kelpaa uuteen aloitukseen
  O6. Toisen tilin toistoa ei voi ohjata (403), ylläpitäjä voi
  O7. Lopetus toimii kuten ennen
"""
import os
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import FAILS, check, ydin_log_count  # noqa: E402
from etatoisto_testi import HDR, HOME_PHONE, TestiTv, cast_play, devices, login_owner, mediatv, pair, tv, user  # noqa: E402


class OhjausTv(TestiTv):
    """Television sovellus, joka osaa kaukosäätimen (TV beta.52): kysely ohjaus=1."""

    def loop(self):
        while self.running:
            try:
                st, js = tv("GET", "/api/laite/komennot?odota=3&ohjaus=1", token=self.token, ip=self.ip)
            except Exception:  # noqa: BLE001
                time.sleep(0.2)
                continue
            self.statuses.append(st)
            if st == 200 and js and js.get("komento"):
                self.q.put(js["komento"])
            elif st not in (200, 204):
                time.sleep(0.3)


def main():
    end = time.time() + 30
    while ydin_log_count("Jellyfin valmiina") < 1 and time.time() < end:
        time.sleep(0.3)
    user("testi-sub-aino", "Aino Testi", ["role-admin"])
    a, me = login_owner()
    user("testi-sub-onni", "Onni Testi", ["role-user"])
    j, jme = login_owner()
    t1, _ = pair(a, me, "Olohuoneen TV")
    t2, _ = pair(j, jme, "Onnin TV")
    st, lib, _ = a.api("GET", "/api/libraries")
    libs = {l["name"]: l["id"] for l in lib["libraries"]}
    st, movies, _ = a.api("GET", f"/api/items?parentId={libs['Elokuvat']}&limit=10")
    m1 = movies["items"][0]["id"]

    def ohjaa(b, bme, h, action, value=None):
        body = {"action": action}
        if value is not None:
            body["value"] = value
        return b.api("POST", f"/api/cast/{h}/control", body, csrf=bme["csrf"], extra={"X-Real-Ip": HOME_PHONE})

    def tila(b, h):
        st, js, _ = b.api("GET", f"/api/cast/{h}", extra={"X-Real-Ip": HOME_PHONE})
        return js or {}

    print("O1. Vanha sovellus")
    vanha = TestiTv(t2)
    vanha.start()
    st, js = devices(j, HOME_PHONE)
    d = mediatv(js, "Onnin TV")
    check("vanha sovellus: vain lopetus", d and d[0]["controls"] == ["stop"], d)
    h2 = d[0]["id"]
    st, js, _ = cast_play(j, jme, h2, {"itemId": m1})
    c = vanha.next()
    st, pb = tv("POST", f"/api/playback/{m1}", {"caps": {}}, token=t2, extra={HDR: c["tunniste"]})
    st, js, _ = ohjaa(j, jme, h2, "pause")
    check("vanha sovellus: tauko 400", st == 400, (st, js))
    s = tila(j, h2).get("session") or {}
    check("vanha sovellus: raitoja ei tarjota", s.get("audioTracks") == [] and s.get("subtitles") == [], s)
    ohjaa(j, jme, h2, "stop")
    vanha.next()
    vanha.stop()

    print("O2. Uusi sovellus")
    tv1 = OhjausTv(t1)
    tv1.start()
    st, js = devices(a, HOME_PHONE)
    d = mediatv(js, "Olohuoneen TV")
    check("toiminnot: lopetus, tauko, jatko, kelaus, tekstitys, ääni",
          d and d[0]["controls"] == ["stop", "play", "pause", "seek", "subtitle", "audio"], d)
    h1 = d[0]["id"]
    st, js, _ = ohjaa(a, me, h1, "pause")
    check("ilman toistoa: 409", st == 409, (st, js))

    print("O3. Raidat ja valinnat")
    st, js, _ = cast_play(a, me, h1, {"itemId": m1, "startTicks": 20_000_000})
    cmd = tv1.next()
    check("toistokomento", st == 200 and cmd and cmd["tyyppi"] == "toista", (st, cmd))
    tunniste = cmd["tunniste"]
    st, pb = tv("POST", f"/api/playback/{m1}", {"caps": {}, "startTicks": 20_000_000}, token=t1, extra={HDR: tunniste})
    check("televisio aloittaa", st == 200, st)
    rep = {"itemId": m1, "mediaSourceId": pb["mediaSourceId"], "playSessionId": pb["playSessionId"], "playMethod": pb["playMethod"]}
    tv("POST", "/api/playback/report", {**rep, "event": "start", "positionTicks": 20_000_000}, token=t1, extra={HDR: tunniste})
    s = tila(a, h1).get("session") or {}
    aanet, tekstit = s.get("audioTracks") or [], s.get("subtitles") or []
    check("ääniraidat ja tekstitykset tilassa", len(aanet) == len(pb["audioTracks"]) >= 1 and len(tekstit) == len(pb["subtitles"]) >= 1, (aanet, tekstit))
    check("raidoissa vain numero, kieli, nimi ja laji (ei osoitetta)", all(set(t) == {"index", "language", "title", "kind"} for t in aanet + tekstit), (aanet, tekstit))
    check("valittu ääniraita kuten televisiolle", s.get("audioIndex") == pb.get("defaultAudioIndex"), (s.get("audioIndex"), pb.get("defaultAudioIndex")))

    print("O4. Tauko, jatko ja kelaus")
    st, js, _ = ohjaa(a, me, h1, "pause")
    k = tv1.next()
    check("tauko: komento televisiolle", st == 200 and k and k["tyyppi"] == "ohjaus" and k["toiminto"] == "tauko" and k["id"] == cmd["id"], (st, k))
    check("tauko: tila heti puhelimelle", js["session"]["playerState"] == "PAUSED" and 1.9 <= js["session"]["position"] <= 4, js["session"])
    st, js, _ = ohjaa(a, me, h1, "play")
    k = tv1.next()
    check("jatko: komento ja tila", st == 200 and k and k["toiminto"] == "jatka" and js["session"]["playerState"] == "PLAYING", (st, k, js["session"]["playerState"]))
    st, js, _ = ohjaa(a, me, h1, "seek", 12.5)
    k = tv1.next()
    check("kelaus: komento kohtaan 12,5 s ja tila", st == 200 and k and k["toiminto"] == "siirry" and k["kohta"] == 12.5 and 12.5 <= js["session"]["position"] < 14, (st, k, js["session"]))
    kesto = js["session"]["duration"]
    st, js, _ = ohjaa(a, me, h1, "seek", 999999)
    k = tv1.next()
    check("kelaus rajataan kestoon", st == 200 and k and abs(k["kohta"] - kesto) < 0.01, (k, kesto))
    st, js, _ = ohjaa(a, me, h1, "seek")
    check("kelaus ilman arvoa: 400", st == 400, st)
    st, js, _ = ohjaa(a, me, h1, "volume", 0.5)
    check("tuntematon toiminto (äänenvoimakkuus): 400", st == 400, st)
    # Televisio raportoi todellisen tilan: se voittaa arvion.
    tv("POST", "/api/playback/report", {**rep, "event": "progress", "positionTicks": 150_000_000, "isPaused": True}, token=t1, extra={HDR: tunniste})
    s = tila(a, h1)["session"]
    check("television raportti korjaa tilan", s["playerState"] == "PAUSED" and abs(s["position"] - 15) < 0.5, s)

    print("O5. Tekstitys ja ääniraita")
    teksti = tekstit[0]["index"]
    st, js, _ = ohjaa(a, me, h1, "subtitle", teksti)
    k = tv1.next()
    check("tekstitys: komento ja tila", st == 200 and k and k["toiminto"] == "tekstitys" and k["indeksi"] == teksti and js["session"]["subtitleIndex"] == teksti, (st, k, js["session"]))
    # Televisio lopettaa vanhan toiston (jatkuu) ja aloittaa uuden samalla tunnisteella valitulla tekstityksellä.
    st, _ = tv("POST", "/api/playback/report", {**rep, "event": "stop", "positionTicks": 150_000_000, "jatkuu": True}, token=t1, extra={HDR: tunniste})
    check("välissä tuleva stop (jatkuu): 204", st == 204, st)
    time.sleep(0.6)
    s = tila(a, h1).get("session")
    check("etätoisto ei päättynyt", s is not None and s["playerState"] != "IDLE", s)
    st, pb2 = tv("POST", f"/api/playback/{m1}", {"caps": {}, "startTicks": 150_000_000, "subtitleIndex": teksti}, token=t1, extra={HDR: tunniste})
    check("sama tunniste kelpaa uuteen aloitukseen", st == 200 and pb2.get("url"), (st, pb2 if st != 200 else None))
    rep2 = {"itemId": m1, "mediaSourceId": pb2["mediaSourceId"], "playSessionId": pb2["playSessionId"], "playMethod": pb2["playMethod"]}
    tv("POST", "/api/playback/report", {**rep2, "event": "start", "positionTicks": 150_000_000}, token=t1, extra={HDR: tunniste})
    s = tila(a, h1)["session"]
    check("uuden aloituksen jälkeen: toistaa, tekstitys valittuna", s["playerState"] == "PLAYING" and s["subtitleIndex"] == teksti, s)
    st, js, _ = ohjaa(a, me, h1, "subtitle", -1)
    k = tv1.next()
    check("tekstitys pois: komento -1 ja tila null", st == 200 and k and k["indeksi"] == -1 and js["session"]["subtitleIndex"] is None, (k, js["session"]))
    st, js, _ = ohjaa(a, me, h1, "subtitle", 99)
    check("tekstitys, jota ei ole: 400", st == 400, st)
    st, js, _ = ohjaa(a, me, h1, "subtitle", 1.5)
    check("murtoluku: 400", st == 400, st)
    if len(aanet) > 1:
        toinen = next(x["index"] for x in aanet if x["index"] != s.get("audioIndex"))
        st, js, _ = ohjaa(a, me, h1, "audio", toinen)
        k = tv1.next()
        check("ääniraita: komento ja tila", st == 200 and k and k["toiminto"] == "aani" and k["indeksi"] == toinen and js["session"]["audioIndex"] == toinen, (k, js["session"]))
    else:
        check("ääniraitoja vain yksi: vaihto toiseen ei mahdollinen (ohitettu)", True)
    st, js, _ = ohjaa(a, me, h1, "audio", -1)
    check("ääniraita pois ei ole sallittu: 400", st == 400, st)

    print("O6. Oikeudet")
    st, js, _ = ohjaa(j, jme, h1, "pause")
    check("toisen tilin toistoa ei voi ohjata: 403", st == 403, (st, js))
    # Onnin toisto Onnin televisiossa (uusi sovellus); ylläpitäjä Aino voi ohjata.
    tv2 = OhjausTv(t2)
    tv2.start()
    st, js, _ = cast_play(j, jme, h2, {"itemId": m1})
    c2 = tv2.next()
    st, pbj = tv("POST", f"/api/playback/{m1}", {"caps": {}}, token=t2, extra={HDR: c2["tunniste"]})
    tv("POST", "/api/playback/report", {"itemId": m1, "mediaSourceId": pbj["mediaSourceId"], "playSessionId": pbj["playSessionId"], "playMethod": pbj["playMethod"],
                                       "event": "start", "positionTicks": 0}, token=t2, extra={HDR: c2["tunniste"]})
    st, js, _ = ohjaa(a, me, h2, "pause")
    k = tv2.next()
    check("ylläpitäjä voi ohjata toisen tilin toistoa", st == 200 and k and k["toiminto"] == "tauko", (st, k))
    tv2.stop()

    print("O7. Lopetus")
    while tv1.next(timeout=0.5):
        pass
    st, js, _ = ohjaa(a, me, h1, "stop")
    k = tv1.next()
    check("lopetus kuten ennen", st == 200 and k and k["tyyppi"] == "lopeta" and js["session"]["playerState"] == "IDLE", (st, k))
    st, js, _ = ohjaa(a, me, h1, "pause")
    check("lopetuksen jälkeen ohjaus: 409", st == 409, (st, js))
    st, _ = tv("POST", "/api/playback/report", {**rep2, "event": "stop", "positionTicks": 160_000_000}, token=t1, extra={HDR: tunniste})
    time.sleep(0.8)
    check("etätoisto päättyi tavallisella stopilla", tila(a, h1).get("session") is None, tila(a, h1).get("session"))
    tv1.stop()

    print()
    if FAILS:
        print(f"{len(FAILS)} VIRHETTÄ")
        sys.exit(1)
    print("Kaikki kaukosäätimen tarkistukset läpäisty.")


if __name__ == "__main__":
    main()
