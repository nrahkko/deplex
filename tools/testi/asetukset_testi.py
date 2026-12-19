#!/usr/bin/env python3
"""Asetukset-sivun uudistus (beta.33, päätös 2.11.2026): soitinasetukset ja ylläpidon tilanäkymät.

  A1. Soitinasetukset: oletukset (ääni alkuperäinen, tekstitys suomi/älykäs, seuraava jakso 15 s,
      laatikko, valkoinen, koko m) ja valintalistat; ilman profiilia 409
  A2. Kelvottomat arvot = 400 (kieli, tila, laskuri 4 ja 61, tausta, väri, puuttuva kenttä)
  A3. Tallennus: arvot säilyvät, kielet Jellyfin-käyttäjälle (AudioLanguagePreference, PlayDefaultAudioTrack,
      SubtitleLanguagePreference, SubtitleMode); toinen profiili ennallaan
  A4. Toisto: ääniraidan kieli → eri raita kuin tiedoston oletus pyydetään uudelleenpaketoituna
      (AudioStreamIndex, ei suoraa toistoa); ilman kieliasetusta suora toisto ennallaan;
      tekstitys "aina" → oletustekstitys
  A5. Laatu kotona / kodin ulkopuolella: ydin valitsee sijainnin mukaan; soittimen valinta menee edelle
  A6. Suora TV ja tallenteet (ylläpito): virittimet, opas (tehtävä), tallenteet, varakanavat, läpivienti,
      omat kanavat; oppaan päivitys käynnistää RefreshGuide-tehtävän; ei-ylläpitäjä 403
  A7. Liitännäiset: palvelut (Kuvat toimii, Pilvi ei), Seerr versio, Matrix botti, telkkarit (tarkistus),
      osoitepalvelu, TV-jakelu; Jellyfinin ajastetut tehtävät
  A8. Laitteen istunto: soitinasetukset luettavissa (TV-sovellus), ylläpitonäkymät eivät
Ajetaan puhtaaseen tietokantaan (aja_testit.sh).
"""
import json
import os
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import CORE, FAILS, Browser, check, jf_state, oidc_ctl, request, ydin_log_count  # noqa: E402
from omat_testi import login  # noqa: E402

HOME_IP = "10.20.1.12"
NET_IP = "203.0.113.9"
OLETUS = {"audioLanguage": "orig", "audioLanguage2": "eng", "subtitleLanguage": "fin", "subtitleMode": "smart", "autoplayNext": True,
          "nextCountdown": 15, "subtitleBackground": "box", "subtitleColor": "white"}


def last_info(item_id):
    infos = [i for i in jf_state()["playback_infos"] if i["id"] == item_id.replace("-", "")]
    return infos[-1] if infos else None


def jf_user_cfg(name_part):
    users = jf_state().get("users", {})
    for u in (users.values() if isinstance(users, dict) else users):
        if name_part in (u.get("Name") or ""):
            return u.get("Configuration") or {}
    return None


