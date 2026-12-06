"""Radiovirran luku, nyt soi -tieto, kanavahaku ja kappaleen nauhoitus.

Kaikki verkkoliikenne kulkee täältä. Nauhoitusalue (StreamReader) pitää
pyörivää puskuria, jotta kappale voidaan leikata alusta asti sen jälkeen kun
tunnistus on varmistunut.
"""
from __future__ import annotations

import collections
import json
import re
import subprocess
import threading
import time
from pathlib import Path
from typing import Iterator

import requests

from .config import config
from . import db

UA = "Radiopaja/0.2"
# radio-browserin hakurojapinta hylkää 502:lla UA:n, jossa on ääkkösiä
SEARCH_UA = "Radiopaja/0.1"
ICY_METAINT_MAX = 65536


# Kutsutaan, kun kanavalla vaihtuu kappale: (lukija, tieto, lähde). Toiveiden
# käsittely kytkee tähän nauhoituksen käynnistyksen (ks. main.startup).
on_title_change = None


def user_agent() -> str:
    """Tunniste radioasemille. Yhteystieto tulee asetuksesta, ei koodista."""
    contact = str(config.get("contact") or "").strip()
    return f"{UA} ({contact})" if contact else UA


class RadioError(RuntimeError):
    pass


# --------------------------------------------------------------------------
# Kanavahaku (radio-browser, useita peilejä)
# --------------------------------------------------------------------------
# radio-browserin peilipalvelimet vaihtelevat; kuollut peili ohitetaan ja
# viimeisenä yritetään kuormantasaajaa, joka valitsee elossa olevan solmun.
MIRRORS = (
    "https://de1.api.radio-browser.info",
    "https://de2.api.radio-browser.info",
    "https://all.api.radio-browser.info",
)


def _query(term_key: str, term: str, limit: int, country: str) -> list[dict]:
    params = {
        "limit": limit,
        "hidebroken": "true",
        "order": "votes",
        "reverse": "true",
    }
    if country:
        params["countrycode"] = country.upper()
    params[term_key] = term
    path = "/json/stations/search"
    last: Exception | None = None
    for mirror in MIRRORS:
        try:
            res = requests.get(mirror + path, params=params, headers={"User-Agent": SEARCH_UA}, timeout=12)
            res.raise_for_status()
            found = res.json()
            return [normalise_station(s) for s in found if s.get("url_resolved")]
        except (requests.RequestException, ValueError) as exc:
            last = exc
    raise RadioError(f"Kanavahaku ei vastannut: {last}")


def search_stations(term: str, limit: int = 40, country: str = "") -> list[dict]:
    """Haku kanavan nimellä ja lisäksi genremerkinnöillä.

    Pelkkä nimihaku ei löydä kanavia, joiden nimi ei sisällä lajityyppiä
    (esim. "jazz"), joten hakutulos täydennetään merkintähaulla. Nimiosumat
    pidetään ensin, koska ne ovat tarkempia.
    """
    by_name = _query("name", term, limit, country)
    if len(by_name) >= limit:
        return by_name
    seen = {s["url"] for s in by_name}
    extra: list[dict] = []
    try:
        extra = [s for s in _query("tagList", term, limit, country) if s["url"] not in seen]
    except RadioError:
        if not by_name:
            raise
    return (by_name + extra)[:limit]


def normalise_station(station: dict) -> dict:
    tags = [t.strip() for t in (station.get("tags") or "").split(",") if t.strip()]
    return {
        "name": station.get("name") or "Nimetön kanava",
        "url": station["url_resolved"],
        "genre": ", ".join(tags[:3]),
        "country": station.get("country") or "",
        "votes": station.get("votes", 0),
        "bitrate": station.get("bitrate", 0),
        "codec": station.get("codec", ""),
        "homepage": station.get("homepage", ""),
    }


def probe_stream(url: str, seconds: float = 4.0) -> dict:
    """Nopea tarkistus: saadaanko virta auki ja onko siinä ääntä."""
    started = time.time()
    received = 0
    meta: dict = {}
    try:
        reader = StreamReader(url, want_meta=True)
        reader.open()
        try:
            for chunk, icy in reader.chunks(timeout=8):
                received += len(chunk)
                if icy:
                    meta.update(icy)
                if time.time() - started > seconds or received > 400_000:
                    break
        finally:
            reader.close()
    except RadioError as exc:
        return {"ok": False, "error": str(exc), "bytes": received}
    if received > 8_000:
        return {"ok": True, "bytes": received, "meta": meta, "error": ""}
    return {"ok": False, "bytes": received, "meta": meta,
            "error": "Ei ääntä" if not received else f"Ääntä tuli vain {received} tavua"}


