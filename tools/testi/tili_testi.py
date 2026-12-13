#!/usr/bin/env python3
"""Paikallisten tilien turvatarkistukset (Deplex J6-turvakatselmus 22.11.2026).

Ajetaan ilman ympäristön integraatioita (TESTI_VAPAA=1), jolloin velho luo paikallisen ylläpitäjän.
  T1. Velho: asennustunniste vaaditaan; väärä tunniste 403; ylläpitäjä luodaan; velho sulkeutuu (409)
  T2. Kutsu: kaksi samanaikaista hyväksyntää samalla linkillä → täsmälleen yksi tili
  T3. Kutsu: käytetty linkki ei kelpaa uudelleen
  T4. TOTP: väärät koodit lukitsevat tilin samoin kuin väärät salasanat (5 yritystä → 423)
  T5. Salasanan palautus (0.33.0): ylläpitäjän linkki, palvelimen komento; linkki toimii kerran, poistaa
      kaksivaiheisen tunnistuksen ja lukituksen ja päättää istunnot; peukaloitu tai vanha linkki ei kelpaa
Ajetaan puhtaalla kannalla: python3 tools/testi/tili_testi.py
"""
import base64
import hashlib
import hmac
import os
import re
import struct
import sys
import threading
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import CORE, FAILS, Browser, check, request  # noqa: E402
from ydin import core, psql  # noqa: E402

LOKI = os.environ.get("LOKI", "/tmp/media-testi")
SALASANA = "testisalasana-123"


def token_lokista():
    raw = open(os.path.join(LOKI, "ydin.log"), encoding="utf-8", errors="replace").read()
    m = re.findall(r"asennustunniste: (\S+)", raw)
    return m[-1] if m else None


