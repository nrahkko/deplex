#!/usr/bin/env python3
"""Omat kanavat (beta.27, päätös 1.11.2026: A, kaikki tilit, pääprofiili).

  O1. Kelvottomat listat: paljas IP, ei http(s), ohjaus sisäverkkoon, nimi sisäverkkoon (/etc/hosts),
      yli 5 Mt, HTML, ei kelvollisia kanavia
  O2. Lista: 5 kanavaa, 3 ohitettu (paljas IP, VLC-asetus, kodin verkkotunnus), ryhmät, haku, sivutus,
      sama lista uudelleen = 409, ohjaus samalle palvelimelle sallittu
  O3. Valinta ja toistokoe: kolme toimii (beta.34: myös ohjaus samalle palvelimelle), salattu ei, muualla
      olevat palat odottavat palvelimen hyväksyntää; numerot 500–
  O4. Palvelin odottaa: ei kanavalistassa, toisto 403; ylläpitäjän lista ja Matrix-ilmoitus; ei-ylläpitäjä 403
  O5. Hyväksyntä: kanavat listassa (own, numero 500), toisto läpivientinä ytimen kautta (master → laatu → pala),
      tilastoihin kanavan nimi
  O6. Toinen tili ei näe eikä toista; lapsen profiili ei näe eikä lisää; aikuisen profiili näkee
  O7. Hylkäys: toisto 403, aiemmin annettu striimiosoite lakkaa toimimasta; uusi hyväksyntä palauttaa
  O8. Päivitä lista: muuttunut osoite ja poistunut kanava kerrotaan, valitut eivät muutu itsestään
  O9. Ylläpitäjän oma lisäys hyväksytään samalla; poisto (kanava, lista) ja rajat
  O10. Cast: oma kanava televisioon läpivientinä
Ajetaan puhtaaseen tietokantaan (aja_testit.sh).
"""
import json
import os
import subprocess
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import CORE, FAILS, Browser, cast_state, check, oidc_ctl, request, ydin_log_count  # noqa: E402

IPTV = ("127.0.0.1", 9700)
MATRIX = ("127.0.0.1", 9500)
B = "http://localhost:9700"
HOSTS_RIVI = "10.255.255.1 sisainen.testi  # media omat_testi"


def psql(sql):
    out = subprocess.run(["su", "postgres", "-c", f"psql -d media -At -c \"{sql}\""], capture_output=True, text=True)
    return out.stdout.strip()


def iptv(method, path, body=None):
    st, _, raw = request(IPTV, method, path, {}, body)
    return json.loads(raw) if raw else None


def mx():
    st, _, raw = request(MATRIX, "GET", "/_test/state")
    return json.loads(raw)


def user(sub, name, groups, matrix=None):
    oidc_ctl("/_test/user", {"user": {"sub": sub, "name": name, "email": f"{sub}@example.test", "groups": groups,
                                      "matrix_localpart": matrix}, "reset_sso": True})


def login(sub, name, groups, matrix=None):
    user(sub, name, groups, matrix)
    b = Browser()
    b.login()
    st, me, _ = b.api("GET", "/api/me")
    b.api("POST", "/api/session/profile", {"profileId": me["ownerId"]}, csrf=me["csrf"])
    return b, me


def omat(b):
    st, js, _ = b.api("GET", "/api/livetv/omat")
    return st, js


def channels(b):
    st, js, _ = b.api("GET", "/api/livetv/channels")
    return [c for c in (js or {}).get("channels", []) if c.get("own")] if st == 200 else None


def play(b, me, cid):
    return b.api("POST", f"/api/livetv/play/{cid}", {"caps": {"webm": True, "vp9": True}}, csrf=me["csrf"])


CDN_RIVI = "127.0.0.1 cdn.testi siloh.testi ohjaus.testi mainos.testi  # media läpivienti"


