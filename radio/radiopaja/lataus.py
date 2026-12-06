"""Netistä lataus: irrotettava osa ja sen päiväkiintiö.

Varsinainen lataaja on omassa moduulissaan (`downloader`). Jos moduulia ei ole
mukana (vienti, josta latausosa on jätetty pois), Radiopaja toimii pelkällä
radiolla: tämä moduuli vastaa silloin "ei käytössä".

Kiintiö: netistä ladataan enintään `download_daily_limit` kappaletta
vuorokaudessa (paikallista aikaa keskiyöstä keskiyöhön). Toiveet menevät
soittolistojen edelle: soittolistoilta jätetään aina `playlist_reserve`
latausta toiveille. Vain onnistunut lataus kuluttaa kiintiötä.
"""
from __future__ import annotations

import importlib.util
import threading
import time
from typing import Any

from . import db
from .config import config
from .virheet import DownloadError, QuotaFull

# Lisäosa voi puuttua kokonaan (vienti ilman nettihakua). Puuttuminen tarkistetaan
# etukäteen, jotta lisäosan oma tuontivirhe ei peity "puuttuvaksi".
if importlib.util.find_spec(f"{__package__}.downloader") is not None:
    from . import downloader as _dl
else:
    _dl = None

_lock = threading.Lock()
_inflight = 0


def installed() -> bool:
    """Onko latausosa mukana tässä asennuksessa?"""
    return _dl is not None


def available() -> bool:
    """Saako netistä ladata: osa on mukana ja asetus sallii."""
    return _dl is not None and bool(config.get("download"))


def tool_version() -> str:
    return _dl.tool_version() if _dl else ""


def day_start(now: float | None = None) -> float:
    """Kuluvan vuorokauden alku paikallista aikaa."""
    t = time.localtime(now if now is not None else time.time())
    return time.mktime((t.tm_year, t.tm_mon, t.tm_mday, 0, 0, 0, 0, 0, -1))


def limit() -> int:
    try:
        return max(0, int(config.get("download_daily_limit") or 0))
    except (TypeError, ValueError):
        return 0


def used_today() -> int:
    row = db.one("SELECT COUNT(*) n FROM download_log WHERE ts >= ?", (day_start(),))
    return int(row["n"]) if row else 0


def _left_locked(kind: str) -> int:
    cap = limit()
    if cap <= 0:
        return 1_000_000  # ei rajaa
    reserve = 0
    if kind == "playlist":
        try:
            reserve = max(0, int(config.get("playlist_reserve") or 0))
        except (TypeError, ValueError):
            reserve = 0
    return max(0, cap - used_today() - _inflight - reserve)


def left(kind: str = "wish") -> int:
    """Montako latausta tälle päivälle on jäljellä (toiveelle tai soittolistalle)."""
    if not available():
        return 0
    with _lock:
        return _left_locked(kind)


def status() -> dict[str, Any]:
    cap = limit()
    return {
        "installed": installed(),
        "enabled": available(),
        "limit": cap,
        "used": used_today(),
        "left": left("wish") if cap > 0 else None,
        "tool": tool_version(),
    }


def fetch(kind: str, **kwargs: Any) -> dict:
    """Lataa kappale päivän kiintiön puitteissa.

    Nostaa QuotaFull, jos päivän lataukset on käytetty, ja DownloadError, jos
    lataus ei ole käytössä tai epäonnistuu. Kirjastosta jo löytyvä kappale ei
    kuluta kiintiötä.
    """
    global _inflight
    if not available():
        raise DownloadError("Lataus netistä ei ole käytössä")
    with _lock:
        if _left_locked(kind) <= 0:
            raise QuotaFull(f"Päivän lataukset ({limit()}) on käytetty")
        _inflight += 1
    try:
        result = _dl.fetch_track(**kwargs)
        if result.get("kind") == "ok":
            track = result.get("track") or {}
            what = f"{track.get('artist', '')} - {track.get('title', '')}".strip(" -")
            db.execute(
                "INSERT INTO download_log (ts, kind, what, wish_id) VALUES (?,?,?,?)",
                (time.time(), kind, what[:200], kwargs.get("wish_id")),
            )
        return result
    finally:
        with _lock:
            _inflight -= 1


def playlist(url: str) -> tuple[str, list[str], str]:
    """(otsikko, kappaleet, virhe) soittolistalle."""
    if not _dl:
        return "", [], "Soittolistat eivät ole käytössä"
    return _dl.playlist_or_single(url)
