#!/usr/bin/env python3
"""Kirjastoon tulo ennen Jellyfinin skannausta (beta.22.1, 31.10.2026 "Apocalipsis Z").

Seerr merkitsee median saatavaksi, kun Radarr on tuonut tiedoston. Jellyfin näkee sen vasta kirjaston
skannauksessa (reaaliaikainen seuranta pois, ajastettu skannaus klo 04.30).

  K1. Saatavilla Seerrissä, ei Jellyfinissä: Elokuvat-kirjaston skannaus (uudet tiedostot, ei korvausta),
      yksi skannaus kahdelle elokuvalle; ei vielä Matrix-viestiä eikä Median ilmoitusta
  K2. Taustakierros herää skannauksen jälkeen (ei 10 min): kohde löytyy, Matrix-viesti Katso-linkillä,
      Median ilmoitus linkillä; ei uutta skannausta 15 minuuttiin
  K3. Kohde ei löydy 6 tunnissa: viesti ja ilmoitus ilman linkkiä; ei skannausta tunnin jälkeen
  K4. Sarja: Sarjat-kirjaston skannaus (oma väli), sarja löytyy
  K5. Kirjasto löytyy heti: ei skannausta (beta.21:n kulku ennallaan)
Ytimelle DEPLEX_WISH_FIRST_SYNC_S=1 ja DEPLEX_WISH_RECHECK_S=2 (aja_testit.sh). Ajetaan puhtaaseen tietokantaan.
"""
import hashlib
import os
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import FAILS, Browser, check, jf_ctl, jf_state, ydin_log_count  # noqa: E402
from matrix_testi import login_owner, mx, mx_ctl, psql, seerr_ctl, user, wait_messages, wish  # noqa: E402


def gid(key):
    return hashlib.md5(key.encode()).hexdigest()


def lib_ids():
    return {f["Name"]: f["ItemId"] for f in jf_state()["folders"].values()}


def refreshes(lib):
    return [r for r in jf_state()["item_refreshes"] if r["id"] == lib]


def approve(a, me, tmdb):
    st, lst, _ = a.api("GET", "/api/admin/toiveet?tila=odottaa")
    ids = [w["id"] for w in lst["wishes"] if w["tmdbId"] == tmdb]
    st, js, _ = a.api("POST", f"/api/admin/toiveet/{ids[0]}/hyvaksy", {}, csrf=me["csrf"])
    return st


def notice(b, tmdb):
    st, js, _ = b.api("GET", "/api/toiveet/ilmoitukset")
    return next((n for n in js["notices"] if n["tmdbId"] == tmdb), None)


def wait_sql(sql, want, timeout=8):
    end = time.time() + timeout
    while time.time() < end:
        if psql(sql) == want:
            return True
        time.sleep(0.2)
    return psql(sql) == want


