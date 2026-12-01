#!/usr/bin/env python3
"""Etätoiston lupakysely (beta.55, A-vaihe 1; päätös 9.–10.11.2026).

  L1. Toisen tilin televisio näkyy samassa verkossa; toisto kysyy luvan televisiosta (pyytäjä, nimi, "Salli aina"
      tarjolla); Salli kerran → toisto alkaa; seuraava toisto kysyy uudelleen
  L2. Hylkää → 403 "televisiossa hylättiin", ei toistokomentoa
  L3. Ei vastausta (DEPLEX_TV_LUPA_S=2) → 403 "televisiossa ei vastattu", televisioon lupa_peru
  L4. Toistoraja laskee myös kyselyt (6/min/televisio). Toinen pyyntö samaan aikaan → 409; vastaus väärältä televisiolta → 404; selaimelta → 403
  L5. Salli aina → kanta, ei enää kyselyä; Laitteet-listassa lupa; peruminen (vain omistaja) → kysely palaa
  L6. Oma tili ja DEPLEX_TV_CAST_ACCESS (ylläpitäjä) ilman kyselyä
  L7. Kioskitelevisio: kysely kaikille (myös asettajalle ja ylläpitäjälle), ei "Salli aina" (aina-vastaus = kerran,
      ei kantaan); kioski toistaa etätoiston tunnisteella, raportit menevät läpi
  L8. Audit-loki
Ajetaan puhtaaseen tietokantaan, ympäristössä DEPLEX_TV_PRESENT_S=3 ja DEPLEX_TV_LUPA_S=2 (aja_testit.sh).
"""
import os
import sys
import threading
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import FAILS, check, ydin_log_count  # noqa: E402
from etatoisto_testi import HDR, HOME_PHONE, HOME_TV, TestiTv, cast_play, devices, login_owner, mediatv, pair, psql, tv, user  # noqa: E402

UA45 = "MediaTV/0.1.0-beta.45 (Android 9; testi)"


def taustalla(f, *args):
    """Puhelimen toistopyyntö odottaa vastausta televisiosta: ajetaan taustalla."""
    out = {}

    def run():
        out["r"] = f(*args)

    t = threading.Thread(target=run, daemon=True)
    t.start()
    return t, out


def odota_komento(t, tyyppi, timeout=6):
    end = time.time() + timeout
    while time.time() < end:
        c = t.next(timeout=max(0.1, end - time.time()))
        if c and c.get("tyyppi") == tyyppi:
            return c
    return None


def vastaa(token, lupa_id, vastaus, ip=HOME_TV, ua=None):
    extra = {"User-Agent": ua} if ua else None
    st, js = tv("POST", "/api/laite/lupa", {"id": lupa_id, "vastaus": vastaus}, token=token, ip=ip, extra=extra)
    return st


