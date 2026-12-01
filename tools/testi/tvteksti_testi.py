#!/usr/bin/env python3
"""Suoran TV:n tekstitys antennikanavilla (beta.64, päätös 11.11.2026, A2).

  X1. Tekstitetty rinnakkaiskanava (913) ei näy kanavalistassa eikä oppaassa
  X2. MTV3 ilman pyyntöä: tavallinen kanava, valinta tarjolla, tekstitys pois
  X3. MTV3 tekstityksellä: Jellyfin avaa kanavan 913, katsojalle kanava on yhä MTV3
  X4. Nelonen (ei rinnakkaiskanavaa): pyyntö ei muuta mitään, valintaa ei tarjota
  X5. Rinnakkaiskanava ei aukea: kanava aukeaa ilman tekstitystä, vastauksessa failed
  X6. Ylen kanava (läpivienti): ei subtitles-kenttää
Ajetaan puhtaaseen tietokantaan (aja_testit.sh).
"""
import os
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import CORE, FAILS, check, jf_ctl, jf_state, request, ydin_log_count  # noqa: E402
from etatoisto_testi import login_owner, user  # noqa: E402


def main():
    end = time.time() + 30
    while ydin_log_count("Jellyfin valmiina") < 1 and time.time() < end:
        time.sleep(0.3)
    user("testi-sub-aino", "Aino Testi", ["role-admin"])
    b, me = login_owner()
    csrf = me["csrf"]
    caps = {"h264": True, "aac": True, "hls": True}

    st, js, _ = b.api("GET", "/api/livetv/channels")
    chans = js["channels"] if st == 200 else []
    by = {c["number"]: c for c in chans}
    check("X1 kanava 913 ei näy listassa", st == 200 and "913" not in by and "3" in by and "4" in by, sorted(by))
    st, gg, _ = b.api("GET", "/api/livetv/guide?hours=6")
    check("X1 kanava 913 ei näy oppaassa", st == 200 and all(c.get("number") != "913" for c in gg["channels"]), [c.get("number") for c in gg.get("channels", [])])
    mtv3, nelonen, tv1 = by["3"], by["4"], by["1"]

    def avattu(_ls):
        """Kanava, jonka Jellyfin viimeksi avasi (PlaybackInfo, AutoOpenLiveStream)."""
        auki = [p["id"] for p in jf_state()["playback_infos"] if p["q"].get("autoopenlivestream") == "true"]
        return auki[-1] if auki else None

    def sulje(r):
        b.api("POST", "/api/livetv/stop", {"liveStreamId": r.get("liveStreamId"), "playSessionId": r.get("playSessionId")}, csrf=csrf)

    # beta.67: puuttuva kenttä (sovellukset, kioski, etätoisto) = profiilin tekstitysasetuksen mukaan.
    st, r, _ = b.api("POST", f"/api/livetv/play/{mtv3['id']}", {"caps": caps}, csrf=csrf)
    check("X2a ilman valintaa, profiilin oletus (smart): tekstitetty kanava", st == 200 and r.get("subtitles") == {"available": True, "on": True}, (st, r.get("subtitles")))
    sulje(r)
    _, soitin, _ = b.api("GET", "/api/me/soitin")
    st0, _, _ = b.api("PUT", "/api/me/soitin", dict(soitin, subtitleMode="off"), csrf=csrf)
    st, r, _ = b.api("POST", f"/api/livetv/play/{mtv3['id']}", {"caps": caps}, csrf=csrf)
    check("X2b ilman valintaa, profiilin asetus 'ei koskaan': ei tekstitystä", st0 == 200 and st == 200 and r.get("subtitles", {}).get("on") is False, (st0, st, r.get("subtitles")))
    sulje(r)
    b.api("PUT", "/api/me/soitin", dict(soitin, subtitleMode="smart"), csrf=csrf)
    st, r, _ = b.api("POST", f"/api/livetv/play/{mtv3['id']}", {"caps": caps, "subtitles": False}, csrf=csrf)
    oma = avattu(r.get("liveStreamId")) if st == 200 else None
    check("X2 valinta pois: tavallinen kanava, valinta tarjolla", st == 200 and r["mode"] == "jellyfin" and r.get("subtitles") == {"available": True, "on": False, "failed": False}
          and oma and oma.replace("-", "") == mtv3["id"].replace("-", "") and "sourceChannelId" not in r, (st, r, oma))
    sulje(r)

    st, r, _ = b.api("POST", f"/api/livetv/play/{mtv3['id']}", {"caps": caps, "subtitles": True}, csrf=csrf)
    auki = avattu(r.get("liveStreamId")) if st == 200 else None
    check("X3 tekstityksellä: Jellyfin avaa toisen kanavan", st == 200 and r.get("subtitles") == {"available": True, "on": True} and auki
          and auki.replace("-", "") != mtv3["id"].replace("-", "") and auki.replace("-", "") == (r.get("sourceChannelId") or "").replace("-", ""), (st, r, auki))
    check("X3 katsojalle kanava on yhä MTV3, ei varakanavan merkintää", st == 200 and r["channelId"] == mtv3["id"] and "fallback" not in r, r)
    st2, _, raw = request(CORE, "GET", r["url"]) if st == 200 else (0, None, b"")
    check("X3 tekstitetyn lähetyksen soittolista välittyy", st2 == 200 and b"main.m3u8" in raw, (st2, raw[:80]))
    sulje(r)
    check("X3 lopetus sulkee tekstitetyn lähetyksen", r.get("liveStreamId") in jf_state()["closed_streams"], r.get("liveStreamId"))

    st, r, _ = b.api("POST", f"/api/livetv/play/{nelonen['id']}", {"caps": caps, "subtitles": True}, csrf=csrf)
    check("X4 kanava ilman rinnakkaiskanavaa: ei valintaa", st == 200 and r["mode"] == "jellyfin" and "subtitles" not in r, (st, r))
    sulje(r)

    varoitukset = ydin_log_count("tekstityskanava-ei-auennut")
    jf_ctl("/_test/livetv/teksti-rikki", {"on": True})
    st, r, _ = b.api("POST", f"/api/livetv/play/{mtv3['id']}", {"caps": caps, "subtitles": True}, csrf=csrf)
    oma = avattu(r.get("liveStreamId")) if st == 200 else None
    check("X5 rinnakkaiskanava ei aukea: kanava aukeaa ilman tekstitystä", st == 200 and r.get("subtitles") == {"available": True, "on": False, "failed": True}
          and oma and oma.replace("-", "") == mtv3["id"].replace("-", ""), (st, r, oma))
    check("X5 varoitus lokissa", ydin_log_count("tekstityskanava-ei-auennut") == varoitukset + 1, ydin_log_count("tekstityskanava-ei-auennut"))
    sulje(r)
    jf_ctl("/_test/livetv/teksti-rikki", {"on": False})

    st, r, _ = b.api("POST", f"/api/livetv/play/{tv1['id']}", {"caps": caps, "subtitles": True}, csrf=csrf)
    check("X6 Ylen kanava: läpivienti, ei subtitles-kenttää", st == 200 and r["mode"] == "passthrough" and "subtitles" not in r, (st, r))

    print(f"\n{'KAIKKI OK' if not FAILS else 'VIRHEITÄ: ' + str(len(FAILS))}")
    sys.exit(1 if FAILS else 0)


if __name__ == "__main__":
    main()
