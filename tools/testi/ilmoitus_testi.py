#!/usr/bin/env python3
"""Vikailmoitukset (beta.12–13) testi-OIDC:tä ja testi-Jellyfiniä vasten.

Ajetaan puhtaaseen tietokantaan (aja_testit.sh). Käy läpi: ilmoitus ilman profiilia ja
profiilin kanssa, tekniset tiedot ja niiden puuttuminen, syötteen siivous (viesti, polku,
tunniste, tekniset tiedot), CSRF, rajat (tyhjä, liian pitkä, 10/h), lokimerkintä ilman
viestin sisältöä, ylläpitäjän lista, rajaukset ja tilan muutos, perheenjäsenen esto
ylläpidosta sekä audit-loki.

beta.13: valmiit valinnat (V7: pelkkä valinta riittää, tuntematon hylätään) ja palvelimen
tilannekuva (V8: kuorma, tämän laitteen muunnos Jellyfinin näkemänä, muiden muunnosten
määrä ilman tietoja, tuntemattomat kentät, hidas ja virheellinen Jellyfin).
"""
import json
import os
import re
import subprocess
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
# Ytimen versio Cargo.toml:sta (ei kovakoodattuna: beta.14 kaatoi testin, joka odotti beta.13:a).
VERSION = re.search(r'^version = "([^"]+)"', open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "Cargo.toml"), encoding="utf-8").read(), re.M).group(1)
from api_testi import FAILS, Browser, check, jf_ctl, oidc_ctl, ydin_log_count  # noqa: E402


def psql(sql):
    out = subprocess.run(["su", "postgres", "-c", f"psql -d media -At -c \"{sql}\""], capture_output=True, text=True)
    return out.stdout.strip()


def login(sub, name, groups):
    oidc_ctl("/_test/user", {"user": {"sub": sub, "name": name, "groups": groups}, "reset_sso": True})
    b = Browser()
    b.login()
    st, me, _ = b.api("GET", "/api/me")
    assert st == 200, (st, me)
    return b, me


