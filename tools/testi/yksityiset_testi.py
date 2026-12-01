#!/usr/bin/env python3
"""Yksityiset omat kanavat (beta.31, päätös 2.11.2026: vain PIN-koodilla avattuna, oma erillinen PIN,
verkko ja TV).

  Y1. Ilman PIN-koodia: tila pin=false, kanavalistassa ei avausta; yksityiseksi merkintä ja
      yksityisinä lisäys = 400
  Y2. PIN-koodin asetus: muoto tarkistetaan, Argon2id-tiiviste (ei selväkielisenä), avaa tällä laitteella
  Y3. Yksityiseksi: kanavalistassa private=true avattuna; ylläpitäjän palvelinlistassa nimi ja lista
      piilossa (yksityisia=1); Matrix-ilmoituksessa ei yksityisen nimeä
  Y4. Lukitus: kanava pois listasta, toisto 403, hallinta lukossa (tila lukittu, selaus ja valinnat
      pin_required); muut tilin kanavat näkyvät edelleen
  Y5. Avaus: väärä PIN (yrityksiä jäljellä), oikea avaa; toisto toimii; tilastoihin "Yksityinen kanava"
  Y6. Avaus on istunto- ja profiilikohtainen: toinen selain lukossa; profiilin vaihto lukitsee;
      aikuinen profiili voi avata PIN-koodilla, lapsi ei
  Y7. Televisio (Bearer): lukossa, avaus PIN-koodilla, toisto, lukitus
  Y8. Arvailusuoja: 5 väärää lukitsee (423), oikeakaan ei kelpaa lukossa; uusi kirjautuminen
      (reauth) sallii uuden PIN-koodin ilman vanhaa ja nollaa lukituksen
  Y9. PIN-koodin vaihto: vaatii nykyisen; vanha ei enää avaa
  Y10. Yksityisinä lisäys; Chromecast: tila "Yksityinen kanava", lukossa 403
  Y11. Ytimen uudelleenkäynnistys lukitsee (avaus vain muistissa)
  Y12. PIN-koodin poisto: vaatii nykyisen, kaikki kanavat tavallisiksi
  Y13. (beta.32) toistokokeen epäonnistuminen kanavalistassa (works, problem); vikailmoitukseen ei
       yksityisen kanavan nimeä (vikailmoitukset 27048cb2 ja 4be87431, 2.11.2026)
Ajetaan puhtaaseen tietokantaan (aja_testit.sh).
"""
import json
import os
import subprocess
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import CORE, FAILS, Browser, cast_state, check, oidc_ctl, request, ydin_log_count  # noqa: E402
from omat_testi import B, MATRIX, iptv, login, mx, play, psql  # noqa: E402

ROOT = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))
PIN = "1357"
TV_IP = "10.20.3.17"


def kanavat(b):
    st, js, _ = b.api("GET", "/api/livetv/channels")
    return ([c for c in js["channels"] if c.get("own")], js.get("privateChannels")) if st == 200 else (None, None)


def tv(method, path, body=None, token=None):
    h = {"Accept": "application/json", "X-Real-Ip": TV_IP, "User-Agent": "MediaTV/0.1.0-beta.31 (Android 9; testi)"}
    if token:
        h["Authorization"] = f"Bearer {token}"
    st, _, raw = request(CORE, method, path, h, body)
    try:
        return st, (json.loads(raw) if raw else None)
    except ValueError:
        return st, None


def pair(b, me, name="Olohuoneen TV"):
    st, js = tv("POST", "/api/laite/pariliitos", {"name": name})
    b.api("POST", "/api/laite/hyvaksy", {"code": js["code"], "approve": True}, csrf=me["csrf"])
    st, js = tv("POST", "/api/laite/pariliitos/tila", {"poll": js["poll"]})
    return js["token"]


def avaa(b, me, pin=PIN):
    return b.api("POST", "/api/livetv/omat/yksityisyys/avaa", {"pin": pin}, csrf=me["csrf"])


