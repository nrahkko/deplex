"""Kesken jääneet toiveet palautuvat jonoon käynnistyksessä."""
from __future__ import annotations

import time

from radiopaja import db
from radiopaja.main import resume_wishes


def _wish(state: str, title: str = "Biisi") -> int:
    now = time.time()
    return db.execute(
        "INSERT INTO wishes (query, title, artist, state, created_at, updated_at, progress) "
        "VALUES (?,?,?,?,?,?,?)",
        (title, title, "", state, now, now, state),
    )


def test_kesken_jaanyt_toive_palautuu(no_queue):
    wish_id = _wish("recording")
    resume_wishes()
    row = db.one("SELECT * FROM wishes WHERE id = ?", (wish_id,))
    assert row["state"] == "queued"
    assert row["attempts"] == 0
    assert "jatkettu" in row["progress"]
    assert wish_id in no_queue


def test_valmis_ja_epaonnistunut_eivat_palau(no_queue):
    done = _wish("done")
    failed = _wish("failed")
    resume_wishes()
    assert db.one("SELECT state FROM wishes WHERE id = ?", (done,))["state"] == "done"
    assert db.one("SELECT state FROM wishes WHERE id = ?", (failed,))["state"] == "failed"
    assert no_queue == []


def test_jonossa_oleva_ei_monistu(no_queue):
    wish_id = _wish("queued")
    resume_wishes()
    assert no_queue == [wish_id]


def test_radiosta_odottava_jatkaa_odottamista(no_queue):
    """Odottava toive ei ala alusta käynnistyksessä: radio-odotuksen aika säilyy."""
    wish_id = _wish("waiting")
    db.execute("UPDATE wishes SET radio_until = 12345 WHERE id = ?", (wish_id,))
    resume_wishes()
    row = db.one("SELECT * FROM wishes WHERE id = ?", (wish_id,))
    assert row["state"] == "waiting"
    assert row["radio_until"] == 12345
    assert no_queue == []
