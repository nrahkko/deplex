"""Kirjasto: kappaleiden tallennus, tägit, levykuvat ja soittolistat."""
from __future__ import annotations

import os
import re
import shutil
import stat
import subprocess
import time
from pathlib import Path
from typing import Any

import requests

from . import db
from .config import config

UA = "Radiopaja/0.1 (oma kotikäyttö)"
AUDIO_EXT = {".wav", ".mp3", ".m4a", ".aac", ".flac", ".ogg", ".opus", ".webm", ".mp4"}
MIME = {
    ".mp3": "audio/mpeg",
    ".m4a": "audio/mp4",
    ".aac": "audio/aac",
    ".wav": "audio/wav",
    ".flac": "audio/flac",
    ".ogg": "audio/ogg",
    ".opus": "audio/opus",
    ".webm": "audio/webm",
    ".mp4": "audio/mp4",
}


class LibraryError(RuntimeError):
    pass


class TooShort(LibraryError):
    """Radioleike jäi niin vajaaksi, ettei sitä kannata tallentaa."""


def safe_name(text: str, limit: int = 90) -> str:
    text = re.sub(r"[\\/:*?\"<>|]+", "-", text)
    text = re.sub(r"\s*-\s*", "-", text)
    text = re.sub(r"\s+", " ", text).strip(" .-")
    return text[:limit].strip(" .-") or "nimeton"


def slug(text: str) -> str:
    text = text.lower().replace("ä", "a").replace("ö", "o").replace("å", "a")
    return re.sub(r"[^a-z0-9]+", "-", text).strip("-")


# --------------------------------------------------------------------------
# Tunnistetun kappaleen vertailu toiveeseen
# --------------------------------------------------------------------------
def norm(text: str) -> str:
    text = (text or "").lower()
    text = re.sub(r"[\(\[].*?[\)\]]", " ", text)
    text = re.sub(r"\b(feat|ft|featuring|remaster(ed)?|radio edit|live|official|video)\b\.?", " ", text)
    text = re.sub(r"[^0-9a-zäöåšžčŋđ]+", " ", text)
    return re.sub(r"\s+", " ", text).strip()


def similarity(a: str, b: str) -> float:
    """Sanaosumien pehmeä pisteytys 0..1."""
    from difflib import SequenceMatcher

    a, b = norm(a), norm(b)
    if not a or not b:
        return 0.0
    if a == b:
        return 1.0
    if a in b or b in a:
        return 0.92
    words_a, words_b = set(a.split()), set(b.split())
    overlap = len(words_a & words_b) / max(1, len(words_a | words_b))
    seq = SequenceMatcher(None, a, b).ratio()
    return max(overlap * 0.95, seq * 0.85)


def matches_wish(wish: dict, hit: dict) -> tuple[bool, str]:
    """Onko tunnistus se kappale, jota toivottiin."""
    title_need = wish.get("title") or (wish.get("query") if not wish.get("artist") else "")
    hit_title = hit.get("title", "")
    hit_artist = hit.get("artist", "")
    score = similarity(title_need, hit_title)
    threshold = 0.72 if wish.get("artist") else 0.82
    if wish.get("artist"):
        artist_score = similarity(wish["artist"], hit_artist)
        if artist_score < 0.6:
            return False, f"eri esittäjä ({hit_artist})"
        score = score * 0.75 + artist_score * 0.25
    if score < threshold:
        return False, f"eri kappale ({hit_artist} – {hit_title})"
    return True, f"osuma {score:.2f}"


# --------------------------------------------------------------------------
# Oikeudet (Deplex 0.20.1)
# --------------------------------------------------------------------------
# Mediamoottori (Jellyfin) lukee kirjastoa eri käyttäjänä ja vain luku -liitoksena. Kappaleiden pitää siksi olla
# muiden luettavissa (644) ja kansioiden avattavissa (755) prosessin umaskista riippumatta: ffmpeg, kopiointi ja
# väliaikaistiedostot luovat muuten tiedostot oikeuksilla 600, eikä moottori saa niistä kestoa eikä toistoa.
TIEDOSTO_OIKEUDET = 0o644
KANSIO_OIKEUDET = 0o755


def julkaise(path: Path, juuri: Path | None = None) -> None:
    """Kirjaston tiedosto muiden luettavaksi ja kansiot juureen asti avattaviksi (vain omat; omistaja ei vaihdu)."""
    try:
        if path.is_file() and not path.is_symlink():
            os.chmod(path, (stat.S_IMODE(path.stat().st_mode) | TIEDOSTO_OIKEUDET) & ~0o022)
        kansio = path.parent
        while juuri is not None and (kansio == juuri or juuri in kansio.parents):
            tila = kansio.stat()
            if tila.st_uid == os.getuid() and stat.S_IMODE(tila.st_mode) & KANSIO_OIKEUDET != KANSIO_OIKEUDET:
                os.chmod(kansio, stat.S_IMODE(tila.st_mode) | KANSIO_OIKEUDET)
            if kansio == juuri:
                break
            kansio = kansio.parent
    except OSError as exc:
        db.log("warn", f"Kirjaston oikeuksia ei voitu asettaa ({path.name}): {exc}")


