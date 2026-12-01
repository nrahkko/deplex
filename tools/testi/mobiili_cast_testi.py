#!/usr/bin/env python3
"""Toista telkkarissa Media-puhelinsovelluksesta (beta.56).

  M1. Puhelin (laiteistunto, User-Agent MediaMobiili/…) näkee Media-television samassa verkossa ja vihjeen
  M2. Puhelin toistaa omaan televisioon ilman kyselyä; pyytäjä = puhelimen profiili; tila ja lopetus toimivat
  M3. Toisen tilin puhelin: lupakysely televisiossa (Salli kerran) → toisto
  M4. Televisio (MediaTV-tunniste) ei näe eikä ohjaa televisioita; puhelimen tunnisteella ilman profiilia 409
Ajetaan puhtaaseen tietokantaan, ympäristössä DEPLEX_TV_PRESENT_S=3 ja DEPLEX_TV_LUPA_S=2 (aja_testit.sh).
"""
import os
import sys
import threading
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import FAILS, check, ydin_log_count  # noqa: E402
from etatoisto_testi import HOME_PHONE, HOME_TV, TestiTv, login_owner, mediatv, pair, tv, user  # noqa: E402

UA_MOB = "MediaMobiili/0.1.0-alpha.4 (Android 14; testi)"


def puhelin(b, me, nimi):
    """Puhelin liitetään kuten televisio (pariliitos), User-Agent MediaMobiili."""
    st, js = tv("POST", "/api/laite/pariliitos", {"name": nimi}, ip=HOME_PHONE, extra={"User-Agent": UA_MOB})
    b.api("POST", "/api/laite/hyvaksy", {"code": js["code"], "approve": True}, csrf=me["csrf"])
    st, t = tv("POST", "/api/laite/pariliitos/tila", {"poll": js["poll"]}, ip=HOME_PHONE, extra={"User-Agent": UA_MOB})
    return t["token"]


def mob(method, path, token, body=None):
    return tv(method, path, body, token=token, ip=HOME_PHONE, extra={"User-Agent": UA_MOB})


def aseta_pin(b, me):
    """Puhelinsovellus avaa pääprofiilin PIN-koodilla (ilman PIN:iä vaaditaan tuore kirjautuminen)."""
    b.api("POST", f"/api/profiles/{me['ownerId']}/pin", {"pin": "2468"}, csrf=me["csrf"])


def valitse_profiili(token):
    st, ps = mob("GET", "/api/profiles", token)
    owner = next(p for p in ps["profiles"] if p.get("kind") == "owner")
    st, js = mob("POST", "/api/session/profile", token, {"profileId": owner["id"], "pin": "2468"})
    return st


def odota(t, tyyppi, timeout=6):
    end = time.time() + timeout
    while time.time() < end:
        c = t.next(timeout=max(0.1, end - time.time()))
        if c and c.get("tyyppi") == tyyppi:
            return c
    return None


def main():
    end = time.time() + 30
    while ydin_log_count("Jellyfin valmiina") < 1 and time.time() < end:
        time.sleep(0.3)
    user("testi-sub-aino", "Aino Testi", ["role-admin"])
    a, me = login_owner()
    user("testi-sub-hannu", "Hannu Testi", ["role-user"])
    h, hme = login_owner()
    t1, d1 = pair(a, me, "Olohuoneen TV")
    st, lib, _ = a.api("GET", "/api/libraries")
    libs = {l["name"]: l["id"] for l in lib["libraries"]}
    st, movies, _ = a.api("GET", f"/api/items?parentId={libs['Elokuvat']}&limit=5")
    m1 = movies["items"][0]["id"]
    tvapp = TestiTv(t1)
    tvapp.start()

    print("M4. Ilman profiilia ja television tunnisteella")
    aseta_pin(a, me)
    np = puhelin(a, me, "Ainon puhelin")
    st, js = mob("GET", "/api/cast/devices", np)
    check("puhelin ilman profiilia: 409", st == 409, (st, js))
    st, js = tv("GET", "/api/cast/devices", token=t1)
    check("televisio ei näe Media-televisioita", st in (200, 409) and mediatv(js) == [], (st, js))

    print("M1. Puhelin näkee television")
    check("puhelimen profiili valittu", valitse_profiili(np) == 200)
    st, js = mob("GET", "/api/cast/devices", np)
    found = mediatv(js, "Olohuoneen TV")
    check("puhelin näkee Media-television ja vihjeen", st == 200 and len(found) == 1 and js.get("tvHint") is True, (st, js))
    handle = found[0]["id"] if found else "mtv-x"
    st, js = tv("GET", "/api/cast/devices", token=np, ip="203.0.113.77", extra={"User-Agent": UA_MOB})
    check("muusta verkosta ei näy", mediatv(js) == [], js)
    st, js = tv("GET", "/api/cast/devices", token=np, ip=HOME_PHONE, extra={"User-Agent": "MediaTV/0.1.0-beta.46 (Android 9; testi)"})
    check("puhelimen tunniste TV-sovelluksen nimellä: ei Media-televisioita", mediatv(js) == [], js)

    print("M2. Toisto omaan televisioon")
    st, js = mob("POST", f"/api/cast/{handle}/play", np, {"itemId": m1})
    c = odota(tvapp, "toista")
    check("toisto ilman kyselyä, pyytäjä Aino", st == 200 and c and c["pyytaja"] == "Aino Testi", (st, js, c))
    st, js = mob("GET", f"/api/cast/{handle}", np)
    check("tila puhelimelle", st == 200 and js.get("session") and js["session"]["mine"], (st, js))
    st, js = mob("POST", f"/api/cast/{handle}/control", np, {"action": "stop"})
    c2 = odota(tvapp, "lopeta")
    check("lopetus puhelimesta", st == 200 and c2 is not None, (st, js, c2))

    print("M3. Toisen tilin puhelin, lupakysely")
    aseta_pin(h, hme)
    hp = puhelin(h, hme, "Hannun puhelin")
    valitse_profiili(hp)
    out = {}
    th = threading.Thread(target=lambda: out.update(r=mob("POST", f"/api/cast/{handle}/play", hp, {"itemId": m1})), daemon=True)
    th.start()
    c = odota(tvapp, "lupa")
    check("televisioon lupakysely Hannun nimellä", c and c["pyytaja"] == "Hannu Testi" and c["aina"] is True, c)
    if c:
        tv("POST", "/api/laite/lupa", {"id": c["id"], "vastaus": "kerran"}, token=t1)
    th.join(8)
    c3 = odota(tvapp, "toista")
    check("hyväksytty toisto Hannun nimissä", out.get("r", (0,))[0] == 200 and c3 and c3["pyytaja"] == "Hannu Testi", (out, c3))

    tvapp.stop()
    print()
    if FAILS:
        print(f"VIRHEITÄ {len(FAILS)}: {FAILS}")
        sys.exit(1)
    print("Puhelinsovelluksen Toista telkkarissa OK")


if __name__ == "__main__":
    main()