def lukitse(b, me):
    return b.api("POST", "/api/livetv/omat/yksityisyys/lukitse", {}, csrf=me["csrf"])


def main():
    end = time.time() + 30
    while ydin_log_count("Jellyfin valmiina") < 1 and time.time() < end:
        time.sleep(0.3)
    iptv("POST", "/_test/reset", {})
    request(MATRIX, "POST", "/_test/reset", {}, {})
    request(MATRIX, "POST", "/_test/user", {}, {"user": "@aino:example.test"})

    j, jme = login("testi-sub-onni", "Onni Testi", ["role-user"])
    a, ame = login("testi-sub-aino", "Aino Testi", ["role-admin"], matrix="aino")
    jc = jme["csrf"]
    st, js, _ = j.api("POST", "/api/livetv/omat/lahteet", {"nimi": "Testilista", "osoite": f"{B}/lista.m3u"}, csrf=jc)
    lid = js["id"]
    st, js, _ = j.api("PUT", f"/api/livetv/omat/lahteet/{lid}/valinnat", {"lisaa": [0, 1]}, csrf=jc)
    k = {x["nimi"]: x for x in js["kanavat"]}
    uutiset, urheilu = k["Testi Uutiset"]["id"], k["Testi Urheilu"]["id"]
    a.api("POST", "/api/admin/kanavalahteet/localhost/hyvaksy", {}, csrf=ame["csrf"])

    print("Y1. Ilman PIN-koodia")
    st, js, _ = j.api("GET", "/api/livetv/omat")
    check("tila: pin=false, kanavat yksityinen=false", st == 200 and js["yksityisyys"]["pin"] is False
          and js["yksityisyys"]["auki"] is False and all(x["yksityinen"] is False for x in js["kanavat"]), js)
    own, pc = kanavat(j)
    check("kanavalistassa ei avausta (available=false), omat näkyvät", pc == {"available": False, "unlocked": False, "until": None}
          and len(own) == 2 and not any(c.get("private") for c in own), (pc, own))
    st, js, _ = j.api("PUT", f"/api/livetv/omat/kanavat/{uutiset}/yksityinen", {"yksityinen": True}, csrf=jc)
    check("yksityiseksi ilman PIN-koodia = 400", st == 400 and "PIN" in json.dumps(js, ensure_ascii=False), (st, js))
    st, js, _ = j.api("PUT", f"/api/livetv/omat/lahteet/{lid}/valinnat", {"lisaa": [2], "yksityisina": True}, csrf=jc)
    check("yksityisinä lisäys ilman PIN-koodia = 400", st == 400, (st, js))
    st, js, _ = avaa(j, jme)
    check("avaus ilman PIN-koodia = 404", st == 404, st)

    print("Y2. PIN-koodin asetus")
    for huono in ["12", "1234567", "12a4"]:
        st, js, _ = j.api("POST", "/api/livetv/omat/yksityisyys/pin", {"pin": huono}, csrf=jc)
        check(f"kelvoton PIN {huono} = 400", st == 400, (st, js))
    st, js, _ = j.api("POST", "/api/livetv/omat/yksityisyys/pin", {"pin": PIN}, csrf=jc)
    check("PIN asetettu, auki tällä laitteella", st == 200 and js["yksityisyys"]["pin"] is True and js["yksityisyys"]["auki"] is True
          and js["yksityisyys"]["asti"] and js["yksityisyys"]["kesto"] == 30, (st, js and js.get("yksityisyys")))
    h = psql("select pin_hash from oma_yksityisyys")
    check("tiiviste Argon2id, ei selväkielisenä", h.startswith("$argon2id$") and PIN not in h, h[:20])
    check("tapahtuma kirjattu", psql("select count(*) from audit_log where event = 'oma_yksityinen_pin'") == "1")

    print("Y3. Yksityiseksi")
    st, js, _ = j.api("PUT", f"/api/livetv/omat/kanavat/{uutiset}/yksityinen", {"yksityinen": True}, csrf=jc)
    kk = {x["nimi"]: x for x in (js or {}).get("kanavat", [])}
    check("Uutiset yksityiseksi", st == 200 and kk["Testi Uutiset"]["yksityinen"] is True and kk["Testi Urheilu"]["yksityinen"] is False, (st, js))
    own, pc = kanavat(j)
    check("avattuna kanavalistassa private=true", pc["available"] and pc["unlocked"] and pc["until"]
          and [(c["name"], c.get("private", False)) for c in own] == [("Testi Uutiset", True), ("Testi Urheilu", False)], (pc, own))
    st, js, _ = a.api("PUT", f"/api/livetv/omat/kanavat/{uutiset}/yksityinen", {"yksityinen": False}, csrf=ame["csrf"])
    check("toisen tilin kanavaa ei voi muuttaa (404)", st == 404, st)
    st, js, _ = a.api("GET", "/api/admin/kanavalahteet")
    p = js["palvelimet"][0]
    check("ylläpitäjälle yksityisen nimi ja lista piilossa", p["kanavia"] == 2 and p["yksityisia"] == 1
          and p["esimerkit"] == ["Testi Urheilu"] and p["listat"] == [f"{B}/lista.m3u"], p)
    # Uusi odottava pyyntö: Matrix-ilmoitukseen vain tavalliset nimet. Toinen ylläpitäjä, koska Ainon
    # ilmoituksen tapahtumatunniste (palvelin + tili) on jo käytetty ja Matrix ohittaa toiston.
    request(MATRIX, "POST", "/_test/user", {}, {"user": "@toinen:example.test"})
    login("testi-sub-toinen", "Toinen Ylläpitäjä", ["role-admin"], matrix="toinen")
    psql("delete from oma_palvelin where palvelin = 'localhost'")
    ennen = len(mx()["messages"])
    st, js, _ = j.api("PUT", f"/api/livetv/omat/lahteet/{lid}/valinnat", {"lisaa": [2]}, csrf=jc)
    end = time.time() + 8
    viestit = []
    while time.time() < end:
        viestit = [m for m in mx()["messages"][ennen:] if "kanavapalvelin" in json.dumps(m, ensure_ascii=False)]
        if viestit:
            break
        time.sleep(0.3)
    teksti = json.dumps(viestit, ensure_ascii=False)
    check("Matrix-ilmoituksessa ei yksityisen kanavan nimeä", len(viestit) == 1 and "Testi Urheilu" in teksti
          and "Testi Uutiset" not in teksti, teksti[:300])
    a.api("POST", "/api/admin/kanavalahteet/localhost/hyvaksy", {}, csrf=ame["csrf"])
    kolmas = [x for x in js["kanavat"] if x["numero"] == 502][0]["id"]
    j.api("DELETE", f"/api/livetv/omat/kanavat/{kolmas}", csrf=jc)

    print("Y4. Lukitus")
    st, _, _ = lukitse(j, jme)
    check("lukitus = 204", st == 204, st)
    own, pc = kanavat(j)
    check("lukossa: yksityinen pois listasta, muut näkyvät", pc == {"available": True, "unlocked": False, "until": None}
          and [c["name"] for c in own] == ["Testi Urheilu"], (pc, own))
    st, js, _ = play(j, jme, uutiset)
    check("toisto lukossa = 403", st == 403 and "lukossa" in json.dumps(js, ensure_ascii=False), (st, js))
    st, js, _ = play(j, jme, urheilu)
    check("tavallinen oma kanava toistuu lukossakin", st == 200, st)
    st, js, _ = j.api("GET", "/api/livetv/omat")
    check("hallinta lukossa: vain lukittu ja tila", st == 200 and js.get("lukittu") is True and "kanavat" not in js
          and "lahteet" not in js and js["yksityisyys"]["pin"] is True and js["yksityisyys"]["auki"] is False, js)
    for metodi, polku, body in [
        ("GET", f"/api/livetv/omat/lahteet/{lid}/kanavat", None),
        ("PUT", f"/api/livetv/omat/lahteet/{lid}/valinnat", {"lisaa": [3]}),
        ("POST", "/api/livetv/omat/lahteet", {"nimi": "X", "osoite": f"{B}/lista.m3u"}),
        ("PUT", f"/api/livetv/omat/kanavat/{uutiset}/yksityinen", {"yksityinen": False}),
        ("DELETE", f"/api/livetv/omat/kanavat/{uutiset}", None),
        ("POST", f"/api/livetv/omat/lahteet/{lid}/paivita", {}),
    ]:
        st, js, _ = j.api(metodi, polku, body, csrf=jc)
        check(f"lukossa {metodi} {polku.split('/omat/')[1]} = pin_required", st == 403 and (js or {}).get("error") == "pin_required", (st, js))
    check("lukossa mitään ei poistettu", psql("select count(*) from oma_kanava") == "2")

    print("Y5. Avaus")
    st, js, _ = avaa(j, jme, "9999")
    check("väärä PIN: yrityksiä jäljellä 4", st == 403 and js == {"error": "wrong_pin", "remaining": 4}, (st, js))
    st, js, _ = avaa(j, jme)
    check("oikea PIN avaa (30 min)", st == 200 and js["unlocked"] is True and js["until"], (st, js))
    check("väärien laskuri nollattu", psql("select vaarat from oma_yksityisyys") == "0")
    own, pc = kanavat(j)
    check("avattuna yksityinen taas listassa", pc["unlocked"] and len(own) == 2, (pc, own))
    st, lp, _ = play(j, jme, uutiset)
    check("toisto avattuna", st == 200 and lp["mode"] == "passthrough", (st, lp))
    st, _, raw = request(CORE, "GET", lp["url"])
    check("striimi ytimen kautta", st == 200 and b"#EXTM3U" in raw, st)
    lukitse(j, jme)
    st, _, raw = request(CORE, "GET", lp["url"])
    check("käynnissä oleva katselu ei katkea lukitukseen", st == 200, st)
    time.sleep(1.5)
    check("tilastoihin 'Yksityinen kanava', ei kanavan nimeä",
          psql(f"select laji || '|' || title from katselu where item_id = '{uutiset}' limit 1") == "suora|Yksityinen kanava",
          psql(f"select laji, title from katselu where item_id = '{uutiset}'"))
    check("tapahtumat lokissa", ydin_log_count("omat kanavat: yksityiset avattu") >= 1)

    print("Y6. Istunto ja profiili")
    avaa(j, jme)
    j2 = Browser()
    oidc_ctl("/_test/user", {"user": {"sub": "testi-sub-onni", "name": "Onni Testi", "email": "testi-sub-onni@example.test",
                                      "groups": ["role-user"], "matrix_localpart": None}, "reset_sso": True})
    j2.login()
    st, j2me, _ = j2.api("GET", "/api/me")
    j2.api("POST", "/api/session/profile", {"profileId": j2me["ownerId"]}, csrf=j2me["csrf"])
    own, pc = kanavat(j2)
    check("toinen selain samalla tilillä: lukossa", pc["available"] and not pc["unlocked"] and [c["name"] for c in own] == ["Testi Urheilu"], (pc, own))
    st, aikuinen, _ = j.api("POST", "/api/profiles", {"name": "Aikuinen", "kind": "adult", "avatarColor": "#2196f3"}, csrf=jc)
    st2, lapsi, _ = j.api("POST", "/api/profiles", {"name": "Lapsi", "kind": "child", "maxRating": "7", "liveTv": True,
                                                    "avatarColor": "#4caf50"}, csrf=jc)
    check("aikuinen ja lapsi luotu", st == 200 and st2 == 200, (st, st2))
    j.api("POST", "/api/session/profile", {"profileId": aikuinen["id"]}, csrf=jc)
    own, pc = kanavat(j)
    check("profiilin vaihto lukitsee", pc["available"] and not pc["unlocked"] and len(own) == 1, (pc, own))
    st, js, _ = avaa(j, jme)
    own, pc = kanavat(j)
    check("aikuinen avaa PIN-koodilla", st == 200 and pc["unlocked"] and len(own) == 2, (st, pc, own))
    st, js, _ = j.api("GET", "/api/livetv/omat")
    check("aikuinen ei silti hallitse (vain pääprofiili)", st == 403, st)
    j.api("POST", "/api/session/profile", {"profileId": lapsi["id"]}, csrf=jc)
    own, pc = kanavat(j)
    check("lapselle ei avausta eikä omia kanavia", own == [] and pc["available"] is False, (pc, own))
    st, js, _ = avaa(j, jme)
    check("lapsi ei voi avata (403)", st == 403, (st, js))
    j.api("POST", "/api/session/profile", {"profileId": jme["ownerId"]}, csrf=jc)
    own, pc = kanavat(j)
    check("pääprofiilikin lukossa vaihdon jälkeen", not pc["unlocked"] and len(own) == 1, (pc, own))

    print("Y7. Televisio")
    token = pair(j, jme)
    st, _ = tv("POST", "/api/session/profile", {"profileId": aikuinen["id"]}, token=token)
    check("televisio: aikuisen profiili", st == 200, st)
    st, js = tv("GET", "/api/livetv/channels", token=token)
    own = [c for c in js["channels"] if c.get("own")]
    check("televisio: lukossa, rivi näkyy", js["privateChannels"]["available"] and not js["privateChannels"]["unlocked"]
          and [c["name"] for c in own] == ["Testi Urheilu"], (js["privateChannels"], own))
    st, js = tv("POST", "/api/livetv/omat/yksityisyys/avaa", {"pin": PIN}, token=token)
    check("televisio: avaus PIN-koodilla", st == 200 and js["unlocked"], (st, js))
    st, js = tv("GET", "/api/livetv/channels", token=token)
    own = [c for c in js["channels"] if c.get("own")]
    check("televisio: yksityinen listassa", js["privateChannels"]["unlocked"] and own[0]["name"] == "Testi Uutiset" and own[0]["private"], own)
    own_j, pc = kanavat(j)
    check("selain pysyi lukossa televisiosta huolimatta", not pc["unlocked"], pc)
    st, js = tv("POST", f"/api/livetv/play/{uutiset}", {"caps": {}}, token=token)
    check("televisio: toisto", st == 200 and js["mode"] == "passthrough", (st, js))
    st, _ = tv("POST", "/api/livetv/omat/yksityisyys/lukitse", {}, token=token)
    st2, js = tv("GET", "/api/livetv/channels", token=token)
    check("televisio: lukitus", st == 204 and not js["privateChannels"]["unlocked"], (st, js["privateChannels"]))

    print("Y8. Arvailusuoja ja unohtunut PIN")
    for i in range(4):
        avaa(j, jme, "0000")
    st, js, _ = avaa(j, jme, "0000")
    check("viides väärä lukitsee (423)", st == 423 and js["error"] == "locked" and js["until"], (st, js))
    st, js, _ = avaa(j, jme)
    check("oikeakaan ei kelpaa lukossa", st == 423, (st, js))
    st, js = tv("POST", "/api/livetv/omat/yksityisyys/avaa", {"pin": PIN}, token=token)
    check("lukitus koskee koko tiliä (televisio)", st == 423, st)
    check("lukitus kirjattu", psql("select count(*) from audit_log where event = 'oma_yksityinen_lukitus'") == "1")
    st, js, _ = j.api("POST", "/api/livetv/omat/yksityisyys/pin", {"pin": "8642"}, csrf=jc)
    check("uusi PIN ilman vanhaa ja ilman uutta kirjautumista = pin_required", st == 403 and js["error"] == "pin_required", (st, js))
    r = Browser()
    oidc_ctl("/_test/user", {"user": {"sub": "testi-sub-onni", "name": "Onni Testi", "email": "testi-sub-onni@example.test",
                                      "groups": ["role-user"], "matrix_localpart": None}, "reset_sso": True})
    r.login(reauth=True)
    st, rme, _ = r.api("GET", "/api/me")
    r.api("POST", "/api/session/profile", {"profileId": rme["ownerId"]}, csrf=rme["csrf"])
    st, js, _ = r.api("POST", "/api/livetv/omat/yksityisyys/pin", {"pin": "8642"}, csrf=rme["csrf"])
    check("uusi kirjautuminen: uusi PIN ilman vanhaa", st == 200 and js["yksityisyys"]["auki"], (st, js and js.get("yksityisyys")))
    check("lukitus nollattu", psql("select coalesce(lukittu_asti::text, '-') || '|' || vaarat || '|' || lukituksia from oma_yksityisyys") == "-|0|0")
    check("yksityiset säilyivät", psql("select count(*) from oma_kanava where yksityinen") == "1")
    st, js, _ = avaa(j, jme, "8642")
    check("uusi PIN avaa", st == 200, st)

    print("Y9. PIN-koodin vaihto")
    st, js, _ = j.api("POST", "/api/livetv/omat/yksityisyys/pin", {"pin": PIN}, csrf=jc)
    check("vaihto ilman nykyistä = pin_required", st == 403 and js["error"] == "pin_required", (st, js))
    st, js, _ = j.api("POST", "/api/livetv/omat/yksityisyys/pin", {"pin": PIN, "nykyinen": "1111"}, csrf=jc)
    check("väärä nykyinen = wrong_pin", st == 403 and js["error"] == "wrong_pin", (st, js))
    st, js, _ = j.api("POST", "/api/livetv/omat/yksityisyys/pin", {"pin": PIN, "nykyinen": "8642"}, csrf=jc)
    check("vaihto nykyisellä", st == 200 and js["yksityisyys"]["auki"], (st, js and js.get("yksityisyys")))
    st, js, _ = avaa(j, jme, "8642")
    check("vanha PIN ei enää avaa", st == 403 and js["error"] == "wrong_pin", (st, js))
    avaa(j, jme)

    print("Y10. Yksityisinä lisäys ja Chromecast")
    st, js, _ = j.api("PUT", f"/api/livetv/omat/lahteet/{lid}/valinnat", {"lisaa": [3], "yksityisina": True}, csrf=jc)
    uusi = [x for x in js["kanavat"] if x["nimi"] == "Salattu"]
    check("lisätty suoraan yksityisenä", st == 200 and uusi and uusi[0]["yksityinen"] is True, (st, js))
    st, js, _ = a.api("POST", "/api/livetv/omat/lahteet", {"nimi": "Ainon lista", "osoite": f"{B}/lista.m3u"}, csrf=ame["csrf"])
    nl = js["id"]
    a.api("POST", "/api/livetv/omat/yksityisyys/pin", {"pin": "2580"}, csrf=ame["csrf"])
    st, js, _ = a.api("PUT", f"/api/livetv/omat/lahteet/{nl}/valinnat", {"lisaa": [0], "yksityisina": True}, csrf=ame["csrf"])
    nk = js["kanavat"][0]["id"]
    st, cl, _ = a.api("POST", "/api/cast/olohuone/play", {"channelId": nk}, csrf=ame["csrf"])
    sess = cl.get("session") if st == 200 else None
    check("Chromecast avattuna: tila 'Yksityinen kanava'", sess and sess["title"] == "Yksityinen kanava"
          and "/ext/" in (cast_state().get("media") or {}).get("contentId", ""), (st, cl))
    st, js, _ = a.api("GET", "/api/cast/olohuone")
    check("Chromecastin tilassa ei kanavan nimeä", st == 200 and "Testi Uutiset" not in json.dumps(js, ensure_ascii=False), js)
    a.api("POST", "/api/cast/olohuone/control", {"action": "stop"}, csrf=ame["csrf"])
    lukitse(a, ame)
    st, cl, _ = a.api("POST", "/api/cast/olohuone/play", {"channelId": nk}, csrf=ame["csrf"])
    check("Chromecast lukossa = 403", st == 403, (st, cl))

    print("Y13. Ei toistu -tieto ja vikailmoitus (beta.32)")
    salattu = uusi[0]["id"]
    own, pc = kanavat(j)
    sk = [c for c in own if c["id"] == salattu]
    check("kanavalistassa works=false ja syy", sk and sk[0].get("works") is False and "salattu" in (sk[0].get("problem") or ""), sk)
    ok = [c for c in own if c["name"] == "Testi Urheilu"]
    check("toimivalla kanavalla ei works-merkintää", ok and "works" not in ok[0], ok)
    st, js, _ = j.api("POST", "/api/ilmoitukset", {"category": "ei_ala", "page": f"/tv/{salattu}",
                                                  "context": {"soitin": {"kanava": {"id": salattu, "nimi": "Salattu"}, "vaihe": "error"}}}, csrf=jc)
    check("vikailmoitus vastaanotettu", st == 200, (st, js))
    check("ilmoitukseen ei yksityisen kanavan nimeä", psql("select context->'soitin'->'kanava'->>'nimi' from bug_report order by created_at desc limit 1") == "Yksityinen kanava",
          psql("select context->'soitin'->'kanava' from bug_report order by created_at desc limit 1"))
    st, js, _ = j.api("POST", "/api/ilmoitukset", {"category": "ei_ala", "page": f"/tv/{urheilu}",
                                                  "context": {"soitin": {"kanava": {"id": urheilu, "nimi": "Testi Urheilu"}}}}, csrf=jc)
    check("tavallisen kanavan nimi säilyy", psql("select context->'soitin'->'kanava'->>'nimi' from bug_report order by created_at desc limit 1") == "Testi Urheilu")

    print("Y11. Uudelleenkäynnistys lukitsee")
    avaa(j, jme)
    own, pc = kanavat(j)
    check("ennen: auki", pc["unlocked"], pc)
    ennen = ydin_log_count("Jellyfin valmiina")
    subprocess.run(["sh", "tools/testi/kaynnista.sh", "vain-ydin"], cwd=ROOT, check=True)
    end = time.time() + 40
    while ydin_log_count("Jellyfin valmiina") <= ennen and time.time() < end:
        time.sleep(0.3)
    own, pc = kanavat(j)
    check("jälkeen: lukossa, istunto voimassa", pc and pc["available"] and not pc["unlocked"] and len(own) == 1, (pc, own))

    print("Y12. PIN-koodin poisto")
    st, js, _ = j.api("POST", "/api/livetv/omat/yksityisyys/pin/poista", {}, csrf=jc)
    check("poisto ilman nykyistä = pin_required", st == 403 and js["error"] == "pin_required", (st, js))
    st, js, _ = j.api("POST", "/api/livetv/omat/yksityisyys/pin/poista", {"nykyinen": "0000"}, csrf=jc)
    check("poisto väärällä = wrong_pin", st == 403 and js["error"] == "wrong_pin", (st, js))
    st, js, _ = j.api("POST", "/api/livetv/omat/yksityisyys/pin/poista", {"nykyinen": PIN}, csrf=jc)
    check("poisto: pin=false, kaikki tavallisiksi", st == 200 and js["yksityisyys"]["pin"] is False
          and all(x["yksityinen"] is False for x in js["kanavat"]), (st, js))
    own, pc = kanavat(j2)
    check("toisessa selaimessa kaikki omat kanavat näkyvät", pc["available"] is False and len(own) == 3, (pc, own))
    check("Ainon PIN ennallaan (tilikohtainen)", psql("select count(*) from oma_yksityisyys") == "1")

    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: {FAILS}")
        sys.exit(1)
    print("Kaikki yksityisten kanavien testit läpi.")


if __name__ == "__main__":
    main()
