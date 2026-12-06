"""Kappaleen tunnistus (Shazam) ja kappaleen alkuhetken arvio.

Tunnistus antaa osuman lisäksi kappaleen sisäisen sijainnin (`song_offset`).
Kun näyte otetaan hetkellä T ja sijainti kappaleessa on P, kappale alkoi
ajassa T - P. Yksi näyte riittää arvioon, toinen vahvistaa sen.

Shazam rajoittaa pyyntöjä ja sormenjäljen laskenta estää tapahtumasilmukan,
joten kaikki kutsut kulkevat yhden työsäikeen jonon kautta tasaisella tahdilla.
"""
from __future__ import annotations

import asyncio
import queue
import threading
import time
from pathlib import Path
from typing import Any

from . import radio

MIN_INTERVAL = 1.0      # vähimmäisväli kutsujen välissä
WINDOW = 62.0           # Shazamin ikkuna sekunteina
BURST = 3               # kutsuja per ikkuna
MAX_SKEW = 1e-3         # hylkää ajallisesti tai taajuudellisesti vinot osumat
JOB_TIMEOUT = 200.0     # toive saa odottaa kauemmin kuin seuranta
MONITOR_TIMEOUT = 75.0  # seurannan näyte odottaa korkeintaan näin kauan jonoa


class _Worker:
    """Yksi säie, yksi tapahtumasilmukka, yksi istunto: kutsut peräkkäin.

    Kutsumäärää säännöstellään tunnussangolla (BURST kutSUA, REFILL välein),
    koska Shazam vastaa purskeeseen 429:llä koko ikkunan ajaksi.
    """

    def __init__(self) -> None:
        # (kiireellisyys, järjestysluku, polku, vastausjono): 0 = toive, 1 = seuranta
        self._queue: queue.PriorityQueue = queue.PriorityQueue()
        self._seq = 0
        self._thread: threading.Thread | None = None
        self._lock = threading.Lock()
        self._calls: list[float] = []
        self._last = 0.0
        self._client: Any = None
        self._http: Any = None
        self._loop: Any = None

    def _ensure(self) -> None:
        with self._lock:
            if self._thread and self._thread.is_alive():
                return
            self._thread = threading.Thread(target=self._run, name="shazam", daemon=True)
            self._thread.start()

    def call(self, path: str, priority: int = 1, timeout: float | None = None) -> dict:
        self._ensure()
        job: queue.Queue = queue.Queue(maxsize=1)
        self._seq += 1
        limit = timeout or (JOB_TIMEOUT if priority == 0 else MONITOR_TIMEOUT)
        # Määräaika listana, jotta rajoitusodotus voi siirtää sitä jäljessä.
        self._queue.put((priority, self._seq, path, job, [time.time() + limit]))
        return job.get(timeout=limit)

    def _take(self) -> None:
        """Pidä kutsut BURST kappaleen ikkunassa."""
        while True:
            now = time.time()
            self._calls = [t for t in self._calls if now - t < WINDOW]
            wait = 0.0
            if len(self._calls) >= BURST:
                wait = WINDOW - (now - self._calls[0]) + 0.2
            if wait <= 0 and now - self._last < MIN_INTERVAL:
                wait = MIN_INTERVAL - (now - self._last)
            if wait <= 0:
                self._calls.append(now)
                self._last = now
                return
            time.sleep(wait)

    def _wait_all(self, seconds: float) -> None:
        """Rajoituksen jälkeen: anna ikkunan tyhjentyä ennen uutta yritystä."""
        deadline = time.time() + seconds
        time.sleep(1.0)
        while time.time() < deadline:
            time.sleep(1.0)
        self._calls.clear()

    def _run(self) -> None:
        loop = asyncio.new_event_loop()
        asyncio.set_event_loop(loop)
        from aiohttp_retry import ExponentialRetry
        from shazamio import Shazam
        from shazamio.client import HTTPClient
        from shazamio.exceptions import RateLimited

        http = HTTPClient(retry_options=ExponentialRetry(attempts=1, start_timeout=0.2))
        client = Shazam(http_client=http)
        self._http, self._client, self._loop = http, client, loop
        while True:
            priority, _seq, path, job, deadline = self._queue.get()
            if path is None:
                return
            if priority != 0 and time.time() > deadline[0]:
                self._put(job, {"ok": False, "error": "Ohitettu"})
                continue
            result: dict | Exception | None = None
            for round_ in range(5):
                self._take()
                if not Path(path).exists():
                    # kysyjä ehti luovuttaa ja siivota näytteen: ei kaadeta
                    # aiohttpia puuttuvan tiedoston SignatureErroriin
                    result = FileNotFoundError(path)
                    break
                try:
                    result = loop.run_until_complete(client.recognize(path, max_skew=MAX_SKEW))
                    break
                except RateLimited as exc:
                    result = exc
                    # rajoitus kestää noin minuutin: odota ikkunan tyhjentymistä
                    wait = WINDOW + 6 * round_
                    # Jonossa odottavat seurantanäytteet ovat yhä käyttökelpoisia:
                    # siirrä niiden määräaikaa odotuksen verran, ettei niitä heitetä.
                    self._extend_monitors(wait)
                    self._wait_all(wait)
                except Exception as exc:
                    result = exc
                    break
            self._put(job, result)

    def _extend_monitors(self, seconds: float) -> None:
        for priority, _seq, path, _job, deadline in list(self._queue.queue):
            if path is not None and priority != 0:
                deadline[0] += seconds

    def pending(self) -> int:
        """Jonossa odottavien näytteiden määrä."""
        return len(self._queue.queue)

    @staticmethod
    def _put(job: queue.Queue, result: Any) -> None:
        """Vastaus perille vaikka kysyjä olisi jo luovuttanut."""
        try:
            job.put_nowait(result)
        except queue.Full:
            pass

    def close(self) -> None:
        """Sulje istunto ja lopeta säie."""
        loop, http = self._loop, self._http
        if loop and http and loop.is_running():
            try:
                asyncio.run_coroutine_threadsafe(http.close(), loop).result(timeout=10)
            except Exception:
                pass
        self._seq += 1
        self._queue.put((9, self._seq, None, queue.Queue(maxsize=1), 0.0))


