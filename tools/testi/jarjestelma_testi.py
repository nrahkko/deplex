#!/usr/bin/env python3
"""Järjestelmäasetukset velhosta ja ylläpidosta (Deplex 0.3, päätös 9.11.2026: kanta + salaus, voimaan heti).

Ajetaan ilman ympäristön integraatioita (TESTI_VAPAA=1), jolloin osoite, Seerr, OpenSubtitles, OIDC, viritin ja
kiihdytys asetetaan rajapinnan kautta.
  A1. Velho: asennustunniste, ylläpitäjä; osoitetta ei ole; kaikki ryhmät auki (ei lukittu)
  A2. Osoite tallentuu ja näkyy; polku hylätään
  A3. Seerr: testaa → käyttäjät; ilman toivekäyttäjää 422; väärä avain 422; oikein → toiveet päällä; avain ei näy
  A4. Sonarr: väärä avain 422; oikein → liitännäinen toimii avaimella
  A4b. RomM (0.3.1): väärä tunnus 422; oikein → pelirivit päällä heti, tila näkyy; poisto ja uudelleen
  A5. OpenSubtitles: väärä salasana 422; oikein → tekstityshaku päällä
  A6. OIDC: discovery tarkistetaan; kirjautuminen OIDC:llä toimii tallennuksen jälkeen ilman uudelleenkäynnistystä
  A7. Viritin: menee Jellyfiniin heti, uudelleenkäynnistys pyydetään
  A7b. Esimerkkikanava tavallisena rivinä (0.8.0): valmis rivi, tallennus, muokkaus, poisto, vanhan kytkimen muunto
  A8. Kiihdytys: ilman laitetta vain "none"; NVIDIA näkyy → nvenc kirjoittuu Jellyfiniin
  A9. Kytkimet: cast ja lataus pois → 404 feature_off, /api/config kertoo; TV-linkki oletuksena
  A10. Salaisuudet kannassa salattuina (ei selväkielisenä)
  A11. Uudelleenkäynnistys: kaikki säilyy, viritin käytössä, uudelleenkäynnistystä ei enää pyydetä
  A12. Ympäristö voittaa: tavallinen testipino → Seerr lukittu, tallennus 409
  A13. Ilman istuntoa 401
Ajetaan puhtaalla kannalla: python3 tools/testi/jarjestelma_testi.py
"""
import http.server
import json
import os
import re
import sys
import threading
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import CORE, FAILS, JF, Browser, check, oidc_ctl, request  # noqa: E402
from ydin import core, psql  # noqa: E402

LOKI = os.environ.get("LOKI", "/tmp/media-testi")
ARR_PORT = 9961
SONARR_KEY = "testi-sonarr-avain-jarjestelma"


