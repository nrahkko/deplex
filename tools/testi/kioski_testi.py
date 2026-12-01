#!/usr/bin/env python3
"""Kioskitila (beta.52, päätös 9.11.2026) testi-OIDC:tä ja testi-Jellyfiniä vasten.

Ajetaan puhtaaseen tietokantaan (aja_testit.sh). Käy läpi: kioskin kytkentä omalle televisiolle (vain pääprofiili,
vain TV beta.44+), kioskin rajaus (vain suora TV, ei omia kanavia, ei tilin tietoja), antennikanavien raja
kioskeille, Kirjaudu kioskista (vierasistunto, kioskitunniste säilyy, tyhjäkäynti 2 h), kioskin poisto,
pääkäyttäjän Liitetyt laitteet (vain role-admin + pääprofiili, muutokset tuoreella kirjautumisella) ja audit-loki.
"""
import json
import os
import subprocess
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import CORE, FAILS, Browser, check, jf_state, oidc_ctl, request  # noqa: E402

UA44 = "MediaTV/0.1.0-beta.44 (Android 9; testi)"
UA43 = "MediaTV/0.1.0-beta.43 (Android 9; testi)"


def psql(sql):
    out = subprocess.run(["su", "postgres", "-c", f"psql -d media -At -c \"{sql}\""], capture_output=True, text=True)
    return out.stdout.strip()


def tv(method, path, body=None, token=None, ua=UA44, extra=None):
    h = {"Accept": "application/json", "X-Real-Ip": "203.0.113.9", "User-Agent": ua}
    if token:
        h["Authorization"] = f"Bearer {token}"
    h.update(extra or {})
    st, hd, raw = request(CORE, method, path, h, body)
    try:
        js = json.loads(raw) if raw else None
    except ValueError:
        js = None
    return st, js


def kirjaudu(sub, name, groups):
    oidc_ctl("/_test/user", {"user": {"sub": sub, "name": name, "groups": groups}, "reset_sso": True})
    b = Browser()
    b.login()
    st, me, _ = b.api("GET", "/api/me")
    b.api("POST", "/api/session/profile", {"profileId": me["ownerId"]}, csrf=me["csrf"])
    st, me, _ = b.api("GET", "/api/me")
    return b, me


def liita(b, me, nimi, ua=UA44, token=None):
    """Televisio aloittaa pariliitoksen (kioskista: oma tunniste mukana), selain hyväksyy, televisio noutaa."""
    st, js = tv("POST", "/api/laite/pariliitos", {"name": nimi}, token=token, ua=ua)
    assert st == 200, (st, js)
    st, d, _ = b.api("POST", "/api/laite/hyvaksy", {"code": js["code"], "approve": True}, csrf=me["csrf"])
    assert st == 200, (st, d)
    st, t = tv("POST", "/api/laite/pariliitos/tila", {"poll": js["poll"]}, ua=ua)
    assert st == 200, (st, t)
    return t


def laite(b, did):
    st, js, _ = b.api("GET", "/api/laitteet")
    return next((d for d in js["devices"] if d["id"] == did), None)


CAPS = {"webm": False, "vp9": False, "hevc": False}


