#!/usr/bin/env python3
"""Tekoäly, osa A (0.38.0): merkityshaku testi-mallipalvelimella (mock_ai.py, portti 9990).

  T1. /api/me: asennettu, haku käytössä; ylläpidon tila: paikallinen malli, komennot poistoon
  T2. Hakemisto rakentuu taustalla (elokuvat ja sarjat), mallille ei lähetetä profiilin tietoja
  T3. Merkityshaku löytää kuvauksen perusteella; liian lyhyt haku ei kutsu mallia
  T4. Lapsiprofiili: osumat rajautuvat ikärajan ja kirjastojen mukaan (K-18 ei näy)
  T5. Profiilin oma valinta pois → haku pois tältä profiililta, muut ennallaan
  T6. Ylläpito: haku pois koko palvelimelta ja takaisin; lapsiprofiili ja tavallinen tili eivät voi muuttaa
  T7. Mallipalvelin alhaalla: haku palauttaa tyhjän (ei virhettä)
  T8. Tekoäly poistettu (ydin ilman DEPLEX_AI_URL:ää): hakemisto tyhjennetty kannasta, me.ai.installed = false,
      haku pois, ylläpito näyttää lisäyskomennot
Ajetaan puhtaaseen tietokantaan: TESTI_AI=1 sh tools/testi/kaynnista.sh && python3 tools/testi/tekoaly_testi.py
"""
import json
import os
import subprocess
import sys
import time
import urllib.request

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import FAILS, Browser, check, oidc_ctl, ydin_log_count  # noqa: E402

AI = "http://127.0.0.1:9990"


def ai(path):
    with urllib.request.urlopen(AI + path, timeout=5) as r:
        return json.load(r)


def odota(ehto, s=20.0):
    end = time.time() + s
    while time.time() < end:
        v = ehto()
        if v:
            return v
        time.sleep(0.3)
    return None


def psql(sql):
    return subprocess.run(["su", "postgres", "-c", f"psql -tA -d media -c \"{sql}\""], capture_output=True, text=True).stdout.strip()


def nimet(js):
    return [i["name"] for i in js.get("items", [])]