# --------------------------------------------------------------------------
# ICY-metatietojen jäsennys
# --------------------------------------------------------------------------
def parse_icy_meta(block: bytes) -> dict:
    try:
        text = block.decode("utf-8")
    except UnicodeDecodeError:
        text = block.decode("latin-1", "replace")
    text = text.strip("\x00").strip()
    out: dict = {}
    if not text:
        return out
    for part in text.split(";"):
        if "=" not in part:
            continue
        key, _, value = part.partition("=")
        key = key.strip().lower()
        value = value.strip().strip("'\"")
        if key and value:
            out[key] = value
    title = out.get("streamtitle", "")
    if title:
        out["title"] = clean_meta_title(title)
        artist, _, song = out["title"].partition(" - ")
        if song:
            out["artist"], out["song"] = artist.strip(), song.strip()
        else:
            out["song"] = out["title"].strip()
    return out


def _entity(code: str) -> str:
    try:
        char = chr(int(code))
    except (ValueError, OverflowError):
        return ""
    # zero-width -merkit ja pehmeä tavutus ovat otsikossa pelkkää kohinaa
    return "" if char in "\u200b\u200c\u200d\ufeff\u00ad" else char


def clean_meta_title(raw: str) -> str:
    text = re.sub(r"\s+", " ", raw).strip()
    # HTML-entiteetit: jotkut kanavat lähettävät "&#8203;" tai "&amp;" raakana
    text = re.sub(r"&#(\d{2,5});?", lambda m: _entity(m.group(1)), text)
    text = text.replace("&amp;", "&").replace("&quot;", '"').replace("&apos;", "'")
    text = text.replace("&lt;", "<").replace("&gt;", ">").replace("&nbsp;", " ")
    text = re.sub(r"\s+", " ", text).strip()
    # "LIVE", kellonajat ja kanavatunnukset pois
    text = re.sub(r"^\[?(\d{1,2}[:.]\d{2})\]?\s*", "", text)
    for junk in ("(live)", "[live]", " - live", "(radio edit) "):
        text = re.sub(re.escape(junk), " ", text, flags=re.I)
    # "Musiikkia, nu spelas Artist - Kappale" (Sisuradio): etuliite pois, jotta
    # esittäjäksi ei jää koko lausetta.
    text = re.sub(
        r"^(musiikkia,\s*)?(nu spelas|musik,\s*nu spelas|now playing|spelas nu)\s*:?\s*",
        "", text, flags=re.I,
    )
    # Sama keskellä otsikkoa: "Metal Perkele!, nu spelas Confess | George Kollias - Slaughterhouse"
    # kertoo edellisen kappaleen ja vasta "nu spelas" -kohdan jälkeen alkaa soiva kappale.
    text = re.sub(
        r"^.*?\b(?:nu spelas|musik, nu spelas|now playing)\b\s*:?\s*",
        "", text, flags=re.I,
    )
    # "Albumi | Esittäjä - Kappale": putkiosan jälkeinen osa on se, joka soi
    if "|" in text:
        tail = text.rsplit("|", 1)[-1].strip()
        if " - " in tail:
            text = tail
    return text.strip(" -\u2013")


