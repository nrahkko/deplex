#!/usr/bin/env python3
"""Tekoäly, osa B (0.39.0): kielimalli (lisätieto, vinkit) testi-mallipalvelimella (mock_ai.py, portti 9990).

  K1. Ei asetettu: me.aiChat.available = false, lisätieto ja vinkit 403, mallille ei lähde mitään
  K2. Ylläpito asettaa oman verkon mallin + avaimen: paikallinen, avain ei palaa vastauksessa, salattuna kannassa
  K3. Kokeilu: malli vastaa, Authorization-otsake mukana
  K4. Lisätieto: vastaus, mallille nimikkeen tiedot ja kysymys mutta ei profiilin/tilin nimeä; liian pitkä kysymys 400
  K5. Vinkit: vain kirjaston ehdokkaat (keksitty k999 hylätään), perustelut mukana, enintään 5
  K6. Profiilin oma valinta pois → 403 tältä profiililta; takaisin päälle
  K7. Lapsiprofiili: oletuksena ei käytössä; ylläpidon salliessa vinkit vain ikärajan sallimista
  K8. Mallipalvelin virheessä: vastaus {error}, ei 500; lokissa ei kysymyksen tekstiä
  K9. Pilvi: http:// pilveen hylätään; https-pilvi ilman ylläpidon vahvistusta ei käytössä; vahvistettuna profiili
      tarvitsee oman hyväksynnän (409), hyväksyntä ja peruminen; osoitteen vaihto vaatii uuden vahvistuksen
  K10. Tavallinen tili ja lapsi eivät voi muuttaa asetuksia; poisto poistaa asetukset, avaimen ja hyväksynnät
  K11. Rajoitin: 31. pyyntö kymmenessä minuutissa 429
  K12. Ajattelevat mallit: <think>-lohko pois, OpenAI:n o-mallit (max_completion_tokens) (0.40.2)
Ajetaan puhtaaseen tietokantaan: sh tools/testi/kaynnista.sh && python3 tools/testi/kielimalli_testi.py
"""
import json
import os
import subprocess
import sys
import urllib.request

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import FAILS, Browser, check, oidc_ctl, ydin_log_count  # noqa: E402

AI = "http://127.0.0.1:9990"
LOKI = os.environ.get("LOKI", "/tmp/media-testi")


def ai(path):
    with urllib.request.urlopen(AI + path, timeout=5) as r:
        return json.load(r)


def psql(sql):
    return subprocess.run(["su", "postgres", "-c", f"psql -tA -d media -c \"{sql}\""], capture_output=True, text=True).stdout.strip()


def ydin_loki():
    try:
        with open(os.path.join(LOKI, "ydin.log"), errors="replace") as f:
            return f.read()
    except OSError:
        return ""


