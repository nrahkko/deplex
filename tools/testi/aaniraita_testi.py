#!/usr/bin/env python3
"""Ääniraitojen lajit ja oletusvalinta (beta.43.3, 7.11.2026).

  A1. Kuvailutulkattu oletusraita + tavallinen englanti → ydin valitsee tavallisen, muunnos pyydetään sillä
      (AudioStreamIndex muunnoksen osoitteessa), lajit `descriptive` / `main` / `commentary` vastauksessa
  A2. Käyttäjä valitsee kuvailutulkkauksen itse → valinta pysyy (ydin ei ohita pyydettyä raitaa)
  A3. Vain kuvailutulkattu raita → `onlyDescriptive: true`, raita pysyy
  A4. Kohteen sivu (`/api/items/{id}`): `media.audio[].kind`
Ajetaan testipinon kanssa (aja_testit.sh).
"""
import json
import os
import sys
import time
from urllib.parse import parse_qs, urlparse

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import FAILS, JF, check, request, ydin_log_count  # noqa: E402
from omat_testi import login  # noqa: E402


def jf_ctl(path, body):
    st, _, _ = request(JF, "POST", path, {"Content-Type": "application/json"}, body)
    return st


def audio_index_in(url):
    q = parse_qs(urlparse(url).query)
    v = q.get("AudioStreamIndex") or q.get("audioStreamIndex")
    return int(v[0]) if v else None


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
    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: " + "; ".join(FAILS))
        sys.exit(1)
    print("Ääniraitojen lajit ja oletusvalinta toimivat.")


if __name__ == "__main__":
    main()
