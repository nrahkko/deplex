#!/usr/bin/env python3
"""Kioskitelevision koodin hyväksyntä samasta verkosta ilman Authentik-kirjautumista (beta.57, päätös 10.11.2026 A).

  H1. Selain samasta verkosta, vanha kirjautuminen: kioskikoodi hyväksytään suoraan → vierasistunto
  H2. Selain muualta: kirjautuminen vaaditaan kuten ennen
  H3. Tavallinen pariliitos (ei kioskista) samasta verkosta: kirjautuminen vaaditaan kuten ennen
  H4. Puhelinsovellus: kioskikoodi samasta verkosta käy; tavallinen koodi, muu verkko ja televisio eivät
  H5. Ilman avattua profiilia: kirjautuminen vaaditaan
  H6. Kioski pois ennen hyväksyntää: kirjautuminen vaaditaan
  H7. Audit-loki kertoo tavan
Ajetaan puhtaaseen tietokantaan (aja_testit.sh).
"""
import os
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import FAILS, check, ydin_log_count  # noqa: E402
from etatoisto_testi import HOME_PHONE, HOME_TV, psql, tv  # noqa: E402
from kioski_testi import kirjaudu  # noqa: E402

UA_TV = "MediaTV/0.1.0-beta.46 (Android 9; testi)"
UA_MOB = "MediaMobiili/0.1.0-alpha.5 (Android 14; testi)"
MUU = "203.0.113.77"


def koodi(token=None, ip=HOME_TV):
    st, js = tv("POST", "/api/laite/pariliitos", {"name": "Mökin TV"}, token=token, ip=ip, extra={"User-Agent": UA_TV})
    assert st == 200, (st, js)
    return js


def nouda(js, ip=HOME_TV):
    return tv("POST", "/api/laite/pariliitos/tila", {"poll": js["poll"]}, ip=ip, extra={"User-Agent": UA_TV})


def selain(b, me, method, path, body=None, ip=HOME_PHONE):
    return b.api(method, path, body, csrf=me["csrf"] if method != "GET" else None, extra={"X-Real-Ip": ip})


def vanhenna(account_name):
    """Selaimen Authentik-kirjautuminen tunnin vanhaksi (tuore = alle 10 min)."""
    psql("update session set auth_time = now() - interval '1 hour' where kind = 'selain' and account_id = "
         f"(select id from account where display_name = '{account_name}')")


def mob(method, path, token, body=None, ip=HOME_PHONE):
    return tv(method, path, body, token=token, ip=ip, extra={"User-Agent": UA_MOB})


