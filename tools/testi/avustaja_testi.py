#!/usr/bin/env python3
"""Tekoälyavustajan kytkentä (0.42.0, MCP osoitteessa /mcp).

  V1. Oletuksena pois: /mcp 404, tunnistetta ei voi luoda
  V2. Kytkin ja tunniste: arvo näkyy kerran, kannassa vain tiiviste; oikeudet (CSRF, tavallinen käyttäjä)
  V3. Pääsy: ilman tunnistetta, väärällä tunnisteella, julkisesta osoitteesta ja vieraalla Originilla ei; tunniste ei
      kelpaa muuhun rajapintaan eikä istunto /mcp:hen
  V4. Vanha protokolla: initialize, notifications/initialized, tools/list, tools/call, tuntematon työkalu ja metodi
  V5. Uusi protokolla 2026-07-28: server/discover, _meta, otsakkeiden vastaavuus, väärä versio, tuntematon metodi 404
  V6. Työkalut: tila ja toistot ilman nimiä, tehtävät, ohjehaku, luonnos (ei lähetä, peittää tiedot)
  V7. Rajoitin 429; vanhentunut tunniste 401
  V8. Mitätöinti ja sammutus: tunnisteet pois, /mcp 404
Ajetaan puhtaaseen tietokantaan: sh tools/testi/kaynnista.sh && python3 tools/testi/avustaja_testi.py
"""
import json
import os
import subprocess
import sys
import time
import urllib.error
import urllib.parse
import urllib.request

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import FAILS, Browser, check, jf_ctl, oidc_ctl, ydin_log_count  # noqa: E402

OSOITE = "http://127.0.0.1:8080/mcp"
UUSI = "2026-07-28"
M = "io.modelcontextprotocol/"


def psql(sql):
    return subprocess.run(["su", "postgres", "-c", f"psql -tA -d media -c \"{sql}\""], capture_output=True, text=True).stdout.strip()


def post(runko, tunniste=None, otsakkeet=None, metodi="POST"):
    h = {"Content-Type": "application/json", "Accept": "application/json, text/event-stream", "X-Real-Ip": "192.168.1.50"}
    if tunniste:
        h["Authorization"] = f"Bearer {tunniste}"
    h.update(otsakkeet or {})
    data = runko if isinstance(runko, bytes) else json.dumps(runko).encode()
    r = urllib.request.Request(OSOITE, data=None if metodi == "GET" else data, headers=h, method=metodi)
    try:
        with urllib.request.urlopen(r, timeout=20) as v:
            t = v.read()
            return v.status, json.loads(t) if t else None
    except urllib.error.HTTPError as e:
        t = e.read()
        try:
            return e.code, json.loads(t)
        except ValueError:
            return e.code, None


def rpc(metodi, params=None, i=1):
    return {"jsonrpc": "2.0", "id": i, "method": metodi, "params": params or {}}


def uusi(metodi, params=None, **otsake):
    p = dict(params or {})
    p["_meta"] = {M + "protocolVersion": UUSI, M + "clientCapabilities": {}, M + "clientInfo": {"name": "testi", "version": "1"}}
    h = {"MCP-Protocol-Version": UUSI, "Mcp-Method": metodi}
    if metodi == "tools/call":
        h["Mcp-Name"] = p["name"]
    h.update({k.replace("_", "-"): v for k, v in otsake.items()})
    return rpc(metodi, p), h


