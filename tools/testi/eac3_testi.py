#!/usr/bin/env python3
"""Ääni, jota laite ei osaa: suoran toiston esto (beta.69, vikailmoitus 93a14056).

Tausta (30.11.–1.12.2026): Siilo K3:n jaksot (HEVC + E-AC-3 5.1) alkoivat Chromessa Windowsilla äänettöminä.
Mitattu tuotannon Jellyfinistä (12.4): kun käyttäjä ei ole katsonut kohdetta, PlaybackInfo lupaa suoran toiston ja
uudelleenpaketoinnin, vaikka laiteprofiilissa ei ole E-AC-3:a (myös raita nimettynä); katsotuille tulee
AudioCodecNotSupported. Vasta kun sekä suora toisto että uudelleenpaketointi kielletään, Jellyfin muuntaa äänen
(AAC) ja kopioi kuvan. Testi-Jellyfin jäljittelee tätä (`/_test/eac3`).

  E1. Chrome (ei E-AC-3:a): ydin kieltää suoran toiston ja uudelleenpaketoinnin → muunnos, ääni AAC, kuva kopioidaan
  E2. Laite, joka osaa E-AC-3:n: ei pakotettua muunnosta
  E3. Muut kohteet ennallaan: Opus-ääninen WebM toistuu Chromessa suoraan
  E4. Valittu raita ja poltettava tekstitys: myös silloin uudelleenpaketointi kielletään, kun ääni ei käy
  E5. Ytimen loki kertoo pakotetusta muunnoksesta (vianetsintä: miksi muunnettiin)
Ajetaan puhtaaseen tietokantaan (aja_testit.sh).
"""
import os
import sys
import time
import urllib.parse

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import FAILS, Browser, check, jf_ctl, jf_state, oidc_ctl, ydin_log_count  # noqa: E402

HOME_IP = "192.168.69.12"
CHROME = {"hevc": True, "mkv": True, "webm": True, "vp9": True, "opus": True}


def last_info(item_id):
    infos = [i for i in jf_state()["playback_infos"] if i["id"] == item_id]
    return infos[-1] if infos else None


def infos_since(item_id, n0):
    return [i for i in jf_state()["playback_infos"][n0:] if i["id"] == item_id]


def stream_query(url):
    return dict(urllib.parse.parse_qsl(urllib.parse.urlparse(url).query))


def main():
    end = time.time() + 30
    while ydin_log_count("Jellyfin valmiina") < 1 and time.time() < end:
        time.sleep(0.3)
    oidc_ctl("/_test/user", {"user": {"sub": "testi-sub-admin", "name": "Admin Testi", "groups": ["role-admin"]}, "reset_sso": True})
    a = Browser()
    a.login()
    st, me, _ = a.api("GET", "/api/me")
    csrf = me["csrf"]
    a.api("POST", "/api/session/profile", {"profileId": me["ownerId"]}, csrf=csrf)
    st, items, _ = a.api("GET", "/api/items?kind=movie&sort=name")
    nimet = {i["name"]: i["id"] for i in items["items"]}
    siilo, opus = nimet["Revontulten yö"], nimet["Luokittelematon dokumentti"]
    jf_ctl("/_test/eac3", {"id": siilo, "on": True})

    def play(item, body):
        n0 = len(jf_state()["playback_infos"])
        st, pb, _ = a.api("POST", f"/api/playback/{item}", body, csrf=csrf, extra={"X-Real-Ip": HOME_IP})
        return st, pb, infos_since(item, n0)

    print("E1. Chrome ilman E-AC-3:a")
    lokit0 = ydin_log_count("Jellyfin lupasi suoran toiston")
    st, pb, infos = play(siilo, {"caps": CHROME})
    viim = infos[-1]["body"] if infos else {}
    check("toisto alkaa (200)", st == 200, (st, pb))
    check("ydin kielsi suoran toiston ja uudelleenpaketoinnin",
          viim.get("EnableDirectPlay") is False and viim.get("EnableDirectStream") is False, [i["body"].get("EnableDirectStream") for i in infos])
    q = stream_query(pb["url"]) if st == 200 else {}
    check("muunnos: HLS, ääni AAC:ksi, kuva kopioidaan (HEVC sallittu)",
          pb.get("kind") == "hls" and pb.get("playMethod") == "Transcode" and q.get("AudioCodec") == "aac"
          and "hevc" in q.get("VideoCodec", ""), (pb.get("kind"), pb.get("playMethod"), q.get("AudioCodec"), q.get("VideoCodec")))
    check("syy kerrotaan soittimelle", "AudioCodecNotSupported" in (pb.get("transcodeReasons") or []), pb.get("transcodeReasons"))
    check("laiteprofiilissa ei E-AC-3:a", "eac3" not in str(viim.get("DeviceProfile", {}).get("DirectPlayProfiles")), "")

    print("E2. Laite, joka osaa E-AC-3:n")
    st, pb, infos = play(siilo, {"caps": {**CHROME, "eac3": True}})
    check("ei pakotettua muunnosta (uudelleenpaketointia ei kielletty)",
          st == 200 and all(i["body"].get("EnableDirectStream") is not False for i in infos), [i["body"].get("EnableDirectStream") for i in infos])
    check("E-AC-3 laiteprofiilissa", "eac3" in str(infos[0]["body"]["DeviceProfile"]["DirectPlayProfiles"]), "")

    print("E3. Opus-ääninen WebM ennallaan")
    st, pb, infos = play(opus, {"caps": CHROME})
    check("suora toisto, ei kieltoja", st == 200 and pb.get("kind") == "direct" and pb.get("playMethod") == "DirectPlay"
          and all(i["body"].get("EnableDirectStream") is not False for i in infos), (st, pb.get("kind"), pb.get("playMethod")))

    print("E4. Valittu raita ja poltettava tekstitys")
    st, pb, infos = play(siilo, {"caps": CHROME, "audioIndex": 1})
    viim = infos[-1]["body"] if infos else {}
    check("E-AC-3-raita valittuna: muunnos", st == 200 and viim.get("EnableDirectPlay") is False and viim.get("EnableDirectStream") is False
          and pb.get("playMethod") == "Transcode", (st, viim.get("EnableDirectStream"), pb.get("playMethod")))
    st, pb, infos = play(siilo, {"caps": CHROME, "subtitleIndex": 4})
    viim = infos[-1]["body"] if infos else {}
    check("kuvatekstitys poltetaan ja ääni muunnetaan", st == 200 and viim.get("EnableDirectPlay") is False
          and viim.get("EnableDirectStream") is False and viim.get("SubtitleStreamIndex") == 4, (st, viim.get("EnableDirectStream"), viim.get("SubtitleStreamIndex")))
    st, pb, infos = play(siilo, {"caps": {**CHROME, "eac3": True}, "subtitleIndex": 4})
    viim = infos[-1]["body"] if infos else {}
    check("poltto laitteelle, joka osaa E-AC-3:n: vain suora toisto kielletty",
          st == 200 and viim.get("EnableDirectPlay") is False and viim.get("EnableDirectStream") is not False, viim.get("EnableDirectStream"))

    print("E5. Loki")
    time.sleep(0.3)
    check("pakotettu muunnos kirjattiin", ydin_log_count("Jellyfin lupasi suoran toiston") > lokit0)
    jf_ctl("/_test/eac3", {"id": siilo, "on": False})

    print()
    if FAILS:
        print(f"VIRHEITÄ {len(FAILS)}: " + "; ".join(FAILS))
        sys.exit(1)
    print("Kaikki ääniraidan tuen tarkistukset OK")


if __name__ == "__main__":
    main()
