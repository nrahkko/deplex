#!/usr/bin/env python3
"""Matrix-ilmoitukset toiveista (beta.21, päätös 31.10.2026: MX1 = A, MX2 = a).

  X1. Matrix-nimi Authentikin väitteestä kirjautuessa; tyhjä tai kelvoton väite ei kumoa
  X2. Käynnistyksessä bottitunnuksen tarkistus lokiin
  X3. Hylkäys toisen tilin toiveesta: oma huone (salaamaton, kutsu, ei federaatiota, vain botti kirjoittaa),
      m.notice nimellä, toivojalla ja syyllä
  X4. Oma hylkäys (ylläpitäjän lapsen toive): ei viestiä, merkitty käsitellyksi
  X5. Kirjastoon tulo: kaikille (myös ylläpitäjälle), saman tilin profiilit yhdessä viestissä, Katso-linkki,
      olemassa oleva huone käytetään uudelleen
  X6. Sama tapahtuma ei lähde toiseen kertaan
  X7. Matrix ei vastaa: Median ilmoitus silti, viesti lähtee seuraavalla kierroksella
  X8. Omistaja poistui huoneesta: ei viestiä eikä uutta huonetta
  X9. Tili ilman Matrix-nimeä: ei viestiä; nimi seuraavasta kirjautumisesta, odottanut viesti lähtee
  X11. Matrix-nimi mutta ei vielä tunnusta: ei huonetta (ei orpoja huoneita), viesti odottaa tunnuksen syntymistä
  X10. Väärä pääsytunnus: varoitus lokiin, Median ilmoitus toimii, ei kaatumista
Ajetaan puhtaaseen tietokantaan (aja_testit.sh).
"""
import hashlib
import json
import os
import subprocess
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import FAILS, Browser, check, jf_ctl, oidc_ctl, request, ydin_log_count  # noqa: E402

SEERR = ("127.0.0.1", 9400)
MATRIX = ("127.0.0.1", 9500)


def gid(key):
    return hashlib.md5(key.encode()).hexdigest()


def psql(sql):
    out = subprocess.run(["su", "postgres", "-c", f"psql -d media -At -c \"{sql}\""], capture_output=True, text=True)
    return out.stdout.strip()


def mx():
    st, _, raw = request(MATRIX, "GET", "/_test/state")
    return json.loads(raw)


def mx_ctl(path, body):
    request(MATRIX, "POST", path, {}, body)


def seerr_ctl(path, body=None):
    request(SEERR, "POST", path, {}, body or {})


def wait_messages(n, timeout=6):
    end = time.time() + timeout
    while time.time() < end:
        s = mx()
        if len(s["messages"]) >= n:
            return s
        time.sleep(0.2)
    return mx()


def user(sub, name, email, groups, matrix=None):
    u = {"sub": sub, "name": name, "email": email, "groups": groups}
    u["matrix_localpart"] = matrix  # aina mukana: testi-OIDC yhdistää käyttäjän tiedot edelliseen
    oidc_ctl("/_test/user", {"user": u, "reset_sso": True})


def login_owner(b):
    b.login()
    st, me, _ = b.api("GET", "/api/me")
    b.api("POST", "/api/session/profile", {"profileId": me["ownerId"]}, csrf=me["csrf"])
    return me


def wish(b, me, tmdb, kind="movie"):
    st, js, _ = b.api("POST", "/api/toiveet", {"type": kind, "tmdbId": tmdb}, csrf=me["csrf"])
    return st, js


def admin_id(a, tmdb, tila="odottaa"):
    st, lst, _ = a.api("GET", f"/api/admin/toiveet?tila={tila}")
    return [w["id"] for w in lst["wishes"] if w["tmdbId"] == tmdb]


def decline(a, me, tmdb, reason):
    ids = admin_id(a, tmdb)
    st, js, _ = a.api("POST", f"/api/admin/toiveet/{ids[0]}/hylkaa", {"reason": reason}, csrf=me["csrf"])
    return st


