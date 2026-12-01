#!/usr/bin/env python3
"""Tekstitysten hash-täsmäys ja automaattinen täyttö (beta.40, 4.11.2026), rajapintatesti testipalvelimia vasten.

  H1. Haku tiivisteellä: ydin lukee tiedoston kaksi 64 kt:n palaa Range-pyynnöillä, hakee `moviehash`-parametrilla,
      täsmäävä saa merkinnän (fileMatch) ja tulee ensimmäiseksi luotetusta huolimatta
  H2. Tiiviste muistetaan: toinen haku (toinen kieli) ei lue tiedostoa uudelleen
  H3. Täsmäävä, jota tavallisessa haussa ei ollut, lisätään listaan
  H4. Jos rajapinta ei kerro täsmäyksestä (lippu puuttuu), mitään ei merkitä täsmääväksi
  H5. Jos Jellyfin ei anna palaa (Range sivuutettu tai virhe), haku toimii ilman merkintöjä
  A1. Kuiva-ajo (DEPLEX_SUBTITLES_AUTO=dry): hakee ja kirjaa osumat, ei lataa mitään, ei lisää mitään;
      suomen jo omistava elokuva ohitetaan; ylläpidon kortti näyttää tilan
  A2. Täyttö (on): lataa vain täsmäävän, päiväkatto pysäyttää, lisäys näkyy Jellyfinissä ja listassa
  A3. Jatko: katon noston jälkeen seuraava; "ei löytynyt" ei haeta uudelleen
  A4. Poisto: kuka tahansa aikuisprofiili saa poistaa täyttötyön lisäämän; poistettua ei lisätä uudelleen
Ajetaan puhtaaseen tietokantaan (aja_testit.sh).
"""
import hashlib
import json
import os
import subprocess
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import api_testi  # noqa: E402
from api_testi import FAILS, check, jf_ctl, request, ydin_log_count  # noqa: E402
from toisto_testi import login, restart_core  # noqa: E402

OS = ("127.0.0.1", 9900)
JF = ("127.0.0.1", 9200)
FILE_SIZE = 200_000


def gid(key):
    return hashlib.md5(key.encode()).hexdigest()


def os_state():
    return json.loads(request(OS, "GET", "/_test/state")[2])


def os_set(**kw):
    return json.loads(request(OS, "POST", "/_test/set", {}, kw)[2])


def jf_subs(**kw):
    return json.loads(request(JF, "POST", "/_test/subtitles", {}, kw)[2])


def psql(sql):
    out = subprocess.run(["psql", "-h", "127.0.0.1", "-U", "media", "-d", "media", "-At", "-c", sql],
                         capture_output=True, text=True, env={**os.environ, "PGPASSWORD": "kehitys"})
    return out.stdout.strip()


def video_bytes(iid, start, end):
    seed = int(iid[:4], 16)
    return bytes(((i * 131 + seed) & 0xFF) for i in range(start, end + 1))


def oshash(iid):
    """OpenSubtitlesin tiiviste: koko + 64-bittiset little-endian-sanat ensimmäisestä ja viimeisestä 64 kt:sta."""
    h = FILE_SIZE
    for buf in (video_bytes(iid, 0, 65535), video_bytes(iid, FILE_SIZE - 65536, FILE_SIZE - 1)):
        for i in range(0, len(buf), 8):
            h = (h + int.from_bytes(buf[i:i + 8], "little")) & (2 ** 64 - 1)
    return "%016x" % h


def hash_searches(h):
    return [s for s in os_state()["searches"] if s["params"].get("moviehash") == h]


def wait_for(fn, seconds=40, step=0.4):
    end = time.time() + seconds
    while time.time() < end:
        v = fn()
        if v:
            return v
        time.sleep(step)
    return fn()


