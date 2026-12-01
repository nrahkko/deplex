#!/usr/bin/env python3
"""Tekstitysten haku ja lisäys (beta.39, 4.11.2026), rajapintatesti testi-OpenSubtitlesia ja testi-Jellyfiniä vasten.

  T1. Tila: ilman profiilia 409, aikuisprofiili saa lisätä, lapsiprofiili ei (403), virheellinen tunniste 400
  T2. Haku: OpenSubtitlesille oikeat parametrit ja otsakkeet, järjestys, 24 h välimuisti, kieli- ja kohdevirheet, jakso
  T3. Lisäys (Windows-1252): Jellyfinille UTF-8-SRT, raita näkyy soitossa, ä ja ö oikein, lisätyt näkyvät listassa
  T4. Kaksoislisäys = exists, ei uutta latausta; virheelliset tiedostot (ei tekstitys, liian suuri) 409, ei riviä
  T5. Palveluntarjoajan kiintiö: 406 → 429; viimeinen lataus (remaining 0) estää seuraavan jo ytimessä
  T6. Oma tiedosto (SRT, WebVTT, roska, liian suuri, väärä kieli), sama tiedosto kahdesti = exists
  T7. Rajat: profiili (4/vrk) ja palvelin (6/vrk), toinen tili omalla kiintiöllään
  T8. Poisto: oma, vieraan 403, ylläpitäjä saa; median vieressä oleva alkuperäinen ei poistu (samanniminen)
  T9. Jellyfinin virhe: 502, varattu rivi pois, kiintiö ei kulu; viivästynyt päivitys (added) ja yli 25 s (pending → ready)
  T10. Palveluntarjoaja alhaalla: 502, välimuistissa oleva haku toimii yhä
  T11. Salaisuudet eivät näy lokissa
  T12. Ilman asetuksia ominaisuus on pois (config false, lista enabled false, haku 404)
Ajetaan puhtaaseen tietokantaan (aja_testit.sh).
"""
import base64
import hashlib
import json
import os
import re
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import api_testi  # noqa: E402
from api_testi import FAILS, check, jf_ctl, request, ydin_log_count  # noqa: E402
from toisto_testi import login, restart_core  # noqa: E402

OS = ("127.0.0.1", 9900)
JF = ("127.0.0.1", 9200)


def gid(key):
    return hashlib.md5(key.encode()).hexdigest()


def os_state():
    return json.loads(request(OS, "GET", "/_test/state")[2])


def os_set(**kw):
    return json.loads(request(OS, "POST", "/_test/set", {}, kw)[2])


def jf_subs(**kw):
    return json.loads(request(JF, "POST", "/_test/subtitles", {}, kw)[2])


def log_text():
    with open("/tmp/media-testi/ydin.log", encoding="utf-8", errors="replace") as f:
        return re.sub(r"\x1b\[[0-9;]*m", "", f.read())


SRT = ("1\n00:00:01,000 --> 00:00:02,000\nOma tiedosto, äiti\n\n2\n00:00:03,000 --> 00:00:04,000\nToinen vihje ö\n\n").encode("utf-8")


def srt(n):
    return (f"1\n00:00:01,000 --> 00:00:02,000\nTiedosto {n}, äiti\n\n").encode("utf-8")


