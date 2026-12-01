#!/usr/bin/env python3
"""Laitteiden pariliitos ja laitetunniste (beta.10) testi-OIDC:tä ja testi-Jellyfiniä vasten.

Ajetaan puhtaaseen tietokantaan (aja_testit.sh). Käy läpi: pariliitoksen aloitus, kysely,
koodin haku ja hyväksyntä puhelimella (tuore kirjautuminen), tunnisteen nouto kerran,
tunnisteiden erottelu (eväste ≠ Bearer), CSRF, profiilit ja PIN laitteella, kuvat ja toisto
Bearerilla, laitteen rajoitukset, hylkäys, vanheneminen, rajat, back-channel logout,
laitteiden poisto ja audit-loki.
"""
import json
import os
import subprocess
import sys
import urllib.parse

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import CORE, FAILS, Browser, check, jf_state, oidc_ctl, request  # noqa: E402

OWNER_PIN = "2468"


def psql(sql):
    out = subprocess.run(["su", "postgres", "-c", f"psql -d media -At -c \"{sql}\""], capture_output=True, text=True)
    return out.stdout.strip()


def tv(method, path, body=None, token=None, ip="203.0.113.5", extra=None):
    h = {"Accept": "application/json", "X-Real-Ip": ip, "User-Agent": "MediaTV/0.1 (Android 9; testi)"}
    if token:
        h["Authorization"] = f"Bearer {token}"
    h.update(extra or {})
    st, hd, raw = request(CORE, method, path, h, body)
    try:
        js = json.loads(raw) if raw else None
    except ValueError:
        js = None
    return st, js, {k.lower(): v for k, v in hd}


def tv_raw(path, token):
    st, hd, raw = request(CORE, "GET", path, {"Authorization": f"Bearer {token}"})
    return st, {k.lower(): v for k, v in hd}, raw


def start(name="Olohuoneen TV", ip="203.0.113.5"):
    return tv("POST", "/api/laite/pariliitos", {"name": name}, ip=ip)


def poll(p, ip="203.0.113.5"):
    return tv("POST", "/api/laite/pariliitos/tila", {"poll": p}, ip=ip)


