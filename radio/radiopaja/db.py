"""SQLite-tietokanta: kanavat, toiveet, kappaleet, nyt soi, latausloki, loki."""
from __future__ import annotations

import sqlite3
import time
from contextlib import contextmanager
from typing import Any, Iterable, Iterator

from .config import config

SCHEMA = """
CREATE TABLE IF NOT EXISTS channels (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    url TEXT NOT NULL,
    genre TEXT DEFAULT '',
    country TEXT DEFAULT '',
    enabled INTEGER DEFAULT 1,
    priority INTEGER DEFAULT 50,
    note TEXT DEFAULT '',
    created_at REAL NOT NULL
);
CREATE TABLE IF NOT EXISTS wishes (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    query TEXT NOT NULL,
    title TEXT DEFAULT '',
    artist TEXT DEFAULT '',
    state TEXT NOT NULL DEFAULT 'queued',
    attempts INTEGER DEFAULT 0,
    progress TEXT DEFAULT '',
    channel_id INTEGER,
    track_id INTEGER,
    last_error TEXT DEFAULT '',
    created_at REAL NOT NULL,
    updated_at REAL NOT NULL
);
CREATE TABLE IF NOT EXISTS tracks (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    title TEXT DEFAULT '',
    artist TEXT DEFAULT '',
    album TEXT DEFAULT '',
    year TEXT DEFAULT '',
    duration REAL DEFAULT 0,
    rel_path TEXT NOT NULL,
    source_channel TEXT DEFAULT '',
    source_kind TEXT DEFAULT 'radio',
    wish_id INTEGER,
    size INTEGER DEFAULT 0,
    has_cover INTEGER DEFAULT 0,
    genres TEXT DEFAULT '',
    created_at REAL NOT NULL
);
CREATE TABLE IF NOT EXISTS nowplaying (
    channel_id INTEGER PRIMARY KEY,
    raw TEXT DEFAULT '',
    title TEXT DEFAULT '',
    artist TEXT DEFAULT '',
    source TEXT DEFAULT '',
    updated_at REAL NOT NULL
);
CREATE TABLE IF NOT EXISTS playlists (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    url TEXT NOT NULL,
    enabled INTEGER DEFAULT 1,
    error TEXT DEFAULT '',
    created_at REAL NOT NULL,
    updated_at REAL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS playlist_items (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    playlist_id INTEGER NOT NULL REFERENCES playlists(id) ON DELETE CASCADE,
    position INTEGER DEFAULT 0,
    artist TEXT DEFAULT '',
    title TEXT DEFAULT '',
    state TEXT DEFAULT 'missing',
    track_id INTEGER,
    last_error TEXT DEFAULT '',
    updated_at REAL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS download_log (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    ts REAL NOT NULL,
    kind TEXT NOT NULL DEFAULT 'wish',
    what TEXT DEFAULT '',
    wish_id INTEGER
);
CREATE TABLE IF NOT EXISTS soitot (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    channel_id INTEGER NOT NULL,
    artist TEXT NOT NULL,
    title TEXT NOT NULL,
    source TEXT DEFAULT '',
    started_at REAL NOT NULL
);
CREATE INDEX IF NOT EXISTS soitot_kanava ON soitot (channel_id, started_at DESC);
CREATE TABLE IF NOT EXISTS podcasts (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    url TEXT NOT NULL UNIQUE,
    title TEXT DEFAULT '',
    author TEXT DEFAULT '',
    description TEXT DEFAULT '',
    image_url TEXT DEFAULT '',
    has_cover INTEGER DEFAULT 0,
    keep INTEGER DEFAULT 0,
    added_at REAL NOT NULL,
    checked_at REAL DEFAULT 0,
    last_error TEXT DEFAULT ''
);
CREATE TABLE IF NOT EXISTS episodes (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    podcast_id INTEGER NOT NULL REFERENCES podcasts(id) ON DELETE CASCADE,
    guid TEXT NOT NULL,
    title TEXT DEFAULT '',
    description TEXT DEFAULT '',
    published REAL DEFAULT 0,
    duration REAL DEFAULT 0,
    enclosure_url TEXT DEFAULT '',
    mime TEXT DEFAULT '',
    size INTEGER DEFAULT 0,
    rel_path TEXT DEFAULT '',
    state TEXT DEFAULT 'new',
    error TEXT DEFAULT '',
    created_at REAL NOT NULL,
    UNIQUE (podcast_id, guid)
);
CREATE INDEX IF NOT EXISTS episodes_podcast ON episodes (podcast_id, published DESC);
-- 0.6: kerran lisätyt esimerkkipodcastit; poistettua ei lisätä uudelleen
CREATE TABLE IF NOT EXISTS siemenet (
    url TEXT PRIMARY KEY,
    added_at REAL NOT NULL
);
CREATE TABLE IF NOT EXISTS logs (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    ts REAL NOT NULL,
    level TEXT NOT NULL DEFAULT 'info',
    msg TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS wishes_state ON wishes(state);
CREATE INDEX IF NOT EXISTS tracks_artist ON tracks(artist);
"""