def korjaa_oikeudet(juuri: Path | None) -> int:
    """Käynnistyksessä: korjaa kirjaston omat tiedostot (644) ja kansiot (755), joita muut eivät voi lukea.

    Vain tämän prosessin käyttäjän omistamat; omistajaa ei vaihdeta, eikä symbolisia linkkejä seurata.
    Palauttaa korjattujen määrän.
    """
    if juuri is None or not juuri.is_dir():
        return 0
    oma = os.getuid()
    korjattu = 0
    for kansio, alikansiot, tiedostot in os.walk(juuri):
        for nimi, oikeus in [(kansio, KANSIO_OIKEUDET)] + [(os.path.join(kansio, t), TIEDOSTO_OIKEUDET) for t in tiedostot]:
            try:
                tila = os.lstat(nimi)
                if stat.S_ISLNK(tila.st_mode) or tila.st_uid != oma:
                    continue
                nyt = stat.S_IMODE(tila.st_mode)
                if nyt & oikeus != oikeus:
                    os.chmod(nimi, nyt | oikeus)
                    korjattu += 1
            except OSError:
                continue
    return korjattu


# --------------------------------------------------------------------------
# Tallennus
# --------------------------------------------------------------------------
def unique_path(base: Path, suffix: str) -> Path:
    """Tiedostonimi päätteineen niin, ettei mitään olemassa olevaa korvata.

    Pääte lisätään nimen perään. `with_suffix` korvaisi kaiken viimeisen
    pisteen jälkeen, jolloin "Esittäjä ft. Toinen - Kappale" katkeaisi
    muotoon "Esittäjä ft.m4a" ja kaksi eri kappaletta voisi saada saman nimen.
    """
    candidate = base.parent / (base.name + suffix)
    number = 2
    while candidate.exists():
        candidate = base.parent / f"{base.name} ({number}){suffix}"
        number += 1
    return candidate


def encode(raw: Path, dest_base: Path) -> Path:
    """Muunna nauhoitus jaettavaksi tiedostoksi."""
    fmt = str(config.get("capture_format") or "m4a")
    if fmt == "wav" and raw.suffix.lower() == ".wav":
        dest = unique_path(dest_base, ".wav")
        shutil.copyfile(raw, dest)
        return dest
    if raw.suffix.lower() == ".m4a" and fmt != "mp3":
        # valmiiksi pakattu m4a (netistä ladattu): toinen pakkauskierros vain heikentäisi ääntä
        dest = unique_path(dest_base, ".m4a")
        shutil.copyfile(raw, dest)
        return dest
    if fmt == "mp3":
        dest = unique_path(dest_base, ".mp3")
        codec = ["-c:a", "libmp3lame", "-b:a", "192k"]
    else:
        dest = unique_path(dest_base, ".m4a")
        codec = ["-c:a", "aac", "-b:a", "192k", "-movflags", "+faststart"]
    proc = subprocess.run(
        ["ffmpeg", "-v", "error", "-nostdin", "-i", str(raw), "-y", *codec, str(dest)],
        capture_output=True, timeout=600,
    )
    if proc.returncode != 0 or not dest.exists() or dest.stat().st_size == 0:
        dest.unlink(missing_ok=True)
        dest = unique_path(dest_base, raw.suffix or ".wav")
        shutil.copyfile(raw, dest)
    return dest


def write_tags(path: Path, meta: dict[str, Any]) -> None:
    """Kirjoita tägit. WAV:lle ID3, muille formaateille natiivi tägi."""
    try:
        from mutagen import File as MutagenFile
        from mutagen.id3 import ID3, TIT2, TPE1, TALB, TDRC, TRCK, APIC

        if path.suffix.lower() == ".wav":
            try:
                tags = ID3(str(path))
            except Exception:
                tags = ID3()
            tags.add(TIT2(encoding=3, text=meta.get("title", "")))
            tags.add(TPE1(encoding=3, text=meta.get("artist", "")))
            if meta.get("album"):
                tags.add(TALB(encoding=3, text=meta["album"]))
            if meta.get("year"):
                tags.add(TDRC(encoding=3, text=str(meta["year"])))
            tags.add(TRCK(encoding=3, text="1"))
            if meta.get("cover"):
                tags.add(APIC(encoding=3, mime="image/jpeg", type=3, desc="Cover", data=meta["cover"]))
            tags.save(str(path), v2_version=3, v1=2)
            return
        audio = MutagenFile(str(path), easy=True)
        if audio is None:
            return
        for key, field in (("title", "title"), ("artist", "artist"), ("albumartist", "artist"),
                           ("album", "album")):
            if meta.get(field):
                audio[key] = [meta[field]]
        if meta.get("year"):
            audio["date"] = [str(meta["year"])]
        audio.save()
        if meta.get("cover"):
            from mutagen.id3 import ID3, APIC
            from mutagen.mp4 import MP4

            if path.suffix.lower() in (".m4a", ".mp4"):
                mp4 = MP4(str(path))
                mp4["covr"] = [meta["cover"]]
                mp4.save()
            else:
                try:
                    tags = ID3(str(path))
                except Exception:
                    tags = ID3()
                tags.add(APIC(encoding=3, mime="image/jpeg", type=3, desc="Cover", data=meta["cover"]))
                tags.save(str(path))
    except Exception as exc:  # tägit eivät ole kriittisiä
        db.log("warn", f"Tägien kirjoitus epäonnistui: {exc}")


