#!/usr/bin/env python3
"""0.9.0: kirjastojen hallinta ylläpidossa ja kirjastokohtainen näkyvyys.

Tarkistaa: listaus (lähde, juuret, profiilit), kansiovalitsin ja polkujen rajat, luonti (myös kotivideot ilman
verkkohakuja), lukitut ympäristön kirjastot, uusi kirjasto vain ylläpitäjälle (P2), jako profiileille ja kaikille,
toisen tilin pääprofiilin katto, nimen vaihto (tunniste vaihtuu, valinnat seuraavat), kansioiden lisäys ja poisto
(myös lisälevy /media2), poisto (aikuisen lista ei muutu "kaikiksi"), "none"-valinta profiilieditorista,
perheenjäsenen 403 ja ytimen uudelleenkäynnistys.
Ajo: python3 tools/testi/kirjastohallinta_testi.py (tyhjä tietokanta, aja_testit.sh hoitaa).
"""
import os
import subprocess
import sys
import time
import urllib.parse

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import Browser, FAILS, check, jf_ctl, jf_state, oidc_ctl  # noqa: E402

JUURI = os.path.abspath(os.path.join(os.path.dirname(__file__), "../.."))
YMPARISTO = "Elokuvat|movies|/media/elokuvat;Sarjat|tvshows|/media/sarjat"


def kaynnista(tila="kaikki"):
    env = dict(os.environ, TESTI_KIRJASTOT=YMPARISTO)
    subprocess.run(["sh", "tools/testi/kaynnista.sh", tila], cwd=JUURI, env=env, check=True, stdout=subprocess.DEVNULL)
    time.sleep(1.5)


def kayttaja(sub, name, groups):
    oidc_ctl("/_test/user", {"user": {"sub": sub, "name": name, "email": f"{sub}@example.test", "groups": groups,
                                      "matrix_localpart": None}, "reset_sso": True})
    b = Browser()
    b.login()
    st, me, _ = b.api("GET", "/api/me")
    return b, me


# Profiilin nimi → tunniste (Jellyfin-käyttäjän nimi on p- + tunnisteen 12 ensimmäistä heksamerkkiä).
ID = {}


def politiikka(profiilin_nimi):
    """Profiilin Jellyfin-käyttäjän politiikka."""
    nimi = "p-" + ID[profiilin_nimi].replace("-", "")[:12]
    for u in jf_state()["users"].values():
        if u["Name"] == nimi:
            return u["Policy"]
    return None


def nakyy(profiilin_nimi, lib_id):
    p = politiikka(profiilin_nimi)
    if p is None:
        return None
    return p.get("EnableAllFolders") or lib_id in (p.get("EnabledFolders") or [])