def main():
    end = time.time() + 30
    while ydin_log_count("Jellyfin valmiina") < 1 and time.time() < end:
        time.sleep(0.3)
    a, me = login("testi-sub-aino", "Aino Testi", ["role-admin"])
    j, jme = login("testi-sub-onni", "Onni Testi", ["role-user"])
    csrf = me["csrf"]

    print("A1. Oletukset")
    st, js, _ = a.api("GET", "/api/me/soitin")
    check("oletukset", st == 200 and {k: js[k] for k in OLETUS} == OLETUS and js["subtitleSize"] == "m", (st, js))
    check("valintalistat", "sme" in js["options"]["languages"] and "fin" in js["options"]["languages"]
          and js["options"]["countdowns"] == [5, 10, 15, 30], js.get("options"))
    b = Browser()
    oidc_ctl("/_test/user", {"user": {"sub": "testi-sub-aino", "name": "Aino Testi", "email": "testi-sub-aino@example.test",
                                      "groups": ["role-admin"], "matrix_localpart": None}, "reset_sso": True})
    b.login()
    st, _, _ = b.api("GET", "/api/me/soitin")
    check("ilman profiilia 409", st == 409, st)

    print("A2. Kelvottomat arvot")
    for muutos, nimi in [({"audioLanguage": "xx"}, "kieli"), ({"audioLanguage2": "xx"}, "toinen kieli"), ({"subtitleLanguage": "suomi"}, "tekstityskieli"),
                         ({"subtitleMode": "joskus"}, "tila"), ({"nextCountdown": 4}, "laskuri 4"), ({"nextCountdown": 61}, "laskuri 61"),
                         ({"subtitleBackground": "red"}, "tausta"), ({"subtitleColor": "blue"}, "väri")]:
        st, js, _ = a.api("PUT", "/api/me/soitin", {**OLETUS, **muutos}, csrf=csrf)
        check(f"400: {nimi}", st == 400, (st, js))
    puuttuu = dict(OLETUS)
    del puuttuu["subtitleMode"]
    st, _, _ = a.api("PUT", "/api/me/soitin", puuttuu, csrf=csrf)
    check("puuttuva kenttä hylätään", st in (400, 422), st)

    print("A3. Tallennus ja Jellyfin")
    # Profiilin Jellyfin-käyttäjä syntyy profiilia valittaessa; nimi sisältää profiilin tunnisteen.
    owner = me["ownerId"]
    uusi = {**OLETUS, "audioLanguage": "eng", "subtitleLanguage": "fin", "subtitleMode": "always", "autoplayNext": False,
            "nextCountdown": 30, "subtitleBackground": "shadow", "subtitleColor": "yellow"}
    st, js, _ = a.api("PUT", "/api/me/soitin", uusi, csrf=csrf)
    check("tallennettu", st == 200 and {k: js[k] for k in OLETUS} == uusi, (st, js))
    st, js, _ = a.api("GET", "/api/me/soitin")
    check("säilyy", {k: js[k] for k in OLETUS} == uusi, js)
    cfg = jf_user_cfg(owner.replace("-", "")[:8]) or {}
    if not cfg:
        users = jf_state().get("users", {})
        cfg = next((u.get("Configuration") or {} for u in (users.values() if isinstance(users, dict) else users)
                    if (u.get("Configuration") or {}).get("AudioLanguagePreference") == "eng"), {})
    check("Jellyfin: ääni eng, ei tiedoston oletusta, tekstitys fin aina",
          cfg.get("AudioLanguagePreference") == "eng" and cfg.get("PlayDefaultAudioTrack") is False
          and cfg.get("SubtitleLanguagePreference") == "fin" and cfg.get("SubtitleMode") == "Always", cfg)
    st, js, _ = j.api("GET", "/api/me/soitin")
    check("toinen tili/profiili ennallaan", {k: js[k] for k in OLETUS} == OLETUS, js)
    check("tallennus lokissa", ydin_log_count("profiilin soitinasetukset tallennettu") >= 1)

    print("A3b. Tekstityksen korkeus (beta.42)")
    st, js, _ = a.api("GET", "/api/me/soitin")
    check("oletus: nosto 0, valintalista 0/8/16/24", js.get("subtitleLift") == 0 and js["options"]["lifts"] == [0, 8, 16, 24], js)
    for huono in (5, 25, -8, 100):
        st, js, _ = a.api("PUT", "/api/me/soitin", {**uusi, "subtitleLift": huono}, csrf=csrf)
        check(f"400: nosto {huono}", st == 400, (st, js))
    st, js, _ = a.api("PUT", "/api/me/soitin", {**uusi, "subtitleLift": 16}, csrf=csrf)
    check("nosto 16 tallentui, muut kentät ennallaan", st == 200 and js["subtitleLift"] == 16 and {k: js[k] for k in OLETUS} == uusi, (st, js))
    # Vanha asiakas (esim. TV-sovellus beta.34) lähettää koko olion ilman nostoa: arvo säilyy.
    st, js, _ = a.api("PUT", "/api/me/soitin", {**uusi, "autoplayNext": True}, csrf=csrf)
    check("nostoa ei lähetetty: arvo säilyy 16", st == 200 and js["subtitleLift"] == 16 and js["autoplayNext"] is True, (st, js))
    st, js, _ = a.api("GET", "/api/me/soitin")
    check("GET: nosto 16 (televisio lukee saman)", js.get("subtitleLift") == 16, js)
    st, js, _ = j.api("GET", "/api/me/soitin")
    check("toinen profiili: nosto 0", js.get("subtitleLift") == 0, js)
    st, js, _ = a.api("PUT", "/api/me/soitin", {**uusi, "autoplayNext": False, "subtitleLift": 0}, csrf=csrf)
    check("nosto takaisin 0", st == 200 and js["subtitleLift"] == 0, (st, js))

    print("A4. Toisto kieliasetuksilla")
    st, items, _ = a.api("GET", "/api/items?kind=movie&sort=name")
    webm = next(i for i in items["items"] if i["name"] == "Revontulten yö")
    caps = {"caps": {"webm": True, "vp9": True, "opus": True}}
    st, pb, _ = a.api("POST", f"/api/playback/{webm['id']}", caps, csrf=csrf, extra={"X-Real-Ip": HOME_IP})
    info = last_info(webm["id"])
    check("eng-ääni: uusi päätös raidalla 2 ilman suoraa toistoa",
          st == 200 and info["body"].get("AudioStreamIndex") == 2 and info["body"].get("EnableDirectPlay") is False
          and pb["kind"] != "direct" and pb["defaultAudioIndex"] == 2, (st, pb.get("kind"), pb.get("defaultAudioIndex"), info and info["body"].get("AudioStreamIndex")))
    check("tekstitys aina: oletuksena suomi (raita 3)", pb.get("defaultSubtitleIndex") == 3, pb.get("defaultSubtitleIndex"))
    st, pb, _ = a.api("POST", f"/api/playback/{webm['id']}", {**caps, "audioIndex": 1}, csrf=csrf, extra={"X-Real-Ip": HOME_IP})
    info = last_info(webm["id"])
    check("käyttäjän valitsema raita menee asetuksen edelle", info["body"].get("AudioStreamIndex") == 1, info["body"].get("AudioStreamIndex"))
    a.api("PUT", "/api/me/soitin", {**uusi, "audioLanguage": "orig", "subtitleMode": "off"}, csrf=csrf)
    st, pb, _ = a.api("POST", f"/api/playback/{webm['id']}", caps, csrf=csrf, extra={"X-Real-Ip": HOME_IP})
    check("alkuperäinen ääni: suora toisto ennallaan", st == 200 and pb["kind"] == "direct" and pb["defaultAudioIndex"] == 1, (st, pb.get("kind")))
    check("tekstitys ei koskaan: ei oletustekstitystä", pb.get("defaultSubtitleIndex") == -1, pb.get("defaultSubtitleIndex"))

    print("A5. Laatu sijainnin mukaan")
    st, items, _ = a.api("GET", "/api/items?kind=movie&sort=name")
    avi = next(i for i in items["items"] if i["name"] == "Vanha elokuva")
    body = {"caps": {}, "qualityHome": "720p", "qualityAway": "original"}
    st, pb, _ = a.api("POST", f"/api/playback/{avi['id']}", body, csrf=csrf, extra={"X-Real-Ip": HOME_IP})
    check("kotona: kodin valinta 720p", pb.get("quality", {}).get("setting") == "720p" and pb["quality"]["remote"] is False, pb.get("quality"))
    st, pb, _ = a.api("POST", f"/api/playback/{avi['id']}", body, csrf=csrf, extra={"X-Real-Ip": NET_IP})
    check("ulkona: ulkovalinta original", pb.get("quality", {}).get("setting") == "original" and pb["quality"]["remote"] is True, pb.get("quality"))
    st, pb, _ = a.api("POST", f"/api/playback/{avi['id']}", {**body, "quality": "1080p"}, csrf=csrf, extra={"X-Real-Ip": HOME_IP})
    check("soittimen valinta menee edelle", pb.get("quality", {}).get("setting") == "1080p", pb.get("quality"))
    st, pb, _ = a.api("POST", f"/api/playback/{avi['id']}", {"caps": {}}, csrf=csrf, extra={"X-Real-Ip": HOME_IP})
    check("ilman valintoja automaattinen", pb.get("quality", {}).get("setting") == "auto", pb.get("quality"))

    print("A6. Suora TV ja tallenteet")
    st, js, _ = j.api("GET", "/api/admin/livetv")
    check("ei-ylläpitäjä 403", st == 403, st)
    st, js, _ = a.api("GET", "/api/admin/livetv")
    check("virittimet asetuksista", st == 200 and [t["name"] for t in js["tuners"]] == ["Yle (netti)", "Antenni"]
          and js["tuners"][0]["count"] == 4, (st, js and js.get("tuners")))
    check("opas: tehtävä näkyy", js["guide"]["configured"] is True and js["guide"]["task"] and js["guide"]["task"]["state"] == "Idle", js.get("guide"))
    check("tallenteet: määrät", js["recordings"]["configured"] is True and isinstance(js["recordings"]["count"], int)
          and isinstance(js["recordings"]["timers"], int), js.get("recordings"))
    check("varakanavat ja läpivienti", js["fallback"] == [{"channel": "1", "backup": "901"}, {"channel": "2", "backup": "902"}]
          and js["passthroughHosts"] == ["127.0.0.1"], (js.get("fallback"), js.get("passthroughHosts")))
    check("palvelut ja omat kanavat", js["services"] and js["services"][0]["status"] == "Ok" and js["ownChannels"]["enabled"] is True
          and js["ownChannels"]["channels"] == 0, (js.get("services"), js.get("ownChannels")))
    ennen = list(jf_state()["task_runs"])
    st, _, _ = j.api("POST", "/api/admin/livetv/opas", {}, csrf=jme["csrf"])
    check("ei-ylläpitäjä ei päivitä opasta", st == 403, st)
    st, _, _ = a.api("POST", "/api/admin/livetv/opas", {}, csrf=csrf)
    runs = jf_state()["task_runs"][len(ennen):]
    check("oppaan päivitys käynnistää RefreshGuide-tehtävän", st == 202 and runs == ["RefreshGuide"], (st, runs))

    print("A7. Liitännäiset ja tehtävät")
    st, js, _ = j.api("GET", "/api/admin/liitannaiset")
    check("ei-ylläpitäjä 403", st == 403, st)
    time.sleep(1)
    st, js, _ = a.api("GET", "/api/admin/liitannaiset")
    mods = {m["id"]: m for m in (js or {}).get("modules", [])}
    check("palvelut: kuvat toimii, pilvi ei, pelit vain kotiverkossa", st == 200 and mods["kuvat"]["available"] is True
          and mods["pilvi"]["available"] is False and mods["pelit"]["homeOnly"] is True and mods["kuvat"]["visibility"] == "paaprofiili", mods)
    check("Seerr: versio", js["seerr"] == {"configured": True, "reachable": True, "version": "2.7.3", "publicUrl": "https://seerr.example.test"}, js.get("seerr"))
    check("Matrix: botti vastaa", js["matrix"]["configured"] is True and js["matrix"]["reachable"] is True
          and js["matrix"]["bot"].startswith("@media:"), js.get("matrix"))
    tv = {c["id"]: c for c in js["cast"]}
    check("telkkarit: osoite ja käyttöoikeus", tv["olohuone"]["address"] == "127.0.0.1:9301" and tv["olohuone"]["access"]["admins"] is True
          and tv["keittio"]["access"]["groups"] == ["role-ydinperhe"], js.get("cast"))
    check("osoitepalvelu ja TV-jakelu", js["osoitepalvelu"]["configured"] is bool(os.environ.get("TESTI_OSOITE")) and js["tvJakelu"]["configured"] is False, (js.get("osoitepalvelu"), js.get("tvJakelu")))
    st, js, _ = a.api("GET", "/api/admin/liitannaiset?tarkista=true")
    tv = {c["id"]: c for c in js["cast"]}
    check("tarkistus: olohuone vastaa, keittiö ei", tv["olohuone"]["status"]["reachable"] is True
          and tv["keittio"]["status"]["error"], {k: v["status"] for k, v in tv.items()})
    st, js, _ = a.api("GET", "/api/admin/tehtavat")
    keys = [t["key"] for t in (js or {}).get("tasks", [])]
    check("Jellyfinin tehtävät", st == 200 and "RefreshLibrary" in keys and "RefreshGuide" in keys, (st, keys))

    print("A8. Laitteen istunto")
    st, js = request_tv(a, me)
    check("televisio lukee soitinasetukset", st == 200 and js["subtitleColor"] == "yellow" and js["autoplayNext"] is False, (st, js))

    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: {FAILS}")
        sys.exit(1)
    print("Kaikki asetusten testit läpi.")