def fetch_cover(artist: str, title: str) -> tuple[bytes, dict]:
    """Hae kansikuva ja lisätiedot iTunes-haulla."""
    empty: dict[str, Any] = {}
    if not artist or not title:
        return b"", empty
    try:
        res = requests.get(
            "https://itunes.apple.com/search",
            params={"term": f"{artist} {title}", "media": "music", "entity": "song", "limit": 5},
            headers={"User-Agent": UA},
            timeout=15,
        )
        results = res.json().get("results") or []
    except (requests.RequestException, ValueError):
        return b"", empty
    best = None
    best_score = 0.0
    for item in results:
        score = similarity(f"{artist} {title}", f"{item.get('artistName','')} {item.get('trackName','')}")
        if score > best_score:
            best, best_score = item, score
    if not best or best_score < 0.6:
        return b"", empty
    sure = best_score > 0.75
    # Kappaleen tunnetut kestot radioleikkeen laatutarkistusta varten. Samasta
    # kappaleesta on usein monta versiota (radio edit, albumi, live), joten
    # talteen otetaan varmojen osumien lyhin ja pisin.
    known = [
        float(item.get("trackTimeMillis") or 0) / 1000.0
        for item in results
        if similarity(f"{artist} {title}", f"{item.get('artistName','')} {item.get('trackName','')}") > 0.75
    ]
    known = [seconds for seconds in known if seconds > 0]
    info = {
        "album": best.get("collectionName", "") if sure else "",
        "year": (best.get("releaseDate") or "")[:4] if sure else "",
        "seconds": float(best.get("trackTimeMillis") or 0) / 1000.0 if sure else 0.0,
        "seconds_min": min(known) if known else 0.0,
        "seconds_max": max(known) if known else 0.0,
        "explicit": bool(sure and best.get("trackExplicitness") == "explicit"),
    }
    artwork = best.get("artworkUrl100", "")
    if not artwork:
        return b"", info
    try:
        image = requests.get(artwork.replace("100x100", "600x600"), headers={"User-Agent": UA}, timeout=20)
        if image.ok and len(image.content) > 2000:
            return image.content, info
    except requests.RequestException:
        pass
    return b"", info


def already_have(artist: str, title: str) -> dict | None:
    for track in db.rows("SELECT * FROM tracks"):
        if similarity(f"{artist} {title}", f"{track['artist']} {track['title']}") > 0.9:
            return track
    return None


SHORT_RATIO = 0.6    # tätä pienempi osuus kappaleen lyhimmästä versiosta on katkennut leike
REVIEW_RATIO = 0.8   # tämän alle jäävä kelpaa, mutta merkitään tarkistettavaksi
LONG_RATIO = 1.15    # tätä pidemmässä leikkeessä on luultavasti muutakin kuin kappale
LONG_SLACK = 15.0    # sekunteja, jotka ylitys saa lisäksi olla


def judge_length(seconds: float, ref_min: float, ref_max: float = 0.0) -> tuple[str, str]:
    """Arvioi radioleikkeen kesto: (ok | review | short, selitys).

    `ref_min` ja `ref_max` ovat kappaleen tunnettujen versioiden lyhin ja pisin
    kesto (0 = ei tiedossa). Radiossa juontaja puhuu alun päälle ja kappaleet
    häivytetään ristiin, joten leike voi jäädä kesken tai jatkua seuraavaan
    ohjelmaan. Selvästi vajaata ei tallenneta: parempi odottaa seuraavaa
    soittokertaa. Pitkää leikettä ei lyhennetä itse (vertailuversio voi olla
    väärä), se vain merkitään tarkistettavaksi.
    """
    if seconds <= 0:
        return "ok", ""  # kestoa ei saatu mitattua: ei päätellä mitään
    if ref_min <= 0:
        if seconds < float(config.get("min_song_seconds")):
            return "short", f"leike jäi vajaaksi ({seconds:.0f} s)"
        return "ok", ""
    ref_max = max(ref_max, ref_min)
    if seconds < SHORT_RATIO * ref_min:
        return "short", f"leike jäi vajaaksi ({seconds:.0f} s, kappale {ref_min:.0f} s)"
    if seconds < REVIEW_RATIO * ref_min:
        return "review", f"lyhyt leike ({seconds:.0f} s, kappale {ref_min:.0f} s)"
    if seconds > LONG_RATIO * ref_max + LONG_SLACK:
        return "review", f"pitkä leike ({seconds:.0f} s, kappale {ref_max:.0f} s)"
    return "ok", ""