def main():
    end = time.time() + 30
    while ydin_log_count("Jellyfin valmiina") < 1 and time.time() < end:
        time.sleep(0.3)
    seerr_ctl("/_test/reset", {})
    mx_ctl("/_test/reset", {})
    m2, s1 = gid("m2"), gid("s1")
    libs = lib_ids()
    elokuvat, sarjat = libs["Elokuvat"], libs["Sarjat"]
    before = len(jf_state()["item_refreshes"])

    user("testi-sub-aino", "Aino Testi", "aino@example.test", ["role-admin"], matrix="aino")
    a = Browser()
    me = login_owner(a)
    user("testi-sub-onni", "Onni Testi", "onni@example.test", ["role-user"], matrix="onni")
    j = Browser()
    jme = login_owner(j)
    for tmdb in (1001, 3201):
        wish(j, jme, tmdb)
        check(f"toive {tmdb} hyväksytty", approve(a, me, tmdb) == 200)

    # 0.40.2: taustakierroksen ensimmäinen synkronointi (DEPLEX_WISH_FIRST_SYNC_S=1) ehdittävä ohi ennen K1:tä. Muuten
    # se osui joskus samaan hetkeen ylläpitolistan skannauksen kanssa ja lähetti viestin ennen K2:ta (testin ajoitus).
    time.sleep(2)
    print("K1. Saatavilla Seerrissä, ei vielä Jellyfinissä")
    jf_ctl("/_test/on-refresh", {"lib": "Elokuvat", "id": m2, "fields": {"ProviderIds": {"Tmdb": "1001"}}})
    seerr_ctl("/_test/media", {"key": "movie:1001", "status": 5})
    seerr_ctl("/_test/media", {"key": "movie:3201", "status": 5})
    a.api("GET", "/api/admin/toiveet?tila=kirjastossa")
    check("tila kirjastossa, ei kohdetta",
          psql("select string_agg(status || ':' || coalesce(item_id, '-'), ',' order by tmdb_id) from toive") == "kirjastossa:-,kirjastossa:-")
    refs = refreshes(elokuvat)
    check("yksi Elokuvat-kirjaston skannaus kahdelle elokuvalle", len(refs) == 1, jf_state()["item_refreshes"][before:])
    q = refs[0]["q"] if refs else {}
    check("uudet tiedostot, olemassa olevaa ei korvata",
          q.get("recursive") == "true" or q.get("Recursive") == "true", q)
    check("tila Default, ei korvausta", {k.lower(): v for k, v in q.items()}.get("metadatarefreshmode") == "Default"
          and {k.lower(): v for k, v in q.items()}.get("replaceallmetadata") == "false", q)
    check("ei Sarjat-skannausta", refreshes(sarjat) == [])
    check("lokissa skannaus", ydin_log_count("kirjaston skannaus käynnistetty") == 1)
    time.sleep(0.5)
    check("ei vielä Matrix-viestiä", len(mx()["messages"]) == 0, [m["content"]["body"] for m in mx()["messages"]])
    check("ei vielä Median ilmoitusta", notice(j, 1001) is None and notice(j, 3201) is None)

    print("K2. Taustakierros skannauksen jälkeen")
    s = wait_messages(1, timeout=10)
    link = f"http://localhost:8080/kohde/{m2}"
    bodies = [m["content"]["body"] for m in s["messages"]]
    check("viesti Katso-linkillä ilman ylläpitolistan avaamista",
          bodies == [f"Nyt katsottavissa: Toivottu elokuva (2023)\nToivoja: Onni Testi\nKatso: {link}"], bodies)
    check("kohde tallennettu", psql("select item_id from toive where tmdb_id = 1001") == m2)
    n = notice(j, 1001)
    check("Median ilmoitus linkillä", n is not None and (n["itemId"] or "").replace("-", "") == m2, n)
    check("3201 odottaa yhä", notice(j, 3201) is None and psql("select coalesce(matrix_sent_status, '-') from toive where tmdb_id = 3201") == "-")
    a.api("GET", "/api/admin/toiveet?tila=kirjastossa")
    check("ei uutta skannausta 15 minuuttiin", len(refreshes(elokuvat)) == 1, len(refreshes(elokuvat)))

    print("K3. Kohde ei löydy 6 tunnissa")
    psql("update toive set available_at = now() - interval '7 hours' where tmdb_id = 3201")
    a.api("GET", "/api/admin/toiveet?tila=kirjastossa")
    s = wait_messages(2)
    last = s["messages"][-1]["content"]["body"] if len(s["messages"]) == 2 else ""
    check("viesti ilman linkkiä", last.startswith("Nyt katsottavissa: TMDb 3201") and "Katso" not in last, last)
    n = notice(j, 3201)
    check("Median ilmoitus ilman linkkiä", n is not None and n["itemId"] is None, n)
    check("ei skannausta tunnin jälkeen", len(refreshes(elokuvat)) == 1, len(refreshes(elokuvat)))

    print("K4. Sarja")
    wish(j, jme, 2002, kind="series")
    check("sarjatoive hyväksytty", approve(a, me, 2002) == 200)
    jf_ctl("/_test/on-refresh", {"lib": "Sarjat", "id": s1, "fields": {"ProviderIds": {"Tmdb": "2002"}}})
    seerr_ctl("/_test/media", {"key": "tv:2002", "status": 5})
    a.api("GET", "/api/admin/toiveet?tila=kirjastossa")
    check("Sarjat-kirjaston skannaus (oma väli)", len(refreshes(sarjat)) == 1 and len(refreshes(elokuvat)) == 1,
          jf_state()["item_refreshes"][before:])
    check("sarja löytyy taustakierroksella", wait_sql("select coalesce(item_id, '-') from toive where tmdb_id = 2002", s1, timeout=10))
    s = wait_messages(3)
    check("sarjan viesti linkillä", len(s["messages"]) == 3 and s["messages"][2]["content"]["body"].endswith(f"/kohde/{s1}"),
          [m["content"]["body"] for m in s["messages"]])

    print("K5. Kohde löytyy heti")
    wish(j, jme, 3202)
    approve(a, me, 3202)
    jf_ctl("/_test/patch", {"id": gid("m3"), "fields": {"ProviderIds": {"Tmdb": "3202"}}})
    seerr_ctl("/_test/media", {"key": "movie:3202", "status": 5})
    count = len(jf_state()["item_refreshes"])
    a.api("GET", "/api/admin/toiveet?tila=kirjastossa")
    check("kohde heti, ei skannausta", psql("select coalesce(item_id, '-') from toive where tmdb_id = 3202") == gid("m3")
          and len(jf_state()["item_refreshes"]) == count)
    check("ei varoituksia skannauksesta", ydin_log_count("kirjaston skannaus ei käynnistynyt") == 0)

    print()
    if FAILS:
        print(f"EPÄONNISTUI: {len(FAILS)}")
        for f in FAILS:
            print("  -", f)
        sys.exit(1)
    print("KAIKKI OK")


if __name__ == "__main__":
    main()
