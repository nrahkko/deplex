#!/usr/bin/env python3
"""B15 (beta.43.6, 7.11.2026): profiilin vaihto kesken Jellyfin-pyynnön ei saa jättää istuntoon toisen profiilin tunnistetta.

Ennen: pääprofiilin hidas pyyntö sai 401:n (vaihto mitätöi tunnisteen) → ydin haki uuden tunnisteen *pääprofiilin*
nimissä istuntoon, jonka aktiivinen profiili oli jo lapsi → lapsen jokainen kirjastopyyntö 403 → 502 (pysyvästi).

  K1. Hidas pyyntö (pääprofiili) + vaihto lapseen kesken: hidas pyyntö 409 profile_changed (ei 200 eikä 502)
  K2. Lapsen pyynnöt heti perään: 200 ja lapsen kirjastot, viisi kertaa peräkkäin; Jellyfin näkee lapsen käyttäjän
  K3. Rinnakkaiset pyynnöt tyhjällä tunnisteella samaan istuntoon: yksi kirjautuminen Jellyfiniin (lukko + tarkistus)
  K4. Laitetunniste on profiilikohtainen (media-<istunto>-<profiili>)
Ajetaan puhtaalla kannalla testipinoa vasten: python3 tools/testi/b15_testi.py
"""
import os
import sys
import threading
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import FAILS, JF, check, jf_log, request, ydin_log_count  # noqa: E402
from omat_testi import login  # noqa: E402


def jf_ctl(path, body):
    st, _, _ = request(JF, "POST", path, {"Content-Type": "application/json"}, body)
    return st


def main():
    # Kirjastot ovat olemassa vasta, kun ydin on saanut Jellyfinin valmiiksi (sama odotus kuin muissa testeissä;
    # ilman sitä testi epäonnistui kuormitetussa koko sarjan ajossa 5.12.2026).
    end = time.time() + 30
    while ydin_log_count("Jellyfin valmiina") < 1 and time.time() < end:
        time.sleep(0.3)
    print("K1. Hidas pyyntö ja profiilin vaihto kesken")
    b, me = login("testi-sub-b15", "B15 Testi", ["role-admin"])
    csrf = me["csrf"]
    import time
    for _ in range(30):  # profiilin kirjasto-oikeudet voivat valmistua hetken kirjautumisen jälkeen
        st, libs, _ = b.api("GET", "/api/libraries")
        if st == 200 and any(l["name"] == "Elokuvat" for l in libs["libraries"]):
            break
        time.sleep(0.5)
    check("pääprofiili näkee Elokuvat-kirjaston", st == 200 and any(l["name"] == "Elokuvat" for l in libs["libraries"]), (st, libs))
    nimet = {l["name"]: l["id"] for l in libs["libraries"]}
    st, child, _ = b.api("POST", "/api/profiles", {"name": "Lapsi B15", "kind": "child", "maxRating": "7",
                                                   "allowedLibraries": [nimet["Elokuvat"]], "avatarColor": "#4caf50"}, csrf=csrf)
    check("lapsiprofiili luotu", st == 200, (st, child))

    jf_ctl("/_test/hidas", {"path": "/UserViews", "s": 1.5, "kertaa": 1})
    tulos = {}

    def hidas():
        tulos["st"], tulos["js"], _ = b.api("GET", "/api/libraries")

    t = threading.Thread(target=hidas)
    t.start()
    time.sleep(0.4)
    st, me2, _ = b.api("POST", "/api/session/profile", {"profileId": child["id"]}, csrf=csrf)
    check("vaihto lapseen", st == 200 and me2["profile"]["kind"] == "child", st)
    t.join(10)
    check("hidas pääprofiilin pyyntö: 409 profile_changed (ei 200 eikä 502)",
          tulos.get("st") == 409 and (tulos.get("js") or {}).get("error") == "profile_changed", (tulos.get("st"), tulos.get("js")))
    jf_ctl("/_test/hidas", {})

    print("K2. Lapsen pyynnöt vaihdon jälkeen")
    vastaukset = [b.api("GET", "/api/libraries") for _ in range(5)]
    check("lapsi: 5 × 200 ja vain sallittu kirjasto", all(st == 200 and [l["name"] for l in js["libraries"]] == ["Elokuvat"] for st, js, _ in vastaukset),
          [(st, js) for st, js, _ in vastaukset][:2])
    lapsi_jf = "p-" + child["id"].replace("-", "")[:12]
    viimeiset = [r for r in jf_log() if r["p"].lower() == "/userviews"][-5:]
    check("Jellyfin näkee lapsen käyttäjän (ei pääprofiilin)", viimeiset and all(r.get("user") == lapsi_jf for r in viimeiset),
          [(r.get("user"), r.get("device")) for r in viimeiset])
    st, home, _ = b.api("GET", "/api/home")
    check("lapsen etusivu 200 (ennen 502)", st == 200, st)

    print("K3. Rinnakkaiset pyynnöt tyhjällä tunnisteella")
    b2, me2 = login("testi-sub-b15b", "B15 Toinen", ["role-user"])
    ennen = len([r for r in jf_log() if r["p"].lower() == "/users/authenticatebyname"])
    jf_ctl("/_test/revoke-all", {})
    tulokset = []

    def hae():
        tulokset.append(b2.api("GET", "/api/libraries")[0])

    saikeet = [threading.Thread(target=hae) for _ in range(6)]
    for s in saikeet:
        s.start()
    for s in saikeet:
        s.join(10)
    jalkeen = len([r for r in jf_log() if r["p"].lower() == "/users/authenticatebyname"])
    check("6 rinnakkaista pyyntöä: kaikki 200", tulokset.count(200) == 6, tulokset)
    check("tunniste haettiin kerran (lukko), ei kuutta kertaa", jalkeen - ennen == 1, jalkeen - ennen)

    print("K4. Laitetunniste")
    laitteet = {r.get("device") for r in jf_log()[-20:] if r["p"].lower() == "/userviews"}
    check("laitetunniste on profiilikohtainen media-<istunto>-<profiili>",
          laitteet and all(d and d.startswith("media-") and len(d.split("-")) == 3 and len(d.split("-")[2]) == 8 for d in laitteet), laitteet)

    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: " + "; ".join(FAILS))
        sys.exit(1)
    print("B15: profiilin vaihto kesken pyynnön toimii.")


if __name__ == "__main__":
    main()
