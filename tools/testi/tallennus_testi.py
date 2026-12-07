#!/usr/bin/env python3
"""Omien ja jaettujen kanavien tallennus (1.11.0, päätös 7.12.2026: A — Jellyfinin DVR tallentaa).

Ympäristössä DEPLEX_LIVETV_OMAT_TALLENNUS=2 (aja_testit.sh):
  R1. Viritin: Jellyfinissä "Omat kanavat (tallennus)" (m3u, http-osoite ytimeen, 2 viritintä)
  R2. Kanavalista: vain opaslähteelliset kanavat, tvg-id = oppaan avain, numerot 10000–, osoite ytimen sisäpolkuun;
      ilman opasta ei listalla; yksityinen kanava putoaa listalta
  R3. Kanavan avaus: 302 läpivientiin (tallennuksen allekirjoitus), soittolista → mediasoittolista → pala (0x47);
      sama allekirjoitus ei kelpaa muuhun kuin läpivientiin; tuntematon kanava 404
  R4. Jellyfin lukee listan: tallennuskanavat eivät näy kanavalistassa eikä oppaassa
  R5. Oppaassa omistajan ohjelmilla recordable; toinen tili ei näe eikä voi tallentaa (yksittäin tai sarjana)
  R6. Ajastus: oman ohjelman tallennus → timerId oppaassa ja kanavalistassa; ajastuslistassa oma kanava (own); toinen tili ei
      näe ajastusta eikä voi poistaa sitä (404); omistaja peruu
  R7. Tallenne: oman kanavan tallenne näkyy omistajalle, ei toiselle tilille (lista, poisto 404, tunnistushaku 404);
      jaettuna näkyy kaikille aikuisille; lapselle ei koskaan
  R8. Ylläpito: /api/admin/kanavalahteet → tallennus (käytössä, virittimet, kanavat, Jellyfinissä)
  R9. Sarjatallennus (1.12.0): sääntö oman ohjelman nimestä; vain uudet (kolme jaksoa, uusinnat ohitetaan); sama sarja
      uudelleen = sama sääntö; oppaassa seriesTimerId ja timerId; ajastuslistassa sarja; toinen tili ei näe eikä poista
  R10. Tunnistus sarjaksi: sarjasäännön tallenne ja Jellyfinin jakso → TMDb tv; korjaushaussa elokuvat ja sarjat;
      käsin elokuvaksi; tuntematon laji 400
  R11. Säännön poisto peruu tulevat ajastukset
Ilman ympäristömuuttujaa (TESTI_TALLENNUS_POIS=1):
  R0. Pois: ei viritintä, sisäpolut 404, ylläpidon tila "kaytossa": false, ohjelmissa ei recordable
"""
import json
import os
import sys
import time
import urllib.parse

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import CORE, FAILS, check, jf_ctl, jf_state, request, ydin_log_count  # noqa: E402
from omat_testi import B, channels, login, psql  # noqa: E402

EPG = ("127.0.0.1", 9800)


def odota(ehto, s=15):
    end = time.time() + s
    while time.time() < end:
        v = ehto()
        if v:
            return v
        time.sleep(0.3)
    return ehto()


def guide(b, extra=""):
    st, js, _ = b.api("GET", f"/api/livetv/guide?{'hours=6' if 'hours' not in extra else ''}{extra}")
    return st, js


def m3u():
    st, hd, raw = request(CORE, "GET", "/sisainen/tallennus/kanavat.m3u")
    return st, raw.decode(errors="replace")


def pohja():
    request(EPG, "POST", "/_test/reset", {}, {})
    j, jme = login("testi-sub-onni", "Onni Testi", ["role-user"])
    a, ame = login("testi-sub-aino", "Aino Testi", ["role-admin"], matrix="aino")
    jc, ac = jme["csrf"], ame["csrf"]
    st, js, _ = j.api("POST", "/api/livetv/omat/lahteet", {"nimi": "Testilista", "osoite": f"{B}/lista.m3u"}, csrf=jc)
    lid = js["id"]
    st, js, _ = j.api("PUT", f"/api/livetv/omat/lahteet/{lid}/valinnat", {"lisaa": [0, 1]}, csrf=jc)
    k = {x["nimi"]: x for x in js["kanavat"]}
    a.api("POST", "/api/admin/kanavalahteet/localhost/hyvaksy", {}, csrf=ac)
    return j, jme, a, ame, k["Testi Uutiset"]["id"], k["Testi Urheilu"]["id"]