def check_capture(raw: Path, info: dict) -> str:
    """Radioleikkeen laatutarkistus. Palauttaa huomion tai nostaa TooShort."""
    from .radio import audio_seconds

    ref_min = float(info.get("seconds_min") or info.get("seconds") or 0)
    ref_max = float(info.get("seconds_max") or info.get("seconds") or 0)
    verdict, note = judge_length(audio_seconds(str(raw)), ref_min, ref_max)
    if verdict == "short":
        raw.unlink(missing_ok=True)
        raise TooShort(note)
    return note


def target_base(artist: str, title: str, source_kind: str) -> Path:
    """Minne kappale tallennetaan (ilman päätettä).

    Kun `library_dir` on asetettu (esim. mediapalvelimen musiikkikansio), kaikki
    kappaleet menevät sinne esittäjän mukaisiin kansioihin. Muuten vanha jako:
    radiosta leikatut `tracks/`, ladatut `downloads/`.
    """
    name = safe_name(artist + " - " + title if artist else title)
    root = config.library_dir
    if root:
        folder = root / safe_name(artist or "Tuntematon esittäjä", 60)
        folder.mkdir(parents=True, exist_ok=True)
        julkaise(folder / ".", root)  # kansio 755 (umaskista riippumatta)
        return folder / name
    return (config.track_dir if source_kind == "radio" else config.download_dir) / name


def save_track(
    raw: Path,
    *,
    title: str,
    artist: str,
    source_channel: str = "",
    source_kind: str = "radio",
    wish_id: int | None = None,
    keep_raw: bool = False,
) -> dict:
    """Siirrä nauhoitus kirjastoon tägitettynä. Palauttaa kappaletietueen.

    Radioleike tarkistetaan ensin: selvästi vajaa leike nostaa TooShort-virheen
    eikä päädy kirjastoon.
    """
    info: dict[str, Any] = {}
    review = ""
    if not config.get("library"):
        # kirjasto pois: jätä tiedosto kansioon tagittomana
        dest = unique_path(config.download_dir / f"{safe_name(artist)} - {safe_name(title)}", raw.suffix)
        shutil.move(str(raw), dest)
    else:
        cover, info = fetch_cover(artist, title)
        if source_kind == "radio" and config.get("quality_check"):
            review = check_capture(raw, info)
        dest = encode(raw, target_base(artist, title, source_kind))
        write_tags(
            dest,
            {"title": title, "artist": artist, "album": info.get("album", ""),
             "year": info.get("year", ""), "cover": cover},
        )
        julkaise(dest, config.library_dir)  # 0.20.1: moottori lukee kirjastoa eri käyttäjänä
        if not keep_raw:
            raw.unlink(missing_ok=True)
        else:
            shutil.move(str(raw), config.path_for("raw") / raw.name)

    duration = 0.0
    try:
        from .radio import audio_seconds

        duration = audio_seconds(str(dest))
    except Exception:
        pass
    try:
        rel = str(dest.relative_to(config.data_dir))
    except ValueError:
        rel = str(dest)
    track_id = db.execute(
        "INSERT INTO tracks (title, artist, album, year, duration, rel_path, source_channel, source_kind, "
        "wish_id, size, has_cover, created_at, explicit, ref_duration, review) "
        "VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
        (title, artist, info.get("album", ""), info.get("year", ""), duration, rel, source_channel,
         source_kind, wish_id, dest.stat().st_size if dest.exists() else 0,
         1 if config.get("library") else 0, time.time(),
         1 if info.get("explicit") else 0, float(info.get("seconds") or 0), review),
    )
    return db.one("SELECT * FROM tracks WHERE id = ?", (track_id,)) or {}


def track_path(track: dict) -> Path:
    path = Path(track["rel_path"])
    if not path.is_absolute():
        path = config.data_dir / path
    if not path.exists():
        raise LibraryError("Tiedostoa ei löytynyt")
    return path


def mime_for(path: Path) -> str:
    return MIME.get(path.suffix.lower(), "application/octet-stream")