def main():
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

    print("T1. Asennettu")
    check("me.ai: asennettu, haku päällä", me.get("ai") == {"installed": True, "profileOn": True, "search": True}, me.get("ai"))
    st, t, _ = a.api("GET", "/api/admin/tekoaly")
    check("ylläpito: paikallinen, malli, poistokomento sh ensin", st == 200 and t["installed"] and t["local"] and t["model"] == "bge-m3"
          and t["remove"][0]["method"] == "sh" and "--ai off" in t["remove"][0]["command"], (st, t))

    malli = os.path.join(os.environ.get("LOKI", "/tmp/media-testi"), "ai-malli", "VIRHE")
    with open(malli, "w") as f:
        f.write("download failed: wget: bad address 'huggingface.co'\n")
    st, t, _ = a.api("GET", "/api/admin/tekoaly")
    check("mallin latausvirhe näkyy ylläpidolle, uusintakomento", "bad address" in (t.get("modelError") or "") and "--ai on" in t["retry"][0]["command"], t.get("modelError"))
    os.remove(malli)
    st, t, _ = a.api("GET", "/api/admin/tekoaly")
    check("ilman virhettä: modelError null", t.get("modelError") is None, t.get("modelError"))

    print("T2. Hakemisto")
    t = odota(lambda: (lambda x: x if x["index"]["done"] >= 5 and not x["index"]["running"] else None)(a.api("GET", "/api/admin/tekoaly")[1]))
    check("hakemisto valmis (elokuvat ja sarjat)", t is not None, a.api("GET", "/api/admin/tekoaly")[1])
    maara = int(psql("select count(*) from ai_upotus") or 0)
    check("upotukset kannassa", maara >= 5, maara)
    tekstit = " ".join(ai("/_test/tila")["tekstit"])
    check("mallille ei lähde profiilin tai tilin tietoja", "Aino" not in tekstit and "aino@example" not in tekstit, tekstit[:200])
    kutsut = ai("/_test/tila")["kutsuja"]
    a.api("POST", "/api/admin/tekoaly/rakenna", {}, csrf=csrf)
    time.sleep(2)
    check("muuttumattomia kohteita ei upoteta uudelleen", ai("/_test/tila")["kutsuja"] == kutsut, (kutsut, ai("/_test/tila")["kutsuja"]))

    print("T3. Haku")
    st, js, _ = a.api("GET", "/api/haku/merkitys?q=revontulet%20lapissa")
    check("revontulet → Revontulten yö", st == 200 and js["enabled"] and "Revontulten yö" in nimet(js), (st, js))
    check("osumilla pisteet ja kuvat", all("score" in i and "images" in i for i in js["items"]), js["items"][:1])
    st, js, _ = a.api("GET", "/api/haku/merkitys?q=aikuisten%20elokuva")
    check("ylläpitäjä löytää K-18-elokuvan", "Aikuisten elokuva" in nimet(js), nimet(js))
    kutsut = ai("/_test/tila")["kutsuja"]
    st, js, _ = a.api("GET", "/api/haku/merkitys?q=ab")
    check("alle 3 merkkiä: ei mallikutsua", st == 200 and js["items"] == [] and ai("/_test/tila")["kutsuja"] == kutsut, js)
    st, _, _ = a.api("GET", "/api/haku/merkitys?q=" + "x" * 201)
    check("liian pitkä haku 400", st == 400, st)

    print("T4. Lapsiprofiili")
    st, libs, _ = a.api("GET", "/api/libraries")
    lib = {l["name"]: l["id"] for l in libs["libraries"]}
    st, child, _ = a.api("POST", "/api/profiles", {"name": "Lapsi", "kind": "child", "maxRating": "7",
                                                   "allowedLibraries": [lib["Elokuvat"], lib["Musiikki"]]}, csrf=csrf)
    st, cme, _ = a.api("POST", "/api/session/profile", {"profileId": child["id"]}, csrf=csrf)
    check("lapsi: haku käytössä", cme.get("ai", {}).get("search") is True, cme.get("ai"))
    st, js, _ = a.api("GET", "/api/haku/merkitys?q=aikuisten%20elokuva")
    check("lapsi ei saa K-18-osumaa", st == 200 and "Aikuisten elokuva" not in nimet(js), nimet(js))
    st, js, _ = a.api("GET", "/api/haku/merkitys?q=tunturin%20tarinat")
    check("lapsi ei saa sarjoja kirjastosta, jota ei ole sallittu", "Tunturin tarinat" not in nimet(js), nimet(js))
    st, js, _ = a.api("GET", "/api/haku/merkitys?q=revontulet")
    check("lapsi löytää K-7-elokuvan", "Revontulten yö" in nimet(js), nimet(js))
    st, _, _ = a.api("PUT", "/api/admin/tekoaly", {"haku": False}, csrf=csrf)
    check("lapsiprofiili ei voi muuttaa palvelimen asetusta", st == 403, st)

    print("T5. Profiilin valinta")
    st, _, _ = a.api("PUT", "/api/me/tekoaly", {"kaytossa": False}, csrf=csrf)
    check("lapsi kytkee tekoälyn pois itseltään", st == 204, st)
    st, js, _ = a.api("GET", "/api/haku/merkitys?q=revontulet")
    check("haku pois tältä profiililta", js == {"enabled": False, "items": []}, js)
    st, cme, _ = a.api("GET", "/api/me")
    check("me.ai: profileOn false, search false", cme["ai"] == {"installed": True, "profileOn": False, "search": False}, cme["ai"])
    a.api("POST", "/api/session/profile", {"profileId": owner}, csrf=csrf)
    st, js, _ = a.api("GET", "/api/haku/merkitys?q=revontulet")
    check("pääprofiililla haku yhä päällä", js["enabled"] and "Revontulten yö" in nimet(js), js)
    st, t, _ = a.api("GET", "/api/admin/tekoaly")
    check("ylläpito näkee: 1 profiili poissa", t["profilesOff"] == 1, t["profilesOff"])

    print("T6. Ylläpito")
    st, _, _ = a.api("PUT", "/api/admin/tekoaly", {"haku": False}, csrf=csrf)
    check("haku pois koko palvelimelta", st == 204, st)
    st, js, _ = a.api("GET", "/api/haku/merkitys?q=revontulet")
    st2, me, _ = a.api("GET", "/api/me")
    check("haku pois kaikilta", js["enabled"] is False and me["ai"]["search"] is False and me["ai"]["installed"] is True, (js, me["ai"]))
    st, _, _ = a.api("PUT", "/api/admin/tekoaly", {"haku": True}, csrf=csrf)
    st, js, _ = a.api("GET", "/api/haku/merkitys?q=revontulet")
    check("haku takaisin", js["enabled"] and "Revontulten yö" in nimet(js), js)
    oidc_ctl("/_test/user", {"user": {"sub": "testi-sub-vieras", "name": "Vieras", "email": "vieras@example.test",
                                      "groups": ["role-user"]}, "reset_sso": True})
    g = Browser()
    g.login()
    st, gme, _ = g.api("GET", "/api/me")
    g.api("POST", "/api/session/profile", {"profileId": gme["ownerId"]}, csrf=gme["csrf"])
    st, _, _ = g.api("PUT", "/api/admin/tekoaly", {"haku": False}, csrf=gme["csrf"])
    check("tavallinen tili ei voi muuttaa", st == 403, st)
    st, _, _ = g.api("GET", "/api/admin/tekoaly")
    check("tavallinen tili ei näe ylläpidon tilaa", st == 403, st)

    print("T7. Mallipalvelin alhaalla")
    ai("/_test/alas")
    st, js, _ = a.api("GET", "/api/haku/merkitys?q=revontulet")
    check("haku palauttaa tyhjän ilman virhettä", st == 200 and js["items"] == [] and js.get("unavailable") is True, (st, js))
    ai("/_test/ylos")

    print("T8. Tekoäly poistettu palvelimelta")
    env = {k: v for k, v in os.environ.items() if k not in ("TESTI_AI", "DEPLEX_AI_URL", "DEPLEX_AI_INDEX_S")}
    subprocess.run(["sh", "tools/testi/kaynnista.sh", "vain-ydin"], env=env, capture_output=True, check=False)
    odota(lambda: ydin_log_count("tekoäly ei ole asennettu") >= 1, 30)
    check("hakemisto tyhjennetty kannasta", psql("select count(*) from ai_upotus") == "0", psql("select count(*) from ai_upotus"))
    st, me, _ = a.api("GET", "/api/me")
    check("me.ai.installed = false", st == 200 and me.get("ai") == {"installed": False}, (st, me.get("ai")))
    st, js, _ = a.api("GET", "/api/haku/merkitys?q=revontulet")
    check("haku pois", js == {"enabled": False, "items": []}, js)
    st, t, _ = a.api("GET", "/api/admin/tekoaly")
    check("ylläpito: lisäyskomento", st == 200 and t["installed"] is False and "--ai on" in t["add"][0]["command"], t)
    st, _, _ = a.api("PUT", "/api/admin/tekoaly", {"haku": True}, csrf=csrf)
    check("asetus ilman tekoälyä: 409", st == 409, st)

    print()
    if FAILS:
        print(f"VIRHEITÄ {len(FAILS)}: " + ", ".join(FAILS))
        sys.exit(1)
    print("Kaikki tarkistukset läpi.")


if __name__ == "__main__":
    main()
