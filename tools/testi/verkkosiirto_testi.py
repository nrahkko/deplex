"""0.23.0: puhelinsovelluksen selainistunto laitteen istunnosta (siirtokoodi, verkkosiirto.rs).

Ajetaan puhtaaseen tietokantaan (aja_testit.sh) testi-OIDC:tä ja testi-Jellyfiniä vasten.

  V1 laitteen istunto saa kertakäyttöisen koodin; selainistunto ei saa
  V2 koodi kelpaa vain otsakkeessa: ilman otsaketta, väärä koodi tai koodi osoitteessa → 401
  V3 koodilla syntyy selainistunto samalle tilille ja profiilille, uudelleenohjaus `next`-sivulle
  V4 uusi istunto ei ole tuore: laitteen hyväksyntä vaatii edelleen uuden kirjautumisen
  V5 koodi kelpaa vain kerran
  V6 vieraan sivuston `next` ei kelpaa (ohjaus etusivulle)
  V7 poistetun laitteen koodi ei kelpaa
  V8 audit-lokiin merkintä
"""
import os
import sys
import urllib.parse

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import CORE, FAILS, Browser, check, oidc_ctl, request  # noqa: E402
from laite_testi import OWNER_PIN, poll, psql, start, tv  # noqa: E402


def paritettu(b, csrf, nimi):
    st, js, _ = start(nimi)
    code, pl = js["code"], js["poll"]
    st, js, _ = b.api("POST", "/api/laite/hyvaksy", {"code": code, "approve": True, "name": nimi}, csrf=csrf)
    assert st == 200, (st, js)
    st, js, _ = poll(pl)
    return js["token"], js["deviceId"]


def siirto(koodi=None, next_path="/", query=""):
    h = {"Accept": "text/html"}
    if koodi is not None:
        h["X-Deplex-Siirto"] = koodi
    q = urllib.parse.urlencode({"next": next_path}) + query
    st, hd, _ = request(CORE, "GET", f"/auth/laite-siirto?{q}", h, None)
    hd = {k.lower(): v for k, v in hd}
    eväste = None
    for k, v in hd.items():
        if k == "set-cookie" and v.startswith("media_session="):
            eväste = v.split(";")[0].split("=", 1)[1]
    return st, hd, eväste


