#!/usr/bin/env python3
"""Elokuvien versiot, karuselli ja oppaan luokat (beta.15) rajapinnan kautta.

Ajetaan puhtaaseen tietokantaan (aja_testit.sh). Testi-Jellyfiniin lisätään neljä tuplaryhmää
(/_test/versions), ja ydin käynnistetään uudelleen, jotta se kokoaa ryhmät.
  V1. ryhmät kootaan käynnistyksessä (loki)
  V2. aikuinen: listalla yksi kortti elokuvaa kohden, Jellyfin sai excludeItemIds-listan, kokonaismäärä täsmää
  V3. versiovalinta: järjestys, kieli, laatu, HDR, osat, näyte viimeisenä, nykyinen merkitty
  V4. piilotettu versio aukeaa suoralla osoitteella, ja toisto alkaa
  V5. lapsi: suomeksi puhuttu ensin; versio, jota lapsi ei saa nähdä, ei vie elokuvaa listalta
  V6. haku, samankaltaiset ja etusivu ilman tuplia; karusellissa enintään 10, hero = ensimmäinen
  V7. opas: kind=movie / sports koko oppaasta, väärä luokka 400, ilman luokkaa ennallaan (enintään 24 h)
"""
import os
import sys
import time
from datetime import datetime, timezone

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import hashlib

from api_testi import FAILS, Browser, check, jf_ctl, jf_state, oidc_ctl, ydin_log_count  # noqa: E402
from toisto_testi import restart_core  # noqa: E402


def gid_of(key):
    """Testi-Jellyfinin tunniste (mock_jellyfin.gid)."""
    return hashlib.md5(key.encode()).hexdigest()


def ids(lst):
    return [i["id"] for i in lst]