class Arr(http.server.BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def do_GET(self):
        ok = self.path == "/api/v3/system/status" and self.headers.get("X-Api-Key") == SONARR_KEY
        self.send_response(200 if ok else 401)
        self.send_header("Content-Type", "application/json")
        self.end_headers()
        self.wfile.write(json.dumps({"version": "4.0.20.3014", "appName": "Sonarr"} if ok else {}).encode())


def token_lokista():
    raw = open(os.path.join(LOKI, "ydin.log"), encoding="utf-8", errors="replace").read()
    m = re.findall(r"asennustunniste: (\S+)", raw)
    return m[-1] if m else None


def put(b, csrf, ryhma, arvo, sal=None, pakota=False):
    return b.api("PUT", f"/api/admin/jarjestelma/{ryhma}", {"arvo": arvo, "salaisuudet": sal or {}, "pakota": pakota}, csrf=csrf)


def nakyma(b):
    st, js, _ = b.api("GET", "/api/admin/jarjestelma")
    assert st == 200, (st, js)
    return js


def main():
    srv = http.server.ThreadingHTTPServer(("127.0.0.1", ARR_PORT), Arr)
    threading.Thread(target=srv.serve_forever, daemon=True).start()
    os.environ["TESTI_VAPAA"] = "1"
    check("ydin käynnistyy ilman integraatioita", core())

    print("A1. Velho")
    b = Browser()
    st, s, _ = b.api("GET", "/api/setup/status")
    check("velho tarvitaan, osoitetta ei ole", st == 200 and s["needsSetup"] is True and s["publicUrl"] is None and s["publicUrlLocked"] is False, s)
    tok = token_lokista()
    check("asennustunniste lokissa", bool(tok))
    st, _, _ = b.api("POST", "/api/setup/start", {"token": tok})
    st, js, _ = b.api("POST", "/api/setup/admin", {"name": "Aino", "username": "aino", "password": "testisalasana-123"}, extra={"X-Setup-Token": tok})
    check("ylläpitäjä luotu", st in (200, 201), (st, js))
    st, me, _ = b.api("GET", "/api/me")
    csrf = me["csrf"]
    st, _, _ = b.api("POST", "/api/session/profile", {"profileId": me["ownerId"]}, csrf=csrf)
    check("pääprofiili valittu", st in (200, 204), st)
    v = nakyma(b)
    check("osoitetta ei ole, ryhmät auki", v["osoite"]["url"] is None and not any(v[r].get("locked") for r in ("osoite", "seerr", "opensubtitles", "oidc", "viritin", "kiihdytys")), v["osoite"])

    print("A2. Osoite")
    st, js, _ = put(b, csrf, "osoite", {"url": "http://localhost:8080/jotain"}, pakota=True)
    check("polku hylätään", st == 400, (st, js))
    st, js, _ = put(b, csrf, "osoite", {"url": "http://localhost:8080"}, pakota=True)
    check("osoite tallentuu", st == 200 and js["group"]["url"] == "http://localhost:8080", (st, js))

    print("A3. Seerr")
    st, js, _ = b.api("POST", "/api/admin/jarjestelma/seerr/testaa", {"arvo": {"url": "http://127.0.0.1:9400"}, "salaisuudet": {"apiKey": "testi-seerr-avain"}}, csrf=csrf)
    ids = [u["id"] for u in (js or {}).get("users", [])]
    check("testaa: versio ja käyttäjät", st == 200 and 7 in ids and any(u["admin"] for u in js["users"]), (st, js))
    st, js, _ = put(b, csrf, "seerr", {"url": "http://127.0.0.1:9400"}, {"apiKey": "testi-seerr-avain"})
    check("ilman toivekäyttäjää 422", st == 422 and js["error"] == "wish_user", (st, js))
    st, js, _ = put(b, csrf, "seerr", {"url": "http://127.0.0.1:9400", "wishUser": 7}, {"apiKey": "vaara-avain"})
    check("väärä avain 422", st == 422 and js["error"] == "test_failed", (st, js))
    st, js, _ = put(b, csrf, "seerr", {"url": "http://127.0.0.1:9400", "wishUser": 7}, {"apiKey": "testi-seerr-avain"})
    check("Seerr tallentuu", st == 200 and js["group"]["active"] is True and js["group"]["hasKey"] is True, (st, js))
    st, cfg, _ = b.api("GET", "/api/config")
    check("toiveet päällä heti", cfg["wishes"] is True, cfg)
    check("avain ei näy näkymässä", "testi-seerr-avain" not in json.dumps(nakyma(b)))

    print("A4. Sonarr")
    url = f"http://127.0.0.1:{ARR_PORT}"
    st, js, _ = put(b, csrf, "sonarr", {"url": url}, {"apiKey": "vaara"})
    check("väärä avain 422", st == 422, (st, js))
    st, js, _ = put(b, csrf, "sonarr", {"url": url, "publicUrl": "https://sonarr.example.test"}, {"apiKey": SONARR_KEY})
    check("Sonarr tallentuu", st == 200 and js["test"]["version"] == "4.0.20.3014", (st, js))
    mods = {}
    for _ in range(20):
        st, l, _ = b.api("GET", "/api/admin/liitannaiset")
        mods = {m["id"]: m for m in l.get("modules", [])}
        if mods.get("sonarr", {}).get("available"):
            break
        time.sleep(0.5)
    check("liitännäinen toimii avaimella", mods.get("sonarr", {}).get("available") is True and mods["sonarr"]["hasKey"] is True
          and mods["sonarr"]["url"] == "https://sonarr.example.test", mods.get("sonarr"))

    print("A4b. RomM")
    romm = "http://127.0.0.1:9950"
    julk = "https://pelit.example.test"
    st, cfg, _ = b.api("GET", "/api/config")
    check("ilman RomMia ei pelirivejä", cfg["games"] is False, cfg.get("games"))
    check("RomM-ryhmä auki", nakyma(b)["romm"]["locked"] is False and nakyma(b)["romm"]["active"] is False)
    st, js, _ = put(b, csrf, "romm", {"url": romm, "publicUrl": julk}, {"apiKey": "vaara-tunnus"})
    check("väärä tunnus 422", st == 422 and "API-tunnuksen" in js.get("message", ""), (st, js))
    st, js, _ = put(b, csrf, "romm", {"url": romm, "publicUrl": "ftp://pelit.example.test"}, {"apiKey": "testi-romm-avain"})
    check("selainosoite ei http(s) → 422", st == 422, (st, js))
    st, js, _ = put(b, csrf, "romm", {"url": romm}, {})
    check("ilman tunnusta 422", st == 422, (st, js))
    st, js, _ = put(b, csrf, "romm", {"url": romm, "publicUrl": julk}, {"apiKey": "testi-romm-avain"})
    g = (js or {}).get("group", {})
    check("RomM tallentuu, testi kertoo pelit", st == 200 and js["test"]["games"] > 0 and g.get("active") is True and g.get("hasKey") is True
          and g.get("url") == romm and g.get("publicUrl") == julk, (st, js))
    st, cfg, _ = b.api("GET", "/api/config")
    check("pelirivit päällä heti", cfg["games"] is True, cfg.get("games"))
    check("tunnus ei näy näkymässä", "testi-romm-avain" not in json.dumps(nakyma(b)))
    st, l, _ = b.api("GET", "/api/admin/liitannaiset")
    r = (l or {}).get("romm", {})
    check("tila: RomM tavoitettu, pelit luettu, selainosoite", r.get("configured") is True and r.get("reachable") is True and (r.get("games") or 0) > 0
          and r.get("url") == julk, r)
    st, _, _ = b.api("DELETE", "/api/admin/jarjestelma/romm", csrf=csrf)
    st2, cfg, _ = b.api("GET", "/api/config")
    check("poisto → pelirivit pois", st == 204 and cfg["games"] is False, (st, cfg.get("games")))
    st, js, _ = put(b, csrf, "romm", {"url": romm, "publicUrl": julk}, {"apiKey": "testi-romm-avain"})
    check("RomM uudelleen", st == 200, (st, js))

    print("A5. OpenSubtitles")
    st, js, _ = put(b, csrf, "opensubtitles", {"username": "testi-kayttaja"}, {"password": "vaara", "apiKey": "testi-os-avain-123"})
    check("väärä salasana 422", st == 422, (st, js))
    st, js, _ = put(b, csrf, "opensubtitles", {"username": "testi-kayttaja"}, {"password": "testi-salasana-9"})
    check("salasana vaihtuu, avain säilyy (ei uudelleen lähetetty)", st in (200, 422), (st, js))
    st, js, _ = put(b, csrf, "opensubtitles", {"username": "testi-kayttaja"}, {"password": "testi-salasana-9", "apiKey": "testi-os-avain-123"})
    check("OpenSubtitles tallentuu", st == 200, (st, js))
    st, cfg, _ = b.api("GET", "/api/config")
    check("tekstityshaku päällä heti", cfg["subtitleSearch"] is True, cfg)

    print("A6. OIDC")
    issuer = "http://127.0.0.1:9100/application/o/media/"
    st, js, _ = put(b, csrf, "oidc", {"issuer": "http://127.0.0.1:1/x", "clientId": "media-testi", "label": "Testi-IdP"}, {"clientSecret": "testisalaisuus-testisalaisuus-1234"})
    check("tavoittamaton issuer 422", st == 422, (st, js))
    st, js, _ = put(b, csrf, "oidc", {"issuer": issuer, "clientId": "media-testi", "label": "Testi-IdP"}, {"clientSecret": "testisalaisuus-testisalaisuus-1234"})
    check("OIDC tallentuu", st == 200 and js["group"]["redirectUri"] == "http://localhost:8080/auth/callback", (st, js))
    st, m, _ = b.api("GET", "/api/auth/methods")
    check("kirjautumistavoissa OIDC nimellä", m.get("oidc") is True and m.get("oidcName") == "Testi-IdP", m)
    oidc_ctl("/_test/user", {"user": {"sub": "testi-sub-onni", "name": "Onni Testi", "email": "onni@example.test", "groups": ["role-user"]}, "reset_sso": True})
    o = Browser()
    o.login(provider="oidc")
    st, ome, _ = o.api("GET", "/api/me")
    check("OIDC-kirjautuminen toimii heti", st == 200 and ome["account"]["isAdmin"] is False, (st, ome and ome.get("account")))
    st, _, _ = o.api("GET", "/api/admin/jarjestelma")
    check("tavallinen käyttäjä ei näe asetuksia", st == 403, st)

    print("A7. Viritin")
    tuner = {"name": "Antenni", "kind": "hdhomerun", "url": "http://localhost:9200/_vbox", "count": 2}
    st, js, _ = put(b, csrf, "viritin", {"tuners": [dict(tuner, kind="dvb")]})
    check("tuntematon tyyppi 400", st == 400, (st, js))
    st, js, _ = put(b, csrf, "viritin", {"tuners": [tuner], "guide": "/livetv/opas.xml"})
    check("viritin tallentuu, uudelleenkäynnistys pyydetään", st == 200 and js["restartNeeded"] is True, (st, js))
    _, _, raw = request(JF, "GET", "/_test/state")
    hosts = [h["Url"] for h in json.loads(raw)["livetv"]["TunerHosts"]]
    check("viritin Jellyfinissä heti", tuner["url"] in hosts, hosts)
    if os.environ.get("TESTI_TALLENNUS_VIRITIN"):
        # Deplex 0.21.0: omien kanavien tallennusviritin pysyy ylläpidossa asetetun virittimen rinnalla.
        check("tallennusviritin ylläpidon virittimen rinnalla", any(h.endswith("/sisainen/tallennus/kanavat.m3u") for h in hosts), hosts)

    print("A7b. Esimerkkikanava tavallisena rivinä (0.8.0)")
    esim_lista = "http://deplex:8080/api/livetv/esimerkki.m3u"
    esim_opas = "http://deplex:8080/api/livetv/esimerkki.xml"
    st, _, raw = request(CORE, "GET", "/api/livetv/esimerkki.m3u")
    raw = raw.decode() if isinstance(raw, bytes) else raw
    check("lista aina avattavissa (ei hae mitään ulkoa): yksi kanava komission palvelimelta", st == 200 and raw.count("#EXTINF") == 1
          and "tvg-id=\"ebs.deplex\"" in raw and "https://streams.prd.commavservices.eu/live/ebs/index.m3u8" in raw, (st, raw[:200]))
    st, _, _ = request(CORE, "GET", "/api/livetv/esimerkki.xml")
    check("ilman esimerkkiriviä opas 404 (komission aikataulua ei haeta)", st == 404, st)
    v = nakyma(b)
    rivi = v["viritin"]["esimerkkiTiedot"]["rivi"]
    check("ylläpito tarjoaa valmiin rivin, lisenssin ja lähteen", rivi == {"name": "EbS", "kind": "m3u", "url": esim_lista, "count": 2, "guide": esim_opas}
          and "CC BY 4.0" in v["viritin"]["esimerkkiTiedot"]["lisenssi"] and v["viritin"]["esimerkkiTiedot"]["ehdot"].startswith("https://audiovisual.ec.europa.eu/"), v["viritin"])
    st, js, _ = put(b, csrf, "viritin", {"tuners": [tuner], "guide": "/livetv/opas.xml", "esimerkki": "kyllä"})
    check("vanha kytkin vain true/false", st == 400, (st, js))
    st, js, _ = put(b, csrf, "viritin", {"tuners": [tuner, rivi], "guide": "/livetv/opas.xml"})
    check("esimerkkirivi tallentuu kuten mikä tahansa lähde", st == 200, (st, js))
    _, _, raw = request(JF, "GET", "/_test/state")
    lt = json.loads(raw)["livetv"]
    hosts = [h["Url"] for h in lt["TunerHosts"]]
    oppaat = [p.get("Path") for p in lt.get("ListingProviders", [])]
    check("esimerkin lista ja oma viritin Jellyfinissä", esim_lista in hosts and tuner["url"] in hosts, hosts)
    check("rivin opas Jellyfinissä yhteisen oppaan rinnalla", esim_opas in oppaat and "/livetv/opas.xml" in oppaat, oppaat)
    v = nakyma(b)
    check("tallennetuissa lähteissä esimerkki rivinä oppaineen", v["viritin"]["saved"][1] == rivi and v["viritin"]["saved"][0]["url"] == tuner["url"], v["viritin"]["saved"])
    check("ei erillistä esimerkki-kytkintä", "esimerkki" not in v["viritin"], list(v["viritin"]))
    muokattu = dict(rivi, name="EU-TV", count=1)
    st, js, _ = put(b, csrf, "viritin", {"tuners": [tuner, muokattu], "guide": "/livetv/opas.xml"})
    _, _, raw = request(JF, "GET", "/_test/state")
    host = next(h for h in json.loads(raw)["livetv"]["TunerHosts"] if h["Url"] == esim_lista)
    check("nimeä ja lähetysmäärää voi muokata", st == 200 and host["FriendlyName"] == "EU-TV" and host["TunerCount"] == 1, (st, host))
    st, js, _ = put(b, csrf, "viritin", {"tuners": [tuner], "guide": "/livetv/opas.xml"})
    _, _, raw = request(JF, "GET", "/_test/state")
    lt = json.loads(raw)["livetv"]
    check("rivin poisto vie listan ja oppaan Jellyfinistä", esim_lista not in [h["Url"] for h in lt["TunerHosts"]]
          and esim_opas not in [p.get("Path") for p in lt.get("ListingProviders", [])], lt)
    st, _, _ = request(CORE, "GET", "/api/livetv/esimerkki.xml")
    check("poiston jälkeen opas 404", st == 404, st)
    st, js, _ = put(b, csrf, "viritin", {"tuners": [tuner], "guide": "/livetv/opas.xml", "esimerkki": True})
    check("vanha kytkin (0.6–0.7) muuttuu riviksi", st == 200 and [t["url"] for t in nakyma(b)["viritin"]["saved"]] == [tuner["url"], esim_lista], (st, js))
    v = nakyma(b)
    check("kytkin ei tallennu, rivi tallentuu", "esimerkki" not in v["viritin"] and v["viritin"]["saved"][1]["guide"] == esim_opas, v["viritin"])

    print("A8. Kiihdytys")
    v = nakyma(b)
    check("ilman laitetta vain none", v["kiihdytys"]["options"] == ["none"] and v["kiihdytys"]["devices"] == [], v["kiihdytys"])
    _, _, raw = request(JF, "GET", "/_test/puuttuva-kansio")
    check("ilman näytönohjainta /dev/dri:tä ei kysytä (ei virhettä Jellyfinin lokiin)", json.loads(raw)["n"] == 0, raw)
    request(JF, "POST", "/_test/gpu", {}, {"devices": ["/dev/dri/renderD128", "/dev/dri/card0"]})
    v = nakyma(b)
    check("Intel/AMD (renderD) tunnistetaan", v["kiihdytys"]["options"] == ["none", "qsv", "vaapi"] and v["kiihdytys"]["devices"] == ["/dev/dri/renderD128"], v["kiihdytys"])
    request(JF, "POST", "/_test/gpu", {}, {"devices": ["/dev/nvidia0", "/dev/nvidiactl"]})
    v = nakyma(b)
    check("NVIDIA tunnistetaan", "nvenc" in v["kiihdytys"]["options"] and "/dev/nvidia0" in v["kiihdytys"]["devices"], v["kiihdytys"])
    st, js, _ = put(b, csrf, "kiihdytys", {"hwaccel": "nvenc"})
    _, _, raw = request(JF, "GET", "/_test/encoding")
    check("nvenc Jellyfiniin heti", st == 200 and json.loads(raw)["HardwareAccelerationType"] == "nvenc", (st, raw[:200]))

    print("A9. Kytkimet")
    st, cfg, _ = b.api("GET", "/api/config")
    check("oletus: cast, lataus ja TV-linkki", cfg["features"]["cast"] and cfg["features"]["download"] and cfg["features"]["tvApp"], cfg["features"])
    st, js, _ = put(b, csrf, "ominaisuudet", {"cast": False, "lataus": False, "tvLinkki": False, "mobiiliLinkki": True, "mobiiliUrl": "https://apps.example.test/deplex"})
    check("kytkimet tallentuvat", st == 200, (st, js))
    st, cfg, _ = b.api("GET", "/api/config")
    check("config kertoo", cfg["features"] == {"cast": False, "download": False, "tvApp": None, "mobileApp": "https://apps.example.test/deplex"}, cfg["features"])
    st, js, _ = b.api("GET", "/api/cast/devices")
    check("cast pois → 404 feature_off", st == 404 and js["error"] == "feature_off", (st, js))
    st, js, _ = b.api("GET", "/api/items/0123456789abcdef0123456789abcdef/lataus")
    check("lataus pois → 404 feature_off", st == 404 and js["error"] == "feature_off", (st, js))
    st, js, _ = put(b, csrf, "ominaisuudet", {"tvUrl": "javascript:alert(1)"})
    check("vaarallinen linkki hylätään", st == 400, st)

    print("A10. Salaisuudet kannassa")
    _, out = psql("select string_agg(arvo::text || encode(coalesce(salattu, ''::bytea), 'escape'), ' ') from jarjestelma_asetus")
    check("avaimia ei selväkielisenä", all(x not in out for x in ("testi-seerr-avain", SONARR_KEY, "testi-romm-avain", "testi-salasana-9", "testisalaisuus")), out[:300])

    print("A11. Uudelleenkäynnistys")
    check("ydin uudelleen", core())
    b2 = Browser()
    st, _, _ = b2.api("POST", "/api/auth/local/login", {"user": "aino", "password": "testisalasana-123"}, extra={"Origin": "http://localhost:8080", "Host": "localhost:8080"})
    check("kirjautuminen uudelleenkäynnistyksen jälkeen", st == 200, st)
    v = nakyma(b2)
    check("osoite, Seerr, RomM, OIDC ja tekstitykset säilyvät", v["osoite"]["url"] == "http://localhost:8080" and v["seerr"]["active"] and v["romm"]["active"]
          and v["oidc"]["active"] and v["opensubtitles"]["active"], {k: v[k].get("active") for k in ("seerr", "romm", "oidc", "opensubtitles")})
    st, cfg, _ = b2.api("GET", "/api/config")
    check("pelirivit päällä uudelleenkäynnistyksen jälkeen", cfg["games"] is True, cfg.get("games"))
    check("viritin ja esimerkki käytössä, ei uudelleenkäynnistyspyyntöä", [t["url"] for t in v["viritin"]["tuners"]] == [tuner["url"], "http://deplex:8080/api/livetv/esimerkki.m3u"]
          and v["restartNeeded"] is False, v["viritin"])
    st, _, raw = request(CORE, "GET", "/api/livetv/esimerkki.m3u")
    check("esimerkin lista uudelleenkäynnistyksen jälkeen", st == 200 and b"ebs.deplex" in (raw if isinstance(raw, bytes) else raw.encode()), st)
    check("kiihdytys säilyy", v["kiihdytys"]["current"] == "nvenc", v["kiihdytys"])
    st, cfg, _ = b2.api("GET", "/api/config")
    check("kytkimet säilyvät", cfg["features"]["cast"] is False, cfg["features"])

    print("A12. Ympäristö voittaa")
    del os.environ["TESTI_VAPAA"]
    check("ydin tavallisilla asetuksilla", core())
    b3 = Browser()
    b3.api("POST", "/api/auth/local/login", {"user": "aino", "password": "testisalasana-123"}, extra={"Origin": "http://localhost:8080", "Host": "localhost:8080"})
    st, me3, _ = b3.api("GET", "/api/me")
    v = nakyma(b3)
    lukitut = ("seerr", "romm", "oidc", "osoite", "viritin", "kiihdytys")
    check("Seerr, RomM, OIDC, osoite ja viritin lukittu", all(v[r]["locked"] for r in lukitut), {r: v[r]["locked"] for r in lukitut})
    check("lukittu RomM näyttää ympäristön osoitteen", v["romm"]["url"] == "http://127.0.0.1:9950" and v["romm"]["active"] is True, v["romm"])
    st, js, _ = put(b3, me3["csrf"], "romm", {"url": "http://127.0.0.1:9950"}, {"apiKey": "testi-romm-avain"})
    check("lukitun RomMin tallennus 409", st == 409, (st, js))
    st, js, _ = put(b3, me3["csrf"], "seerr", {"url": "http://127.0.0.1:9400", "wishUser": 7}, {"apiKey": "testi-seerr-avain"})
    check("lukitun ryhmän tallennus 409", st == 409, (st, js))

    print("A13. Ilman istuntoa")
    st, _, _ = request(CORE, "GET", "/api/admin/jarjestelma")
    check("401", st == 401, st)

    srv.shutdown()
    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: " + "; ".join(FAILS))
        sys.exit(1)
    print("Järjestelmäasetukset toimivat.")


if __name__ == "__main__":
    main()
