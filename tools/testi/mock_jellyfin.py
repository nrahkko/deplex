#!/usr/bin/env python3
"""Testi-Jellyfin (12.x-rajapinnan muotoinen) ytimen paikalliseen testaukseen.

Toteuttaa vain ne polut, joita media-ydin käyttää, ja valvoo samat asiat kuin
oikea Jellyfin: tunnisteet, ylläpito-oikeudet, käyttäjäpolitiikan ikärajat ja
kirjastorajaukset. Jokainen pyyntö kirjataan (/_test/log), ja jos kyselyssä
näkyy api_key, se kirjataan vuotona (/_test/state → leaks).
"""
import hashlib
import json
import os
import random
import re
import secrets
import sys
import threading
import time
import urllib.parse
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

PORT = int(os.environ.get("JF_PORT", "9200"))
MEDIA = os.environ.get("JF_MEDIA", os.path.join(os.path.dirname(__file__), "media"))
LOCK = threading.RLock()


def gid(name):
    return hashlib.md5(name.encode()).hexdigest()


def dashed(i):
    """Jellyfin 12 kirjoittaa osoitteisiin GUIDin väliviivoin (Id-kentät ilman)."""
    return f"{i[:8]}-{i[8:12]}-{i[12:16]}-{i[16:20]}-{i[20:]}"


TICKS = 10_000_000
SCORES = {"S": 0, "K-7": 7, "K-12": 12, "K-16": 16, "K-18": 18}

S = {
    # beta.46: media-segmentit kohteittain (Jellyfinin lisäosan tuottamat), asetetaan /_test/segmentit-kutsulla.
    "segments": {},
    # 1.5: luvut kohteittain (Jellyfinin `Chapters`), asetetaan /_test/luvut-kutsulla.
    "chapters": {},
    "wizard_done": False,
    "server_config": {"MetadataPath": "/config/metadata", "QuickConnectAvailable": True, "UICulture": "en-US",
                      "LibraryScanFanoutConcurrency": 0, "SomeFutureField": "säilytä"},
    "encoding": {"HardwareAccelerationType": "none", "EncoderPreset": "auto", "TranscodingTempPath": None},
    "users": {},
    "tokens": {},
    "folders": {},
    "userdata": {},
    "tasks": [{"Id": "task-scan", "Key": "RefreshLibrary", "Name": "Scan Media Library", "State": "Idle",
               "Triggers": [{"Type": "IntervalTrigger", "IntervalTicks": 12 * 3600 * TICKS}]},
              {"Id": "task-guide", "Key": "RefreshGuide", "Name": "Refresh Guide", "State": "Idle",
               "Triggers": [{"Type": "IntervalTrigger", "IntervalTicks": 24 * 3600 * TICKS}]},
              # beta.49: Jellyfin 12.4:n esikatselukuvien tehtävä oletusajastuksella (klo 03.00, ei enimmäiskestoa).
              {"Id": "task-trickplay", "Key": "RefreshTrickplayImages", "Name": "Generate Trickplay Images", "Category": "Library",
               "State": "Idle", "Triggers": [{"Type": "DailyTrigger", "TimeOfDayTicks": 3 * 3600 * TICKS, "MaxRuntimeTicks": None}]}],
    # beta.49: esikatselukuvat kohteittain ({mediaSourceId: {leveys: TrickplayInfoDto}}), arkkien haut ja pysäytykset.
    "trickplay": {}, "trickplay_reqs": [], "trickplay_ehdot": [], "task_stops": [],
    "log": [],
    # beta.39: ytimen lataamat tekstitykset (Jellyfinin metatietokansio), median vieressä olevat ulkoiset tekstitykset ja viive.
    # 0.42.3: elokuvatiedosto, jossa on omia tekstitysraitoja (upotus_e2e.py tekee sen; None = media/elokuva.webm).
    "elokuvatiedosto": None,
    "uploads": {}, "sidecars": {}, "upload_delay": 0.0, "upload_fail": False, "hash_reads": [], "hash_mode": "ok",
    # beta.14: toistopäätösten pyynnöt (laiteprofiili ja kysely), uudelleenpaketoitavat
    # kohteet ja kohdekohtaiset päivitykset ("Etsi puuttuvat metatiedot").
    "playback_infos": [],
    "remux_items": [],
    "microdvd_items": [],
    "fav_log": [],
    # Kuten tuotannon Doctor Strange iPhonella: vain ääni (5.1 → 2.0) ja säiliö muuttuvat.
    "audio_only_items": [],
    # beta.69 (vikailmoitus 93a14056): kuten Jellyfin 12.4 katsomattomalle Siilo K3J5:lle (mitattu 1.12.2026):
    # E-AC-3-ääni (ei oletusraita), ja suora toisto ja uudelleenpaketointi luvataan laiteprofiilin äänestä välittämättä.
    "eac3_items": [],
    # 0.17.0: kohteet, joissa on animen tapaan kaksi ASS-tekstitystä (Signs pakotettu, Full oletus) ja fonttiliite.
    "ass_items": [],
    # 0.18.0: julkaisutiedot päivitysten tarkistukselle (GitHubin releases.json:n tilalla) ja hakulaskuri.
    "julkaisut": None,
    "julkaisut_tila": 200,
    "julkaisut_haut": 0,
    "item_refreshes": [],
    "on_refresh": [],
    "excludes": [],
    "leaks": [],
    "reports": [],
    "fail": False,
    "refreshes": 0,
    # Poistettujen kirjastojen näkymät kuten Jellyfin 12.2:ssa (LibraryManager.ValidateTopLibraryFolders):
    # poistettu kirjasto jää kantaan, kunnes seuraava ylätason tarkistus poistaa sen, ja muistiin
    # (käyttäjien näkymiin), kunnes sitä seuraava tarkistus lataa näkymät kannasta uudelleen.
    "views_db": {},
    "views_mem": {},
    "lib_ops": [],
    # Suora TV. Käsin tehdyn kokeilun jäänteet (viritin ja opas) ytimen pitää poistaa.
    "livetv": {"TunerHosts": [{"Id": "kokeiluviritin", "Type": "m3u", "Url": "/config/livetv-testi/kokeilu.m3u", "FriendlyName": "kokeilu", "TunerCount": 1}],
               "ListingProviders": [{"Id": "kokeiluopas", "Type": "xmltv", "Path": "/config/livetv-testi/opas.xml"}],
               "RecordingPath": None, "EnableRecordingSubfolders": False, "PrePaddingSeconds": 0, "PostPaddingSeconds": 0,
               "SomeFutureLiveTvField": "säilytä"},
    "timers": {},
    "series_timers": {},
    "live_streams": {},
    "closed_streams": [],
    "killed": [],
    "task_runs": [],
    "yle_log": [],
    "muu_log": [],
    # Ylen jäljitelmän tila: ok, alas (503 kaikkeen) tai hidas (master-soittolista 6 s).
    "yle_mode": "ok",
    # Varakanavat lisätty kanavalistaan, mutta Jellyfin ei ole vielä lukenut sitä
    # (kuten Jellyfinissä: M3U luetaan uudelleen vasta oppaan päivityksessä).
    "backups_unread": False,
    "teksti_rikki": False,
    # Vikailmoitusten palvelinpuoli (beta.13): toistossa olevat laitteet /sessions/playing-
    # raporteista, muunnoksen tiedot (Jellyfinin TranscodingInfo-kentät) ja toisen käyttäjän
    # muunnos, jonka tiedot eivät saa päätyä ilmoitukseen. sessions_mode: ok, hidas (3 s), virhe.
    "now_playing": {},
    "transcode_info": {"VideoCodec": "h264", "AudioCodec": "aac", "Container": "ts", "IsVideoDirect": False,
                       "IsAudioDirect": False, "Bitrate": 8000000, "Framerate": 18.4, "CompletionPercentage": 12.5,
                       "Width": 1920, "Height": 1080, "AudioChannels": 2, "HardwareAccelerationType": "nvenc",
                       "TranscodeReasons": ["VideoCodecNotSupported"]},
    "other_transcode": False,
    "sessions_mode": "ok",
}

ITEMS = {}


def validate_top_folders():
    """Jellyfin 12.2:n ValidateTopLibraryFolders poistettujen kirjastojen kannalta.

    Käyttäjien näkymät ladataan ensin kannasta muistiin (myös jo poistetut kirjastot,
    joiden rivit ovat vielä kannassa), ja vasta sitten poistetut rivit poistetaan kannasta.
    Muisti siis puhdistuu vasta seuraavassa tarkistuksessa tai Jellyfinin käynnistyksessä.
    """
    S["views_mem"] = dict(S["views_db"])
    S["views_db"] = {}


def add_item(**kw):
    ITEMS[kw["Id"]] = kw


