#!/usr/bin/env python3
"""Ääniraitojen lajit ja oletusvalinta (beta.43.3, 7.11.2026).

  A1. Kuvailutulkattu oletusraita + tavallinen englanti → ydin valitsee tavallisen, muunnos pyydetään sillä
      (AudioStreamIndex muunnoksen osoitteessa), lajit `descriptive` / `main` / `commentary` vastauksessa
  A2. Käyttäjä valitsee kuvailutulkkauksen itse → valinta pysyy (ydin ei ohita pyydettyä raitaa)
  A3. Vain kuvailutulkattu raita → `onlyDescriptive: true`, raita pysyy
  A4. Kohteen sivu (`/api/items/{id}`): `media.audio[].kind`
  A7. 0.42.3: valittu ääniraita ja poltettava tekstitys menevät muunnokseen (lähde nimetty, `MediaSourceId`): suoraan
      toistuva tiedosto, jo muunnettava tiedosto, kuvatekstitys (PGS), oletuksena poltettavan tekstityksen poisto
Ajetaan testipinon kanssa (aja_testit.sh).
"""
import json
import os
import sys
import time
from urllib.parse import parse_qs, urlparse

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import FAILS, JF, check, jf_state, request, ydin_log_count  # noqa: E402
from omat_testi import login  # noqa: E402


def jf_ctl(path, body):
    st, _, _ = request(JF, "POST", path, {"Content-Type": "application/json"}, body)
    return st


def audio_index_in(url):
    q = parse_qs(urlparse(url).query)
    v = q.get("AudioStreamIndex") or q.get("audioStreamIndex")
    return int(v[0]) if v else None


def tekstitys_osoitteessa(url):
    q = parse_qs(urlparse(url).query)
    return (int(q["SubtitleStreamIndex"][0]) if "SubtitleStreamIndex" in q else None), (q.get("SubtitleMethod") or [None])[0]


def pyynnot(iid):
    """Ytimen toistopyynnöt Jellyfinille tälle kohteelle (20 viimeisintä kaikista)."""
    return [i["body"] or {} for i in jf_state()["playback_infos"] if i["id"] == iid]