def main():
    end = time.time() + 30
    while ydin_log_count("Jellyfin valmiina") < 1 and time.time() < end:
        time.sleep(0.3)

    # Mikko liittää television ja kytkee sen kioskiin.
    m, mme = kirjaudu("testi-sub-mikko", "Mikko Testi", ["role-user"])
    k = koodi()
    selain(m, mme, "POST", "/api/laite/hyvaksy", {"code": k["code"], "approve": True})
    st, kt = nouda(k)
    kioski = kt["token"]
    st, js, _ = m.api("POST", f"/api/laitteet/{kt['deviceId']}/kioski", {"paalla": True}, csrf=mme["csrf"])
    check("Mikon televisio kioskissa", st == 200 and js["kioski"] is True, (st, js))

    # Eero: selain ja puhelinsovellus (liitetty tuoreella kirjautumisella, PIN pääprofiilissa).
    j, jme = kirjaudu("testi-sub-jussa", "Eero Testi", ["role-user"])
    j.api("POST", f"/api/profiles/{jme['ownerId']}/pin", {"pin": "2468"}, csrf=jme["csrf"])
    st, pk = tv("POST", "/api/laite/pariliitos", {"name": "Eeron puhelin"}, ip=HOME_PHONE, extra={"User-Agent": UA_MOB})
    selain(j, jme, "POST", "/api/laite/hyvaksy", {"code": pk["code"], "approve": True})
    st, pt = tv("POST", "/api/laite/pariliitos/tila", {"poll": pk["poll"]}, ip=HOME_PHONE, extra={"User-Agent": UA_MOB})
    puhelin = pt["token"]
    st, ps = mob("GET", "/api/profiles", puhelin)
    owner = next(p for p in ps["profiles"] if p.get("kind") == "owner")
    st, _ = mob("POST", "/api/session/profile", puhelin, {"profileId": owner["id"], "pin": "2468"})
    check("puhelimen profiili auki", st == 200, st)
    vanhenna("Eero Testi")

    print("H1. Selain samasta verkosta")
    k = koodi(token=kioski)
    st, js, _ = selain(j, jme, "GET", f"/api/laite/pariliitos/{k['code']}")
    check("haku: kioski, helpotus, authFresh, 120 min", st == 200 and js["kioski"] and js["kioskiHelpotus"] and js["authFresh"]
          and js["vierasIdleMinutes"] == 120, (st, js))
    st, js, _ = selain(j, jme, "POST", "/api/laite/hyvaksy", {"code": k["code"], "approve": True})
    check("hyväksyntä ilman kirjautumista", st == 200, (st, js))
    st, g = nouda(k)
    check("televisiolle vierasistunto", st == 200 and g.get("vieras") is True, (st, g))

    print("H2. Selain muualta")
    k = koodi(token=kioski)
    st, js, _ = selain(j, jme, "GET", f"/api/laite/pariliitos/{k['code']}", ip=MUU)
    check("haku muualta: ei helpotusta", st == 200 and js["kioski"] and not js["kioskiHelpotus"] and not js["authFresh"], (st, js))
    st, js, _ = selain(j, jme, "POST", "/api/laite/hyvaksy", {"code": k["code"], "approve": True}, ip=MUU)
    check("muualta: reauth_required", st == 403 and js["error"] == "reauth_required", (st, js))
    st, js, _ = selain(j, jme, "POST", "/api/laite/hyvaksy", {"code": k["code"], "approve": False}, ip=MUU)
    check("hylkäys onnistuu muualtakin", st == 200, (st, js))

    print("H3. Tavallinen pariliitos")
    k = koodi()
    st, js, _ = selain(j, jme, "GET", f"/api/laite/pariliitos/{k['code']}")
    check("tavallinen: ei kioskia eikä helpotusta", st == 200 and not js["kioski"] and not js["kioskiHelpotus"] and not js["authFresh"], (st, js))
    st, js, _ = selain(j, jme, "POST", "/api/laite/hyvaksy", {"code": k["code"], "approve": True})
    check("tavallinen samasta verkosta: reauth_required", st == 403 and js["error"] == "reauth_required", (st, js))

    print("H4. Puhelinsovellus")
    st, js = mob("POST", "/api/laite/hyvaksy", puhelin, {"code": k["code"], "approve": True})
    check("puhelin ei hyväksy tavallista koodia", st == 403 and "kioski" in js.get("message", ""), (st, js))
    k = koodi(token=kioski)
    st, js = mob("GET", f"/api/laite/pariliitos/{k['code']}", puhelin)
    check("puhelin: haku ja helpotus", st == 200 and js["kioskiHelpotus"] and js["name"] == "Mökin TV", (st, js))
    st, js = mob("POST", "/api/laite/hyvaksy", puhelin, {"code": k["code"], "approve": True}, ip=MUU)
    check("puhelin muualta: 403", st == 403, (st, js))
    st, js = mob("POST", "/api/laite/hyvaksy", puhelin, {"code": k["code"], "approve": True})
    check("puhelin samasta verkosta: hyväksytty", st == 200, (st, js))
    st, g = nouda(k)
    check("televisiolle vierasistunto Eeron tilillä", st == 200 and g.get("vieras") is True, (st, g))
    st, gme = tv("GET", "/api/me", token=g["token"], ip=HOME_TV, extra={"User-Agent": UA_TV})
    check("vieraan tili on Eero", st == 200 and gme["account"]["name"] == "Eero Testi", (st, gme))
    k = koodi(token=kioski)
    st, js = tv("POST", "/api/laite/hyvaksy", {"code": k["code"], "approve": True}, token=g["token"], ip=HOME_TV, extra={"User-Agent": UA_TV})
    check("televisio ei hyväksy koodeja", st == 403, (st, js))

    print("H5. Ilman profiilia")
    selain(j, jme, "DELETE", "/api/session/profile")
    st, js, _ = selain(j, jme, "POST", "/api/laite/hyvaksy", {"code": k["code"], "approve": True})
    check("ilman profiilia: ei helpotusta", st in (403, 409) and js["error"] in ("reauth_required", "profile_required"), (st, js))

    print("H6. Kioski pois ennen hyväksyntää")
    k = koodi(token=kioski)
    m.api("POST", f"/api/laitteet/{kt['deviceId']}/kioski", {"paalla": False}, csrf=mme["csrf"])
    st, js = mob("POST", "/api/laite/hyvaksy", puhelin, {"code": k["code"], "approve": True})
    check("kioski pois: puhelin 403", st == 403, (st, js))

    print("H7. Audit")
    tavat = psql("select string_agg(detail->>'tapa', ',' order by id) from audit_log where event = 'device_approve'")
    check("tavat kirjattu", tavat == "kirjautuminen,kirjautuminen,kioski_selain,kioski_puhelin", tavat)

    print()
    if FAILS:
        print(f"VIRHEITÄ {len(FAILS)}: {FAILS}")
        sys.exit(1)
    print("Kioskin helpotettu kirjautuminen OK")


if __name__ == "__main__":
    main()
