"""Kanavien soittohistoria ja ohjelmaopas (0.3, 6.12.2026: opas = nyt soi + äsken soineet).

Radiokanavilla harvoin on valmista ohjelmaopasta, joten opas kootaan siitä, mitä kanavalla on kuultu:
kanavan oma tieto (ICY) tai tunnistus (Shazam). Historiaan kirjataan vain kappaleet (esittäjä + nimi),
ei ohjelmien nimiä. Sama kappale peräkkäin kirjataan kerran.
"""
from __future__ import annotations

import time
from typing import Any

from . import db
from .config import config

_viimeksi_siivottu = 0.0


def kirjaa(tap: Any, meta: dict, source: str = "") -> None:
    """Kanavalla vaihtui kappale (radio.on_title_change)."""
    artist = (meta.get("artist") or "").strip()
    title = (meta.get("song") or "").strip()
    channel_id = getattr(tap, "channel_id", None) or (getattr(tap, "channel", None) or {}).get("id")
    if not artist or not title or not channel_id:
        return
    edellinen = db.one(
        "SELECT artist, title FROM soitot WHERE channel_id = ? ORDER BY started_at DESC LIMIT 1", (channel_id,)
    )
    if edellinen and edellinen["artist"].casefold() == artist.casefold() and edellinen["title"].casefold() == title.casefold():
        return
    db.execute(
        "INSERT INTO soitot (channel_id, artist, title, source, started_at) VALUES (?,?,?,?,?)",
        (channel_id, artist[:200], title[:200], source or "", time.time()),
    )
    _siivoa()


def _siivoa() -> None:
    global _viimeksi_siivottu
    nyt = time.time()
    if nyt - _viimeksi_siivottu < 3600:
        return
    _viimeksi_siivottu = nyt
    paivia = max(1, int(config.get("history_days") or 7))
    db.execute("DELETE FROM soitot WHERE started_at < ?", (nyt - paivia * 86400,))


def opas(rivit: int = 8) -> list[dict]:
    """Kanavat (päällä olevat) nyt soivine ja äsken soineineen, uusin ensin."""
    rivit = max(1, min(int(rivit), 50))
    nyt = time.time()
    kanavat = db.rows("SELECT id, name, genre, url FROM channels WHERE enabled = 1 ORDER BY priority DESC, name")
    soivat = {r["channel_id"]: r for r in db.rows("SELECT * FROM nowplaying")}
    tulos = []
    for k in kanavat:
        np = soivat.get(k["id"])
        historia = db.rows(
            "SELECT artist, title, source, started_at FROM soitot WHERE channel_id = ? ORDER BY started_at DESC LIMIT ?",
            (k["id"], rivit),
        )
        tulos.append({
            "id": k["id"],
            "name": k["name"],
            "genre": k["genre"] or "",
            "hls": ".m3u8" in (k["url"] or "").lower(),
            "now": {
                "title": np["title"],
                "artist": np["artist"],
                "source": np["source"],
                "age": round(nyt - np["updated_at"]),
            } if np and np["title"] else None,
            "history": historia,
        })
    return tulos
