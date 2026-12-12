"""Vahtikoira keskeyttää jumiin jääneen toiveen."""
from __future__ import annotations

import time

from radiopaja import db, worker


def test_jumiin_jaanyt_toive_keskeytetaan(monkeypatch):
    from radiopaja.config import config

    monkeypatch.setitem(config._data, "wish_timeout_seconds", 0.2)
    monkeypatch.setitem(config._data, "wishlist_workers", 2)
    monkeypatch.setattr(worker, "WATCH_TICK", 0.05)
    now = time.time()
    wish_id = db.execute(
        "INSERT INTO wishes (query, title, artist, state, created_at, updated_at) VALUES (?,?,?,?,?,?)",
        ("Biisi", "Biisi", "", "queued", now, now),
    )

    release = __import__("threading").Event()
    monkeypatch.setattr(worker, "run_wish", lambda _id: release.wait(5))
    monkeypatch.setattr(worker, "_watch_tick", 0.1, raising=False)

    queue = worker.WishQueue()
    monkeypatch.setattr(queue, "_watch", queue._watch)
    queue.add(wish_id)

    deadline = time.time() + 5
    while time.time() < deadline:
        row = db.one("SELECT * FROM wishes WHERE id = ?", (wish_id,))
        if row["state"] == "failed":
            break
        time.sleep(0.05)
    release.set()

    row = db.one("SELECT * FROM wishes WHERE id = ?", (wish_id,))
    assert row["state"] == "failed"
    assert "Aikakatkaisu" in row["last_error"]


def test_eteneva_toive_saa_jatkaa(monkeypatch):
    """Hidas mutta edistyvä toive ei saa kaatua kokonaisajan takia."""
    from radiopaja.config import config

    # Väljä raja (1 s): kuormitetulla CI-koneella 0,3 s:n raja laukesi, vaikka toive eteni.
    monkeypatch.setitem(config._data, "wish_timeout_seconds", 1.0)
    monkeypatch.setitem(config._data, "wishlist_workers", 1)
    monkeypatch.setattr(worker, "WATCH_TICK", 0.05)
    now = time.time()
    wish_id = db.execute(
        "INSERT INTO wishes (query, title, artist, state, created_at, updated_at) VALUES (?,?,?,?,?,?)",
        ("Hidas", "Hidas", "", "downloading", now, now),
    )
    done = __import__("threading").Event()

    def hidas(_id):
        # kirjaa edistymistä yli kokonaisaikarajan (1 s) ajan
        for _ in range(40):
            db.execute("UPDATE wishes SET updated_at = ? WHERE id = ?", (time.time(), _id))
            time.sleep(0.05)
        done.set()

    monkeypatch.setattr(worker, "run_wish", hidas)
    queue = worker.WishQueue()
    queue.add(wish_id)

    assert done.wait(15), "toive keskeytyi vaikka se eteni"
    assert db.one("SELECT state FROM wishes WHERE id = ?", (wish_id,))["state"] != "failed"
