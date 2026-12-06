#!/usr/bin/env python3
"""Tilastot (beta.22, päätös 31.10.2026, ehdotus ee985ead, päätös B).

  T1. Selain kodin ulkopuolelta: elokuva kirjataan (laji, nimi Jellyfinistä, selain ja käyttöjärjestelmä, ulkona,
      IP vain lyhennettynä), katseluaika raporttien väleistä ilman taukoja, loppu päättää rivin
  T2. Lapsiprofiili kotona: jakso sarjan alle, tauko ei kerrytä aikaa, alle minuutti ei ole katselukerta
  T3. Television sovellus (pariliitos): laitteen nimi istunnosta
  T4. Suora TV: kanavan avaus on yksi tapahtuma
  T5. Cast: laite = cast-televisio, kotona
  T6. Ylläpidon näkymä: yhteenveto, katsotuimmat, profiileittain, laitteittain, aikajana; vain ylläpitäjän
      pääprofiili selaimessa; tuntematon jakso 400
  T7. Jellyfinin aiempi historia profiileittain
  T8. Säilytys: IP pois 90 vrk:n jälkeen, yli 12 kk vanhat kuukausikoosteiksi, "kaikki" sisältää koosteet
  T9. Profiilin poisto poistaa sen katseluhistorian
  T10. Selaimen etätoisto (beta.38): raportin etalaite "AirPlay"/"Cast" → laite "… (selaimesta)", laji cast,
       sijainti ja IP selaimen mukaan; tuntematon arvo → tavallinen selain
Ajetaan puhtaaseen tietokantaan (aja_testit.sh).
"""
import hashlib
import json
import os
import subprocess
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import CORE, FAILS, Browser, check, jf_ctl, oidc_ctl, request, ydin_log_count  # noqa: E402

CAST_CTL = ("127.0.0.1", 9302)
IPHONE = ("Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) "
          "Version/18.0 Mobile/15E148 Safari/604.1")
WINDOWS = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0 Safari/537.36"


def gid(key):
    return hashlib.md5(key.encode()).hexdigest()


def psql(sql):
    out = subprocess.run(["su", "postgres", "-c", f"psql -d media -At -F '|' -c \"{sql}\""], capture_output=True, text=True)
    return out.stdout.strip()


def report(b, csrf, event, item, pos_s=0, paused=False, ua=IPHONE, ip="198.51.100.34"):
    st, _, _ = b.api("POST", "/api/playback/report", {"event": event, "itemId": item, "positionTicks": pos_s * 10_000_000,
                                                      "isPaused": paused, "playMethod": "DirectPlay"},
                     csrf=csrf, extra={"User-Agent": ua, "X-Real-Ip": ip})
    return st


def lahes(arvo, odotettu, vara=3):
    """Katseluaika sekunteina: odotettu tai enintään vara s enemmän. age() siirtää aikaa taaksepäin, mutta
    raportti käsitellään vasta psql:n ja pyynnön jälkeen; hitaassa ympäristössä (Macin Rosetta, 2.12.2026) väliin
    kuluu yli puoli sekuntia ja pyöristys antaa +1–2 s. Sama tulos tuotannon beta.67-ohjelmalla: ei regressio."""
    try:
        return odotettu <= int(arvo) <= odotettu + vara
    except (TypeError, ValueError):
        return False


def wait_rows(where, n, timeout=5):
    end = time.time() + timeout
    while time.time() < end:
        if psql(f"select count(*) from katselu where {where}") == str(n):
            return True
        time.sleep(0.15)
    return False


def age(where, seconds):
    """Siirtää viimeisintä raporttia taaksepäin, ikään kuin aikaa olisi kulunut."""
    psql(f"update katselu set last_at = last_at - interval '{seconds} seconds' where {where} and ended_at is null")


