#!/usr/bin/env python3
"""Jaetut omat kanavat (beta.37, päätös 2.11.2026: P1 A omistaja ehdottaa ja ylläpitäjä hyväksyy, P2 A aikuisille).

  J1. Pohja: Onnin lista, kaksi kanavaa, palvelin hyväksytty; yhteenvedossa jako.tila = ei
  J2. Ehdotus: Onni jakaa Uutiset → odottaa; ei näy Ainolle; toisto Ainolta 404; Matrix-ilmoitus ylläpitäjälle;
      yksityistä ei voi jakaa (400); toisen tilin kanavaa ei voi jakaa (404); lapsi/aikuinen ei hallitse (403)
  J3. Hyväksyntä: ei-ylläpitäjä 403; Aino hyväksyy → jaettu, numero 700; Ainon kanavalistassa ryhmä shared, owner
      "Onni Testi", toisto läpivientinä toimii; opas-välilehdellä ei ennen opaslähdettä; Onnin rivillä sharedByMe + 700
  J4. Opas seuraa: Onni valitsee oppaan → Aino näkee nyt-ohjelman jaetulla kanavalla ja kanavan opas-välilehdellä
  J5. Lapsen profiili ei näe jaettuja; aikuisen profiili näkee
  J6. Ylläpitäjän oma kanava jaetaan heti numerolla 701; ylläpidon lista (2 jaettua, 0 odottaa)
  J7. Yksityiseksi merkintä poistaa jaon; numero vapautuu ja seuraava jako saa 700 uudelleen
  J8. Hylkäys syineen → omistaja näkee syyn, kanava ei näy; uusi ehdotus odottaa; omistajan peruutus → ei
  J9. Ylläpitäjän "Poista jako" jaetulta kanavalta → katoaa heti; kanavan poisto poistaa jaon (numero vapaa)
Ajetaan puhtaaseen tietokantaan (aja_testit.sh).
"""
import json
import os
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import CORE, FAILS, check, request, ydin_log_count  # noqa: E402
from omat_testi import B, channels, login, mx, play, psql  # noqa: E402


def jaot(a):
    st, js, _ = a.api("GET", "/api/admin/kanavalahteet")
    return st, (js or {}).get("jaot", {})


def kanava(b, cid):
    st, js, _ = b.api("GET", "/api/livetv/omat")
    return next((k for k in (js or {}).get("kanavat", []) if k["id"] == cid), None)


def odota(ehto, s=12):
    end = time.time() + s
    while time.time() < end:
        v = ehto()
        if v:
            return v
        time.sleep(0.3)
    return ehto()