_worker = _Worker()

# 0.4: palautetaan, kun tunnistus on kytketty pois (shazam = False)
SHAZAM_POIS = "Tunnistus pois käytöstä"


def pending() -> int:
    """Kuinka monta näytettä odottaa tunnistusta."""
    return _worker.pending()


def close() -> None:
    """Sulje Shazam-istunto (estää aiohttpin 'Unclosed session' -varoitukset)."""
    _worker.close()


def recognize(path: str | Path, rounds: int = 3, priority: int = 1) -> dict[str, Any]:
    """Tunnista kappale WAV-tiedostosta. Palauttaa tyhjän, jos ei osumaa."""
    from .config import config

    if not config.get("shazam"):
        return {"ok": False, "error": SHAZAM_POIS}
    if not Path(path).exists():
        return {"ok": False, "error": "Näytettä ei ole"}
    raw: Any = None
    error = ""
    for attempt in range(rounds):
        try:
            raw = _worker.call(str(path), priority)
        except queue.Empty:
            raw = None
            error = "Timeout"
        if isinstance(raw, dict) and raw:
            break
        if isinstance(raw, Exception):
            error = "Näytettä ei ole" if isinstance(raw, FileNotFoundError) else f"{type(raw).__name__}: {raw}"
        elif raw is None:
            error = error or "Ei vastausta"
        if "RateLimited" not in error and "Timeout" not in error and "Ei vastausta" not in error:
            break
        time.sleep(6 * (attempt + 1))
    if not isinstance(raw, dict) or not raw:
        return {"ok": False, "error": error or "Ei osumaa"}

    track = raw.get("track") or {}
    if not track.get("title"):
        return {"ok": False, "error": "Ei osumaa"}
    matches = raw.get("matches") or []
    song_offset = float(matches[0].get("offset", 0) or 0) if matches else 0.0
    return {
        "ok": True,
        "title": (track.get("title") or "").strip(),
        "artist": (track.get("subtitle") or "").strip(),
        "album": "",
        "year": "",
        "score": round(min(1.0, 0.5 + 0.1 * len(matches)), 3),
        "song_offset": round(song_offset, 1),
        "matches": len(matches),
        "sample_seconds": radio.audio_seconds(str(path)),
        "raw_title": track.get("title", ""),
    }


def boundaries(pcm: bytes, offset: float, sample_seconds: float) -> tuple[float, float, str]:
    """Etsi kappaleen alku ja loppu näytteen ympäriltä (varamenetelmä)."""
    from .config import config

    min_len = float(config.get("min_song_seconds"))
    max_len = float(config.get("max_song_seconds"))
    quiet = radio.find_quiet(
        pcm,
        minimum=float(config.get("quiet_span_seconds")),
        threshold=float(config.get("quiet_threshold_db")),
    )
    before = [q for q in quiet if q[1] <= offset + 0.8]
    after = [q for q in quiet if q[0] >= offset + min_len]
    if before:
        start = max(0.0, before[-1][1] - float(config.get("lead_seconds")))
        note = "alku hiljaisuudesta"
    else:
        start = max(0.0, offset - float(config.get("lead_seconds")))
        note = "alku osuman kohdasta"
    if after:
        end = after[0][0] + float(config.get("trail_seconds"))
        note += ", loppu hiljaisuudesta"
    else:
        end = min(sample_seconds, start + max_len)
        note += ", loppu näytteen päästä"
    end = min(max(end, start + 15.0), start + max_len)
    return start, end, note