def pois():
    print("R0. Tallennus pois")
    j, jme, a, ame, uutiset, _ = pohja()
    jc = jme["csrf"]
    j.api("PUT", f"/api/livetv/omat/kanavat/{uutiset}/opas", {"site": "testi.example", "siteId": "uutiset"}, csrf=jc)
    hosts = jf_state()["livetv"]["TunerHosts"]
    check("ei tallennusviritintä", not any("/sisainen/" in str(h.get("Url")) for h in hosts), hosts)
    st, _ = m3u()
    check("kanavalista 404", st == 404, st)
    st, _, _ = request(CORE, "GET", f"/sisainen/tallennus/{uutiset}/index.m3u8")
    check("kanavan avaus 404", st == 404, st)
    st, js, _ = a.api("GET", "/api/admin/kanavalahteet")
    check("ylläpito: kaytossa false", st == 200 and js["tallennus"] == {"kaytossa": False}, js.get("tallennus") if js else st)
    own = odota(lambda: next((c for c in channels(j) or [] if c["id"] == uutiset and c["now"]), None))
    check("ohjelmissa ei recordable", own is not None and "recordable" not in own["now"], own)


def main():
    end = time.time() + 30
    while ydin_log_count("Jellyfin valmiina") < 1 and time.time() < end:
        time.sleep(0.3)
    if os.environ.get("TESTI_TALLENNUS_POIS"):
        pois()
        print("OK" if not FAILS else f"VIRHEITÄ: {len(FAILS)}")
        sys.exit(1 if FAILS else 0)

    j, jme, a, ame, uutiset, urheilu = pohja()
    jc, ac = jme["csrf"], ame["csrf"]

    print("R1. Viritin")
    hosts = jf_state()["livetv"]["TunerHosts"]
    v = [h for h in hosts if h.get("Url") == "http://127.0.0.1:8080/sisainen/tallennus/kanavat.m3u"]
    check("Jellyfinissä tallennusviritin (m3u, 2)", len(v) == 1 and v[0]["Type"] == "m3u" and v[0]["TunerCount"] == 2
          and v[0]["FriendlyName"] == "Omat kanavat (tallennus)", hosts)

    print("R2. Kanavalista")
    st, l = m3u()
    check("ilman opasta lista on tyhjä", st == 200 and l.strip() == "#EXTM3U", (st, l))
    j.api("PUT", f"/api/livetv/omat/kanavat/{uutiset}/opas", {"site": "testi.example", "siteId": "uutiset"}, csrf=jc)
    j.api("PUT", f"/api/livetv/omat/kanavat/{urheilu}/opas", {"site": "testi.example", "siteId": "urheilu"}, csrf=jc)
    av_u = psql(f"select avain from oma_opas where kanava_id = '{uutiset}'")
    av_h = psql(f"select avain from oma_opas where kanava_id = '{urheilu}'")
    st, l = m3u()
    uid_u, uid_h = uutiset.replace("-", ""), urheilu.replace("-", "")
    check("kaksi kanavaa: tvg-id = avain, numerot 10000 ja 10001, sisäpolku", st == 200 and l.count("#EXTINF") == 2
          and f'tvg-id="{av_u}" tvg-chno="10000"' in l and f'tvg-id="{av_h}" tvg-chno="10001"' in l
          and f"http://127.0.0.1:8080/sisainen/tallennus/{uid_u}/index.m3u8" in l and ",Testi Uutiset\n" in l, l)
    nro = psql(f"select tallennus_nro from oma_kanava where id = '{uutiset}'")
    st, l2 = m3u()
    check("numero pysyy samana", nro == "10000" and l2 == l, (nro, l2))

    print("R3. Kanavan avaus")
    st, hd, _ = request(CORE, "GET", f"/sisainen/tallennus/{uid_u}/index.m3u8")
    loc = dict((k.lower(), v) for k, v in hd).get("location", "")
    check("302 läpivientiin", st == 302 and loc.startswith("/stream/v1.") and loc.endswith(f"/ext/{uid_u}/master.m3u8"), (st, loc))
    st, _, raw = request(CORE, "GET", loc)
    pl = raw.decode(errors="replace")
    token = loc.split("/")[2]
    check("master läpi (yksi laatu, suhteellinen osoite)", st == 200 and pl.count("#EXT-X-STREAM-INF") == 1 and "v1/index.m3u8" in pl, (st, pl))
    mpl = urllib.parse.urljoin(loc, next(r for r in pl.splitlines() if r and not r.startswith("#")))
    st, _, raw = request(CORE, "GET", mpl)
    media = raw.decode(errors="replace")
    pala = urllib.parse.urljoin(mpl, next((r for r in media.splitlines() if r and not r.startswith("#")), ""))
    check("mediasoittolista ytimen kautta", st == 200 and mpl.startswith(f"/stream/{token}/ext/{uid_u}/") and pala.startswith(f"/stream/{token}/ext/{uid_u}/"), (st, mpl, media))
    st, _, raw = request(CORE, "GET", pala)
    check("pala (MPEG-TS)", st == 200 and raw[:1] == b"\x47", (st, raw[:4]))
    st, _, _ = request(CORE, "GET", f"/stream/{token}/videos/{uid_u}/master.m3u8")
    check("tallennuksen allekirjoitus ei kelpaa muuhun (403)", st == 403, st)
    st, _, _ = request(CORE, "GET", "/sisainen/tallennus/00000000000000000000000000000000/index.m3u8")
    check("tuntematon kanava 404", st == 404, st)
    st, _, _ = request(CORE, "GET", "/sisainen/tallennus/ei-uuid/index.m3u8")
    check("kelvoton tunniste 404", st == 404, st)
    check("kanavan avaus lokissa", ydin_log_count("Jellyfin avasi kanavan tallennettavaksi") >= 1)

    print("R4. Jellyfin lukee listan")
    js = jf_ctl("/_test/lue_virittimet", {})
    check("Jellyfinissä kaksi tallennuskanavaa ohjelmineen", sorted(c["Number"] for c in js["kanavat"]) == ["10000", "10001"], js)
    st, cj, _ = j.api("GET", "/api/livetv/channels")
    nums = [c.get("number") for c in cj["channels"]]
    check("kanavalistassa ei tallennuskanavia", st == 200 and not any(n and n.isdigit() and int(n) >= 10000 for n in nums), nums)
    st, g = guide(j)
    gn = [c.get("number") for c in g["channels"]]
    jfids = {c["Id"] for c in js["kanavat"]}
    check("oppaassa ei tallennuskanavia eikä niiden ohjelmia", st == 200 and not any(n and n.isdigit() and int(n) >= 10000 for n in gn)
          and not any(p["channelId"] in jfids for p in g["programs"]), gn)

    print("R5. Opas")
    g = odota(lambda: (lambda r: r[1] if r[0] == 200 and any(p.get("own") and p["channelId"] == uutiset for p in r[1]["programs"]) else None)(guide(j)), 30)
    own = [p for p in (g or {}).get("programs", []) if p.get("own")]
    tulevat = [p for p in own if p["channelId"] == uutiset and time.time() < iso(p["start"])]
    check("omistajan omilla ohjelmilla recordable", len(own) > 0 and all(p.get("recordable") is True for p in own), own[:2])
    check("tulevia ohjelmia Uutisilla", len(tulevat) >= 2, own)
    st, ga = guide(a)
    check("toinen tili ei näe kanavia eikä ohjelmia", st == 200 and not any(p.get("own") for p in ga["programs"]), [p for p in ga["programs"] if p.get("own")][:2])
    p = tulevat[0]
    st, js, _ = a.api("POST", "/api/livetv/series-timers", {"programId": p["id"], "channelId": uutiset}, csrf=ac)
    check("toinen tili ei voi tallentaa sarjaa (400)", st == 400, (st, js))
    st, js, _ = j.api("POST", "/api/livetv/timers", {"programId": p["id"]}, csrf=jc)
    check("ilman kanavaa 400", st == 400, (st, js))
    st, js, _ = a.api("POST", "/api/livetv/timers", {"programId": p["id"], "channelId": uutiset}, csrf=ac)
    check("toinen tili ei voi ajastaa (400)", st == 400, (st, js))

    print("R6. Ajastus")
    st, js, _ = j.api("POST", "/api/livetv/timers", {"programId": p["id"], "channelId": uutiset}, csrf=jc)
    check("ajastus luotu, timerId", st == 200 and js["id"] == p["id"] and js["timerId"] and js["recordable"] is True, (st, js))
    tid = (js or {}).get("timerId")
    timers = jf_state()["timers"]
    jt = next((t for t in timers if t["Id"] == tid), None)
    check("Jellyfinin ajastus tallennuskanavalla samaan aikaan", jt is not None and jt["ChannelId"] in jfids
          and abs(iso(jt["StartDate"]) - iso(p["start"])) < 2, (jt, p["start"]))
    st, g = guide(j)
    gp = next((x for x in g["programs"] if x["id"] == p["id"] and x["channelId"] == uutiset), None)
    check("oppaassa timerId", gp is not None and gp["timerId"] == tid, gp)
    st, js, _ = j.api("GET", "/api/livetv/timers")
    t = next((x for x in js["timers"] if x["id"] == tid), None)
    check("ajastuslistassa oma kanava", st == 200 and t is not None and t["channelId"] == uid_u and t["own"] is True, js)
    st, js, _ = a.api("GET", "/api/livetv/timers")
    check("toinen tili ei näe ajastusta", st == 200 and not any(x["id"] == tid for x in js["timers"]), js)
    st, _, _ = a.api("DELETE", f"/api/livetv/timers/{tid}", csrf=ac)
    check("toinen tili ei voi poistaa (404)", st == 404, st)
    st, _, _ = j.api("DELETE", f"/api/livetv/timers/{tid}", csrf=jc)
    check("omistaja peruu", st == 204 and not any(x["Id"] == tid for x in jf_state()["timers"]), st)

    print("R7. Tallenne")
    rid = jf_ctl("/_test/livetv/recording", {"name": "Uutiset ohjelma (tallenne)", "channel": "oma-tallennus:10000",
                                             "path": "/tallenteet/Uutiset ohjelma.ts"})["Id"]
    rid_yle = jf_ctl("/_test/livetv/recording", {"name": "Ylen tallenne", "channel": "tv1", "path": "/tallenteet/Yle.ts"})["Id"]

    def nakyy(b):
        st, js, _ = b.api("GET", "/api/livetv/recordings")
        ids = [i["id"].replace("-", "") for i in (js or {}).get("items", [])]
        return rid.replace("-", "") in ids, rid_yle.replace("-", "") in ids

    check("omistaja näkee oman ja Ylen tallenteen", nakyy(j) == (True, True), nakyy(j))
    check("toinen tili näkee vain Ylen tallenteen", nakyy(a) == (False, True), nakyy(a))
    st, _, _ = a.api("DELETE", f"/api/livetv/recordings/{rid}", csrf=ac)
    check("toinen tili ei voi poistaa (404)", st == 404, st)
    st, _, _ = a.api("GET", f"/api/livetv/recordings/{rid}/tunnistus/haku?q=testi")
    check("toinen tili ei hae tunnistusta (404)", st in (404, 503) and st != 200, st)
    psql(f"update oma_kanava set jaettu = 'jaettu', jaettu_numero = 700 where id = '{uutiset}'")
    check("jaettuna toinen tili näkee", nakyy(a) == (True, True), nakyy(a))
    st, child, _ = a.api("POST", "/api/profiles", {"name": "Lapsi", "kind": "child", "maxRating": "7", "liveTv": True,
                                                   "avatarColor": "#4caf50"}, csrf=ac)
    a.api("POST", "/api/session/profile", {"profileId": child["id"]}, csrf=ac)
    check("lapsi ei näe oman kanavan tallennetta (jaettukaan)", nakyy(a)[0] is False, nakyy(a))
    a.api("POST", "/api/session/profile", {"profileId": ame["ownerId"]}, csrf=ac)
    psql(f"update oma_kanava set jaettu = 'ei', jaettu_numero = null where id = '{uutiset}'")
    st, _, _ = j.api("DELETE", f"/api/livetv/recordings/{rid}", csrf=jc)
    check("omistaja poistaa", st == 204 and nakyy(j)[0] is False, st)

    print("R2b. Yksityinen kanava putoaa listalta")
    psql(f"update oma_kanava set yksityinen = true where id = '{urheilu}'")
    st, l = m3u()
    check("yksityinen ei listalla", st == 200 and l.count("#EXTINF") == 1 and uid_h not in l, l)
    st, _, _ = request(CORE, "GET", f"/sisainen/tallennus/{uid_h}/index.m3u8")
    check("yksityisen kanavan avaus 404", st == 404, st)
    psql(f"update oma_kanava set yksityinen = false where id = '{urheilu}'")

    print("R8. Ylläpito")
    st, js, _ = a.api("GET", "/api/admin/kanavalahteet")
    t = (js or {}).get("tallennus", {})
    check("tila: käytössä, 2 viritintä, 2 kanavaa, 2 Jellyfinissä", st == 200 and t.get("kaytossa") is True and t.get("virittimia") == 2
          and t.get("kanavia") == 2 and t.get("jellyfinissa") == 2, t)

    sarjat(j, jme, a, ame, urheilu, uid_h)

    print("OK" if not FAILS else f"VIRHEITÄ: {len(FAILS)}")
    sys.exit(1 if FAILS else 0)