def main():
    end = time.time() + 30
    while ydin_log_count("Jellyfin valmiina") < 1 and time.time() < end:
        time.sleep(0.3)
    m1, m2, s1, e2 = gid("m1"), gid("m2"), gid("s1"), gid("e2")
    os_set(reset=True)
    # Tiivisteen luku pois (beta.40): tämä testi tarkistaa pelkän tekstihaun; hash-täsmäys on omassa testissään
    # (tekstitys_hash_testi.py). Samalla varmistuu, että haku toimii, kun tiedostoa ei saada luettua.
    jf_subs(reset=True, hash_mode="error")
    for iid, f in ((m1, {"ProviderIds": {"Tmdb": "9001"}}), (m2, {"ProviderIds": {"Tmdb": "9001"}, "Media": "webm", "Container": "webm"}),
                   (s1, {"ProviderIds": {"Tmdb": "7001"}})):
        jf_ctl("/_test/patch", {"id": iid, "fields": f})

    a, me = login("testi-sub-aino", "Aino Testi", ["role-admin"])
    csrf = me["csrf"]
    owner = me["ownerId"]

    def lista(b, item=m1):
        st, js, _ = b.api("GET", f"/api/items/{item}/tekstitykset")
        return st, js

    print("T1. Tila ja oikeudet")
    st, js = lista(a)
    check("ilman profiilia 409", st == 409, (st, js))
    st, _, _ = a.api("POST", "/api/session/profile", {"profileId": owner}, csrf=csrf)
    check("pääprofiili valittu", st == 200, st)
    st, js = lista(a)
    check("aikuinen: enabled, canAdd, kielet, ei lisättyjä, kiintiö 4 ja 6",
          st == 200 and js["enabled"] and js["canAdd"] and "fin" in js["languages"] and js["added"] == []
          and js["quota"] == {"profileLeft": 4, "serverLeft": 6}, (st, js))
    st, cfg, _ = a.api("GET", "/api/config")
    check("config: subtitleSearch = true", cfg.get("subtitleSearch") is True, cfg)
    st, _ = lista(a, "../x")
    check("virheellinen tunniste 400 tai 404", st in (400, 404), st)
    st, libs, _ = a.api("GET", "/api/libraries")
    lib = {l["name"]: l["id"] for l in libs["libraries"]}
    st, child, _ = a.api("POST", "/api/profiles", {"name": "Lapsi", "kind": "child", "maxRating": "7",
                                                   "allowedLibraries": [lib["Elokuvat"], lib["Sarjat"]], "avatarColor": "#4caf50"}, csrf=csrf)
    check("lapsiprofiili luotu", st in (200, 201) and child.get("id"), (st, child))
    a.api("POST", "/api/session/profile", {"profileId": child["id"]}, csrf=csrf)
    st, js = lista(a)
    check("lapsi: canAdd = false, ei lisättyjen listaa", st == 200 and js == {"enabled": True, "canAdd": False}, (st, js))
    st, _, _ = a.api("GET", f"/api/items/{m1}/tekstitykset/haku?kieli=fin")
    check("lapsi: haku 403", st == 403, st)
    st, _, _ = a.api("POST", f"/api/items/{m1}/tekstitykset", {"tarjoaja": "opensubtitles", "tunniste": "1001", "kieli": "fin"}, csrf=csrf)
    check("lapsi: lisäys 403", st == 403, st)
    st, _, _ = a.api("POST", f"/api/items/{m1}/tekstitykset/tiedosto?kieli=fin", SRT, csrf=csrf, extra={"Content-Type": "application/octet-stream"})
    check("lapsi: oma tiedosto 403", st == 403, st)
    a.api("POST", "/api/session/profile", {"profileId": owner}, csrf=csrf)
    check("lapsen yritykset eivät kuluttaneet mitään", len(os_state()["searches"]) == 0 and len(os_state()["downloads"]) == 0)

    print("T2. Haku")
    st, js, _ = a.api("GET", f"/api/items/{m1}/tekstitykset/haku?kieli=fin")
    ids = [r["id"] for r in (js or {}).get("results", [])]
    check("haku 200: luotettu ensin, sitten latausmäärän mukaan", st == 200 and ids == ["1001", "1002", "1003", "1004", "1005"], (st, ids))
    r0 = js["results"][0]
    check("tuloksen kentät", r0["language"] == "fin" and r0["release"].startswith("Revontulten.yo.2024.720p") and r0["trusted"] is True
          and r0["downloads"] == 800 and r0["hearingImpaired"] is False and r0["title"] == "Revontulten yö", r0)
    check("kohde ja tarjoaja", js["item"]["title"] == "Revontulten yö" and js["provider"] == "opensubtitles" and js["cached"] is False, js)
    s = os_state()
    q = s["searches"][-1]["params"]
    check("OpenSubtitlesille: tmdb_id, languages=fi, type=movie, tekoäly ja konekäännös pois",
          q.get("tmdb_id") == "9001" and q.get("languages") == "fi" and q.get("type") == "movie"
          and q.get("ai_translated") == "exclude" and q.get("machine_translated") == "exclude", q)
    keys = [k for k, _ in (kv.split("=", 1) for kv in s["searches"][-1]["query"].split("&"))]
    check("kyselyparametrit aakkosjärjestyksessä", keys == sorted(keys), keys)
    h = s["headers"][-1]
    check("User-Agent 'Media v…' ja Bearer-tunniste", h["user_agent"].startswith("Media v") and h["auth"], h)
    check("yksi kirjautuminen", s["logins"] == 1, s["logins"])
    st, js2, _ = a.api("GET", f"/api/items/{m1}/tekstitykset/haku?kieli=fin")
    check("sama haku uudelleen: välimuistista, ei uutta pyyntöä", st == 200 and js2["cached"] is True and len(os_state()["searches"]) == 1, js2)
    st, js3, _ = a.api("GET", f"/api/items/{m1}/tekstitykset/haku?kieli=eng")
    check("englanti: oma haku (languages=en)", st == 200 and [r["id"] for r in js3["results"]] == ["1002"]
          and os_state()["searches"][-1]["params"]["languages"] == "en", js3)
    for bad in ("fi", "xx", "..%2Fx", ""):
        st, _, _ = a.api("GET", f"/api/items/{m1}/tekstitykset/haku?kieli={bad}")
        check(f"virheellinen kieli '{bad}' 400", st == 400, st)
    st, _, _ = a.api("GET", f"/api/items/{s1}/tekstitykset/haku?kieli=fin")
    check("sarja (ei elokuva eikä jakso) 400", st == 400, st)
    st, _, _ = a.api("GET", f"/api/items/{'0' * 32}/tekstitykset/haku?kieli=fin")
    check("tuntematon kohde 404", st == 404, st)
    jf_ctl("/_test/patch", {"id": e2, "fields": {"ProviderIds": {}}})
    st, js4, _ = a.api("GET", f"/api/items/{e2}/tekstitykset/haku?kieli=fin")
    p = os_state()["searches"][-1]["params"]
    check("jakso: sarjan TMDb, kausi ja jakso", st == 200 and [r["id"] for r in js4["results"]] == ["2001"]
          and (p.get("parent_tmdb_id"), p.get("season_number"), p.get("episode_number"), p.get("type")) == ("7001", "1", "2", "episode"), (st, p))
    check("jakson haun otsikko: sarjan nimi ja jakson nimi", js4["item"]["title"] == "Tunturin tarinat" and js4["item"]["episode"] == "Jakso 2", js4["item"])

    print("T3. Lisäys (Windows-1252 → UTF-8-SRT)")
    body = {"tarjoaja": "opensubtitles", "tunniste": "1001", "kieli": "fin", "julkaisu": "Revontulten.yo.2024.720p.BluRay"}
    t0 = time.time()
    st, js, _ = a.api("POST", f"/api/items/{m1}/tekstitykset", body, csrf=csrf)
    check("lisäys: added", st == 200 and js.get("status") == "added" and js.get("id"), (st, js))
    check("odotus raidan ilmestymistä ≤ 5 s", time.time() - t0 < 5, time.time() - t0)
    up = jf_subs()["uploads"].get(m1, [])
    check("Jellyfiniin yksi SRT-lataus, kieli fin, nimi median mukaan",
          len(up) == 1 and up[0]["name"] == "Revontulten yö.fin.srt" and up[0]["format"] == "srt" and up[0]["lang"] == "fin" and not up[0]["hi"], up)
    check("OpenSubtitlesille download-pyyntö srt-muodossa", os_state()["downloads"][-1]["body"] == {"file_id": 1001, "sub_format": "srt"}, os_state()["downloads"][-1])
    st, pb, _ = a.api("POST", f"/api/playback/{m1}", {"caps": {}}, csrf=csrf)
    sub = next((x for x in (pb or {}).get("subtitles", []) if x.get("language") == "fin" and x.get("kind") == "text" and "/Subtitles/5/0/Stream.vtt" in (x.get("url") or "")), None)
    check("soitossa uusi suomenkielinen tekstitysraita (raita 5, WebVTT)", sub is not None, (pb or {}).get("subtitles"))
    if sub:
        st, hd, raw = a.req("GET", sub["url"])
        txt = raw.decode("utf-8", "replace") if st == 200 else ""
        check("tekstitys kulkee ytimen läpi: ä, ö ja å oikein, ei merkistövirhettä",
              st == 200 and "Hei, mitä kuuluu?" in txt and "Hyvää päivää, Äiti!" in txt and "Öljyä ja åkeria." in txt and "Ã" not in txt and "�" not in txt, txt[:300])
    st, js = lista(a)
    row = js["added"][0] if js and js.get("added") else {}
    check("lisättyjen lista: yksi, oma, poistettavissa, valmis, julkaisun nimi",
          len(js["added"]) == 1 and row["language"] == "fin" and row["source"] == "opensubtitles" and row["mine"] and row["canDelete"] and row["ready"]
          and row["release"] == "Revontulten.yo.2024.720p.BluRay" and row["addedBy"] == "Aino Testi", row)
    check("kiintiö kulunut: 3 ja 5", js["quota"] == {"profileLeft": 3, "serverLeft": 5}, js["quota"])
    row1 = row["id"]

    print("T4. Kaksoislisäys ja virheelliset tiedostot")
    n_dl = len(os_state()["downloads"])
    st, js, _ = a.api("POST", f"/api/items/{m1}/tekstitykset", body, csrf=csrf)
    check("sama tiedosto uudelleen: exists, ei uutta latausta", st == 200 and js == {"status": "exists"} and len(os_state()["downloads"]) == n_dl, (st, js))
    for fid, miksi in (("1003", "ei tekstitys (HTML)"), ("1004", "liian suuri (3 Mt)")):
        st, js, _ = a.api("POST", f"/api/items/{m1}/tekstitykset", {**body, "tunniste": fid}, csrf=csrf)
        check(f"{miksi}: 409, ei riviä", st == 409 and js.get("error") == "conflict", (st, js))
    st, js = lista(a)
    check("rivejä yhä yksi, Jellyfinissä yksi lataus", len(js["added"]) == 1 and len(jf_subs()["uploads"][m1]) == 1, js["added"])
    check("kiintiö ei kulu epäonnistuneista (lataukset kuluttivat vain OpenSubtitlesin puolella)", js["quota"] == {"profileLeft": 3, "serverLeft": 5}, js["quota"])
    for bad, miksi in (({"tunniste": "abc"}, "tunniste ei numero"), ({"tunniste": ""}, "tyhjä tunniste"), ({"tarjoaja": "toinen"}, "tuntematon tarjoaja"),
                       ({"kieli": "xx"}, "tuntematon kieli"), ({"tunniste": "1" * 21}, "liian pitkä tunniste")):
        st, _, _ = a.api("POST", f"/api/items/{m1}/tekstitykset", {**body, **bad}, csrf=csrf)
        check(f"{miksi}: 400", st == 400, st)
    st, _, _ = a.api("POST", f"/api/items/{m1}/tekstitykset", {**body, "tunniste": "1500"}, csrf=csrf)
    check("OpenSubtitles ei löydä tiedostoa: 502", st == 502, st)
    st, _, _ = a.api("POST", f"/api/items/{m1}/tekstitykset", {**body, "tunniste": "1002"})
    check("ilman CSRF-tunnistetta 403", st == 403, st)
    st, _, _ = a.api("POST", f"/api/items/{s1}/tekstitykset", {**body, "tunniste": "1002"}, csrf=csrf)
    check("sarjalle ei voi lisätä (400)", st == 400, st)

    print("T5. OpenSubtitlesin kiintiö")
    os_set(limit=os_state()["used"])
    n_dl = len(os_state()["downloads"])
    st, js, _ = a.api("POST", f"/api/items/{m1}/tekstitykset", {**body, "tunniste": "1002"}, csrf=csrf)
    check("406 OpenSubtitlesilta → 429, ei riviä", st == 429 and js.get("error") == "too_many", (st, js))
    check("ytimen oma kiintiö ei kulunut", lista(a)[1]["quota"] == {"profileLeft": 3, "serverLeft": 5}, lista(a)[1]["quota"])
    os_set(limit=os_state()["used"] + 1, reset_in=3)
    st, js, _ = a.api("POST", f"/api/items/{m1}/tekstitykset", {**body, "tunniste": "1005", "kuulovammaisille": True}, csrf=csrf)
    check("viimeinen sallittu lataus onnistuu (kuulovammaisille: .sdh)", st == 200 and js.get("status") == "added", (st, js))
    check("nimi sisältää .sdh", any(u["name"] == "Revontulten yö.fin.sdh.srt" and u["hi"] for u in jf_subs()["uploads"][m1]), jf_subs()["uploads"][m1])
    n_dl = len(os_state()["downloads"])
    st, js, _ = a.api("POST", f"/api/items/{m1}/tekstitykset", {**body, "tunniste": "1002"}, csrf=csrf)
    check("remaining 0: ydin kieltäytyy itse (429), OpenSubtitlesia ei kutsuta", st == 429 and len(os_state()["downloads"]) == n_dl, (st, js))
    time.sleep(3.5)
    os_set(limit=20, reset_in=86400)
    print("T6. Oma tiedosto")
    hdr = {"Content-Type": "application/octet-stream"}
    st, js, _ = a.api("POST", f"/api/items/{m1}/tekstitykset/tiedosto?kieli=fin", SRT, csrf=csrf, extra=hdr)
    check("oma SRT: added", st == 200 and js.get("status") == "added", (st, js))
    # Tässä vaiheessa profiilin lisäyksiä 3 (1001, 1005, oma): yksi vapaana.
    st, js, _ = a.api("POST", f"/api/items/{m1}/tekstitykset/tiedosto?kieli=fin", SRT, csrf=csrf, extra=hdr)
    check("sama tiedosto uudelleen: exists", st == 200 and js == {"status": "exists"}, (st, js))
    for body_, miksi, code in ((b"ei ole tekstitys", "roska", 400), (b"", "tyhjä", 400), (b"x" * (2 * 1024 * 1024 + 200 * 1024), "yli 2 Mt", 413)):
        st, _, _ = a.api("POST", f"/api/items/{m1}/tekstitykset/tiedosto?kieli=fin", body_, csrf=csrf, extra=hdr)
        check(f"{miksi}: {code}", st == code, st)
    st, _, _ = a.api("POST", f"/api/items/{m1}/tekstitykset/tiedosto?kieli=xx", SRT, csrf=csrf, extra=hdr)
    check("väärä kieli 400", st == 400, st)
    st, _, _ = a.api("POST", f"/api/items/{m1}/tekstitykset/tiedosto?kieli=fin", srt(9), extra=hdr)
    check("ilman CSRF-tunnistetta 403", st == 403, st)
    st, js = lista(a)
    check("lisättyjä nyt 3 (1001, 1005, oma), kiintiö 1 jäljellä", len(js["added"]) == 3 and js["quota"]["profileLeft"] == 1, (len(js["added"]), js["quota"]))

    print("T7. Rajat: profiili ja palvelin")
    vtt = "WEBVTT\n\n00:01.000 --> 00:02.500\nVTT-vihje\n\n".encode()
    st, js, _ = a.api("POST", f"/api/items/{m1}/tekstitykset/tiedosto?kieli=swe", vtt, csrf=csrf, extra=hdr)
    check("WebVTT-tiedosto (ruotsi): added", st == 200 and js.get("status") == "added", (st, js))
    st, js, _ = a.api("POST", f"/api/items/{m1}/tekstitykset/tiedosto?kieli=fin", srt(2), csrf=csrf, extra=hdr)
    check("profiilin 4 lisäystä käytetty: viides 429", st == 429, (st, js))
    b, meb = login("testi-sub-toinen", "Toinen Testi", ["role-user"])
    csrf_b = meb["csrf"]
    b.api("POST", "/api/session/profile", {"profileId": meb["ownerId"]}, csrf=csrf_b)
    check("toisella tilillä oma kiintiö (4 ja palvelimella 6 - 2 = 4)", lista(b, m2)[1]["quota"] == {"profileLeft": 4, "serverLeft": 4}, lista(b, m2)[1])
    for fid in ("1001", "1002", "1005"):
        st, js, _ = b.api("POST", f"/api/items/{m2}/tekstitykset", {"tarjoaja": "opensubtitles", "tunniste": fid, "kieli": "fin"}, csrf=csrf_b)
        check(f"toinen tili lisää {fid}", st == 200 and js.get("status") == "added", (st, js))
    c, mec = login("testi-sub-kolmas", "Kolmas Testi", ["role-user"])
    csrf_c = mec["csrf"]
    c.api("POST", "/api/session/profile", {"profileId": mec["ownerId"]}, csrf=csrf_c)
    st, js, _ = c.api("POST", f"/api/items/{m1}/tekstitykset", {"tarjoaja": "opensubtitles", "tunniste": "1002", "kieli": "fin"}, csrf=csrf_c)
    check("kolmas tili lisää kuudennen palvelimen latauksen: added", st == 200 and js.get("status") == "added", (st, js))
    n_dl = len(os_state()["downloads"])
    st, js, _ = b.api("POST", f"/api/items/{m2}/tekstitykset", {"tarjoaja": "opensubtitles", "tunniste": "2001", "kieli": "fin"}, csrf=csrf_b)
    check("seitsemäs lataus: palvelimen raja (profiilin oma 3/4 ei täynnä), 429, ei latausta", st == 429 and len(os_state()["downloads"]) == n_dl, (st, js))
    check("429-selitys kertoo palvelimen rajan", "palvelimen" in json.dumps(js, ensure_ascii=False), js)
    st, js = lista(b, m2)
    check("toisen tilin 3 omaa riviä kohteella m2", len([x for x in js["added"] if x["mine"]]) == 3, js["added"])
    # Oma tiedosto ei kuluta palvelimen latauskiintiötä (vain profiilin).
    st, js, _ = c.api("POST", f"/api/items/{m1}/tekstitykset/tiedosto?kieli=fin", srt(21), csrf=csrf_c, extra=hdr)
    check("oma tiedosto onnistuu vaikka palvelimen lataukset täynnä", st == 200 and js.get("status") == "added", (st, js))

    print("T8. Poisto")
    st, js = lista(a)
    mine_sdh = next(x for x in js["added"] if x["source"] == "opensubtitles" and x["language"] == "fin" and x["hearingImpaired"])
    st, _, _ = b.api("DELETE", f"/api/items/{m1}/tekstitykset/{mine_sdh['id']}", csrf=csrf_b)
    check("toisen tilin (ei ylläpitäjä) poisto 403", st == 403, st)
    st, _, _ = a.api("DELETE", f"/api/items/{m1}/tekstitykset/{mine_sdh['id']}", csrf=csrf)
    check("oma poisto 200", st == 200, st)
    names = [u["name"] for u in jf_subs()["uploads"][m1]]
    check("Jellyfinistä poistui vain oikea tiedosto", "Revontulten yö.fin.sdh.srt" not in names and "Revontulten yö.fin.srt" in names, names)
    st, _, _ = a.api("DELETE", f"/api/items/{m1}/tekstitykset/{mine_sdh['id']}", csrf=csrf)
    check("poistettua ei voi poistaa uudelleen (404)", st == 404, st)
    st, _, _ = a.api("DELETE", f"/api/items/{m1}/tekstitykset/00000000-0000-0000-0000-000000000000", csrf=csrf)
    check("tuntematon rivi 404", st == 404, st)
    st, js_b = lista(b, m2)
    brow = js_b["added"][0]
    st, _, _ = a.api("DELETE", f"/api/items/{m2}/tekstitykset/{brow['id']}", csrf=csrf)
    check("ylläpitäjä voi poistaa toisen lisäämän", st == 200, st)
    # Median vieressä oleva alkuperäinen samalla nimellä kuin ladattu: poisto koskee vain ladattua.
    jf_subs(sidecar={"id": m1, "name": "Revontulten yö.eng.srt"})
    st, js, _ = b.api("POST", f"/api/items/{m1}/tekstitykset/tiedosto?kieli=eng", srt(30), csrf=csrf_b, extra=hdr)
    check("englanninkielinen lisäys (nimi sama kuin median vieressä olevalla)", st == 200 and js.get("status") == "added", (st, js))
    st, js = lista(a)
    eng = next(x for x in js["added"] if x["language"] == "eng")
    check("rivi valmis (yhdistetty ladattuun raitaan, ei median vieressä olevaan)", eng["ready"], eng)
    st, _, _ = a.api("DELETE", f"/api/items/{m1}/tekstitykset/{eng['id']}", csrf=csrf)
    sc = jf_subs()
    check("poisto koski ladattua: median vieressä oleva .eng.srt säilyy", st == 200 and sc["sidecars"].get(m1) == ["Revontulten yö.eng.srt"]
          and not any(u["lang"] == "eng" for u in sc["uploads"].get(m1, [])), sc)

    print("T9. Jellyfinin virhe ja viivästynyt päivitys")
    e1 = gid("e1")
    q0 = lista(c, e1)[1]["quota"]
    jf_subs(fail=True)
    st, js, _ = c.api("POST", f"/api/items/{e1}/tekstitykset/tiedosto?kieli=fin", srt(11), csrf=csrf_c, extra=hdr)
    check("Jellyfin kaatuu: 502", st == 502, (st, js))
    js = lista(c, e1)[1]
    check("varattu rivi poistui eikä kiintiö kulunut", js["added"] == [] and js["quota"] == q0, js)
    jf_subs(fail=False, delay=2.5)
    t0 = time.time()
    st, js, _ = c.api("POST", f"/api/items/{e1}/tekstitykset/tiedosto?kieli=fin", srt(12), csrf=csrf_c, extra=hdr)
    check("viivästynyt päivitys (2,5 s): added odotuksen jälkeen", st == 200 and js.get("status") == "added" and 2.4 < time.time() - t0 < 12, (st, js, time.time() - t0))
    jf_subs(delay=29)
    t0 = time.time()
    api_testi.TIMEOUT = 60
    st, js, _ = c.api("POST", f"/api/items/{e1}/tekstitykset/tiedosto?kieli=fin", srt(13), csrf=csrf_c, extra=hdr)
    api_testi.TIMEOUT = 15
    check("yli 25 s päivitys: pending ~25 s kuluttua", st == 200 and js.get("status") == "pending" and 24 < time.time() - t0 < 32, (st, js, time.time() - t0))
    st, js = lista(c, e1)
    check("pending-rivi ei vielä valmis", any(not x["ready"] for x in js["added"]), js["added"])
    time.sleep(6)
    st, js = lista(c, e1)
    check("päivityksen jälkeen lista yhdistää rivin (kaikki valmiita)", st == 200 and js["added"] and all(x["ready"] for x in js["added"]), js["added"])
    jf_subs(delay=0)

    print("T10. OpenSubtitles alhaalla")
    os_set(down=True)
    st, _, _ = a.api("GET", f"/api/items/{m1}/tekstitykset/haku?kieli=deu")
    check("uusi haku: 502", st == 502, st)
    st, js, _ = a.api("GET", f"/api/items/{m1}/tekstitykset/haku?kieli=fin")
    check("välimuistissa oleva haku toimii yhä", st == 200 and js["cached"] is True, (st, js and js.get("cached")))
    os_set(down=False)

    print("T11. Salaisuudet eivät näy lokissa eikä vastauksissa")
    log = log_text()
    check("API-avain, salasana ja tunniste eivät lokissa", "testi-os-avain-123" not in log and "testi-salasana-9" not in log and "tok-1" not in log, "löytyi")
    check("loki: tekstitys lisätty", "tekstitys lisätty" in log)
    st, hd, raw = a.req("GET", f"/api/items/{m1}/tekstitykset")
    check("vastaus ei sisällä salaisuuksia", b"testi-os-avain-123" not in raw and b"testi-salasana-9" not in raw)

    print("T12. Ilman asetuksia ominaisuus on pois")
    os.environ["TESTI_OS"] = ""
    check("ydin uudelleen ilman OpenSubtitlesia", restart_core())
    st, cfg, _ = a.api("GET", "/api/config")
    check("config: subtitleSearch = false", st == 200 and cfg.get("subtitleSearch") is False, cfg)
    st, js = lista(a)
    check("lista: enabled = false", st == 200 and js == {"enabled": False, "canAdd": False}, (st, js))
    st, _, _ = a.api("GET", f"/api/items/{m1}/tekstitykset/haku?kieli=fin")
    check("haku 404", st == 404, st)
    st, _, _ = a.api("POST", f"/api/items/{m1}/tekstitykset", body, csrf=csrf)
    check("lisäys 404", st == 404, st)
    del os.environ["TESTI_OS"]
    check("ydin takaisin", restart_core())

    if FAILS:
        print(f"\n{len(FAILS)} virhettä:")
        for f in FAILS:
            print("  -", f)
        sys.exit(1)
    print("\nKaikki kunnossa.")


if __name__ == "__main__":
    main()