def request_tv(a, me):
    """Liitetään televisio, valitaan aikuinen profiili ja luetaan soitinasetukset Bearerilla."""
    h = {"Accept": "application/json", "X-Real-Ip": "10.20.3.17", "User-Agent": "MediaTV/0.1.0-beta.33 (Android 9; testi)"}
    st, _, raw = request(CORE, "POST", "/api/laite/pariliitos", h, {"name": "Testi-TV"})
    js = json.loads(raw)
    a.api("POST", "/api/laite/hyvaksy", {"code": js["code"], "approve": True}, csrf=me["csrf"])
    st, _, raw = request(CORE, "POST", "/api/laite/pariliitos/tila", h, {"poll": js["poll"]})
    token = json.loads(raw)["token"]
    st, p, _ = a.api("POST", "/api/profiles", {"name": "Olohuone", "kind": "adult", "avatarColor": "#2196f3"}, csrf=me["csrf"])
    ht = {**h, "Authorization": f"Bearer {token}"}
    request(CORE, "POST", "/api/session/profile", ht, {"profileId": p["id"]})
    # Aikuisen profiilin omat asetukset: tallennetaan sille televisiosta (sama rajapinta kuin selaimessa).
    request(CORE, "PUT", "/api/me/soitin", ht, {**OLETUS, "subtitleColor": "yellow", "autoplayNext": False})
    st, _, raw = request(CORE, "GET", "/api/me/soitin", ht)
    st2, _, _ = request(CORE, "GET", "/api/admin/liitannaiset", ht)
    check("televisio ei näe ylläpitonäkymiä", st2 == 403, st2)
    return st, json.loads(raw) if raw else None


if __name__ == "__main__":
    main()
