"""Testien pohja: oma datahakemisto, ei verkkoa eikä Shazamia."""
from __future__ import annotations

import os
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT))

_TMP = tempfile.mkdtemp(prefix="radiopaja-test-")
os.environ["RADIOPAJA_DATA"] = _TMP
# testit eivät saa kirjoittaa kansion oikeaan config.jsoniin
os.environ["RADIOPAJA_CONFIG"] = os.path.join(_TMP, "config.json")
for _nimi in ("RADIOPAJA_ENGINE", "RADIOPAJA_LIBRARY", "RADIOPAJA_UI", "RADIOPAJA_API_KEY_FILE", "RADIOPAJA_PODCASTS"):
    os.environ.pop(_nimi, None)

import pytest  # noqa: E402

from radiopaja import db  # noqa: E402
from radiopaja.config import config  # noqa: E402

# Testit käyttävät omia kanavia: siemenlista pois
import radiopaja.main  # noqa: E402

radiopaja.main.seed_channels = lambda: None


@pytest.fixture(autouse=True)
def ei_podcastiajastinta(monkeypatch):
    """Podcastien taustatarkistus ei käynnisty testeissä (ei verkkoa); testit ajavat päivityksen itse."""
    from radiopaja import podcastit

    monkeypatch.setattr(podcastit.ajastin, "start", lambda: None)
    monkeypatch.setattr(podcastit.ajastin, "heraa", lambda podcast_id=None: None)


@pytest.fixture(autouse=True)
def no_queue(monkeypatch):
    """Toivejono ei käynnistä oikeita verkkotöitä testeissä."""
    from radiopaja.worker import wish_queue

    added: list[int] = []
    monkeypatch.setattr(wish_queue, "add", lambda wish_id: added.append(wish_id))
    return added


@pytest.fixture(autouse=True)
def ei_kanavalukijoita(monkeypatch):
    """Kanavalukijat eivät käynnisty testeissä itsestään: ei verkkoa."""
    from radiopaja.recorder import registry

    monkeypatch.setattr(registry, "sync", lambda: None)


@pytest.fixture(autouse=True)
def clean_db():
    from radiopaja import recorder, worker

    config.data_dir.mkdir(parents=True, exist_ok=True)
    _wait_idle()
    recorder.demand.clear()      # edellisen testin kuuntelutarve ei saa vuotaa seuraavaan
    worker._last_grab.clear()
    for suffix in ("", "-wal", "-shm"):
        Path(str(config.db_path) + suffix).unlink(missing_ok=True)
    db.init_db()
    yield
    _wait_idle()


def _wait_idle(timeout: float = 8.0) -> None:
    """Anna toivejonon säikeiden päättyä ennen kuin tietokanta vaihdetaan."""
    from radiopaja.worker import wish_queue

    deadline = time.time() + timeout
    while time.time() < deadline:
        state = wish_queue.state()
        if not state["running"] and not state["queued"]:
            return
        time.sleep(0.05)


@pytest.fixture
def channel() -> dict:
    channel_id = db.execute(
        "INSERT INTO channels (name, url, genre, country, priority, created_at) "
        "VALUES ('Testi','http://example.invalid/x','pop','FI',50,0)"
    )
    return db.one("SELECT * FROM channels WHERE id = ?", (channel_id,))