def tv(method, path, body=None, token=None, ip="10.20.0.40"):
    h = {"Accept": "application/json", "X-Real-Ip": ip, "User-Agent": "MediaTV/0.1 (Android 9; testi)"}
    if token:
        h["Authorization"] = f"Bearer {token}"
    st, hd, raw = request(CORE, method, path, h, body)
    try:
        js = json.loads(raw) if raw else None
    except ValueError:
        js = None
    return st, js


def main():
    end = time.time() + 30
    while ydin_log_count("Jellyfin valmiina") < 1 and time.time() < end:
        time.sleep(0.3)
    m1, m2, e1, e2 = gid("m1"), gid("m2"), gid("e1"), gid("e2")
    oidc_ctl("/_test/user", {"user": {"sub": "testi-sub-aino", "name": "Aino Testi", "email": "aino@example.test",
                                      "groups": ["role-admin"]}, "reset_sso": True})
    a = Browser()
    a.login()
    st, me, _ = a.api("GET", "/api/me")
    csrf, owner = me["csrf"], me["ownerId"]
    a.api("POST", "/api/session/profile", {"profileId": owner}, csrf=csrf)
    st, libs, _ = a.api("GET", "/api/libraries")
    lib = {l["name"]: l["id"] for l in libs["libraries"]}
    st, child, _ = a.api("POST", "/api/profiles", {"name": "Lapset", "kind": "child", "maxRating": "7",
                                                   "allowedLibraries": [lib["Elokuvat"], lib["Sarjat"]], "avatarColor": "#4caf50"}, csrf=csrf)

    print("T1. Selain kodin ulkopuolelta")
    check("alku 204", report(a, csrf, "start", m1) == 204)
    check("rivi syntyi", wait_rows(f"item_id = '{m1}'", 1))
    row = psql(f"select laji, title, laite_laji, laite, koti, ip, profile_name from katselu where item_id = '{m1}'")
    check("elokuva, nimi Jellyfinistä, Safari iPhone, ulkona, IP lyhennettynä",
          row == "elokuva|Revontulten yö|selain|Safari, iPhone|f|198.51.x.x|Aino Testi", row)
    check("koko IP-osoitetta ei tallennettu", psql("select count(*) from katselu where ip like '%12.34%'") == "0")
    age(f"item_id = '{m1}'", 50)
    report(a, csrf, "progress", m1, 50)
    time.sleep(0.4)
    age(f"item_id = '{m1}'", 40)
    report(a, csrf, "stop", m1, 90)
    time.sleep(0.4)
    row = psql(f"select katsottu_s, kohta_s, ended_at is not null from katselu where item_id = '{m1}'")
    osat = row.split("|")
    check("katseluaika raporttien väleistä (50 + 40 s), kohta ja loppu", len(osat) == 3 and lahes(osat[0], 90) and osat[1:] == ["90", "t"], row)

    print("T2. Lapsiprofiili kotona")
    a.api("POST", "/api/session/profile", {"profileId": child["id"]}, csrf=csrf)
    report(a, csrf, "start", e1, ua=WINDOWS, ip="10.20.0.20")
    wait_rows(f"item_id = '{e1}'", 1)
    age(f"item_id = '{e1}'", 30)
    report(a, csrf, "progress", e1, 30, paused=True, ua=WINDOWS, ip="10.20.0.20")
    time.sleep(0.4)
    age(f"item_id = '{e1}'", 600)
    report(a, csrf, "progress", e1, 30, paused=False, ua=WINDOWS, ip="10.20.0.20")
    time.sleep(0.4)
    age(f"item_id = '{e1}'", 45)
    report(a, csrf, "stop", e1, 75, ua=WINDOWS, ip="10.20.0.20")
    time.sleep(0.4)
    row = psql(f"select laji, title, series_name, season, episode, laite, koti, profile_name, katsottu_s from katselu where item_id = '{e1}'")
    check("jakso sarjan alle, Chrome Windows, kotona, tauko ei kerrytä (30 + 0 + 45 s)",
          row.rsplit("|", 1)[0] == "jakso|Jakso 1|Tunturin tarinat|1|1|Chrome, Windows|t|Lapset" and lahes(row.rsplit("|", 1)[-1], 75), row)
    report(a, csrf, "start", e2, ua=WINDOWS, ip="10.20.0.20")
    wait_rows(f"item_id = '{e2}'", 1)
    age(f"item_id = '{e2}'", 20)
    report(a, csrf, "stop", e2, 20, ua=WINDOWS, ip="10.20.0.20")
    time.sleep(0.4)
    check("lyhyt katselu kirjattu (20 s)", psql(f"select katsottu_s from katselu where item_id = '{e2}'") == "20")
    report(a, csrf, "progress", m2, 10, ua=WINDOWS, ip="10.20.0.20")
    check("väliraportti ilman alkua aloittaa rivin (esim. ytimen uudelleenkäynnistys)", wait_rows(f"item_id = '{m2}'", 1))
    a.api("POST", "/api/session/profile", {"profileId": owner}, csrf=csrf)

    print("T3. Television sovellus")
    st, js = tv("POST", "/api/laite/pariliitos", {"name": "Olohuoneen TV"})
    code, pl = js["code"], js["poll"]
    st, js, _ = a.api("POST", "/api/laite/hyvaksy", {"code": code, "approve": True, "name": "Olohuoneen TV"}, csrf=csrf)
    check("pariliitos hyväksytty", st == 200, (st, js))
    st, js = tv("POST", "/api/laite/pariliitos/tila", {"poll": pl})
    token = js["token"]
    st, _ = tv("POST", "/api/session/profile", {"profileId": child["id"]}, token=token)
    st, _ = tv("POST", "/api/playback/report", {"event": "start", "itemId": e2, "positionTicks": 0, "isPaused": False}, token=token)
    check("televisio raportoi", st == 204, st)
    check("rivi televisiolle", wait_rows("laite_laji = 'tv'", 1))
    row = psql("select laite, koti, ip, profile_name from katselu where laite_laji = 'tv'")
    check("laitteen nimi istunnosta, kotona", row == "Olohuoneen TV|t|10.20.x.x|Lapset", row)
    age("laite_laji = 'tv'", 55)
    tv("POST", "/api/playback/report", {"event": "progress", "itemId": e2, "positionTicks": 55 * 10_000_000, "isPaused": False}, token=token)
    time.sleep(0.4)
    age("laite_laji = 'tv'", 3600)
    tv("POST", "/api/playback/report", {"event": "stop", "itemId": e2, "positionTicks": 110 * 10_000_000, "isPaused": False}, token=token)
    time.sleep(0.4)
    check("raporttien välinen aika enintään 60 s (tunnin aukko ei ole katselua)",
          lahes(psql("select katsottu_s from katselu where laite_laji = 'tv'"), 115), psql("select katsottu_s from katselu where laite_laji = 'tv'"))

    print("T4. Suora TV")
    st, ch, _ = a.api("GET", "/api/livetv/channels")
    tv1 = next(c for c in ch["channels"] if c["number"] == "1")
    st, _, _ = a.api("POST", f"/api/livetv/play/{tv1['id']}", {"caps": {}}, csrf=csrf, extra={"User-Agent": IPHONE, "X-Real-Ip": "198.51.100.34"})
    check("kanava aukesi", st == 200, st)
    check("suora TV kirjattu", wait_rows("laji = 'suora'", 1))
    row = psql("select title, ended_at is not null, laite from katselu where laji = 'suora'")
    check("kanavan nimi, valmis tapahtuma", row == "Yle TV1|t|Safari, iPhone", row)

    print("T5. Cast")
    request(CAST_CTL, "POST", "/_cast/reset", {}, {})
    request(CAST_CTL, "POST", "/_cast/config", {}, {"launch_auth": "allowed", "launch_delay": 0.2, "fail_load": False})
    st, cp, _ = a.api("POST", "/api/cast/olohuone/play", {"itemId": m1}, csrf=csrf)
    check("cast alkoi", st == 200, (st, cp))
    check("cast kirjattu", wait_rows("laite_laji = 'cast'", 1, timeout=8))
    row = psql("select laite, koti, ip is null, title from katselu where laite_laji = 'cast' limit 1")
    check("laite = cast-televisio, kotona, ei IP:tä", row == "Olohuoneen telkkari|t|t|Revontulten yö", row)
    a.api("POST", "/api/cast/olohuone/control", {"action": "stop"}, csrf=csrf)
    time.sleep(0.6)

    print("T6. Ylläpidon näkymä")
    st, s, _ = a.api("GET", "/api/admin/tilastot?jakso=30")
    check("200", st == 200, st)
    y = s["yhteenveto"]
    # Kerrat (≥ 60 s): m1 90 s, e1 75 s, TV e2 115 s, suora 1 → 4. Lyhyt e2 20 s ja m2 eivät ole kertoja.
    check("yhteenveto: 4 kertaa, aika ilman musiikkia", y["kerrat"] == 4 and y["sekunnit"] >= 90 + 75 + 20 + 115, y)
    top = s["katsotuimmat"]
    names = [(r["otsikko"], r["laji"], r["kerrat"]) for r in top]
    check("sarja yhdellä rivillä (2 jaksokertaa)", ("Tunturin tarinat", "sarja", 2) in names, names)
    check("elokuva ja suora TV mukana", ("Revontulten yö", "elokuva", 1) in names and ("Yle TV1", "suora", 1) in names, names)
    sarja = next(r for r in top if r["laji"] == "sarja")
    check("sarjan linkki sarjaan, profiilit", sarja["itemId"] == gid("s1") and sarja["profiilit"] == ["Lapset"], sarja)
    check("kanavalla ei linkkiä", next(r for r in top if r["laji"] == "suora")["itemId"] is None)
    prof = {p["profiili"]: p for p in s["profiilit"]}
    check("profiileittain", prof.get("Lapset", {}).get("kerrat") == 2 and prof.get("Aino Testi", {}).get("kerrat") == 2
          and prof["Lapset"]["tili"] == "Aino Testi", s["profiilit"])
    dev = {d["laite"]: d for d in s["laitteet"]}
    check("laitteittain: kotona ja ulkona", dev.get("Safari, iPhone", {}).get("ulkona") == 2 and dev.get("Chrome, Windows", {}).get("kotona") == 3
          and dev.get("Olohuoneen TV", {}).get("laji") == "tv" and dev.get("Olohuoneen telkkari", {}).get("laji") == "cast", dev)
    tl = s["aikajana"]
    check("aikajana uusin ensin, jaksolla tarkenne", tl and tl[-1]["otsikko"] == "Revontulten yö"
          and any(e["tarkenne"] == "K1 J1 · Jakso 1" and e["otsikko"] == "Tunturin tarinat" for e in tl), [e["otsikko"] for e in tl])
    check("IP vain lyhennettynä", {e["ip"] for e in tl} <= {"198.51.x.x", "10.20.x.x", None}, {e["ip"] for e in tl})
    check("säilytystiedot", s["tallennus"]["ipPaivaa"] == 90 and s["tallennus"]["tapahtumiaKk"] == 12 and s["tallennus"]["alkaen"], s["tallennus"])
    st, _, _ = a.api("GET", "/api/admin/tilastot?jakso=14")
    check("tuntematon jakso 400", st == 400, st)
    a.api("POST", "/api/session/profile", {"profileId": child["id"]}, csrf=csrf)
    st, _, _ = a.api("GET", "/api/admin/tilastot")
    check("ylläpitäjätilin lapsiprofiili: 403", st == 403, st)
    a.api("POST", "/api/session/profile", {"profileId": owner}, csrf=csrf)
    st, _ = tv("GET", "/api/admin/tilastot", token=token)
    check("televisio: 403", st == 403, st)
    oidc_ctl("/_test/user", {"user": {"sub": "testi-sub-onni", "name": "Onni Testi", "email": "onni@example.test",
                                      "groups": ["role-user"]}, "reset_sso": True})
    j = Browser()
    j.login()
    st, jme, _ = j.api("GET", "/api/me")
    j.api("POST", "/api/session/profile", {"profileId": jme["ownerId"]}, csrf=jme["csrf"])
    st, _, _ = j.api("GET", "/api/admin/tilastot")
    check("tavallinen tili: 403", st == 403, st)

    print("T7. Jellyfinin aiempi historia")
    uid = psql(f"select jf_user_id from profile where id = '{child['id']}'")
    jf_ctl("/_test/userdata", {"user": uid, "id": m1, "fields": {"Played": True, "PlayCount": 3, "LastPlayedDate": "2026-05-01T18:00:00.0000000Z"}})
    jf_ctl("/_test/userdata", {"user": uid, "id": e1, "fields": {"Played": True, "PlayCount": 1, "LastPlayedDate": "2026-06-01T18:00:00.0000000Z"}})
    st, h, _ = a.api("GET", "/api/admin/tilastot/historia")
    hp = {p["profiili"]: p for p in h["profiilit"]} if st == 200 else {}
    # Testi-Jellyfin merkitsee katsotuksi myös testin aiemmat loppuun asti katsotut (m1 Ainolle, e1 ja e2 Lapsille).
    check("profiileittain katsotut", hp.get("Lapset", {}).get("elokuvia") == 1 and hp["Lapset"]["jaksoja"] == 2
          and hp["Lapset"]["viimeisin"] == "Tunturin tarinat" and hp.get("Aino Testi", {}).get("elokuvia") == 1, h)
    check("katsotuimmat kertoineen (3 + 1)", h["katsotuimmat"][0]["otsikko"] == "Revontulten yö" and h["katsotuimmat"][0]["kerrat"] == 4
          and h["katsotuimmat"][0]["profiilit"] == ["Aino Testi", "Lapset"], h["katsotuimmat"])

    print("T8. Säilytys")
    psql("insert into katselu (account_id, profile_id, profile_name, session_id, item_id, laji, title, laite_laji, laite, koti, ip,"
         " started_at, last_at, ended_at, katsottu_s) select account_id, id, name, gen_random_uuid(), 'vanha1', 'elokuva',"
         " 'Vanha elokuva', 'selain', 'Firefox, Linux', false, '198.51.x.x', now() - interval '100 days', now() - interval '100 days',"
         f" now() - interval '100 days', 600 from profile where id = '{owner}'")
    psql("insert into katselu (account_id, profile_id, profile_name, session_id, item_id, laji, title, laite_laji, laite, koti, ip,"
         " started_at, last_at, ended_at, katsottu_s) select account_id, id, name, gen_random_uuid(), 'muinainen', 'elokuva',"
         " 'Muinainen elokuva', 'selain', 'Firefox, Linux', true, null, now() - interval '14 months', now() - interval '14 months',"
         f" now() - interval '14 months', 3600 from profile where id = '{owner}'")
    env = dict(os.environ, DEPLEX_STATS_CLEANUP_DELAY_S="1")
    out = subprocess.run(["sh", "tools/testi/kaynnista.sh", "vain-ydin"], cwd=os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."),
                         capture_output=True, text=True, env=env)
    check("ydin uudelleen", "ydin valmis" in out.stdout, out.stdout[-200:])
    end = time.time() + 8
    while ydin_log_count("katseluloki siivottu") < 1 and time.time() < end:
        time.sleep(0.2)
    check("siivous lokissa", ydin_log_count("katseluloki siivottu") >= 1)
    check("100 vrk vanhan IP poistettu, tapahtuma säilyy", psql("select coalesce(ip, '-') from katselu where item_id = 'vanha1'") == "-")
    check("tuoreiden IP säilyy", psql("select count(*) from katselu where ip = '198.51.x.x'") != "0")
    check("14 kk vanha tapahtuma poistettu", psql("select count(*) from katselu where item_id = 'muinainen'") == "0")
    check("kuukausikooste", psql("select kerrat, sekunnit, tapahtumat, kotona from katselu_kuukausi where item_id = 'muinainen'") == "1|3600|1|1")
    st, s, _ = a.api("GET", "/api/admin/tilastot?jakso=kaikki")
    names = [r["otsikko"] for r in s["katsotuimmat"]] if st == 200 else []
    check("kaikki: koosteet mukana", "Muinainen elokuva" in names and "Vanha elokuva" in names, names)
    st, s30, _ = a.api("GET", "/api/admin/tilastot?jakso=30")
    check("30 pv: ei vanhoja", "Muinainen elokuva" not in [r["otsikko"] for r in s30["katsotuimmat"]]
          and "Vanha elokuva" not in [r["otsikko"] for r in s30["katsotuimmat"]])

    print("T9. Profiilin poisto")
    before = psql(f"select count(*) from katselu where profile_id = '{child['id']}'")
    st, _, _ = a.api("DELETE", f"/api/profiles/{child['id']}", csrf=csrf)
    check("profiili poistettu", st in (200, 204), st)
    check("profiilin katseluhistoria poistettu", before != "0" and psql("select count(*) from katselu where profile_name = 'Lapset'") == "0", before)

    print("T10. Selaimen etätoisto (beta.38)")
    def report_remote(event, etalaite, item="etak1", pos=0):
        return a.api("POST", "/api/playback/report", {"event": event, "itemId": item, "positionTicks": pos * 10_000_000,
                                                      "isPaused": False, "playMethod": "DirectPlay", "etalaite": etalaite},
                     csrf=csrf, extra={"User-Agent": IPHONE, "X-Real-Ip": "198.51.100.34"})[0]
    check("raportti etalaite hyväksytään", report_remote("start", "AirPlay", item=m1) == 204)
    check("etätoisto kirjattu", wait_rows("laite = 'AirPlay (selaimesta)'", 1))
    row = psql("select laite_laji, koti, ip from katselu where laite = 'AirPlay (selaimesta)' limit 1")
    check("laji cast, ulkona, IP lyhennettynä", row == "cast|f|198.51.x.x", row)
    report_remote("stop", "AirPlay", item=m1, pos=5)
    check("tuntematon etalaite → selain", report_remote("start", "<b>x</b>", item=m2) == 204
          and wait_rows("item_id = '" + m2 + "' and laite = 'Safari, iPhone' and ended_at is null", 1), psql("select laite from katselu where item_id = '" + m2 + "'"))
    report_remote("stop", None, item=m2, pos=5)
    check("ei vapaata tekstiä laitteeksi", psql("select count(*) from katselu where laite like '%<%'") == "0")
    # Yleisin tapaus: toisto alkaa puhelimessa ja laite valitaan kesken; väliraportti siirtää rivin.
    check("alku selaimessa", report_remote("start", None, item=m1) == 204 and wait_rows("item_id = '" + m1 + "' and ended_at is null and laite = 'Safari, iPhone'", 1))
    report_remote("progress", "Cast", item=m1, pos=3)
    check("väliraportti siirtää rivin cast-laitteelle", wait_rows("item_id = '" + m1 + "' and ended_at is null and laite = 'Cast (selaimesta)' and laite_laji = 'cast'", 1),
          psql("select laite, laite_laji from katselu where item_id = '" + m1 + "' and ended_at is null"))
    report_remote("progress", None, item=m1, pos=6)
    check("takaisin selaimeen ei siirretä", psql("select laite from katselu where item_id = '" + m1 + "' and ended_at is null") == "Cast (selaimesta)")
    report_remote("stop", "Cast", item=m1, pos=9)

    print()
    if FAILS:
        print(f"VIRHEITÄ {len(FAILS)}: {FAILS}")
        sys.exit(1)
    print("Kaikki tilastotestit OK")


if __name__ == "__main__":
    main()