def main():
    # Jellyfinin ensimmäinen synkronointi ennen kirjastolistaa (ilman odotusta kilpatilanne).
    end = time.time() + 30
    while ydin_log_count("Jellyfin valmiina") < 1 and time.time() < end:
        time.sleep(0.3)
    a, me = login("testi-sub-aino", "Aino Testi", ["role-admin"])
    csrf = me["csrf"]
    st, libs, _ = a.api("GET", "/api/libraries")
    elokuvat = next(l["id"] for l in libs["libraries"] if l["name"] == "Elokuvat")
    st, items, _ = a.api("GET", f"/api/items?parentId={elokuvat}&type=movie&sort=name")
    m = next(i for i in items["items"] if i["name"] == "Aikuisten elokuva")
    mid = m["id"]

    print("A1. Kuvailutulkattu oletus + tavallinen raita")
    check("raidat asetettu", jf_ctl("/_test/patch", {"id": mid, "fields": {"AudioOverride": [
        {"Codec": "eac3", "Language": "eng", "Title": "Descriptive", "DisplayTitle": "Descriptive - English - EAC3 - 5.1", "IsDefault": True, "Channels": 6},
        {"Codec": "eac3", "Language": "eng", "DisplayTitle": "English - EAC3 - 5.1", "IsDefault": False, "Channels": 6},
        {"Codec": "aac", "Language": "eng", "Title": "Commentary", "DisplayTitle": "Commentary - English - AAC - Stereo", "IsDefault": False, "Channels": 2},
    ]}}) == 200)
    st, pb, _ = a.api("POST", f"/api/playback/{mid}", {"caps": {}}, csrf=csrf)
    check("toisto alkaa", st == 200, (st, pb))
    kinds = {t["index"]: t["kind"] for t in pb["audioTracks"]}
    check("lajit: 1 kuvailu, 2 tavallinen, 3 kommentti", kinds == {1: "descriptive", 2: "main", 3: "commentary"}, kinds)
    check("ydin valitsi tavallisen raidan (2)", pb["defaultAudioIndex"] == 2, pb["defaultAudioIndex"])
    check("muunnos pyydetty raidalla 2", audio_index_in(pb["url"]) == 2 or "AudioStreamIndex=2" in pb["url"], pb["url"][-200:])
    check("ei onlyDescriptive", pb.get("onlyDescriptive") is False, pb.get("onlyDescriptive"))

    print("A2. Käyttäjän oma valinta pysyy")
    st, pb, _ = a.api("POST", f"/api/playback/{mid}", {"caps": {}, "audioIndex": 1}, csrf=csrf)
    check("pyydetty kuvailutulkkaus pysyy", st == 200 and pb["defaultAudioIndex"] == 1 and "AudioStreamIndex=1" in pb["url"], (st, pb.get("defaultAudioIndex")))

    print("A3. Vain kuvailutulkattu raita")
    jf_ctl("/_test/patch", {"id": mid, "fields": {"AudioOverride": [
        {"Codec": "eac3", "Language": "eng", "Title": "Descriptive", "DisplayTitle": "Descriptive - English - EAC3 - 5.1 - Oletus", "IsDefault": True, "Channels": 6},
    ]}})
    st, pb, _ = a.api("POST", f"/api/playback/{mid}", {"caps": {}}, csrf=csrf)
    check("onlyDescriptive", st == 200 and pb.get("onlyDescriptive") is True and pb["defaultAudioIndex"] == 1, (st, pb.get("onlyDescriptive"), pb.get("defaultAudioIndex")))

    print("A4. Kohteen tiedot")
    st, d, _ = a.api("GET", f"/api/items/{mid}")
    check("media.audio[].kind", st == 200 and [x.get("kind") for x in d["media"]["audio"]] == ["descriptive"], d.get("media", {}).get("audio") if st == 200 else st)

    print("A5. Kielijärjestys suomi → englanti (beta.43.4)")
    st, js, _ = a.api("GET", "/api/me/soitin")
    # 0.41.0: oletus on tiedoston oma ääniraita (ennen suomi).
    check("oletus: tiedoston oletus, toinen englanti", js["audioLanguage"] == "orig" and js["audioLanguage2"] == "eng", (js.get("audioLanguage"), js.get("audioLanguage2")))
    pohja = {k: js[k] for k in ("audioLanguage", "subtitleLanguage", "subtitleMode", "autoplayNext", "nextCountdown", "subtitleBackground", "subtitleColor")}
    st, js, _ = a.api("PUT", "/api/me/soitin", {**pohja, "audioLanguage": "fin", "audioLanguage2": "eng"}, csrf=csrf)
    check("asetus: suomi → englanti", st == 200 and js["audioLanguage"] == "fin", (st, js))
    POR = {"Codec": "eac3", "Language": "por", "DisplayTitle": "Portuguese - EAC3 - 5.1", "IsDefault": True, "Channels": 6}
    ENG = {"Codec": "eac3", "Language": "eng", "DisplayTitle": "English - EAC3 - 5.1", "IsDefault": False, "Channels": 6}
    FI = {"Codec": "aac", "Language": "fi", "DisplayTitle": "Suomi - AAC", "IsDefault": False, "Channels": 2}
    SPA = {"Codec": "aac", "Language": "spa", "DisplayTitle": "Spanish - AAC", "IsDefault": False, "Channels": 2}
    jf_ctl("/_test/patch", {"id": mid, "fields": {"AudioOverride": [POR, ENG]}})
    st, pb, _ = a.api("POST", f"/api/playback/{mid}", {"caps": {}}, csrf=csrf)
    check("portugali oletus + englanti → englanti, ei ilmoitusta", st == 200 and pb["defaultAudioIndex"] == 2 and pb.get("audioNotice") is None
          and "AudioStreamIndex=2" in pb["url"], (st, pb.get("defaultAudioIndex"), pb.get("audioNotice")))
    jf_ctl("/_test/patch", {"id": mid, "fields": {"AudioOverride": [POR, ENG, FI]}})
    st, pb, _ = a.api("POST", f"/api/playback/{mid}", {"caps": {}}, csrf=csrf)
    check("suomi (koodi fi) ensin", pb["defaultAudioIndex"] == 3 and pb.get("audioNotice") is None, (pb.get("defaultAudioIndex"), pb.get("audioNotice")))
    jf_ctl("/_test/patch", {"id": mid, "fields": {"AudioOverride": [POR, SPA]}})
    st, pb, _ = a.api("POST", f"/api/playback/{mid}", {"caps": {}}, csrf=csrf)
    check("ei kumpaakaan → tiedoston oletus + ilmoitus", pb["defaultAudioIndex"] == 1 and pb.get("audioNotice") == {"language": "por", "wanted": ["fin", "eng"]},
          (pb.get("defaultAudioIndex"), pb.get("audioNotice")))
    st, pb, _ = a.api("POST", f"/api/playback/{mid}", {"caps": {}, "audioIndex": 2}, csrf=csrf)
    check("käyttäjän oma valinta: ei ilmoitusta", pb.get("audioNotice") is None and pb["defaultAudioIndex"] == 2, pb.get("audioNotice"))
    st, js, _ = a.api("PUT", "/api/me/soitin", {**pohja, "audioLanguage": "spa", "audioLanguage2": "none"}, csrf=csrf)
    check("asetus: espanja, ei toista kieltä", st == 200 and js["audioLanguage"] == "spa" and js["audioLanguage2"] == "none", (st, js))
    st, pb, _ = a.api("POST", f"/api/playback/{mid}", {"caps": {}}, csrf=csrf)
    check("espanja valitaan", pb["defaultAudioIndex"] == 2 and pb.get("audioNotice") is None, (pb.get("defaultAudioIndex"), pb.get("audioNotice")))
    st, js, _ = a.api("PUT", "/api/me/soitin", {**pohja, "audioLanguage": "orig"}, csrf=csrf)
    check("tiedoston oletus: toinen kieli säilyy, mutta ei käytössä", st == 200 and js["audioLanguage"] == "orig" and js["audioLanguage2"] == "none", js)
    st, pb, _ = a.api("POST", f"/api/playback/{mid}", {"caps": {}}, csrf=csrf)
    check("orig: tiedoston oletus, ei ilmoitusta", pb["defaultAudioIndex"] == 1 and pb.get("audioNotice") is None, (pb.get("defaultAudioIndex"), pb.get("audioNotice")))

    print("A6. Valittu ääniraita muistetaan (0.41.0)")
    jf_ctl("/_test/patch", {"id": mid, "fields": {"AudioOverride": [POR, ENG, FI]}})
    st, pb, _ = a.api("POST", f"/api/playback/{mid}", {"caps": {}}, csrf=csrf)
    check("orig ilman muistia: tiedoston oletus", pb["defaultAudioIndex"] == 1, pb.get("defaultAudioIndex"))
    st, pb, _ = a.api("POST", f"/api/playback/{mid}", {"caps": {}, "audioIndex": 2}, csrf=csrf)
    check("raita pyydetty ilman valintaa: ei muisteta", st == 200 and pb["defaultAudioIndex"] == 2, (st, pb.get("defaultAudioIndex")))
    st, pb, _ = a.api("POST", f"/api/playback/{mid}", {"caps": {}}, csrf=csrf)
    check("… seuraava aloitus yhä oletuksella", pb["defaultAudioIndex"] == 1, pb.get("defaultAudioIndex"))
    st, pb, _ = a.api("POST", f"/api/playback/{mid}", {"caps": {}, "audioIndex": 3, "audioChosen": True}, csrf=csrf)
    check("valinta: suomi", st == 200 and pb["defaultAudioIndex"] == 3 and "AudioStreamIndex=3" in pb["url"], (st, pb.get("defaultAudioIndex")))
    check("valittu raita ei soi suoraan tiedoston oletuksella", pb.get("playMethod") != "DirectPlay", pb.get("playMethod"))
    st, pb, _ = a.api("POST", f"/api/playback/{mid}", {"caps": {}}, csrf=csrf)
    check("muistettu valinta seuraavalla kerralla", pb["defaultAudioIndex"] == 3 and pb.get("audioNotice") is None, (pb.get("defaultAudioIndex"), pb.get("audioNotice")))
    st, _, _ = a.api("PUT", f"/api/items/{mid}/aanivalinta", {"audioIndex": 2}, csrf=csrf)
    check("ikkunatoiston valinta talteen", st == 204, st)
    st, pb, _ = a.api("POST", f"/api/playback/{mid}", {"caps": {}}, csrf=csrf)
    check("… ja käytössä", pb["defaultAudioIndex"] == 2, pb.get("defaultAudioIndex"))
    st, _, _ = a.api("PUT", f"/api/items/{mid}/aanivalinta", {"audioIndex": 99}, csrf=csrf)
    check("olematon raita hylätään", st == 400, st)
    a.api("PUT", f"/api/items/{mid}/aanivalinta", {"audioIndex": 1}, csrf=csrf)
    a.api("PUT", "/api/me/soitin", {**pohja, "audioLanguage": "orig", "audioLanguage2": "eng"}, csrf=csrf)

    jf_ctl("/_test/patch", {"id": mid, "fields": {"AudioOverride": None}})

    print("A7. Valinnat menevät muunnokseen (0.42.3)")
    w = next(i for i in items["items"] if i["name"] == "Revontulten yö")["id"]
    caps = {"webm": True, "opus": True, "vp9": True}
    st, pb, _ = a.api("POST", f"/api/playback/{w}", {"caps": caps}, csrf=csrf)
    check("ilman valintaa: suora toisto", st == 200 and pb["kind"] == "direct" and pb["defaultAudioIndex"] == 1, (st, pb.get("kind"), pb.get("defaultAudioIndex")))
    st, pb, _ = a.api("POST", f"/api/playback/{w}", {"caps": caps, "audioIndex": 2}, csrf=csrf)
    check("raita 2: muunnos soittaa raitaa 2", st == 200 and pb["kind"] == "hls" and audio_index_in(pb["url"]) == 2, (st, pb.get("kind"), pb.get("url", "")[-160:]))
    viim = pyynnot(w)[-1]
    check("… lähde nimetty, raita pyynnössä", viim.get("MediaSourceId") == w and viim.get("AudioStreamIndex") == 2 and viim.get("EnableDirectPlay") is False, viim.get("MediaSourceId"))
    st, pb, _ = a.api("POST", f"/api/playback/{w}", {"caps": {}, "audioIndex": 2}, csrf=csrf)
    check("jo muunnettava tiedosto: raita 2", st == 200 and pb["kind"] == "hls" and audio_index_in(pb["url"]) == 2, (st, pb.get("url", "")[-160:]))
    st, pb, _ = a.api("POST", f"/api/playback/{w}", {"caps": caps, "subtitleIndex": 4}, csrf=csrf)
    check("kuvatekstitys (PGS) poltetaan kuvaan", st == 200 and pb["kind"] == "hls" and tekstitys_osoitteessa(pb["url"]) == (4, "Encode") and pb["defaultSubtitleIndex"] == 4,
          (st, pb.get("kind"), pb.get("url", "")[-200:], pb.get("defaultSubtitleIndex")))
    st, pb, _ = a.api("POST", f"/api/playback/{w}", {"caps": {}, "subtitleIndex": 4}, csrf=csrf)
    check("… myös jo muunnettavasta tiedostosta", st == 200 and tekstitys_osoitteessa(pb["url"]) == (4, "Encode"), (st, pb.get("url", "")[-200:]))
    st, pb, _ = a.api("POST", f"/api/playback/{w}", {"caps": caps, "subtitleIndex": 4, "audioIndex": 2}, csrf=csrf)
    check("… ja ääniraita 2 samalla", tekstitys_osoitteessa(pb["url"]) == (4, "Encode") and audio_index_in(pb["url"]) == 2, pb.get("url", "")[-200:])
    st, pb, _ = a.api("POST", f"/api/playback/{w}", {"caps": caps, "subtitleIndex": 3}, csrf=csrf)
    viim = pyynnot(w)
    check("tekstimuotoinen tekstitys: suora toisto, ei toista pyyntöä", st == 200 and pb["kind"] == "direct" and pb["defaultSubtitleIndex"] == 3
          and "MediaSourceId" not in viim[-1] and viim[-1].get("SubtitleStreamIndex") == 3, (st, pb.get("kind"), pb.get("defaultSubtitleIndex"), viim[-1].get("MediaSourceId")))
    # Profiilin oletustekstitys on englanti (PGS) aina päällä: Jellyfin polttaa sen itsestään.
    st, js, _ = a.api("PUT", "/api/me/soitin", {**pohja, "audioLanguage": "orig", "subtitleLanguage": "eng", "subtitleMode": "always"}, csrf=csrf)
    check("asetus: englanninkielinen tekstitys aina", st == 200 and js.get("subtitleMode") == "always", (st, js))
    st, pb, _ = a.api("POST", f"/api/playback/{w}", {"caps": caps}, csrf=csrf)
    check("oletus poltetaan", st == 200 and tekstitys_osoitteessa(pb["url"]) == (4, "Encode"), (st, pb.get("kind"), pb.get("url", "")[-160:]))
    st, pb, _ = a.api("POST", f"/api/playback/{w}", {"caps": caps, "subtitleIndex": -1}, csrf=csrf)
    check("ei tekstitystä: ei polteta, suora toisto", st == 200 and pb["kind"] == "direct" and pb["defaultSubtitleIndex"] == -1, (st, pb.get("kind"), pb.get("defaultSubtitleIndex")))
    st, pb, _ = a.api("POST", f"/api/playback/{w}", {"caps": caps, "subtitleIndex": -1, "audioIndex": 2}, csrf=csrf)
    check("ei tekstitystä ja raita 2: ei suoraan tiedoston oletuksella", st == 200 and pb["kind"] == "hls" and audio_index_in(pb["url"]) == 2 and tekstitys_osoitteessa(pb["url"])[0] is None,
          (st, pb.get("kind"), pb.get("url", "")[-200:]))
    st, pb, _ = a.api("POST", f"/api/playback/{w}", {"caps": {"natiivi": True}, "audioIndex": 2, "subtitleIndex": 4}, csrf=csrf)
    check("natiivisoitin: tiedosto suoraan, valinnat soittimelle", st == 200 and pb["kind"] == "direct" and pb["defaultAudioIndex"] == 2 and pb["defaultSubtitleIndex"] == 4,
          (st, pb.get("kind"), pb.get("defaultAudioIndex"), pb.get("defaultSubtitleIndex")))
    a.api("PUT", "/api/me/soitin", {**pohja, "audioLanguage": "orig", "audioLanguage2": "eng"}, csrf=csrf)
    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: " + "; ".join(FAILS))
        sys.exit(1)
    print("Ääniraitojen lajit ja oletusvalinta toimivat.")


if __name__ == "__main__":
    main()
