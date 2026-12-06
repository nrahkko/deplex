"""Alkuhetken arvio: Shazamin sijainti on kappaleen sisäinen, ei näytteen."""
from __future__ import annotations

import time

import pytest

from radiopaja import capture, library, radio
from radiopaja.config import config


class FakeTap:
    """Puskuri, johon on työnnetty tasaista ääntä `seconds` sekunnin ajalta."""

    def __init__(self, seconds: float = 200.0) -> None:
        self.channel = {"id": 1, "name": "Testi"}
        self.state = "live"
        self.error = ""
        self.buffer = radio.StreamBuffer(keep_seconds=600)
        now = time.time()
        for i in range(int(seconds)):
            self.buffer.push(now - seconds + i, b"\0" * 4000)

    def _store_meta(self, meta: dict) -> None:
        self.meta = meta


@pytest.fixture
def tap(monkeypatch, channel):
    fake = FakeTap()
    monkeypatch.setattr(capture, "radio_tap", lambda channel_: fake)
    monkeypatch.setattr(capture.radio, "to_wav", lambda data, path: path.write_bytes(data))
    monkeypatch.setattr(capture.radio, "audio_seconds", lambda path: 60.0)
    monkeypatch.setattr(capture, "_refine_end", lambda tap_, start: (start + 60.0, "loppu"))
    monkeypatch.setitem(config._data, "min_song_seconds", 15)
    monkeypatch.setitem(config._data, "pre_roll_seconds", 1)
    return fake


def _hit(offset: float) -> dict:
    return {"ok": True, "title": "The Dirt", "artist": "Mirel Wagner", "song_offset": offset,
            "score": 0.8, "matches": 3, "sample_seconds": 12.0, "raw_title": "The Dirt"}


def _run(monkeypatch, tap, offsets: list[float], channel_id: int = 1) -> dict:
    queue = list(offsets)

    def fake_recognize(path, priority=1):
        # sijainti kappaleessa kasvaa näytteittäin; sama arvio alusta kaikilla
        return _hit(queue.pop(0))

    monkeypatch.setattr(capture.audio, "recognize", fake_recognize)
    monkeypatch.setattr(library, "already_have", lambda artist, title: None)
    monkeypatch.setattr(
        library, "save_track",
        lambda raw, **kw: {"id": 1, "artist": kw.get("artist"), "title": kw.get("title"),
                           "duration": 60.0},
    )
    return capture.attempt("The Dirt", "Mirel Wagner", channel_id)


def test_alku_lasketaan_oikein_naytteen_kohdalta(monkeypatch, tap, channel):
    """Sijainti 40 s näytteen keskikohdasta taaksepäin on oikea alku."""
    newest = tap.buffer.newest()
    # ensimmäinen näyte alkaa 12 s ennen loppua, toinen 23 s ennen: sijainnit 28 ja 39
    result = _run(monkeypatch, tap, [28.0, 39.0], channel["id"])
    assert result["kind"] == "ok"
    # alku 12 s ennen loppua + 6 s - 28 s => 34 s sitten
    assert abs((newest - 34.0) - result["start"]) < 1.5


def test_eri_kappale_toisessa_naytteessa_kayttaa_tuoreinta(monkeypatch, tap, channel):
    result = _run(monkeypatch, tap, [28.0, 100.0], channel["id"])  # hajonta 72 s > raja
    assert result["kind"] == "ok"
    assert "yhdestä näytteestä" in result["how"]


def test_vaara_esittaja_hylataan(monkeypatch, tap, channel):
    def fake_recognize(path, priority=1):
        return {**_hit(10.0), "artist": "Joku Toinen"}

    monkeypatch.setattr(capture.audio, "recognize", fake_recognize)
    result = capture.attempt("The Dirt", "Mirel Wagner", channel["id"])
    assert result["kind"] == "nomatch"
    assert "eri esittäjä" in result["error"]


def test_ei_osumaa_palauttaa_nomatch(monkeypatch, tap, channel):
    monkeypatch.setattr(capture.audio, "recognize", lambda path, priority=1: {"ok": False, "error": "Ei osumaa"})
    result = capture.attempt("The Dirt", "Mirel Wagner", channel["id"])
    assert result["kind"] == "nomatch"
    assert result["error"] == "Ei osumaa"


def test_jo_kirjastossa_oleva_ei_nauhoiteta_uudelleen(monkeypatch, tap, channel):
    monkeypatch.setattr(capture.audio, "recognize", lambda path, priority=1: _hit(10.0))
    monkeypatch.setattr(library, "already_have", lambda artist, title: {"id": 7, "title": title})
    result = capture.attempt("The Dirt", "Mirel Wagner", channel["id"])
    assert result["kind"] == "library"
    assert result["track"]["id"] == 7