def connect() -> sqlite3.Connection:
    conn = sqlite3.connect(config.db_path, timeout=30)
    conn.row_factory = sqlite3.Row
    conn.execute("PRAGMA journal_mode=WAL")
    conn.execute("PRAGMA foreign_keys=ON")
    return conn


@contextmanager
def session() -> Iterator[sqlite3.Connection]:
    conn = connect()
    try:
        yield conn
        conn.commit()
    finally:
        conn.close()


def init_db() -> None:
    with session() as conn:
        conn.executescript(SCHEMA)
        _add_missing_columns(conn)


EXTRA_COLUMNS = {
    "playlist_items": {"tries": "INTEGER DEFAULT 0"},
    "nowplaying": {"source": "TEXT DEFAULT ''"},
    # Toiveen kulku 0.2: latauslupa, radio-odotuksen päättymishetki, aloitushetki, alkuperä
    "wishes": {
        "allow_download": "INTEGER DEFAULT 1",
        "radio_until": "REAL DEFAULT 0",
        "started_at": "REAL DEFAULT 0",
        "origin": "TEXT DEFAULT ''",
    },
    # Kirjasto 0.2: sanoitusmerkintä, kappaleen tunnettu kesto ja tarkistushuomio
    "tracks": {
        "explicit": "INTEGER DEFAULT 0",
        "ref_duration": "REAL DEFAULT 0",
        "review": "TEXT DEFAULT ''",
    },
}


def _add_missing_columns(conn: sqlite3.Connection) -> None:
    """Lisää uudet sarakkeet vanhaan kantaan (SQLite ei tue ADD COLUMN IF NOT EXISTS)."""
    for table, columns in EXTRA_COLUMNS.items():
        have = {row["name"] for row in conn.execute(f"PRAGMA table_info({table})")}
        for name, kind in columns.items():
            if name not in have:
                conn.execute(f"ALTER TABLE {table} ADD COLUMN {name} {kind}")


def log(level: str, msg: str) -> None:
    with session() as conn:
        conn.execute("INSERT INTO logs (ts, level, msg) VALUES (?, ?, ?)", (time.time(), level, msg))
        conn.execute(
            "DELETE FROM logs WHERE id < (SELECT MAX(id) - 4000 FROM logs)"
        )


def logs(limit: int = 200) -> list[dict[str, Any]]:
    with session() as conn:
        rows = conn.execute("SELECT * FROM logs ORDER BY id DESC LIMIT ?", (limit,)).fetchall()
    return [dict(r) for r in rows][::-1]


def rows(sql: str, params: Iterable[Any] = ()) -> list[dict[str, Any]]:
    with session() as conn:
        return [dict(r) for r in conn.execute(sql, tuple(params)).fetchall()]


def one(sql: str, params: Iterable[Any] = ()) -> dict[str, Any] | None:
    with session() as conn:
        row = conn.execute(sql, tuple(params)).fetchone()
    return dict(row) if row else None


def execute(sql: str, params: Iterable[Any] = ()) -> int:
    with session() as conn:
        cur = conn.execute(sql, tuple(params))
        return cur.lastrowid or cur.rowcount