def main():
    end = time.time() + 30
    while ydin_log_count("Jellyfin valmiina") < 1 and time.time() < end:
        time.sleep(0.3)
    jf_ctl("/_test/versions", {})
    before = ydin_log_count("elokuvien versiot koottu")
    check("ydin käynnistyy uudelleen", restart_core())
    end = time.time() + 20
    while ydin_log_count("elokuvien versiot koottu") <= before and time.time() < end:
        time.sleep(0.3)
    print("V1. Ryhmät kootaan käynnistyksessä")
    check("loki: elokuvien versiot koottu", ydin_log_count("elokuvien versiot koottu") > before)

    oidc_ctl("/_test/user", {"user": {"sub": "testi-sub-aino", "name": "Aino Testi", "groups": ["role-admin"]}, "reset_sso": True})
    b = Browser()
    b.login()
    st, me, _ = b.api("GET", "/api/me")
    csrf = me["csrf"]
    st, _, _ = b.api("POST", "/api/session/profile", {"profileId": me["ownerId"]}, csrf=csrf)
    st, libs, _ = b.api("GET", "/api/libraries")
    lib = {l["name"]: l["id"] for l in libs["libraries"]}

    print("V2. Aikuinen: yksi kortti elokuvaa kohden")
    n_ex = len(jf_state()["excludes"])
    st, items, _ = b.api("GET", f"/api/items?parentId={lib['Elokuvat']}&type=movie&sort=name&limit=200")
    names = [i["name"] for i in items["items"]]
    check("jokainen versioitu elokuva kerran", all(names.count(n) == 1 for n in ("Lumikuningatar", "Kaksiosainen", "Tähtiretki", "Ikäraja")), names)
    check("kokonaismäärä = 4 tavallista + 4 versioitua", items["total"] == 8 and len(items["items"]) == 8, (items["total"], names))
    ex = jf_state()["excludes"][n_ex:]
    sent = set(ex[-1].split(",")) if ex else set()
    expect = {gid_of(k) for k in ("v-lumi-fi", "v-lumi-fisd", "v-osa2", "v-esi", "v-ika-fi")}
    check("Jellyfin sai piilotettavat (excludeItemIds), ei ensisijaisia", sent == expect, (sorted(sent), sorted(expect)))
    by = {i["name"]: i for i in items["items"]}
    check("aikuiselle alkuperäinen kieli paras kuva (englanti 1080p)", by["Lumikuningatar"]["id"] == gid_of("v-lumi-en"), by["Lumikuningatar"]["id"])
    check("kaksiosaisesta osa 1", by["Kaksiosainen"]["id"] == gid_of("v-osa1"))
    check("esikatselu ei ole kortin versio", by["Tähtiretki"]["id"] == gid_of("v-tayde"))
    check("4K HDR ennen SD:tä", by["Ikäraja"]["id"] == gid_of("v-ika-en"))
    st, all_items, _ = b.api("GET", "/api/items?type=movie&limit=200")
    check("myös kirjastojen yli (ilman parentId) ilman tuplia", sorted(i["name"] for i in all_items["items"]) == sorted(names), [i["name"] for i in all_items["items"]])
    st, p1, _ = b.api("GET", f"/api/items?parentId={lib['Elokuvat']}&type=movie&sort=name&limit=3&start=0")
    st, p2, _ = b.api("GET", f"/api/items?parentId={lib['Elokuvat']}&type=movie&sort=name&limit=5&start=3")
    check("sivutus pysyy ehjänä (3 + 5 = koko lista)", [i["name"] for i in p1["items"] + p2["items"]] == names and p1["total"] == 8, ([i["name"] for i in p1["items"]], [i["name"] for i in p2["items"]]))

    print("V3. Versiovalinta")
    st, d, _ = b.api("GET", f"/api/items/{gid_of('v-lumi-en')}")
    vs = d.get("versions") or []
    check("kolme versiota, nykyinen ensin", st == 200 and len(vs) == 3 and vs[0]["current"] and vs[0]["id"] == gid_of("v-lumi-en"), vs)
    check("englanti 1080p, suomeksi puhuttu 1080p, suomeksi puhuttu SD",
          [(v["language"], v["dub"], v["quality"]) for v in vs] == [("eng", False, "1080p"), ("fin", True, "1080p"), ("fin", True, "SD")], vs)
    check("versiot erottuvat ilman tiedostonimeä", all(v["hint"] is None for v in vs), [v["hint"] for v in vs])
    st, d, _ = b.api("GET", f"/api/items/{gid_of('v-osa1')}")
    check("osat 1 ja 2", [v["part"] for v in d["versions"]] == [1, 2], d["versions"])
    st, d, _ = b.api("GET", f"/api/items/{gid_of('v-tayde')}")
    check("näyte viimeisenä ja merkittynä", [v["sample"] for v in d["versions"]] == [False, True], d["versions"])
    st, d, _ = b.api("GET", f"/api/items/{gid_of('v-ika-en')}")
    check("4K HDR merkitty", d["versions"][0]["quality"] == "4K" and d["versions"][0]["hdr"] is True, d["versions"])
    st, d, _ = b.api("GET", f"/api/items/{gid_of('m1')}")
    check("tavallisella elokuvalla ei versiovalintaa", st == 200 and d["versions"] == [], d.get("versions"))
    check("samankaltaisissa ei saman elokuvan versioita eikä tuplia",
          not any(i["id"] in {gid_of(k) for k in ("v-lumi-fi", "v-lumi-fisd", "v-osa2", "v-esi", "v-ika-fi")} for i in d["similar"]),
          ids(d["similar"]))

    print("V4. Piilotettu versio suoralla osoitteella")
    st, d, _ = b.api("GET", f"/api/items/{gid_of('v-lumi-fi')}")
    check("aukeaa ja on merkitty nykyiseksi", st == 200 and [v["current"] for v in d["versions"]] == [False, True, False], (st, d.get("versions")))
    st, pb, _ = b.api("POST", f"/api/playback/{gid_of('v-lumi-fi')}", {"caps": {}}, csrf=csrf, extra={"X-Real-Ip": "10.20.1.12"})
    check("toisto alkaa piilotetusta versiosta", st == 200 and bool(pb.get("url")), (st, pb))

    print("V6. Haku, etusivu ja karuselli")
    st, s, _ = b.api("GET", "/api/search?q=Lumikuningatar")
    check("haussa yksi Lumikuningatar", [i["name"] for i in s["items"]].count("Lumikuningatar") == 1, [i["name"] for i in s["items"]])
    st, home, _ = b.api("GET", "/api/home")
    heroes = home.get("heroes") or []
    check("karusellissa 2–10 nostoa, hero = ensimmäinen", 2 <= len(heroes) <= 10 and home["hero"]["id"] == heroes[0]["id"], len(heroes))
    check("karusellissa ei tuplia", len({h["name"] for h in heroes}) == len(heroes), [h["name"] for h in heroes])
    check("karusellissa vain elokuvia, joilla taustakuva ja kuvaus", all(h["type"] == "movie" and h["images"]["backdrop"] and h["overview"] for h in heroes))
    latest = next(r for r in home["rows"] if r["kind"] == "latest" and r["libraryType"] == "movies")
    lnames = [i["name"] for i in latest["items"]]
    check("uusimmat-rivillä ei tuplia", len(set(lnames)) == len(lnames), lnames)
    lumi = next(i for i in latest["items"] if i["name"] == "Lumikuningatar")
    check("uusimmat-rivillä profiilin paras versio, vaikka uusin lisäys oli toinen", lumi["id"] == gid_of("v-lumi-en"), lumi["id"])

    print("V5. Lapsiprofiili")
    st, child, _ = b.api("POST", "/api/profiles", {"name": "Lapsi", "kind": "child", "maxRating": "7",
                                                   "allowedLibraries": [lib["Elokuvat"]], "avatarColor": "#4caf50"}, csrf=csrf)
    st, me2, _ = b.api("POST", "/api/session/profile", {"profileId": child["id"]}, csrf=csrf)
    check("lapsiprofiili valittu", st == 200 and me2["profile"]["kind"] == "child", st)
    st, items, _ = b.api("GET", f"/api/items?parentId={lib['Elokuvat']}&type=movie&sort=name&limit=200")
    by = {i["name"]: i for i in items["items"]}
    check("lapselle suomeksi puhuttu, paras kuva", by.get("Lumikuningatar", {}).get("id") == gid_of("v-lumi-fi"), by.get("Lumikuningatar"))
    check("Ikäraja näkyy lapselle (K-7-versio), vaikka aikuisen paras on K-12", by.get("Ikäraja", {}).get("id") == gid_of("v-ika-fi"), sorted(by))
    st, d, _ = b.api("GET", f"/api/items/{gid_of('v-ika-fi')}")
    check("lapselle ei versiovalintaa, kun vain yksi versio näkyy", st == 200 and d["versions"] == [], d.get("versions"))
    st, d, _ = b.api("GET", f"/api/items/{gid_of('v-lumi-fi')}")
    check("lapsen versiojärjestys: suomeksi 1080p, suomeksi SD, englanti",
          [(v["language"], v["quality"]) for v in d["versions"]] == [("fin", "1080p"), ("fin", "SD"), ("eng", "1080p")], d["versions"])

    print("V7. Oppaan luokat")
    st, _, _ = b.api("POST", "/api/session/profile", {"profileId": me["ownerId"]}, csrf=csrf)
    st, g, _ = b.api("GET", "/api/livetv/guide?kind=movie")
    progs = g.get("programs") or []
    span = (max(datetime.fromisoformat(p["start"].replace("Z", "+00:00")) for p in progs) - datetime.now(timezone.utc)).total_seconds() / 3600 if progs else 0
    check("elokuvat: vain elokuvia", st == 200 and progs and all(p["isMovie"] for p in progs), (st, len(progs)))
    check("elokuvat koko oppaasta (yli 5 vrk eteenpäin)", span > 120, round(span))
    check("vastaus kertoo luokan", g.get("kind") == "movie", g.get("kind"))
    st, g2, _ = b.api("GET", "/api/livetv/guide?kind=sports")
    check("urheilu: vain urheilua", st == 200 and g2["programs"] and all(p["isSports"] for p in g2["programs"]), len(g2.get("programs") or []))
    st, _, _ = b.api("GET", "/api/livetv/guide?kind=news")
    check("tuntematon luokka 400", st == 400, st)
    st, g3, _ = b.api("GET", "/api/livetv/guide?hours=100")
    hours = (datetime.fromisoformat(g3["end"].replace("Z", "+00:00")) - datetime.fromisoformat(g3["start"].replace("Z", "+00:00"))).total_seconds() / 3600
    check("ilman luokkaa ennallaan: enintään 24 h", st == 200 and hours == 24 and g3.get("kind") is None, (st, hours))
    check("ei tunnisteita Jellyfinin kyselyissä", not jf_state()["leaks"])

    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: " + "; ".join(FAILS))
        sys.exit(1)
    print("Kaikki versiotestit läpi.")


if __name__ == "__main__":
    main()