def main():
    # beta.34: "palat muualla" -kanavan palat cdn.testi:llä (testi-IPTV, 127.0.0.1).
    with open("/etc/hosts") as f:
        if CDN_RIVI not in f.read().splitlines():
            with open("/etc/hosts", "a") as g:
                g.write("\n" + CDN_RIVI + "\n")
    end = time.time() + 30
    while ydin_log_count("Jellyfin valmiina") < 1 and time.time() < end:
        time.sleep(0.3)
    iptv("POST", "/_test/reset", {})
    request(MATRIX, "POST", "/_test/reset", {}, {})
    request(MATRIX, "POST", "/_test/user", {}, {"user": "@aino:example.test"})

    j, jme = login("testi-sub-onni", "Onni Testi", ["role-user"])
    a, ame = login("testi-sub-aino", "Aino Testi", ["role-admin"], matrix="aino")
    jc = jme["csrf"]

    print("O1. Kelvottomat listat")
    st, js = omat(j)
    check("aluksi tyhjä", st == 200 and js["lahteet"] == [] and js["kanavat"] == [], (st, js))
    lisaa = lambda b, c, url, nimi="Lista": b.api("POST", "/api/livetv/omat/lahteet", {"nimi": nimi, "osoite": url}, csrf=c)
    for url, syy in [
        ("http://10.0.0.1/lista.m3u", "IP"),
        ("http://127.0.0.1:9700/lista.m3u", "IP"),
        ("ftp://localhost/lista.m3u", "http"),
        ("http://media.example.test/lista.m3u", "kodin"),
        (f"{B}/ohjaa_lista.m3u", "uudelleenohjaus"),
        (f"{B}/iso.m3u", "5 Mt"),
        (f"{B}/sivu.html", "M3U"),
        (f"{B}/tyhja.m3u", "kelvollisia"),
    ]:
        st, js, _ = lisaa(j, jc, url)
        check(f"hylätty: {url} ({syy})", st == 400 and syy in json.dumps(js, ensure_ascii=False), (st, js))
    hosts = open("/etc/hosts").read()
    if HOSTS_RIVI not in hosts:
        with open("/etc/hosts", "a") as f:
            f.write("\n" + HOSTS_RIVI + "\n")
    try:
        st, js, _ = lisaa(j, jc, "http://sisainen.testi:9700/lista.m3u")
        check("nimi, joka osoittaa sisäverkkoon, hylätään yhteyden hetkellä", st == 400 and "julkiseen" in json.dumps(js, ensure_ascii=False), (st, js))
    finally:
        with open("/etc/hosts") as f:
            rivit = [r for r in f.read().splitlines() if r.strip() != HOSTS_RIVI]
        with open("/etc/hosts", "w") as f:
            f.write("\n".join(rivit) + "\n")
    pyynnot = iptv("GET", "/_test/state")["pyynnot"]
    check("ohjausta sisäverkkoon ei seurattu (testi-IPTV:hen vain alkuperäinen pyyntö)", pyynnot.count("/ohjaa_lista.m3u") == 1, pyynnot)

    print("O2. Lista")
    st, js, _ = lisaa(j, jc, f"{B}/lista.m3u", "Testilista")
    check("lista lisätty: 5 kanavaa, 3 ohitettu", st == 201 and js["kanavia"] == 5 and js["ohitettu"] == 3, (st, js))
    lid = js["id"]
    check("ryhmät järjestyksessä", [g["nimi"] for g in js["ryhmat"]] == ["Uutiset", "Urheilu", "Muut"]
          and [g["kanavia"] for g in js["ryhmat"]] == [1, 1, 3], js["ryhmat"])
    st, js, _ = lisaa(j, jc, f"{B}/lista.m3u", "Sama")
    check("sama lista uudelleen = 409", st == 409, (st, js))
    st, js, _ = lisaa(j, jc, f"{B}/ohjaa_sama.m3u", "Ohjattu")
    check("ohjaus samalle palvelimelle sallittu", st == 201 and js["kanavia"] == 5, (st, js))
    j.api("DELETE", f"/api/livetv/omat/lahteet/{js['id']}", csrf=jc)
    st, js, _ = j.api("GET", f"/api/livetv/omat/lahteet/{lid}/kanavat")
    check("listan kanavat", st == 200 and js["yhteensa"] == 5 and [k["nimi"] for k in js["kanavat"]][:2] == ["Testi Uutiset", "Testi Urheilu"]
          and all(k["palvelin"] == "localhost" and k["valittu"] is False for k in js["kanavat"]), js)
    st, js, _ = j.api("GET", f"/api/livetv/omat/lahteet/{lid}/kanavat?haku=UUT")
    check("haku (kirjainkoko ei vaikuta)", js["yhteensa"] == 1 and js["kanavat"][0]["nimi"] == "Testi Uutiset", js)
    st, js, _ = j.api("GET", f"/api/livetv/omat/lahteet/{lid}/kanavat?ryhma=Muut")
    check("ryhmä", js["yhteensa"] == 3, js)
    st, js, _ = a.api("GET", f"/api/livetv/omat/lahteet/{lid}/kanavat")
    check("toisen tilin lista = 404", st == 404, st)

    print("O3. Valinta ja toistokoe")
    st, js, _ = j.api("PUT", f"/api/livetv/omat/lahteet/{lid}/valinnat", {"lisaa": [0, 1, 2, 3, 4]}, csrf=jc)
    k = {x["nimi"]: x for x in (js or {}).get("kanavat", [])}
    check("viisi valittu, numerot 500–504", st == 200 and sorted(x["numero"] for x in k.values()) == [500, 501, 502, 503, 504], (st, js))
    check("toimivat: Uutiset ja Urheilu", k.get("Testi Uutiset", {}).get("toimii") is True and k.get("Testi Urheilu", {}).get("toimii") is True, k)
    # beta.34: ohjaus samalle palvelimelle (toiseen hakemistoon) toistuu.
    check("ohjaava toistuu (sama palvelin)", k["Ohjaava"]["toimii"] is True, k["Ohjaava"])
    check("salattu ei toistu", k["Salattu"]["toimii"] is False and "salattu" in k["Salattu"]["syy"], k["Salattu"])
    check("palat muualla odottavat palvelimen hyväksyntää (beta.34)", k["Muualla"]["toimii"] is False
          and "cdn.testi" in k["Muualla"]["syy"] and "hyväksyntää" in k["Muualla"]["syy"], k["Muualla"])
    check("palvelin odottaa", all(x["tila"] == "odottaa" and x["palvelin"] == "localhost" for x in k.values()), k)
    st, js, _ = j.api("PUT", f"/api/livetv/omat/lahteet/{lid}/valinnat", {"lisaa": [0]}, csrf=jc)
    check("sama kanava uudelleen ei kahdennu", st == 200 and len(js["kanavat"]) == 5, (st, js))
    st, js, _ = j.api("PUT", f"/api/livetv/omat/lahteet/{lid}/valinnat", {"lisaa": [99]}, csrf=jc)
    check("tuntematon indeksi = 400", st == 400, st)
    uutiset = k["Testi Uutiset"]["id"]

    print("O4. Palvelin odottaa")
    own = channels(j)
    check("odottavat kanavat eivät näy kanavalistassa", own == [], own)
    st, js, _ = play(j, jme, uutiset)
    check("toisto odottavalta palvelimelta = 403", st == 403 and "hyväksyntää" in json.dumps(js, ensure_ascii=False), (st, js))
    st, js, _ = j.api("GET", "/api/admin/kanavalahteet")
    check("ylläpitäjän lista ei-ylläpitäjälle = 403", st == 403, st)
    st, js, _ = a.api("GET", "/api/admin/kanavalahteet")
    p = next((x for x in (js or {}).get("palvelimet", []) if x["palvelin"] == "localhost"), {})
    cdn = next((x for x in (js or {}).get("palvelimet", []) if x["palvelin"] == "cdn.testi"), {})
    check("palojen palvelin odottaa, liittyy listan palvelimeen (beta.34)", cdn.get("tila") == "odottaa" and cdn.get("liittyy") == "localhost", cdn)
    check("ylläpitäjä näkee odottavan palvelimen", st == 200 and js["odottaa"] == 2 and p["palvelin"] == "localhost" and p["tila"] == "odottaa"
          and p["pyytaja"] == "Onni Testi" and p["kanavia"] == 5 and "Testi Uutiset" in p["esimerkit"]
          and p["listat"] == [f"{B}/lista.m3u"], js)
    end = time.time() + 8
    viestit = []
    while time.time() < end:
        viestit = [m for m in mx()["messages"] if "hyväksyntää: localhost" in json.dumps(m, ensure_ascii=False)]
        if viestit:
            break
        time.sleep(0.3)
    teksti = json.dumps(viestit[:1], ensure_ascii=False)
    check("Matrix-ilmoitus ylläpitäjälle", len(viestit) == 1 and "localhost" in teksti and "Onni Testi" in teksti
          and "/asetukset#kanavalahteet" in teksti, viestit)
    # Matrix-viesti ehtii perille ennen kuin ydin kirjaa lähetyksen tietokantaan: odota hetki (vältetään kisa).
    merkitty = ""
    end = time.time() + 5
    while time.time() < end:
        merkitty = psql("select matrix_ilmoitettu_at is not null from oma_palvelin where palvelin = 'localhost'")
        if merkitty == "t":
            break
        time.sleep(0.2)
    check("ilmoitus merkitty lähetetyksi", merkitty == "t", merkitty)

    print("O5. Hyväksyntä ja toisto")
    st, _, _ = j.api("POST", "/api/admin/kanavalahteet/localhost/hyvaksy", {}, csrf=jc)
    check("ei-ylläpitäjä ei voi hyväksyä", st == 403, st)
    st, _, _ = a.api("POST", "/api/admin/kanavalahteet/localhost/hyvaksy", {}, csrf=ame["csrf"])
    check("ylläpitäjä hyväksyy", st == 204, st)
    own = channels(j)
    check("hyväksytyt kanavat kanavalistassa numeroin 500–", own and [c["number"] for c in own] == ["500", "501", "502", "503", "504"]
          and own[0]["name"] == "Testi Uutiset" and own[0]["other"] is True and own[0]["image"] is None, own)
    iptv("POST", "/_test/reset", {})
    st, lp, _ = play(j, jme, uutiset)
    check("toisto läpivientinä", st == 200 and lp["mode"] == "passthrough" and lp["url"].startswith("/stream/v1.")
          and lp["url"].endswith("/master.m3u8"), (st, lp))
    st, _, raw = request(CORE, "GET", lp["url"])
    check("master ytimen kautta", st == 200 and b"v1/index.m3u8" in raw, (st, raw[:120]))
    base = lp["url"].rsplit("/", 1)[0]
    st, _, raw = request(CORE, "GET", base + "/v1/index.m3u8")
    check("laadun soittolista ytimen kautta", st == 200 and b"seg0.ts" in raw, (st, raw[:120]))
    st, _, raw = request(CORE, "GET", base + "/v1/seg0.ts")
    check("pala ytimen kautta", st == 200 and raw[:1] == b"\x47", (st, raw[:8]))
    st, _, raw = request(CORE, "GET", base + "/../../../lista.m3u")
    check("hakemiston ulkopuolelle ei pääse", st in (403, 404), st)
    pyynnot = iptv("GET", "/_test/state")["pyynnot"]
    check("testi-IPTV:hen vain lähetyksen polut", set(pyynnot) <= {"/hls/uutiset/master.m3u8", "/hls/uutiset/v1/index.m3u8", "/hls/uutiset/v1/seg0.ts"}
          and len(pyynnot) >= 3, pyynnot)
    time.sleep(1.5)
    check("tilastoihin kanavan nimi", psql(f"select laji || '|' || title from katselu where item_id = '{uutiset}' limit 1") == "suora|Testi Uutiset",
          psql(f"select laji, title from katselu where item_id = '{uutiset}'"))

    print("O6. Toinen tili, lapsi ja aikuinen")
    check("toisen tilin kanavalistassa ei omia", channels(a) == [], channels(a))
    st, _, _ = play(a, ame, uutiset)
    check("toisen tilin kanavaa ei voi toistaa (404)", st == 404, st)
    st, child, _ = j.api("POST", "/api/profiles", {"name": "Lapsi", "kind": "child", "maxRating": "7", "liveTv": True,
                                                   "avatarColor": "#4caf50"}, csrf=jc)
    st2, aikuinen, _ = j.api("POST", "/api/profiles", {"name": "Aikuinen", "kind": "adult", "avatarColor": "#2196f3"}, csrf=jc)
    check("lapsen ja aikuisen profiilit", st == 200 and st2 == 200, (st, child, st2, aikuinen))
    j.api("POST", "/api/session/profile", {"profileId": child["id"]}, csrf=jc)
    st, _ = omat(j)
    check("lapsi ei hallitse omia kanavia (403)", st == 403, st)
    check("lapsen kanavalistassa ei omia, vaikka suora TV on sallittu", channels(j) == [], channels(j))
    st, _, _ = play(j, jme, uutiset)
    check("lapsi ei toista omaa kanavaa (404)", st == 404, st)
    j.api("POST", "/api/session/profile", {"profileId": aikuinen["id"]}, csrf=jc)
    check("aikuisen profiili näkee tilin omat kanavat", len(channels(j) or []) == 5, channels(j))
    st, _ = omat(j)
    check("aikuinen ei hallitse (vain pääprofiili, 403)", st == 403, st)
    j.api("POST", "/api/session/profile", {"profileId": jme["ownerId"]}, csrf=jc)

    print("O7. Hylkäys")
    st, lp, _ = play(j, jme, uutiset)
    vanha = lp["url"]
    st, _, _ = a.api("POST", "/api/admin/kanavalahteet/localhost/hylkaa", {"syy": "Ei lähetysyhtiön oma jakelu"}, csrf=ame["csrf"])
    check("ylläpitäjä hylkää", st == 204, st)
    st, js, _ = play(j, jme, uutiset)
    check("hylätyn palvelimen kanava ei toistu (403)", st == 403, (st, js))
    st, _, _ = request(CORE, "GET", vanha)
    check("aiemmin annettu striimiosoite lakkaa toimimasta", st == 403, st)
    st, js = omat(j)
    k = {x["nimi"]: x for x in js["kanavat"]}
    check("käyttäjä näkee hylkäyksen ja syyn", k["Testi Uutiset"]["tila"] == "hylatty"
          and k["Testi Uutiset"]["palvelinSyy"] == "Ei lähetysyhtiön oma jakelu", k["Testi Uutiset"])
    check("hylätyt eivät kanavalistassa", channels(j) == [], channels(j))
    a.api("POST", "/api/admin/kanavalahteet/localhost/hyvaksy", {}, csrf=ame["csrf"])
    st, _, _ = play(j, jme, uutiset)
    check("uusi hyväksyntä palauttaa toiston", st == 200, st)

    print("O8. Päivitä lista")
    iptv("POST", "/_test/versio", {"versio": 2})
    st, js, _ = j.api("POST", f"/api/livetv/omat/lahteet/{lid}/paivita", {}, csrf=jc)
    check("päivitys: muuttunut osoite ja poistunut kanava", st == 200 and [m["nimi"] for m in js["muuttuneet"]] == ["Testi Uutiset"]
          and [p["nimi"] for p in js["poistuneet"]] == ["Testi Urheilu"] and js["kanavia"] == 5, (st, js))
    uusi = js["muuttuneet"][0]["uusi"]
    st, js = omat(j)
    k = {x["nimi"]: x for x in js["kanavat"]}
    check("valitut eivät muuttuneet itsestään", len(js["kanavat"]) == 5 and k["Testi Urheilu"]["numero"] == 501, js["kanavat"])
    st, js, _ = j.api("PUT", f"/api/livetv/omat/lahteet/{lid}/valinnat", {"poista": [uutiset], "lisaa": [uusi]}, csrf=jc)
    k = {x["nimi"]: x for x in js["kanavat"]}
    check("käyttäjä ottaa uuden osoitteen: sama numero, toimii", st == 200 and k["Testi Uutiset"]["numero"] == 500
          and k["Testi Uutiset"]["toimii"] is True, k.get("Testi Uutiset"))

    print("O9. Ylläpitäjän lisäys, poisto ja rajat")
    psql("delete from oma_palvelin where palvelin = 'localhost'")
    st, js, _ = lisaa(a, ame["csrf"], f"{B}/lista.m3u", "Ainon lista")
    st, js, _ = a.api("PUT", f"/api/livetv/omat/lahteet/{js['id']}/valinnat", {"lisaa": [0]}, csrf=ame["csrf"])
    check("ylläpitäjän oma lisäys hyväksytään samalla", st == 200 and js["kanavat"][0]["tila"] == "hyvaksytty", (st, js))
    check("ylläpitäjän kanavalistassa oma kanava", len(channels(a) or []) == 1, channels(a))
    st, js, _ = j.api("PUT", f"/api/livetv/omat/lahteet/{lid}/valinnat", {"lisaa": list(range(51))}, csrf=jc)
    check("yli 50 kerralla = 400", st == 400, st)
    st, _, _ = j.api("DELETE", f"/api/livetv/omat/kanavat/{k['Salattu']['id']}", csrf=jc)
    check("kanavan poisto", st == 204 and len(omat(j)[1]["kanavat"]) == 4, st)
    st, js, _ = j.api("POST", f"/api/livetv/omat/kanavat/{k['Muualla']['id']}/kokeile", {}, csrf=jc)
    check("uusi toistokoe", st == 200 and js["toimii"] is False and "cdn.testi" in js["syy"], (st, js))

    print("O10. Cast")
    # Olohuoneen telkkari on testissä vain ylläpitäjälle (DEPLEX_CAST_DEVICES:n oletus): Ainon oma kanava.
    st, cl, _ = j.api("POST", "/api/cast/olohuone/play", {"channelId": k["Testi Urheilu"]["id"]}, csrf=jc)
    check("television käyttöoikeus ennallaan (ei-ylläpitäjälle 404)", st == 404, st)
    nk = channels(a)[0]
    st, cl, _ = a.api("POST", "/api/cast/olohuone/play", {"channelId": nk["id"]}, csrf=ame["csrf"])
    sess = cl.get("session") if st == 200 else None
    cm = cast_state().get("media") or {}
    check("oma kanava televisioon läpivientinä", sess and sess["kind"] == "live" and sess["title"] == "Testi Uutiset"
          and "/stream/v1." in cm.get("contentId", "") and "/ext/" in cm.get("contentId", "")
          and cm.get("streamType") == "LIVE", (st, cl, cm.get("contentId")))
    st, cl, _ = a.api("POST", "/api/cast/olohuone/play", {"channelId": k["Testi Urheilu"]["id"]}, csrf=ame["csrf"])
    check("toisen tilin omaa kanavaa ei castata (404)", st == 404, (st, cl))
    a.api("POST", "/api/cast/olohuone/control", {"action": "stop"}, csrf=ame["csrf"])

    st, _, _ = j.api("DELETE", f"/api/livetv/omat/lahteet/{lid}", csrf=jc)
    st2, js = omat(j)
    check("listan poisto poistaa sen kanavat", st == 204 and js["lahteet"] == [] and js["kanavat"] == [], (st, js))
    check("tapahtumat lokissa", ydin_log_count("omat kanavat: ylläpitäjän päätös") >= 3 and ydin_log_count("omat kanavat: lista lisätty") >= 2)

    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: {FAILS}")
        sys.exit(1)
    print("Kaikki omien kanavien testit läpi.")


if __name__ == "__main__":
    main()