def totp(secret_b32, t=None, step=0):
    key = base64.b32decode(secret_b32 + "=" * (-len(secret_b32) % 8))
    counter = int((t or time.time()) // 30) + step
    h = hmac.new(key, struct.pack(">Q", counter), hashlib.sha1).digest()
    o = h[-1] & 0x0F
    return "%06d" % ((struct.unpack(">I", h[o:o + 4])[0] & 0x7FFFFFFF) % 1_000_000)


def csrf_of(b):
    st, me, _ = b.api("GET", "/api/me")
    return me.get("csrf") if st == 200 else None


def login(user, password, code=None, ip="203.0.113.50"):
    import json
    body = {"user": user, "password": password}
    if code is not None:
        body["code"] = code
    st, _, raw = request(CORE, "POST", "/api/auth/local/login", {"Content-Type": "application/json", "Accept": "application/json", "X-Real-Ip": ip}, body)
    try:
        return st, json.loads(raw)
    except ValueError:
        return st, {}


def main():
    os.environ["TESTI_VAPAA"] = "1"
    check("ydin käynnistyy ilman integraatioita", core())

    print("T1. Velho")
    b = Browser()
    tok = token_lokista()
    check("asennustunniste lokissa", bool(tok))
    st, _, _ = b.api("POST", "/api/setup/admin", {"name": "Aino", "username": "aino", "password": SALASANA}, extra={"X-Setup-Token": "vaara-tunniste-123456"})
    check("väärä asennustunniste hylätään", st == 403, st)
    st, js, _ = b.api("POST", "/api/setup/admin", {"name": "Aino", "username": "aino", "password": SALASANA}, extra={"X-Setup-Token": tok})
    check("ylläpitäjä luotu", st in (200, 201), (st, js))
    st, _, _ = Browser().api("POST", "/api/setup/admin", {"name": "Toinen", "username": "toinen", "password": SALASANA}, extra={"X-Setup-Token": tok})
    check("velho sulkeutuu ylläpitäjän jälkeen (409)", st == 409, st)
    csrf = csrf_of(b)
    check("ylläpitäjän istunto", bool(csrf))

    print("T2. Kutsu: samanaikaiset hyväksynnät")
    st, js, _ = b.api("POST", "/api/admin/invites", {"name": "Onni", "admin": True}, csrf=csrf)
    check("kutsu luotu", st == 200 and "/kutsu/" in js.get("url", ""), (st, js))
    kutsu = js["url"].rsplit("/kutsu/", 1)[1]
    tulokset = []
    alku = threading.Barrier(6)

    def hyvaksy(i):
        alku.wait()
        st, _, _ = Browser().api("POST", f"/api/invite/{kutsu}/accept", {"username": f"onni{i}", "password": SALASANA},
                                 extra={"X-Real-Ip": f"203.0.113.{60 + i}"})
        tulokset.append(st)

    saikeet = [threading.Thread(target=hyvaksy, args=(i,)) for i in range(6)]
    for s in saikeet:
        s.start()
    for s in saikeet:
        s.join()
    check("täsmälleen yksi hyväksyntä onnistui", tulokset.count(200) == 1, tulokset)
    check("muut saivat 409", tulokset.count(409) == 5, tulokset)
    rc, n = psql("select count(*) from account where username like 'onni%'")
    check("kannassa yksi kutsuttu tili", rc == 0 and n == "1", n)

    print("T3. Kutsu: käytetty linkki")
    st, _, _ = Browser().api("POST", f"/api/invite/{kutsu}/accept", {"username": "onni9", "password": SALASANA}, extra={"X-Real-Ip": "203.0.113.70"})
    check("käytetty linkki hylätään", st == 409, st)

    print("T4. TOTP-yritysten lukitus")
    st, js, _ = b.api("POST", "/api/auth/local/totp/setup", {}, csrf=csrf)
    check("TOTP-salaisuus luotu", st == 200 and js.get("secret"), (st, js))
    secret = js["secret"]
    st, js, _ = b.api("POST", "/api/auth/local/totp/confirm", {"code": totp(secret)}, csrf=csrf)
    check("TOTP käytössä", st == 200, (st, js))
    st, js = login("aino", SALASANA)
    check("ilman koodia: totp_required", st == 401 and js.get("error") == "totp_required", (st, js))
    oikea = {totp(secret, step=s) for s in (-1, 0, 1)}
    vaara = next(c for c in ("000000", "111111", "222222", "333333") if c not in oikea)
    tilat = [login("aino", SALASANA, vaara, ip=f"203.0.113.{80 + i}")[0] for i in range(5)]
    check("viisi väärää koodia: 401", tilat == [401] * 5, tilat)
    st, js = login("aino", SALASANA, totp(secret), ip="203.0.113.90")
    check("tili lukittu oikeallakin koodilla (423)", st == 423 and js.get("error") == "locked", (st, js))
    psql("update account set login_locked_until = null, failed_logins = 0 where username = 'aino'")
    st, js = login("aino", SALASANA, totp(secret), ip="203.0.113.91")
    check("lukituksen poiston jälkeen kirjautuminen toimii", st == 200, (st, js))

    print("T5. Salasanan palautus")
    UUSI = "uusi-salasana-456"
    rc, aino_id = psql("select id from account where username = 'aino'")
    st, _, _ = Browser().api("POST", f"/api/admin/accounts/{aino_id}/reset-link", {})
    check("ilman istuntoa linkkiä ei saa", st in (401, 403), st)
    st, js, _ = b.api("POST", f"/api/admin/accounts/{aino_id}/reset-link", {}, csrf=csrf)
    check("ylläpitäjä saa palautuslinkin", st == 200 and "/palauta/" in js.get("url", "") and js.get("hours") == 24, (st, js))
    linkki1 = js["url"].rsplit("/palauta/", 1)[1]
    st, js, _ = b.api("POST", f"/api/admin/accounts/{aino_id}/reset-link", {}, csrf=csrf)
    linkki2 = js["url"].rsplit("/palauta/", 1)[1]
    st, js, _ = b.api("POST", "/api/admin/accounts/00000000-0000-0000-0000-000000000000/reset-link", {}, csrf=csrf)
    check("tuntematon tili: 404", st == 404, st)
    st, js, _ = Browser().api("GET", f"/api/auth/local/reset/{linkki1}")
    check("linkin tiedot ilman kirjautumista", st == 200 and js.get("valid") is True and js.get("username") == "aino" and js.get("totp") is True, (st, js))
    peukaloitu = linkki1[:10] + ("A" if linkki1[10] != "A" else "B") + linkki1[11:]
    st, js, _ = Browser().api("GET", f"/api/auth/local/reset/{peukaloitu}")
    check("peukaloitu linkki ei kelpaa", st == 200 and js.get("valid") is False, (st, js))
    st, _, _ = Browser().api("POST", f"/api/auth/local/reset/{peukaloitu}", {"password": UUSI}, extra={"X-Real-Ip": "203.0.113.93"})
    check("peukaloitu linkki: 409", st == 409, st)
    st, _, _ = Browser().api("POST", f"/api/auth/local/reset/{linkki1}", {"password": "lyhyt"}, extra={"X-Real-Ip": "203.0.113.94"})
    check("liian lyhyt salasana hylätään", st == 400, st)
    psql("update account set failed_logins = 5, login_locked_until = now() + interval '10 minutes' where username = 'aino'")
    st, js, _ = Browser().api("POST", f"/api/auth/local/reset/{linkki1}", {"password": UUSI}, extra={"X-Real-Ip": "203.0.113.95"})
    check("uusi salasana asetettu", st == 200 and js.get("ok") is True, (st, js))
    st, _, _ = b.api("GET", "/api/me")
    check("vanha istunto päättyi", st == 401, st)
    st, js = login("aino", SALASANA, ip="203.0.113.96")
    check("vanha salasana ei kelpaa", st == 401, (st, js))
    st, js = login("aino", UUSI, ip="203.0.113.97")
    check("uusi salasana kelpaa ilman koodia (kaksivaiheinen poistui, lukitus purettu)", st == 200, (st, js))
    st, _, _ = Browser().api("POST", f"/api/auth/local/reset/{linkki1}", {"password": "kolmas-salasana-789"}, extra={"X-Real-Ip": "203.0.113.98"})
    check("linkki toimii vain kerran (409)", st == 409, st)
    st, js, _ = Browser().api("GET", f"/api/auth/local/reset/{linkki2}")
    check("aiemmin luotu toinen linkki mitätöityi", st == 200 and js.get("valid") is False, (st, js))
    rc, n = psql("select count(*) from audit_log where event in ('password_reset', 'password_reset_link')")
    check("tapahtumat lokissa", rc == 0 and n.isdigit() and int(n) >= 3, n)
    # Palvelimen komento: sama ympäristö kuin käynnissä olevalla ytimellä.
    import subprocess
    pid = subprocess.run(["pgrep", "-x", "deplex"], capture_output=True, text=True).stdout.split()
    env = dict(e.split("=", 1) for e in open(f"/proc/{pid[0]}/environ", encoding="utf-8", errors="replace").read().split("\0") if "=" in e)
    exe = os.readlink(f"/proc/{pid[0]}/exe")
    out = subprocess.run([exe, "reset-link", "aino"], capture_output=True, text=True, env=env, timeout=60)
    m = re.search(r"/palauta/(\S+)", out.stdout)
    check("komento tulostaa palautuslinkin", out.returncode == 0 and bool(m), (out.returncode, out.stdout[:200], out.stderr[:300]))
    if m:
        st, js, _ = Browser().api("GET", f"/api/auth/local/reset/{m.group(1)}")
        check("komennon linkki on voimassa", st == 200 and js.get("valid") is True and js.get("totp") is False, (st, js))
    out = subprocess.run([exe, "reset-link", "ei-ole"], capture_output=True, text=True, env=env, timeout=60)
    check("komento: tuntematon tunnus epäonnistuu", out.returncode != 0 and "/palauta/" not in out.stdout, (out.returncode, out.stdout[:100]))

    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: {FAILS}")
        sys.exit(1)
    print("Tilien turvatarkistukset läpi.")


if __name__ == "__main__":
    main()