def main():
    end = time.time() + 30
    while ydin_log_count("Jellyfin valmiina") < 1 and time.time() < end:
        time.sleep(0.3)
    seerr_ctl("/_test/reset", {})
    m1 = gid("m1")

    print("X2. Bottitunnuksen tarkistus")
    end = time.time() + 5
    while ydin_log_count("Matrix-ilmoitukset käytössä") < 1 and time.time() < end:
        time.sleep(0.2)
    check("lokissa bottitunnus @media:example.test", ydin_log_count("@media:example.test") >= 1)
    mx_ctl("/_test/reset", {})

    print("X1. Matrix-nimi kirjautuessa")
    user("testi-sub-aino", "Aino Testi", "aino@example.test", ["role-admin"], matrix="aino")
    a = Browser()
    me = login_owner(a)
    check("ylläpitäjän Matrix-nimi aino", psql("select matrix_localpart from account where oidc_sub = 'testi-sub-aino'") == "aino")
    user("testi-sub-aino", "Aino Testi", "aino@example.test", ["role-admin"], matrix="")
    a = Browser()
    me = login_owner(a)
    check("tyhjä väite ei kumoa (ylläpitäjätunnus ilman attribuuttia)",
          psql("select matrix_localpart from account where oidc_sub = 'testi-sub-aino'") == "aino")
    user("testi-sub-onni", "Onni Testi", "onni@example.test", ["role-user"], matrix="Onni@väärä")
    j = Browser()
    jme = login_owner(j)
    check("kelvoton väite ohitetaan", psql("select coalesce(matrix_localpart, '-') from account where oidc_sub = 'testi-sub-onni'") == "-")
    user("testi-sub-onni", "Onni Testi", "onni@example.test", ["role-user"], matrix="onni")
    j = Browser()
    jme = login_owner(j)
    check("toisen tilin Matrix-nimi onni", psql("select matrix_localpart from account where oidc_sub = 'testi-sub-onni'") == "onni")
    user("testi-sub-helmi", "Helmi Testi", "helmi@example.test", ["role-user"])
    r = Browser()
    rme = login_owner(r)
    check("tili ilman väitettä: ei nimeä", psql("select coalesce(matrix_localpart, '-') from account where oidc_sub = 'testi-sub-helmi'") == "-")

    # Ylläpitäjän lapsiprofiili.
    st, libs, _ = a.api("GET", "/api/libraries")
    lib = {l["name"]: l["id"] for l in libs["libraries"]}
    st, child, _ = a.api("POST", "/api/profiles", {"name": "Lapsi", "kind": "child", "maxRating": "7",
                                                   "allowedLibraries": [lib["Elokuvat"], lib["Sarjat"]], "avatarColor": "#4caf50"}, csrf=me["csrf"])

    print("X3. Hylkäys toisen tilin toiveesta")
    st, js = wish(j, jme, 3101)
    check("Onnin toive odottaa", st == 200 and js["state"] == "odottaa", js)
    st = decline(a, me, 3101, "Ei sovi ikärajaan.")
    check("hylkäys 200", st == 200, st)
    s = wait_messages(1)
    rooms = s["rooms"]
    check("yksi huone luotu", len(rooms) == 1, rooms)
    room_j, rj = next(iter(rooms.items())) if rooms else (None, {})
    body = rj.get("body") or {}
    check("kutsu vain Onnille", body.get("invite") == ["@onni:example.test"] and body.get("is_direct") is True, body)
    check("salaamaton (public_chat), liittyminen kutsulla, ei federaatiota",
          body.get("preset") == "public_chat" and body.get("creation_content", {}).get("m.federate") is False
          and {"type": "m.room.join_rules", "state_key": "", "content": {"join_rule": "invite"}} in body.get("initial_state", [])
          and body.get("visibility") == "private", body)
    check("vain botti kirjoittaa (events_default 50)", body.get("power_level_content_override", {}).get("events_default") == 50, body)
    check("ei salausta huoneen tilassa", not any(e.get("type") == "m.room.encryption" for e in body.get("initial_state", [])), body)
    msg = s["messages"][0] if s["messages"] else {}
    c = msg.get("content", {})
    check("viesti Onnin huoneeseen", msg.get("room") == room_j, msg)
    check("m.notice, nimi, toivoja ja syy", c.get("msgtype") == "m.notice"
          and c.get("body") == "Toive hylättiin: TMDb 3101 (2020)\nToivoja: Onni Testi\nSyy: Ei sovi ikärajaan.", c)
    check("HTML-muoto", c.get("format") == "org.matrix.custom.html" and "<b>TMDb 3101 (2020)</b>" in c.get("formatted_body", ""), c)
    check("Median ilmoitus myös", any(n["tmdbId"] == 3101 for n in j.api("GET", "/api/toiveet/ilmoitukset")[1]["notices"]))
    check("huone muistissa", psql("select matrix_user from matrix_huone") == "@onni:example.test")

    print("X4. Oma hylkäys")
    a.api("POST", "/api/session/profile", {"profileId": child["id"]}, csrf=me["csrf"])
    st, js = wish(a, me, 3102)
    a.api("POST", "/api/session/profile", {"profileId": me["ownerId"]}, csrf=me["csrf"])
    decline(a, me, 3102, "Ei nyt.")
    time.sleep(1.5)
    s = mx()
    check("ei viestiä eikä huonetta itselle", len(s["messages"]) == 1 and len(s["rooms"]) == 1, (len(s["messages"]), list(s["rooms"])))
    check("merkitty käsitellyksi", psql("select matrix_sent_status from toive where tmdb_id = 3102") == "hylatty")

    print("X5. Kirjastoon tulo")
    st, js = wish(a, me, 1001)  # ylläpitäjän oma: hyväksytty heti
    a.api("POST", "/api/session/profile", {"profileId": child["id"]}, csrf=me["csrf"])
    wish(a, me, 1001)
    a.api("POST", "/api/session/profile", {"profileId": me["ownerId"]}, csrf=me["csrf"])
    wish(j, jme, 1001)
    jf_ctl("/_test/patch", {"id": m1, "fields": {"ProviderIds": {"Tmdb": "1001"}}})
    seerr_ctl("/_test/media", {"key": "movie:1001", "status": 5})
    a.api("GET", "/api/admin/toiveet?tila=kirjastossa")
    s = wait_messages(3)
    check("kaksi uutta viestiä (Aino ja Onni)", len(s["messages"]) == 3, [m["content"]["body"] for m in s["messages"]])
    check("ylläpitäjälle oma huone", len(s["rooms"]) == 2 and any(r["body"]["invite"] == ["@aino:example.test"] for r in s["rooms"].values()),
          list(s["rooms"]))
    room_n = next((k for k, v in s["rooms"].items() if v["body"]["invite"] == ["@aino:example.test"]), None)
    mn = [m for m in s["messages"] if m["room"] == room_n]
    mj = [m for m in s["messages"] if m["room"] == room_j]
    item = psql("select item_id from toive where tmdb_id = 1001 limit 1")
    link = f"http://localhost:8080/kohde/{item}"
    check("saman tilin profiilit yhdessä viestissä",
          len(mn) == 1 and mn[0]["content"]["body"] == f"Nyt katsottavissa: Toivottu elokuva (2023)\nToivoja: Aino Testi, Lapsi\nKatso: {link}",
          [m["content"]["body"] for m in mn])
    check("Onnille sama huone kuin hylkäyksessä", len(mj) == 2 and "Nyt katsottavissa: Toivottu elokuva" in mj[1]["content"]["body"], mj)
    check("HTML-linkki", f'<a href="{link}">Katso Mediassa</a>' in (mn[0]["content"]["formatted_body"] if mn else ""), mn)

    print("X6. Ei toista kertaa")
    a.api("GET", "/api/admin/toiveet?tila=kaikki")
    time.sleep(1.5)
    check("ei uusia viestejä", len(mx()["messages"]) == 3, len(mx()["messages"]))
    check("kaikki tapahtumat kirjattu",
          psql("select count(*) from toive where status in ('hylatty', 'kirjastossa') and matrix_sent_status is distinct from status") == "0")

    print("X7. Matrix ei vastaa")
    mx_ctl("/_test/fail", {"on": True})
    wish(j, jme, 3103)
    decline(a, me, 3103, "Myöhemmin.")
    time.sleep(1.5)
    check("viesti ei lähtenyt, ei kirjattu", len(mx()["messages"]) == 3 and psql("select coalesce(matrix_sent_status, '-') from toive where tmdb_id = 3103") == "-")
    check("Median ilmoitus silti", any(n["tmdbId"] == 3103 for n in j.api("GET", "/api/toiveet/ilmoitukset")[1]["notices"]))
    check("varoitus lokissa", ydin_log_count("Matrix jäsenyys: 500") >= 1)
    mx_ctl("/_test/fail", {"on": False})
    a.api("GET", "/api/admin/toiveet")
    s = wait_messages(4)
    check("seuraava kierros lähettää", len(s["messages"]) == 4 and "TMDb 3103" in s["messages"][3]["content"]["body"]
          and s["messages"][3]["room"] == room_j, [m["content"]["body"] for m in s["messages"]])

    print("X8. Omistaja poistui huoneesta")
    mx_ctl("/_test/member", {"room": room_j, "user": "@onni:example.test", "membership": "leave"})
    wish(j, jme, 3104)
    decline(a, me, 3104, "Ei.")
    time.sleep(1.5)
    s = mx()
    check("ei viestiä eikä uutta huonetta", len(s["messages"]) == 4 and len(s["rooms"]) == 2, (len(s["messages"]), list(s["rooms"])))
    check("huone suljettu ja toive kirjattu", psql("select count(*) from matrix_huone where closed_at is not null") == "1"
          and psql("select matrix_sent_status from toive where tmdb_id = 3104") == "hylatty")

    print("X9. Tili ilman Matrix-nimeä")
    wish(r, rme, 3105)
    decline(a, me, 3105, "Ei.")
    time.sleep(1.5)
    check("ei viestiä, odottaa", len(mx()["messages"]) == 4 and psql("select coalesce(matrix_sent_status, '-') from toive where tmdb_id = 3105") == "-")
    user("testi-sub-helmi", "Helmi Testi", "helmi@example.test", ["role-user"], matrix="helmi")
    r = Browser()
    login_owner(r)
    a.api("GET", "/api/admin/toiveet")
    s = wait_messages(5)
    check("kirjautumisen jälkeen viesti uuteen huoneeseen", len(s["messages"]) == 5 and len(s["rooms"]) == 3
          and any(v["body"]["invite"] == ["@helmi:example.test"] for v in s["rooms"].values()), (len(s["messages"]), list(s["rooms"])))

    print("X11. Matrix-nimi ilman tunnusta")
    set_hane = {"sub": "testi-sub-hane", "name": "Hane Testi", "email": "hane@example.test", "groups": ["role-user"], "matrix_localpart": "hane"}
    oidc_ctl("/_test/user", {"user": set_hane, "reset_sso": True})
    h = Browser()
    hme = login_owner(h)
    wish(h, hme, 3107)
    decline(a, me, 3107, "Ei.")
    time.sleep(1.5)
    s = mx()
    check("ei huonetta eikä viestiä", len(s["messages"]) == 5 and len(s["rooms"]) == 3 and s["invite_errors"] == 0,
          (len(s["messages"]), list(s["rooms"]), s["invite_errors"]))
    a.api("GET", "/api/admin/toiveet")
    time.sleep(1.5)
    check("toinen kierros: ei orpoja huoneita", len(mx()["rooms"]) == 3 and psql("select coalesce(matrix_sent_status, '-') from toive where tmdb_id = 3107") == "-")
    mx_ctl("/_test/user", {"user": "@hane:example.test"})
    a.api("GET", "/api/admin/toiveet")
    s = wait_messages(6)
    check("tunnuksen synnyttyä huone ja viesti", len(s["messages"]) == 6 and len(s["rooms"]) == 4
          and "TMDb 3107" in s["messages"][5]["content"]["body"], (len(s["messages"]), list(s["rooms"])))

    print("X10. Väärä pääsytunnus")
    os.environ["TESTI_MATRIX_TOKEN"] = "vaara-avain"
    subprocess.run(["sh", "tools/testi/kaynnista.sh", "vain-ydin"], cwd=os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."),
                   check=True, capture_output=True)
    end = time.time() + 5
    while ydin_log_count("bottitunnus ei kelpaa") < 1 and time.time() < end:
        time.sleep(0.2)
    check("varoitus käynnistyksessä", ydin_log_count("bottitunnus ei kelpaa") >= 1)
    user("testi-sub-aino", "Aino Testi", "aino@example.test", ["role-admin"], matrix="aino")
    a = Browser()
    me = login_owner(a)
    user("testi-sub-helmi", "Helmi Testi", "helmi@example.test", ["role-user"], matrix="helmi")
    r = Browser()
    rme = login_owner(r)
    wish(r, rme, 3106)
    st = decline(a, me, 3106, "Ei.")
    time.sleep(1.5)
    check("hylkäys onnistuu, Matrix ei", st == 200 and len(mx()["messages"]) == 6, (st, len(mx()["messages"])))
    check("Median ilmoitus toimii", any(n["tmdbId"] == 3106 for n in r.api("GET", "/api/toiveet/ilmoitukset")[1]["notices"]))
    st, _, _ = a.api("GET", "/api/me")
    check("ydin pystyssä", st == 200, st)
    os.environ.pop("TESTI_MATRIX_TOKEN", None)

    print()
    if FAILS:
        print(f"VIRHEITÄ {len(FAILS)}: {FAILS}")
        sys.exit(1)
    print("Kaikki Matrix-testit OK")


if __name__ == "__main__":
    main()