def main():
    print("V0. Selain ja puhelin")
    oidc_ctl("/_test/user", {"user": {"sub": "testi-sub-siirto", "name": "Siirto Testi", "groups": ["role-admin"]}, "reset_sso": True})
    b = Browser()
    b.login(reauth=True)
    st, me, _ = b.api("GET", "/api/me")
    csrf, owner = me["csrf"], me["ownerId"]
    b.api("POST", "/api/session/profile", {"profileId": owner}, csrf=csrf)
    b.api("POST", f"/api/profiles/{owner}/pin", {"pin": OWNER_PIN}, csrf=csrf)
    st, me, _ = b.api("GET", "/api/me")
    token, dev_id = paritettu(b, me["csrf"], "Puhelin")
    st, js, _ = tv("POST", "/api/session/profile", {"profileId": owner, "pin": OWNER_PIN}, token=token)
    check("puhelin valitsee pääprofiilin PIN-koodilla", st == 200, (st, js))

    print("V1. Koodi vain laitteen istunnolle")
    st, js, hd = tv("POST", "/api/laite/verkkoistunto", {}, token=token)
    check("laite saa koodin", st == 200 and len(js.get("koodi", "")) >= 32 and js.get("voimassa") == 60, (st, js))
    check("koodi ei välimuistiin", hd.get("cache-control") == "no-store", hd.get("cache-control"))
    koodi = js["koodi"]
    st, js, _ = b.api("POST", "/api/laite/verkkoistunto", {}, csrf=me["csrf"])
    check("selainistunto ei saa koodia", st == 403, (st, js))
    st, js, _ = tv("POST", "/api/laite/verkkoistunto", {})
    check("ilman istuntoa 401", st == 401, st)

    print("V2. Koodi vain otsakkeessa")
    st, _, ev = siirto(None)
    check("ilman otsaketta 401", st == 401 and ev is None, st)
    st, _, ev = siirto("vaara-koodi-" + "x" * 30)
    check("väärä koodi 401", st == 401 and ev is None, st)
    st, _, ev = siirto(None, query="&" + urllib.parse.urlencode({"x-deplex-siirto": koodi, "koodi": koodi}))
    check("koodi osoitteessa ei kelpaa", st == 401 and ev is None, st)

    print("V3. Selainistunto samalle tilille ja profiilille")
    st, hd, ev = siirto(koodi, "/kohde/abc")
    check("uudelleenohjaus next-sivulle", st in (302, 303) and hd.get("location") == "/kohde/abc", (st, hd.get("location")))
    check("istuntoeväste asetettu", bool(ev), hd.get("set-cookie"))
    check("vastaus ei välimuistiin", hd.get("cache-control") == "no-store", hd.get("cache-control"))
    w = Browser()
    w.cookies["media_session"] = ev
    st, wme, _ = w.api("GET", "/api/me")
    check("selainistunto (kind selain)", st == 200 and wme.get("kind") == "selain", (st, wme and wme.get("kind")))
    st, bme, _ = b.api("GET", "/api/me")
    check("sama tili", wme.get("ownerId") == bme.get("ownerId") == owner, (wme.get("ownerId"), bme.get("ownerId")))
    aktiivinen = (wme.get("profile") or {}).get("id")
    check("sama profiili kuin puhelimessa", aktiivinen == owner, aktiivinen)
    st, home, _ = w.api("GET", "/api/home")
    check("kotinäkymä toimii ilman uutta PIN-koodia", st == 200, st)

    print("V4. Ei tuore istunto")
    check("authFresh false", wme.get("authFresh") is False, wme.get("authFresh"))
    st2, js2, _ = start("Toinen TV")
    st, js, _ = w.api("POST", "/api/laite/hyvaksy", {"code": js2["code"], "approve": True}, csrf=wme["csrf"])
    check("laitteen hyväksyntä vaatii uuden kirjautumisen", st == 403 and js["error"] == "reauth_required", (st, js))

    print("V5. Kertakäyttöinen")
    st, _, ev = siirto(koodi)
    check("sama koodi toiseen kertaan 401", st == 401 and ev is None, st)

    print("V6. Vieras next")
    st, js, _ = tv("POST", "/api/laite/verkkoistunto", {}, token=token)
    st, hd, ev = siirto(js["koodi"], "https://evil.example.com/x")
    check("vieras osoite → etusivu", st in (302, 303) and hd.get("location") == "/", hd.get("location"))
    st, hd, ev = siirto(None, "//evil.example.com")
    check("ilman koodia ei ohjausta", st == 401, st)

    print("V7. Poistettu laite")
    st, js, _ = tv("POST", "/api/laite/verkkoistunto", {}, token=token)
    k2 = js["koodi"]
    st, me, _ = b.api("GET", "/api/me")
    st, js, _ = b.api("DELETE", f"/api/laitteet/{dev_id}", csrf=me["csrf"])
    check("laite poistettu", st in (200, 204), (st, js))
    st, _, ev = siirto(k2)
    check("poistetun laitteen koodi ei kelpaa", st == 401 and ev is None, st)

    print("V8. Audit")
    n = psql("select count(*) from audit_log where event = 'laite-siirto'")
    check("audit-merkinnät (2 onnistunutta siirtoa)", n == "2", n)

    print(f"\n{'Laitteen selainistunto toimii.' if not FAILS else 'VIRHEITÄ: ' + str(len(FAILS))}")
    sys.exit(1 if FAILS else 0)


if __name__ == "__main__":
    main()
