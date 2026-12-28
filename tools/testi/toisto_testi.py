#!/usr/bin/env python3
"""Etätoiston raja, laatuvalinta, HEVC-uudelleenpaketointi, sarjakirjaston TMDb ja
sävykartoitus (beta.14) testi-OIDC:tä ja testi-Jellyfiniä vasten.

Ajetaan puhtaaseen tietokantaan (aja_testit.sh). Taustaa (28.10.2026, tuotanto):
- Thor 4K HDR muunnettiin internetiin lähteen nopeuteen 51,7 Mbit/s 4K-kokoisena, ja
  yhteydestä mahtui ulos enintään 47 Mbit/s → toisto pätki.
- Doctor Strange (HEVC 6,1 Mbit/s) muunnettiin turhaan H.264:ksi 12,1 Mbit/s:iin.
- Sarjakirjasto oli luotu Jellyfinin oletuksilla, joissa TMDb on pois päältä sarjojen
  kuvista sekä kausien ja jaksojen tiedoista → 154 sarjaa ilman yhtään julistetta.
- HDR muunnettiin ilman sävykartoitusta → haalea kuva.

Testipalvelin jäljittelee Jellyfiniä, mutta ei tee sen oikeita muunnospäätöksiä: tässä
todennetaan, mitä ydin pyytää. Oikea päätös todennetaan tuotannon Jellyfinillä.
"""
import os
import subprocess
import sys
import time
import urllib.parse

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import CORE, FAILS, Browser, check, jf_ctl, jf_state, oidc_ctl, request, ydin_log_count  # noqa: E402

HOME_IP = "10.20.1.12"
MESH_IP = "100.64.0.4"
NET_IP = "203.0.113.7"


def login(sub, name, groups):
    oidc_ctl("/_test/user", {"user": {"sub": sub, "name": name, "groups": groups}, "reset_sso": True})
    b = Browser()
    b.login()
    st, me, _ = b.api("GET", "/api/me")
    assert st == 200, (st, me)
    return b, me


def last_info(item_id=None):
    infos = jf_state()["playback_infos"]
    if item_id:
        infos = [i for i in infos if i["id"] == item_id]
    return infos[-1] if infos else None


def stream_query(url):
    """Allekirjoitetun osoitteen kysely (Jellyfinin parametrit, ei tunnisteita)."""
    return dict(urllib.parse.parse_qsl(urllib.parse.urlparse(url).query))


def wait_ready(timeout=30):
    end = time.time() + timeout
    while time.time() < end:
        try:
            st, _, _ = request(CORE, "GET", "/readyz")
            if st == 200:
                return True
        except OSError:
            pass
        time.sleep(0.3)
    return False


def restart_core():
    """Ydin uudelleen; odotetaan, että taustalla ajettava Jellyfin-valmistelu on valmis
    (/readyz kertoo vain tietokannasta)."""
    here = os.path.dirname(os.path.abspath(__file__))
    before = ydin_log_count("Jellyfin valmiina")
    subprocess.run(["sh", os.path.join(here, "kaynnista.sh"), "vain-ydin"], check=True, capture_output=True)
    if not wait_ready():
        return False
    end = time.time() + 30
    while time.time() < end:
        if ydin_log_count("Jellyfin valmiina") > before:
            return True
        time.sleep(0.3)
    return False