def main():
    end = time.time() + 30
    while ydin_log_count("Jellyfin valmiina") < 1 and time.time() < end:
        time.sleep(0.3)
    request(("127.0.0.1", 9500), "POST", "/_test/reset", {}, {})
    request(("127.0.0.1", 9500), "POST", "/_test/user", {}, {"user": "@aino:example.test"})

    print("J1. Pohja")
    j, jme = login("testi-sub-onni", "Onni Testi", ["role-user"])
    a, ame = login("testi-sub-aino", "Aino Testi", ["role-admin"], matrix="aino")
    jc, ac = jme["csrf"], ame["csrf"]
    st, js, _ = j.api("POST", "/api/livetv/omat/lahteet", {"nimi": "Testilista", "osoite": f"{B}/lista.m3u"}, csrf=jc)
    lid = js["id"]
    st, js, _ = j.api("PUT", f"/api/livetv/omat/lahteet/{lid}/valinnat", {"lisaa": [0, 1]}, csrf=jc)
    k = {x["nimi"]: x for x in js["kanavat"]}
    uutiset, urheilu = k["Testi Uutiset"]["id"], k["Testi Urheilu"]["id"]
    a.api("POST", "/api/admin/kanavalahteet/localhost/hyvaksy", {}, csrf=ac)
    check("pohja: jako.tila = ei", all(x["jako"]["tila"] == "ei" and x["jako"]["numero"] is None for x in js["kanavat"]), js["kanavat"][0].get("jako"))
    check("pohja: Ainolla ei omia eikä jaettuja", channels(a) == [], channels(a))

    print("J2. Ehdotus")
    st, js, _ = j.api("PUT", f"/api/livetv/omat/kanavat/{uutiset}/jako", {"jaa": True}, csrf=jc)
    kk = kanava(j, uutiset)
    check("Onni ehdottaa: odottaa, ei numeroa", st == 200 and kk["jako"]["tila"] == "odottaa" and kk["jako"]["numero"] is None and kk["jako"]["pyydetty"], kk["jako"])
    check("ei vielä Ainon listassa", not any(c.get("shared") for c in channels(a) or []), channels(a))
    st, _, _ = play(a, ame, uutiset)
    check("Aino ei voi toistaa odottavaa (404)", st == 404, st)
    viestit = odota(lambda: [m for m in mx()["messages"] if "jakoa kaikille ehdotetaan" in json.dumps(m, ensure_ascii=False)] or None, 8) or []
    teksti = json.dumps(viestit[:1], ensure_ascii=False)
    check("Matrix-ilmoitus ylläpitäjälle (nimi, omistaja, linkki)", len(viestit) == 1 and "Testi Uutiset" in teksti and "Onni Testi" in teksti
          and "/asetukset#kanavalahteet" in teksti, viestit)
    merkitty = odota(lambda: psql(f"select jaettu_matrix_ilmoitettu_at is not null from oma_kanava where id = '{uutiset}'") == "t" or None, 5)
    check("ilmoitus merkitty lähetetyksi", bool(merkitty), merkitty)
    j.api("POST", "/api/livetv/omat/yksityisyys/pin", {"pin": "4321"}, csrf=jc)
    st, js, _ = j.api("PUT", f"/api/livetv/omat/kanavat/{urheilu}/yksityinen", {"yksityinen": True}, csrf=jc)
    st, js, _ = j.api("PUT", f"/api/livetv/omat/kanavat/{urheilu}/jako", {"jaa": True}, csrf=jc)
    check("yksityistä ei voi jakaa (400)", st == 400 and "yksityis" in json.dumps(js, ensure_ascii=False), (st, js))
    j.api("PUT", f"/api/livetv/omat/kanavat/{urheilu}/yksityinen", {"yksityinen": False}, csrf=jc)
    st, _, _ = a.api("PUT", f"/api/livetv/omat/kanavat/{uutiset}/jako", {"jaa": True}, csrf=ac)
    check("toisen tilin kanavaa ei voi jakaa (404)", st == 404, st)
    st, lapsi, _ = j.api("POST", "/api/profiles", {"name": "Lapsi", "kind": "child", "maxRating": "7", "liveTv": True, "avatarColor": "#4caf50"}, csrf=jc)
    st2, aikuinen, _ = j.api("POST", "/api/profiles", {"name": "Aikuinen", "kind": "adult", "avatarColor": "#2196f3"}, csrf=jc)
    check("lapsen ja aikuisen profiilit (pohja)", st == 200 and st2 == 200, (st, st2))

    print("J3. Hyväksyntä")
    st, _, _ = j.api("POST", f"/api/admin/kanavalahteet/jaot/{uutiset}/hyvaksy", {}, csrf=jc)
    check("ei-ylläpitäjä ei voi hyväksyä (403)", st == 403, st)
    st, jt = jaot(a)
    check("ylläpidon lista: 1 odottaa, omistaja ja palvelin", st == 200 and jt["odottaa"] == 1 and jt["kanavat"][0]["omistaja"] == "Onni Testi"
          and jt["kanavat"][0]["palvelinTila"] == "hyvaksytty" and jt["numerot"] == {"alku": 700, "loppu": 799}, jt)
    st, _, _ = a.api("POST", f"/api/admin/kanavalahteet/jaot/{uutiset}/hyvaksy", {}, csrf=ac)
    check("ylläpitäjä hyväksyy (204)", st == 204, st)
    kk = kanava(j, uutiset)
    check("omistajalla: jaettu, numero 700", kk["jako"]["tila"] == "jaettu" and kk["jako"]["numero"] == 700, kk["jako"])
    own_j = next(c for c in channels(j) if c["id"] == uutiset)
    check("omistajan kanavalistassa sharedByMe ja 700, oma numero 500", own_j.get("sharedByMe") is True and own_j.get("sharedNumber") == "700" and own_j["number"] == "500", own_j)
    na = [c for c in channels(a) or [] if c.get("shared")]
    check("Ainon listassa jaettu kanava: numero 700, owner Onni Testi, own-lippu", len(na) == 1 and na[0]["number"] == "700" and na[0]["owner"] == "Onni Testi"
          and na[0]["name"] == "Testi Uutiset" and na[0]["own"] is True and na[0]["id"] == uutiset, na)
    st, js, _ = play(a, ame, uutiset)
    check("Aino toistaa jaettua kanavaa läpivientinä", st == 200 and js.get("mode") == "passthrough", (st, js))
    st, js, _ = a.api("GET", "/api/livetv/guide?hours=6")
    check("opas-välilehti: jaettu kanava ei näy ennen opaslähdettä", st == 200 and not any(c.get("shared") for c in js["channels"]))

    print("J4. Opas seuraa kanavaa")
    st, js, _ = j.api("PUT", f"/api/livetv/omat/kanavat/{uutiset}/opas", {"site": "nhl.com", "siteId": "network"}, csrf=jc)
    check("omistaja valitsee oppaan", st == 200, (st, js))
    jaettu = odota(lambda: next((c for c in channels(a) or [] if c.get("shared") and c["now"]), None), 20)
    check("Aino näkee nyt-ohjelman jaetulla kanavalla", jaettu is not None and jaettu["now"]["name"].startswith("NHL Network"), jaettu)
    st, js, _ = a.api("GET", "/api/livetv/guide?hours=6")
    jo = next((c for c in js["channels"] if c.get("shared") and c["id"] == uutiset), None)
    check("Ainon opas-välilehdellä jaettu kanava ohjelmineen", st == 200 and jo is not None and jo["number"] == "700"
          and any(p["channelId"] == uutiset for p in js["programs"]), (jo, len(js["programs"])))

    print("J5. Lapsi ja aikuinen")
    j.api("POST", "/api/session/profile", {"profileId": lapsi["id"]}, csrf=jc)
    st, js, _ = j.api("GET", "/api/livetv/channels")
    check("lapsi: ei jaettuja eikä omia", st != 200 or not any(c.get("own") for c in js["channels"]), st)
    st, _, _ = j.api("PUT", f"/api/livetv/omat/kanavat/{uutiset}/jako", {"jaa": False}, csrf=jc)
    check("lapsi ei hallitse jakoa (403)", st == 403, st)
    j.api("POST", "/api/session/profile", {"profileId": aikuinen["id"]}, csrf=jc)
    st, _, _ = j.api("PUT", f"/api/livetv/omat/kanavat/{uutiset}/jako", {"jaa": False}, csrf=jc)
    check("aikuinen (ei pääprofiili) ei hallitse jakoa (403)", st == 403, st)
    j.api("POST", "/api/session/profile", {"profileId": jme["ownerId"]}, csrf=jc)
    # Ainon tilille lapsi: jaettu ei näy.
    st, nl, _ = a.api("POST", "/api/profiles", {"name": "NLapsi", "kind": "child", "maxRating": "7", "liveTv": True, "avatarColor": "#4caf50"}, csrf=ac)
    a.api("POST", "/api/session/profile", {"profileId": nl["id"]}, csrf=ac)
    st, js, _ = a.api("GET", "/api/livetv/channels")
    check("Ainon lapsiprofiili: ei jaettuja", st != 200 or not any(c.get("shared") for c in js["channels"]), st)
    st, _, _ = play(a, ame, uutiset)
    check("Ainon lapsiprofiili ei toista jaettua (404)", st == 404, st)
    a.api("POST", "/api/session/profile", {"profileId": ame["ownerId"]}, csrf=ac)

    print("J6. Ylläpitäjän oma kanava")
    st, js, _ = a.api("POST", "/api/livetv/omat/lahteet", {"nimi": "Ainon lista", "osoite": f"{B}/lista.m3u"}, csrf=ac)
    st, js, _ = a.api("PUT", f"/api/livetv/omat/lahteet/{js['id']}/valinnat", {"lisaa": [1]}, csrf=ac)
    nk = js["kanavat"][0]["id"]
    st, js, _ = a.api("PUT", f"/api/livetv/omat/kanavat/{nk}/jako", {"jaa": True}, csrf=ac)
    kk = kanava(a, nk)
    check("ylläpitäjän kanava jaettu heti numerolla 701", st == 200 and kk["jako"]["tila"] == "jaettu" and kk["jako"]["numero"] == 701, kk["jako"])
    jj = [c for c in channels(j) or [] if c.get("shared")]
    check("Onni näkee Ainon kanavan 701, ei omaansa jaettuna", len(jj) == 1 and jj[0]["number"] == "701" and jj[0]["owner"] == "Aino Testi", jj)
    st, jt = jaot(a)
    check("ylläpidon lista: 2 jaettua, 0 odottaa", jt["odottaa"] == 0 and sorted(x["numero"] for x in jt["kanavat"]) == [700, 701], jt["kanavat"])

    print("J7. Yksityiseksi → jako pois, numero vapautuu")
    j.api("POST", "/api/livetv/omat/yksityisyys/avaa", {"pin": "4321"}, csrf=jc)
    st, js, _ = j.api("PUT", f"/api/livetv/omat/kanavat/{uutiset}/yksityinen", {"yksityinen": True}, csrf=jc)
    kk = kanava(j, uutiset)
    check("yksityinen → jako ei", st == 200 and kk["jako"]["tila"] == "ei" and kk["jako"]["numero"] is None, kk["jako"])
    check("Ainon listasta kadonnut", not any(c.get("shared") and c["id"] == uutiset for c in channels(a) or []), channels(a))
    j.api("PUT", f"/api/livetv/omat/kanavat/{uutiset}/yksityinen", {"yksityinen": False}, csrf=jc)
    st, js, _ = j.api("PUT", f"/api/livetv/omat/kanavat/{urheilu}/jako", {"jaa": True}, csrf=jc)
    st, _, _ = a.api("POST", f"/api/admin/kanavalahteet/jaot/{urheilu}/hyvaksy", {}, csrf=ac)
    kk = kanava(j, urheilu)
    check("seuraava jako saa vapautuneen numeron 700", kk["jako"]["tila"] == "jaettu" and kk["jako"]["numero"] == 700, kk["jako"])

    print("J8. Hylkäys ja peruutus")
    st, js, _ = j.api("PUT", f"/api/livetv/omat/kanavat/{uutiset}/jako", {"jaa": True}, csrf=jc)
    st, _, _ = a.api("POST", f"/api/admin/kanavalahteet/jaot/{uutiset}/hylkaa", {"syy": "Ei sovi perheelle"}, csrf=ac)
    kk = kanava(j, uutiset)
    check("hylätty syineen", st == 204 and kk["jako"]["tila"] == "hylatty" and kk["jako"]["syy"] == "Ei sovi perheelle" and kk["jako"]["numero"] is None, kk["jako"])
    check("hylätty ei näy Ainolle", not any(c.get("shared") and c["id"] == uutiset for c in channels(a) or []))
    st, js, _ = j.api("PUT", f"/api/livetv/omat/kanavat/{uutiset}/jako", {"jaa": True}, csrf=jc)
    kk = kanava(j, uutiset)
    check("uusi ehdotus hylkäyksen jälkeen → odottaa", kk["jako"]["tila"] == "odottaa" and kk["jako"]["syy"] is None, kk["jako"])
    st, js, _ = j.api("PUT", f"/api/livetv/omat/kanavat/{uutiset}/jako", {"jaa": False}, csrf=jc)
    kk = kanava(j, uutiset)
    check("omistajan peruutus → ei", st == 200 and kk["jako"]["tila"] == "ei", kk["jako"])

    print("J9. Ylläpitäjän poisto ja kanavan poisto")
    st, _, _ = a.api("POST", f"/api/admin/kanavalahteet/jaot/{urheilu}/hylkaa", {}, csrf=ac)
    check("ylläpitäjä poistaa jaon jaetulta (204)", st == 204 and not any(c.get("shared") and c["id"] == urheilu for c in channels(a) or []), st)
    st, _, _ = a.api("DELETE", f"/api/livetv/omat/kanavat/{nk}", csrf=ac)
    check("kanavan poisto vie jaon mukanaan", st == 204 and psql("select count(*) from oma_kanava where jaettu_numero is not null") == "0")
    check("Onnilla ei enää jaettuja", not any(c.get("shared") for c in channels(j) or []), channels(j))
    check("tapahtumat lokissa", ydin_log_count("jaetut kanavat: ylläpitäjän päätös") >= 4 and ydin_log_count("omat kanavat: jakoa ehdotettu") >= 3)

    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: {FAILS}")
        sys.exit(1)
    print("Kaikki jaettujen kanavien testit läpi.")


if __name__ == "__main__":
    main()
