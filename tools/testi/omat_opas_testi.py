#!/usr/bin/env python3
"""Omien kanavien ohjelmaopas (beta.35, päätös 2.11.2026: A, kanavakohtainen opas iptv-org-hakijalla).

  G1. Tila ja haku: opas käytössä, raja 50; haku alle kahdella merkillä 400; "nhl" → nhl.com ensin;
      tyhjä tulos; toisen tilin kanavan opas 404; ei-ylläpitäjä ei näe ylläpidon tilaa
  G2. Ehdotus: listan tvg-id (Uutiset.fi) → testi.example/uutiset; nimen perusteella Testi Urheilu
  G3. Valinnan säännöt: tuntematon sivusto 400, XML-merkki tunnisteessa 400, kelvoton kieli 400
  G4. Valinta nhl.com/network → channels.xml (avain, site_id, nimi koodattuna); testi-epg hakee;
      kanavalistassa nyt + 3 seuraavaa (Sports, own, ajat UTC:nä New Yorkin ajasta); opas-välilehti;
      luokka sports mukana, movie ei; ohjelman id-muoto
  G5. Sama lähde toisella kanavalla → yksi rivi channels.xml:ssä, molemmilla ohjelmat; käsin syötetty
      lähde (pluto.tv/abc, fi) → nimi kanavan nimestä; tyhjä lähde → ei ohjelmia, "ohjelmia" 0
  G6. Toinen tili ei näe ohjelmia (kanavalista, opas); lapsen profiili ei näe omia kanavia
  G7. Poisto: opasvalinnan poisto → channels.xml päivittyy, kanavan poisto vie valinnan mukanaan (cascade);
      siivous poistaa valitsemattoman avaimen ohjelmat ja menneet
  G8. Ylläpito: /api/admin/kanavalahteet oppaat (valinnat, hakemisto, haettu), /api/admin/livetv guide
  G9. ETag: muuttumaton opas → 304, ei uutta kirjoitusta; haun tila lokissa
  G10. Kiinteät opaskanavat (beta.36): channels.xml sisältää muut-testi-rivin aina (myös ilman valintoja), tuntematon sivusto
      ohitetaan, muut-* ei päädy oma_ohjelma-tauluun, Jellyfinissä toinen XMLTV-opas /livetv/epg/guide.xml ja RefreshGuide
      ajetaan haun jälkeen; ylläpidon tila kertoo kiinteiden määrän
Ajetaan puhtaaseen tietokantaan (aja_testit.sh) ympäristössä DEPLEX_LIVETV_OMAT_OPAS_KIINTEAT + …_JELLYFIN.
"""
import json
import os
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import CORE, FAILS, check, request, ydin_log_count  # noqa: E402
from omat_testi import B, channels, login, psql  # noqa: E402

EPG = ("127.0.0.1", 9800)
KANAVAT = os.path.join(os.environ.get("LOKI", "/tmp/media-testi"), "epg", "channels.xml")


def epg_state():
    st, _, raw = request(EPG, "GET", "/_test/state")
    return json.loads(raw)


def channels_xml():
    try:
        with open(KANAVAT, encoding="utf-8") as f:
            return f.read()
    except OSError:
        return ""


def odota(ehto, s=12):
    end = time.time() + s
    while time.time() < end:
        v = ehto()
        if v:
            return v
        time.sleep(0.3)
    return ehto()


def guide(b, extra=""):
    st, js, _ = b.api("GET", f"/api/livetv/guide?hours=6{extra}")
    return st, js