def build_items():
    add_item(Id=gid("m1"), Name="Revontulten yö", Type="Movie", Library="Elokuvat", ProductionYear=2024,
             OfficialRating="K-7", CommunityRating=7.8, RunTimeTicks=20 * TICKS, Container="webm",
             Overview="Testielokuva revontulista. Suoraan toistettava WebM.", Genres=["Draama", "Luonto"],
             DateCreated="2026-10-01T10:00:00Z", Media="webm")
    add_item(Id=gid("m2"), Name="Vanha elokuva", Type="Movie", Library="Elokuvat", ProductionYear=1999,
             OfficialRating="K-12", CommunityRating=6.1, RunTimeTicks=24 * TICKS, Container="avi",
             Overview="AVI-tiedosto, joka vaatii transkoodauksen.", Genres=["Komedia"],
             DateCreated="2026-09-01T10:00:00Z", Media="avi")
    add_item(Id=gid("m3"), Name="Aikuisten elokuva", Type="Movie", Library="Elokuvat", ProductionYear=2010,
             OfficialRating="K-18", CommunityRating=7.0, RunTimeTicks=20 * TICKS, Container="webm",
             Overview="Vain aikuisille.", Genres=["Jännitys"], DateCreated="2026-08-01T10:00:00Z", Media="webm")
    add_item(Id=gid("m4"), Name="Luokittelematon dokumentti", Type="Movie", Library="Elokuvat",
             ProductionYear=2021, OfficialRating=None, RunTimeTicks=20 * TICKS, Container="webm",
             Overview="Ei ikärajaa.", Genres=["Dokumentti"], DateCreated="2026-07-01T10:00:00Z", Media="webm")
    s1 = gid("s1")
    se1 = gid("se1")
    add_item(Id=s1, Name="Tunturin tarinat", Type="Series", Library="Sarjat", ProductionYear=2025,
             OfficialRating="K-7", Overview="Testisarja.", Genres=["Draama"], DateCreated="2026-10-05T10:00:00Z",
             IsFolder=True, ChildCount=1)
    add_item(Id=se1, Name="Kausi 1", Type="Season", Library="Sarjat", SeriesId=s1, SeriesName="Tunturin tarinat",
             IndexNumber=1, IsFolder=True, ChildCount=2, OfficialRating="K-7", DateCreated="2026-10-05T10:00:00Z")
    for n in (1, 2):
        add_item(Id=gid(f"e{n}"), Name=f"Jakso {n}", Type="Episode", Library="Sarjat", SeriesId=s1,
                 SeriesName="Tunturin tarinat", SeasonId=se1, ParentIndexNumber=1, IndexNumber=n,
                 OfficialRating="K-7", RunTimeTicks=24 * TICKS, Container="mkv", Overview=f"Jakso {n} kuvaus.",
                 DateCreated=f"2026-10-0{4 + n}T10:00:00Z", Media="mkv")
    build_music()
    # Suorituskykytesti (15.12.2026): JF_SKAALA="elokuvia,sarjoja,jaksoja_per_sarja" lisää synteettisen kirjaston.
    skaala = os.environ.get("JF_SKAALA")
    if skaala:
        n_el, n_sa, n_ja = (int(x) for x in skaala.split(","))
        lajit = ["Draama", "Komedia", "Jännitys", "Dokumentti", "Seikkailu", "Kauhu", "Romantiikka", "Animaatio"]
        for k in range(n_el):
            add_item(Id=gid(f"sk-m{k}"), Name=f"Skaalaelokuva {k:05d}", Type="Movie", Library="Elokuvat",
                     ProductionYear=1950 + k % 75, OfficialRating=["K-7", "K-12", "K-16", "S"][k % 4],
                     CommunityRating=round(4 + (k * 37 % 60) / 10, 1), RunTimeTicks=(80 + k % 60) * 60 * TICKS,
                     Container="mkv", Media="mkv", Overview=f"Synteettinen elokuva {k} suorituskykytestiin. " * 4,
                     Genres=[lajit[k % 8], lajit[(k * 3) % 8]], DateCreated=f"2025-{1 + k % 12:02d}-{1 + k % 28:02d}T10:00:00Z",
                     ProviderIds={"Tmdb": str(100000 + k)})
        for k in range(n_sa):
            sid = gid(f"sk-s{k}")
            add_item(Id=sid, Name=f"Skaalasarja {k:04d}", Type="Series", Library="Sarjat", ProductionYear=2000 + k % 25,
                     OfficialRating="K-12", Overview=f"Synteettinen sarja {k}.", Genres=[lajit[k % 8]],
                     DateCreated=f"2025-{1 + k % 12:02d}-{1 + k % 28:02d}T11:00:00Z", IsFolder=True, ChildCount=1)
            kaudet = max(1, n_ja // 10)
            for ka in range(kaudet):
                seid = gid(f"sk-s{k}-k{ka}")
                add_item(Id=seid, Name=f"Kausi {ka + 1}", Type="Season", Library="Sarjat", SeriesId=sid,
                         SeriesName=f"Skaalasarja {k:04d}", IndexNumber=ka + 1, IsFolder=True, ChildCount=10,
                         OfficialRating="K-12", DateCreated="2025-06-01T10:00:00Z")
                for j in range(min(10, n_ja - ka * 10)):
                    add_item(Id=gid(f"sk-s{k}-k{ka}-j{j}"), Name=f"Jakso {j + 1}", Type="Episode", Library="Sarjat",
                             SeriesId=sid, SeriesName=f"Skaalasarja {k:04d}", SeasonId=seid, ParentIndexNumber=ka + 1,
                             IndexNumber=j + 1, OfficialRating="K-12", RunTimeTicks=45 * 60 * TICKS, Container="mkv",
                             Media="mkv", Overview=f"Jakso {j + 1}.", DateCreated=f"2025-07-{1 + j % 28:02d}T10:00:00Z")


def stream_set(width, lang, rng="SDR"):
    vs = [] if width is None else [{"Type": "Video", "Codec": "h264", "Width": width, "Height": width * 9 // 16, "VideoRangeType": rng, "IsDefault": True}]
    return vs + [{"Type": "Audio", "Codec": "aac", "Language": lang, "IsDefault": True, "Channels": 2}]


def add_versions():
    """beta.15: saman elokuvan versiot (sama TMDb-tunniste). Lisätään vain versiotesteissä."""
    def mv(key, name, tmdb, path, width, lang, rating="K-7", minutes=20, created="2026-10-20T10:00:00Z", rng="SDR"):
        add_item(Id=gid(key), Name=name, Type="Movie", Library="Elokuvat", ProductionYear=2020, OfficialRating=rating,
                 CommunityRating=7.0, RunTimeTicks=minutes * 60 * TICKS, Container="webm", Media="webm",
                 Overview=f"{name}: versiotesti.", Genres=["Seikkailu"], DateCreated=created, ProviderIds={"Tmdb": tmdb},
                 Path=path, MediaStreams=stream_set(width, lang, rng))
    mv("v-lumi-en", "Lumikuningatar", "9001", "/media/elokuvat/Snow.Queen.2020.1080p.mkv", 1920, "eng", created="2026-10-21T10:00:00Z")
    mv("v-lumi-fi", "Lumikuningatar", "9001", "/media/elokuvat-suomeksi/Lumikuningatar (2020).ts", 1920, None, created="2026-10-22T10:00:00Z")
    mv("v-lumi-fisd", "Lumikuningatar", "9001", "/media/elokuvat-suomeksi/Lumikuningatar.mp4", 852, "und", created="2026-10-19T10:00:00Z")
    mv("v-osa1", "Kaksiosainen", "9002", "/media/elokuvat/Kaksiosainen.1985.DVDRip.CD1-WAF.avi", 720, None, minutes=50)
    mv("v-osa2", "Kaksiosainen", "9002", "/media/elokuvat/Kaksiosainen.1985.DVDRip.CD2-WAF.avi", 720, None, minutes=48)
    mv("v-esi", "Tähtiretki", "9003", "/media/elokuvat/Tahtiretki 1979_preview.mp4", 1280, "eng", minutes=1)
    mv("v-tayde", "Tähtiretki", "9003", "/media/elokuvat/Tahtiretki 1979.mp4", 1280, "eng", minutes=130)
    mv("v-ika-en", "Ikäraja", "9004", "/media/elokuvat/Age.Limit.2019.2160p.HDR.mkv", 3840, "eng", rating="K-12", rng="HDR10")
    mv("v-ika-fi", "Ikäraja", "9004", "/media/elokuvat-suomeksi/Ikaraja.mp4", 852, "fin", rating="K-7")


def ref(i):
    return {"Name": ITEMS[i]["Name"], "Id": i}


def build_music():
    """Musiikkikirjasto: kolme esittäjää (yksi vain vierailijana), kolme albumia, seitsemän kappaletta."""
    ar1, ar2, ar3 = gid("ar1"), gid("ar2"), gid("ar3")
    add_item(Id=ar1, Name="Gáisá", Type="MusicArtist", Library="Musiikki", Overview="Testiyhtye tuntureilta.",
             Genres=["Joiku"], DateCreated="2026-10-10T10:00:00Z", IsFolder=True, Cover="esittaja.jpg", Backdrop=True)
    add_item(Id=ar2, Name="Tunturikuoro", Type="MusicArtist", Library="Musiikki", DateCreated="2026-10-03T10:00:00Z",
             IsFolder=True, NoImage=True)
    add_item(Id=ar3, Name="Vierailija", Type="MusicArtist", Library="Musiikki", DateCreated="2026-10-10T10:00:00Z",
             IsFolder=True, NoImage=True)
    albums = [
        ("al1", "Ruoktu", ar1, 2024, ["Joiku", "Folk"], "2026-10-12T10:00:00Z", "kansi1.jpg",
         [("Ruoktu", 1, 1, "mp3", [ar1]), ("Biegga", 1, 2, "flac", [ar1, ar3]), ("Čuovga", 1, 3, "mp3", [ar1])]),
        ("al2", "Talvi", ar2, 2019, ["Kuoro"], "2026-10-03T10:00:00Z", "kansi2.jpg",
         [("Lumi", 1, 1, "mp3", [ar2]), ("Pakkanen", 1, 2, "flac", [ar2]), ("Kaamos", 2, 1, "mp3", [ar2])]),
        ("al3", "Kesä", ar1, 2021, ["Folk"], "2026-09-20T10:00:00Z", None, [("Yötön yö", 1, 1, "mp3", [ar1])]),
    ]
    for key, name, artist, year, genres, created, cover, tracks in albums:
        aid = gid(key)
        add_item(Id=aid, Name=name, Type="MusicAlbum", Library="Musiikki", ProductionYear=year, Genres=genres,
                 AlbumArtist=ITEMS[artist]["Name"], AlbumArtists=[ref(artist)], Artists=[ITEMS[artist]["Name"]],
                 Overview=f"Testialbumi {name}.", DateCreated=created, IsFolder=True, ChildCount=len(tracks),
                 **({"Cover": cover} if cover else {"NoImage": True}))
        for tname, disc, num, fmt, performers in tracks:
            add_item(Id=gid(f"{key}:{tname}"), Name=tname, Type="Audio", MediaType="Audio", Library="Musiikki",
                     Album=name, AlbumId=aid, AlbumArtist=ITEMS[artist]["Name"], AlbumArtists=[ref(artist)],
                     Artists=[ITEMS[x]["Name"] for x in performers], ArtistItems=[ref(x) for x in performers],
                     ParentIndexNumber=disc, IndexNumber=num, ProductionYear=year, Genres=genres,
                     RunTimeTicks=(8 if fmt == "flac" else 12) * TICKS, Container=fmt, Media=fmt,
                     DateCreated=created, NoImage=True)


build_items()


# ---------------------------------------------------------------- 1.2: henkilöt ja studiot
#
# Henkilöt ovat Jellyfinin Person-kohteita (eivät kirjastossa). Oletuksena jokaisessa elokuvassa, sarjassa ja
# jaksossa on p1 pääosassa (kuten ennen 1.2:ta); PEOPLE_OF poikkeaa siitä. p3 esiintyy vain K-18-elokuvassa.
PEOPLE = {}
for _k, _n, _b, _d, _pl, _o, _t in [
    ("p1", "Testi Näyttelijä", "1970-05-01T00:00:00Z", None, ["Inari, Suomi"], "Testinäyttelijän esittely.", "pp"),
    ("p2", "Testi Ohjaaja", "1955-01-01T00:00:00Z", "2020-03-01T00:00:00Z", [], "Ohjaajan esittely.", "po"),
    ("p3", "Aikuisnäyttelijä", "1980-01-01T00:00:00Z", None, [], "Vain aikuisille.", None),
]:
    PEOPLE[gid(_k)] = {"Id": gid(_k), "Name": _n, "Type": "Person", "PremiereDate": _b, "EndDate": _d, "ProductionLocations": _pl,
                       "Overview": _o, "Tag": _t}
PEOPLE_OF = {
    gid("m1"): [("p1", "Actor", "Pääosa"), ("p2", "Director", None)],
    gid("m2"): [("p1", "Actor", "Sivuosa"), ("p2", "Writer", None)],
    gid("m3"): [("p3", "Actor", "Pääosa"), ("p1", "Actor", "Cameo")],
    gid("s1"): [("p1", "Actor", "Kertoja")],
}
STUDIOS = {gid("st1"): "Testistudio", gid("st2"): "Toinen studio", gid("st3"): "Yle"}
STUDIOS_OF = {gid("m2"): [gid("st2")], gid("s1"): [gid("st3")]}


def people_of(item):
    if item["Id"] in PEOPLE_OF:
        return PEOPLE_OF[item["Id"]]
    if item["Type"] in ("Movie", "Series", "Episode"):
        return [("p1", "Actor", "Pääosa")]
    return []


def people_dto(item):
    out = []
    for k, t, r in people_of(item):
        pr = PEOPLE[gid(k)]
        d = {"Name": pr["Name"], "Role": r, "Type": t, "Id": gid(k)}
        if pr.get("Tag"):
            d["PrimaryImageTag"] = pr["Tag"]
        out.append(d)
    return out


def studios_of(item):
    if item["Type"] not in ("Movie", "Series"):
        return []
    return STUDIOS_OF.get(item["Id"], [gid("st1")])


def person_dto(pr):
    d = {k: v for k, v in pr.items() if k != "Tag"}
    d["ServerId"] = "testipalvelin"
    d["ImageTags"] = {"Primary": pr["Tag"]} if pr.get("Tag") else {}
    return d


def langs(item, kind):
    """1.2: ääni- (Audio) tai tekstityskielet (Subtitle): kohteen kenttä AudioLangs/SubLangs tai mediatiedoston virrat."""
    key = "AudioLangs" if kind == "Audio" else "SubLangs"
    if key in item:
        return item[key]
    streams = item.get("MediaStreams") or (media_source(item, "x").get("MediaStreams", []) if item.get("Media") else [])
    return [x.get("Language") for x in streams if x.get("Type") == kind and x.get("Language")]


def width_of(item):
    if "Width" in item:
        return item["Width"]
    streams = item.get("MediaStreams") or (media_source(item, "x").get("MediaStreams", []) if item.get("Media") else [])
    return max([x.get("Width") or 0 for x in streams if x.get("Type") == "Video"] or [0])


# ---------------------------------------------------------------- 1.1: tunnistus (RemoteSearch)
#
# Testiluettelo TMDb:n tapaan. Haku nimellä (osa nimestä riittää, oikea vuosi ensin) tai tunnisteella.
# Toinen tarjoaja (OMDb) palauttaa saman elokuvan vain IMDb-tunnisteella: ydin ei saa näyttää sitä kahdesti.
REMOTE = {
    "Movie": [
        {"Name": "Revontulten yö", "ProductionYear": 2024, "ProviderIds": {"Tmdb": "700001", "Imdb": "tt7000001"},
         "Overview": "Oikea revontulielokuva.", "ImageUrl": "https://image.tmdb.org/t/p/original/rev1.jpg"},
        {"Name": "Revontulten yö", "ProductionYear": 1987, "ProviderIds": {"Tmdb": "700002", "Imdb": "tt7000002"},
         "Overview": "Vanha kauhuelokuva samalla nimellä.", "ImageUrl": "https://image.tmdb.org/t/p/original/rev2.jpg"},
        {"Name": "Vanha elokuva", "ProductionYear": 1999, "ProviderIds": {"Tmdb": "700003", "Imdb": "tt7000003"},
         "Overview": "Oikea vanha elokuva.", "ImageUrl": None},
        {"Name": "Aikuisten elokuva", "ProductionYear": 2010, "ProviderIds": {"Tmdb": "700004"}, "Overview": "K-18."},
    ],
    "Series": [
        {"Name": "Tunturin tarinat", "ProductionYear": 2025, "ProviderIds": {"Tmdb": "800001", "Tvdb": "900001"},
         "Overview": "Oikea sarja.", "ImageUrl": "https://image.tmdb.org/t/p/original/tun1.jpg"},
        {"Name": "Tunturin tarinat", "ProductionYear": 1979, "ProviderIds": {"Tmdb": "800002"}, "Overview": "Vanha sarja."},
    ],
}


def remote_search(kind, info):
    ids = {k: v for k, v in (info.get("ProviderIds") or {}).items() if v}
    rows = REMOTE.get(kind, [])
    if ids:
        out = [r for r in rows if any(r["ProviderIds"].get(k) == v for k, v in ids.items())]
    else:
        name = (info.get("Name") or "").lower()
        out = [r for r in rows if name and name in r["Name"].lower()]
        year = info.get("Year")
        out.sort(key=lambda r: (r.get("ProductionYear") != year, -(r.get("ProductionYear") or 0)))
    res = [{**r, "SearchProviderName": "TheMovieDb"} for r in out]
    # Toinen tarjoaja: sama elokuva IMDb-tunnisteella.
    res += [{"Name": r["Name"], "ProductionYear": r.get("ProductionYear"), "ProviderIds": {"Imdb": r["ProviderIds"]["Imdb"]},
             "SearchProviderName": "The Open Movie Database"} for r in out if r["ProviderIds"].get("Imdb")]
    return res


# ---------------------------------------------------------------- suora TV
#
# Kanavat näkyvät, kun niiden viritin on asetuksissa (ytimen DEPLEX_LIVETV_TUNERS):
# m3u-viritin = Ylen nettilähetykset (läpivienti, /_yle/ jäljittelee Akamaita),
# hdhomerun = antennikanavat (Jellyfin avaa ja muuntaa).

YLE_BASE = f"http://127.0.0.1:{PORT}/_yle/hls/live"
CHANNELS = [
    ("tv1", "Yle TV1", "1", "m3u", f"{YLE_BASE}/622365/yletv1fin/playlist.m3u8"),
    ("tv2", "Yle TV2", "2", "m3u", f"{YLE_BASE}/622366/yletv2fin/playlist.m3u8"),
    ("mtv3", "MTV3", "3", "hdhomerun", f"http://localhost:{PORT}/_vbox/3.ts"),
    ("nelonen", "Nelonen", "4", "hdhomerun", f"http://localhost:{PORT}/_vbox/4.ts"),
    ("teema", "Yle Teema & Fem", "5", "m3u", f"{YLE_BASE}/622367/yletvteemafemfin/playlist.m3u8"),
    # Varakanavat (ytimen DEPLEX_LIVETV_FALLBACK 1=901, 2=902): samat kanavat antennista.
    # TV1:n varalla on sama opas kuin TV1:llä (sama tvg-id), TV2:n varalla ei opasta.
    ("tv1-vara", "Yle TV1 HD (vara)", "901", "hdhomerun", f"http://localhost:{PORT}/_vbox/901.ts"),
    ("tv2-vara", "Yle TV2 HD (vara)", "902", "hdhomerun", f"http://localhost:{PORT}/_vbox/902.ts"),
    # beta.64: tekstitetty rinnakkaiskanava (ytimen DEPLEX_LIVETV_TEKSTITYS 3=913): MTV3 deplex-tekstin kautta.
    ("mtv3-teksti", "MTV3 (tekstitys)", "913", "hdhomerun", f"http://localhost:{PORT}/_teksti/k/MTV3%20HD"),
    # beta.24: muut kanavat (numerot 100–). Läpivienti kuten Ylellä, mutta ääni samoissa
    # MPEG-TS-paloissa ja `=` polussa (ORF III:n tapaan). Logo (Jellyfin: tvg-logo).
    ("uutiset", "Testiuutiset", "130", "m3u", f"http://127.0.0.1:{PORT}/_muu/uutiset/index.m3u8"),
]
LOGOT = {"uutiset"}
CHANNEL_BY_ID = {gid("ch:" + k): {"Id": gid("ch:" + k), "Key": k, "Name": n, "Number": num, "Tuner": tt, "Path": path,
                                   "Logo": k in LOGOT} for k, n, num, tt, path in CHANNELS}

# Ohjelmakierto kanavittain: (nimi, minuutit, lisäkentät). Kuten telkku.comin XMLTV:ssä,
# ikärajoja on vain muutamalla.
CYCLES = {
    "tv1": [("Yle Uutiset", 15, {"IsNews": True}), ("Puoli seitsemän", 45, {"IsSeries": True}),
            ("Tuntematon sotilas", 120, {"IsMovie": True, "OfficialRating": "K-12", "ProductionYear": 1955}),
            ("Ajankohtainen kakkonen", 60, {}), ("Urheiluruutu", 30, {"IsSports": True})],
    "tv2": [("Pikku Kakkonen", 30, {"IsKids": True, "IsSeries": True, "OfficialRating": "S"}), ("Kummeli", 30, {"IsSeries": True}),
            ("Jääkiekko: Kärpät–Ässät", 150, {"IsSports": True, "IsLive": True}), ("Strada", 30, {})],
    "mtv3": [("Kymmenen uutiset", 30, {"IsNews": True}), ("Salatut elämät", 30, {"IsSeries": True}),
             ("Elokuva: Kesäyö", 105, {"IsMovie": True, "OfficialRating": "K-16"}), ("Huomenta Suomi", 45, {})],
    "nelonen": [("Ensitreffit alttarilla", 60, {"IsSeries": True}), ("Nelosen uutiset", 15, {"IsNews": True}),
                ("Big Brother", 45, {"IsSeries": True})],
    "teema": [("Dokumenttiprojekti", 60, {}), ("Oopperailta", 150, {}), ("Yle Nyheter", 15, {"IsNews": True, "IsSeries": True})],
}
CYCLES["tv1-vara"] = CYCLES["tv1"]
CYCLES["uutiset"] = [("Uutiset", 30, {"IsNews": True}), ("Talousuutiset", 15, {"IsNews": True}), ("Sää", 15, {})]

PROGRAMS = {}


def iso7(ts):
    return time.strftime("%Y-%m-%dT%H:%M:%S", time.gmtime(ts)) + ".0000000Z"


def parse_iso(s):
    from datetime import datetime
    return datetime.fromisoformat(s.replace("Z", "+00:00")).timestamp()


def build_programs():
    start = (int(time.time()) // 3600) * 3600 - 2 * 86400
    end = start + 11 * 86400
    for key, *_ in CHANNELS:
        if key not in CYCLES:
            continue
        cid = gid("ch:" + key)
        t, i, counts = start, 0, {}
        while t < end:
            name, minutes, extra = CYCLES[key][i % len(CYCLES[key])]
            i += 1
            pid = gid(f"prog:{key}:{t}")
            p = {"Id": pid, "Name": name, "Type": "Program", "ChannelId": cid, "Start": t, "End": t + minutes * 60,
                 "Overview": f"{name} — testiohjelma kanavalla {CHANNEL_BY_ID[cid]['Name']}.", **extra}
            if extra.get("IsSeries"):
                counts[name] = counts.get(name, 0) + 1
                p.update(ParentIndexNumber=1, IndexNumber=counts[name], EpisodeTitle=f"Osa {counts[name]}")
            PROGRAMS[pid] = p
            t += minutes * 60


build_programs()


def tuner_types():
    return {h.get("Type") for h in S["livetv"]["TunerHosts"] if not str(h.get("Url", "")).startswith("http://127.0.0.1:8080/")}


def live_channels():
    types = tuner_types()
    hidden = {"901", "902"} if S["backups_unread"] else set()
    urls = {h.get("Url") for h in S["livetv"]["TunerHosts"]}
    return [c for c in CHANNEL_BY_ID.values()
            if (c.get("HostUrl") in urls if c.get("HostUrl") else c["Tuner"] in types) and c["Number"] not in hidden]


# 1.11.0: ytimen tallennusviritin (http-osoitteinen M3U). Kuten Jellyfin: lista luetaan oppaan päivityksessä,
# ohjelmat samasta guide.xml:stä (testi-epg) tvg-id:n mukaan.
def xmltv_aika(t):
    from datetime import datetime
    return datetime.strptime(t.strip(), "%Y%m%d%H%M%S %z").timestamp()


def lue_http_virittimet():
    for h in list(S["livetv"]["TunerHosts"]):
        url = str(h.get("Url", ""))
        if h.get("Type") != "m3u" or not url.startswith("http"):
            continue
        try:
            import urllib.request
            with urllib.request.urlopen(url, timeout=5) as r:
                m3u = r.read().decode()
        except Exception as e:  # noqa: BLE001
            S.setdefault("http_viritin_virheet", []).append(str(e))
            continue
        S["http_viritin_luettu"] = S.get("http_viritin_luettu", 0) + 1
        for cid in [k for k, c in CHANNEL_BY_ID.items() if c.get("HostUrl") == url]:
            del CHANNEL_BY_ID[cid]
            for pid in [pid for pid, x in PROGRAMS.items() if x["ChannelId"] == cid]:
                del PROGRAMS[pid]
        rivit = [r for r in m3u.splitlines() if r.strip()]
        kanavat = []
        for i, r in enumerate(rivit):
            if r.startswith("#EXTINF") and i + 1 < len(rivit):
                attr = dict(re.findall(r'([\w-]+)="([^"]*)"', r))
                nimi = r.rsplit(",", 1)[-1].strip()
                key = "oma-tallennus:" + attr.get("tvg-chno", "")
                cid = gid("ch:" + key)
                CHANNEL_BY_ID[cid] = {"Id": cid, "Key": key, "Name": nimi, "Number": attr.get("tvg-chno"), "Tuner": "m3u",
                                      "Path": rivit[i + 1].strip(), "Logo": False, "HostUrl": url, "TvgId": attr.get("tvg-id")}
                kanavat.append(cid)
        try:
            import urllib.request
            with urllib.request.urlopen("http://127.0.0.1:9800/guide.xml", timeout=5) as r:
                xml = r.read().decode()
        except Exception:  # noqa: BLE001
            xml = ""
        for m in re.finditer(r'<programme start="([^"]+)" stop="([^"]+)" channel="([^"]+)">(.*?)</programme>', xml, re.S):
            alku, loppu, avain, sis = xmltv_aika(m.group(1)), xmltv_aika(m.group(2)), m.group(3), m.group(4)
            t = re.search(r"<title[^>]*>(.*?)</title>", sis, re.S)
            for cid in kanavat:
                if CHANNEL_BY_ID[cid].get("TvgId") == avain:
                    pid = gid(f"prog:{cid}:{alku}")
                    PROGRAMS[pid] = {"Id": pid, "Name": t.group(1) if t else "?", "Type": "Program", "ChannelId": cid,
                                     "Start": int(alku), "End": int(loppu), "Overview": None}


def lt_access(user):
    return user["Policy"].get("EnableLiveTvAccess", True) is not False


def lt_manage(user):
    return user["Policy"].get("EnableLiveTvManagement", True) is not False


def lt_visible(user, obj, unrated_type):
    """Ikärajat kuten Jellyfinissä: luokittelematon piiloon, jos sen tyyppi on estolistalla."""
    pol = user["Policy"]
    sc = score_of(obj)
    if sc is None:
        return unrated_type not in (pol.get("BlockUnratedItems") or [])
    maxr = pol.get("MaxParentalRating")
    return maxr is None or sc <= maxr


def channel_dto(c):
    tags = {"Primary": "logo" + c["Id"][:6]} if c.get("Logo") else {}
    return {"Id": c["Id"], "Name": c["Name"], "ChannelNumber": c["Number"], "Number": c["Number"], "Type": "TvChannel",
            "ChannelType": "TV", "ImageTags": tags, "ServerId": "testipalvelin", "MediaType": "Video", "IsFolder": False}


def timer_of(pid):
    return next((t for t in S["timers"].values() if t["ProgramId"] == pid), None)


def program_dto(p):
    out = {k: v for k, v in p.items() if k not in ("Start", "End")}
    out["StartDate"] = iso7(p["Start"])
    out["EndDate"] = iso7(p["End"])
    out["ChannelName"] = CHANNEL_BY_ID[p["ChannelId"]]["Name"]
    out["ServerId"] = "testipalvelin"
    t = timer_of(p["Id"])
    out["TimerId"] = t["Id"] if t else None
    out["SeriesTimerId"] = t.get("SeriesTimerId") if t else None
    return out


def make_timer(p, body, series_id=None):
    now = time.time()
    tid = secrets.token_hex(16)
    t = {"Id": tid, "ProgramId": p["Id"], "ChannelId": p["ChannelId"], "ChannelName": CHANNEL_BY_ID[p["ChannelId"]]["Name"],
         "Name": p["Name"], "StartDate": iso7(p["Start"]), "EndDate": iso7(p["End"]),
         "Status": "InProgress" if p["Start"] <= now < p["End"] else "New", "SeriesTimerId": series_id,
         "PrePaddingSeconds": body.get("PrePaddingSeconds"), "PostPaddingSeconds": body.get("PostPaddingSeconds")}
    S["timers"][tid] = t
    t["ProgramInfo"] = program_dto(p)
    return t


def add_recording(name, rating=None, kind="Video", in_progress=False, channel="tv1", path=None, series=None):
    rid = gid(f"rec:{name}:{time.time()}")
    cid = gid("ch:" + channel)
    add_item(Id=rid, Name=name, Type=kind, Recording=True, Library=None, OfficialRating=rating, RunTimeTicks=20 * TICKS,
             Container="webm", Media="webm", Overview=f"Tallenne: {name}.", ChannelId=cid, ChannelName=CHANNEL_BY_ID[cid]["Name"],
             StartDate=iso7(time.time() - 3600), DateCreated=iso7(time.time() - 3600),
             Status="InProgress" if in_progress else "Completed", NoImage=True)
    if path:
        # beta.46: tallenteen polku Jellyfinin kontissa (mainoskatkojen avain = suhteellinen polku + koko).
        ITEMS[rid]["Path"] = path
    if series:
        # beta.67: sarjatallenne. Sarja on oma kohteensa, jonka kansio jää levylle jaksojen poiston jälkeen.
        sid = gid("recsarja:" + series)
        S.setdefault("tallennesarjat", {})[sid] = {"Id": sid, "Type": "Series", "Name": series,
                                                   "Path": (path or f"/tallenteet/Series/{series}/x").rsplit("/", 2)[0]}
        ITEMS[rid]["SeriesId"] = sid
    return rid


# Ylen nettilähetyksen jäljitelmä: master + erilliset ääniraidat ja tekstitys,
# elävä 8 palan ikkuna, joka kiertää 30 palan testilähetystä (2 s/pala).
SEG, LOOP, WINDOW = 2, 30, 8
YLE_MASTER = """#EXTM3U
#EXT-X-VERSION:7
#EXT-X-INDEPENDENT-SEGMENTS
#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID="aud",LANGUAGE="fin",NAME="suomi",DEFAULT=YES,AUTOSELECT=YES,CHANNELS="2",URI="yletv_audio_fin.m3u8"
#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID="aud",LANGUAGE="swe",NAME="svenska",DEFAULT=NO,AUTOSELECT=YES,CHANNELS="2",URI="yletv_audio_swe.m3u8"
#EXT-X-MEDIA:TYPE=SUBTITLES,GROUP-ID="subs",LANGUAGE="fin",NAME="Käännöstekstitys",DEFAULT=NO,AUTOSELECT=YES,FORCED=NO,URI="yletv_sub_fin.m3u8"
#EXT-X-STREAM-INF:BANDWIDTH=260000,AVERAGE-BANDWIDTH=200000,CODECS="vp09.00.10.08,opus",RESOLUTION=320x180,FRAME-RATE=25.000,AUDIO="aud",SUBTITLES="subs"
yletv_video180p.m3u8
#EXT-X-STREAM-INF:BANDWIDTH=420000,AVERAGE-BANDWIDTH=380000,CODECS="vp09.00.10.08,opus",RESOLUTION=320x180,FRAME-RATE=25.000,AUDIO="aud",SUBTITLES="subs"
{base}yletv_video360p.m3u8
"""
YLE_TRACKS = {"yletv_video180p": "video", "yletv_video360p": "video", "yletv_audio_fin": "aani_fin", "yletv_audio_swe": "aani_swe"}


def yle_media_playlist(name, ext, init):
    last = int(time.time() // SEG)
    first = last - WINDOW + 1
    out = ["#EXTM3U", "#EXT-X-VERSION:7", f"#EXT-X-TARGETDURATION:{SEG}", f"#EXT-X-MEDIA-SEQUENCE:{first}",
           f"#EXT-X-DISCONTINUITY-SEQUENCE:{first // LOOP}"]
    if init:
        out.append(f'#EXT-X-MAP:URI="{name}/init.mp4"')
    for s in range(first, last + 1):
        if s % LOOP == 0 and s != first:
            out.append("#EXT-X-DISCONTINUITY")
        out.append("#EXT-X-PROGRAM-DATE-TIME:" + time.strftime("%Y-%m-%dT%H:%M:%S", time.gmtime(s * SEG)) + ".000Z")
        out.append(f"#EXTINF:{SEG}.000,")
        out.append(f"{name}/Seg_{s // 1000}/{name}_{s}.{ext}")
    return "\n".join(out) + "\n"


def parse_auth(header):
    if not header or not header.startswith("MediaBrowser "):
        return {}
    return dict(re.findall(r'(\w+)="([^"]*)"', header))


def score_of(item):
    r = item.get("OfficialRating")
    return SCORES.get(r) if r else None


# Jellyfinin luokittelemattomien estoluokat (BaseItem.GetBlockUnratedType).
UNRATED_CLASS = {"Season": "Series", "Episode": "Series", "Audio": "Music", "MusicAlbum": "Music", "MusicArtist": "Music",
                 "Video": "Other"}


def visible(user, item):
    pol = user["Policy"]
    if item.get("Recording"):
        # Tallenteet: suoran TV:n oikeus ja ikärajat, ei kirjastorajausta.
        if not lt_access(user):
            return False
    else:
        lib = S["folders"].get(item["Library"])
        if lib is None:
            return False
        if not pol.get("EnableAllFolders", True) and lib["ItemId"] not in (pol.get("EnabledFolders") or []):
            return False
    sc = score_of(item)
    maxr = pol.get("MaxParentalRating")
    blocked = item["Type"] in (pol.get("BlockUnratedItems") or []) or UNRATED_CLASS.get(item["Type"]) in (pol.get("BlockUnratedItems") or [])
    if maxr is not None:
        if sc is None:
            if blocked:
                return False
        elif sc > maxr:
            return False
    elif sc is None and blocked:
        return False
    return True


def udata(uid, iid):
    d = S["userdata"].setdefault(uid, {}).setdefault(iid, {"Played": False, "PlaybackPositionTicks": 0, "PlayCount": 0,
                                                            "IsFavorite": False, "Key": iid, "ItemId": iid})
    item = ITEMS.get(iid, {})
    rt = item.get("RunTimeTicks")
    d["PlayedPercentage"] = (100.0 * d["PlaybackPositionTicks"] / rt) if rt and d["PlaybackPositionTicks"] else None
    return d


INTERNAL = ("Library", "Media", "NoImage", "Cover", "Backdrop", "Recording")


def dto(item, uid=None):
    out = {k: v for k, v in item.items() if k not in INTERNAL}
    out["ServerId"] = "testipalvelin"
    out.setdefault("IsFolder", False)
    out.setdefault("MediaType", {"Movie": "Video", "Episode": "Video"}.get(item["Type"], "Unknown"))
    if item.get("NoImage"):
        out["ImageTags"] = {}
        out["ImageBlurHashes"] = {}
    else:
        out["ImageTags"] = {"Primary": "p" + item["Id"][:6]}
        out["ImageBlurHashes"] = {"Primary": {"p" + item["Id"][:6]: "LEHV6nWB2yk8pyo0adR*.7kCMdnj"}}
    out["BackdropImageTags"] = ["b" + item["Id"][:6]] if item["Type"] in ("Movie", "Series") or item.get("Backdrop") else []
    album = ITEMS.get(item.get("AlbumId") or "")
    if album and not album.get("NoImage"):
        out["AlbumPrimaryImageTag"] = "p" + album["Id"][:6]
    if item.get("SeriesId"):
        out["SeriesPrimaryImageTag"] = "p" + item["SeriesId"][:6]
        out["ParentBackdropItemId"] = item["SeriesId"]
        out["ParentBackdropImageTags"] = ["b" + item["SeriesId"][:6]]
    if uid:
        out["UserData"] = udata(uid, item["Id"])
        if item["Type"] == "Series":
            # Kuten Jellyfin: sarjan katselutiedot jaksoista (1.3: seuratut sarjat).
            eps = [i for i in ITEMS.values() if i.get("SeriesId") == item["Id"] and i["Type"] == "Episode"]
            katsomatta = sum(1 for e in eps if not udata(uid, e["Id"])["Played"])
            ud = out["UserData"] = dict(out["UserData"])
            ud["UnplayedItemCount"] = katsomatta
            out["RecursiveItemCount"] = len(eps)
            if eps:
                ud["PlayedPercentage"] = 100.0 * (len(eps) - katsomatta) / len(eps)
                ud["Played"] = katsomatta == 0
    return out


def media_path(item):
    return item.get("Path") or f"/media/elokuvat/{item['Name']}.mkv"


def upload_streams(item, token, base):
    """beta.39: median viereiset (sidecar) ja ytimen lataamat ulkoiset tekstitykset. Jälkimmäiset näkyvät viiveen jälkeen
    (Jellyfin ajaa kohteen päivityksen itse) ja niiden polku on metatietokansiossa, ei median vieressä."""
    iid = item["Id"]
    out = []
    mdir = media_path(item).rsplit("/", 1)[0]
    for name in S["sidecars"].get(iid, []):
        out.append({"Index": base + len(out), "Type": "Subtitle", "Codec": "subrip", "Language": "eng", "IsExternal": True,
                    "Path": f"{mdir}/{name}", "DisplayTitle": "English - SUBRIP - Ulkoinen", "IsTextSubtitleStream": True,
                    "DeliveryMethod": "External",
                    "DeliveryUrl": f"/Videos/{dashed(iid)}/{iid}/Subtitles/{base + len(out)}/0/Stream.vtt?api_key={token}"})
    now = time.time()
    for up in S["uploads"].get(iid, []):
        if now < up["at"] + S["upload_delay"]:
            continue
        n = base + len(out)
        out.append({"Index": n, "Type": "Subtitle", "Codec": "subrip", "Language": up["lang"], "IsExternal": True, "IsForced": False,
                    "Path": f"/config/metadata/library/{iid[:2]}/{iid}/{up['name']}", "DisplayTitle": f"{up['lang']} - SUBRIP - Ulkoinen",
                    "IsTextSubtitleStream": True, "DeliveryMethod": "External",
                    "DeliveryUrl": f"/Videos/{dashed(iid)}/{iid}/Subtitles/{n}/0/Stream.vtt?api_key={token}"})
    return out


def upload_name(item, lang, hi):
    iid = item["Id"]
    stem = media_path(item).rsplit("/", 1)[-1].rsplit(".", 1)[0]
    base = f"{stem}.{lang}" + (".sdh" if hi else "")
    names = {u["name"] for u in S["uploads"].get(iid, [])}
    name, n = f"{base}.srt", 0
    while name in names:
        name = f"{base}.{n}.srt"
        n += 1
    return name


FILE_SIZE = 200_000


def video_bytes(iid, start, end):
    """Tekoaineisto tiedoston tavuille: sama kaava on testeissä (oshash_of)."""
    seed = int(iid[:4], 16)
    return bytes(((i * 131 + seed) & 0xFF) for i in range(start, end + 1))


def media_source(item, token, profile=None, req=None):
    iid = item["Id"]
    streams = []
    if item["Type"] == "Audio":
        flac = item["Media"] == "flac"
        streams = [{"Index": 0, "Type": "Audio", "Codec": item["Media"], "Channels": 2, "SampleRate": 44100,
                    "BitRate": 900_000 if flac else 96_000, "DisplayTitle": ("FLAC" if flac else "MP3") + " - Stereo",
                    "IsDefault": True}]
        return {"Id": iid, "Container": item["Container"], "RunTimeTicks": item["RunTimeTicks"], "ETag": "etag" + iid[:6],
                "MediaStreams": streams, "DefaultAudioStreamIndex": 0, "SupportsDirectPlay": False,
                "SupportsDirectStream": False, "SupportsTranscoding": True, "Size": 104487 if flac else 144891}
    if item.get("Media") == "webm":
        streams = [
            {"Index": 0, "Type": "Video", "Codec": "vp9", "Width": 640, "Height": 360, "DisplayTitle": "360p VP9"},
            {"Index": 1, "Type": "Audio", "Codec": "opus", "Language": "fin", "DisplayTitle": "Suomi - Opus", "IsDefault": True, "Channels": 2},
            {"Index": 2, "Type": "Audio", "Codec": "opus", "Language": "eng", "DisplayTitle": "Englanti - Opus", "IsDefault": False, "Channels": 2},
            {"Index": 3, "Type": "Subtitle", "Codec": "subrip", "Language": "fin", "DisplayTitle": "Suomi", "IsTextSubtitleStream": True,
             "DeliveryMethod": "External", "DeliveryUrl": f"/Videos/{dashed(iid)}/{iid}/Subtitles/3/0/Stream.vtt?api_key={token}"},
            {"Index": 4, "Type": "Subtitle", "Codec": "pgssub", "Language": "eng", "DisplayTitle": "English (PGS)", "IsTextSubtitleStream": False,
             "DeliveryMethod": "Encode"},
        ]
    else:
        streams = [
            {"Index": 0, "Type": "Video", "Codec": "mpeg4" if item.get("Media") == "avi" else "h264", "Width": 640, "Height": 360},
            {"Index": 1, "Type": "Audio", "Codec": "mp3" if item.get("Media") == "avi" else "ac3", "Language": "fin", "IsDefault": True, "Channels": 2},
        ]
        if iid in S["microdvd_items"]:
            # Kuten Itse ilkimys: ulkoinen MicroDVD, jonka Jellyfin lupaa WebVTT:nä mutta ei osaa muuntaa.
            streams[0]["RealFrameRate"] = 25.0
            streams.append({"Index": 2, "Type": "Subtitle", "Codec": "microdvd", "Language": "fin", "IsExternal": True,
                            "DisplayTitle": "Finnish - MICRODVD - Ulkoinen", "IsTextSubtitleStream": True, "DeliveryMethod": "External",
                            "DeliveryUrl": f"/Videos/{dashed(iid)}/{iid}/Subtitles/2/0/Stream.vtt?api_key={token}"})
    if item.get("AudioOverride"):
        # beta.43.3: testin omat ääniraidat (kuvailutulkkaus, kommenttiraita), indeksit 1…; tekstitykset pois.
        streams = [streams[0]] + [dict(a, Index=i + 1, Type="Audio") for i, a in enumerate(item["AudioOverride"])]
    attachments = []
    if iid in S["ass_items"]:
        # 0.17.0: kuten palautteen 4K-anime: ASS-raidat ja MKV:n fonttiliite. Ulkoisena (Stream.ass), jos laiteprofiili
        # hyväksyy ASS:n; muuten Jellyfin polttaa (PlaybackInfo muuttaa Encode-tavaksi).
        n = len(streams)
        for k, (title, forced, default) in enumerate((("Signs", True, False), ("Full Subtitle", False, True))):
            streams.append({"Index": n + k, "Type": "Subtitle", "Codec": "ass", "Language": "eng", "Title": title,
                            "DisplayTitle": f"{title} - English - {'Forced' if forced else 'Default'} - ASS", "IsForced": forced,
                            "IsDefault": default, "IsExternal": False, "IsHearingImpaired": False, "IsTextSubtitleStream": True,
                            "DeliveryMethod": "External",
                            "DeliveryUrl": f"/Videos/{dashed(iid)}/{iid}/Subtitles/{n + k}/0/Stream.ass?api_key={token}"})
        attachments = [{"Index": n + 2, "Codec": "ttf", "FileName": "Testifontti.woff2", "MimeType": "font/woff2",
                        "DeliveryUrl": f"/Videos/{dashed(iid)}/{iid}/Attachments/{n + 2}"},
                       {"Index": n + 3, "Codec": "txt", "FileName": "lueminut.txt", "MimeType": "text/plain",
                        "DeliveryUrl": f"/Videos/{dashed(iid)}/{iid}/Attachments/{n + 3}"}]
    if iid in S["eac3_items"]:
        # beta.69: kuten Siilo K3: HEVC-kuva ja yksi E-AC-3 5.1 -raita ilman oletuslippua; tekstitykset ennallaan.
        streams = [dict(streams[0], Codec="hevc", Profile="Main 10"),
                   {"Index": 1, "Type": "Audio", "Codec": "eac3", "Language": "eng", "IsDefault": False, "Channels": 6,
                    "DisplayTitle": "English - Dolby Digital+ - 5.1"}] + [s for s in streams if s["Type"] == "Subtitle"]
    return {"Id": iid, "Container": item.get("Container"), "RunTimeTicks": item.get("RunTimeTicks"), "ETag": "etag" + iid[:6],
            "Path": media_path(item),
            "MediaStreams": streams + upload_streams(item, token, len(streams)), "MediaAttachments": attachments,
            "DefaultAudioStreamIndex": next((a["Index"] for a in streams if a["Type"] == "Audio" and a.get("IsDefault")), 1), "DefaultSubtitleStreamIndex": -1,
            "SupportsDirectPlay": False, "SupportsDirectStream": False, "SupportsTranscoding": True, "Size": FILE_SIZE}


class H(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    # 15.12.2026: ilman tätä otsakkeet ja runko lähtevät eri paketeissa ja Naglen algoritmi + viivästetty kuittaus
    # lisäävät joka toiseen vastaukseen ~40 ms (näkyi kuormitustestissä ytimen viiveenä, vaikka oli testipalvelimen).
    disable_nagle_algorithm = True

    def log_message(self, fmt, *args):
        pass

    def body_json(self):
        n = int(self.headers.get("Content-Length") or 0)
        raw = self.rfile.read(n) if n else b""
        if not raw:
            return None
        return json.loads(raw)

    def send(self, status=200, obj=None, ctype="application/json", raw=None, headers=None):
        body = raw if raw is not None else (json.dumps(obj).encode() if obj is not None else b"")
        self.send_response(status)
        if body or obj is not None:
            self.send_header("Content-Type", ctype)
        self.send_header("Content-Length", str(len(body)))
        for k, v in (headers or {}).items():
            self.send_header(k, v)
        # 15.12.2026: otsakkeet ja runko yhdellä kirjoituksella (ks. disable_nagle_algorithm).
        self._headers_buffer.append(b"\r\n")
        if self.command != "HEAD":
            self._headers_buffer.append(body)
        self.flush_headers()

    def who(self):
        a = parse_auth(self.headers.get("Authorization", ""))
        tok = a.get("Token")
        t = S["tokens"].get(tok) if tok else None
        user = S["users"].get(t["user_id"]) if t else None
        return a, tok, user

    def hash_read(self, iid):
        rng = self.headers.get("Range") or ""
        with LOCK:
            S["hash_reads"].append({"id": iid, "range": rng})
        mode = S["hash_mode"]
        if mode == "error":
            return self.send(500, {})
        size = FILE_SIZE
        if not rng.startswith("bytes=") or mode == "no_range":
            # Range sivuutettu: koko tiedosto tulossa. Ytimen pitää kieltäytyä eikä lukea sitä.
            return self.send(200, raw=video_bytes(iid, 0, size - 1), ctype="video/mp4", headers={"Accept-Ranges": "none"})
        start_s, _, end_s = rng[6:].partition("-")
        start = int(start_s or 0)
        end = min(int(end_s) if end_s else size - 1, size - 1)
        return self.send(206, raw=video_bytes(iid, start, end), ctype="video/mp4",
                         headers={"Content-Range": f"bytes {start}-{end}/{size}", "Accept-Ranges": "bytes"})

    def file(self, path, ctype, etag=None):
        size = os.path.getsize(path)
        rng = self.headers.get("Range")
        lisa = {"ETag": etag} if etag else {}
        with open(path, "rb") as f:
            if rng and rng.startswith("bytes="):
                start_s, _, end_s = rng[6:].partition("-")
                start = int(start_s or 0)
                end = int(end_s) if end_s else size - 1
                end = min(end, size - 1)
                f.seek(start)
                data = f.read(end - start + 1)
                return self.send(206, raw=data, ctype=ctype, headers={"Content-Range": f"bytes {start}-{end}/{size}", "Accept-Ranges": "bytes"})
            return self.send(200, raw=f.read(), ctype=ctype, headers={"Accept-Ranges": "bytes", **lisa})

    def yle(self, path):
        """Ylen nettilähetys (Akamai): ei tunnistautumista, CORS kaikille."""
        return self.yle_inner(path)

    def muu(self, path):
        """beta.24: muu kanava (esim. Al Jazeera, ORF III): ääni MPEG-TS-paloissa, `=` polussa."""
        with LOCK:
            S["muu_log"].append({"m": self.command, "p": path, "h": {k.lower(): v for k, v in self.headers.items()}})
            del S["muu_log"][:-300]
        m3u8 = "application/vnd.apple.mpegurl"
        if path == "/_muu/uutiset/index.m3u8":
            txt = ('#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=800000,CODECS="avc1.4d401f,mp4a.40.2",RESOLUTION=640x360\n'
                   "uutiset-video=800000.m3u8\n")
            return self.send(200, raw=txt.encode(), ctype=m3u8)
        if path == "/_muu/uutiset/uutiset-video=800000.m3u8":
            last = int(time.time() // SEG)
            out = ["#EXTM3U", "#EXT-X-VERSION:3", f"#EXT-X-TARGETDURATION:{SEG}", f"#EXT-X-MEDIA-SEQUENCE:{last - 5}"]
            for n in range(last - 5, last + 1):
                out += [f"#EXTINF:{SEG}.000,", f"uutiset-video=800000-{n}.ts"]
            return self.send(200, raw=("\n".join(out) + "\n").encode(), ctype=m3u8)
        if re.fullmatch(r"/_muu/uutiset/uutiset-video=800000-\d+\.ts", path):
            return self.send(200, raw=b"\x47" + b"\x00" * 187 * 1 + b"\x47" * 1880, ctype="video/mp2t")
        return self.send(404, {})

    def yle_inner(self, path):
        with LOCK:
            S["yle_log"].append({"m": self.command, "p": path, "q": urllib.parse.urlparse(self.path).query,
                                 "h": {k.lower(): v for k, v in self.headers.items()}})
            del S["yle_log"][:-300]
        cors = {"Access-Control-Allow-Origin": "*"}
        m = re.fullmatch(r"/_yle/hls/live/(\d+)/([a-z0-9]+)/(.+)", path)
        if not m:
            return self.send(404, {})
        num, chan, rest = m.groups()
        if S["yle_mode"] == "alas":
            return self.send(503, raw=b"", ctype="text/plain", headers=cors)
        if S["yle_mode"] == "hidas" and rest == "playlist.m3u8":
            time.sleep(6)
        base = f"{YLE_BASE}/{num}/{chan}/"
        m3u8 = "application/vnd.apple.mpegurl"
        if rest == "playlist.m3u8":
            return self.send(200, raw=YLE_MASTER.replace("{base}", base).encode(), ctype=m3u8, headers=cors)
        if rest == "ohjaa.m3u8":  # uudelleenohjaus lähiverkkoon: ydin ei saa seurata
            return self.send(302, raw=b"", ctype="text/plain", headers={"Location": f"http://localhost:{PORT}/_test/ohjauskohde"})
        if rest == "siirretty.m3u8":  # uudelleenohjaus saman palvelimen sisällä: seurataan
            return self.send(302, raw=b"", ctype="text/plain", headers={"Location": base + "yletv_video180p.m3u8"})
        if rest == "iso.m3u8":  # liian suuri soittolista
            return self.send(200, raw=b"#EXTM3U\n" + b"#" * (5 * 1024 * 1024), ctype=m3u8, headers=cors)
        mm = re.fullmatch(r"(yletv_(?:video180p|video360p|audio_fin|audio_swe))\.m3u8", rest)
        if mm:
            return self.send(200, raw=yle_media_playlist(mm.group(1), "m4s", True).encode(), ctype=m3u8, headers=cors)
        if rest == "yletv_sub_fin.m3u8":
            return self.send(200, raw=yle_media_playlist("yletv_sub_fin", "vtt", False).encode(), ctype=m3u8, headers=cors)
        mm = re.fullmatch(r"(yletv_[a-z0-9_]+)/(?:(init)\.mp4|Seg_\d+/[a-z0-9_]+_(\d+)\.m4s)", rest)
        if mm and mm.group(1) in YLE_TRACKS:
            name = "init.mp4" if mm.group(2) else f"seg_{int(mm.group(3)) % LOOP:03d}.m4s"
            return self.file(os.path.join(MEDIA, "suora", YLE_TRACKS[mm.group(1)], name), "video/mp4")
        mm = re.fullmatch(r"yletv_sub_fin/Seg_\d+/yletv_sub_fin_(\d+)\.vtt", rest)
        if mm:
            s = int(mm.group(1))
            vtt = (f"WEBVTT\nX-TIMESTAMP-MAP=MPEGTS:{(s % LOOP) * SEG * 90000},LOCAL:00:00:00.000\n\n"
                   f"00:00:00.200 --> 00:00:01.800\nKäännöstekstitys {s}\n")
            return self.send(200, raw=vtt.encode(), ctype="text/vtt", headers=cors)
        return self.send(404, {}, headers=cors)

    def channel_playback(self, a, tok, user, ch, lowq):
        """Kanavan PlaybackInfo kuten Jellyfin 12: ilman avausta pelkkä lähde, avattuna
        LiveStreamId ja antennikanavalle muunnososoite (Ylen HLS:lle Jellyfin ei tarjoa)."""
        ms_id = gid("ms:" + ch["Id"])
        with LOCK:
            S["playback_infos"].append({"id": ch["Id"], "body": None, "q": dict(lowq)})
            del S["playback_infos"][:-20]
        src = {"Id": ms_id, "Path": ch["Path"], "Protocol": "Http", "IsInfiniteStream": True, "RequiresOpening": True,
               "RequiresClosing": True, "SupportsDirectPlay": False, "SupportsDirectStream": True, "SupportsTranscoding": True,
               "Container": "hls" if ch["Tuner"] == "m3u" else "mpegts",
               "MediaStreams": [{"Index": 0, "Type": "Video", "Codec": "mpeg2video", "IsInterlaced": True, "Width": 720, "Height": 576},
                                {"Index": 1, "Type": "Audio", "Codec": "mp2", "Language": "fin", "Channels": 2}]}
        ps = secrets.token_hex(8)
        if S["teksti_rikki"] and ch["Number"] == "913" and lowq.get("autoopenlivestream") == "true":
            # beta.64: deplex-teksti ei vastaa → Jellyfin ei saa lähetystä auki.
            return self.send(500, {"error": "lähetys ei auennut"})
        if lowq.get("autoopenlivestream") == "true" and lowq.get("isplayback") == "true":
            ls = f"{secrets.token_hex(16)}_{secrets.token_hex(16)}"
            with LOCK:
                S["live_streams"][ls] = {"channel": ch["Id"], "user": user["Name"], "device": a.get("DeviceId")}
            src["LiveStreamId"] = ls
            if ch["Tuner"] == "hdhomerun":
                src["TranscodingUrl"] = (f"/videos/{dashed(ch['Id'])}/master.m3u8?DeviceId={a.get('DeviceId')}&MediaSourceId={ms_id}"
                                         f"&VideoCodec=h264&AudioCodec=aac&PlaySessionId={ps}&api_key={tok}&LiveStreamId={ls}"
                                         f"&SegmentContainer=ts&TranscodeReasons=ContainerNotSupported,VideoCodecNotSupported")
                src["TranscodingSubProtocol"] = "hls"
                src["TranscodingContainer"] = "ts"
        return self.send(200, {"MediaSources": [src], "PlaySessionId": ps})

    def vod_hls(self, rest, q):
        """Testi-HLS (master → main → fMP4-palat). Palauttaa False, jos polku ei ole sen."""
        qs = urllib.parse.urlencode(q)
        if rest == "master.m3u8":
            txt = f'#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=900000,CODECS="vp09.00.10.08,opus",RESOLUTION=640x360\nmain.m3u8?{qs}\n'
            self.send(200, raw=txt.encode(), ctype="application/vnd.apple.mpegurl")
            return True
        if rest == "main.m3u8":
            src = open(os.path.join(MEDIA, "hls", "main.m3u8")).read()
            src = src.replace('URI="init.mp4"', f'URI="hls1/main/-1.mp4?{qs}"')
            src = re.sub(r"seg(\d+)\.m4s", lambda mm: f"hls1/main/{mm.group(1)}.mp4?{qs}", src)
            self.send(200, raw=src.encode(), ctype="application/vnd.apple.mpegurl")
            return True
        mm = re.fullmatch(r"hls1/main/(-?\d+)\.mp4", rest)
        if mm:
            n = int(mm.group(1))
            fp = os.path.join(MEDIA, "hls", "init.mp4" if n == -1 else f"seg{n}.m4s")
            if not os.path.exists(fp):
                self.send(404, {})
            else:
                self.file(fp, "video/mp4")
            return True
        return False

    def livetv(self, p, q, lowq, body, a, tok, user, admin):
        """Suoran TV:n polut. Palauttaa False, jos polku ei kuulu tänne."""
        cmd = self.command

        def need(ok, why):
            if not ok:
                self.send(403, {"error": why})
            return ok

        if p == "/system/configuration/livetv":
            if not need(admin, "ei ylläpitäjä"):
                return True
            if cmd == "GET":
                return self.send(200, S["livetv"]) or True
            S["livetv"] = body
            return self.send(204) or True
        if p == "/livetv/tunerhosts":
            if not need(admin, "ei ylläpitäjä"):
                return True
            hosts = S["livetv"]["TunerHosts"]
            if cmd == "DELETE":
                S["livetv"]["TunerHosts"] = [h for h in hosts if h.get("Id") != q.get("id")]
                return self.send(204) or True
            info = dict(body or {})
            existing = next((h for h in hosts if info.get("Id") and h.get("Id") == info["Id"]), None)
            if existing:
                existing.clear()
                existing.update(info)
            else:
                info["Id"] = secrets.token_hex(16)
                hosts.append(info)
            return self.send(200, info) or True
        if p == "/livetv/listingproviders":
            if not need(admin, "ei ylläpitäjä"):
                return True
            provs = S["livetv"]["ListingProviders"]
            if cmd == "DELETE":
                S["livetv"]["ListingProviders"] = [x for x in provs if x.get("Id") != q.get("id")]
                return self.send(204) or True
            info = dict(body or {})
            existing = next((x for x in provs if info.get("Id") and x.get("Id") == info["Id"]), None)
            if existing:
                existing.clear()
                existing.update(info)
            else:
                info["Id"] = secrets.token_hex(16)
                provs.append(info)
            return self.send(200, info) or True
        m = re.fullmatch(r"/scheduledtasks/running/([\w-]+)", p)
        if m:
            if not need(admin, "ei ylläpitäjä"):
                return True
            task = next((t for t in S["tasks"] if t["Id"] == m.group(1)), None)
            key = task["Key"] if task else None
            if cmd == "DELETE":
                # beta.49: käynnissä olevan tehtävän pysäytys (Jellyfin: Cancelling → Idle, tulos Cancelled).
                S["task_stops"].append(key)
                if task:
                    task["State"] = "Idle"
                    task["LastExecutionResult"] = {"StartTimeUtc": "2026-11-08T07:00:00Z", "EndTimeUtc": "2026-11-08T07:05:00Z", "Status": "Cancelled"}
                return self.send(204) or True
            S["task_runs"].append(key)
            if key == "RefreshTrickplayImages" and task:
                task["State"] = "Running"
                task["CurrentProgressPercentage"] = 1.5
            if key == "RefreshGuide":
                S["backups_unread"] = False
                threading.Thread(target=lue_http_virittimet, daemon=True).start()
            return self.send(204) or True
        if p == "/livestreams/close" and cmd == "POST":
            ls = lowq.get("livestreamid")
            with LOCK:
                S["live_streams"].pop(ls, None)
                S["closed_streams"].append(ls)
            return self.send(204) or True

        if p == "/livetv/info":
            # beta.33: Asetukset → Suora TV ja tallenteet (palveluiden tila).
            return self.send(200, {"Services": [{"Name": "Emby", "Status": "Ok", "StatusMessage": None, "Version": "", "IsVisible": False}],
                                   "IsEnabled": True, "EnabledUsers": []}) or True
        if not p.startswith("/livetv/"):
            return False
        if not need(lt_access(user), "suora TV ei ole sallittu"):
            return True
        if p == "/livetv/channels":
            chans = [channel_dto(c) for c in live_channels() if lt_visible(user, c, "LiveTvChannel")]
            return self.send(200, {"Items": chans, "TotalRecordCount": len(chans)}) or True
        if p == "/livetv/programs":
            lo = parse_iso(q["minEndDate"]) if q.get("minEndDate") else None
            hi = parse_iso(q["maxStartDate"]) if q.get("maxStartDate") else None
            allowed = {c["Id"] for c in live_channels()}
            if q.get("channelIds"):
                allowed &= set(q["channelIds"].split(","))
            lst = [x for x in PROGRAMS.values() if x["ChannelId"] in allowed and (lo is None or x["End"] > lo)
                   and (hi is None or x["Start"] <= hi) and lt_visible(user, x, "LiveTvProgram")]
            # Luokat kuten Jellyfin (beta.15): isMovie / isSports.
            for flag, key in (("ismovie", "IsMovie"), ("issports", "IsSports")):
                if lowq.get(flag) == "true":
                    lst = [x for x in lst if x.get(key)]
            lst.sort(key=lambda x: (x["Start"], x["ChannelId"]))
            lst = lst[: int(q.get("limit", 1000))]
            return self.send(200, {"Items": [program_dto(x) for x in lst], "TotalRecordCount": len(lst)}) or True
        m = re.fullmatch(r"/livetv/programs/([0-9a-f]+)", p)
        if m:
            x = PROGRAMS.get(m.group(1))
            if not x or x["ChannelId"] not in {c["Id"] for c in live_channels()} or not lt_visible(user, x, "LiveTvProgram"):
                return self.send(404, {}) or True
            return self.send(200, program_dto(x)) or True
        if p == "/livetv/timers/defaults":
            x = PROGRAMS.get(q.get("programId", ""))
            if not x:
                return self.send(404, {}) or True
            lt = S["livetv"]
            return self.send(200, {"ProgramId": x["Id"], "ChannelId": x["ChannelId"], "Name": x["Name"],
                                   "StartDate": iso7(x["Start"]), "EndDate": iso7(x["End"]),
                                   "PrePaddingSeconds": lt.get("PrePaddingSeconds"), "PostPaddingSeconds": lt.get("PostPaddingSeconds"),
                                   "IsPrePaddingRequired": False, "IsPostPaddingRequired": False, "KeepUntil": "UntilDeleted",
                                   "Priority": 0, "RecordAnyTime": False, "RecordAnyChannel": False, "RecordNewOnly": False,
                                   "SkipEpisodesInLibrary": False, "KeepUpTo": 0, "Days": [], "DayPattern": None}) or True
        if p == "/livetv/timers":
            if cmd == "GET":
                lst = sorted(S["timers"].values(), key=lambda t: t["StartDate"])
                return self.send(200, {"Items": lst, "TotalRecordCount": len(lst)}) or True
            if not need(lt_manage(user), "ei tallennusten hallintaa"):
                return True
            x = PROGRAMS.get((body or {}).get("ProgramId", ""))
            if not x:
                return self.send(400, {"error": "tuntematon ohjelma"}) or True
            if not timer_of(x["Id"]):
                make_timer(x, body)
            return self.send(204) or True
        m = re.fullmatch(r"/livetv/timers/([0-9a-f]+)", p)
        if m and cmd == "DELETE":
            if not need(lt_manage(user), "ei tallennusten hallintaa"):
                return True
            if not S["timers"].pop(m.group(1), None):
                return self.send(404, {}) or True
            return self.send(204) or True
        if p == "/livetv/seriestimers":
            if cmd == "GET":
                lst = list(S["series_timers"].values())
                return self.send(200, {"Items": lst, "TotalRecordCount": len(lst)}) or True
            if not need(lt_manage(user), "ei tallennusten hallintaa"):
                return True
            x = PROGRAMS.get((body or {}).get("ProgramId", ""))
            if not x:
                return self.send(400, {"error": "tuntematon ohjelma"}) or True
            sid = secrets.token_hex(16)
            S["series_timers"][sid] = {"Id": sid, "Name": x["Name"], "ChannelId": x["ChannelId"],
                                       "ChannelName": CHANNEL_BY_ID[x["ChannelId"]]["Name"], "ProgramId": x["Id"],
                                       "RecordNewOnly": body.get("RecordNewOnly"), "RecordAnyChannel": body.get("RecordAnyChannel"),
                                       "RecordAnyTime": body.get("RecordAnyTime")}
            now = time.time()
            for y in sorted(PROGRAMS.values(), key=lambda y: y["Start"]):
                if y["ChannelId"] == x["ChannelId"] and y["Name"] == x["Name"] and y["End"] > now and not timer_of(y["Id"]):
                    make_timer(y, body, sid)
            return self.send(204) or True
        m = re.fullmatch(r"/livetv/seriestimers/([0-9a-f]+)", p)
        if m and cmd == "DELETE":
            if not need(lt_manage(user), "ei tallennusten hallintaa"):
                return True
            if not S["series_timers"].pop(m.group(1), None):
                return self.send(404, {}) or True
            for tid in [t["Id"] for t in S["timers"].values() if t.get("SeriesTimerId") == m.group(1)]:
                del S["timers"][tid]
            return self.send(204) or True
        if p == "/livetv/recordings":
            lst = [i for i in ITEMS.values() if i.get("Recording") and visible(user, i)]
            lst.sort(key=lambda i: i.get("DateCreated") or "", reverse=True)
            return self.send(200, {"Items": [dict(dto(i, user["Id"]), SeriesId=i.get("SeriesId")) for i in lst], "TotalRecordCount": len(lst)}) or True
        m = re.fullmatch(r"/livetv/recordings/([0-9a-f]+)", p)
        if m and cmd == "DELETE":
            if not need(lt_manage(user), "ei tallennusten hallintaa"):
                return True
            item = ITEMS.get(m.group(1))
            if not item or not item.get("Recording"):
                return self.send(404, {}) or True
            # Kuten Jellyfin: merkintä poistuu, tiedosto jää levylle. Ydin ei saa enää käyttää tätä (beta.65).
            S.setdefault("jaaneet_tiedostot", []).append(item.get("Path") or m.group(1))
            del ITEMS[m.group(1)]
            return self.send(204) or True
        return self.send(404, {"error": "testipalvelin ei tunne polkua", "path": p}) or True

    def handle_any(self):
        u = urllib.parse.urlparse(self.path)
        path = u.path
        q = dict(urllib.parse.parse_qsl(u.query))
        lowq = {k.lower(): v for k, v in q.items()}
        if not path.startswith("/_test"):
            with LOCK:
                k = f"{self.command} {re.sub(r'[0-9a-f]{32}', '{id}', path.lower())}"
                S.setdefault("kutsut", {})[k] = S.setdefault("kutsut", {}).get(k, 0) + 1
        if path == "/_test/kutsut":
            with LOCK:
                k = S.pop("kutsut", {})
            return self.send(200, k)
        # B15 (beta.43.6): hidastettu polku — tunniste tarkistetaan vasta viiveen jälkeen, jolloin profiilin vaihto ehtii
        # mitätöidä sen kesken pyynnön (toistaa kilpatilanteen joka kerta samalla tavalla).
        hid = S.get("hidas")
        if hid and path.lower() == hid["path"] and hid["kertaa"] > 0:
            with LOCK:
                hid["kertaa"] -= 1
            time.sleep(hid["s"])
        a, tok, user = self.who()
        body = self.body_json() if self.command in ("POST", "PUT") else None
        with LOCK:
            S["log"].append({"m": self.command, "p": path, "q": sorted(q.keys()), "user": user["Name"] if user else None,
                             "device": a.get("DeviceId")})
            if "api_key" in lowq or "apikey" in lowq:
                S["leaks"].append({"p": path, "m": self.command})
        if path.startswith("/_test/"):
            return self.test_api(path, body)
        if path == "/_julkaisut/releases.json":
            # 0.18.0: GitHubin julkaisun releases.json (päivitysten tarkistus).
            with LOCK:
                S["julkaisut_haut"] += 1
            if S["julkaisut_tila"] != 200 or S["julkaisut"] is None:
                return self.send(S["julkaisut_tila"] if S["julkaisut_tila"] != 200 else 404, {})
            return self.send(200, S["julkaisut"])
        if path.startswith("/_yle/"):
            return self.yle(path)
        if path.startswith("/_muu/"):
            return self.muu(path)
        if S["fail"]:
            return self.send(503, {"error": "huolto"})
        p = path.lower()

        # ---- julkiset
        if p == "/system/info/public":
            return self.send(200, {"Version": "12.2.0", "ServerName": "media", "Id": "testipalvelin",
                                   "StartupWizardCompleted": S["wizard_done"], "ProductName": "Jellyfin Server"})
        if p.startswith("/startup/"):
            if S["wizard_done"]:
                return self.send(401, {"error": "velho tehty"})
            if p == "/startup/configuration" and self.command == "POST":
                S["server_config"].update(body or {})
                return self.send(204)
            if p == "/startup/user" and self.command == "GET":
                return self.send(200, {"Name": "root", "Password": None})
            if p == "/startup/user" and self.command == "POST":
                uid = gid("admin:" + body["Name"])
                S["users"][uid] = {"Id": uid, "Name": body["Name"], "Password": body["Password"],
                                   "Policy": {"IsAdministrator": True, "AuthenticationProviderId": "Default", "PasswordResetProviderId": "Default"},
                                   "Configuration": {}}
                return self.send(204)
            if p == "/startup/remoteaccess":
                return self.send(204)
            if p == "/startup/complete":
                S["wizard_done"] = True
                return self.send(204)
        if p == "/users/authenticatebyname" and self.command == "POST":
            for uid, usr in S["users"].items():
                if usr["Name"] == body.get("Username") and usr["Password"] == body.get("Pw"):
                    dev = a.get("DeviceId") or "tuntematon"
                    for t, info in S["tokens"].items():
                        if info["user_id"] == uid and info["device_id"] == dev:
                            return self.send(200, {"AccessToken": t, "User": {"Id": uid, "Name": usr["Name"]}, "ServerId": "testipalvelin"})
                    t = secrets.token_hex(16)
                    S["tokens"][t] = {"user_id": uid, "device_id": dev}
                    return self.send(200, {"AccessToken": t, "User": {"Id": uid, "Name": usr["Name"]}, "ServerId": "testipalvelin"})
            return self.send(401, {"error": "väärä salasana"})
        if re.fullmatch(r"/items/[0-9a-f]+/images/\w+", p):
            kind = path.rsplit("/", 1)[1]
            item = ITEMS.get(p.split("/")[2], {})
            if kind == "Logo" or (kind == "Primary" and item.get("NoImage")):
                return self.send(404, {})
            f = (item.get("Cover") or "juliste.jpg") if kind == "Primary" else "tausta.jpg"
            return self.file(os.path.join(MEDIA, f), "image/jpeg")

        # ---- vaatii tunnisteen
        if not user:
            return self.send(401, {"error": "tunniste puuttuu"})
        admin = user["Policy"].get("IsAdministrator", False)

        def need_admin():
            if not admin:
                self.send(403, {"error": "ei ylläpitäjä"})
                return False
            return True

        # 0.35.0: lokitiedostot (ylläpidon Loki-sivu). Sisällössä on salaisuuksia, jotka ytimen pitää peittää.
        if p == "/system/logs" and self.command == "GET":
            if not need_admin():
                return
            return self.send(200, [
                {"Name": "log_20261214.log", "Size": 2048, "DateCreated": "2026-12-14T00:00:00Z", "DateModified": "2026-12-14T23:59:00Z"},
                {"Name": "log_20261215.log", "Size": 4096, "DateCreated": "2026-12-15T00:00:00Z", "DateModified": "2026-12-15T09:00:00Z"},
                {"Name": "FFmpeg.Transcode-2026-12-15_08-00-00_abc.log", "Size": 1024, "DateCreated": "2026-12-15T08:00:00Z", "DateModified": "2026-12-15T08:00:05Z"},
            ])
        if p == "/system/logs/log" and self.command == "GET":
            if not need_admin():
                return
            nimi = q.get("name", "")
            if nimi not in ("log_20261214.log", "log_20261215.log", "FFmpeg.Transcode-2026-12-15_08-00-00_abc.log"):
                return self.send(404, {})
            rivit = [f"[2026-12-15 08:00:{i % 60:02d}.000 +02:00] [INF] [1] Emby.Server: rivi {i} ({nimi})" for i in range(3500)]
            rivit += [
                "[2026-12-15 08:59:58.000 +02:00] [WRN] [12] MediaBrowser.Controller: hidas vastaus /Items?api_key=mocksalainen123&x=1",
                "[2026-12-15 08:59:59.000 +02:00] [ERR] [12] MediaBrowser.MediaEncoding: FFmpeg exited with code 1",
                "System.Exception: pino rivi 1",
                "   at Jotain.Metodi()",
            ]
            return self.send(200, raw=("\n".join(rivit) + "\n").encode(), ctype="text/plain")

        m = re.fullmatch(r"/videos/([0-9a-f]+)/trickplay/(\d+)/(\d+)\.jpg", p)
        if m and self.command == "GET":
            # beta.49: esikatselukuva-arkki (Jellyfin 12.4: tunniste vaaditaan; mediaSourceId valitsee version).
            iid, w, n = m.group(1), m.group(2), int(m.group(3))
            src = lowq.get("mediasourceid") or iid
            S["trickplay_reqs"].append({"id": iid, "w": w, "n": n, "mediaSourceId": lowq.get("mediasourceid"), "admin": admin})
            # Kuten Jellyfin 12.4 (GetItemById(mediaSourceId ?? itemId)): polun kohde jätetään huomiotta, kun versio on annettu.
            info = next((m2[src].get(w) for m2 in S["trickplay"].values() if src in m2), None)
            if not info:
                return self.send(404, {})
            per = info["TileWidth"] * info["TileHeight"]
            if n * per >= info["ThumbnailCount"] or n > 1:
                return self.send(404, {})
            # beta.49.2: ETag kuten Jellyfin; If-None-Match ei tuota 304:ää (pahin tapaus) → ydin vertaa itse.
            S["trickplay_ehdot"].append(self.headers.get("If-None-Match"))
            return self.file(os.path.join(MEDIA, f"trickplay_{n}.jpg"), "image/jpeg", etag=f'"tp-{src}-{w}-{n}"')
        m = re.fullmatch(r"/videos/([0-9a-f]+)/subtitles", p)
        if m and self.command == "POST":
            # beta.39: tekstityksen lataus (Jellyfin 12.3: SubtitleManagement-oikeus; ydin käyttää ylläpitäjän tunnusta).
            if not need_admin():
                return
            iid = m.group(1)
            item = ITEMS.get(iid)
            b = body or {}
            if S["upload_fail"]:
                return self.send(500, {"error": "testivirhe"})
            if not item or item["Type"] not in ("Movie", "Episode"):
                return self.send(404, {})
            if not all(k in b for k in ("Language", "Format", "IsForced", "IsHearingImpaired", "Data")):
                return self.send(400, {"error": "pakollinen kenttä puuttuu"})
            if b["Format"].lower() not in ("srt", "vtt", "ass", "ssa", "sub", "smi", "sami", "sup", "mks") or "/" in b["Language"]:
                return self.send(400, {"error": "muoto tai kieli ei kelpaa"})
            import base64
            data = base64.b64decode(b["Data"])
            name = upload_name(item, b["Language"].lower(), bool(b["IsHearingImpaired"]))
            S["uploads"].setdefault(iid, []).append({"name": name, "lang": b["Language"].lower(), "hi": bool(b["IsHearingImpaired"]),
                                                     "format": b["Format"].lower(), "data": data, "at": time.time()})
            return self.send(204)
        m = re.fullmatch(r"/videos/([0-9a-f]+)/subtitles/(\d+)", p)
        if m and self.command == "DELETE":
            if not need_admin():
                return
            iid, idx = m.group(1), int(m.group(2))
            item = ITEMS.get(iid)
            if not item:
                return self.send(404, {})
            ms = media_source(item, tok)
            st = next((x for x in ms["MediaStreams"] if x["Index"] == idx and x["Type"] == "Subtitle" and x.get("IsExternal")), None)
            if not st:
                return self.send(404, {})
            name = st["Path"].rsplit("/", 1)[-1]
            ups = S["uploads"].get(iid, [])
            if st["Path"].startswith("/config/metadata/"):
                ups.remove(next(u for u in ups if u["name"] == name))
            else:
                S["sidecars"].get(iid, []).remove(name)
            S["log"].append({"m": "DELETE", "p": f"/videos/{iid}/subtitles/{idx}", "name": name})
            return self.send(204)
        if self.livetv(p, q, lowq, body, a, tok, user, admin):
            return
        m = re.fullmatch(r"/items/([0-9a-f]+)(/playbackinfo)?", p)
        if m and m.group(1) in PEOPLE and self.command == "GET":
            # 1.2: henkilö (Jellyfinin Person-kohde), näkyy kaikille.
            return self.send(200, person_dto(PEOPLE[m.group(1)]))
        if m and m.group(1) in CHANNEL_BY_ID:
            ch = CHANNEL_BY_ID[m.group(1)]
            if not lt_access(user) or ch not in live_channels() or not lt_visible(user, ch, "LiveTvChannel"):
                return self.send(404, {})
            if m.group(2):
                return self.channel_playback(a, tok, user, ch, lowq)
            return self.send(200, channel_dto(ch))
        m = re.fullmatch(r"/videos/([0-9a-f]+)/(.*)", p)
        if m and m.group(1) in CHANNEL_BY_ID:
            if not lt_access(user):
                return self.send(403, {})
            rest = m.group(2)
            ls = next((v for k, v in q.items() if k.lower() == "livestreamid"), None)
            if rest.endswith(".m3u8") and ls not in S["live_streams"]:
                return self.send(404, {"error": "lähetys on suljettu"})
            if not self.vod_hls(rest, q):
                self.send(404, {})
            return

        if p == "/sessions/logout":
            S["tokens"].pop(tok, None)
            return self.send(204)
        if p == "/sessions" and self.command == "GET":
            if not need_admin():
                return
            if S["sessions_mode"] == "hidas":
                time.sleep(3)
            if S["sessions_mode"] == "virhe":
                return self.send(500, {"error": "testivirhe"})
            out = []
            for dev, np in list(S["now_playing"].items()):
                # 0.41.0: lähteen tekniset tiedot ja sovelluksen nimi (Live-näkymän toistotavat).
                sess = {"DeviceId": dev, "UserName": "testi", "Client": "Deplex",
                        "NowPlayingItem": {"Id": np["item"], "Name": "Testikohde", "MediaType": "Video", "Container": "mkv",
                                           "MediaStreams": [{"Type": "Video", "Index": 0, "Codec": "h264", "BitDepth": 10, "Width": 1920, "Height": 1080,
                                                             "VideoRangeType": "SDR"},
                                                            {"Type": "Audio", "Index": 1, "Codec": "flac", "Channels": 2}]},
                        "PlayState": {"PlayMethod": np["method"], "IsPaused": np["paused"], "PositionTicks": np["pos"]}}
                if np["method"] == "Transcode":
                    sess["TranscodingInfo"] = dict(S["transcode_info"])
                out.append(sess)
            if S["other_transcode"]:
                out.append({"DeviceId": "toisen-laite", "UserName": "toinen", "NowPlayingItem": {"Id": "f00d", "Name": "Toisen elokuva"},
                            "PlayState": {"PlayMethod": "Transcode"}, "TranscodingInfo": {"Framerate": 61.0}})
            out.append({"DeviceId": "joutilas", "UserName": "kolmas"})
            return self.send(200, out)
        if p == "/system/configuration":
            if not need_admin():
                return
            if self.command == "GET":
                return self.send(200, S["server_config"])
            S["server_config"] = body
            return self.send(204)
        if p == "/system/configuration/encoding":
            if not need_admin():
                return
            if self.command == "GET":
                return self.send(200, S["encoding"])
            S["encoding"] = body
            return self.send(204)
        if p == "/libraries/availableoptions" and (q.get("libraryContentType") or "").lower() == "tvshows":
            # Jellyfin 12.3 (tuotanto 28.10.2026): TMDb ei ole oletuksena sarjojen kuvissa
            # eikä kausien ja jaksojen tiedoissa, koska Jellyfin olettaa TVDB-liitännäisen.
            f = lambda *xs: [{"Name": n, "DefaultEnabled": d} for n, d in xs]
            return self.send(200, {"TypeOptions": [
                {"Type": "Series", "MetadataFetchers": f(("TheMovieDb", True), ("The Open Movie Database", False)),
                 "ImageFetchers": f(("TheMovieDb", False)), "DefaultImageOptions": [{"Type": "Primary", "Limit": 1}]},
                {"Type": "Season", "MetadataFetchers": f(("TheMovieDb", False)), "ImageFetchers": f(("TheMovieDb", False)),
                 "DefaultImageOptions": [{"Type": "Primary", "Limit": 1}]},
                {"Type": "Episode", "MetadataFetchers": f(("TheMovieDb", False), ("The Open Movie Database", False)),
                 "ImageFetchers": f(("TheMovieDb", False), ("The Open Movie Database", False), ("Embedded Image Extractor", False), ("Screen Grabber", True)),
                 "DefaultImageOptions": [{"Type": "Primary", "Limit": 1}]}]})
        if p == "/libraries/availableoptions":
            return self.send(200, {"TypeOptions": [{"Type": "Movie", "MetadataFetchers": [{"Name": "TheMovieDb", "DefaultEnabled": True}, {"Name": "OMDb", "DefaultEnabled": False}],
                                                     "ImageFetchers": [{"Name": "TheMovieDb", "DefaultEnabled": True}], "DefaultImageOptions": [{"Type": "Backdrop", "Limit": 1}]}]})
        if p == "/library/virtualfolders":
            if not need_admin():
                return
            if self.command == "GET":
                return self.send(200, list(S["folders"].values()))
            if self.command == "DELETE":
                name = next((n for n in S["folders"] if n.lower() == (q.get("name") or "").lower()), None)
                if not name:
                    return self.send(404, {})
                f = S["folders"].pop(name)
                stale = {"Name": f["Name"], "CollectionType": f["CollectionType"], "ItemId": f["ItemId"]}
                S["views_db"][f["ItemId"]] = stale
                S["views_mem"][f["ItemId"]] = stale
                refresh = (q.get("refreshLibrary") or "").lower() == "true"
                S["lib_ops"].append({"op": "poisto", "name": name, "refresh": refresh})
                if refresh:
                    validate_top_folders()  # RemoveVirtualFolder(refreshLibrary: true)
                    S["refreshes"] += 1
                    validate_top_folders()  # StartScanInBackground: koko skannaus
                return self.send(204)
            name = q["name"]
            S["lib_ops"].append({"op": "luonti", "name": name})
            opts = (body or {}).get("LibraryOptions", {})
            paths = [pi["Path"] for pi in opts.get("PathInfos", [])]
            S["folders"][name] = {"Name": name, "CollectionType": q.get("collectionType"), "ItemId": gid("lib:" + name),
                                  "Locations": paths, "LibraryOptions": opts, "RefreshStatus": "Idle"}
            return self.send(204)
        if p == "/library/virtualfolders/libraryoptions":
            if not need_admin():
                return
            f = next((f for f in S["folders"].values() if f["ItemId"] == (body or {}).get("Id")), None)
            if not f:
                return self.send(404, {})
            f["LibraryOptions"] = body["LibraryOptions"]
            S["lib_ops"].append({"op": "asetukset", "name": f["Name"]})
            return self.send(204)
        # 1.1: tunnistus. Haku ja Apply vaativat ylläpitäjän (kuten Jellyfinissä).
        m = re.fullmatch(r"/items/remotesearch/(movie|series)", p)
        if m and self.command == "POST":
            if not need_admin():
                return
            b = body or {}
            S.setdefault("tunnistus_haut", []).append(b)
            return self.send(200, remote_search(m.group(1).capitalize(), b.get("SearchInfo") or {}))
        m = re.fullmatch(r"/items/remotesearch/apply/([0-9a-f]+)", p)
        if m and self.command == "POST":
            if not need_admin():
                return
            b = body or {}
            ohjaus = S.get("tunnistus_ohjaus") or {}
            S.setdefault("tunnistus_apply", []).append({"id": m.group(1), "body": b, "q": q})
            if ohjaus.get("tila") == "virhe":
                return self.send(500, {"error": "testivirhe"})
            if ohjaus.get("viive"):
                time.sleep(float(ohjaus["viive"]))
            item = ITEMS.get(m.group(1))
            if not item:
                return self.send(404, {})
            ids = {k: v for k, v in (b.get("ProviderIds") or {}).items() if v}
            kind = item["Type"]
            if not ids:
                # Ei tunnisteita: Jellyfin tunnistaa nimestä ja vuodesta.
                hit = remote_search(kind, {"Name": b.get("Name"), "Year": b.get("ProductionYear")})
                ids = dict(hit[0]["ProviderIds"]) if hit else {}
            with LOCK:
                item["ProviderIds"] = ids
                hit = next((r for r in REMOTE.get(kind, []) if any(r["ProviderIds"].get(k) == v for k, v in ids.items())), None)
                if hit:
                    item.update(Name=hit["Name"], ProductionYear=hit.get("ProductionYear"), Overview=hit.get("Overview"))
                    item["ProviderIds"] = {**hit["ProviderIds"], **ids}
            return self.send(204)
        m = re.fullmatch(r"/items/([0-9a-f]+)/refresh", p)
        if m and self.command == "POST":
            if not need_admin():
                return
            S["item_refreshes"].append({"id": m.group(1), "q": q})
            # beta.22.1: kirjaston skannaus "löytää" odottavat kohteet (Radarr toi tiedoston, Jellyfin ei vielä tiedä).
            lib = next((f["Name"] for f in S["folders"].values() if f["ItemId"] == m.group(1)), None)
            for pend in [x for x in S["on_refresh"] if x["lib"] == lib]:
                ITEMS[pend["id"]].update(pend["fields"])
                S["on_refresh"].remove(pend)
            return self.send(204)
        if p == "/library/virtualfolders/name" and self.command == "POST":
            # 0.9.0: nimen vaihto. Jellyfin siirtää kirjaston kansion, joten tunniste vaihtuu (tunniste polusta).
            if not need_admin():
                return
            old = next((n for n in S["folders"] if n == q.get("name")), None)
            new = q.get("newName") or ""
            if not old or not new or (new.lower() in (n.lower() for n in S["folders"]) and new.lower() != old.lower()):
                return self.send(400, {})
            f = S["folders"].pop(old)
            # Kuten oikea Jellyfin: uusi tunniste syntyy vasta kirjastojen tarkistuksessa (refreshLibrary=true).
            f["Name"], f["ItemId"] = new, (gid("lib:" + new) if q.get("refreshLibrary") == "true" else None)
            S["folders"][new] = f
            for it in ITEMS.values():
                if it.get("Library") == old:
                    it["Library"] = new
            S["lib_ops"].append({"op": "nimi", "name": old, "new": new})
            return self.send(204)
        if p == "/library/virtualfolders/paths" and self.command == "DELETE":
            if not need_admin():
                return
            f = S["folders"].get(q.get("name") or "")
            if not f or q.get("path") not in f["Locations"]:
                return self.send(404, {})
            f["Locations"].remove(q["path"])
            S["lib_ops"].append({"op": "polku-pois", "name": f["Name"], "path": q["path"]})
            return self.send(204)
        if p == "/library/virtualfolders/paths":
            if not need_admin():
                return
            S["folders"][body["Name"]]["Locations"].append(body["PathInfo"]["Path"])
            S["lib_ops"].append({"op": "polku", "name": body["Name"], "path": body["PathInfo"]["Path"]})
            return self.send(204)
        if p == "/library/refresh":
            if not need_admin():
                return
            S["refreshes"] += 1
            validate_top_folders()
            return self.send(204)
        # Deplex 0.3: näytönohjaimen tunnistus (ydin kysyy, mitä laitteita Jellyfin näkee).
        if p == "/environment/directorycontents":
            if not need_admin():
                return
            hakemisto = (q.get("path") or "").rstrip("/")
            if hakemisto.startswith("/media"):
                # Velhon kansiolistaus: testikansiot (ja yksi tiedosto kussakin, jotta tyyppi arvataan).
                kansiot = S.get("media_dirs", {"/media": ["elokuvat", "musiikki", "sarjat"]})
                if hakemisto in kansiot:
                    return self.send(200, [{"Name": n, "Path": f"{hakemisto}/{n}", "Type": "Directory"} for n in kansiot[hakemisto]])
                if hakemisto in ("/media2", "/media3", "/media4"):
                    return self.send(200, [])  # lisälevyn paikka ilman levyä: tyhjä volyymi
                return self.send(200, [{"Name": "a.mkv", "Path": f"{hakemisto}/a.mkv", "Type": "File"}])
            gpu = S.get("gpu", [])
            # 0.40.2: kuten oikea Jellyfin, puuttuva kansio on virhe (500), ja se lasketaan.
            if hakemisto == "/dev/dri" and not any(d.startswith("/dev/dri/") for d in gpu):
                S["puuttuva_kansio"] = S.get("puuttuva_kansio", 0) + 1
                return self.send(500, {"error": "Could not find a part of the path '/dev/dri'."})
            laitteet = [{"Name": d.rsplit("/", 1)[1], "Path": d, "Type": "File"} for d in gpu if d.rsplit("/", 1)[0] == hakemisto]
            if hakemisto == "/dev" and q.get("includeDirectories") == "true" and any(d.startswith("/dev/dri/") for d in gpu):
                laitteet.append({"Name": "dri", "Path": "/dev/dri", "Type": "Directory"})
            return self.send(200, laitteet)
        # Deplex 0.3: API-avaimet (Sonarr/Radarr-silta). Avaimen arvo vain tässä testipalvelimessa.
        if p == "/auth/keys":
            if not need_admin():
                return
            keys = S.setdefault("api_keys", [])
            if self.command == "POST":
                app = q.get("app") or q.get("App") or ""
                if not app:
                    return self.send(400, {"error": "app puuttuu"})
                keys.append({"AccessToken": secrets.token_hex(16), "AppName": app,
                             "DateCreated": time.strftime("%Y-%m-%dT%H:%M:%S", time.gmtime()) + f".{len(keys):07d}Z"})
                return self.send(204)
            return self.send(200, {"Items": keys, "TotalRecordCount": len(keys), "StartIndex": 0})
        m = re.fullmatch(r"/auth/keys/([0-9a-f]+)", p)
        if m and self.command == "DELETE":
            if not need_admin():
                return
            keys = S.setdefault("api_keys", [])
            S["api_keys"] = [k for k in keys if k["AccessToken"] != m.group(1)]
            return self.send(204)
        if p == "/scheduledtasks":
            return self.send(200, S["tasks"])
        m = re.fullmatch(r"/scheduledtasks/([\w-]+)/triggers", p)
        if m:
            if not need_admin():
                return
            for t in S["tasks"]:
                if t["Id"] == m.group(1):
                    t["Triggers"] = body
            return self.send(204)
        if p == "/localization/parentalratings":
            return self.send(200, [{"Name": "FI-S", "Value": 0, "RatingScore": {"score": 0, "subScore": None}},
                                   {"Name": "FI-K-7", "Value": 7, "RatingScore": {"score": 7, "subScore": None}},
                                   {"Name": "FI-K-12", "Value": 12, "RatingScore": {"score": 12, "subScore": None}},
                                   {"Name": "FI-K-16", "Value": 16, "RatingScore": {"score": 16, "subScore": None}},
                                   {"Name": "FI-K-18", "Value": 18, "RatingScore": {"score": 18, "subScore": None}}])
        if p == "/users/new":
            if not need_admin():
                return
            if any(x["Name"] == body["Name"] for x in S["users"].values()):
                return self.send(400, {"error": "nimi varattu"})
            uid = gid("user:" + body["Name"] + str(time.time()))
            S["users"][uid] = {"Id": uid, "Name": body["Name"], "Password": body.get("Password"),
                               "Policy": {"IsAdministrator": False, "EnableAllFolders": True, "EnabledFolders": [],
                                          "AuthenticationProviderId": "Default", "PasswordResetProviderId": "Default",
                                          "MaxParentalRating": None, "BlockUnratedItems": []},
                               "Configuration": {"SubtitleMode": "Default"}}
            return self.send(200, {"Id": uid, "Name": body["Name"]})
        if p == "/users":
            if not need_admin():
                return
            return self.send(200, [{"Id": x["Id"], "Name": x["Name"]} for x in S["users"].values()])
        m = re.fullmatch(r"/users/([0-9a-f]+)", p)
        if m:
            if not need_admin():
                return
            target = S["users"].get(m.group(1))
            if not target:
                return self.send(404, {})
            if self.command == "DELETE":
                del S["users"][m.group(1)]
                for t in [t for t, i in S["tokens"].items() if i["user_id"] == m.group(1)]:
                    del S["tokens"][t]
                return self.send(204)
            return self.send(200, {"Id": target["Id"], "Name": target["Name"], "Policy": target["Policy"], "Configuration": target["Configuration"]})
        m = re.fullmatch(r"/users/([0-9a-f]+)/policy", p)
        if m:
            if not need_admin():
                return
            if not body.get("AuthenticationProviderId") or not body.get("PasswordResetProviderId"):
                return self.send(400, {"error": "provider-kentät puuttuvat"})
            S["users"][m.group(1)]["Policy"] = body
            return self.send(204)
        if p == "/users/configuration":
            if not need_admin():
                return
            S["users"][q["userId"]]["Configuration"] = body
            return self.send(204)
        if p == "/users/password":
            if not need_admin():
                return
            S["users"][q["userId"]]["Password"] = body["NewPw"]
            return self.send(204)

        # ---- käyttäjän sisältö
        uid = user["Id"]
        if q.get("userId") and q["userId"] != uid and not admin:
            return self.send(403, {"error": "toisen käyttäjän tiedot"})
        if admin and q.get("userId") in S["users"] and q["userId"] != uid:
            # Kuten Jellyfin: ylläpitäjä voi kysyä toisen käyttäjän näkymää ja katselutietoja (beta.22 tilastot).
            user = S["users"][q["userId"]]
            uid = user["Id"]
        if p == "/userviews":
            pol = user["Policy"]
            views = [{"Id": f["ItemId"], "Name": f["Name"], "CollectionType": f["CollectionType"], "Type": "CollectionFolder", "ImageTags": {}}
                     for f in [*S["folders"].values(), *S["views_mem"].values()]
                     if pol.get("EnableAllFolders", True) or f["ItemId"] in (pol.get("EnabledFolders") or [])]
            return self.send(200, {"Items": views, "TotalRecordCount": len(views)})

        def lib_of(parent):
            for f in S["folders"].values():
                if f["ItemId"] == parent:
                    return f["Name"]
            return None

        sort_keys = {
            "SortName": lambda i: i["Name"].lower(),
            "DateCreated": lambda i: i.get("DateCreated") or "",
            "ProductionYear": lambda i: i.get("ProductionYear") or 0,
            "PremiereDate": lambda i: i.get("PremiereDate") or "",
            "CommunityRating": lambda i: i.get("CommunityRating") or 0,
            "AlbumArtist": lambda i: (i.get("AlbumArtist") or "").lower(),
            "Album": lambda i: (i.get("Album") or "").lower(),
            "ParentIndexNumber": lambda i: i.get("ParentIndexNumber") or 0,
            "IndexNumber": lambda i: i.get("IndexNumber") or 0,
            # 1.4: viimeksi toistettu (käyttäjäkohtainen; toistamattomat viimeisinä laskevassa järjestyksessä).
            "DatePlayed": lambda i: udata(uid, i["Id"]).get("LastPlayedDate") or "",
        }

        def query_items(parent=None, types=None, term=None, sort=None, order=None, played=None, album_artists=None, artists=None, genres=None,
                        ids=None, exclude=None, extra=None):
            # 1.5: lisämateriaalit (OwnerId) eivät näy kirjastokyselyissä, kuten Jellyfinissä.
            out = [i for i in ITEMS.values() if visible(user, i) and not i.get("OwnerId")]
            x = extra or {}
            # 1.2: henkilöt (jokin annetuista), vuodet, ikäraja, laatu, kielet ja studiot kuten Jellyfin.
            if x.get("personIds"):
                wanted_p = {y.replace("-", "").lower() for y in x["personIds"].split(",")}
                out = [i for i in out if any(gid(k) in wanted_p for k, _, _ in people_of(i))]
            if x.get("years"):
                ys = {int(y) for y in x["years"].split(",")}
                out = [i for i in out if i.get("ProductionYear") in ys]
            if x.get("maxOfficialRating"):
                mx = SCORES.get(x["maxOfficialRating"].replace("FI-", ""))
                out = [i for i in out if mx is not None and score_of(i) is not None and score_of(i) <= mx]
            if x.get("is4K") == "true":
                out = [i for i in out if width_of(i) >= 3800]
            if x.get("isHd") == "true":
                out = [i for i in out if width_of(i) >= 1200]
            if x.get("subtitleLanguages"):
                out = [i for i in out if x["subtitleLanguages"] in langs(i, "Subtitle")]
            if x.get("audioLanguages"):
                out = [i for i in out if x["audioLanguages"] in langs(i, "Audio")]
            if x.get("studioIds"):
                out = [i for i in out if x["studioIds"] in studios_of(i)]
            if ids:
                wanted_ids = {x.replace("-", "").lower() for x in ids.split(",")}
                out = [i for i in out if i["Id"] in wanted_ids]
            if exclude:
                S["excludes"].append(exclude)
                gone = {x.replace("-", "").lower() for x in exclude.split(",")}
                out = [i for i in out if i["Id"] not in gone]
            if parent:
                lib = lib_of(parent)
                out = [i for i in out if (lib and i["Library"] == lib) or parent in (i.get("SeriesId"), i.get("SeasonId"), i.get("AlbumId"))]
            if types:
                out = [i for i in out if i["Type"] in types.split(",")]
            if album_artists:
                ids = album_artists.split(",")
                out = [i for i in out if any(a["Id"] in ids for a in i.get("AlbumArtists", []))]
            if artists:
                ids = artists.split(",")
                out = [i for i in out if any(a["Id"] in ids for a in i.get("ArtistItems", []) + i.get("AlbumArtists", []))]
            if term:
                out = [i for i in out if term.lower() in i["Name"].lower()]
            if genres:
                wanted = genres.split("|")
                out = [i for i in out if any(g in (i.get("Genres") or []) for g in wanted)]
            if played is not None:
                out = [i for i in out if udata(uid, i["Id"])["Played"] == played]
            if not sort:
                # Testipalvelimen oletus: uusin ensin.
                return sorted(out, key=sort_keys["DateCreated"], reverse=True)
            if "Random" in sort.split(","):
                random.shuffle(out)
                return out
            keys = [sort_keys[k] for k in sort.split(",") if k in sort_keys]
            out.sort(key=lambda i: tuple(k(i) for k in keys), reverse=order == "Descending")
            return out

        # beta.67: sarjatallenteen sarjakohde (haku, jaksojen määrä, poisto kansioineen).
        sarjat = S.get("tallennesarjat", {})
        m = re.fullmatch(r"/items/([0-9a-f]+)", p)
        if m and m.group(1) in sarjat:
            if self.command == "DELETE":
                S["log"].append({"m": "DELETE", "p": f"/items/{m.group(1)}", "sarja": True})
                if not user["Policy"].get("IsAdministrator"):
                    return self.send(403, {"error": "ei poisto-oikeutta"})
                S.setdefault("poistetut_kansiot", []).append(sarjat.pop(m.group(1))["Path"])
                return self.send(204)
            return self.send(200, sarjat[m.group(1)])
        if p == "/items" and q.get("parentId") in sarjat:
            n = sum(1 for i in ITEMS.values() if i.get("SeriesId") == q.get("parentId"))
            return self.send(200, {"Items": [], "TotalRecordCount": n})
        if p == "/items":
            S.setdefault("item_queries", []).append({k: v for k, v in q.items() if k not in ("userId", "fields", "enableImageTypes")})
            lst = query_items(q.get("parentId"), q.get("includeItemTypes"), q.get("searchTerm"), q.get("sortBy"), q.get("sortOrder"),
                              {"false": False, "true": True}.get(q.get("isPlayed")), q.get("albumArtistIds"), q.get("artistIds"), q.get("genres"),
                              q.get("ids"), q.get("excludeItemIds"), q)
            if "IsFavorite" in (q.get("filters") or "").split(","):
                # beta.17: Oma lista = Jellyfinin suosikit käyttäjäkohtaisesti.
                lst = [i for i in lst if udata(uid, i["Id"])["IsFavorite"]]
            if "IsResumable" in (q.get("filters") or "").split(","):
                # 1.4: kesken olevat (katselukohta, ei katsottu).
                lst = [i for i in lst if udata(uid, i["Id"])["PlaybackPositionTicks"] > 0 and not udata(uid, i["Id"])["Played"]]
            if q.get("isFolder") == "false":
                lst = [i for i in lst if not i.get("IsFolder")]
            start = int(q.get("startIndex", 0))
            limit = int(q.get("limit", 100))
            fields = (q.get("fields") or "").lower()
            items = []
            for i in lst[start:start + limit]:
                d = dto(i, uid)
                if i.get("Media") and ("mediasources" in fields or "mediastreams" in fields):
                    # beta.40: kuten Jellyfin, `fields` tuo raidat (myös ulkoiset tekstitykset) ja tiedoston koon.
                    src = media_source(i, tok)
                    if "mediasources" in fields:
                        d["MediaSources"] = [src]
                    if "mediastreams" in fields and "MediaStreams" not in i:
                        d["MediaStreams"] = src["MediaStreams"]
                if "people" in fields:
                    # 1.2: henkilöiden roolit henkilösivulle.
                    d["People"] = people_dto(i)
                items.append(d)
            return self.send(200, {"Items": items, "TotalRecordCount": len(lst), "StartIndex": start})
        if p == "/items/latest":
            # Kuten Jellyfin: musiikkikirjaston uusimmat ryhmitellään albumeiksi.
            lib = lib_of(q.get("parentId"))
            music = lib is not None and S["folders"][lib]["CollectionType"] == "music"
            types = ("MusicAlbum",) if music else ("Movie", "Series")
            lst = [i for i in query_items(q.get("parentId")) if i["Type"] in types]
            return self.send(200, [dto(i, uid) for i in lst[: int(q.get("limit", 20))]])
        if p in ("/artists", "/artists/albumartists"):
            lst = [i for i in ITEMS.values() if i["Type"] == "MusicArtist" and visible(user, i)]
            if p == "/artists/albumartists":
                credited = {a["Id"] for i in ITEMS.values() if i["Type"] == "MusicAlbum" and visible(user, i) for a in i.get("AlbumArtists", [])}
                lst = [i for i in lst if i["Id"] in credited]
            if q.get("parentId"):
                lib = lib_of(q["parentId"])
                lst = [i for i in lst if i["Library"] == lib]
            if q.get("searchTerm"):
                lst = [i for i in lst if q["searchTerm"].lower() in i["Name"].lower()]
            lst.sort(key=lambda i: i["Name"].lower())
            start = int(q.get("startIndex", 0))
            limit = int(q.get("limit", 100))
            return self.send(200, {"Items": [dto(i, uid) for i in lst[start:start + limit]], "TotalRecordCount": len(lst), "StartIndex": start})
        if p == "/useritems/resume":
            lst = [i for i in ITEMS.values() if visible(user, i) and 0 < udata(uid, i["Id"])["PlaybackPositionTicks"] and not udata(uid, i["Id"])["Played"]]
            return self.send(200, {"Items": [dto(i, uid) for i in lst], "TotalRecordCount": len(lst)})
        if p == "/shows/nextup":
            out = []
            series = {i["SeriesId"] for i in ITEMS.values() if i["Type"] == "Episode" and udata(uid, i["Id"])["Played"]}
            for sid in series:
                eps = sorted([i for i in ITEMS.values() if i.get("SeriesId") == sid and i["Type"] == "Episode" and visible(user, i)], key=lambda i: i["IndexNumber"])
                nxt = next((e for e in eps if not udata(uid, e["Id"])["Played"]), None)
                if nxt:
                    out.append(dto(nxt, uid))
            return self.send(200, {"Items": out, "TotalRecordCount": len(out)})
        m = re.fullmatch(r"/shows/([0-9a-f]+)/seasons", p)
        if m:
            lst = [i for i in ITEMS.values() if i.get("SeriesId") == m.group(1) and i["Type"] == "Season" and visible(user, i)]
            out = [dto(i, uid) for i in lst]
            if "specialfeaturecount" in (q.get("fields") or "").lower():
                for d in out:
                    d["SpecialFeatureCount"] = sum(1 for e in ITEMS.values() if e.get("OwnerId") == d["Id"] and visible(user, e))
            return self.send(200, {"Items": out, "TotalRecordCount": len(lst)})
        m = re.fullmatch(r"/shows/([0-9a-f]+)/episodes", p)
        if m:
            lst = sorted([i for i in ITEMS.values() if i.get("SeriesId") == m.group(1) and i["Type"] == "Episode" and visible(user, i)
                          and (not q.get("seasonId") or i.get("SeasonId") == q["seasonId"])], key=lambda i: i["IndexNumber"])
            if q.get("startItemId"):
                ids = [i["Id"] for i in lst]
                if q["startItemId"] in ids:
                    lst = lst[ids.index(q["startItemId"]):]
            lst = lst[: int(q.get("limit", 500))]
            return self.send(200, {"Items": [dto(i, uid) for i in lst], "TotalRecordCount": len(lst)})
        if p == "/persons":
            term = (q.get("searchTerm") or "").lower()
            lst = [person_dto(pr) for pr in PEOPLE.values() if term in pr["Name"].lower()][: int(q.get("limit", 100))]
            return self.send(200, {"Items": lst, "TotalRecordCount": len(lst)})
        if p == "/items/filters":
            lib = lib_of(q.get("parentId")) if q.get("parentId") else None
            types = (q.get("includeItemTypes") or "").split(",")
            its = [i for i in ITEMS.values() if visible(user, i) and (lib is None or i["Library"] == lib) and (not types[0] or i["Type"] in types)]
            return self.send(200, {"Genres": sorted({g for i in its for g in i.get("Genres", [])}),
                                   "Tags": [], "OfficialRatings": sorted({i["OfficialRating"] for i in its if i.get("OfficialRating")}),
                                   "Years": sorted({i["ProductionYear"] for i in its if i.get("ProductionYear")})})
        if p == "/studios":
            lib = lib_of(q.get("parentId")) if q.get("parentId") else None
            types = (q.get("includeItemTypes") or "").split(",")
            its = [i for i in ITEMS.values() if visible(user, i) and (lib is None or i["Library"] == lib) and (not types[0] or i["Type"] in types)]
            sids = sorted({x for i in its for x in studios_of(i)}, key=lambda x: STUDIOS[x])
            return self.send(200, {"Items": [{"Name": STUDIOS[x], "Id": x, "Type": "Studio"} for x in sids], "TotalRecordCount": len(sids)})
        if p == "/genres":
            lib = lib_of(q.get("parentId")) if q.get("parentId") else None
            names = sorted({g for i in ITEMS.values() if visible(user, i) and (lib is None or i["Library"] == lib) for g in i.get("Genres", [])})
            return self.send(200, {"Items": [{"Name": n} for n in names]})
        m = re.fullmatch(r"/items/([0-9a-f]+)", p)
        if m and self.command == "DELETE":
            # beta.65: kohdepoisto poistaa myös tiedoston (toisin kuin /LiveTv/Recordings/{id}). Vaatii poisto-oikeuden.
            S["log"].append({"m": "DELETE", "p": f"/items/{m.group(1)}", "admin": bool(user["Policy"].get("IsAdministrator"))})
            if not user["Policy"].get("IsAdministrator") or S.get("poisto_kielto"):
                return self.send(403, {"error": "ei poisto-oikeutta"})
            if m.group(1) not in ITEMS:
                return self.send(404, {})
            S.setdefault("poistetut_tiedostot", []).append(ITEMS[m.group(1)].get("Path") or m.group(1))
            del ITEMS[m.group(1)]
            return self.send(204)
        if m and m.group(1) in CHANNEL_BY_ID:
            # beta.22: kanava kohteena (tilastojen suora TV), kuten Jellyfin.
            return self.send(200, channel_dto(CHANNEL_BY_ID[m.group(1)]))
        if m:
            item = ITEMS.get(m.group(1))
            if not item or not visible(user, item):
                return self.send(404, {})
            d = dto(item, uid)
            if item["Type"] in ("Movie", "Series", "Episode"):
                d["People"] = people_dto(item)
                d["Studios"] = [{"Name": STUDIOS[x], "Id": x} for x in studios_of(item)] or [{"Name": "Testistudio"}]
            if item.get("Media"):
                d["MediaSources"] = [media_source(item, tok)]
            if "trickplay" in (q.get("fields") or "").lower() and m.group(1) in S["trickplay"]:
                # beta.49: kuten Jellyfin, Trickplay vain pyydettäessä (fields=Trickplay).
                d["Trickplay"] = S["trickplay"][m.group(1)]
            kentat = (q.get("fields") or "").lower()
            if "chapters" in kentat:
                # 1.5: luvut kuten Jellyfin (tyhjä lista, jos tiedostossa ei ole lukuja).
                d["Chapters"] = S["chapters"].get(m.group(1), [])
            if "specialfeaturecount" in kentat:
                d["SpecialFeatureCount"] = sum(1 for e in ITEMS.values() if e.get("OwnerId") == m.group(1) and visible(user, e))
            return self.send(200, d)
        m = re.fullmatch(r"/mediasegments/([0-9a-f]+)", p)
        if m:
            # beta.46: Jellyfinin segmentit (vain luku); näkyvyys kuten kohteella.
            item = ITEMS.get(m.group(1))
            if not item or not visible(user, item):
                return self.send(404, {})
            return self.send(200, {"Items": S["segments"].get(m.group(1), []), "TotalRecordCount": len(S["segments"].get(m.group(1), []))})
        m = re.fullmatch(r"/items/([0-9a-f]+)/specialfeatures", p)
        if m:
            # 1.5: lisämateriaalit (Jellyfin palauttaa taulukon); omistajan näkyvyys kuten kohteella.
            owner = ITEMS.get(m.group(1))
            if not owner or not visible(user, owner):
                return self.send(404, {})
            S.setdefault("specialfeature_reqs", []).append(m.group(1))
            lst = sorted([e for e in ITEMS.values() if e.get("OwnerId") == m.group(1) and visible(user, e)], key=lambda e: e["Name"])
            return self.send(200, [dto(e, uid) for e in lst])
        m = re.fullmatch(r"/items/([0-9a-f]+)/similar", p)
        if m:
            lst = [i for i in ITEMS.values() if i["Type"] == "Movie" and i["Id"] != m.group(1) and visible(user, i)][:3]
            return self.send(200, {"Items": [dto(i, uid) for i in lst]})
        m = re.fullmatch(r"/userfavoriteitems/([0-9a-f]+)", p)
        if m:
            item = ITEMS.get(m.group(1))
            if not item or not visible(user, item):
                return self.send(404, {})
            d = udata(uid, m.group(1))
            d["IsFavorite"] = self.command == "POST"
            S["fav_log"].append({"uid": uid, "id": m.group(1), "on": d["IsFavorite"]})
            return self.send(200, d)
        m = re.fullmatch(r"/userplayeditems/([0-9a-f]+)", p)
        if m:
            d = udata(uid, m.group(1))
            d["Played"] = self.command == "POST"
            if not d["Played"]:
                # 1.4: kuten Jellyfinin MarkUnplayed: kohta, toistokerrat ja viimeisin toisto pois, kansiossa kaikki kohteet.
                S.setdefault("unplayed_log", []).append({"uid": uid, "id": m.group(1)})
                lapset = [i["Id"] for i in ITEMS.values() if m.group(1) in (i.get("SeriesId"), i.get("SeasonId"), i.get("AlbumId"))]
                for iid in [m.group(1), *lapset]:
                    x = udata(uid, iid)
                    x.update({"Played": False, "PlaybackPositionTicks": 0, "PlayCount": 0})
                    x.pop("LastPlayedDate", None)
            return self.send(200, d)
        m = re.fullmatch(r"/items/([0-9a-f]+)/playbackinfo", p)
        if m:
            item = ITEMS.get(m.group(1))
            if not item or not visible(user, item):
                return self.send(404, {})
            prof = (body or {}).get("DeviceProfile", {})
            S["playback_infos"].append({"id": m.group(1), "body": body, "q": q})
            del S["playback_infos"][:-20]
            src = media_source(item, tok)
            # 0.42.3: kuten Jellyfin 12.4 (MediaInfoHelper, todettu 27.12.2026 oikealla Jellyfinillä): pyydetty ääniraita ja
            # tekstitys otetaan huomioon VAIN, kun pyynnössä on lähde (MediaSourceId). Tuntematon lähde = ei lähteitä.
            nimetty = (body or {}).get("MediaSourceId") or lowq.get("mediasourceid") or ""
            if nimetty and nimetty.lower() != src["Id"].lower():
                return self.send(200, {"MediaSources": [], "PlaySessionId": secrets.token_hex(8), "ErrorCode": "NoCompatibleStream"})
            if any(sp.get("Format") == "pgssub" and sp.get("Method") == "Embed" for sp in prof.get("SubtitleProfiles", [])):
                # Natiivisoitin (mpv): tiedoston omat tekstitykset tulevat tiedoston mukana.
                for x in src["MediaStreams"]:
                    if x["Type"] == "Subtitle" and not x.get("IsExternal"):
                        x["DeliveryMethod"] = "Embed"
                        x.pop("DeliveryUrl", None)
            S["ass_profiles"] = [sp for sp in prof.get("SubtitleProfiles", []) if sp.get("Format") in ("ass", "ssa")]
            if not any(sp.get("Format") == "ass" and sp.get("Method") == "External" for sp in prof.get("SubtitleProfiles", [])):
                for x in src["MediaStreams"]:
                    if x.get("Codec") == "ass":
                        x["DeliveryMethod"] = "Encode"
                        x.pop("DeliveryUrl", None)
            # beta.33: kuten Jellyfin, oletusraidat käyttäjän kieliasetuksista (AudioLanguagePreference,
            # PlayDefaultAudioTrack, SubtitleMode, SubtitleLanguagePreference).
            cfg = (user or {}).get("Configuration") or {}
            pref = cfg.get("AudioLanguagePreference") or ""
            if pref and cfg.get("PlayDefaultAudioTrack") is False:
                ai = next((x["Index"] for x in src["MediaStreams"] if x["Type"] == "Audio" and x.get("Language") == pref), None)
                if ai is not None:
                    src["DefaultAudioStreamIndex"] = ai
            mode = cfg.get("SubtitleMode")
            if mode == "Always":
                src["DefaultSubtitleStreamIndex"] = next((x["Index"] for x in src["MediaStreams"] if x["Type"] == "Subtitle"
                                                          and x.get("Language") == cfg.get("SubtitleLanguagePreference")), -1)
            elif mode == "None":
                src["DefaultSubtitleStreamIndex"] = -1
            if nimetty:
                for kentta, oletus in (("AudioStreamIndex", "DefaultAudioStreamIndex"), ("SubtitleStreamIndex", "DefaultSubtitleStreamIndex")):
                    if (body or {}).get(kentta) is not None:
                        src[oletus] = body[kentta]
            # Muunnoksen osoitteessa on aina Jellyfinin valitsema ääniraita ja poltettava tekstitys, jos sellainen on valittu.
            poltto = any(x["Type"] == "Subtitle" and x["Index"] == src.get("DefaultSubtitleStreamIndex") and x.get("DeliveryMethod") == "Encode"
                         for x in src["MediaStreams"])
            raidat = f"&AudioStreamIndex={src['DefaultAudioStreamIndex']}"
            if poltto:
                raidat += f"&SubtitleStreamIndex={src['DefaultSubtitleStreamIndex']}&SubtitleMethod=Encode"
            ps = secrets.token_hex(8)
            if item["Type"] == "Audio":
                direct = (body or {}).get("EnableDirectPlay", True) and any(
                    dp.get("Type") == "Audio" and item["Container"] in dp.get("Container", "").split(",")
                    and (not dp.get("AudioCodec") or item["Media"] in dp["AudioCodec"].split(","))
                    for dp in prof.get("DirectPlayProfiles", []))
                tp = next((t for t in prof.get("TranscodingProfiles", []) if t.get("Type") == "Audio"), None)
                if direct:
                    src["SupportsDirectPlay"] = True
                    src["SupportsDirectStream"] = True
                elif tp and tp.get("Protocol") == "http":
                    c = tp["Container"]
                    src["TranscodingUrl"] = (f"/audio/{dashed(item['Id'])}/stream.{c}?DeviceId={a.get('DeviceId')}&MediaSourceId={item['Id']}"
                                             f"&PlaySessionId={ps}&api_key={tok}&AudioCodec={tp.get('AudioCodec')}&Container={c}"
                                             f"&StartTimeTicks={(body or {}).get('StartTimeTicks') or 0}"
                                             f"&TranscodeReasons=ContainerNotSupported,AudioCodecNotSupported")
                    src["TranscodingSubProtocol"] = "http"
                    src["TranscodingContainer"] = c
                else:
                    return self.send(200, {"MediaSources": [src], "PlaySessionId": ps, "ErrorCode": "NoCompatibleStream"})
                return self.send(200, {"MediaSources": [src], "PlaySessionId": ps})
            # 0.22.0: kuten Jellyfin, profiili ilman säiliötä (natiivisoitin) hyväksyy minkä tahansa säiliön.
            kaikki_kay = (body or {}).get("EnableDirectPlay", True) and any(
                dp.get("Type") == "Video" and not dp.get("Container") and not dp.get("VideoCodec")
                for dp in prof.get("DirectPlayProfiles", []))
            direct_ok = not poltto and (body or {}).get("EnableDirectPlay", True) and any(
                item["Container"] in dp.get("Container", "").split(",") and dp.get("Type") == "Video"
                and ("vp9" in (dp.get("VideoCodec") or "") or item["Container"] != "webm")
                for dp in prof.get("DirectPlayProfiles", []))
            first_tp = next((t for t in prof.get("TranscodingProfiles", []) if t.get("Type") == "Video"), {})
            eac3_ok = any("eac3" in (dp.get("AudioCodec") or "").split(",") for dp in prof.get("DirectPlayProfiles", []))
            if item["Id"] in S["eac3_items"] and not eac3_ok:
                # Jellyfin 12.4:n virhe: lupaa suoran toiston ja uudelleenpaketoinnin, vaikka profiili ei osaa E-AC-3:a.
                # Vain kun molemmat on kielletty, tulee muunnos (ääni AAC:ksi, kuva kopioidaan).
                en_dp, en_ds = (body or {}).get("EnableDirectPlay", True), (body or {}).get("EnableDirectStream", True)
                if en_dp:
                    src["SupportsDirectPlay"] = True
                    src["SupportsDirectStream"] = True
                    src["TranscodingSubProtocol"] = "http"
                elif en_ds:
                    src["SupportsDirectStream"] = True
                    src["TranscodingUrl"] = (f"/videos/{dashed(item['Id'])}/master.m3u8?DeviceId={a.get('DeviceId')}&MediaSourceId={item['Id']}"
                                             f"&VideoCodec=hevc&AudioCodec=eac3&SegmentContainer=mp4&PlaySessionId={ps}&api_key={tok}"
                                             f"&TranscodeReasons=ContainerNotSupported{raidat}")
                    src["TranscodingSubProtocol"] = "hls"
                    src["TranscodingContainer"] = "mp4"
                else:
                    src["TranscodingUrl"] = (f"/videos/{dashed(item['Id'])}/master.m3u8?DeviceId={a.get('DeviceId')}&MediaSourceId={item['Id']}"
                                             f"&VideoCodec=h264,hevc&AudioCodec=aac&SegmentContainer=mp4&PlaySessionId={ps}"
                                             f"&api_key={tok}&TranscodeReasons=AudioCodecNotSupported,DirectPlayError{raidat}")
                    src["TranscodingSubProtocol"] = "hls"
                    src["TranscodingContainer"] = "mp4"
                return self.send(200, {"MediaSources": [src], "PlaySessionId": ps})
            if kaikki_kay:
                src["SupportsDirectPlay"] = True
                src["SupportsDirectStream"] = True
            elif direct_ok and item.get("Media") == "webm":
                src["SupportsDirectPlay"] = True
                src["SupportsDirectStream"] = True
            elif item["Id"] in S["audio_only_items"]:
                src["SupportsDirectStream"] = False
                src["TranscodingUrl"] = (f"/videos/{dashed(item['Id'])}/master.m3u8?DeviceId={a.get('DeviceId')}&MediaSourceId={item['Id']}"
                                         f"&VideoCodec=h264,hevc&AudioCodec=aac&SegmentContainer=mp4&PlaySessionId={ps}&api_key={tok}"
                                         f"&TranscodeReasons=ContainerNotSupported,AudioChannelsNotSupported{raidat}")
                src["TranscodingSubProtocol"] = "hls"
                src["TranscodingContainer"] = "mp4"
            elif item["Id"] in S["remux_items"] and first_tp.get("Container") == "mp4" and "hevc" in (first_tp.get("VideoCodec") or ""):
                # Kuten Jellyfin: HEVC-kuva mahtuu rajaan ja profiili hyväksyy sen fMP4-paloina,
                # joten vain säiliö vaihtuu (SupportsDirectStream).
                src["SupportsDirectStream"] = True
                src["TranscodingUrl"] = (f"/videos/{dashed(item['Id'])}/master.m3u8?DeviceId={a.get('DeviceId')}&MediaSourceId={item['Id']}"
                                         f"&VideoCodec=h264,hevc&AudioCodec=aac&SegmentContainer=mp4&PlaySessionId={ps}&api_key={tok}"
                                         f"&TranscodeReasons=ContainerNotSupported{raidat}")
                src["TranscodingSubProtocol"] = "hls"
                src["TranscodingContainer"] = "mp4"
            else:
                src["TranscodingUrl"] = (f"/videos/{dashed(item['Id'])}/master.m3u8?DeviceId={a.get('DeviceId')}&MediaSourceId={item['Id']}"
                                         f"&VideoCodec=h264&AudioCodec=aac&PlaySessionId={ps}&api_key={tok}"
                                         f"&TranscodeReasons=ContainerNotSupported,VideoCodecNotSupported{raidat}")
                src["TranscodingSubProtocol"] = "hls"
                src["TranscodingContainer"] = "ts"
            return self.send(200, {"MediaSources": [src], "PlaySessionId": ps})
        if p in ("/sessions/playing", "/sessions/playing/progress", "/sessions/playing/stopped"):
            S["reports"].append({"p": p, "body": body, "device": a.get("DeviceId"), "user": user["Name"]})
            dev = a.get("DeviceId") or "tuntematon"
            if p.endswith("stopped"):
                S["now_playing"].pop(dev, None)
            else:
                S["now_playing"][dev] = {"item": body.get("ItemId"), "method": body.get("PlayMethod") or "DirectPlay",
                                         "paused": bool(body.get("IsPaused")), "pos": body.get("PositionTicks") or 0}
            iid = body.get("ItemId")
            if iid in ITEMS:
                d = udata(uid, iid)
                d["PlaybackPositionTicks"] = body.get("PositionTicks") or 0
                rt = ITEMS[iid].get("RunTimeTicks") or 1
                if p.endswith("stopped") and d["PlaybackPositionTicks"] > 0.9 * rt:
                    d["Played"] = True
                    d["PlaybackPositionTicks"] = 0
                    d["PlayCount"] = d.get("PlayCount", 0) + 1
                    d["LastPlayedDate"] = time.strftime("%Y-%m-%dT%H:%M:%S.0000000Z", time.gmtime())
            return self.send(204)
        if p == "/videos/activeencodings":
            if self.command == "DELETE":
                with LOCK:
                    S["killed"].append({"device": lowq.get("deviceid"), "ps": lowq.get("playsessionid"), "user": user["Name"]})
            return self.send(204)
        m = re.fullmatch(r"/audio/([0-9a-f]+)/(.*)", p)
        if m:
            item = ITEMS.get(m.group(1))
            if not item or item["Type"] != "Audio" or not visible(user, item):
                return self.send(404, {})
            rest = m.group(2)
            if rest == "stream" and q.get("static") == "true":
                flac = item["Media"] == "flac"
                return self.file(os.path.join(MEDIA, "kappale.flac" if flac else "kappale.mp3"), "audio/flac" if flac else "audio/mpeg")
            if rest == "stream.mp3":
                return self.file(os.path.join(MEDIA, "kappale.mp3"), "audio/mpeg")
            return self.send(404, {})
        m = re.fullmatch(r"/videos/([0-9a-f]+)/(.*)", p)
        if m:
            iid, rest = m.group(1), m.group(2)
            if iid not in ITEMS or not visible(user, ITEMS[iid]):
                return self.send(404, {})
            if rest == "stream" and q.get("static") == "true" and 'DeviceId="media-ydin-yllapito"' in self.headers.get("Authorization", ""):
                # beta.40: ytimen tiivisteluku (kaksi 64 kt:n palaa Range-pyynnöillä). Tiedoston sisältö on tekoaineistoa.
                return self.hash_read(iid)
            if rest == "stream" or rest.startswith("stream."):
                return self.file(S["elokuvatiedosto"] or os.path.join(MEDIA, "elokuva.webm"), "video/webm")
            qs = urllib.parse.urlencode(q)
            if rest == "master.m3u8":
                txt = f'#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=900000,CODECS="vp09.00.10.08,opus",RESOLUTION=640x360\nmain.m3u8?{qs}\n'
                return self.send(200, raw=txt.encode(), ctype="application/vnd.apple.mpegurl")
            if rest == "main.m3u8":
                src = open(os.path.join(MEDIA, "hls", "main.m3u8")).read()
                src = src.replace('URI="init.mp4"', f'URI="hls1/main/-1.mp4?{qs}"')
                src = re.sub(r"seg(\d+)\.m4s", lambda mm: f"hls1/main/{mm.group(1)}.mp4?{qs}", src)
                return self.send(200, raw=src.encode(), ctype="application/vnd.apple.mpegurl")
            mm = re.fullmatch(r"hls1/main/(-?\d+)\.mp4", rest)
            if mm:
                n = int(mm.group(1))
                f = "init.mp4" if n == -1 else f"seg{n}.m4s"
                fp = os.path.join(MEDIA, "hls", f)
                if not os.path.exists(fp):
                    return self.send(404, {})
                return self.file(fp, "video/mp4")
            mu = re.fullmatch(r"[0-9a-f]+/subtitles/(\d+)/0/stream\.vtt", rest)
            if mu:
                ms = media_source(ITEMS[iid], tok)
                st = next((x for x in ms["MediaStreams"] if x["Index"] == int(mu.group(1)) and x.get("IsExternal")
                           and x["Path"].startswith("/config/metadata/")), None)
                up = st and next((u for u in S["uploads"].get(iid, []) if u["name"] == st["Path"].rsplit("/", 1)[-1]), None)
                if up:
                    txt = up["data"].decode("utf-8", "replace")
                    return self.send(200, raw=("WEBVTT\n\n" + re.sub(r"(\d\d:\d\d:\d\d),(\d{3})", r"\1.\2", txt)).encode(), ctype="text/vtt")
                # 0.42.3: median vieressä oleva tiedosto; nimi "…puuttuu…" ei avaudu (upotus_e2e.py).
                if any(x["Index"] == int(mu.group(1)) and "Ulkoinen" in x.get("DisplayTitle", "") and x.get("Path")
                       and not x["Path"].startswith("/config/metadata/") and "puuttuu" not in x["Path"] for x in ms["MediaStreams"]):
                    return self.file(os.path.join(MEDIA, "tekstitys.vtt"), "text/vtt")
            ma = re.fullmatch(r"[0-9a-f]+/subtitles/(\d+)/0/stream\.(ass|vtt)", rest)
            if ma and iid in S["ass_items"]:
                st = next((x for x in media_source(ITEMS[iid], tok)["MediaStreams"] if x["Index"] == int(ma.group(1))), None)
                if st and st.get("Codec") == "ass":
                    S.setdefault("ass_fetches", []).append(f"{st['Title']}.{ma.group(2)}")
                    teksti = "KYLTTI: Deplex-asema" if st["Title"] == "Signs" else "Ensimmäinen repliikki"
                    if ma.group(2) == "vtt":
                        return self.send(200, raw=f"WEBVTT\n\n00:00:00.500 --> 00:00:19.000\n{teksti}\n".encode(), ctype="text/vtt")
                    tyyli = "{\\pos(320,60)}" if st["Title"] == "Signs" else ""
                    ass = ("[Script Info]\nScriptType: v4.00+\nPlayResX: 640\nPlayResY: 360\n\n[V4+ Styles]\n"
                           "Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, "
                           "Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, "
                           "MarginV, Encoding\nStyle: Default,Testifontti,28,&H0000FFFF,&H000000FF,&H00000000,&H64000000,0,0,0,0,100,100,0,0,1,2,1,2,"
                           "10,10,20,1\n\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n"
                           f"Dialogue: 0,0:00:00.50,0:00:19.00,Default,,0,0,0,,{tyyli}{teksti}\n")
                    return self.send(200, raw=ass.encode(), ctype="text/x-ssa")
            mt = re.fullmatch(r"[0-9a-f]+/attachments/(\d+)", rest)
            if mt and iid in S["ass_items"]:
                S.setdefault("font_fetches", []).append(int(mt.group(1)))
                fontti = os.path.join(os.path.dirname(__file__), "..", "..", "web", "node_modules", "jassub", "dist", "default.woff2")
                if os.path.exists(fontti):
                    return self.file(fontti, "font/woff2")
                return self.send(404, {})
            if re.fullmatch(r"[0-9a-f]+/subtitles/2/0/stream\.vtt", rest):
                return self.send(400, raw=b"Unsupported format: sub", ctype="text/plain")
            if re.fullmatch(r"[0-9a-f]+/subtitles/2/0/stream\.sub", rest):
                S["microdvd_fetches"] = S.get("microdvd_fetches", 0) + 1
                raw = "{1}{1}29.970\r\n{342}{479}ITSE ILKIMYS\r\n{500}{600}{y:i}P\u00e4iv\u00e4\u00e4|<hei> & moi\r\n".encode("cp1252")
                return self.send(200, raw=raw, ctype="text/vnd.dvb.subtitle")
            if re.fullmatch(r"[0-9a-f]+/subtitles/3/0/stream\.vtt", rest):
                return self.file(os.path.join(MEDIA, "tekstitys.vtt"), "text/vtt")
            return self.send(404, {})
        if p == "/items/counts":
            return self.send(200, {"MovieCount": 4, "SeriesCount": 1, "EpisodeCount": 2, "AlbumCount": 3, "SongCount": 7, "ArtistCount": 3})
        if p == "/system/info":
            return self.send(200, {"Version": "12.2.0", "ServerName": "media"})
        self.send(404, {"error": "testipalvelin ei tunne polkua", "path": path})

    def test_api(self, path, body):
        # Moduulien terveystarkistukset (ytimen DEPLEX_MODULES osoittaa näihin testeissä).
        if path == "/_test/gpu":
            S["gpu"] = list((body or {}).get("devices", []))
            return self.send(200, {"ok": True})
        if path == "/_test/puuttuva-kansio":
            return self.send(200, {"n": S.get("puuttuva_kansio", 0)})
        if path == "/_test/encoding":
            return self.send(200, S["encoding"])
        if path == "/_test/api-keys":
            return self.send(200, {"keys": S.get("api_keys", [])})
        if path == "/_test/moduuli/ok":
            return self.send(200, {"ok": True})
        if path == "/_test/moduuli/alas":
            return self.send(503, {"ok": False})
        if path == "/_test/lue_virittimet":
            # 1.11.0: oppaan päivitys heti (http-osoitteiset viritinlistat ja niiden ohjelmat).
            lue_http_virittimet()
            omat = [dict(Id=c["Id"], Number=c["Number"], Name=c["Name"], Path=c["Path"]) for c in CHANNEL_BY_ID.values() if c.get("HostUrl")]
            return self.send(200, {"kanavat": omat, "luettu": S.get("http_viritin_luettu", 0), "virheet": S.get("http_viritin_virheet", [])})
        if path == "/_test/state":
            with LOCK:
                return self.send(200, {"poistetut_kansiot": S.get("poistetut_kansiot", []), "poistetut_tiedostot": S.get("poistetut_tiedostot", []), "jaaneet_tiedostot": S.get("jaaneet_tiedostot", []),
                                       "users": S["users"], "tokens": len(S["tokens"]), "folders": S["folders"], "leaks": S["leaks"],
                                       "server_config": S["server_config"], "encoding": S["encoding"], "tasks": S["tasks"],
                                       "reports": S["reports"][-50:], "refreshes": S["refreshes"], "wizard_done": S["wizard_done"],
                                       "livetv": S["livetv"], "timers": list(S["timers"].values()),
                                       "series_timers": list(S["series_timers"].values()), "live_streams": list(S["live_streams"]),
                                       "closed_streams": S["closed_streams"], "killed": S["killed"], "task_runs": S["task_runs"],
                                       "playback_infos": S["playback_infos"], "item_refreshes": S["item_refreshes"],
                                       "tunnistus_haut": S.get("tunnistus_haut", [])[-20:], "tunnistus_apply": S.get("tunnistus_apply", [])[-20:],
                                       "item_queries": S.get("item_queries", [])[-20:],
                                       "excludes": S["excludes"][-20:],
                                       "yle_log": S["yle_log"][-80:], "lib_ops": S["lib_ops"],
                                       "stale_views": sorted(v["Name"] for v in S["views_mem"].values()),
                                       "token_devices": sorted(t["device_id"] for t in S["tokens"].values()),
                                       "fav_log": S["fav_log"][-20:], "trickplay_reqs": S["trickplay_reqs"][-50:], "trickplay_ehdot": S["trickplay_ehdot"][-20:],
                                       "unplayed_log": S.get("unplayed_log", [])[-200:],
                                       "specialfeature_reqs": S.get("specialfeature_reqs", [])[-200:],
                                       "task_stops": S["task_stops"]})
        if path == "/_test/versions":
            with LOCK:
                add_versions()
            return self.send(200, {"ok": True})
        if path == "/_test/livetv/teksti-rikki":
            S["teksti_rikki"] = bool((body or {}).get("on", True))
            return self.send(200, {"ok": True})
        if path == "/_test/livetv/varat-lukematta":
            S["backups_unread"] = True
            return self.send(200, {"ok": True})
        if path == "/_test/yle":
            S["yle_mode"] = (body or {}).get("tila", "ok")
            return self.send(200, {"tila": S["yle_mode"]})
        if path == "/_test/luvut":
            # 1.5: {"id": …, "luvut": [[sekunnit, nimi], …]} → Jellyfinin `Chapters`.
            b = body or {}
            with LOCK:
                S["chapters"][b["id"]] = [{"StartPositionTicks": int(t * TICKS), "Name": n, "ImageDateModified": "0001-01-01T00:00:00.0000000Z"}
                                          for t, n in b.get("luvut") or []]
            return self.send(200, {"ok": True})
        if path == "/_test/trickplay":
            # beta.49: {"id": …, "info": {...} | null, "lahde": versio (oletus id), "leveys": "320"} tai {"id": …, "raaka": {...}}.
            b = body or {}
            with LOCK:
                if "raaka" in b:
                    S["trickplay"][b["id"]] = b["raaka"]
                elif b.get("info") is None:
                    S["trickplay"].pop(b["id"], None)
                else:
                    S["trickplay"].setdefault(b["id"], {})[b.get("lahde") or b["id"]] = {b.get("leveys", "320"): b["info"]}
            return self.send(200, {"ok": True})
        if path == "/_test/segmentit":
            b = body or {}
            S["segments"][b["id"]] = b.get("items", [])
            return self.send(200, {"ok": True})
        if path == "/_test/livetv/poisto-kielto":
            S["poisto_kielto"] = bool((body or {}).get("on"))
            return self.send(200, {"ok": True})
        if path == "/_test/livetv/recording":
            rid = add_recording(**(body or {}))
            return self.send(200, {"Id": rid})
        if path == "/_test/userdata":
            # beta.22: katseluhistoria ennen tilastointia (Played, PlayCount, LastPlayedDate) profiilin käyttäjälle.
            b = body or {}
            uid = next((u["Id"] for u in S["users"].values() if u["Name"] == b["user"]), b["user"])
            with LOCK:
                udata(uid, b["id"]).update(b.get("fields") or {})
            return self.send(200, {"ok": True})
        if path == "/_test/on-refresh":
            # beta.22.1: {"lib": "Elokuvat", "id": …, "fields": {…}} tulee voimaan vasta kirjaston skannauksessa.
            # {"lib": "Sarjat", "status": "Running"} = kirjaston skannaus käynnissä.
            b = body or {}
            if "status" in b:
                S["folders"][b["lib"]]["RefreshStatus"] = b["status"]
            else:
                S["on_refresh"].append({"lib": b["lib"], "id": b["id"], "fields": b.get("fields") or {}})
            return self.send(200, {"ok": True})
        if path == "/_test/uudelleenluo":
            # 1.1: Jellyfin luo kohteen uudelleen (uusi tiedosto samaan kansioon): uusi Id, automaattinen tunnistus.
            b = body or {}
            with LOCK:
                vanha = ITEMS.pop(b["id"])
                uusi = {**vanha, "Id": gid(b["uusi"]), "Path": b.get("path", vanha.get("Path")), "ProviderIds": dict(b.get("tunnisteet") or {})}
                ITEMS[uusi["Id"]] = uusi
            return self.send(200, {"Id": uusi["Id"]})
        if path == "/_test/lisaa":
            # 1.3: uusi kohde kirjastoon ({"avain": "m9", "kentat": {...}}); Id = gid(avain).
            # 1.4: "ihmiset": [[avain, tyyppi, rooli], …] (henkilöt luodaan tarvittaessa; nimi = avain).
            b = body or {}
            with LOCK:
                for k, _t, _r in b.get("ihmiset") or []:
                    PEOPLE.setdefault(gid(k), {"Id": gid(k), "Name": k, "Type": "Person", "PremiereDate": None, "EndDate": None,
                                               "ProductionLocations": [], "Overview": "", "Tag": None})
                if b.get("ihmiset") is not None:
                    PEOPLE_OF[gid(b["avain"])] = [tuple(x) for x in b["ihmiset"]]
                add_item(Id=gid(b["avain"]), **(b.get("kentat") or {}))
            return self.send(200, {"Id": gid(b["avain"])})
        if path == "/_test/poista":
            # 1.3: kohde pois kirjastosta (esim. laadun päivitys korvasi tiedoston).
            with LOCK:
                ITEMS.pop((body or {}).get("id"), None)
            return self.send(200, {"ok": True})
        if path == "/_test/tunnistus":
            # 1.1: {"tila": "ok"|"virhe", "viive": s}
            S["tunnistus_ohjaus"] = body or {}
            return self.send(200, {"ok": True})
        if path == "/_test/patch":
            # beta.18: kohteen kenttiä (RemoteTrailers, ProviderIds) testiä varten.
            b = body or {}
            ITEMS[b["id"]].update(b.get("fields") or {})
            return self.send(200, {"ok": True})
        if path == "/_test/collection":
            # beta.17: TMDb-kokoelma (jatko-osat) annetuille elokuville.
            b = body or {}
            for iid in b.get("ids", []):
                item = ITEMS[iid]
                item["ProviderIds"] = {**(item.get("ProviderIds") or {}), "TmdbCollection": b.get("collection", "")}
            return self.send(200, {"ok": True})
        if path == "/_test/elokuvatiedosto":
            S["elokuvatiedosto"] = (body or {}).get("polku")
            return self.send(200, {"polku": S["elokuvatiedosto"]})
        if path == "/_test/microdvd":
            b = body or {}
            if b.get("on"):
                S["microdvd_items"].append(b["id"])
            elif b["id"] in S["microdvd_items"]:
                S["microdvd_items"].remove(b["id"])
            return self.send(200, {"microdvd": S["microdvd_items"]})
        if path == "/_test/remux":
            b = body or {}
            if b.get("on"):
                S["remux_items"].append(b["id"])
            elif b["id"] in S["remux_items"]:
                S["remux_items"].remove(b["id"])
            return self.send(200, {"remux": S["remux_items"]})
        if path == "/_test/julkaisut":
            b = body or {}
            if "data" in b:
                S["julkaisut"] = b["data"]
            if "status" in b:
                S["julkaisut_tila"] = b["status"]
            return self.send(200, {"haut": S["julkaisut_haut"]})
        if path == "/_test/ass":
            b = body or {}
            if b.get("on"):
                S["ass_items"].append(b["id"])
            elif b["id"] in S["ass_items"]:
                S["ass_items"].remove(b["id"])
            return self.send(200, {"ass": S["ass_items"], "fetches": S.get("ass_fetches", []), "fonts": S.get("font_fetches", []),
                                   "profiles": S.get("ass_profiles", [])})
        if path == "/_test/eac3":
            b = body or {}
            if b.get("on"):
                S["eac3_items"].append(b["id"])
            elif b["id"] in S["eac3_items"]:
                S["eac3_items"].remove(b["id"])
            return self.send(200, {"eac3": S["eac3_items"]})
        if path == "/_test/audio-only":
            b = body or {}
            if b.get("on"):
                S["audio_only_items"].append(b["id"])
            elif b["id"] in S["audio_only_items"]:
                S["audio_only_items"].remove(b["id"])
            return self.send(200, {"audio_only": S["audio_only_items"]})
        if path == "/_test/task-triggers":
            # beta.49: tehtävän ajastus kuten ennen ytimen muutosta (esim. Jellyfinin oletus).
            b = body or {}
            with LOCK:
                for t in S["tasks"]:
                    if t["Key"] == b["key"]:
                        t["Triggers"] = b["triggers"]
            return self.send(200, {"ok": True})
        if path == "/_test/media-dirs":
            # 0.9.0: mediakansioiden sisältö (kansio → alikansiot); muut /media-polut näyttävät yhden tiedoston.
            S["media_dirs"] = body or {}
            return self.send(200, S["media_dirs"])
        if path == "/_test/folder-options":
            b = body or {}
            f = S["folders"][b["name"]]
            if "TypeOptions" in b:
                f["LibraryOptions"]["TypeOptions"] = b["TypeOptions"]
            # beta.49: muut kentät (esim. EnableTrickplayImageExtraction) kuin vanhassa kirjastossa.
            f["LibraryOptions"].update(b.get("patch") or {})
            return self.send(200, f["LibraryOptions"])
        if path == "/_test/log":
            return self.send(200, S["log"][-500:])
        if path == "/_test/log/kaikki":
            # beta.49: kirjoitusten laskenta koko ajolta (viimeiset 500 eivät riitä käynnistysten vertailuun).
            return self.send(200, S["log"])
        if path == "/_test/sessions":
            b = body or {}
            if "transcode_info" in b:
                S["transcode_info"] = b["transcode_info"]
            if "other_transcode" in b:
                S["other_transcode"] = bool(b["other_transcode"])
            if "mode" in b:
                S["sessions_mode"] = b["mode"]
            return self.send(200, {"now_playing": S["now_playing"], "mode": S["sessions_mode"]})
        if path == "/_test/subtitles":
            b = body or {}
            if b.get("reset"):
                S["uploads"].clear()
                S["sidecars"].clear()
                S["upload_delay"] = 0.0
                S["upload_fail"] = False
            if "delay" in b:
                S["upload_delay"] = float(b["delay"])
            if "fail" in b:
                S["upload_fail"] = bool(b["fail"])
            if "sidecar" in b:
                S["sidecars"].setdefault(b["sidecar"]["id"], []).append(b["sidecar"]["name"])
            if b.get("reset"):
                S["hash_reads"].clear()
            if "hash_mode" in b:
                S["hash_mode"] = b["hash_mode"]
            return self.send(200, {"hash_reads": S["hash_reads"], "hash_mode": S["hash_mode"], "uploads": {k: [{"name": u["name"], "lang": u["lang"], "hi": u["hi"], "bytes": len(u["data"]),
                                                    "format": u["format"]} for u in v] for k, v in S["uploads"].items()},
                                   "sidecars": S["sidecars"], "delay": S["upload_delay"]})
        if path == "/_test/fail":
            S["fail"] = bool((body or {}).get("fail"))
            return self.send(200, {"fail": S["fail"]})
        if path == "/_test/hidas":
            S["hidas"] = {"path": body["path"].lower(), "s": float(body.get("s", 1.5)), "kertaa": int(body.get("kertaa", 1))} if body.get("path") else None
            return self.send(200, {"hidas": S["hidas"]})
        if path == "/_test/revoke-all":
            S["tokens"].clear()
            return self.send(200, {"ok": True})
        if path == "/_test/set-password":
            S["users"][body["userId"]]["Password"] = body["password"]
            return self.send(200, {"ok": True})
        return self.send(404, {})

    do_GET = do_POST = do_DELETE = do_HEAD = handle_any


if __name__ == "__main__":
    srv = ThreadingHTTPServer(("127.0.0.1", PORT), H)
    print(f"testi-Jellyfin http://127.0.0.1:{PORT}", file=sys.stderr, flush=True)
    srv.serve_forever()