def main():
    print("K1. Kolme tiliä: Aino (pääkäyttäjä), Mikko ja Eero")
    n, nme = kirjaudu("testi-sub-aino", "Aino Testi", ["role-admin"])
    m, mme = kirjaudu("testi-sub-mikko", "Mikko Testi", ["role-admin"])
    j, jme = kirjaudu("testi-sub-jussa", "Eero Testi", ["role-admin"])
    check("Mikolla pääprofiili auki", mme["profile"] and mme["profile"]["kind"] == "owner", mme.get("profile"))
    check("selaimen /me: ei kioskia", mme.get("kioski") is False and mme.get("vieras") is False, mme)
    # Mikko ei ole ylläpitäjä: tilin roolit tulevat testi-OIDC:n ryhmistä (ydin tallentaa admin-roolin vain asetuksen ryhmästä).
    psql("update account set roles = array_remove(roles, 'admin') where oidc_sub in ('testi-sub-mikko', 'testi-sub-jussa')")

    print("K2. Mikko liittää television ja kytkee sen kioskiin")
    a = liita(m, mme, "Mökin TV")
    check("tavallinen liitos ei ole vierasistunto", a.get("vieras") is False, a)
    d = laite(m, a["deviceId"])
    check("laitelistassa versio 44, kioski mahdollinen, ei kioskissa",
          d and d["tvVersio"] == 44 and d["kioskiMahdollinen"] and d["kioski"] is False and d["vieras"] is False, d)
    vanha = liita(m, mme, "Vanha TV", ua=UA43)
    st, js, _ = m.api("POST", f"/api/laitteet/{vanha['deviceId']}/kioski", {"paalla": True}, csrf=mme["csrf"])
    check("TV beta.43 ei pääse kioskiin (409, päivitä)", st == 409 and "beta.44" in js.get("message", ""), (st, js))
    check("vanhan TV:n listarivi: kioski ei mahdollinen", laite(m, vanha["deviceId"])["kioskiMahdollinen"] is False)
    # beta.54: päivittynyt televisio ilmoittaa nykyisen versionsa päivityskyselyssä → versiotieto päivittyy kantaan.
    UA45 = "MediaTV/0.1.0-beta.45 (Android 9; testi)"
    st, js = tv("GET", "/api/laite/paivitys?versio=23", token=vanha["token"], ua=UA45)
    check("beta.54: päivityskysely beta.45:n tunnisteella (200)", st == 200, (st, js))
    dv = laite(m, vanha["deviceId"])
    check("beta.54: laitelistassa versio 45 ja kioski mahdollinen", dv["tvVersio"] == 45 and dv["kioskiMahdollinen"] is True, dv)
    st, js, _ = m.api("POST", f"/api/laitteet/{vanha['deviceId']}/kioski", {"paalla": True}, csrf=mme["csrf"])
    check("beta.54: päivittynyt televisio pääsee kioskiin", st == 200 and js["kioski"] is True, (st, js))
    st, js, _ = m.api("POST", f"/api/laitteet/{vanha['deviceId']}/kioski", {"paalla": False}, csrf=mme["csrf"])
    check("beta.54: kioski pois", st == 200 and js["kioski"] is False, (st, js))
    tv("GET", "/api/laite/paivitys?versio=23", token=vanha["token"], ua="Mozilla/5.0 (testi)")
    check("beta.54: muu kuin MediaTV-tunniste ei muuta versiotietoa", laite(m, vanha["deviceId"])["tvVersio"] == 45)
    check("beta.54: kanta tallensi tunnisteen", psql(f"select user_agent from session where id = '{vanha['deviceId']}'") == UA45)
    st, js, _ = n.api("POST", f"/api/laitteet/{a['deviceId']}/kioski", {"paalla": True}, csrf=nme["csrf"])
    check("toisen tilin televisiota ei voi kytkeä omasta Laitteet-listasta (404)", st == 404, (st, js))
    st, js = tv("POST", f"/api/laitteet/{a['deviceId']}/kioski", {"paalla": True}, token=a["token"])
    check("televisio ei kytke itseään kioskiin", st == 403, (st, js))
    st, lap, _ = m.api("POST", "/api/profiles", {"name": "Lapsi", "kind": "child", "avatarColor": "#4caf50"}, csrf=mme["csrf"])
    m.api("POST", "/api/session/profile", {"profileId": lap["id"]}, csrf=mme["csrf"])
    st, js, _ = m.api("POST", f"/api/laitteet/{a['deviceId']}/kioski", {"paalla": True}, csrf=mme["csrf"])
    check("lapsiprofiililla ei voi kytkeä kioskia (403)", st == 403, (st, js))
    m.api("POST", "/api/session/profile", {"profileId": mme["ownerId"]}, csrf=mme["csrf"])
    st, js, _ = m.api("POST", f"/api/laitteet/{a['deviceId']}/kioski", {"paalla": True}, csrf=mme["csrf"])
    check("pääprofiili kytkee kioskin", st == 200 and js["kioski"] is True and js["profiili"], (st, js))
    d = laite(m, a["deviceId"])
    check("listassa kioski ja profiilin nimi", d["kioski"] is True and d["kioskiProfiili"] == js["profiili"], d)
    check("kanta: kioski_profile_id = pääprofiili",
          psql(f"select kioski_profile_id = active_profile_id and kioski_profile_id = '{mme['ownerId']}' from session where id = '{a['deviceId']}'") == "t")

    print("K3. Kioskissa vain suora TV")
    st, me = tv("GET", "/api/me", token=a["token"])
    check("/me: kioski, ei tilin nimeä eikä profiilia", st == 200 and me["kioski"] is True and me["account"]["name"] is None
          and me["profile"] is None and "csrf" not in me, (st, me))
    st, ch = tv("GET", "/api/livetv/channels", token=a["token"])
    check("kanavat näkyvät", st == 200 and len(ch["channels"]) >= 4, (st, ch and len(ch.get("channels", []))))
    check("ei omia kanavia kioskissa", all(not str(c.get("number", "")).startswith(("5", "6")) or len(str(c.get("number"))) < 3 for c in ch["channels"])
          and ch["privateChannels"]["available"] is False, ch.get("privateChannels"))
    st, g = tv("GET", "/api/livetv/guide", token=a["token"])
    check("ohjelmaopas", st == 200 and g["programs"], st)
    st, _ = tv("GET", "/api/livetv/status", token=a["token"])
    check("suoran TV:n tila", st == 200, st)
    for meth, path in [("GET", "/api/home"), ("GET", "/api/profiles"), ("GET", "/api/items"), ("GET", "/api/search?q=a"),
                       ("GET", "/api/livetv/recordings"), ("GET", "/api/livetv/timers"), ("GET", "/api/livetv/omat"),
                       ("GET", "/api/laitteet"), ("DELETE", f"/api/laitteet/{a['deviceId']}"),
                       ("GET", "/api/music/albums"), ("GET", "/api/me/soitin")]:
        st, js = tv(meth, path, token=a["token"])
        check(f"kioski: {meth} {path.split('?')[0]} → 403", st == 403 and "kioski" in (js or {}).get("message", ""), (st, js))
    # beta.55: kioskitelevisio kuuntelee komentokanavaa (näkyy puhelimille, vastaa lupakyselyyn).
    st, js = tv("GET", "/api/laite/komennot?odota=1", token=a["token"])
    check("beta.55: kioski kuuntelee komentokanavaa (204)", st == 204, (st, js))
    st, js = tv("POST", "/api/playback/" + "0" * 32, {}, token=a["token"])
    check("beta.55: kioskin oma toisto ilman etätoiston tunnistetta yhä 403", st == 403 and "kioski" in (js or {}).get("message", ""), (st, js))
    st, js = tv("POST", "/api/session/profile", {"profileId": mme["ownerId"]}, token=a["token"])
    check("kioski ei vaihda profiilia", st == 403, (st, js))
    st, js = tv("GET", "/api/livetv/channels", token=a["token"], extra={"X-Media-Etatoisto": "x"})
    check("kioski ei käytä etätoistoa", st == 403, (st, js))
    yle = next(c for c in ch["channels"] if c["name"] == "Yle TV1")
    mtv3 = next(c for c in ch["channels"] if c["name"] == "MTV3")
    nelonen = next(c for c in ch["channels"] if c["name"] == "Nelonen")
    tv2 = next(c for c in ch["channels"] if c["name"] == "Yle TV2")
    st, js = tv("POST", f"/api/livetv/play/{yle['id']}", {"caps": CAPS, "fallback": True}, token=a["token"])
    check("kioski ei pakota varakanavaa", st == 403, (st, js))

    print("K4. Kioskien antennikanavat: enintään 2 yhtä aikaa")
    b_ = liita(m, mme, "Sauna-TV")
    c_ = liita(m, mme, "Aula-TV")
    for t in (b_, c_):
        st, js, _ = m.api("POST", f"/api/laitteet/{t['deviceId']}/kioski", {"paalla": True}, csrf=mme["csrf"])
        assert st == 200, (st, js)
    st, pa = tv("POST", f"/api/livetv/play/{mtv3['id']}", {"caps": CAPS}, token=a["token"])
    check("kioski A: MTV3 antennista", st == 200 and pa["mode"] == "jellyfin" and pa["liveStreamId"], (st, pa))
    st, pb = tv("POST", f"/api/livetv/play/{nelonen['id']}", {"caps": CAPS}, token=b_["token"])
    check("kioski B: Nelonen antennista", st == 200 and pb["mode"] == "jellyfin", (st, pb))
    st, js = tv("POST", f"/api/livetv/play/{mtv3['id']}", {"caps": CAPS}, token=c_["token"])
    check("kioski C: kolmas antennikanava → 429", st == 429 and js["error"] == "too_many" and "Ylen" in js["message"], (st, js))
    st, pc = tv("POST", f"/api/livetv/play/{yle['id']}", {"caps": CAPS}, token=c_["token"])
    check("kioski C: Ylen nettikanava toimii aina", st == 200 and pc["mode"] == "passthrough", (st, pc))
    st, _ = tv("POST", "/api/livetv/stop", {"liveStreamId": pa["liveStreamId"], "playSessionId": pa["playSessionId"]}, token=a["token"])
    check("A lopettaa", st == 204, st)
    st, pc2 = tv("POST", f"/api/livetv/play/{mtv3['id']}", {"caps": CAPS}, token=c_["token"])
    check("C saa vapautuneen paikan", st == 200 and pc2["mode"] == "jellyfin", (st, pc2))
    st, js = tv("POST", f"/api/livetv/play/{mtv3['id']}", {"caps": CAPS}, token=a["token"])
    check("A ei mahdu (B ja C antennilla)", st == 429, (st, js))
    st, pb2 = tv("POST", f"/api/livetv/play/{tv2['id']}", {"caps": CAPS}, token=b_["token"])
    check("B vaihtaa Ylelle", st == 200 and pb2["mode"] == "passthrough", (st, pb2))
    check("B:n antennilähetys suljettiin vaihdossa", pb["liveStreamId"] in jf_state()["closed_streams"], pb["liveStreamId"])
    st, pa2 = tv("POST", f"/api/livetv/play/{mtv3['id']}", {"caps": CAPS}, token=a["token"])
    check("A mahtuu taas", st == 200 and pa2["mode"] == "jellyfin", (st, pa2))
    st, pc3 = tv("POST", f"/api/livetv/play/{nelonen['id']}", {"caps": CAPS}, token=c_["token"])
    check("C vaihtaa antennikanavaa: oma paikka, edellinen lähetys suljetaan", st == 200 and pc2["liveStreamId"] in jf_state()["closed_streams"], (st, pc3))
    st, pm, _ = m.api("POST", f"/api/livetv/play/{nelonen['id']}", {"caps": CAPS}, csrf=mme["csrf"])
    check("perheen selain ei kuulu kioskien rajaan", st == 200 and pm["mode"] == "jellyfin", (st, pm))
    for t, p in ((a, pa2), (c_, pc3)):
        tv("POST", "/api/livetv/stop", {"liveStreamId": p["liveStreamId"], "playSessionId": p["playSessionId"]}, token=t["token"])
    m.api("POST", "/api/livetv/stop", {"liveStreamId": pm["liveStreamId"], "playSessionId": pm["playSessionId"]}, csrf=mme["csrf"])

    print("K5. Kirjaudu kioskista: Eero liittää television itselleen vieraana")
    g_ = liita(j, jme, "Mökin TV", token=a["token"])
    check("vierasistunto, tyhjäkäynti 120 min", g_.get("vieras") is True and g_.get("vierasIdleMinutes") == 120, g_)
    st, gme = tv("GET", "/api/me", token=g_["token"])
    check("vieraan /me: Eeron tili, vieras, ei kioski", st == 200 and gme["account"]["name"] == "Eero Testi" and gme["vieras"] is True
          and gme["kioski"] is False and gme["vierasIdleMinutes"] == 120, (st, gme))
    st, pr = tv("GET", "/api/profiles", token=g_["token"])
    check("vieras näkee Eeron profiilit", st == 200 and pr["profiles"] and all(p["name"] != "Lapsi" for p in pr["profiles"]), (st, pr))
    st, _ = tv("GET", "/api/livetv/channels", token=a["token"])
    check("kioskitunniste toimii yhä (omistaja ei vaihtunut)", st == 200, st)
    gd = laite(j, g_["deviceId"])
    check("Eeron listassa vieras, kioski ei mahdollinen", gd and gd["vieras"] is True and gd["kioskiMahdollinen"] is False, gd)
    st, js, _ = j.api("POST", f"/api/laitteet/{g_['deviceId']}/kioski", {"paalla": True}, csrf=jme["csrf"])
    check("vierasistuntoa ei kytketä kioskiin (409)", st == 409, (st, js))
    tavallinen = liita(j, jme, "Eeron TV")
    check("pariliitos ilman kioskitunnistetta ei ole vieras", tavallinen.get("vieras") is False, tavallinen)
    vanha_tunniste = liita(j, jme, "Vanha kioskiyritys", token=vanha["token"])
    check("tavallisen television tunniste ei tee vierasta", vanha_tunniste.get("vieras") is False, vanha_tunniste)
    psql(f"update session set last_seen_at = now() - interval '3 hours' where id in ('{g_['deviceId']}', '{a['deviceId']}', '{tavallinen['deviceId']}')")
    st, _ = tv("GET", "/api/profiles", token=g_["token"])
    check("vierasistunto päättyy 2 h tyhjäkäynnin jälkeen", st == 401, st)
    check("vierasistunto poistettiin kannasta", psql(f"select count(*) from session where id = '{g_['deviceId']}'") == "0")
    st, _ = tv("GET", "/api/livetv/channels", token=a["token"])
    check("kioski ei päättynyt 3 h tyhjäkäynnillä", st == 200, st)
    st, _ = tv("GET", "/api/profiles", token=tavallinen["token"])
    check("tavallinen laite ei päättynyt 3 h tyhjäkäynnillä", st == 200, st)
    g2 = liita(j, jme, "Mökin TV", token=a["token"])
    st, _ = tv("DELETE", f"/api/laitteet/{g2['deviceId']}", token=g2["token"])
    check("Palaa kioskiin: vieras poistaa oman istuntonsa", st == 200, st)
    st, _ = tv("GET", "/api/livetv/channels", token=a["token"])
    check("kioski jatkuu vieraan jälkeen", st == 200, st)

    print("K6. Mikko ottaa kioskin pois")
    st, js, _ = m.api("POST", f"/api/laitteet/{a['deviceId']}/kioski", {"paalla": False}, csrf=mme["csrf"])
    check("kioski pois", st == 200 and js["kioski"] is False, (st, js))
    st, js = tv("GET", "/api/home", token=a["token"])
    check("televisio palaa Mikon profiilivalintaan (409 profile_required)", st == 409 and js["error"] == "profile_required", (st, js))
    st, pr = tv("GET", "/api/profiles", token=a["token"])
    check("Mikon profiilit näkyvät", st == 200 and any(p["name"] == "Lapsi" for p in pr["profiles"]), st)
    st, js, _ = m.api("POST", f"/api/laitteet/{a['deviceId']}/kioski", {"paalla": True}, csrf=mme["csrf"])
    check("ja takaisin kioskiin", st == 200 and js["kioski"] is True, (st, js))

    print("K7. Pääkäyttäjän Liitetyt laitteet")
    st, js, _ = m.api("GET", "/api/liitetyt")
    check("ei-ylläpitäjä: 403", st == 403, (st, js))
    st, js = tv("GET", "/api/liitetyt", token=tavallinen["token"])
    check("televisio: 403", st == 403, (st, js))
    st, lt, _ = n.api("GET", "/api/liitetyt")
    nimet = {(d["account"], d["name"]) for d in lt["devices"]} if st == 200 else set()
    check("kaikkien tilien televisiot", st == 200 and ("Mikko Testi", "Mökin TV") in nimet and ("Eero Testi", "Eeron TV") in nimet, (st, nimet))
    check("kioskien viritintila mukana", lt["kioskiVirittimet"]["enintaan"] == 2, lt.get("kioskiVirittimet"))
    n.api("DELETE", "/api/session/profile", csrf=nme["csrf"])
    st, js, _ = n.api("GET", "/api/liitetyt")
    check("ilman pääprofiilia: 403", st == 403, (st, js))
    n.api("POST", "/api/session/profile", {"profileId": nme["ownerId"]}, csrf=nme["csrf"])
    psql("update session set auth_time = now() - interval '1 hour' where account_id = (select id from account where oidc_sub = 'testi-sub-aino') and kind = 'selain'")
    st, js, _ = n.api("POST", f"/api/liitetyt/{b_['deviceId']}/kioski", {"paalla": False}, csrf=nme["csrf"])
    check("muutos vanhalla kirjautumisella: reauth_required", st == 403 and js["error"] == "reauth_required", (st, js))
    st, lt, _ = n.api("GET", "/api/liitetyt")
    check("lista toimii ilman tuoretta kirjautumista", st == 200 and lt["authFresh"] is False, st)
    n.login(reauth=True)
    st, nme2, _ = n.api("GET", "/api/me")
    n.api("POST", "/api/session/profile", {"profileId": nme2["ownerId"]}, csrf=nme2["csrf"])
    st, js, _ = n.api("POST", f"/api/liitetyt/{b_['deviceId']}/kioski", {"paalla": False}, csrf=nme2["csrf"])
    check("pääkäyttäjä ottaa Mikon television kioskista", st == 200 and js["kioski"] is False, (st, js))
    st, js, _ = n.api("DELETE", f"/api/liitetyt/{c_['deviceId']}", csrf=nme2["csrf"])
    check("pääkäyttäjä poistaa Mikon television", st == 200, (st, js))
    st, _ = tv("GET", "/api/livetv/channels", token=c_["token"])
    check("poistettu kioski: 401", st == 401, st)
    st, js, _ = n.api("DELETE", "/api/liitetyt/ffffffff-ffff-ffff-ffff-ffffffffffff", csrf=nme2["csrf"])
    check("tuntematon laite: 404", st == 404, (st, js))

    print("K8. Audit-loki")
    on = int(psql("select count(*) from audit_log where event = 'device_kiosk_on'"))
    off = int(psql("select count(*) from audit_log where event = 'device_kiosk_off'"))
    adm = int(psql("select count(*) from audit_log where event = 'device_revoke_admin'"))
    # beta.54: K2:n päivittyneen television kytkentä ja poisto lisäävät yhden kummankin (4/2 → 5/3).
    check("kytkennät ja poistot kirjattu", on == 5 and off == 3 and adm == 1, (on, off, adm))
    check("vierasliitos kirjattu", psql("select count(*) from audit_log where event = 'device_paired' and detail->>'vieras' = 'true'") == "2")

    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: {FAILS}")
        sys.exit(1)
    print("Kaikki kioskitilan testit läpi.")


if __name__ == "__main__":
    main()