class StreamReader:
    """Lukee ICY-virran ja erottaa metatiedot audiosta."""

    def __init__(self, url: str, want_meta: bool = True) -> None:
        self.url = url
        self.want_meta = want_meta
        self.response: requests.Response | None = None
        self.metaint = 0
        self._session = requests.Session()
        self._buf = bytearray()
        # HLS (m3u8) ei ole tavuvirta: se luetaan ffmpegillä, joka hoitaa
        # soittolistan, palaset ja niiden latauksen.
        self.hls = ".m3u8" in url.lower()
        self._proc: subprocess.Popen | None = None
        self._last_data = time.time()

    def open(self) -> None:
        if self.hls:
            self._open_hls()
            return
        headers = {"User-Agent": user_agent(), "Connection": "close"}
        if self.want_meta:
            headers["Icy-MetaData"] = "1"
        try:
            self.response = self._session.get(
                self.url, headers=headers, stream=True, timeout=(8, 25), allow_redirects=True
            )
            self.response.raise_for_status()
        except requests.RequestException as exc:
            raise RadioError(f"Virta ei auennut: {exc}") from exc
        if self.want_meta:
            raw = self.response.headers.get("icy-metaint", "0")
            try:
                self.metaint = min(int(raw), ICY_METAINT_MAX)
            except ValueError:
                self.metaint = 0

    def content_type(self) -> str:
        """Selaimelle välitettävän äänen tyyppi (0.3: live-kuuntelu). HLS puretaan ADTS-AAC:ksi."""
        if self.hls:
            return "audio/aac"
        raw = (self.response.headers.get("content-type", "") if self.response is not None else "").lower()
        if "ogg" in raw:
            return "audio/ogg"
        if "aac" in raw or "mp4" in raw:
            return "audio/aac"
        return "audio/mpeg"

    def close(self) -> None:
        if self._proc is not None:
            try:
                self._proc.kill()
                self._proc.wait(timeout=5)
            except Exception:
                pass
        if self.response is not None:
            try:
                self.response.close()
            except Exception:
                pass
        self._session.close()

    def _open_hls(self) -> None:
        # ffmpeg purkaa soittolistan ja tuottaa raakaa AAC:ta putkeen
        try:
            self._proc = subprocess.Popen(
                ["ffmpeg", "-v", "error", "-nostdin", "-user_agent", SEARCH_UA,
                 "-i", self.url, "-vn", "-c:a", "copy", "-f", "adts", "pipe:1"],
                stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
            )
        except OSError as exc:
            raise RadioError(f"Virta ei auennut: {exc}") from exc
        self._last_data = time.time()
        threading.Thread(target=self._hls_watch, name="hls-watch", daemon=True).start()

    def _hls_watch(self) -> None:
        """Tapa jumittunut ffmpeg.

        Palvelin voi lopettaa palasten jakamisen niin, ettei prosessi kuole:
        putken luku ei silloin palaa koskaan eikä kanava palaudu itsestään.
        """
        while self._proc is not None and self._proc.poll() is None:
            time.sleep(2)
            if time.time() - self._last_data > HLS_STALL_SECONDS:
                self._proc.kill()
                return

    def chunks(self, timeout: float = 25) -> Iterator[tuple[bytes, dict]]:
        """Tuottaa (audio, metadata) -pareja. Metatietolohkot riisutaan tarkasti."""
        if self.hls:
            yield from self._hls_chunks()
            return
        if self.response is None:
            raise RadioError("Virtaa ei ole avattu")
        audio_left = self.metaint if self.metaint else None
        meta_left = 0
        meta_buf = bytearray()
        for raw in self.response.iter_content(4096):
            if not raw:
                continue
            index = 0
            while index < len(raw):
                if audio_left is None:
                    yield raw[index:], {}
                    index = len(raw)
                    continue
                if audio_left > 0:
                    take = min(audio_left, len(raw) - index)
                    audio_left -= take
                    yield raw[index : index + take], {}
                    index += take
                    continue
                # äänilohko lopussa: seuraava tavu on metatietolohkon pituus
                if meta_left == 0:
                    meta_left = raw[index] * 16
                    index += 1
                    if meta_left == 0:
                        audio_left = self.metaint
                    continue
                take = min(meta_left, len(raw) - index)
                meta_buf.extend(raw[index : index + take])
                meta_left -= take
                index += take
                if meta_left == 0:
                    meta = parse_icy_meta(bytes(meta_buf))
                    meta_buf.clear()
                    audio_left = self.metaint
                    if meta:
                        yield b"", meta

    def _hls_chunks(self) -> Iterator[tuple[bytes, dict]]:
        if self._proc is None or self._proc.stdout is None:
            raise RadioError("Virtaa ei ole avattu")
        while True:
            # putken luku jämähtää, jos ffmpeg lopettaa palasten lataamisen
            # mutta jää eloon: aikakatkaisu antaa uuden yrityksen aikaa.
            data = self._proc.stdout.read(8192)
            if not data:
                break
            self._last_data = time.time()
            yield data, {}