def main():
    import time
    end = time.time() + 30
    while ydin_log_count("Jellyfin valmiina") < 1 and time.time() < end:
        time.sleep(0.3)
    oidc_ctl("/_test/user", {"user": {"sub": "testi-sub-aino", "name": "Aino Testi", "email": "aino@example.test",
                                      "groups": ["role-admin"]}, "reset_sso": True})
    a = Browser()
    a.login()
    st, me, _ = a.api("GET", "/api/me")
    csrf, owner = me["csrf"], me["ownerId"]
    st, me, _ = a.api("POST", "/api/session/profile", {"profileId": owner}, csrf=csrf)
    st, js, _ = a.api("GET", "/api/search?q=revon")
    item = next(i for i in js["items"] if i["name"] == "Revontulten yö")
    kutsuja = ai("/_test/tila")["chatKutsuja"]

    print("K1. Ei asetettu")
    check("me.aiChat ei käytettävissä", me.get("aiChat") == {"available": False}, me.get("aiChat"))
    st, _, _ = a.api("POST", "/api/tekoaly/lisatieto", {"itemId": item["id"]}, csrf=csrf)
    check("lisätieto 403", st == 403, st)
    st, _, _ = a.api("POST", "/api/tekoaly/vinkit", {}, csrf=csrf)
    check("vinkit 403", st == 403, st)
    st, t, _ = a.api("GET", "/api/admin/kielimalli")
    check("ylläpito: ei asetettu", st == 200 and t["configured"] is False and t["enabled"] is False, t)
    check("mallille ei lähtenyt mitään", ai("/_test/tila")["chatKutsuja"] == kutsuja)

    print("K2. Oman verkon malli")
    st, t, _ = a.api("PUT", "/api/admin/kielimalli", {"url": AI, "model": "testimalli", "key": "salainen-testiavain-123"}, csrf=csrf)
    check("tallennettu: paikallinen ja käytössä", st == 200 and t["enabled"] and not t["cloud"] and t["hasKey"] and t["host"] == "127.0.0.1", (st, t))
    check("avain ei palaa vastauksessa", "salainen-testiavain" not in json.dumps(t))
    check("avain kannassa salattuna", "salainen-testiavain" not in psql("select encode(salattu,'escape') || arvo::text from jarjestelma_asetus where ryhma='kielimalli'"))
    st, me, _ = a.api("GET", "/api/me")
    c = me["aiChat"]
    check("me.aiChat: käytettävissä, lisätieto ja vinkit, ei pilveä", c["available"] and c["info"] and c["tips"] and not c["cloud"] and c["consent"], c)

    print("K3. Kokeilu")
    st, r, _ = a.api("POST", "/api/admin/kielimalli/testi", {}, csrf=csrf)
    check("malli vastaa", st == 200 and r["ok"] and r["reply"] == "ok", r)
    check("avain lähetetty otsakkeessa", ai("/_test/chat")["auth"] is True)

    print("K4. Lisätieto")
    st, r, _ = a.api("POST", "/api/tekoaly/lisatieto", {"itemId": item["id"], "kieli": "fi"}, csrf=csrf)
    check("vastaus", st == 200 and r.get("answer", "").startswith("Testivastaus: Revontulten yö"), (st, r))
    viesti = json.dumps(ai("/_test/chat")["messages"], ensure_ascii=False)
    check("mallille kuvaus ja suomenkielinen ohje", "Revontulten yö" in viesti and "Finnish" in viesti and "plot twists" in viesti, viesti[:300])
    check("mallille ei profiilin, tilin tai sähköpostin nimeä", "Aino" not in viesti and "example.test" not in viesti, viesti[:300])
    st, r, _ = a.api("POST", "/api/tekoaly/lisatieto", {"itemId": item["id"], "kysymys": "Missä tämä on kuvattu?", "kieli": "en"}, csrf=csrf)
    viesti = json.dumps(ai("/_test/chat")["messages"], ensure_ascii=False)
    check("oma kysymys mukana", st == 200 and "Missä tämä on kuvattu?" in viesti and "in English" in viesti, viesti[-200:])
    st, _, _ = a.api("POST", "/api/tekoaly/lisatieto", {"itemId": item["id"], "kysymys": "x" * 501}, csrf=csrf)
    check("liian pitkä kysymys 400", st == 400, st)
    st, _, _ = a.api("POST", "/api/tekoaly/lisatieto", {"itemId": "0" * 32}, csrf=csrf)
    check("tuntematon nimike 404", st == 404, st)

    print("K5. Vinkit")
    st, r, _ = a.api("POST", "/api/tekoaly/vinkit", {"toive": "jotain jännittävää", "kieli": "fi"}, csrf=csrf)
    check("kaksi vinkkiä perusteluineen (keksitty k999 hylätty)", st == 200 and len(r["items"]) == 2
          and [i["reason"] for i in r["items"]] == ["Testiperuste yksi", "Testiperuste kaksi"], (st, r))
    check("vinkit ovat kirjaston nimikkeitä (id, nimi, tyyppi)", all(i.get("id") and i.get("name") and i.get("type") in ("movie", "series") for i in r["items"]), r["items"])
    viesti = json.dumps(ai("/_test/chat")["messages"], ensure_ascii=False)
    check("toive ja ehdokkaat mallille", "jotain jännittävää" in viesti and "k1 |" in viesti, viesti[:300])

    print("K6. Profiilin oma valinta")
    st, _, _ = a.api("PUT", "/api/me/kielimalli", {"lisatieto": False}, csrf=csrf)
    st2, me, _ = a.api("GET", "/api/me")
    check("lisätieto pois itseltä", st == 204 and me["aiChat"]["info"] is False and me["aiChat"]["tips"] is True and me["aiChat"]["serverInfo"], me["aiChat"])
    st, _, _ = a.api("POST", "/api/tekoaly/lisatieto", {"itemId": item["id"]}, csrf=csrf)
    check("lisätieto 403 tältä profiililta", st == 403, st)
    a.api("PUT", "/api/me/kielimalli", {"lisatieto": True}, csrf=csrf)
    st, r, _ = a.api("POST", "/api/tekoaly/lisatieto", {"itemId": item["id"]}, csrf=csrf)
    check("takaisin päälle", st == 200 and r.get("answer"), (st, r))

    print("K7. Lapsiprofiili")
    st, libs, _ = a.api("GET", "/api/libraries")
    lib = {l["name"]: l["id"] for l in libs["libraries"]}
    st, child, _ = a.api("POST", "/api/profiles", {"name": "Lapsi", "kind": "child", "maxRating": "7",
                                                   "allowedLibraries": [lib["Elokuvat"]]}, csrf=csrf)
    st, cme, _ = a.api("POST", "/api/session/profile", {"profileId": child["id"]}, csrf=csrf)
    check("lapsi: ei käytössä oletuksena", cme.get("aiChat") == {"available": False}, cme.get("aiChat"))
    st, _, _ = a.api("POST", "/api/tekoaly/vinkit", {}, csrf=csrf)
    check("lapsi: vinkit 403", st == 403, st)
    st, _, _ = a.api("PUT", "/api/admin/kielimalli", {"children": True}, csrf=csrf)
    check("lapsiprofiili ei voi muuttaa asetuksia", st == 403, st)
    a.api("POST", "/api/session/profile", {"profileId": owner}, csrf=csrf)
    st, t, _ = a.api("PUT", "/api/admin/kielimalli", {"children": True}, csrf=csrf)
    check("ylläpito sallii lapsille", st == 200 and t["children"], t)
    a.api("POST", "/api/session/profile", {"profileId": child["id"]}, csrf=csrf)
    for _ in range(3):
        st, r, _ = a.api("POST", "/api/tekoaly/vinkit", {"kieli": "fi"}, csrf=csrf)
        viesti = json.dumps(ai("/_test/chat")["messages"], ensure_ascii=False)
        check("lapsi: ehdokkaissa ei K-18-elokuvaa eikä kiellettyä kirjastoa",
              st == 200 and "Aikuisten elokuva" not in viesti and "Tunturin tarinat" not in viesti, viesti[:400])
    a.api("POST", "/api/session/profile", {"profileId": owner}, csrf=csrf)
    a.api("PUT", "/api/admin/kielimalli", {"children": False}, csrf=csrf)

    print("K8. Mallipalvelimen virhe")
    ai("/_test/chat-virhe?koodi=401")
    st, r, _ = a.api("POST", "/api/tekoaly/lisatieto", {"itemId": item["id"], "kysymys": "Salainen kysymys 4711"}, csrf=csrf)
    check("virhekoodi kerrotaan, ei 500", st == 200 and r.get("error") == "key" and r.get("httpStatus") == 401, (st, r))
    st, r, _ = a.api("POST", "/api/admin/kielimalli/testi", {}, csrf=csrf)
    check("kokeilu kertoo virhekoodin", st == 200 and r["ok"] is False and r.get("error") == "key", r)
    ai("/_test/chat-ok")
    check("lokissa ei kysymyksen tekstiä", "Salainen kysymys 4711" not in ydin_loki())

    print("K9. Pilvi")
    st, _, _ = a.api("PUT", "/api/admin/kielimalli", {"url": "http://api.example.com/v1"}, csrf=csrf)
    check("salaamaton http pilveen hylätään", st == 400, st)
    st, t, _ = a.api("PUT", "/api/admin/kielimalli", {"url": "https://api.example.com/v1", "model": "gpt-x"}, csrf=csrf)
    check("pilvi ilman vahvistusta: ei käytössä", st == 200 and t["cloud"] and not t["enabled"] and not t["cloudConfirmed"], t)
    st, me, _ = a.api("GET", "/api/me")
    check("profiilille ei käytettävissä", me["aiChat"] == {"available": False}, me["aiChat"])
    st, t, _ = a.api("PUT", "/api/admin/kielimalli", {"confirmCloud": True}, csrf=csrf)
    check("ylläpito vahvistaa pilven", st == 200 and t["enabled"] and t["cloudConfirmed"] and t["profilesConsented"] == 0, t)
    st, me, _ = a.api("GET", "/api/me")
    c = me["aiChat"]
    check("profiili näkee pilven ja isännän, hyväksyntä puuttuu", c["available"] and c["cloud"] and c["host"] == "api.example.com" and c["consent"] is False, c)
    kutsuja = ai("/_test/tila")["chatKutsuja"]
    st, _, _ = a.api("POST", "/api/tekoaly/lisatieto", {"itemId": item["id"]}, csrf=csrf)
    check("ilman profiilin hyväksyntää 409", st == 409, st)
    st, _, _ = a.api("POST", "/api/tekoaly/vinkit", {}, csrf=csrf)
    check("vinkit 409", st == 409, st)
    st, _, _ = a.api("PUT", "/api/me/kielimalli", {"pilviHyvaksytty": True}, csrf=csrf)
    st2, me, _ = a.api("GET", "/api/me")
    check("profiili hyväksyy", st == 204 and me["aiChat"]["consent"] is True, me["aiChat"])
    st, t, _ = a.api("GET", "/api/admin/kielimalli")
    check("ylläpito näkee hyväksyneiden määrän", t["profilesConsented"] == 1, t)
    check("hyväksyntä kirjataan tapahtumalokiin", psql("select count(*) from audit_log where event='kielimalli_pilvi_hyvaksynta'") == "1")
    st, _, _ = a.api("PUT", "/api/me/kielimalli", {"pilviHyvaksytty": False}, csrf=csrf)
    st2, me, _ = a.api("GET", "/api/me")
    check("hyväksynnän peruminen", st == 204 and me["aiChat"]["consent"] is False, me["aiChat"])
    a.api("PUT", "/api/me/kielimalli", {"pilviHyvaksytty": True}, csrf=csrf)
    st, t, _ = a.api("PUT", "/api/admin/kielimalli", {"url": "https://toinen.example.org/v1"}, csrf=csrf)
    check("osoitteen vaihto: vahvistus nollautuu", st == 200 and not t["enabled"] and not t["cloudConfirmed"], t)
    a.api("PUT", "/api/admin/kielimalli", {"confirmCloud": True}, csrf=csrf)
    st, me, _ = a.api("GET", "/api/me")
    check("uusi palvelu vaatii profiilin uuden hyväksynnän", me["aiChat"]["consent"] is False, me["aiChat"])
    check("pilven kanssa ei kutsuttu testimallia", ai("/_test/tila")["chatKutsuja"] == kutsuja)

    print("K10. Oikeudet ja poisto")
    oidc_ctl("/_test/user", {"user": {"sub": "testi-sub-vieras", "name": "Vieras", "email": "vieras@example.test",
                                      "groups": ["role-user"]}, "reset_sso": True})
    g = Browser()
    g.login()
    st, gme, _ = g.api("GET", "/api/me")
    g.api("POST", "/api/session/profile", {"profileId": gme["ownerId"]}, csrf=gme["csrf"])
    st, _, _ = g.api("PUT", "/api/admin/kielimalli", {"url": AI}, csrf=gme["csrf"])
    check("tavallinen tili ei voi muuttaa", st == 403, st)
    st, _, _ = g.api("GET", "/api/admin/kielimalli")
    check("tavallinen tili ei näe asetuksia", st == 403, st)
    st, _, _ = g.api("DELETE", "/api/admin/kielimalli", csrf=gme["csrf"])
    check("tavallinen tili ei voi poistaa", st == 403, st)
    a.api("PUT", "/api/admin/kielimalli", {"url": AI, "key": "toinen-avain"}, csrf=csrf)
    a.api("PUT", "/api/me/kielimalli", {"vinkit": False}, csrf=csrf)
    st, _, _ = a.api("DELETE", "/api/admin/kielimalli", csrf=csrf)
    check("poisto", st == 204, st)
    check("asetukset ja avain poistettu kannasta", psql("select count(*) from jarjestelma_asetus where ryhma='kielimalli'") == "0")
    check("profiilien valinnat ja hyväksynnät poistettu",
          psql("select count(*) from profile_tekoaly where kielimalli_lisatieto is not null or kielimalli_vinkit is not null or kielimalli_pilvi is not null") == "0")
    st, me, _ = a.api("GET", "/api/me")
    check("poiston jälkeen ei käytettävissä", me["aiChat"] == {"available": False}, me["aiChat"])
    st, t, _ = a.api("GET", "/api/admin/kielimalli")
    check("ylläpito: ei asetettu", t["configured"] is False and t["hasKey"] is False, t)

    print("K12. Ajattelevat mallit (0.40.2)")
    a.api("PUT", "/api/admin/kielimalli", {"url": AI, "model": "ajattelija"}, csrf=csrf)
    st, r, _ = a.api("POST", "/api/admin/kielimalli/testi", {}, csrf=csrf)
    check("kokeilu: ajattelu poistettu vastauksesta", st == 200 and r["ok"] and r["reply"] == "ok", r)
    st, r, _ = a.api("POST", "/api/tekoaly/lisatieto", {"itemId": item["id"], "kieli": "fi"}, csrf=csrf)
    check("lisätieto ilman <think>-lohkoa", st == 200 and r.get("answer", "").startswith("Testivastaus:") and "think" not in r.get("answer", ""), (st, r))
    a.api("PUT", "/api/admin/kielimalli", {"url": AI, "model": "o-malli"}, csrf=csrf)
    st, r, _ = a.api("POST", "/api/admin/kielimalli/testi", {}, csrf=csrf)
    kentat = ai("/_test/chat")["kentat"]
    check("o-malli: uusi yritys max_completion_tokensilla ilman lämpötilaa", st == 200 and r["ok"] and "max_completion_tokens" in kentat and "temperature" not in kentat and "max_tokens" not in kentat, (r, kentat))
    a.api("PUT", "/api/admin/kielimalli", {"url": AI, "model": "testimalli"}, csrf=csrf)

    print("K11. Rajoitin")
    a.api("PUT", "/api/admin/kielimalli", {"url": AI}, csrf=csrf)
    tilat = [a.api("POST", "/api/tekoaly/lisatieto", {"itemId": item["id"]}, csrf=csrf)[0] for _ in range(32)]
    check("raja 30 pyyntöä / 10 min (aiemmat mukaan lukien) → 429", 429 in tilat and tilat.count(429) >= 2 and tilat[0] == 200, tilat)
    a.api("DELETE", "/api/admin/kielimalli", csrf=csrf)

    print()
    if FAILS:
        print(f"EPÄONNISTUI: {len(FAILS)}")
        for f in FAILS:
            print("  -", f)
        sys.exit(1)
    print("KAIKKI OK")


if __name__ == "__main__":
    main()