def main():
    end = time.time() + 30
    while ydin_log_count("Jellyfin valmiina") < 1 and time.time() < end:
        time.sleep(0.3)
    oidc_ctl("/_test/user", {"user": {"sub": "testi-sub-aino", "name": "Aino Testi", "email": "aino@example.test",
                                      "groups": ["role-admin"]}, "reset_sso": True})
    a = Browser()
    a.login()
    _, me, _ = a.api("GET", "/api/me")
    csrf, owner = me["csrf"], me["ownerId"]
    a.api("POST", "/api/session/profile", {"profileId": owner}, csrf=csrf)
    _, me, _ = a.api("GET", "/api/me")
    csrf = me["csrf"]

    print("V1. Oletuksena pois")
    st, t, _ = a.api("GET", "/api/admin/avustaja")
    check("kytkentä pois, ei tunnisteita", st == 200 and t["enabled"] is False and t["tokens"] == [], (st, t))
    st, _ = post(rpc("initialize"))
    check("/mcp 404, kun pois", st == 404, st)
    st, _, _ = a.api("POST", "/api/admin/avustaja/tunnisteet", {"name": "x"}, csrf=csrf)
    check("tunnistetta ei voi luoda", st == 409, st)

    print("V2. Kytkin ja tunniste")
    st, _, _ = a.api("PUT", "/api/admin/avustaja", {"enabled": True})
    check("ilman CSRF-tarkistetta 403", st == 403, st)
    st, t, _ = a.api("PUT", "/api/admin/avustaja", {"enabled": True}, csrf=csrf)
    check("päälle", st == 200 and t["enabled"] and len(t["tools"]) == 7, (st, t))
    for b in ({"name": "  "}, {"name": "x" * 61}, {"name": "x", "days": 5}):
        st, _, _ = a.api("POST", "/api/admin/avustaja/tunnisteet", b, csrf=csrf)
        check(f"virheellinen hylätään {str(b)[:30]}", st == 400, st)
    st, t, _ = a.api("POST", "/api/admin/avustaja/tunnisteet", {"name": "Testityökalu", "days": 30}, csrf=csrf)
    tun = (t or {}).get("token") or ""
    check("tunniste luotu", st == 200 and tun.startswith("dplx_") and len(tun) > 40, (st, t))
    st, t, _ = a.api("GET", "/api/admin/avustaja")
    check("arvo ei näy uudelleen", "token" not in t and tun not in json.dumps(t) and len(t["tokens"]) == 1, t)
    check("kannassa vain tiiviste", tun not in psql("select encode(tiiviste,'escape') || nimi from avustaja_tunniste") and psql("select octet_length(tiiviste) from avustaja_tunniste") == "32")

    print("V3. Pääsy")
    st, _ = post(rpc("tools/list"))
    check("ilman tunnistetta 401", st == 401, st)
    st, _ = post(rpc("tools/list"), "dplx_" + "a" * 43)
    check("väärä tunniste 401", st == 401, st)
    st, _ = post(rpc("tools/list"), tun, {"X-Real-Ip": "203.0.113.9"})
    check("julkisesta osoitteesta 403", st == 403, st)
    st, _ = post(rpc("tools/list"), tun, {"Origin": "https://paha.example"})
    check("vieras Origin 403", st == 403, st)
    r = urllib.request.Request("http://127.0.0.1:8080/api/admin/status", headers={"Authorization": f"Bearer {tun}"})
    try:
        urllib.request.urlopen(r, timeout=5)
        st = 200
    except urllib.error.HTTPError as e:
        st = e.code
    check("tunniste ei kelpaa muuhun rajapintaan", st == 401, st)
    evaste = "; ".join(f"{k}={v}" for k, v in a.cookies.items())
    st, _ = post(rpc("tools/list"), None, {"Cookie": evaste})
    check("istunto ei kelpaa /mcp:hen", st == 401, st)
    st, _ = post(b"", tun, metodi="GET")
    check("GET 405", st == 405, st)

    print("V4. Vanha protokolla (initialize)")
    st, r = post(rpc("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "t", "version": "1"}}), tun)
    check("initialize neuvottelee version", st == 200 and r["result"]["protocolVersion"] == "2025-06-18" and "tools" in r["result"]["capabilities"], (st, r))
    st, r = post({"jsonrpc": "2.0", "method": "notifications/initialized"}, tun)
    check("ilmoitus 202 ilman runkoa", st == 202 and r is None, (st, r))
    h = {"MCP-Protocol-Version": "2025-06-18"}
    st, r = post(rpc("tools/list"), tun, h)
    tyokalut = r["result"]["tools"]
    check("työkalut: 7, kaikki vain luku", st == 200 and len(tyokalut) == 7 and all(x["annotations"]["readOnlyHint"] for x in tyokalut), tyokalut)
    check("vanhassa versiossa ei resultType-kenttää", "resultType" not in r["result"])
    st, r = post(rpc("ping"), tun, h)
    check("ping", st == 200 and r["result"] == {}, (st, r))
    st, r = post(rpc("tools/call", {"name": "poista_kaikki"}), tun, h)
    check("tuntematon työkalu -32602", st == 200 and r["error"]["code"] == -32602, (st, r))
    st, r = post(rpc("resources/list"), tun, h)
    check("tuntematon metodi -32601", st == 200 and r["error"]["code"] == -32601, (st, r))
    st, r = post(b"{ei json", tun)
    check("rikkinäinen JSON 400", st == 400 and r["error"]["code"] == -32700, (st, r))
    st, r = post([rpc("ping")], tun)
    check("erä hylätään 400", st == 400, (st, r))

    print("V5. Uusi protokolla 2026-07-28")
    b, h = uusi("server/discover")
    st, r = post(b, tun, h)
    check("server/discover", st == 200 and UUSI in r["result"]["supportedVersions"] and r["result"]["resultType"] == "complete", (st, r))
    b, h = uusi("tools/list")
    st, r = post(b, tun, h)
    check("tools/list: resultType, ttlMs, cacheScope", st == 200 and r["result"]["resultType"] == "complete" and r["result"]["ttlMs"] > 0 and r["result"]["cacheScope"] == "private", (st, r))
    b, h = uusi("tools/call", {"name": "get_status", "arguments": {}})
    st, r = post(b, tun, h)
    check("tools/call", st == 200 and r["result"]["isError"] is False and r["result"]["_meta"][M + "serverInfo"]["name"] == "deplex", (st, r))
    b, h = uusi("tools/call", {"name": "get_status"}, Mcp_Name="get_log")
    st, r = post(b, tun, h)
    check("Mcp-Name ei täsmää: -32020", st == 400 and r["error"]["code"] == -32020, (st, r))
    b, h = uusi("tools/list")
    del h["Mcp-Method"]
    st, r = post(b, tun, h)
    check("Mcp-Method puuttuu: -32020", st == 400 and r["error"]["code"] == -32020, (st, r))
    b, h = uusi("tools/list")
    b["params"]["_meta"][M + "protocolVersion"] = h["MCP-Protocol-Version"] = "2099-01-01"
    st, r = post(b, tun, h)
    check("tuntematon versio: -32022 ja tuetut", st == 400 and r["error"]["code"] == -32022 and UUSI in r["error"]["data"]["supported"], (st, r))
    b, h = uusi("prompts/list")
    st, r = post(b, tun, h)
    check("tuntematon metodi 404", st == 404 and r["error"]["code"] == -32601, (st, r))

    print("V6. Työkalut")

    def kutsu(nimi, arg=None):
        st, r = post(rpc("tools/call", {"name": nimi, "arguments": arg or {}}), tun)
        return st, r.get("result", r)

    _, r = kutsu("get_status")
    s = r["structuredContent"]
    kaikki = json.dumps(s, ensure_ascii=False)
    check("tila: versio, moottori, kirjastot", s["engine"]["ready"] and s["libraries"] and s["counts"]["movies"] is not None, s)
    nimet = [k["name"] for k in a.api("GET", "/api/admin/status")[1]["libraries"]]
    check("tila: ei kirjastojen nimiä eikä käyttäjiä", nimet and not any(f'"{n}"' in kaikki for n in nimet) and "Aino" not in kaikki, (nimet, kaikki))
    jf_ctl("/_test/sessions", {"other_transcode": True})
    _, r = kutsu("get_playback")
    t = json.dumps(r, ensure_ascii=False)
    s = r["structuredContent"]["streams"]
    check("toistot: tapa ja syyt", s and any(x["method"] == "Transcode" for x in s), s)
    check("toistot: ei katsojaa eikä nimikettä", "Toisen elokuva" not in t and "UserName" not in t and "f00d" not in t, t[:300])
    _, r = kutsu("get_tasks")
    check("tehtävät", isinstance(r["structuredContent"]["tasks"], list) and r["structuredContent"]["engineReady"], r)
    _, r = kutsu("get_log", {"limit": 5})
    check("loki: enintään pyydetty määrä", len(r["structuredContent"]["entries"]) <= 5, r)
    _, r = kutsu("search_docs", {"query": "caddy proxy"})
    s = r["structuredContent"]["results"]
    check("ohjehaku löytää", 0 < len(s) <= 4 and any("caddy" in x["text"].lower() for x in s), s)
    _, r = kutsu("search_docs", {"query": "x"})
    check("liian lyhyt haku: isError", r["isError"] is True, r)
    _, r = kutsu("draft_issue", {"kind": "bug", "title": "Audio track is lost after a pause",
                                 "text": "Pause for ten minutes on http://192.168.1.5:8080 and play again. Expected sound. token=abc123def",
                                 "details": "Chrome, DirectStream"})
    s = r["structuredContent"]
    u = urllib.parse.parse_qs(urllib.parse.urlparse(s["url"]).query)
    check("luonnos: GitHub-lomake, ei lähetetty", s["sent"] is False and s["url"].startswith("https://github.com/") and u["template"] == ["bug.yml"], s)
    check("luonnos: osoitteet ja tunnisteet peitetty, avustajarivi", "192.168" not in s["url"] and "abc123def" not in s["url"] and "Written with an AI assistant" in u["what"][0], u)
    _, r = kutsu("draft_issue", {"kind": "muu", "title": "Otsikko tässä", "text": "Tämä on riittävän pitkä teksti."})
    check("luonnos: väärä laji isError", r["isError"] is True, r)
    check("tietokanta ennallaan: ei ilmoituksia", psql("select count(*) from bug_report") == "0")

    print("V7. Rajoitin ja vanheneminen")
    st, t, _ = a.api("POST", "/api/admin/avustaja/tunnisteet", {"name": "Raja"}, csrf=csrf)
    raja = t["token"]
    tilat = [post(rpc("ping"), raja)[0] for _ in range(61)]
    check("61. kutsu minuutissa 429", tilat[:60] == [200] * 60 and tilat[60] == 429, tilat[-3:])
    st, _ = post(rpc("ping"), tun)
    check("toisen tunnisteen kutsut kulkevat", st == 200, st)
    psql("update avustaja_tunniste set vanhenee = now() - interval '1 minute' where nimi = 'Raja'")
    st, _ = post(rpc("ping"), raja)
    check("vanhentunut 401", st == 401, st)

    print("V8. Mitätöinti ja sammutus")
    st, t, _ = a.api("GET", "/api/admin/avustaja")
    oma = next(x for x in t["tokens"] if x["name"] == "Testityökalu")
    check("käyttö näkyy", oma["lastUsed"] and oma["calls"] > 5, oma)
    st, t, _ = a.api("DELETE", f"/api/admin/avustaja/tunnisteet/{oma['id']}", csrf=csrf)
    check("poistettu", st == 200 and len(t["tokens"]) == 1, (st, t))
    st, _ = post(rpc("ping"), tun)
    check("poistettu tunniste 401", st == 401, st)
    st, t, _ = a.api("PUT", "/api/admin/avustaja", {"enabled": False}, csrf=csrf)
    check("sammutus poistaa tunnisteet", st == 200 and t["tokens"] == [] and psql("select count(*) from avustaja_tunniste") == "0", (st, t))
    st, _ = post(rpc("ping"), tun)
    check("/mcp taas 404", st == 404, st)

    oidc_ctl("/_test/user", {"user": {"sub": "testi-sub-eino", "name": "Eino", "email": "eino@example.test", "groups": ["role-user"]}, "reset_sso": True})
    b = Browser()
    b.login()
    st, _, _ = b.api("GET", "/api/admin/avustaja")
    check("tavallinen käyttäjä ei näe", st == 403, st)

    print()
    if FAILS:
        print(f"{len(FAILS)} EPÄONNISTUI: {FAILS}")
        sys.exit(1)
    print("avustaja_testi: kaikki läpi")


if __name__ == "__main__":
    main()