def main():
    print("1. Lähtötilanne: ympäristön kirjastot, ylläpitäjä ja perheenjäsen")
    kaynnista()
    jf_ctl("/_test/media-dirs", {"/media": ["aikuiset", "elokuvat", "koti", "musiikki", "sarjat"],
                                 "/media/koti": ["2024", "2025"]})
    b, me = kayttaja("testi-sub-aino", "Aino Testi", ["role-admin"])
    csrf, owner = me["csrf"], me["ownerId"]
    b.api("POST", "/api/session/profile", {"profileId": owner}, csrf=csrf)
    b.api("POST", f"/api/profiles/{owner}/pin", {"pin": "2468"}, csrf=csrf)
    st, libs, _ = b.api("GET", "/api/libraries")
    lib = {x["name"]: x["id"] for x in libs["libraries"]}
    st, aik, _ = b.api("POST", "/api/profiles", {"name": "Aikuinen", "kind": "adult", "allowedLibraries": []}, csrf=csrf)
    st2, lapsi, _ = b.api("POST", "/api/profiles", {"name": "Lapsi", "kind": "child", "maxRating": "7",
                                                    "allowedLibraries": [lib["Elokuvat"]]}, csrf=csrf)
    check("profiilit luotu", st == 200 and st2 == 200, (st, st2))
    ID.update({"Aino": owner, "Aikuinen": aik["id"], "Lapsi": lapsi["id"]})
    for p in (aik, lapsi):
        b.api("POST", "/api/session/profile", {"profileId": p["id"]}, csrf=csrf)
    b.api("POST", "/api/session/profile", {"profileId": owner, "pin": "2468"}, csrf=csrf)

    v, vme = kayttaja("testi-sub-veli", "Veli Testi", ["role-user"])
    v.api("POST", "/api/session/profile", {"profileId": vme["ownerId"]}, csrf=vme["csrf"])
    ID["Veli"] = vme["ownerId"]
    st, _, _ = v.api("GET", "/api/admin/kirjastot")
    check("perheenjäsen ei näe kirjastojen hallintaa (403)", st == 403, st)
    st, _, _ = v.api("POST", "/api/admin/kirjastot", {"name": "X", "type": "movies", "paths": ["/media/koti"]}, csrf=vme["csrf"])
    check("perheenjäsen ei voi luoda kirjastoa", st == 403, st)

    b, me = kayttaja("testi-sub-aino", "Aino Testi", ["role-admin"])
    csrf = me["csrf"]
    b.api("POST", "/api/session/profile", {"profileId": owner, "pin": "2468"}, csrf=csrf)

    print("2. Listaus ja kansiovalitsin")
    st, data, _ = b.api("GET", "/api/admin/kirjastot")
    check("listaus 200", st == 200 and data["engineReady"], (st, data))
    src = {x["name"]: x["source"] for x in data["libraries"]}
    check("ympäristön kirjastot lukittuja", src == {"Elokuvat": "env", "Sarjat": "env"}, src)
    roots = {r["path"]: r["used"] for r in data["roots"]}
    check("juuret: /media käytössä, tyhjät lisälevyt eivät", roots == {"/media": True, "/media2": False, "/media3": False, "/media4": False}, roots)
    names = {p["name"]: p for p in data["profiles"]}
    check("kaikkien tilien profiilit mukana", {"Aino Testi", "Aikuinen", "Lapsi", "Veli Testi"} <= set(names), sorted(names))
    check("ylläpitäjän pääprofiili merkitty, perheenjäsenen ei", names["Aino Testi"]["adminOwner"] and not names["Veli Testi"]["adminOwner"])
    st, k, _ = b.api("GET", "/api/admin/kirjastot/kansiot?polku=/media")
    check("kansiovalitsin listaa /median", st == 200 and [f["name"] for f in k["folders"]] == ["aikuiset", "elokuvat", "koti", "musiikki", "sarjat"], k)
    st, k, _ = b.api("GET", "/api/admin/kirjastot/kansiot?polku=/media/koti")
    check("alikansio ja yläkansio", st == 200 and k["parent"] == "/media" and len(k["folders"]) == 2, k)
    for bad in ("/etc", "/media/../etc", "/mediax", "/media2/../../etc"):
        st, _, _ = b.api("GET", "/api/admin/kirjastot/kansiot?polku=" + urllib.parse.quote(bad))
        check(f"kansiovalitsin ei mene ulos mediasta ({bad})", st == 400, st)

    print("3. Uusi kirjasto: vain ylläpitäjälle (P2)")
    st, js, _ = b.api("POST", "/api/admin/kirjastot", {"name": "Aikuisviihde", "type": "movies", "paths": ["/media/aikuiset"]}, csrf=csrf)
    check("luonti 200", st == 200 and js.get("id"), (st, js))
    aikuis = js["id"]
    check("kirjasto Jellyfinissä", "Aikuisviihde" in jf_state()["folders"])
    check("ylläpitäjän pääprofiili näkee", nakyy("Aino", aikuis) is True, politiikka("Aino"))
    check("saman tilin aikuinen ei näe", nakyy("Aikuinen", aikuis) is False, politiikka("Aikuinen"))
    check("aikuinen näkee yhä ympäristön kirjastot", all(nakyy("Aikuinen", lib[n]) for n in ("Elokuvat", "Sarjat")), politiikka("Aikuinen"))
    check("perheenjäsen ei näe", nakyy("Veli", aikuis) is False, politiikka("Veli"))
    st, js, _ = b.api("POST", "/api/admin/kirjastot", {"name": "aikuisviihde", "type": "movies", "paths": ["/media/musiikki"]}, csrf=csrf)
    check("sama nimi: 409", st == 409 and js.get("message") == "kirjasto_olemassa", (st, js))
    st, js, _ = b.api("POST", "/api/admin/kirjastot", {"name": "Päällekkäin", "type": "movies", "paths": ["/media/aikuiset/x"]}, csrf=csrf)
    check("päällekkäinen kansio: 400", st == 400, (st, js))
    for bad in (["/etc"], ["/media"], ["/media/../etc"], []):
        st, js, _ = b.api("POST", "/api/admin/kirjastot", {"name": "Huono", "type": "movies", "paths": bad}, csrf=csrf)
        check(f"huono polku {bad}: 400", st == 400, (st, js))
    st, js, _ = b.api("POST", "/api/admin/kirjastot", {"name": "Huono", "type": "books", "paths": ["/media/musiikki"]}, csrf=csrf)
    check("tuntematon tyyppi: 400", st == 400, (st, js))

    print("4. Kotivideot ilman verkkohakuja")
    st, js, _ = b.api("POST", "/api/admin/kirjastot", {"name": "Kotivideot", "type": "homevideos", "paths": ["/media/koti"]}, csrf=csrf)
    check("kotivideot luotu", st == 200, (st, js))
    koti = js["id"]
    f = jf_state()["folders"]["Kotivideot"]
    opts = f["LibraryOptions"]
    check("elokuvatyyppinen kirjasto", f["CollectionType"] == "movies", f["CollectionType"])
    check("ei internetin lähteitä", opts.get("EnableInternetProviders") is False
          and all(t.get("MetadataFetchers") == [] for t in opts.get("TypeOptions", [])), opts)
    st, data, _ = b.api("GET", "/api/admin/kirjastot")
    kl = next(x for x in data["libraries"] if x["name"] == "Kotivideot")
    check("listassa tyyppi homevideos, lähde deplex, ei jaettu", kl["type"] == "homevideos" and kl["source"] == "deplex" and not kl["shared"], kl)

    print("5. Kuka näkee")
    st, _, _ = b.api("PUT", f"/api/admin/kirjastot/{aikuis}/nakyvyys", {"profiilit": {aik["id"]: True}}, csrf=csrf)
    check("jako aikuiselle 200", st == 200, st)
    check("aikuinen näkee aikuisviihteen", nakyy("Aikuinen", aikuis) is True, politiikka("Aikuinen"))
    check("aikuinen ei näe jakamattomia kotivideoita", nakyy("Aikuinen", koti) is False)
    check("aikuinen näkee yhä ympäristön kirjastot", nakyy("Aikuinen", lib["Elokuvat"]) is True)
    st, _, _ = b.api("PUT", f"/api/admin/kirjastot/{koti}/nakyvyys", {"kaikille": True}, csrf=csrf)
    check("kotivideot kaikille", st == 200 and nakyy("Veli", koti) is True, politiikka("Veli"))
    check("kaikille jaettu ei näy lapselle ilman valintaa", nakyy("Lapsi", koti) is False)
    st, _, _ = b.api("PUT", f"/api/admin/kirjastot/{koti}/nakyvyys", {"profiilit": {lapsi["id"]: True}}, csrf=csrf)
    check("lapselle erikseen", st == 200 and nakyy("Lapsi", koti) is True, politiikka("Lapsi"))
    # 0.10.1: kotivideot kerrotaan käyttöliittymälle omana tyyppinään, ja lapsen valikosta ne jäävät pois
    # (niillä ei ole ikärajaa, joten lapselle ne olisivat aina tyhjiä).
    st, js, _ = b.api("GET", "/api/libraries")
    check("ylläpitäjälle tyyppi homevideos", st == 200 and any(l["id"] == koti and l["type"] == "homevideos" for l in js["libraries"]), js)
    b.api("POST", "/api/session/profile", {"profileId": lapsi["id"]}, csrf=csrf)
    st, js, _ = b.api("GET", "/api/libraries")
    check("lapsen valikossa ei kotivideoita", st == 200 and all(l["id"] != koti for l in js["libraries"]) and js["libraries"], js)
    b.api("POST", "/api/session/profile", {"profileId": owner, "pin": "2468"}, csrf=csrf)
    st, _, _ = b.api("PUT", f"/api/admin/kirjastot/{aikuis}/nakyvyys", {"profiilit": {owner: False}}, csrf=csrf)
    check("ylläpitäjän pääprofiilia ei voi rajata", st == 200 and nakyy("Aino", aikuis) is True)
    st, _, _ = b.api("PUT", f"/api/admin/kirjastot/{aikuis}/nakyvyys", {"profiilit": {"00000000-0000-0000-0000-000000000000": True}}, csrf=csrf)
    check("tuntematon profiili: 400", st == 400, st)

    print("6. Toisen tilin katto")
    st, _, _ = b.api("PUT", f"/api/admin/kirjastot/{lib['Elokuvat']}/nakyvyys",
                     {"profiilit": {names["Veli Testi"]["id"]: False}}, csrf=csrf)
    check("elokuvat pois perheenjäseneltä", st == 200 and nakyy("Veli", lib["Elokuvat"]) is False, politiikka("Veli"))
    v, vme = kayttaja("testi-sub-veli", "Veli Testi", ["role-user"])
    vcsrf, vowner = vme["csrf"], vme["ownerId"]
    v.api("POST", "/api/session/profile", {"profileId": vowner}, csrf=vcsrf)
    v.api("POST", f"/api/profiles/{vowner}/pin", {"pin": "1357"}, csrf=vcsrf)
    st, vlapsi, _ = v.api("POST", "/api/profiles", {"name": "Velin aikuinen", "kind": "adult", "allowedLibraries": []}, csrf=vcsrf)
    check("perheenjäsen luo aikuisprofiilin", st == 200, (st, vlapsi))
    ID["Velin aikuinen"] = vlapsi["id"]
    v.api("POST", "/api/session/profile", {"profileId": vlapsi["id"]}, csrf=vcsrf)
    check("alaprofiili ei näe enempää kuin tilin pääprofiili", nakyy("Velin aikuinen", lib["Elokuvat"]) is False
          and nakyy("Velin aikuinen", lib["Sarjat"]) is True, politiikka("Velin aikuinen"))
    v.api("POST", "/api/session/profile", {"profileId": vowner, "pin": "1357"}, csrf=vcsrf)
    st, _, _ = v.api("PATCH", f"/api/profiles/{vowner}", {"name": "Veli", "allowedLibraries": []}, csrf=vcsrf)
    check("pääprofiilin oma muokkaus ei poista ylläpidon rajausta", st == 200 and nakyy("Veli", lib["Elokuvat"]) is False,
          (st, politiikka("Veli")))

    print("7. Nimen vaihto")
    b, me = kayttaja("testi-sub-aino", "Aino Testi", ["role-admin"])
    csrf = me["csrf"]
    b.api("POST", "/api/session/profile", {"profileId": owner, "pin": "2468"}, csrf=csrf)
    st, js, _ = b.api("PUT", f"/api/admin/kirjastot/{aikuis}", {"name": "Aikuisille"}, csrf=csrf)
    check("nimi vaihtui, tunniste vaihtui", st == 200 and js["id"] and js["id"] != aikuis, (st, js))
    uusi = js["id"]
    check("aikuinen näkee yhä (valinta seurasi)", nakyy("Aikuinen", uusi) is True, politiikka("Aikuinen"))
    check("perheenjäsen ei yhä näe", nakyy("Veli", uusi) is False)
    st, js, _ = b.api("PUT", f"/api/admin/kirjastot/{uusi}", {"name": "Kotivideot"}, csrf=csrf)
    check("varattu nimi: 409", st == 409, (st, js))
    st, js, _ = b.api("PUT", f"/api/admin/kirjastot/{lib['Elokuvat']}", {"name": "Leffat"}, csrf=csrf)
    check("ympäristön kirjasto lukittu: 409", st == 409 and js.get("message") == "kirjasto_lukittu", (st, js))
    st, js, _ = b.api("DELETE", f"/api/admin/kirjastot/{lib['Elokuvat']}", csrf=csrf)
    check("ympäristön kirjastoa ei voi poistaa", st == 409, (st, js))

    print("8. Kansiot ja lisälevy")
    jf_ctl("/_test/media-dirs", {"/media": ["aikuiset", "elokuvat", "koti", "musiikki", "sarjat"], "/media2": ["videot"]})
    st, data, _ = b.api("GET", "/api/admin/kirjastot")
    check("lisälevy näkyy juurena", next(r for r in data["roots"] if r["path"] == "/media2")["used"], data["roots"])
    st, js, _ = b.api("PUT", f"/api/admin/kirjastot/{koti}", {"paths": ["/media/koti", "/media2/videot"]}, csrf=csrf)
    check("kansio lisälevyltä lisätty", st == 200 and sorted(jf_state()["folders"]["Kotivideot"]["Locations"]) == ["/media/koti", "/media2/videot"],
          (st, js, jf_state()["folders"]["Kotivideot"]["Locations"]))
    st, js, _ = b.api("PUT", f"/api/admin/kirjastot/{koti}", {"paths": ["/media2/videot"]}, csrf=csrf)
    check("kansio poistettu", st == 200 and jf_state()["folders"]["Kotivideot"]["Locations"] == ["/media2/videot"], (st, js))
    st, js, _ = b.api("PUT", f"/api/admin/kirjastot/{koti}", {"paths": []}, csrf=csrf)
    check("viimeistä kansiota ei voi poistaa", st == 400, (st, js))
    st, js, _ = b.api("PUT", f"/api/admin/kirjastot/{koti}", {"paths": ["/media/elokuvat"]}, csrf=csrf)
    check("toisen kirjaston kansio: 400", st == 400, (st, js))

    print("9. Profiilieditorin 'ei mitään' ja poisto")
    st, _, _ = b.api("PATCH", f"/api/profiles/{aik['id']}", {"name": "Aikuinen", "allowedLibraries": ["none"]}, csrf=csrf)
    pol = politiikka("Aikuinen")
    check("none: aikuinen ei näe mitään (ei kaikkea)", st == 200 and pol["EnableAllFolders"] is False and pol["EnabledFolders"] == [], (st, pol))
    b.api("PATCH", f"/api/profiles/{aik['id']}", {"name": "Aikuinen", "allowedLibraries": [uusi]}, csrf=csrf)
    check("aikuisella vain aikuisille", politiikka("Aikuinen")["EnabledFolders"] == [uusi], politiikka("Aikuinen"))
    st, js, _ = b.api("DELETE", f"/api/admin/kirjastot/{uusi}", csrf=csrf)
    check("poisto 200, Jellyfinistä pois", st == 200 and "Aikuisille" not in jf_state()["folders"], (st, js))
    st, profs, _ = b.api("GET", "/api/profiles")
    a = next(p for p in profs["profiles"] if p["name"] == "Aikuinen")
    check("aikuisen lista ei muuttunut tyhjäksi (= kaikki)", a["allowedLibraries"] == ["none"], a["allowedLibraries"])
    pol = politiikka("Aikuinen")
    check("aikuinen ei näe mitään poiston jälkeen", pol["EnableAllFolders"] is False and pol["EnabledFolders"] == [], pol)

    print("10. Ydin uudelleen")
    ops_alku = len(jf_state()["lib_ops"])
    kaynnista("vain-ydin")
    s = jf_state()
    ops = [o for o in s["lib_ops"][ops_alku:] if o["op"] in ("luonti", "poisto", "polku", "polku-pois", "nimi")]
    check("käynnistys ei luo, poista eikä lisää kansioita", ops == [], ops)
    check("kirjastot ennallaan", sorted(s["folders"]) == ["Elokuvat", "Kotivideot", "Sarjat"], sorted(s["folders"]))
    check("näkyvyys säilyi", nakyy("Veli", koti) is True and nakyy("Veli", lib["Elokuvat"]) is False and nakyy("Lapsi", koti) is True)

    print("11. Yksityinen kirjasto")
    b, me = kayttaja("testi-sub-aino", "Aino Testi", ["role-admin"])
    csrf = me["csrf"]
    b.api("POST", "/api/session/profile", {"profileId": owner, "pin": "2468"}, csrf=csrf)
    st, js, _ = b.api("POST", "/api/admin/kirjastot", {"name": "Salainen", "type": "movies", "paths": ["/media/aikuiset"]}, csrf=csrf)
    sal = js["id"]
    st, _, _ = b.api("PUT", f"/api/admin/kirjastot/{sal}/nakyvyys", {"yksityinen": True}, csrf=csrf)
    check("merkitty yksityiseksi", st == 200, st)
    check("ylläpitäjän tavallinen näkymä ei näe yksityistä", nakyy("Aino", sal) is False, politiikka("Aino"))
    check("ylläpitäjä näkee yhä tavalliset", nakyy("Aino", lib["Elokuvat"]) is True and nakyy("Aino", koti) is True, politiikka("Aino"))
    st, data, _ = b.api("GET", "/api/admin/kirjastot")
    sl = next(x for x in data["libraries"] if x["name"] == "Salainen")
    aino = next(x for x in data["profiles"] if x["id"] == owner)
    check("listassa yksityinen, oikeus muutoksen tekijälle", sl["private"] and sal in aino["sees"], (sl, aino["sees"]))
    st, js, _ = b.api("PUT", f"/api/admin/kirjastot/{sal}/nakyvyys", {"profiilit": {lapsi["id"]: True}}, csrf=csrf)
    check("ei lapselle", st == 400, (st, js))
    st, js, _ = b.api("PUT", f"/api/admin/kirjastot/{sal}/nakyvyys", {"kaikille": True}, csrf=csrf)
    check("ei kaikille", st == 400, (st, js))
    st, _, _ = b.api("PUT", f"/api/admin/kirjastot/{sal}/nakyvyys", {"profiilit": {aik["id"]: True}}, csrf=csrf)
    check("oikeus aikuiselle, tavallinen näkymä ennallaan", st == 200 and nakyy("Aikuinen", sal) is False)

    print("12. Yksityinen tila")
    Y = {"X-Deplex-Yksityinen": "1"}
    st, y, _ = b.api("GET", "/api/yksityinen")
    check("tila: saatavilla, ei PIN-koodia, lukossa", st == 200 and y["available"] and not y["pinSet"] and not y["unlocked"] and y["libraries"] == [], y)
    st, js, _ = b.api("GET", "/api/libraries", extra=Y)
    check("lukossa otsake ei auta (403 yksityinen_lukittu)", st == 403 and js.get("message") == "yksityinen_lukittu", (st, js))
    st, y, _ = b.api("POST", "/api/yksityinen/pin", {"pin": "8642"}, csrf=csrf)
    check("PIN asetettu ja tila auki", st == 200 and y["unlocked"], (st, y))
    st, js, _ = b.api("GET", "/api/libraries", extra=Y)
    check("yksityisessä tilassa vain yksityinen kirjasto", st == 200 and [x["name"] for x in js["libraries"]] == ["Salainen"], (st, js))
    st, js, _ = b.api("GET", "/api/libraries")
    check("tavallisessa näkymässä ei yksityistä", "Salainen" not in [x["name"] for x in js["libraries"]], js)
    varjo = [u for u in jf_state()["users"].values() if u["Name"] == "y-" + owner.replace("-", "")[:12]]
    check("varjokäyttäjä: vain yksityinen kirjasto, piilotettu, ei suoraa TV:tä",
          len(varjo) == 1 and varjo[0]["Policy"]["EnableAllFolders"] is False and varjo[0]["Policy"]["EnabledFolders"] == [sal]
          and varjo[0]["Policy"]["IsHidden"] and not varjo[0]["Policy"]["EnableLiveTvAccess"], varjo and varjo[0]["Policy"])
    st, y, _ = b.api("GET", "/api/yksityinen")
    check("tila auki: kirjaston nimi näkyy", y["unlocked"] and [x["name"] for x in y["libraries"]] == ["Salainen"], y)
    b.api("POST", "/api/yksityinen/lukitse", {}, csrf=csrf)
    st, js, _ = b.api("GET", "/api/libraries", extra=Y)
    check("lukitse sulkee", st == 403, (st, js))
    st, js, _ = b.api("POST", "/api/yksityinen/avaa", {"pin": "0000"}, csrf=csrf)
    check("väärä PIN", st == 403 and js.get("error") == "wrong_pin", (st, js))
    st, js, _ = b.api("POST", "/api/yksityinen/avaa", {"pin": "8642"}, csrf=csrf)
    check("oikea PIN avaa", st == 200 and js["unlocked"], (st, js))
    st, js, _ = b.api("GET", "/api/libraries", extra=Y)
    check("auki taas", st == 200 and len(js["libraries"]) == 1, (st, js))
    b.api("POST", "/api/session/profile", {"profileId": lapsi["id"]}, csrf=csrf)
    st, js, _ = b.api("POST", "/api/yksityinen/avaa", {"pin": "8642"}, csrf=csrf)
    check("lapsiprofiili ei avaa", st == 403, (st, js))
    st, y, _ = b.api("GET", "/api/yksityinen")
    check("lapselle ei saatavilla", st == 200 and not y["available"], y)
    b.api("POST", "/api/session/profile", {"profileId": owner, "pin": "2468"}, csrf=csrf)
    st, js, _ = b.api("GET", "/api/libraries", extra=Y)
    check("profiilin vaihto lukitsi", st == 403, (st, js))

    print("13. Yksityisen nimi, yksityisyyden poisto ja poisto")
    st, js, _ = b.api("PUT", f"/api/admin/kirjastot/{sal}", {"name": "Salaisempi"}, csrf=csrf)
    sal2 = js["id"]
    varjo = [u for u in jf_state()["users"].values() if u["Name"] == "y-" + owner.replace("-", "")[:12]]
    check("nimen vaihto: varjokäyttäjän oikeus seurasi", st == 200 and varjo[0]["Policy"]["EnabledFolders"] == [sal2], (st, varjo[0]["Policy"]))
    st, _, _ = b.api("PUT", f"/api/admin/kirjastot/{sal2}/nakyvyys", {"yksityinen": False}, csrf=csrf)
    check("tavalliseksi: oikeudet muuttuivat tavallisiksi valinnoiksi", st == 200 and nakyy("Aikuinen", sal2) is True, politiikka("Aikuinen"))
    check("tavalliseksi: muut eivät näe", nakyy("Veli", sal2) is False)
    varjo = [u for u in jf_state()["users"].values() if u["Name"] == "y-" + owner.replace("-", "")[:12]]
    check("varjokäyttäjällä ei enää kirjastoja", varjo[0]["Policy"]["EnabledFolders"] == [], varjo[0]["Policy"])
    st, _, _ = b.api("DELETE", f"/api/admin/kirjastot/{sal2}", csrf=csrf)
    check("poisto", st == 200 and "Salaisempi" not in jf_state()["folders"])

    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: " + "; ".join(FAILS))
        sys.exit(1)
    print("Kirjastojen hallinnan testit läpi.")


if __name__ == "__main__":
    main()