def test_alku_puskurin_alusta_ohittaa_edellisen_kappaleen_hannan(monkeypatch, channel):
    """Kun arvio on ennen puskurin alkua, alku haetaan ensimmäisestä hiljaisuudesta."""
    fake = FakeTap(120.0)
    oldest = fake.buffer.newest() - 120.0
    monkeypatch.setattr(capture, "radio_tap", lambda channel_: fake)
    monkeypatch.setattr(capture.radio, "to_wav", lambda data, path: path.write_bytes(data))
    monkeypatch.setattr(capture.radio, "audio_seconds", lambda path: 60.0)
    monkeypatch.setattr(capture, "_refine_end", lambda tap_, start: (start + 60.0, "loppu"))
    monkeypatch.setitem(config._data, "min_song_seconds", 15)
    monkeypatch.setitem(config._data, "pre_roll_seconds", 1)
    # hiljaisuudet 10 s ja 40 s puskurin alusta: ensimmäinen on kappaleen alku
    monkeypatch.setattr(capture.radio, "find_quiet", lambda pcm, **kw: [(4, 10.0), (4, 40.0)])
    monkeypatch.setattr(capture.radio, "decode_pcm", lambda data: b"\0" * 8000)
    monkeypatch.setattr(capture, "_wait_for", lambda tap_, seconds, budget: None)

    result = _run(monkeypatch, fake, [130.0, 141.0], channel["id"])  # alku ennen puskuria
    assert result["kind"] == "ok"
    assert abs(result["start"] - (oldest + 10.0 - 1)) < 1.5
    assert "puskurin alusta" in result["how"]


def test_heikko_osuma_ei_kelpaa_toiveeksi(monkeypatch, tap):
    """Score alle match_min_score -rajan on eri kappale, vaikka nimi täsmäisi."""
    monkeypatch.setitem(config._data, "match_min_score", 0.9)
    heikko = {**_hit(10.0), "score": 0.6}
    monkeypatch.setattr(capture.audio, "recognize", lambda path, priority=0: heikko)
    tulos = capture.attempt("The Dirt", "Mirel Wagner", 1)
    assert tulos["kind"] == "nomatch"


def test_nauhoitus_pitaa_toivetta_tuorena(monkeypatch, tap, channel):
    """Hidas nauhoitus ei saa näyttää jumilta: aikaleiman pitää päivittyä itse."""
    from radiopaja import db

    now = time.time()
    wish_id = db.execute(
        "INSERT INTO wishes (query, title, artist, state, created_at, updated_at) VALUES (?,?,?,?,?,?)",
        ("The Dirt", "The Dirt", "Mirel Wagner", "recording", now, now - 300),
    )
    monkeypatch.setattr(capture, "HEARTBEAT_SECONDS", 0.05)
    monkeypatch.setattr(capture, "_wait_for", lambda tap_, seconds, budget: time.sleep(0.4))
    monkeypatch.setattr(capture.audio, "recognize", lambda path, priority=1: _hit(10.0))
    monkeypatch.setattr(library, "already_have", lambda artist, title: None)
    monkeypatch.setattr(library, "save_track", lambda raw, **kw: {"id": 1, "title": "The Dirt"})

    capture.attempt("The Dirt", "Mirel Wagner", channel["id"], wish_id=wish_id)

    row = db.one("SELECT updated_at FROM wishes WHERE id = ?", (wish_id,))
    assert time.time() - float(row["updated_at"]) < 1.0


def test_sydamenlyonti_loppuu_nauhoituksen_jalkeen(monkeypatch, tap, channel):
    from radiopaja import db

    now = time.time()
    wish_id = db.execute(
        "INSERT INTO wishes (query, title, artist, state, created_at, updated_at) VALUES (?,?,?,?,?,?)",
        ("The Dirt", "The Dirt", "Mirel Wagner", "recording", now, now),
    )
    monkeypatch.setattr(capture, "HEARTBEAT_SECONDS", 0.05)
    monkeypatch.setattr(capture.audio, "recognize", lambda path, priority=1: _hit(10.0))
    monkeypatch.setattr(library, "already_have", lambda artist, title: None)
    monkeypatch.setattr(library, "save_track", lambda raw, **kw: {"id": 1, "title": "The Dirt"})

    capture.attempt("The Dirt", "Mirel Wagner", channel["id"], wish_id=wish_id)
    db.execute("UPDATE wishes SET updated_at = ? WHERE id = ?", (0.0, wish_id))
    time.sleep(0.25)
    assert db.one("SELECT updated_at FROM wishes WHERE id = ?", (wish_id,))["updated_at"] == 0.0