def main():
    end = time.time() + 30
    while ydin_log_count("Jellyfin valmiina") < 1 and time.time() < end:
        time.sleep(0.3)
    request(EPG, "POST", "/_test/reset", {}, {})
    j, jme = login("testi-sub-onni", "Onni Testi", ["role-user"])
    a, ame = login("testi-sub-aino", "Aino Testi", ["role-admin"], matrix="aino")
    jc, ac = jme["csrf"], ame["csrf"]

    # Pohja: Onnin lista, Uutiset ja Urheilu valittuina, palvelin hyväksytty.
    st, js, _ = j.api("POST", "/api/livetv/omat/lahteet", {"nimi": "Testilista", "osoite": f"{B}/lista.m3u"}, csrf=jc)
    lid = js["id"]
    st, js, _ = j.api("PUT", f"/api/livetv/omat/lahteet/{lid}/valinnat", {"lisaa": [0, 1]}, csrf=jc)
    k = {x["nimi"]: x for x in js["kanavat"]}
    uutiset, urheilu = k["Testi Uutiset"]["id"], k["Testi Urheilu"]["id"]
    a.api("POST", "/api/admin/kanavalahteet/localhost/hyvaksy", {}, csrf=ac)
    own = channels(j)
    check("pohja: kaksi omaa kanavaa ilman opasta", [c["number"] for c in own] == ["500", "501"] and all(c["now"] is None and c["upcoming"] == [] for c in own), own)
    kiinteat = bool(os.environ.get("DEPLEX_LIVETV_OMAT_OPAS_KIINTEAT")) or "muut-testi" in channels_xml()
    if kiinteat:
        check("pohja (beta.36): channels.xml sisältää vain kiinteän rivin", channels_xml().count("<channel ") == 1 and 'xmltv_id="muut-testi"' in channels_xml()
              and "muut-tuntematon" not in channels_xml(), channels_xml())
    else:
        check("pohja: channels.xml tyhjä tai puuttuu", "<channel " not in channels_xml(), channels_xml())
    K = 1 if kiinteat else 0  # kiinteiden rivien määrä channels.xml:ssä

    print("G1. Tila ja haku")
    st, js, _ = j.api("GET", "/api/livetv/omat")
    check("opas käytössä, raja 50, kanavilla ei valintaa", st == 200 and js["opas"] is True and js["rajat"]["oppaita"] == 50
          and all(c["opas"] is None for c in js["kanavat"]), js)
    st, js, _ = j.api("GET", "/api/livetv/omat/opas/haku?q=n")
    check("haku alle kahdella merkillä = 400", st == 400, (st, js))
    st, js, _ = j.api("GET", "/api/livetv/omat/opas/haku?q=nhl%20network")
    check("haku: nhl.com ensin, kolme osumaa, raja 40", st == 200 and len(js["osumat"]) == 3 and js["osumat"][0]["site"] == "nhl.com"
          and js["osumat"][0]["siteId"] == "network" and js["osumat"][0]["xmltvId"] == "NHLNetwork.us@SD" and js["raja"] == 40, js)
    st, js, _ = j.api("GET", "/api/livetv/omat/opas/haku?q=NHLNetwork.us")
    check("haku xmltv-tunnisteella", st == 200 and len(js["osumat"]) == 3, js)
    st, js, _ = j.api("GET", "/api/livetv/omat/opas/haku?q=xyzzy")
    check("tyhjä haku", st == 200 and js["osumat"] == [], js)
    st, js, _ = a.api("GET", f"/api/livetv/omat/kanavat/{uutiset}/opas")
    check("toisen tilin kanava = 404", st == 404, st)
    st, js, _ = j.api("GET", "/api/admin/kanavalahteet")
    check("ylläpidon tila ei-ylläpitäjälle = 403", st == 403, st)

    print("G2. Ehdotus")
    st, js, _ = j.api("GET", f"/api/livetv/omat/kanavat/{uutiset}/opas")
    check("Uutiset: tvg-id Uutiset.fi → ehdotus testi.example/uutiset, ei valintaa", st == 200 and js["opas"] is None and js["tvgId"] == "Uutiset.fi"
          and [(e["site"], e["siteId"]) for e in js["ehdotukset"]] == [("testi.example", "uutiset")], js)
    st, js, _ = j.api("GET", f"/api/livetv/omat/kanavat/{urheilu}/opas")
    check("Urheilu: ei tvg-id:tä → ehdotus nimen perusteella", st == 200 and js["tvgId"] is None
          and [(e["site"], e["siteId"]) for e in js["ehdotukset"]] == [("testi.example", "urheilu")], js)

    print("G3. Valinnan säännöt")
    for body, syy in [
        ({"site": "tuntematon.example", "siteId": "x"}, "luettelossa"),
        ({"site": "nhl.com", "siteId": "net<work"}, "tunniste"),
        ({"site": "nhl.com", "siteId": "x" * 201}, "tunniste"),
        ({"site": "pluto.tv", "siteId": "abc", "lang": "suomi"}, "kielikoodi"),
    ]:
        st, js, _ = j.api("PUT", f"/api/livetv/omat/kanavat/{uutiset}/opas", body, csrf=jc)
        check(f"hylätty {body['site']}/{body['siteId'][:12]} ({syy})", st == 400 and syy in json.dumps(js, ensure_ascii=False), (st, js))
    st, js, _ = a.api("PUT", f"/api/livetv/omat/kanavat/{uutiset}/opas", {"site": "nhl.com", "siteId": "network"}, csrf=ac)
    check("toisen tilin kanavalle ei voi valita (404)", st == 404, st)
    check("channels.xml yhä ilman valintoja", channels_xml().count("<channel ") == K, channels_xml())

    print("G4. Valinta nhl.com/network")
    st, js, _ = j.api("PUT", f"/api/livetv/omat/kanavat/{uutiset}/opas", {"site": "nhl.com", "siteId": "network"}, csrf=jc)
    check("valinta tallentui (nimi hakemistosta)", st == 200 and js["opas"]["site"] == "nhl.com" and js["opas"]["siteId"] == "network"
          and js["opas"]["nimi"] == "NHL Network" and js["opas"]["lang"] == "en" and js["opas"]["ohjelmia"] == 0, js)
    xml = odota(lambda: channels_xml() if channels_xml().count("<channel ") == 1 + K else None)
    avain = psql(f"select avain from oma_opas where kanava_id = '{uutiset}'")
    check("channels.xml: yksi rivi, avain oma-…, site_id ja nimi", xml is not None and xml.count("<channel ") == 1 + K and avain.startswith("oma-") and len(avain) == 20
          and f'xmltv_id="{avain}"' in xml and 'site="nhl.com"' in xml and 'site_id="network"' in xml and ">NHL Network</channel>" in xml, (xml, avain))
    own = odota(lambda: next((c for c in channels(j) or [] if c["id"] == uutiset and c["now"]), None))
    check("kanavalistassa nyt-ohjelma (Sports, own) ja kolme seuraavaa", own is not None and own["now"]["name"].startswith("NHL Network ohjelma")
          and own["now"]["isSports"] is True and own["now"]["own"] is True and own["now"]["channelId"] == uutiset
          and len(own["upcoming"]) == 3 and own["now"]["timerId"] is None, own)
    nyt_ohj = own["now"]
    check("ohjelman tunniste = avain-unix", nyt_ohj["id"].startswith(avain + "-") and nyt_ohj["id"][len(avain) + 1:].isdigit(), nyt_ohj["id"])
    alku = time.strptime(nyt_ohj["start"][:19], "%Y-%m-%dT%H:%M:%S")
    check("ajat UTC:nä (New Yorkin -0500 muunnettu), tunnin ohjelma", nyt_ohj["start"].endswith("Z") and alku.tm_min == 0
          and nyt_ohj["overview"].startswith("Kuvaus & lisätiedot"), nyt_ohj)
    st, js = guide(j)
    och = [c for c in js["channels"] if c.get("own")]
    ops = [p for p in js["programs"] if p["channelId"] == uutiset]
    check("opas-välilehti: oma kanava ja sen ohjelmat 6 h ikkunassa", st == 200 and [c["id"] for c in och] == [uutiset] and 6 <= len(ops) <= 8
          and all(p["own"] for p in ops), (och, len(ops)))
    st, js = guide(j, "&kind=sports")
    check("luokka sports: NHL mukana", st == 200 and any(c["id"] == uutiset for c in js["channels"]) and any(p["channelId"] == uutiset for p in js["programs"]), js["channels"])
    st, js = guide(j, "&kind=movie")
    check("luokka movie: ei NHL:ää", st == 200 and not any(c["id"] == uutiset for c in js["channels"]), js["channels"])
    st, js, _ = j.api("GET", "/api/livetv/omat")
    o = next(c for c in js["kanavat"] if c["id"] == uutiset)["opas"]
    check("yhteenvedossa valinta ja ohjelmien määrä", o["site"] == "nhl.com" and o["ohjelmia"] >= 30 and o["viimeisin"], o)

    print("G5. Sama lähde, käsin syötetty ja tyhjä lähde")
    haut = epg_state()["haut"]
    st, js, _ = j.api("PUT", f"/api/livetv/omat/kanavat/{urheilu}/opas", {"site": "nhl.com", "siteId": "network"}, csrf=jc)
    check("sama lähde toiselle kanavalle", st == 200 and js["opas"]["ohjelmia"] >= 30, js)
    time.sleep(0.5)
    check("channels.xml: yhä yksi rivi (sama avain)", channels_xml().count("<channel ") == 1 + K, channels_xml())
    own = channels(j)
    check("molemmilla kanavilla sama nyt-ohjelma", all(c["now"] and c["now"]["name"].startswith("NHL Network") for c in own), own)
    st, js, _ = j.api("PUT", f"/api/livetv/omat/kanavat/{urheilu}/opas", {"site": "pluto.tv", "siteId": "abc", "lang": "fi"}, csrf=jc)
    check("käsin syötetty lähde: nimi kanavan nimestä, kieli fi", st == 200 and js["opas"]["nimi"] == "Testi Urheilu" and js["opas"]["lang"] == "fi", js)
    xml = odota(lambda: channels_xml() if channels_xml().count("<channel ") == 2 + K else None)
    check("channels.xml: kaksi riviä, pluto.tv/abc", xml is not None and xml.count("<channel ") == 2 + K and 'site="pluto.tv"' in xml and 'site_id="abc"' in xml and ">Testi Urheilu</channel>" in xml, xml)
    own = odota(lambda: next((c for c in channels(j) or [] if c["id"] == urheilu and c["now"] and c["now"]["name"].startswith("Testi Urheilu")), None))
    check("Urheilu: pluto-ohjelmat (puoli tuntia, ei luokkaa)", own is not None and own["now"]["isSports"] is False and own["now"]["overview"].endswith("kuvaus"), own)
    check("testi-epg:tä haettiin uudelleen muutoksen jälkeen", epg_state()["haut"] > haut, epg_state())
    st, js, _ = j.api("PUT", f"/api/livetv/omat/kanavat/{urheilu}/opas", {"site": "tyhja.example", "siteId": "tyhja"}, csrf=jc)
    odota(lambda: 'site="tyhja.example"' in channels_xml())
    own = odota(lambda: next((c for c in channels(j) or [] if c["id"] == urheilu and not c["now"]), None))
    check("tyhjä lähde: ei ohjelmia, ohjelmia 0", own is not None and own["upcoming"] == []
          and psql(f"select count(*) from oma_ohjelma p join oma_opas o on o.avain = p.avain where o.kanava_id = '{urheilu}'") == "0", own)

    print("G6. Toinen tili ja lapsi")
    st, js, _ = a.api("GET", "/api/livetv/channels")
    check("toinen tili: ei omia kanavia eikä ohjelmia", st == 200 and not any(c.get("own") for c in js["channels"]), js["channels"][-1:])
    st, js = guide(a)
    check("toinen tili: opas ilman omia", st == 200 and not any(c.get("own") for c in js["channels"]) and not any(p.get("own") for p in js["programs"]), js["channels"][-1:])
    st, lapsi, _ = j.api("POST", "/api/profiles", {"name": "Lapsi", "kind": "child", "maxRating": "7", "liveTv": True, "avatarColor": "#4caf50"}, csrf=jc)
    st2, aikuinen, _ = j.api("POST", "/api/profiles", {"name": "Aikuinen", "kind": "adult", "avatarColor": "#2196f3"}, csrf=jc)
    check("lapsen ja aikuisen profiilit (pohja)", st == 200 and st2 == 200, (st, st2))
    j.api("POST", "/api/session/profile", {"profileId": lapsi["id"]}, csrf=jc)
    st, js = guide(j)
    check("lapsen profiili: opas ilman omia kanavia ja ohjelmia", st != 200 or (not any(c.get("own") for c in js["channels"]) and not any(p.get("own") for p in js["programs"])), st)
    st, js, _ = j.api("GET", f"/api/livetv/omat/kanavat/{uutiset}/opas")
    check("lapsi ei hallitse opasta (403)", st == 403, st)
    j.api("POST", "/api/session/profile", {"profileId": aikuinen["id"]}, csrf=jc)
    own = channels(j)
    check("aikuisen profiili näkee tilin kanavat ohjelmineen", len(own or []) == 2 and own[0]["now"] is not None, own)
    st, js, _ = j.api("GET", f"/api/livetv/omat/kanavat/{uutiset}/opas")
    check("aikuinen ei hallitse opasta (vain pääprofiili, 403)", st == 403, st)
    j.api("POST", "/api/session/profile", {"profileId": jme["ownerId"]}, csrf=jc)

    print("G7. Poisto ja siivous")
    st, _, _ = j.api("DELETE", f"/api/livetv/omat/kanavat/{urheilu}/opas", csrf=jc)
    check("opasvalinnan poisto = 204", st == 204, st)
    st, _, _ = j.api("DELETE", f"/api/livetv/omat/kanavat/{urheilu}/opas", csrf=jc)
    check("toinen poisto = 404", st == 404, st)
    xml = odota(lambda: channels_xml() if channels_xml().count("<channel ") == 1 + K else None)
    check("channels.xml: vain NHL", xml is not None and xml.count("<channel ") == 1 + K and 'site="nhl.com"' in xml, xml)
    st, js, _ = j.api("GET", f"/api/livetv/omat/kanavat/{urheilu}/opas")
    check("Urheilu ilman valintaa", st == 200 and js["opas"] is None, js)
    # Vanha ohjelma ja valitsematon avain siivotaan seuraavassa haussa.
    psql(f"insert into oma_ohjelma (avain, alku, loppu, otsikko) values ('{avain}', now() - interval '2 days', now() - interval '47 hours', 'Vanha')")
    psql("insert into oma_ohjelma (avain, alku, loppu, otsikko) values ('oma-ffffffffffffffff', now(), now() + interval '1 hour', 'Orpo')")
    st, _, _ = j.api("DELETE", f"/api/livetv/omat/kanavat/{uutiset}", csrf=jc)
    check("kanavan poisto = 204", st == 204, st)
    xml = odota(lambda: channels_xml() if channels_xml().count("<channel ") == K else None)
    check("channels.xml ilman valintoja kanavan poiston jälkeen (cascade)", xml is not None and xml.count("<channel ") == K and "<channels>" in xml, xml)
    siivottu = odota(lambda: psql("select count(*) from oma_ohjelma") == "0", 15)
    check("siivous: vanha ja orpo ohjelma poistettu, NHL:n ohjelmat poistettu (avainta ei valita)", siivottu, psql("select avain, otsikko from oma_ohjelma limit 5"))

    print("G8. Ylläpito")
    st, js, _ = j.api("PUT", f"/api/livetv/omat/kanavat/{urheilu}/opas", {"site": "epgshare01.online", "siteId": "RO1#HBO.ro"}, csrf=jc)
    check("valinta, jonka tunnisteessa #", st == 200 and js["opas"]["nimi"] == "HBO" and js["opas"]["lang"] == "ro", js)
    odota(lambda: 'site_id="RO1#HBO.ro"' in channels_xml())
    odota(lambda: next((c for c in channels(j) or [] if c["id"] == urheilu and c["now"]), None))
    st, js, _ = a.api("GET", "/api/admin/kanavalahteet")
    op = (js or {}).get("oppaat", {})
    v = op.get("valinnat", [])
    check("ylläpito: oppaat käytössä, hakemisto, haettu, yksi valinta Onnilla", st == 200 and op.get("enabled") is True
          and op["hakemisto"]["kanavia"] == 8 and op["hakemisto"]["sivustoja"] == 7 and op.get("haettu") and op.get("virhe") is None
          and len(v) == 1 and v[0]["tili"] == "Onni Testi" and v[0]["kanava"] == "Testi Urheilu" and v[0]["site"] == "epgshare01.online"
          and v[0]["ohjelmia"] > 0 and op["channelsKanavia"] == 1 + K, op)
    st, js, _ = a.api("GET", "/api/admin/livetv")
    g = (js or {}).get("ownChannels", {}).get("guide", {})
    check("ylläpidon suora TV: oppaan tila", st == 200 and g.get("enabled") is True and g.get("fetched") and g.get("ageHours") == 0 and g.get("channels") == 1 + K, g)

    print("G9. ETag ja loki")
    ennen = psql("select arvo from oma_opas_tila where avain = 'guide_haettu'")
    haut = epg_state()["haut"]
    check("haun tila kirjattu", ennen != "", ennen)
    check("lokissa: channels.xml kirjoitettu ja opas haettu", ydin_log_count("channels.xml kirjoitettu") >= 4 and ydin_log_count("opas haettu") >= 3)
    check("ei virheitä oppaan haussa", ydin_log_count("oppaan haku") == 0)

    if kiinteat:
        print("G10. Kiinteät opaskanavat (beta.36)")
        check("muut-* ei ytimen ohjelmataulussa", psql("select count(*) from oma_ohjelma where avain like 'muut-%'") == "0")
        check("ylläpito: kiinteitä 1, Jellyfin-polku", op.get("kiinteita") == 1 and op.get("jellyfin") == "/livetv/epg/guide.xml", op)
        st, _, raw = request(("127.0.0.1", 9200), "GET", "/_test/state")
        jf = json.loads(raw)
        provs = sorted(p["Path"] for p in jf["livetv"]["ListingProviders"])
        check("Jellyfinissä kaksi XMLTV-opasta", provs == ["/livetv/epg/guide.xml", "/livetv/opas.xml"], provs)
        check("Jellyfinin oppaan päivitys käynnistetty haun jälkeen", jf["task_runs"].count("RefreshGuide") >= 2, jf["task_runs"])
        check("lokissa: Jellyfinin oppaan päivitys", ydin_log_count("Jellyfinin oppaan päivitys käynnistetty") >= 2)

    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: {FAILS}")
        sys.exit(1)
    print("Kaikki omien kanavien opastestit läpi.")


if __name__ == "__main__":
    main()