def main():
    end = time.time() + 30
    while ydin_log_count("Jellyfin valmiina") < 1 and time.time() < end:
        time.sleep(0.3)
    print("T1. Sarjakirjasto luodaan TMDb:llä (Jellyfin 12.3:n oletukset jäljitelty)")
    folders = jf_state()["folders"]
    sarjat = folders.get("Sarjat")
    check("Sarjat-kirjasto luotu", sarjat is not None, list(folders))
    types = {t["Type"]: t for t in sarjat["LibraryOptions"]["TypeOptions"]}
    check("sarjojen kuvat TMDb:stä", types["Series"]["ImageFetchers"] == ["TheMovieDb"], types["Series"])
    check("sarjojen tiedot TMDb:stä (Jellyfinin oletus säilyy)", types["Series"]["MetadataFetchers"] == ["TheMovieDb"], types["Series"])
    check("kausien tiedot ja kuvat TMDb:stä", types["Season"]["MetadataFetchers"] == ["TheMovieDb"] and types["Season"]["ImageFetchers"] == ["TheMovieDb"], types["Season"])
    check("jaksojen tiedot TMDb:stä, kuvat TMDb + ruutukaappaus",
          types["Episode"]["MetadataFetchers"] == ["TheMovieDb"] and types["Episode"]["ImageFetchers"] == ["TheMovieDb", "Screen Grabber"], types["Episode"])
    movie = {t["Type"]: t for t in folders["Elokuvat"]["LibraryOptions"]["TypeOptions"]}
    check("elokuvakirjasto ennallaan", movie["Movie"]["ImageFetchers"] == ["TheMovieDb"], movie)
    check("uudelle kirjastolle ei erillistä kohdepäivitystä (koko skannaus riittää)", jf_state()["item_refreshes"] == [], jf_state()["item_refreshes"])

    print("T2. Olemassa olevan sarjakirjaston korjaus käynnistyksessä")
    rikki = [
        {"Type": "Series", "MetadataFetchers": ["TheMovieDb"], "MetadataFetcherOrder": ["TheMovieDb", "The Open Movie Database"],
         "ImageFetchers": [], "ImageFetcherOrder": ["TheMovieDb"], "ImageOptions": []},
        {"Type": "Season", "MetadataFetchers": [], "MetadataFetcherOrder": ["TheMovieDb"], "ImageFetchers": [], "ImageFetcherOrder": ["TheMovieDb"], "ImageOptions": []},
        {"Type": "Episode", "MetadataFetchers": [], "MetadataFetcherOrder": ["TheMovieDb", "The Open Movie Database"],
         "ImageFetchers": ["Screen Grabber"], "ImageFetcherOrder": ["TheMovieDb", "The Open Movie Database", "Embedded Image Extractor", "Screen Grabber"], "ImageOptions": []},
    ]
    jf_ctl("/_test/folder-options", {"name": "Sarjat", "TypeOptions": rikki})
    ops_before = len(jf_state()["lib_ops"])
    check("ydin käynnistyy uudelleen", restart_core())
    st = jf_state()
    types = {t["Type"]: t for t in st["folders"]["Sarjat"]["LibraryOptions"]["TypeOptions"]}
    check("korjattu: sarjojen kuvat, kausien ja jaksojen tiedot TMDb:stä",
          types["Series"]["ImageFetchers"] == ["TheMovieDb"] and types["Season"]["MetadataFetchers"] == ["TheMovieDb"]
          and types["Season"]["ImageFetchers"] == ["TheMovieDb"] and types["Episode"]["MetadataFetchers"] == ["TheMovieDb"]
          and types["Episode"]["ImageFetchers"] == ["TheMovieDb", "Screen Grabber"], types)
    check("muut kentät säilyivät (järjestys)", types["Series"]["MetadataFetcherOrder"] == ["TheMovieDb", "The Open Movie Database"], types["Series"])
    new_ops = st["lib_ops"][ops_before:]
    check("asetus kirjoitettu kerran, kirjastoa ei luotu uudelleen",
          [o["op"] for o in new_ops] == ["asetukset"] and new_ops[0]["name"] == "Sarjat", new_ops)
    refs = st["item_refreshes"]
    sarjat_id = st["folders"]["Sarjat"]["ItemId"]
    check("puuttuvien haku: vain Sarjat, ei korvata olemassa olevaa",
          len(refs) == 1 and refs[0]["id"] == sarjat_id and refs[0]["q"].get("Recursive") == "true"
          and refs[0]["q"].get("MetadataRefreshMode") == "FullRefresh" and refs[0]["q"].get("ImageRefreshMode") == "FullRefresh"
          and refs[0]["q"].get("ReplaceAllMetadata") == "false" and refs[0]["q"].get("ReplaceAllImages") == "false", refs)
    check("ydin käynnistyy toisen kerran", restart_core())
    st = jf_state()
    check("toisella käynnistyksellä ei uutta kirjoitusta eikä hakua",
          [o["op"] for o in st["lib_ops"][ops_before:]] == ["asetukset"] and len(st["item_refreshes"]) == 1,
          (st["lib_ops"][ops_before:], st["item_refreshes"]))

    print("T3. Sävykartoitus muunnosasetuksissa")
    enc = jf_state()["encoding"]
    check("EnableTonemapping päällä (nvenc)", enc.get("EnableTonemapping") is True and enc.get("HardwareAccelerationType") == "nvenc", enc)
    check("HEVC-koodaus yhä pois", enc.get("AllowHevcEncoding") is False, enc)

    a, me = login("testi-sub-aino", "Aino Testi", ["role-admin"])
    csrf = me["csrf"]
    st, me2, _ = a.api("POST", "/api/session/profile", {"profileId": me["ownerId"]}, csrf=csrf)
    assert st == 200, (st, me2)
    st, items, _ = a.api("GET", "/api/items?kind=movie&sort=name")
    avi = next(i for i in items["items"] if i["name"] == "Vanha elokuva")
    webm = next(i for i in items["items"] if i["name"] == "Revontulten yö")

    def play(item, ip, body=None, item_id=None):
        extra = {"X-Real-Ip": ip} if ip else None
        st, pb, _ = a.api("POST", f"/api/playback/{item['id']}", {"caps": {}, **(body or {})}, csrf=csrf, extra=extra)
        return st, pb, last_info(item["id"])

    print("T4. Kotiverkossa ja meshissä täysi laatu")
    for ip, nimi in ((HOME_IP, "kotiverkko"), (MESH_IP, "mesh")):
        st, pb, info = play(avi, ip)
        prof = info["body"]["DeviceProfile"]
        check(f"{nimi}: 120 Mbit/s, suoran toiston raja 200 Mbit/s",
              st == 200 and info["body"]["MaxStreamingBitrate"] == 120_000_000 and prof["MaxStaticBitrate"] == 200_000_000, (st, info and info["body"].get("MaxStreamingBitrate")))
        check(f"{nimi}: ei kokorajaa muunnokseen", "MaxWidth" not in stream_query(pb["url"]), pb["url"])
        check(f"{nimi}: laatu kerrotaan", pb.get("quality") == {"setting": "auto", "applied": "original", "remote": False, "maxBitrate": 120_000_000, "lower": "1080p"}, pb.get("quality"))

    print("T5. Kodin ulkopuolelta 1080p ja 8 Mbit/s")
    for ip, nimi in ((NET_IP, "internet"), (None, "ilman osoitetta")):
        st, pb, info = play(avi, ip)
        prof = info["body"]["DeviceProfile"]
        q = stream_query(pb["url"])
        check(f"{nimi}: 8 Mbit/s myös suoralle toistolle",
              st == 200 and info["body"]["MaxStreamingBitrate"] == 8_000_000 and prof["MaxStreamingBitrate"] == 8_000_000
              and prof["MaxStaticBitrate"] == 8_000_000, info["body"].get("MaxStreamingBitrate"))
        check(f"{nimi}: muunnos enintään 1920×1080", q.get("MaxWidth") == "1920" and q.get("MaxHeight") == "1080", q)
        check(f"{nimi}: tunniste ei näy osoitteessa", "api_key" not in pb["url"].lower(), pb["url"])
        check(f"{nimi}: laatu 1080p, kodin ulkopuolella", pb.get("quality") == {"setting": "auto", "applied": "1080p", "remote": True, "maxBitrate": 8_000_000, "lower": "720p"}, pb.get("quality"))
        check(f"{nimi}: toistotapa muunnos", pb.get("playMethod") == "Transcode", pb.get("playMethod"))
    st, pb, info = play(webm, NET_IP, {"caps": {"webm": True, "vp9": True, "opus": True}})
    check("internet: suoraan toistettava tiedosto toistuu yhä suoraan (raja välitetty Jellyfinille)",
          st == 200 and pb["kind"] == "direct" and info["body"]["DeviceProfile"]["MaxStaticBitrate"] == 8_000_000, (st, pb.get("kind")))

    print("T6. Laatuvalinta")
    st, pb, info = play(avi, NET_IP, {"quality": "original"})
    check("alkuperäinen kodin ulkopuolella: ei rajaa", info["body"]["MaxStreamingBitrate"] == 120_000_000 and "MaxWidth" not in stream_query(pb["url"])
          and pb["quality"]["applied"] == "original" and pb["quality"]["remote"] is True, (info["body"]["MaxStreamingBitrate"], pb["quality"]))
    st, pb, info = play(avi, HOME_IP, {"quality": "720p"})
    q = stream_query(pb["url"])
    check("720p kotona: 4 Mbit/s ja 1280×720", info["body"]["MaxStreamingBitrate"] == 4_000_000 and q.get("MaxWidth") == "1280"
          and q.get("MaxHeight") == "720" and pb["quality"]["applied"] == "720p", (info["body"]["MaxStreamingBitrate"], q))
    st, pb, info = play(avi, HOME_IP, {"quality": "1080p"})
    check("1080p kotona: 8 Mbit/s", info["body"]["MaxStreamingBitrate"] == 8_000_000 and pb["quality"]["setting"] == "1080p", pb["quality"])
    st, pb, info = play(avi, NET_IP, {"quality": "8k"})
    check("tuntematon valinta = automaattinen", st == 200 and pb["quality"]["setting"] == "auto" and pb["quality"]["applied"] == "1080p", (st, pb.get("quality")))
    st, pb, info = play(avi, NET_IP, {"maxBitrate": 3_000_000})
    check("asiakkaan oma yläraja voi vain laskea", info["body"]["MaxStreamingBitrate"] == 3_000_000, info["body"]["MaxStreamingBitrate"])
    st, pb, info = play(avi, HOME_IP, {"maxBitrate": 300_000_000})
    check("asiakkaan liian suuri yläraja ei nosta", info["body"]["MaxStreamingBitrate"] == 120_000_000, info["body"]["MaxStreamingBitrate"])

    print("T7. HEVC kulkee muuntamatta, kun laite osaa sen")
    st, pb, info = play(avi, NET_IP, {"caps": {"hevc": True}})
    tps = [t for t in info["body"]["DeviceProfile"]["TranscodingProfiles"] if t["Type"] == "Video"]
    check("HEVC-laite: ensimmäinen muunnosprofiili fMP4 + h264,hevc, ts varalla",
          tps[0]["Container"] == "mp4" and tps[0]["VideoCodec"] == "h264,hevc" and tps[0]["Protocol"] == "hls" and tps[1]["Container"] == "ts", tps)
    st, pb, info = play(avi, NET_IP, {"caps": {}})
    tps = [t for t in info["body"]["DeviceProfile"]["TranscodingProfiles"] if t["Type"] == "Video"]
    check("ilman HEVC-tukea: vain ts kuten ennen", len(tps) == 1 and tps[0]["Container"] == "ts", tps)
    jf_ctl("/_test/remux", {"id": avi["id"], "on": True})
    st, pb, info = play(avi, NET_IP, {"caps": {"hevc": True}})
    q = stream_query(pb["url"])
    check("uudelleenpaketointi: toistotapa DirectStream", st == 200 and pb["playMethod"] == "DirectStream" and pb["kind"] == "hls", (st, pb))
    check("uudelleenpaketointi: ei kokorajaa (se pakottaisi muunnoksen)", "MaxWidth" not in q and q.get("SegmentContainer") == "mp4", q)
    st, pb, info = play(avi, NET_IP, {"caps": {}})
    check("sama kohde ilman HEVC-tukea: muunnos ja kokoraja", pb["playMethod"] == "Transcode" and stream_query(pb["url"]).get("MaxWidth") == "1920", pb)
    jf_ctl("/_test/remux", {"id": avi["id"], "on": False})
    jf_ctl("/_test/audio-only", {"id": avi["id"], "on": True})
    st, pb, info = play(avi, NET_IP, {"caps": {"hevc": True}})
    check("vain ääni muuttuu (5.1 → stereo): ei kokorajaa, kuva kopioidaan",
          st == 200 and "MaxWidth" not in stream_query(pb["url"]) and pb["transcodeReasons"] == ["ContainerNotSupported", "AudioChannelsNotSupported"], (st, pb.get("url"), pb.get("transcodeReasons")))
    jf_ctl("/_test/audio-only", {"id": avi["id"], "on": False})

    print("T7b. MicroDVD-tekstitys muunnetaan ytimessä (beta.16)")
    jf_ctl("/_test/microdvd", {"id": avi["id"], "on": True})
    st, pb, info = play(avi, HOME_IP)
    subs = pb.get("subtitles") or []
    md = next((s for s in subs if s.get("index") == 2), None)
    check("MicroDVD tarjotaan tekstiraitana ytimen muunnosreitillä",
          st == 200 and md and md["kind"] == "text" and "/Subtitles/2/microdvd/25000/Stream.vtt" in (md.get("url") or ""), subs)
    if md:
        st, hd, raw = request(CORE, "GET", md["url"], {})
        vtt = raw.decode("utf-8", "replace")
        hd = {k.lower(): v for k, v in hd}
        check("muunnos: 200, text/vtt ja WebVTT-otsake", st == 200 and hd.get("content-type", "").startswith("text/vtt") and vtt.startswith("WEBVTT"), (st, hd, vtt[:80]))
        check("muunnos: tiedoston kuvanopeus 29,97 (342 → 11,411 s)", "00:00:11.411 --> 00:00:15.983\nITSE ILKIMYS" in vtt, vtt)
        check("muunnos: Windows-1252 → UTF-8, kursiivi ja HTML-merkit", "<i>Päivää</i>\n&lt;hei&gt; &amp; moi" in vtt, vtt)
        st, hd, _ = request(CORE, "HEAD", md["url"], {})
        check("muunnos: HEAD", st == 200, st)
        # 1.6: ajoituksen siirto toimii myös ytimen omassa MicroDVD-muunnoksessa.
        st, _, raw = request(CORE, "GET", md["url"] + ("&" if "?" in md["url"] else "?") + "siirto=2000", {})
        check("muunnos + siirto 2 s (11,411 → 13,411 s)", st == 200 and "00:00:13.411 --> 00:00:17.983\nITSE ILKIMYS" in raw.decode("utf-8", "replace"), (st, raw[:120]))
        bad = md["url"].replace("/microdvd/25000/", "/microdvd/25000/../")
        st, _, _ = request(CORE, "GET", bad, {})
        check("muunnosreitti ei päästä muualle", st in (403, 404), st)
    jf_ctl("/_test/microdvd", {"id": avi["id"], "on": False})
    st, pb, info = play(webm, HOME_IP)
    srt = next((s for s in (pb.get("subtitles") or []) if s.get("index") == 3), None)
    check("SRT-tekstitys kulkee ennallaan Jellyfinin muunnoksella", srt and srt["url"] and "/Subtitles/3/0/Stream.vtt" in srt["url"], srt)

    print("T7c. Tekstityksen ajoituksen siirto (1.6)")
    if srt and srt.get("url"):
        def vtt_of(lisa):
            st, hd, raw = request(CORE, "GET", srt["url"] + (("&" if "?" in srt["url"] else "?") + lisa if lisa else ""), {})
            return st, {k.lower(): v for k, v in hd}, raw.decode("utf-8", "replace")
        st0, _, alku = vtt_of("")
        check("alkuperäinen: ensimmäinen repliikki 1–5 s", st0 == 200 and "00:00:01.000 --> 00:00:05.000" in alku, (st0, alku[:120]))
        st, hd, v = vtt_of("siirto=1500")
        check("siirto +1,5 s: ajat siirtyvät, teksti säilyy",
              st == 200 and hd.get("content-type", "").startswith("text/vtt") and v.startswith("WEBVTT")
              and "00:00:02.500 --> 00:00:06.500\nTämä on testitekstitys." in v and "00:00:07.500 --> 00:00:11.500\nToinen rivi" in v, (st, hd, v[:200]))
        st, _, v = vtt_of("siirto=-5000")
        check("siirto −5 s: nollaan päättyvä repliikki jää pois, seuraava siirtyy",
              st == 200 and "testitekstitys" not in v and "00:00:01.000 --> 00:00:05.000\nToinen rivi" in v, (st, v[:200]))
        st, _, v = vtt_of("siirto=-1500")
        check("siirto −1,5 s: alku rajataan nollaan", st == 200 and "00:00:00.000 --> 00:00:03.500\nTämä on testitekstitys." in v, (st, v[:200]))
        check("siirto 0 ja kelvoton arvo: tiedosto sellaisenaan", vtt_of("siirto=0")[2] == alku and vtt_of("siirto=abc")[2] == alku, None)
        st, _, _ = request(CORE, "HEAD", srt["url"] + ("&" if "?" in srt["url"] else "?") + "siirto=1500", {})
        check("siirto: HEAD", st == 200, st)

    print("T8. Suora TV kodin ulkopuolelta")
    st, ch, _ = a.api("GET", "/api/livetv/channels")
    chans = ch["channels"] if st == 200 else []
    check("kanavat saatavilla", len(chans) >= 3, (st, len(chans)))
    if len(chans) >= 3:
        mtv3 = chans[2]
        cid = mtv3["id"]
        for ip, odotus, nimi in ((HOME_IP, "20000000", "kotona"), (NET_IP, "8000000", "internetistä")):
            st, lj, _ = a.api("POST", f"/api/livetv/play/{cid}", {"caps": {}}, csrf=csrf, extra={"X-Real-Ip": ip})
            info = next((i for i in reversed(jf_state()["playback_infos"]) if i["q"].get("isplayback") == "true"), None)
            check(f"{nimi}: antennikanava {int(odotus) // 1_000_000} Mbit/s", st == 200 and info and info["q"].get("maxstreamingbitrate") == odotus,
                  (st, info and info["q"].get("maxstreamingbitrate")))
            if st == 200 and lj.get("liveStreamId"):
                a.api("POST", "/api/livetv/stop", {"liveStreamId": lj["liveStreamId"], "playSessionId": lj.get("playSessionId")}, csrf=csrf)

    print("T9. Kuvakkeet tarjoillaan ilman kirjautumista")
    for path, ctype in (("/favicon.ico", "image/"), ("/favicon.svg", "image/svg"), ("/apple-touch-icon.png", "image/png"),
                        ("/icon-192.png", "image/png"), ("/icon-512.png", "image/png"), ("/icon-maskable-512.png", "image/png"),
                        ("/manifest.webmanifest", "")):
        st, hd, raw = request(CORE, "GET", path)
        hd = {k.lower(): v for k, v in hd}
        check(f"{path} 200 {ctype or 'manifest'}", st == 200 and len(raw) > 100 and hd.get("content-type", "").startswith(ctype), (st, hd.get("content-type"), len(raw)))
    st, hd, raw = request(CORE, "GET", "/")
    html = raw.decode("utf-8", "replace")
    check("sivun otsakkeessa kuvakkeet", 'href="/favicon.ico"' in html and 'href="/apple-touch-icon.png"' in html and 'href="/manifest.webmanifest"' in html)

    print()
    if FAILS:
        print(f"VIRHEITÄ {len(FAILS)}:")
        for f in FAILS:
            print("  -", f)
        sys.exit(1)
    print("Kaikki toistotestit läpi.")


if __name__ == "__main__":
    main()