def main():
    print("L1. Selain kirjautuu ja avaa pääprofiilin")
    oidc_ctl("/_test/user", {"user": {"sub": "testi-sub-aino", "name": "Aino Testi", "groups": ["role-admin"]}, "reset_sso": True})
    b = Browser()
    st, _ = b.login()
    st, me, _ = b.api("GET", "/api/me")
    csrf = me["csrf"]
    owner = me["ownerId"]
    check("selaimen istunto on tyyppiä selain", me.get("kind") == "selain", me.get("kind"))
    st, me, _ = b.api("POST", "/api/session/profile", {"profileId": owner}, csrf=csrf)
    st, me, _ = b.api("POST", f"/api/profiles/{owner}/pin", {"pin": OWNER_PIN}, csrf=csrf)
    check("pääprofiilin PIN asetettu", st == 200 and me["ownerHasPin"], (st, me))
    st, libs, _ = b.api("GET", "/api/libraries")
    lib = {l["name"]: l["id"] for l in libs["libraries"]}
    st, child, _ = b.api("POST", "/api/profiles", {"name": "Lapset", "kind": "child", "maxRating": "7",
                                                   "allowedLibraries": [v for k, v in lib.items() if k in ("Elokuvat", "Musiikki")],
                                                   "avatarColor": "#4caf50"}, csrf=csrf)
    check("lapsiprofiili luotu", st == 200 and child["kind"] == "child", (st, child))

    print("L2. Televisio aloittaa pariliitoksen")
    st, js, hd = start("  Olohuoneen\n\tTV  ")
    check("pariliitos aloitettu ilman istuntoa", st == 200, (st, js))
    code, pl = js["code"], js["poll"]
    check("koodi muotoa ABCD-EFGH ilman 0/O/1/I", len(code) == 9 and code[4] == "-" and not set(code) & set("0O1I"), code)
    check("QR-osoite vie hyväksyntäsivulle koodin kanssa", js["url"] == "http://localhost:8080/liita?koodi=" + code.replace("-", ""), js["url"])
    check("voimassa 600 s, kyselyväli 3 s", js["expiresIn"] == 600 and js["interval"] == 3, js)
    check("vastaus ei välimuistiin", hd.get("cache-control") == "no-store", hd.get("cache-control"))
    plain = code.replace("-", "")
    check("koodi ja kyselysalaisuus tallennetaan vain tiivisteinä",
          psql(f"select count(*) from device_pairing where code_hash = sha256('pariliitos:{plain}'::bytea)"
               f" and poll_hash = sha256('pariliitos-kysely:{pl}'::bytea)") == "1")
    st, js, _ = poll(pl)
    check("kysely ennen hyväksyntää: 202 odottaa", st == 202 and js["status"] == "odottaa", (st, js))
    st, js, _ = poll("tuntematon-salaisuus")
    check("tuntematon kyselysalaisuus: 404", st == 404, st)
    st, js, _ = tv("POST", "/api/laite/pariliitos", {})
    check("nimetön laite saa nimen Televisio", st == 200, st)
    unnamed_code = js["code"]

    print("L3. Puhelin hakee koodin")
    st, js, _ = request(CORE, "GET", f"/api/laite/pariliitos/{code}", {"Accept": "application/json"})
    check("koodin haku vaatii kirjautumisen", st == 401, st)
    st, js, _ = b.api("GET", "/api/laite/pariliitos/ABCD-EFGH")
    check("väärä koodi: 404", st == 404, st)
    st, js, _ = b.api("GET", f"/api/laite/pariliitos/{code.replace('-', '').lower()}")
    check("koodi kelpaa pienillä kirjaimilla ja ilman väliviivaa", st == 200 and js["name"] == "Olohuoneen TV", (st, js))
    check("laitteen nimen ohjausmerkit siistitty", js and js["name"] == "Olohuoneen TV", js)
    st, js2, _ = b.api("GET", f"/api/laite/pariliitos/{unnamed_code}")
    check("nimetön laite = Televisio", st == 200 and js2["name"] == "Televisio", js2)

    print("L4. Hyväksyntä vaatii CSRF:n ja tuoreen kirjautumisen")
    st, js, _ = b.api("POST", "/api/laite/hyvaksy", {"code": code, "approve": True})
    check("hyväksyntä ilman CSRF-tarkistetta hylätään", st == 403, st)
    oidc_ctl("/_test/user", {"age_sso": 3600})
    b2 = Browser()
    b2.login()
    st, me2, _ = b2.api("GET", "/api/me")
    check("vanha SSO-istunto: kirjautuminen ei ole tuore", me2["authFresh"] is False, me2.get("authFresh"))
    st, js, _ = b2.api("GET", f"/api/laite/pariliitos/{code}")
    check("hakusivu kertoo, että tarvitaan uusi kirjautuminen", st == 200 and js["authFresh"] is False, js)
    st, js, _ = b2.api("POST", "/api/laite/hyvaksy", {"code": code, "approve": True}, csrf=me2["csrf"])
    check("ei tuoretta kirjautumista: reauth_required", st == 403 and js["error"] == "reauth_required", (st, js))
    st, js, _ = poll(pl)
    check("hylätty hyväksyntäyritys ei hyväksy laitetta", st == 202, st)
    st, hd = b2.login(reauth=True, next_path=f"/liita?koodi={code.replace('-', '')}")
    check("uudelleenkirjautuminen palaa hyväksyntäsivulle", st in (302, 303) and hd["location"] == f"/liita?koodi={code.replace('-', '')}",
          (st, hd.get("location")))
    st, me2, _ = b2.api("GET", "/api/me")
    st, js, _ = b2.api("POST", "/api/laite/hyvaksy", {"code": code, "approve": True, "name": "Olohuone"}, csrf=me2["csrf"])
    check("tuore kirjautuminen: hyväksytty ja nimetty", st == 200 and js["name"] == "Olohuone", (st, js))
    st, js, _ = b2.api("POST", "/api/laite/hyvaksy", {"code": code, "approve": True}, csrf=me2["csrf"])
    check("sama koodi ei kelpaa toista kertaa", st == 404, st)

    print("L5. Televisio noutaa tunnisteen kerran")
    st, js, _ = poll(pl)
    check("tunniste noudettu", st == 200 and len(js.get("token", "")) >= 40 and js["name"] == "Olohuone", (st, js))
    token, dev_id = js["token"], js["deviceId"]
    st, js, _ = poll(pl)
    check("toinen nouto: 410 used", st == 410 and js["error"] == "used", (st, js))
    check("tunnisteesta tallennetaan vain tiiviste",
          psql(f"select count(*) from session where token_hash = sha256('{token}'::bytea) and kind = 'laite'") == "1")
    exp = psql(f"select extract(day from expires_at - created_at)::int from session where id = '{dev_id}'")
    check("laitteen istunnon enimmäisikä 180 vrk", exp in ("179", "180"), exp)

    print("L6. Laitetunniste ja selaimen eväste eivät käy ristiin")
    st, me_tv, _ = tv("GET", "/api/me", token=token)
    check("laite: /api/me", st == 200 and me_tv["kind"] == "laite" and me_tv["profile"] is None, (st, me_tv))
    check("laitteen kirjautuminen ei ole koskaan tuore", me_tv["authFresh"] is False and me_tv["reauthFresh"] is False, me_tv)
    st, _, _ = request(CORE, "GET", "/api/me", {"Cookie": f"__Host-media_session={token}"})
    check("laitetunniste evästeenä: 401", st == 401, st)
    browser_cookie = b2.cookies["__Host-media_session"]
    st, _, _ = tv("GET", "/api/me", token=browser_cookie)
    check("selaimen eväste Bearerina: 401", st == 401, st)
    st, _, _ = tv("GET", "/api/me", token="x" * 43)
    check("tuntematon Bearer: 401", st == 401, st)
    st, _, _ = tv("GET", "/api/me", extra={"Authorization": "Basic Zm9vOmJhcg=="})
    check("muu Authorization-tyyppi ei kelpaa", st == 401, st)

    print("L7. Profiilit ja PIN laitteella")
    st, js, _ = tv("POST", "/api/session/profile", {"profileId": owner}, token=token)
    check("pääprofiili ilman PIN-koodia: pin_required (ei CSRF-virhettä)", st == 403 and js["error"] == "pin_required", (st, js))
    st, js, _ = tv("POST", "/api/session/profile", {"profileId": owner, "pin": "0000"}, token=token)
    check("väärä PIN laitteella", st == 403 and js["error"] == "wrong_pin", (st, js))
    st, js, _ = tv("POST", "/api/session/profile", {"profileId": owner, "pin": OWNER_PIN}, token=token)
    check("pääprofiili oikealla PIN-koodilla", st == 200 and js["profile"]["kind"] == "owner", (st, js))
    st, js, _ = tv("POST", "/api/session/profile", {"profileId": child["id"]}, token=token)
    check("lapsiprofiili ilman PIN-koodia", st == 200 and js["profile"]["kind"] == "child", (st, js))
    st, home, _ = tv("GET", "/api/home", token=token)
    check("etusivu laitteella", st == 200, st)
    st, items, _ = tv("GET", f"/api/items?parentId={lib['Elokuvat']}&type=movie", token=token)
    movies = (items or {}).get("items") or []
    check("lapsiprofiilin elokuvat laitteella", st == 200 and movies, (st, items))
    if movies:
        m = movies[0]
        poster = m["images"]["poster"]
        st, hd, raw = tv_raw(poster + "&w=300", token)
        check("kuva Bearerilla", st == 200 and len(raw) > 1000, st)
        st, _, _ = request(CORE, "GET", poster, {"Cookie": f"__Host-media_session={token}"})
        check("kuva laitetunnisteella evästeenä: 401", st == 401, st)
        st, pb, _ = tv("POST", f"/api/playback/{m['id']}", {"caps": {"hls": True, "h264": True, "aac": True}}, token=token)
        check("toisto laitteella palauttaa allekirjoitetun osoitteen", st == 200 and pb["url"].startswith("/stream/"), (st, pb))
        if st == 200:
            st, hd, raw = request(CORE, "GET", pb["url"], {})
            check("striimi aukeaa ilman otsakkeita (allekirjoitus riittää)", st in (200, 206), st)
        # beta.16: Media3 kaatuu fMP4-palan negatiiviseen tfdt:hen (Itse ilkimys alusta) → laite saa ts-palat.
        st, pb, _ = tv("POST", f"/api/playback/{m['id']}", {"caps": {"hls": True, "h264": True, "aac": True, "hevc": True}}, token=token)
        infos = [i for i in jf_state()["playback_infos"] if i["id"] == m["id"]]
        tps = [t for t in infos[-1]["body"]["DeviceProfile"]["TranscodingProfiles"] if t["Type"] == "Video"] if infos else []
        check("HEVC-televisio: muunnosprofiilit ts (h264,hevc) ja ts (h264), ei fMP4:ää",
              st == 200 and len(tps) == 2 and all(t["Container"] == "ts" for t in tps) and tps[0]["VideoCodec"] == "h264,hevc", tps)

    print("L7b. Suora TV laitteella (beta.20: TV-sovelluksen kanavat aikuisille)")
    st, ls, _ = tv("GET", "/api/livetv/status", token=token)
    check("lapsiprofiili: suora TV ei käytössä", st == 200 and ls["enabled"] is False, (st, ls))
    st, _, _ = tv("GET", "/api/livetv/channels", token=token)
    check("lapsiprofiili: kanavat estetty", st in (403, 404), st)
    st, js, _ = tv("POST", "/api/session/profile", {"profileId": owner, "pin": OWNER_PIN}, token=token)
    st, ls, _ = tv("GET", "/api/livetv/status", token=token)
    check("aikuisprofiili: suora TV käytössä", st == 200 and ls["enabled"] is True, (st, ls))
    st, ch, _ = tv("GET", "/api/livetv/channels", token=token)
    chans = (ch or {}).get("channels") or []
    check("kanavat laitteella numerojärjestyksessä nyt-ohjelmineen", st == 200 and [c["number"] for c in chans][:2] == ["1", "2"]
          and all("now" in c and "upcoming" in c for c in chans), (st, [c.get("number") for c in chans]))
    tv_caps = {"hevc": True, "mkv": True, "ac3": True, "eac3": True, "hlsNative": True}
    yle = next((c for c in chans if c["name"] == "Yle TV1"), None)
    if yle:
        st, lp, _ = tv("POST", f"/api/livetv/play/{yle['id']}", {"caps": tv_caps}, token=token)
        check("Yle laitteella: läpivienti, allekirjoitettu osoite", st == 200 and lp["mode"] == "passthrough"
              and lp["url"].startswith("/stream/v1."), (st, lp))
    ant = next((c for c in chans if c["name"] not in ("Yle TV1", "Yle TV2", "Yle Teema & Fem", "Yle Areena")), None)
    if ant:
        st, lj, _ = tv("POST", f"/api/livetv/play/{ant['id']}", {"caps": tv_caps}, token=token)
        check("antennikanava laitteella: Jellyfinin muunnos", st == 200 and lj["mode"] == "jellyfin" and lj["liveStreamId"], (st, lj))
        # ts-palat suoralle TV:lle: yksikkötesti playback::tests::suoran_tv_n_muunnos_ts_paloina.
        st, _, _ = tv("POST", "/api/livetv/stop", {"liveStreamId": lj.get("liveStreamId"), "playSessionId": lj.get("playSessionId")}, token=token)
        check("lopetus laitteelta vapauttaa lähetyksen", st == 204 and lj.get("liveStreamId") in jf_state()["closed_streams"], st)

    print("L8. Laite ei voi hyväksyä laitteita eikä hallita muita")
    st, js, _ = start("Keittiön TV", ip="203.0.113.6")
    code2, pl2 = js["code"], js["poll"]
    st, js, _ = tv("GET", f"/api/laite/pariliitos/{code2}", token=token)
    check("laite ei voi hakea koodia", st == 403, st)
    st, js, _ = tv("POST", "/api/laite/hyvaksy", {"code": code2, "approve": True}, token=token)
    check("laite ei voi hyväksyä laitetta", st == 403, st)
    st, js, _ = tv("GET", "/api/laitteet", token=token)
    check("laite näkee laitelistan ja itsensä", st == 200 and js["current"] == dev_id and len(js["devices"]) == 1, (st, js))
    st, js, _ = tv("DELETE", "/api/laitteet", token=token)
    check("laite ei voi poistaa kaikkia laitteita", st == 403, st)
    st, js, _ = tv("GET", "/api/admin/status", token=token)
    check("ylläpito vaatii tuoreen kirjautumisen, jota laitteella ei ole", st == 403, st)

    print("L9. Hylkäys")
    st, me2, _ = b2.api("GET", "/api/me")
    st, js, _ = b2.api("POST", "/api/laite/hyvaksy", {"code": code2, "approve": False}, csrf=me2["csrf"])
    check("hylkäys onnistuu", st == 200, (st, js))
    st, js, _ = poll(pl2, ip="203.0.113.6")
    check("hylätty laite saa 403 rejected", st == 403 and js["error"] == "rejected", (st, js))

    print("L10. Vanheneminen")
    st, js, _ = start("Vanheneva", ip="203.0.113.7")
    code3, pl3 = js["code"], js["poll"]
    psql("update device_pairing set expires_at = now() - interval '1 second' where device_name = 'Vanheneva'")
    st, js, _ = poll(pl3, ip="203.0.113.7")
    check("vanhentunut pariliitos: 410 expired", st == 410 and js["error"] == "expired", (st, js))
    st, js, _ = b2.api("GET", f"/api/laite/pariliitos/{code3}")
    check("vanhentunut koodi: 404", st == 404, st)

    print("L11. Avoimien pariliitosten raja osoitetta kohden")
    oks = [start(f"Raja {i}", ip="198.51.100.9")[0] for i in range(5)]
    st, js, hd = start("Raja 6", ip="198.51.100.9")
    check("viisi avointa sallitaan, kuudes 429", oks == [200] * 5 and st == 429 and hd.get("retry-after") == "60", (oks, st))
    st, _, _ = start("Toinen osoite", ip="198.51.100.10")
    check("toinen osoite saa yhä aloittaa", st == 200, st)

    print("L12. Laitteiden lista ja poisto selaimessa")
    st, js, _ = b2.api("GET", "/api/laitteet")
    check("selain näkee laitteen", st == 200 and [d["name"] for d in js["devices"]] == ["Olohuone"] and js["current"] is None, (st, js))
    # Toinen laite, joka kirjautuu itse ulos.
    st, js, _ = start("Makuuhuone", ip="203.0.113.8")
    code4, pl4 = js["code"], js["poll"]
    b2.api("POST", "/api/laite/hyvaksy", {"code": code4, "approve": True}, csrf=me2["csrf"])
    st, js, _ = poll(pl4, ip="203.0.113.8")
    token4, dev4 = js["token"], js["deviceId"]
    st, js, _ = tv("DELETE", f"/api/laitteet/{dev_id}", token=token4)
    check("laite ei voi poistaa toista laitetta", st == 403, st)
    st, js, _ = tv("DELETE", f"/api/laitteet/{dev4}", token=token4)
    check("laite voi kirjautua itse ulos", st == 200, st)
    st, _, _ = tv("GET", "/api/me", token=token4)
    check("uloskirjautunut laite: 401", st == 401, st)

    print("L13. Back-channel logout")
    res = oidc_ctl("/_test/backchannel", {})
    check("Authentikin uloskirjautuminen (sid) hyväksytään", res["status"] == 200, res)
    st, _, _ = b2.api("GET", "/api/me")
    check("selaimen istunto päättyi", st == 401, st)
    st, _, _ = tv("GET", "/api/me", token=token)
    check("television istunto säilyy (sid ei koske laitetta)", st == 200, st)

    print("L14. Tyhjäkäynti")
    st, js, _ = start("Unohtunut", ip="203.0.113.9")
    code5, pl5 = js["code"], js["poll"]
    b3 = Browser()
    oidc_ctl("/_test/user", {"reset_sso": True})
    b3.login()
    st, me3, _ = b3.api("GET", "/api/me")
    b3.api("POST", "/api/laite/hyvaksy", {"code": code5, "approve": True}, csrf=me3["csrf"])
    st, js, _ = poll(pl5, ip="203.0.113.9")
    token5, dev5 = js["token"], js["deviceId"]
    psql(f"update session set last_seen_at = now() - interval '31 days' where id = '{dev5}'")
    st, _, _ = tv("GET", "/api/me", token=token5)
    check("yli 30 vrk käyttämättä: 401", st == 401, st)
    psql(f"update session set last_seen_at = now() - interval '29 days' where id = '{dev_id}'")
    st, _, _ = tv("GET", "/api/me", token=token)
    check("alle 30 vrk: yhä voimassa", st == 200, st)

    print("L15. Selain poistaa laitteen")
    st, js, _ = b3.api("DELETE", f"/api/laitteet/{dev_id}", csrf=me3["csrf"])
    check("poisto onnistuu", st == 200, (st, js))
    st, _, _ = tv("GET", "/api/me", token=token)
    check("poistettu laite: 401 heti", st == 401, st)
    st, js, _ = b3.api("DELETE", f"/api/laitteet/{dev_id}", csrf=me3["csrf"])
    check("jo poistettu: 404", st == 404, st)
    st, js, _ = b3.api("DELETE", f"/api/laitteet/{b3_session_id()}", csrf=me3["csrf"])
    check("selaimen istuntoa ei voi poistaa laitteena", st == 404, st)

    print("L16. Tilin kaikkien istuntojen päättäminen (sub) katkaisee myös laitteet")
    st, js, _ = start("Viimeinen", ip="203.0.113.10")
    code6, pl6 = js["code"], js["poll"]
    b3.api("POST", "/api/laite/hyvaksy", {"code": code6, "approve": True}, csrf=me3["csrf"])
    st, js, _ = poll(pl6, ip="203.0.113.10")
    token6 = js["token"]
    res = oidc_ctl("/_test/backchannel", {"sid": False, "sub": True})
    st, _, _ = tv("GET", "/api/me", token=token6)
    check("sub-uloskirjautuminen päätti laitteen istunnon", res["status"] == 200 and st == 401, (res, st))

    print("L17. Väärät koodit lukitsevat tilin hyväksynnät (toinen tili)")
    oidc_ctl("/_test/user", {"user": {"sub": "lukko-testi", "name": "Lukko Testi", "groups": ["role-user"]}, "reset_sso": True})
    c = Browser()
    c.login()
    st, mec, _ = c.api("GET", "/api/me")
    st, js, _ = start("Lukko", ip="203.0.113.11")
    good = js["code"]
    statuses = [c.api("GET", f"/api/laite/pariliitos/BBBB-CCC{d}")[0] for d in "23456"]
    st, js, _ = c.api("GET", f"/api/laite/pariliitos/{good}")
    check("viisi väärää koodia → oikeakin koodi lukittu (423)", statuses == [404] * 5 and st == 423 and js.get("until"), (statuses, st, js))
    st, js, _ = c.api("POST", "/api/laite/hyvaksy", {"code": good, "approve": True}, csrf=mec["csrf"])
    check("lukittuna hyväksyntäkään ei mene läpi", st == 423, st)
    oidc_ctl("/_test/user", {"user": {"sub": "testi-sub-aino", "name": "Aino Testi", "groups": ["role-admin"]}})

    print("L18. Audit-loki")
    events = psql("select string_agg(distinct event, ',' order by event) from audit_log where event like 'device%'")
    check("audit-lokissa liitos, hyväksyntä, hylkäys ja poisto",
          all(e in events.split(",") for e in ("device_paired", "device_approve", "device_reject", "device_revoke")), events)

    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: " + "; ".join(FAILS))
        sys.exit(1)
    print("Kaikki laitetarkistukset läpi.")


def b3_session_id():
    return psql("select id from session where kind = 'selain' order by created_at desc limit 1")


if __name__ == "__main__":
    main()