def main():
    end = time.time() + 30
    while ydin_log_count("Jellyfin valmiina") < 1 and time.time() < end:
        time.sleep(0.3)
    m1, m2, m3, m4 = gid("m1"), gid("m2"), gid("m3"), gid("m4")
    os_set(reset=True)
    jf_subs(reset=True, hash_mode="ok")
    # m1 = webm (mockissa suomenkielinen tekstitys valmiina), m2–m4 = avi (ei tekstityksiä)
    for iid in (m1, m2, m3, m4):
        jf_ctl("/_test/patch", {"id": iid, "fields": {"ProviderIds": {"Tmdb": "9001"}}})
    for iid in (m3, m4):
        jf_ctl("/_test/patch", {"id": iid, "fields": {"Media": "avi", "Container": "avi"}})
    a, me = login("testi-hash-aino", "Aino Testi", ["role-admin"])
    csrf = me["csrf"]
    st, _, _ = a.api("POST", "/api/session/profile", {"profileId": me["ownerId"]}, csrf=csrf)
    check("pääprofiili valittu", st == 200, st)

    print("H1. Haku tiivisteellä")
    h1 = oshash(m1)
    os_set(hash_map={h1: [[1002, 500, False, False]]})
    st, js, _ = a.api("GET", f"/api/items/{m1}/tekstitykset/haku?kieli=fin")
    res = (js or {}).get("results", [])
    ids = [r["id"] for r in res]
    check("haku 200, täsmäävä 1002 ensimmäisenä luotetusta 1001:stä huolimatta", st == 200 and ids[:2] == ["1002", "1001"], (st, ids))
    check("vain 1002 on fileMatch", [r["id"] for r in res if r["fileMatch"]] == ["1002"] and js["fileHash"] is True, res)
    # beta.41: tiedoston nimi (vain nimi, ei kansiota) mukana vastauksessa; mockin m1:n polku on /media/elokuvat/Revontulten yö.mkv.
    check("beta.41: fileName = tiedoston nimi ilman kansiota", js.get("fileName") == "Revontulten yö.mkv", js.get("fileName"))
    check("beta.41: kansiopolkua ei vuoda vastaukseen", "/media" not in json.dumps(js, ensure_ascii=False), js)
    reads = jf_subs()["hash_reads"]
    check("Jellyfinistä luettiin kaksi palaa Range-pyynnöin (alku ja loppu)",
          [r["range"] for r in reads] == ["bytes=0-65535", f"bytes={FILE_SIZE - 65536}-{FILE_SIZE - 1}"] and all(r["id"] == m1 for r in reads), reads)
    hs = hash_searches(h1)
    check("OpenSubtitlesille tiivistehaku: moviehash, moviehash_match=only, languages=fi, ei tmdb_id:tä",
          len(hs) == 1 and hs[0]["params"].get("moviehash_match") == "only" and hs[0]["params"].get("languages") == "fi"
          and "tmdb_id" not in hs[0]["params"], hs)
    keys = [k for k, _ in (kv.split("=", 1) for kv in hs[0]["query"].split("&"))]
    check("tiivistehaun parametrit aakkosjärjestyksessä", keys == sorted(keys), keys)
    check("tiiviste kannassa (koko ja arvo)", psql(f"select size || ' ' || hash from tekstitys_tiiviste where item_id = '{m1}'") == f"{FILE_SIZE} {h1}")
    st, js2, _ = a.api("GET", f"/api/items/{m1}/tekstitykset/haku?kieli=fin")
    check("sama haku uudelleen: välimuistista, täsmäys säilyy", st == 200 and js2["cached"] is True and js2["results"][0]["fileMatch"] is True, js2)
    check("välimuistihaku ei tehnyt uusia pyyntöjä", len(os_state()["searches"]) == 2 and len(jf_subs()["hash_reads"]) == 2)

    print("H2. Tiiviste muistetaan")
    st, js3, _ = a.api("GET", f"/api/items/{m1}/tekstitykset/haku?kieli=eng")
    check("englanti: oma haku, tiedostoa ei luettu uudelleen", st == 200 and len(jf_subs()["hash_reads"]) == 2, (st, jf_subs()["hash_reads"]))
    check("englannin tulokset: 1002 yhä täsmäävä", st == 200 and [r["id"] for r in js3["results"] if r["fileMatch"]] == ["1002"], js3)

    print("H3. Täsmäävä, jota tavallisessa haussa ei ollut")
    os_set(hash_map={h1: [[2001, 70, True, False]]})
    st, js4, _ = a.api("GET", f"/api/items/{m1}/tekstitykset/haku?kieli=swe")
    r4 = (js4 or {}).get("results", [])
    check("ruotsi: tiivistehaku tuo 2001:n täsmäävänä ja se on listan ensimmäinen (tavallisessa haussa sitä ei ollut)",
          st == 200 and [(r["id"], r["fileMatch"]) for r in r4][:1] == [("2001", True)] and not any(r["fileMatch"] for r in r4[1:]), (st, r4))

    print("H4. Rajapinta ei kerro täsmäyksestä")
    os_set(no_match_flag=True, hash_map={h1: [[1002, 500, False, False]]})
    st, js5, _ = a.api("GET", f"/api/items/{m1}/tekstitykset/haku?kieli=deu")
    check("lippu puuttuu: mitään ei merkitä täsmääväksi eikä hakutuloksiin lisätä (ei väärää varmuutta)",
          st == 200 and not any(r["fileMatch"] for r in js5["results"]) and [r["id"] for r in js5["results"]] == ["1002"], (st, js5))
    os_set(no_match_flag=False)

    print("H5. Jellyfin ei anna tiedoston paloja")
    jf_subs(hash_mode="no_range")
    h2 = oshash(m2)
    os_set(hash_map={h2: [[1002, 500, False, False]]})
    n_searches = len(os_state()["searches"])
    st, js6, _ = a.api("GET", f"/api/items/{m2}/tekstitykset/haku?kieli=fin")
    check("Range sivuutettu (200): haku toimii, ei täsmäysmerkintöjä, fileHash false",
          st == 200 and js6["fileHash"] is False and not any(r["fileMatch"] for r in js6["results"]), (st, js6))
    check("tiivistettä ei kirjattu kantaan", psql(f"select count(*) from tekstitys_tiiviste where item_id = '{m2}'") == "0")
    check("tiivistehakua ei tehty", len(hash_searches(h2)) == 0)
    jf_subs(hash_mode="error")
    st, js7, _ = a.api("GET", f"/api/items/{m2}/tekstitykset/haku?kieli=eng")
    check("Jellyfinin virhe (500): haku toimii yhä", st == 200 and js7["fileHash"] is False, (st, js7))
    jf_subs(hash_mode="ok")
    st, js8, _ = a.api("GET", f"/api/items/{m2}/tekstitykset/haku?kieli=nld")
    check("Jellyfin taas kunnossa: tiiviste lasketaan ja kirjataan", st == 200 and js8["fileHash"] is True
          and psql(f"select hash from tekstitys_tiiviste where item_id = '{m2}'") == h2, (st, js8))
    check("tuore haku kirjautui hakuihin (nopeusraja laskee tiivistehaut mukaan)", len(os_state()["searches"]) > n_searches)

    # ------------------------------------------------------------------ täyttö
    os.environ["DEPLEX_SUBTITLES_AUTO"] = "dry"
    os.environ["DEPLEX_SUBTITLES_AUTO_PACE_MS"] = "0"
    os.environ["DEPLEX_SUBTITLES_AUTO_RESERVE"] = "0"
    os.environ["DEPLEX_SUBTITLES_AUTO_PER_DAY"] = "1"
    h3, h4 = oshash(m3), oshash(m4)
    os_set(reset=True)
    os_set(hash_map={h2: [[1002, 900, False, True], [1001, 800, True, False]], h3: [[1002, 100, False, False]]})
    jf_subs(reset=True)
    check("ydin uudelleen kuiva-ajolla", restart_core())

    print("A1. Kuiva-ajo")
    done = wait_for(lambda: psql("select count(*) from tekstitys_auto where status in ('osuma', 'ei_loytynyt')") == "3")
    check("kolme elokuvaa käsitelty (m2, m3 osuma; m4 ei löytynyt)", done, psql("select item_id, status from tekstitys_auto"))
    rows = {r.split("|")[0]: r.split("|")[1:] for r in psql("select item_id, status, mode, provider_file from tekstitys_auto order by item_id").split("\n") if r}
    check("m2: osuma, paras = ei kuulovammaisille + luotettu (1001), tila dry", rows.get(m2) == ["osuma", "dry", "1001"], rows.get(m2))
    check("m3: osuma 1002", rows.get(m3) == ["osuma", "dry", "1002"], rows.get(m3))
    check("m4: ei löytynyt", rows.get(m4, [""])[0] == "ei_loytynyt", rows.get(m4))
    check("m1 (suomi jo valmiina) ohitettu: ei riviä", m1 not in rows, rows)
    check("kuiva-ajo ei ladannut mitään eikä lisännyt", len(os_state()["downloads"]) == 0
          and psql("select count(*) from tekstitys_lisays") == "0" and not jf_subs()["uploads"], (os_state()["downloads"], jf_subs()["uploads"]))
    check("täyttö hakee vain tiivisteellä (ei tmdb_id-hakuja)", all(s["params"].get("moviehash") for s in os_state()["searches"]), os_state()["searches"][:3])
    st, adm, _ = a.api("GET", "/api/admin/liitannaiset")
    auto = (adm or {}).get("subtitles", {}).get("auto", {})
    check("ylläpidon kortti: tila dry, kaksi osumaa, yksi ei löytynyt", st == 200 and auto.get("mode") == "dry"
          and auto.get("status", {}).get("osuma") == 2 and auto.get("status", {}).get("ei_loytynyt") == 1 and auto.get("added24h") == 0, (st, auto))
    time.sleep(3)
    check("kuiva-ajo ei hae samoja uudelleen (tuore tulos)", len(hash_searches(h3)) == 1 and len(hash_searches(h4)) == 1,
          (len(hash_searches(h3)), len(hash_searches(h4))))

    print("A2. Täyttö (on), päiväkatto 1")
    os.environ["DEPLEX_SUBTITLES_AUTO"] = "on"
    check("ydin uudelleen täytöllä", restart_core())
    added = wait_for(lambda: psql("select count(*) from tekstitys_lisays where source = 'automaatti'") == "1")
    check("täsmälleen yksi tekstitys lisätty (päiväkatto 1)", added, psql("select source, count(*) from tekstitys_lisays group by source"))
    time.sleep(4)
    check("katto pitää: yhä yksi, yksi lataus", psql("select count(*) from tekstitys_lisays where source = 'automaatti'") == "1" and len(os_state()["downloads"]) == 1,
          (psql("select count(*) from tekstitys_lisays"), os_state()["downloads"]))
    r = psql("select item_id, language, source, provider_file, profile_name, account_id is null and profile_id is null from tekstitys_lisays where source = 'automaatti'").split("|")
    check("rivi: m2, fin, automaatti, tiedosto 1001, ei tiliä eikä profiilia", r[:5] == [m2, "fin", "automaatti", "1001", "automaattinen täyttö"] and r[5] == "t", r)
    check("OpenSubtitlesilta ladattiin 1001", os_state()["downloads"][0]["file_id"] == 1001, os_state()["downloads"])
    up = jf_subs()["uploads"].get(m2, [])
    check("Jellyfiniin lähti yksi suomenkielinen SRT", len(up) == 1 and up[0]["lang"] == "fin" and up[0]["format"] == "srt" and up[0]["bytes"] > 0, up)
    check("m2: täyttömuisti 'lisatty', m3 yhä 'osuma'", psql(f"select status from tekstitys_auto where item_id = '{m2}'") == "lisatty"
          and psql(f"select status from tekstitys_auto where item_id = '{m3}'") == "osuma")
    st, adm, _ = a.api("GET", "/api/admin/liitannaiset")
    auto = (adm or {}).get("subtitles", {}).get("auto", {})
    check("kortti: tila on, lisätty 24 h 1", auto.get("mode") == "on" and auto.get("added24h") == 1 and auto.get("status", {}).get("lisatty") == 1, auto)
    st, lst, _ = a.api("GET", f"/api/items/{m2}/tekstitykset")
    ad = (lst or {}).get("added", [])
    check("lista näyttää täyttötyön lisäämän, joka voidaan poistaa", len(ad) == 1 and ad[0]["source"] == "automaatti" and ad[0]["addedBy"] == "automaattinen täyttö"
          and ad[0]["canDelete"] is True and ad[0]["mine"] is False, ad)
    check("käsin lisäämisen palvelinraja ei kulunut täytöstä", (lst or {}).get("quota", {}).get("serverLeft") == 6, (lst or {}).get("quota"))

    print("A3. Jatko, kun katto nousee")
    os.environ["DEPLEX_SUBTITLES_AUTO_PER_DAY"] = "10"
    check("ydin uudelleen suuremmalla katolla", restart_core())
    added = wait_for(lambda: psql("select count(*) from tekstitys_lisays where source = 'automaatti'") == "2")
    check("m3 lisättiin", added and psql(f"select count(*) from tekstitys_lisays where item_id = '{m3}' and source = 'automaatti'") == "1",
          psql("select item_id, status from tekstitys_auto"))
    time.sleep(3)
    check("m2:ta ei lisätty uudelleen, lataukset 2", len(os_state()["downloads"]) == 2, os_state()["downloads"])
    check("m4 ('ei löytynyt', tuore) ei haettu uudelleen", len(hash_searches(h4)) == 1, len(hash_searches(h4)))

    print("A4. Poisto")
    b, me2 = login("testi-hash-b", "Toinen Aikuinen", ["role-user"])
    b.api("POST", "/api/session/profile", {"profileId": me2["ownerId"]}, csrf=me2["csrf"])
    st, lst, _ = b.api("GET", f"/api/items/{m3}/tekstitykset")
    ad = (lst or {}).get("added", [])
    check("toinen aikuinen näkee täyttötyön lisäämän ja saa poistaa sen", st == 200 and len(ad) == 1 and ad[0]["canDelete"] is True, (st, ad))
    st, js, _ = b.api("DELETE", f"/api/items/{m3}/tekstitykset/{ad[0]['id']}", csrf=me2["csrf"])
    check("poisto 200", st == 200 and js.get("status") == "deleted", (st, js))
    check("täyttömuisti: m3 'poistettu'", psql(f"select status from tekstitys_auto where item_id = '{m3}'") == "poistettu")
    check("Jellyfinistä poistui (ei m3:n latauksia jäljellä)", not jf_subs()["uploads"].get(m3), jf_subs()["uploads"].get(m3))
    dl_before = len(os_state()["downloads"])
    time.sleep(6)
    check("poistettua ei lisätä uudelleen (seuraavalla kierroksella)", len(os_state()["downloads"]) == dl_before
          and psql(f"select count(*) from tekstitys_lisays where item_id = '{m3}' and deleted_at is null") == "0", (dl_before, os_state()["downloads"]))

    for k in ("DEPLEX_SUBTITLES_AUTO", "DEPLEX_SUBTITLES_AUTO_PACE_MS", "DEPLEX_SUBTITLES_AUTO_RESERVE", "DEPLEX_SUBTITLES_AUTO_PER_DAY"):
        os.environ.pop(k, None)
    check("ydin takaisin oletusasetuksilla (täyttö pois)", restart_core())

    if FAILS:
        print(f"\n{len(FAILS)} virhettä:")
        for f in FAILS:
            print("  -", f)
        sys.exit(1)
    print("\nKaikki kunnossa.")


if __name__ == "__main__":
    main()