def sarjat(j, jme, a, ame, urheilu, uid_h):
    jc, ac = jme["csrf"], ame["csrf"]
    print("R9. Sarjatallennus (1.12.0)")
    st, js, _ = j.api("PUT", f"/api/livetv/omat/kanavat/{urheilu}/opas", {"site": "pluto.tv", "siteId": "kotikokki", "lang": "fi"}, csrf=jc)
    check("Urheilulle sarjaopas", st == 200, (st, js))

    def kotikokit():
        st, g = guide(j, "&hours=24")
        if st != 200:
            return None
        kk = [p for p in g["programs"] if p.get("own") and p["channelId"] == urheilu and p["name"] == "Kotikokki" and iso(p["start"]) > time.time() + 120]
        return kk if len(kk) >= 6 else None

    kk = odota(kotikokit, 40)
    check("oppaassa tulevia Kotikokkeja", kk is not None and len(kk) >= 6, kk)
    jk = jf_ctl("/_test/lue_virittimet", {})
    jf_h = next((c["Id"] for c in jk["kanavat"] if c["Number"] == "10001"), None)
    p = kk[0]
    st, js, _ = j.api("POST", "/api/livetv/series-timers", {"programId": p["id"]}, csrf=jc)
    check("ilman kanavaa 400", st == 400, (st, js))
    st, js, _ = j.api("POST", "/api/livetv/series-timers", {"programId": p["id"], "channelId": urheilu}, csrf=jc)
    sid = (js or {}).get("seriesTimerId") or ""
    check("sääntö luotu (oma-…), ensimmäinen lähetys ajastettu", st == 200 and sid.startswith("oma-") and len(sid) == 36 and js["timerId"], (st, js))

    def ajastukset():
        return [t for t in jf_state()["timers"] if t["ChannelId"] == jf_h]

    t1 = ajastukset()
    check("vain uudet: kolme jaksoa (A, B, C) ajastettu, uusinnat ohitettu", len(t1) == 3 and all(t["Name"] == "Kotikokki" for t in t1), [(t["Name"], t["StartDate"]) for t in t1])
    check("uusinnat kirjattu", int(psql("select count(*) from oma_sarjasaanto_ajastus where tila = 'uusinta'") or 0) >= 3,
          psql("select tila, count(*) from oma_sarjasaanto_ajastus group by tila"))
    st, js, _ = j.api("POST", "/api/livetv/series-timers", {"programId": kk[1]["id"], "channelId": urheilu}, csrf=jc)
    check("sama sarja uudelleen = sama sääntö, ei lisäajastuksia", st == 200 and js["seriesTimerId"] == sid and len(ajastukset()) == 3, (js, len(ajastukset())))
    st, g = guide(j, "&hours=24")
    omat_kk = [x for x in g["programs"] if x.get("own") and x["channelId"] == urheilu and x["name"] == "Kotikokki" and iso(x["start"]) > time.time() + 120]
    check("oppaassa Kotikokeilla sääntö, kolmella ajastus", all(x["seriesTimerId"] == sid for x in omat_kk) and sum(1 for x in omat_kk if x["timerId"]) == 3,
          [(x["start"], x["timerId"], x["seriesTimerId"]) for x in omat_kk])
    valissa = [x for x in g["programs"] if x.get("own") and x["channelId"] == urheilu and x["name"].startswith("Välissä")]
    check("muilla ohjelmilla ei sääntöä", valissa and all(not x.get("seriesTimerId") for x in valissa))
    st, js, _ = j.api("GET", "/api/livetv/timers")
    sr = next((x for x in js["seriesTimers"] if x["id"] == sid), None)
    check("ajastuslistassa sarja (oma, kanava, 3 tulevaa)", sr is not None and sr["own"] is True and sr["channelId"] == uid_h and sr["upcoming"] == 3 and sr["name"] == "Kotikokki", js["seriesTimers"])
    st, js, _ = a.api("GET", "/api/livetv/timers")
    check("toinen tili ei näe sääntöä", not any(x["id"] == sid for x in js["seriesTimers"]), js["seriesTimers"])
    st, _, _ = a.api("DELETE", f"/api/livetv/series-timers/{sid}", csrf=ac)
    check("toinen tili ei voi poistaa (404)", st == 404, st)

    print("R10. Tunnistus sarjaksi")
    rid = jf_ctl("/_test/livetv/recording", {"name": "Kotikokki", "channel": "oma-tallennus:10001", "path": "/tallenteet/Other/Kotikokki.ts"})["Id"]
    rid2 = jf_ctl("/_test/livetv/recording", {"name": "Top Gun: Maverick", "kind": "Episode", "channel": "tv1", "path": "/tallenteet/Series/TG.ts"})["Id"]

    def tunnistus(r):
        j.api("GET", "/api/livetv/recordings")
        return psql(f"select laji || '|' || coalesce(tmdb_id::text, '') from tallenne_tunnistus where item_id = '{r.replace('-', '')}'") or None

    check("oman kanavan sarjasäännön tallenne = sarja (Kotikokki, TMDb tv 7001)", odota(lambda: tunnistus(rid), 20) == "tv|7001", tunnistus(rid))
    check("Jellyfinin jakso = sarja, vaikka samanniminen elokuva on olemassa (613009)", odota(lambda: tunnistus(rid2), 20) == "tv|613009", tunnistus(rid2))
    st, it, _ = j.api("GET", f"/api/items/{rid}")
    check("kohteessa laji tv ja sarjan nimi", st == 200 and it["tallenne"]["laji"] == "tv" and it["name"] == "Kotikokki" and it.get("tunnistusLaji") == "tv", (st, (it or {}).get("tallenne")))
    st, js, _ = j.api("GET", f"/api/livetv/recordings/{rid2}/tunnistus/haku?q=top%20gun")
    tyypit = {(r["type"], r["tmdbId"]) for r in (js or {}).get("tulokset", [])}
    check("korjaushaussa elokuvat ja sarjat", st == 200 and ("movie", 613001) in tyypit and ("series", 613009) in tyypit, js)
    st, js, _ = j.api("PUT", f"/api/livetv/recordings/{rid2}/tunnistus", {"tmdbId": 613001, "laji": "movie"}, csrf=jc)
    check("käsin elokuvaksi", st == 200 and js["laji"] == "movie" and tunnistus(rid2) == "movie|613001", (st, js))
    st, js, _ = j.api("PUT", f"/api/livetv/recordings/{rid2}/tunnistus", {"tmdbId": 613009, "laji": "kirja"}, csrf=jc)
    check("tuntematon laji 400", st == 400, st)

    print("R11. Säännön poisto")
    st, _, _ = j.api("DELETE", f"/api/livetv/series-timers/{sid}", csrf=jc)
    check("omistaja poistaa: tulevat ajastukset perutaan", st == 204 and ajastukset() == [], (st, ajastukset()))
    st, js, _ = j.api("GET", "/api/livetv/timers")
    check("sääntö poissa listasta", not any(x["id"] == sid for x in js["seriesTimers"]), js["seriesTimers"])
    st, g = guide(j, "&hours=24")
    check("oppaassa ei enää sääntöä", not any(x.get("seriesTimerId") == sid for x in g["programs"]))
    st, _, _ = j.api("DELETE", "/api/livetv/series-timers/oma-zz", csrf=jc)
    check("kelvoton säännön tunniste 404", st == 404, st)


def iso(s):
    from datetime import datetime
    s = s.replace("Z", "+00:00")
    if "." in s:
        a, b = s.split(".", 1)
        frac, tz = b[:b.index("+")] if "+" in b else b, b[b.index("+"):] if "+" in b else ""
        s = a + "." + frac[:6] + tz
    return datetime.fromisoformat(s).timestamp()


if __name__ == "__main__":
    main()