def main():
    end = time.time() + 30
    while ydin_log_count("Jellyfin valmiina") < 1 and time.time() < end:
        time.sleep(0.3)

    user("testi-sub-aino", "Aino Testi", ["role-admin"])
    a, me = login_owner()
    user("testi-sub-hannu", "Hannu Testi", ["role-user"])
    h, hme = login_owner()
    user("testi-sub-jussa", "Eero Testi", ["role-user"])
    j, jme = login_owner()
    t1, d1 = pair(a, me, "Olohuoneen TV")
    st, lib, _ = a.api("GET", "/api/libraries")
    libs = {l["name"]: l["id"] for l in lib["libraries"]}
    st, movies, _ = a.api("GET", f"/api/items?parentId={libs['Elokuvat']}&limit=10")
    m1 = movies["items"][0]["id"]
    nimi1 = movies["items"][0]["name"]

    tv1 = TestiTv(t1)
    tv1.start()

    print("L1. Toisen tilin televisio ja Salli kerran")
    st, js = devices(h, HOME_PHONE)
    found = mediatv(js, "Olohuoneen TV")
    check("Hannu näkee Ainon television samassa verkossa", st == 200 and len(found) == 1, js)
    handle = found[0]["id"] if found else "mtv-puuttuu"
    check("muusta verkosta ei näy", mediatv(devices(h, "203.0.113.50")[1]) == [])
    t, out = taustalla(cast_play, h, hme, handle, {"itemId": m1})
    c = odota_komento(tv1, "lupa")
    check("televisioon lupakysely: pyytäjä, nimi, Salli aina tarjolla, aika",
          c and c["pyytaja"] == "Hannu Testi" and c["nimi"] == nimi1 and c["aina"] is True and c["aikaa"] == 2, c)
    check("puhelin odottaa vastausta", t.is_alive())
    check("vastaus: Salli kerran (204)", c and vastaa(t1, c["id"], "kerran") == 204)
    t.join(8)
    st, js, _ = out.get("r", (0, None, None))
    c2 = odota_komento(tv1, "toista")
    check("toisto alkaa Hannun nimissä", st == 200 and c2 and c2["pyytaja"] == "Hannu Testi", (st, js, c2))
    check("sama vastaus ei kelpaa toiseen kertaan (404)", c and vastaa(t1, c["id"], "kerran") == 404)
    t, out = taustalla(cast_play, h, hme, handle, {"itemId": m1})
    c = odota_komento(tv1, "lupa")
    check("Salli kerran ei jää voimaan: uusi kysely", c is not None, c)

    print("L2. Hylkää")
    check("vastaus: Hylkää (204)", c and vastaa(t1, c["id"], "hylkaa") == 204)
    t.join(8)
    st, js, _ = out.get("r", (0, None, None))
    check("puhelimelle 403 televisiossa hylättiin", st == 403 and js.get("message") == "televisiossa hylättiin", (st, js))
    check("ei toistokomentoa", odota_komento(tv1, "toista", timeout=1) is None)

    print("L3. Ei vastausta")
    t0 = time.time()
    st, js, _ = cast_play(h, hme, handle, {"itemId": m1})
    kesti = time.time() - t0
    check("puhelimelle 403 televisiossa ei vastattu (~2 s)", st == 403 and js.get("message") == "televisiossa ei vastattu" and 1.5 < kesti < 6,
          (st, js, round(kesti, 1)))
    c = odota_komento(tv1, "lupa", timeout=1)
    p = odota_komento(tv1, "lupa_peru", timeout=3)
    check("televisioon lupa_peru (ikkuna kiinni)", p and c and p["id"] == c["id"], (c, p))

    print("L4. Rajat")
    t, out = taustalla(cast_play, h, hme, handle, {"itemId": m1})
    c = odota_komento(tv1, "lupa")
    st, js, _ = cast_play(j, jme, handle, {"itemId": m1})
    check("toinen pyyntö samaan aikaan: 409", st == 409, (st, js))
    t2, d2 = pair(j, jme, "Eeron TV")
    check("vastaus toiselta televisiolta: 404", c and vastaa(t2, c["id"], "kerran") == 404)
    st, _, _ = a.api("POST", "/api/laite/lupa", {"id": c["id"] if c else "x", "vastaus": "kerran"}, csrf=me["csrf"])
    check("vastaus selaimesta: 403", st == 403, st)
    check("tuntematon vastaus: 400", c and vastaa(t1, c["id"], "ehkä") == 400)
    vastaa(t1, c["id"], "hylkaa")
    t.join(8)

    print("L5. Salli aina")
    # Toistoraja (6 komentoa minuutissa televisiota kohden) laskee myös kyselyt: oma televisio tälle osalle.
    tv1.stop()
    t1, d1 = pair(a, me, "Keittiön TV")
    tv1 = TestiTv(t1)
    tv1.start()
    handle = mediatv(devices(h, HOME_PHONE)[1], "Keittiön TV")[0]["id"]
    t, out = taustalla(cast_play, h, hme, handle, {"itemId": m1})
    c = odota_komento(tv1, "lupa")
    check("vastaus: Salli aina (204)", c and vastaa(t1, c["id"], "aina") == 204)
    t.join(8)
    check("toisto alkaa", out.get("r", (0,))[0] == 200 and odota_komento(tv1, "toista") is not None, out)
    check("kantaan lupa", psql(f"select count(*) from etatoisto_lupa where tv_session = '{d1}'") == "1")
    st, js, _ = cast_play(h, hme, handle, {"itemId": m1})
    check("seuraava toisto ilman kyselyä", st == 200 and odota_komento(tv1, "toista") is not None, (st, js))
    st, ls, _ = a.api("GET", "/api/laitteet")
    dev = next((d for d in ls["devices"] if d["id"] == d1), {})
    luvat = dev.get("luvat", [])
    check("Laitteet-listassa Hannun lupa", len(luvat) == 1 and luvat[0]["name"] == "Hannu Testi", dev)
    st, ls, _ = h.api("GET", "/api/laitteet")
    check("Hannun omassa listassa ei Ainon televisiota", all(d["id"] != d1 for d in ls["devices"]), ls)
    st, _, _ = h.api("DELETE", f"/api/laitteet/{d1}/luvat/{luvat[0]['accountId'] if luvat else 'x'}", csrf=hme["csrf"])
    check("vain television omistaja perii (404)", st == 404, st)
    st, _ = tv("DELETE", f"/api/laitteet/{d1}/luvat/{luvat[0]['accountId'] if luvat else 'x'}", token=t1)
    check("televisio ei peri (403)", st == 403, st)
    st, _, _ = a.api("DELETE", f"/api/laitteet/{d1}/luvat/{luvat[0]['accountId'] if luvat else 'x'}", csrf=me["csrf"])
    check("omistaja perii luvan", st == 200, st)
    t, out = taustalla(cast_play, h, hme, handle, {"itemId": m1})
    check("perumisen jälkeen kysely palaa", odota_komento(tv1, "lupa") is not None)
    t.join(5)

    print("L6. Ilman kyselyä")
    st, js, _ = cast_play(a, me, handle, {"itemId": m1})
    check("oma tili: suoraan toistoon", st == 200 and odota_komento(tv1, "toista") is not None, (st, js))
    tv2 = TestiTv(t2)
    tv2.start()
    jh = mediatv(devices(a, HOME_PHONE)[1], "Eeron TV")
    st, js, _ = cast_play(a, me, jh[0]["id"] if jh else "mtv-x", {"itemId": m1})
    check("ylläpitäjä (DEPLEX_TV_CAST_ACCESS) toisen tilin televisioon ilman kyselyä",
          st == 200 and odota_komento(tv2, "toista") is not None, (st, js))
    tv2.stop()

    print("L7. Kioskitelevisio")
    tv1.stop()
    # Hannun televisio (TV beta.45) kioskiin.
    st, js = tv("POST", "/api/laite/pariliitos", {"name": "Mökin TV"}, extra={"User-Agent": UA45})
    st2, _, _ = h.api("POST", "/api/laite/hyvaksy", {"code": js["code"], "approve": True}, csrf=hme["csrf"])
    st3, kj = tv("POST", "/api/laite/pariliitos/tila", {"poll": js["poll"]}, extra={"User-Agent": UA45})
    tk, dk = kj["token"], kj["deviceId"]
    st, js, _ = h.api("POST", f"/api/laitteet/{dk}/kioski", {"paalla": True}, csrf=hme["csrf"])
    check("Hannun televisio kioskissa", st == 200 and js.get("kioski") is True, (st, js))

    class KioskiTv(TestiTv):
        def loop(self):
            while self.running:
                st, js = tv("GET", "/api/laite/komennot?odota=3", token=self.token, ip=self.ip, extra={"User-Agent": UA45})
                self.statuses.append(st)
                if st == 200 and js and js.get("komento"):
                    self.q.put(js["komento"])
                elif st not in (200, 204):
                    time.sleep(0.3)

    kt = KioskiTv(tk)
    kt.start()
    check("kioski kuuntelee komentokanavaa", all(s in (200, 204) for s in kt.statuses), kt.statuses)
    kh = mediatv(devices(j, HOME_PHONE)[1], "Mökin TV")
    check("Eero näkee kioskitelevision samassa verkossa", len(kh) == 1)
    khandle = kh[0]["id"] if kh else "mtv-x"
    t, out = taustalla(cast_play, j, jme, khandle, {"itemId": m1})
    c = odota_komento(kt, "lupa")
    check("kioski: kysely, ei Salli aina", c and c["aina"] is False and c["pyytaja"] == "Eero Testi", c)
    check("kioski: aina-vastaus käy hyväksynnästä", c and vastaa(tk, c["id"], "aina", ua=UA45) == 204)
    t.join(8)
    ck = odota_komento(kt, "toista")
    check("kioski: toisto alkaa Eeron nimissä", out.get("r", (0,))[0] == 200 and ck and ck["pyytaja"] == "Eero Testi", (out, ck))
    check("kioski: ei pysyvää lupaa kantaan", psql(f"select count(*) from etatoisto_lupa where tv_session = '{dk}'") == "0")
    if ck:
        st, pb = tv("POST", f"/api/playback/{ck['itemId']}", {"caps": {}}, token=tk, extra={"User-Agent": UA45, HDR: ck["tunniste"]})
        check("kioski toistaa etätoiston tunnisteella (200)", st == 200 and pb and pb["url"].startswith("/stream/"), (st, pb))
        st, _ = tv("POST", "/api/playback/report", {"event": "start", "itemId": ck["itemId"], "positionTicks": 0,
                   "playSessionId": pb.get("playSessionId"), "mediaSourceId": pb.get("mediaSourceId"), "playMethod": pb.get("playMethod")},
                   token=tk, extra={"User-Agent": UA45, HDR: ck["tunniste"]})
        check("kioskin raportti (204)", st == 204, st)
        st, js = tv("GET", "/api/home", token=tk, extra={"User-Agent": UA45, HDR: ck["tunniste"]})
        check("tunniste ei avaa kioskista muita polkuja (403)", st == 403, (st, js))
        # beta.58: lähettäjän soitinasetukset ja etätoiston kohteen ohitukset kioskille (ei omaa profiilia).
        e = {"User-Agent": UA45, HDR: ck["tunniste"]}
        st, js = tv("GET", "/api/me/soitin", token=tk, extra=e)
        check("beta.58: kioski saa lähettäjän soitinasetukset (200)", st == 200 and isinstance(js, dict), (st, js))
        st, js = tv("GET", f"/api/items/{ck['itemId']}/segmentit", token=tk, extra=e)
        check("beta.58: kioski saa kohteen ohitukset (200)", st == 200 and "segments" in (js or {}), (st, js))
        st, js = tv("GET", "/api/items/0123456789abcdef0123456789abcdef/segmentit", token=tk, extra=e)
        check("beta.58: toisen kohteen ohitukset → 403", st == 403, (st, js))
        st, js = tv("GET", f"/api/items/{ck['itemId']}/trickplay", token=tk, extra=e)
        check("beta.58: esikatselukuvat eivät aukea tunnisteella (403)", st == 403, (st, js))
    t, out = taustalla(cast_play, h, hme, khandle, {"itemId": m1})
    c = odota_komento(kt, "lupa")
    check("kioski: myös asettaja (Hannu) saa kyselyn", c is not None and c["aina"] is False, c)
    vastaa(tk, c["id"], "hylkaa", ua=UA45) if c else None
    t.join(8)
    check("kioski: asettajan hylätty toisto 403", out.get("r", (0,))[0] == 403, out)
    t, out = taustalla(cast_play, a, me, khandle, {"itemId": m1})
    c = odota_komento(kt, "lupa")
    check("kioski: myös ylläpitäjä saa kyselyn", c is not None, c)
    vastaa(tk, c["id"], "kerran", ua=UA45) if c else None
    t.join(8)
    check("kioski: ylläpitäjän hyväksytty toisto", out.get("r", (0,))[0] == 200, out)
    kt.stop()

    print("L8. Audit-loki")
    rows = psql("select detail->>'vastaus' from audit_log where event = 'cast_lupa' order by id")
    check("vastaukset kirjattu", rows.split("\n")[:5] == ["kerran", "hylkaa", "ei_vastausta", "hylkaa", "aina"], rows)
    check("perumisen kirjaus", psql("select count(*) from audit_log where event = 'cast_lupa_peru'") == "1")
    check("salaisuus ei lokissa", ck is None or ydin_log_count(ck["tunniste"].split(".")[1]) == 0)

    print()
    if FAILS:
        print(f"VIRHEITÄ {len(FAILS)}: {FAILS}")
        sys.exit(1)
    print("Kaikki lupatestit OK")


if __name__ == "__main__":
    main()