# --------------------------------------------------------------------------
# Äänen käsittely
# --------------------------------------------------------------------------
def decode_pcm(data: bytes, sample_rate: int = 8000) -> bytes:
    """Dekoodaa pakattu audio raa'aksi mono-PCM:ksi hiljaisuuden etsintää varten."""
    if not data:
        return b""
    hint = guess_format(data)
    proc = subprocess.run(
        [
            "ffmpeg", "-v", "error", "-nostdin", "-fflags", "+discardcorrupt", "-err_detect", "ignore_err",
            *(["-f", hint] if hint else []), "-i", "pipe:0",
            "-f", "s16le", "-acodec", "pcm_s16le", "-ac", "1", "-ar", str(sample_rate),
            "pipe:1",
        ],
        input=data, capture_output=True, timeout=120,
    )
    return proc.stdout


def frame_db(pcm: bytes, sample_rate: int = 8000, frame_ms: int = 100) -> list[float]:
    """PCM:n lohkoittainen äänentaso dBFS:nä (0 = täysi asteikko)."""
    import array
    import math

    samples = array.array("h")
    samples.frombytes(pcm[: len(pcm) // 2 * 2])
    step = sample_rate * frame_ms // 1000
    out: list[float] = []
    for start in range(0, len(samples), step):
        block = samples[start : start + step]
        if not block:
            break
        energy = sum(s * s for s in block) / len(block)
        out.append(10 * math.log10(energy / (32768 ** 2) + 1e-12))
    return out


def find_quiet(pcm: bytes, minimum: float = 1.2, threshold: float = -45.0) -> list[tuple[float, float]]:
    """Palauttaa (alku, loppu) -sekvenssit sekunteina jaksoista, jotka ovat hiljaisia."""
    frames = frame_db(pcm)
    spans: list[tuple[float, float]] = []
    run_start: int | None = None
    for index, level in enumerate(frames):
        quiet = level < threshold
        if quiet and run_start is None:
            run_start = index
        elif not quiet and run_start is not None:
            if (index - run_start) * 0.1 >= minimum:
                spans.append((run_start * 0.1, index * 0.1))
            run_start = None
    if run_start is not None and (len(frames) - run_start) * 0.1 >= minimum:
        spans.append((run_start * 0.1, len(frames) * 0.1))
    return spans


def guess_format(data: bytes) -> str | None:
    """Arvaa pakattu äänimuoto tavujonon alusta.

    Osa virroista aloittaa lähetyksen tunnistetekstillä ("enc v1.00.VSMP3"),
    jota ffmpeg ei osaa päätellä putkesta luettuna. Leikkaus ei myöskään osu
    kehyksen alkuun, joten synkronointitavua etsitään hieman pidemmältä.
    """
    head = data[:2048]
    if b"VSMP3" in data[:1024]:
        return "mp3"
    if head.startswith(b"ID3"):
        return "mp3"
    # AAC:n ADTS-synkki on 0xFFF1/0xFFF9. Satunnainen 0xFF sitä ennen ei saa
    # johtaa mp3-arvaukseen, joten AAC-kuvio etsitään ensin koko palasta.
    for index in range(len(head) - 1):
        if head[index] == 0xFF and head[index + 1] in (0xF1, 0xF9):
            return "aac"
    for index in range(len(head) - 1):
        first, second = head[index], head[index + 1]
        if first != 0xFF or second & 0xE0 != 0xE0:
            continue
        return "mp3" if second & 0x06 else "aac"
    return None


def to_wav(data: bytes, path, fmt: str | None = None,
           channels: int = 2, sample_rate: int = 44100) -> float:
    """Kirjoittaa nauhoitetun audion WAV-tiedostoksi, palauttaa kesto sekunteina.

    Lyhyet tunnistusnäytteet voi kirjoittaa monoina ja matalammalla taajuudella:
    Shazam tunnistaa ne yhtä hyvin ja tiedostot ovat neljäsosan kooltaan.
    """
    if not data:
        raise RadioError("Ei ääntä kirjoitettavaksi")
    out = Path(path)
    hint = fmt or guess_format(data)
    error = b""
    # puskurista leikattu ikkuna alkaa usein kesken kehystä: ohita rikkinäinen alku
    # ja kokeile tarvittaessa ilman muotovihjettä, jos arvaus osui väärään koodekkiin.
    attempts = [hint] if hint else []
    # Väärä vihje tai tunnistamaton alku: kokeile myös muita muotoja eksplisiittisesti,
    # koska putkesta luettuna ffmpeg ei aina osaa päätellä muotoa itse.
    for extra in (None, "aac", "mp3"):
        if extra not in attempts:
            attempts.append(extra)
    for attempt in attempts:
        proc = subprocess.run(
            ["ffmpeg", "-v", "error", "-nostdin", "-fflags", "+discardcorrupt",
             "-err_detect", "ignore_err",
             *(["-f", attempt] if attempt else []), "-i", "pipe:0",
             "-y", "-ac", str(channels), "-ar", str(sample_rate), "-c:a", "pcm_s16le", str(out)],
            input=data, capture_output=True, timeout=300,
        )
        error = proc.stderr
        seconds = audio_seconds(str(out)) if out.exists() else 0.0
        if seconds >= 0.2:
            return seconds
    out.unlink(missing_ok=True)
    raise RadioError(f"WAV-kirjoitus epäonnistui: {error.decode(errors='replace')[:200]}")


def audio_seconds(path: str) -> float:
    proc = subprocess.run(
        ["ffprobe", "-v", "error", "-show_entries", "format=duration", "-of", "json", path],
        capture_output=True, timeout=60,
    )
    try:
        return float(json.loads(proc.stdout)["format"]["duration"])
    except (KeyError, ValueError, json.JSONDecodeError):
        return 0.0


class StreamBuffer:
    """Pyörivä äänipuskuri kanavalta (aikaleimattu, pituus rajoitettu)."""

    def __init__(self, keep_seconds: float = 480) -> None:
        self.keep_seconds = keep_seconds
        self.items: collections.deque = collections.deque()
        self.lock = threading.Lock()
        self.total = 0

    def push(self, ts: float, data: bytes) -> None:
        with self.lock:
            self.items.append((ts, data))
            self.total += len(data)
            cutoff = ts - self.keep_seconds
            while self.items and self.items[0][0] < cutoff:
                self.total -= len(self.items.popleft()[1])

    def slice(self, start: float, end: float) -> bytes:
        with self.lock:
            return b"".join(data for ts, data in self.items if start <= ts <= end)

    def oldest(self) -> float:
        with self.lock:
            return self.items[0][0] if self.items else time.time()

    def newest(self) -> float:
        with self.lock:
            return self.items[-1][0] if self.items else 0.0

    def clipless_start(self) -> float:
        """Ensimmäinen aika, josta alkaen puskurissa on täysi hiljaisuus ennen kohtaa."""
        return self.oldest()


HLS_STALL_SECONDS = 20.0  # näin kauan HLS-virran hiljaisuus on jumia
META_SHOWN_FOR = 300.0  # sekunteja: näin kauan tunnistus näytetään kanavan tiedoissa


class ChannelTap:
    """Yksi kanavalukija: puskuri, tuore nyt-soi -tieto ja tila."""

    def __init__(self, channel: dict) -> None:
        self.channel = channel
        self.buffer = StreamBuffer()
        self.state = "idle"
        self.error = ""
        self.connected_at = 0.0
        self.meta_ts = 0.0
        self.meta_written = 0.0
        self.last_meta: dict = {}
        self.meta_source = ""   # "icy" = kanavan oma tieto, "shazam" = tunnistettu
        self._stop = threading.Event()
        self._thread: threading.Thread | None = None
        self._reader: StreamReader | None = None

    @property
    def channel_id(self) -> int:
        return int(self.channel["id"])

    def start(self) -> None:
        if self._thread and self._thread.is_alive():
            return
        self._stop.clear()
        self._thread = threading.Thread(target=self._loop, name=f"tap-{self.channel_id}", daemon=True)
        self._thread.start()

    def stop(self) -> None:
        self._stop.set()
        if self._thread:
            self._thread.join(timeout=8)
        self.state = "idle"

    def halt(self) -> None:
        """Pysäytä odottamatta: yhteys suljetaan, ja lukusäie päättyy itse.

        Kun kuuntelun tarve loppuu, kaikki kanavat pysäytetään kerralla;
        jokaisen säikeen odottaminen vuorotellen kestäisi minuutteja.
        """
        self._stop.set()
        reader = self._reader
        if reader is not None:
            try:
                reader.close()
            except Exception:
                pass
        self.state = "idle"

    def _loop(self) -> None:
        backoff = 2
        while not self._stop.is_set():
            reader = StreamReader(self.channel["url"])
            self._reader = reader
            try:
                self.state = "connecting"
                reader.open()
                self.state = "live"
                self.error = ""
                self.connected_at = time.time()
                for chunk, meta in reader.chunks():
                    if self._stop.is_set():
                        break
                    if chunk:
                        self.buffer.push(time.time(), chunk)
                    if meta:
                        self._store_meta(meta)
                self.error = "Virta päättyi"
            except RadioError as exc:
                self.error = str(exc)
            except Exception as exc:  # verkko voi katketa miten vain
                self.error = f"{type(exc).__name__}: {exc}"
            finally:
                reader.close()
            if self._stop.is_set():
                break
            self.state = "retrying"
            self._stop.wait(backoff)
            backoff = min(backoff * 2, 30)

    def _strip_channel_prefix(self, meta: dict) -> dict:
        """Poista otsikon perästä kanavan oma nimi.

        Osa kanavista liittää ICY-metatietoon oman tunnuksensa, esimerkiksi
        "Kaaosradio 24h Su Hard Techno/ Trance Freeform - Artisti - Kappale".
        Ilman siivousta esittäjäksi jää koko tunnus.
        """
        name = (self.channel.get("name") or "").strip()
        title = meta.get("title", "")
        if len(name) < 4 or not title.lower().startswith(name.lower()):
            return meta
        rest = title[len(name):]
        # Tunnuksen pitää päättyä sanarajaan: "Testi - kappale" ei ole "Testiartisti - kappale"
        if rest and rest[0] not in " -:|\u2013":
            return meta
        rest = rest.lstrip(" -:|\u2013")
        parts = rest.split(" - ")
        # Tunnuksen perässä voi olla myös kanavan kuvaus ("24h Su Hard Techno")
        while len(parts) > 2 and ("24h" in parts[0].lower() or name.lower() in parts[0].lower()):
            parts.pop(0)
        if not "".join(parts).strip():
            return meta
        if len(parts) == 1:
            artist, song = "", parts[0]
        else:
            artist, song = parts[0], " - ".join(parts[1:])
        return {**meta, "title": " - ".join(parts).strip(),
                "artist": artist.strip(), "song": song.strip()}

    def _store_meta(self, meta: dict, source: str = "icy") -> None:
        meta = self._strip_channel_prefix(meta)
        title = meta.get("title", "")
        if not title:
            return
        self.meta_ts = time.time()
        self.meta_source = source
        same = title == self.last_meta.get("title")
        self.last_meta = meta
        if same and self.meta_ts - self.meta_written < 15:
            return  # sama kappale: riittää, että aikaleima pysyy tuoreena
        self.meta_written = self.meta_ts
        db.execute(
            "INSERT INTO nowplaying (channel_id, raw, title, artist, source, updated_at) VALUES (?,?,?,?,?,?) "
            "ON CONFLICT(channel_id) DO UPDATE SET raw=excluded.raw, title=excluded.title, "
            "artist=excluded.artist, source=excluded.source, updated_at=excluded.updated_at",
            (self.channel_id, title, meta.get("song", title), meta.get("artist", ""), source, self.meta_ts),
        )
        if not same and on_title_change:
            try:
                on_title_change(self, meta, source)
            except Exception:  # lukija ei saa kaatua kuuntelijan virheeseen
                pass

    def recent_meta(self, max_age: float = 120) -> dict:
        if self.last_meta and time.time() - self.meta_ts <= max_age:
            return self.last_meta
        return {}

    def snapshot(self) -> dict:
        return {
            "channel_id": self.channel_id,
            "state": self.state,
            "error": self.error,
            "buffered_seconds": round(self.buffer.newest() - self.buffer.oldest(), 1)
            if self.buffer.newest()
            else 0,
            "meta": self.recent_meta(META_SHOWN_FOR),
            "meta_age": round(time.time() - self.meta_ts, 1) if self.last_meta else None,
            "meta_source": self.meta_source,
        }