def main():
    print("V1. Ylläpitäjä ilmoittaa ennen profiilin valintaa")
    a, me = login("testi-sub-aino", "Aino Testi", ["role-admin"])
    csrf = me["csrf"]
    mark = ydin_log_count('"vikailmoitus"')
    st, js, _ = a.api("POST", "/api/ilmoitukset", {"message": "Profiilin valinta jäätyi."}, csrf=csrf)
    check("ilmoitus ilman profiilia onnistuu", st == 200 and js and len(js.get("id", "")) == 36, (st, js))
    first = js["id"]
    row = psql(f"select account_name, coalesce(profile_name,'-'), client_kind, page is null, user_agent is null, context::text, app_version from bug_report where id = '{first}'")
    check("tili, tyyppi ja versio tallessa; ei profiilia, polkua eikä selaimen tunnistetta",
          row.startswith(f"Aino Testi|-|selain|t|t|{{}}|{VERSION}"), row)
    check("lokiin merkintä vikailmoitus", ydin_log_count('"vikailmoitus"') == mark + 1, ydin_log_count('"vikailmoitus"') - mark)
    log = open(os.path.join(os.environ.get("LOKI", "/tmp/media-testi"), "ydin.log"), encoding="utf-8", errors="replace").read()
    check("viestin sisältö ei päädy lokiin", "Profiilin valinta jäätyi" not in log)

    print("V2. Ilmoitus soittimesta teknisten tietojen kanssa")
    owner = me["ownerId"]
    a.api("POST", "/api/session/profile", {"profileId": owner}, csrf=csrf)
    body = {
        "message": "  Kuva jäätyi\r\nkohdassa 12 min\u0007  ",
        "page": "/katso/abc123?alusta=1#x",
        "itemId": "abc123",
        "context": {"lahde": "elokuva", "soitin": {"kohta_s": 720, "tapa": "Transcode"}, "tapahtumat": [{"kind": "api", "text": "GET /api/x → 502"}]},
    }
    st, js, _ = a.api("POST", "/api/ilmoitukset", body, csrf=csrf, extra={"User-Agent": "Testiselain/1.0"})
    check("ilmoitus soittimesta onnistuu", st == 200, (st, js))
    rid = js["id"]
    row = psql(f"select profile_name, page, item_id, user_agent, context->'soitin'->>'kohta_s', message from bug_report where id = '{rid}'")
    parts = row.split("|")
    check("profiili, polku ilman kyselyä ja kohde tallessa", parts[0] != "" and parts[1:3] == ["/katso/abc123", "abc123"], row)
    check("selaimen tunniste tallennetaan, kun tekniset tiedot liitettiin", parts[3] == "Testiselain/1.0", parts[3])
    check("tekniset tiedot jsonb-kentässä", parts[4] == "720", parts[4])
    msg = psql(f"select message from bug_report where id = '{rid}'")
    check("viesti siistitty: reunat ja ohjausmerkit pois, rivinvaihto säilyy", msg == "Kuva jäätyi\nkohdassa 12 min", repr(msg))

    print("V3. Syötteen rajat")
    st, js, _ = a.api("POST", "/api/ilmoitukset", {"message": "x"}, csrf=None)
    check("ilman CSRF-tarkistetta 403", st == 403, st)
    st, js, _ = a.api("POST", "/api/ilmoitukset", {"message": "   \n "}, csrf=csrf)
    check("tyhjä viesti 400", st == 400 and js["error"] == "bad_request", (st, js))
    st, js, _ = a.api("POST", "/api/ilmoitukset", {"message": "ä" * 2001}, csrf=csrf)
    check("liian pitkä viesti 400", st == 400, st)
    st, js, _ = a.api("POST", "/api/ilmoitukset", {"message": "ä" * 2000, "page": "https://muu.example/x", "itemId": "../etc",
                                                    "context": [1, 2, 3]}, csrf=csrf)
    check("2000 merkkiä kelpaa", st == 200, st)
    row = psql(f"select page is null, item_id is null, context::text from bug_report where id = '{js['id']}'")
    check("vieras osoite, virheellinen tunniste ja muu kuin olio hylätään hiljaa", row == "t|t|{}", row)
    st, js, _ = a.api("POST", "/api/ilmoitukset", {"message": "iso", "context": {"x": "a" * 20000}}, csrf=csrf)
    row = psql(f"select context->>'katkaistu' from bug_report where id = '{js['id']}'")
    check("yli 16 kt tekniset tiedot korvataan merkinnällä", st == 200 and row == "true", (st, row))
    st, js, _ = a.api("POST", "/api/ilmoitukset", {"message": 5}, csrf=csrf)
    check("väärän tyyppinen viesti hylätään", st in (400, 422), st)

    print("V4. Raja 10 ilmoitusta tunnissa tiliä kohden")
    n = int(psql("select count(*) from bug_report where account_id is not null"))
    codes = []
    for i in range(10 - n + 1):
        st, js, _ = a.api("POST", "/api/ilmoitukset", {"message": f"toisto {i}"}, csrf=csrf)
        codes.append(st)
    check("kymmenes menee läpi, yhdestoista 429", codes[:-1] == [200] * (len(codes) - 1) and codes[-1] == 429, codes)
    check("429-vastauksen virhekoodi too_many", js and js.get("error") == "too_many", js)

    print("V5. Perheenjäsen (role-user) ilmoittaa, mutta ei näe ylläpitoa")
    u, ume = login("testi-sub-sisko", "Sisko Testi", ["role-user"])
    st, js, _ = u.api("POST", "/api/ilmoitukset", {"message": "Musiikki ei soi."}, csrf=ume["csrf"])
    check("perheenjäsenen ilmoitus onnistuu (oma raja)", st == 200, (st, js))
    st, js, _ = u.api("GET", "/api/admin/ilmoitukset")
    check("perheenjäsen ei näe ilmoituksia (403)", st == 403, st)
    st, js, _ = u.api("PATCH", f"/api/admin/ilmoitukset/{rid}", {"status": "korjattu"}, csrf=ume["csrf"])
    check("perheenjäsen ei voi muuttaa tilaa (403)", st == 403, st)

    print("V6. Ylläpitäjä listaa ja käsittelee")
    a, me = login("testi-sub-aino", "Aino Testi", ["role-admin"])
    csrf = me["csrf"]
    # beta.20: ylläpito vaatii pääprofiilin (ei profiilia tai lapsiprofiili → 403).
    st, _, _ = a.api("GET", "/api/admin/ilmoitukset")
    check("ylläpitäjä ilman profiilia: 403", st == 403, st)
    a.api("POST", "/api/session/profile", {"profileId": me["ownerId"]}, csrf=csrf)
    st, libs, _ = a.api("GET", "/api/libraries")
    st, lapsi, _ = a.api("POST", "/api/profiles", {"name": "Lapsi", "kind": "child", "maxRating": "7",
                                                   "allowedLibraries": [l["id"] for l in libs.get("libraries", [])][:1],
                                                   "avatarColor": "#4caf50"}, csrf=csrf)
    a.api("POST", "/api/session/profile", {"profileId": lapsi["id"]}, csrf=csrf)
    st, _, _ = a.api("GET", "/api/admin/ilmoitukset")
    check("ylläpitäjätilin lapsiprofiili: lista 403", st == 403, st)
    st, _, _ = a.api("PATCH", f"/api/admin/ilmoitukset/{rid}", {"status": "korjattu"}, csrf=csrf)
    check("ylläpitäjätilin lapsiprofiili: tilan muutos 403", st == 403, st)
    st, js, _ = a.api("POST", "/api/session/profile", {"profileId": me["ownerId"]}, csrf=csrf)
    check("pääprofiili valittu ylläpitoa varten", st == 200, (st, js))
    st, js, _ = a.api("GET", "/api/admin/ilmoitukset")
    total = int(psql("select count(*) from bug_report"))
    check("lista: avoimet oletuksena, uusin ensin", st == 200 and len(js["reports"]) == total and js["reports"][0]["message"] == "Musiikki ei soi.", (st, js and len(js["reports"]), total))
    check("lista: laskurit tiloittain", js["counts"] == {"uusi": total, "tutkitaan": 0, "korjattu": 0, "ei_korjata": 0}, js["counts"])
    soitin = next(r for r in js["reports"] if r["id"] == rid)
    check("lista: tekniset tiedot ja kentät camelCase-muodossa", soitin["context"]["soitin"]["kohta_s"] == 720 and soitin["itemId"] == "abc123"
          and soitin["clientKind"] == "selain" and soitin["handledAt"] is None, soitin)
    st, js, _ = a.api("GET", "/api/admin/ilmoitukset?tila=huono")
    check("tuntematon rajaus 400", st == 400, st)
    st, js, _ = a.api("PATCH", f"/api/admin/ilmoitukset/{rid}", {"status": "valmis"}, csrf=csrf)
    check("tuntematon tila 400", st == 400, st)
    st, js, _ = a.api("PATCH", f"/api/admin/ilmoitukset/{rid}", {"status": "tutkitaan", "note": "  toistuu Firefoxissa "}, csrf=csrf)
    check("tila tutkitaan + muistiinpano", st == 200 and psql(f"select status, note, handled_at is null from bug_report where id = '{rid}'") == "tutkitaan|toistuu Firefoxissa|t",
          psql(f"select status, note from bug_report where id = '{rid}'"))
    st, js, _ = a.api("PATCH", f"/api/admin/ilmoitukset/{rid}", {"status": "korjattu"}, csrf=csrf)
    row = psql(f"select status, note, handled_at is not null, handled_by is not null from bug_report where id = '{rid}'")
    check("korjattu: käsittelyaika ja käsittelijä, muistiinpano säilyy", st == 200 and row == "korjattu|toistuu Firefoxissa|t|t", row)
    st, js, _ = a.api("PATCH", f"/api/admin/ilmoitukset/{rid}", {"status": "korjattu", "note": ""}, csrf=csrf)
    check("tyhjä muistiinpano poistaa sen", psql(f"select note is null from bug_report where id = '{rid}'") == "t")
    st, js, _ = a.api("GET", "/api/admin/ilmoitukset")
    check("korjattu ei näy avoimissa", all(r["id"] != rid for r in js["reports"]))
    st, js, _ = a.api("GET", "/api/admin/ilmoitukset?tila=korjattu")
    check("rajaus korjattu", st == 200 and [r["id"] for r in js["reports"]] == [rid], js and [r["id"] for r in js["reports"]])
    st, js, _ = a.api("GET", "/api/admin/ilmoitukset?tila=kaikki")
    check("rajaus kaikki", st == 200 and len(js["reports"]) == total, js and len(js["reports"]))
    st, js, _ = a.api("PATCH", "/api/admin/ilmoitukset/00000000-0000-0000-0000-000000000000", {"status": "korjattu"}, csrf=csrf)
    check("tuntematon ilmoitus 404", st == 404, st)
    st, js, _ = a.api("PATCH", f"/api/admin/ilmoitukset/{rid}", {"status": "uusi"}, csrf=None)
    check("tilan muutos ilman CSRF-tarkistetta 403", st == 403, st)
    check("tilamuutokset audit-lokissa", psql("select count(*) from audit_log where event = 'bug_report_status'") == "3",
          psql("select count(*) from audit_log where event = 'bug_report_status'"))

    print("V7. Valmiit valinnat (beta.13)")
    v, vme = login("testi-sub-veli", "Veli Testi", ["role-user"])
    vc = vme["csrf"]
    st, js, _ = v.api("POST", "/api/ilmoitukset", {"category": "patkii"}, csrf=vc)
    check("pelkkä valinta riittää", st == 200, (st, js))
    row = psql(f"select category, message, context::text from bug_report where id = '{js['id']}'")
    check("valinta tallessa, viestinä valinnan nimi, ei teknisiä tietoja eikä palvelinkuvaa",
          row == "patkii|Pätkii tai jää lataamaan|{}", row)
    st, js, _ = v.api("POST", "/api/ilmoitukset", {"category": "tekstitys", "message": "  Ruotsiksi vaikka valitsin suomen "}, csrf=vc)
    row = psql(f"select category, message from bug_report where id = '{js['id']}'")
    check("valinta ja oma teksti", st == 200 and row == "tekstitys|Ruotsiksi vaikka valitsin suomen", row)
    st, js, _ = v.api("POST", "/api/ilmoitukset", {"category": "outo"}, csrf=vc)
    check("tuntematon valinta 400", st == 400, st)
    st, js, _ = v.api("POST", "/api/ilmoitukset", {"category": "  ", "message": " "}, csrf=vc)
    check("ei tekstiä eikä valintaa 400", st == 400, st)
    st, js, _ = v.api("POST", "/api/ilmoitukset", {}, csrf=vc)
    check("tyhjä pyyntö 400", st == 400, st)

    print("V8. Palvelimen tilannekuva (beta.13)")
    st, js, _ = v.api("POST", "/api/ilmoitukset", {"category": "hidas", "context": {"lahde": "valikko"}}, csrf=vc)
    ctx = json.loads(psql(f"select context::text from bug_report where id = '{js['id']}'"))
    pal = ctx.get("palvelin") or {}
    check("palvelinkuva: versio, kuorma ja ytimet", pal.get("versio") == VERSION and len(pal.get("kuorma") or []) == 3
          and (pal.get("ytimia") or 0) >= 1, pal)
    check("palvelinkuva: ei toistoa ilman profiilia", (pal.get("jellyfin") or {}).get("tama_laite") in ("ei toistoa", "ei tunnistetta"), pal)
    check("asiakkaan tekniset tiedot säilyvät", ctx.get("lahde") == "valikko", ctx)

    st, _, _ = v.api("POST", "/api/session/profile", {"profileId": vme["ownerId"]}, csrf=vc)
    st, libs, _ = v.api("GET", "/api/libraries")
    lib = {l["name"]: l["id"] for l in libs["libraries"]}
    st, items, _ = v.api("GET", f"/api/items?parentId={lib['Elokuvat']}&type=movie&sort=name")
    old = next(i for i in items["items"] if i["name"] == "Vanha elokuva")
    st, pb, _ = v.api("POST", f"/api/playback/{old['id']}", {"caps": {"webm": True}}, csrf=vc)
    check("muunnettava toisto käynnistyy", st == 200 and pb["kind"] == "hls", (st, pb))
    st, _, _ = v.api("POST", "/api/playback/report", {"event": "progress", "itemId": old["id"], "mediaSourceId": old["id"],
                                                      "playSessionId": pb["playSessionId"], "positionTicks": 27_000_000_000,
                                                      "playMethod": "Transcode"}, csrf=vc)
    jf_ctl("/_test/sessions", {"other_transcode": True})
    # 0.41.0: Live-näkymän toistotavat — tapa, syyt ja tekniikka, ei katsojaa eikä kohdetta.
    st, _, _ = v.api("GET", "/api/admin/live/toistotavat")
    check("toistotavat: tavallinen käyttäjä ei näe", st == 403, st)
    st, tv, _ = a.api("GET", "/api/admin/live/toistotavat")
    rivit = (tv or {}).get("toistot") or []
    oma_rivi = next((r for r in rivit if r.get("tapa") == "Transcode" and r.get("laite") == "Deplex"), None) or {}
    check("toistotavat: muunnos, syy ja kiihdytys", st == 200 and (oma_rivi.get("muunnos") or {}).get("syyt") == ["VideoCodecNotSupported"]
          and (oma_rivi.get("muunnos") or {}).get("laitteisto") == "nvenc", (st, rivit))
    check("toistotavat: lähteen tekniikka", (oma_rivi.get("lahde") or {}).get("sailio") == "mkv"
          and ((oma_rivi.get("lahde") or {}).get("aani") or {}).get("koodekki") == "flac", oma_rivi.get("lahde"))
    tvd = json.dumps(tv, ensure_ascii=False)
    check("toistotavat: ei katsojaa eikä kohdetta", "Toisen elokuva" not in tvd and "f00d" not in tvd and old["id"] not in tvd
          and "Testikohde" not in tvd and "UserName" not in tvd and len(rivit) == 2, (len(rivit), tvd[:300]))
    st, js, _ = v.api("POST", "/api/ilmoitukset", {"category": "patkii", "page": f"/katso/{old['id']}", "itemId": old["id"],
                                                    "context": {"lahde": "elokuva"}}, csrf=vc)
    ctx = json.loads(psql(f"select context::text from bug_report where id = '{js['id']}'"))
    jfk = (ctx.get("palvelin") or {}).get("jellyfin") or {}
    oma = jfk.get("tama_laite") if isinstance(jfk.get("tama_laite"), dict) else {}
    mu = oma.get("muunnos") or {}
    check("palvelinkuva: tämän laitteen toisto (muunnos, kohta, kohde)", oma.get("toistotapa") == "Transcode" and oma.get("kohta_s") == 2700
          and oma.get("kohde") == old["id"], jfk)
    check("palvelinkuva: muunnoksen nopeus, kiihdytys ja syy", mu.get("Framerate") == 18.4 and mu.get("HardwareAccelerationType") == "nvenc"
          and mu.get("TranscodeReasons") == ["VideoCodecNotSupported"] and "muut_kentat" not in mu, mu)
    dump = json.dumps(ctx, ensure_ascii=False)
    check("palvelinkuva: muiden muunnosten määrä, ei muiden tietoja", jfk.get("muita_muunnoksia") == 1
          and "Toisen elokuva" not in dump and "f00d" not in dump and "toinen" not in dump, jfk)

    jf_ctl("/_test/sessions", {"transcode_info": {"Framerate": 9.0, "UusiJellyfinKentta": True}})
    st, js, _ = v.api("POST", "/api/ilmoitukset", {"category": "patkii", "context": {}}, csrf=vc)
    mu = json.loads(psql(f"select context->'palvelin'->'jellyfin'->'tama_laite'->'muunnos' from bug_report where id = '{js['id']}'"))
    check("tuntematon Jellyfinin kenttä näkyy nimenä (versiomuutosten havaitseminen)", mu == {"Framerate": 9.0, "muut_kentat": ["UusiJellyfinKentta"]}, mu)

    jf_ctl("/_test/sessions", {"mode": "hidas"})
    t0 = time.time()
    st, js, _ = v.api("POST", "/api/ilmoitukset", {"category": "ei_ala", "context": {}}, csrf=vc)
    dt = time.time() - t0
    jfk = json.loads(psql(f"select context->'palvelin'->'jellyfin' from bug_report where id = '{js['id']}'") or "null")
    check("hidas Jellyfin: ilmoitus tallentuu aikarajassa", st == 200 and dt < 2.9 and jfk == {"virhe": "aikakatkaisu"}, (st, round(dt, 2), jfk))
    jf_ctl("/_test/sessions", {"mode": "virhe"})
    st, js, _ = v.api("POST", "/api/ilmoitukset", {"category": "ei_ala", "context": {}}, csrf=vc)
    pal = json.loads(psql(f"select context->'palvelin' from bug_report where id = '{js['id']}'") or "null")
    check("Jellyfinin virhe: ilmoitus tallentuu, virhe ja kuorma kirjattu", st == 200 and "virhe" in (pal or {}).get("jellyfin", {})
          and len(pal.get("kuorma") or []) == 3, pal)
    jf_ctl("/_test/sessions", {"mode": "ok", "other_transcode": False})
    v.api("POST", "/api/playback/report", {"event": "stop", "itemId": old["id"], "playSessionId": pb["playSessionId"],
                                           "positionTicks": 27_000_000_000}, csrf=vc)

    st, js, _ = a.api("GET", "/api/admin/ilmoitukset?tila=kaikki")
    cats = [r.get("category") for r in js["reports"]]
    check("ylläpidon listassa valinta (tai null vanhoissa)", st == 200 and "patkii" in cats and "tekstitys" in cats and None in cats, cats)

    print("V9. Kehitysidea ja välitys kehittäjille (0.10.0)")
    i, ime = login("testi-sub-idea", "Ilmari Idea", ["role-user"])
    ic = ime["csrf"]
    st, js, _ = i.api("POST", "/api/ilmoitukset", {"kind": "idea", "category": "suora_tv",
                                                   "message": "Kanaville oma järjestys\nkoska katson kolmea", "page": "/katso/x",
                                                   "itemId": "x", "context": {"soitin": {"a": 1}}}, csrf=ic)
    check("idea tallentuu", st == 200, (st, js))
    idea_id = js["id"]
    row = psql(f"select kind, category, page is null, item_id is null, context::text, user_agent is null from bug_report where id = '{idea_id}'")
    check("idealla ei sivua, kohdetta, teknisiä tietoja eikä selaimen tunnistetta", row == "idea|suora_tv|t|t|{}|t", row)
    st, js, _ = i.api("POST", "/api/ilmoitukset", {"kind": "idea", "category": "suora_tv"}, csrf=ic)
    check("idea ilman tekstiä: 400", st == 400, (st, js))
    st, js, _ = i.api("POST", "/api/ilmoitukset", {"kind": "idea", "message": "x", "category": "patkii"}, csrf=ic)
    check("idean aihe vain aiheista: 400", st == 400, (st, js))
    st, js, _ = i.api("POST", "/api/ilmoitukset", {"kind": "ehdotus", "message": "x"}, csrf=ic)
    check("tuntematon laji: 400", st == 400, (st, js))
    st, js, _ = i.api("GET", f"/api/admin/ilmoitukset/{idea_id}/kehittajille")
    check("perheenjäsen ei välitä (403)", st == 403, st)

    st, js, _ = a.api("GET", "/api/admin/ilmoitukset?tila=kaikki&laji=idea")
    check("ideat omalla listallaan", st == 200 and [r["id"] for r in js["reports"]] == [idea_id] and js["reports"][0]["kind"] == "idea", js)
    check("laskurit: avoimet ja uudet lajeittain, välitys käytössä", js["open"]["idea"] == 1 and js["new"]["idea"] == 1 and js["feedback"] is True, js)
    st, vj, _ = a.api("GET", "/api/admin/ilmoitukset?tila=kaikki")
    check("vikojen lista ei sisällä ideaa", idea_id not in [r["id"] for r in vj["reports"]] and all(r["kind"] == "vika" for r in vj["reports"]))

    st, f, _ = a.api("GET", f"/api/admin/ilmoitukset/{idea_id}/kehittajille")
    kentat = {k["id"]: k["value"] for k in f.get("fields", [])}
    check("idean välitys: idea.yml, otsikko ensimmäiseltä riviltä, aihe englanniksi",
          st == 200 and f["title"] == "[Idea] Kanaville oma järjestys" and kentat.get("area") == "Live TV"
          and f["url"].startswith("https://github.com/nrahkko/deplex/issues/new?template=idea.yml&title="), f)
    check("ei tilin eikä profiilin nimeä", "Ilmari" not in json.dumps(f), f)

    st, js, _ = i.api("POST", "/api/ilmoitukset", {"category": "patkii", "message": "Pätkii",
                                                   "context": {"reitti": "/katso/[id]", "aikavyohyke": "Europe/Helsinki",
                                                               "soitin": {"nimi": "Salainen elokuva", "virhe": "https://media.example.org/api/x 502",
                                                                          "kohde": "0123456789abcdef0123456789abcdef", "koodekki": "hevc"}}}, csrf=ic)
    vika_id = js["id"]
    st, f, _ = a.api("GET", f"/api/admin/ilmoitukset/{vika_id}/kehittajille")
    teksti = json.dumps(f, ensure_ascii=False)
    check("vian välitys: bug.yml, otsikko valinnasta englanniksi", st == 200 and f["title"] == "[Bug] Stutters or keeps loading"
          and "template=bug.yml" in f["url"], f)
    for kielletty in ("Salainen elokuva", "Helsinki", "media.example.org", "0123456789abcdef", "Ilmari"):
        check(f"välityksessä ei: {kielletty}", kielletty not in teksti, teksti)
    tiedot = {k["id"]: k["value"] for k in f["fields"]}["details"]
    check("välityksessä tekninen tieto mukana", "hevc" in tiedot and "/katso/[id]" in tiedot, f["fields"])

    st, _, _ = a.api("POST", f"/api/admin/ilmoitukset/{idea_id}/kehittajille", {}, csrf=csrf)
    st2, js, _ = a.api("GET", "/api/admin/ilmoitukset?tila=kaikki&laji=idea")
    check("merkintä välitetyksi", st == 200 and js["reports"][0]["forwardedAt"], js["reports"][0])
    st, _, _ = a.api("GET", "/api/admin/ilmoitukset/00000000-0000-0000-0000-000000000000/kehittajille")
    check("tuntematon ilmoitus: 404", st == 404, st)

    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: " + ", ".join(FAILS))
        sys.exit(1)
    print("Kaikki vikailmoitustestit läpi.")


if __name__ == "__main__":
    main()
