"""Toiveen luonti ja tilasiirtymät."""
from __future__ import annotations

from radiopaja import db, worker


def test_toive_jakaa_esittajan_ja_nimen():
    wish = worker.create("Mirel Wagner - The Dirt")
    assert wish["artist"] == "Mirel Wagner"
    assert wish["title"] == "The Dirt"
    assert wish["state"] == "queued"


def test_pelkka_nimi_kelpaa_toiveeksi():
    wish = worker.create("The Dirt")
    assert wish["title"] == "The Dirt"
    assert wish["artist"] == ""


def test_tyhja_toive_hylataan():
    import pytest

    with pytest.raises(ValueError):
        worker.create("   ")


def test_tila_ja_virhe_voidaan_asettaa_ja_tyhjentaa():
    wish = worker.create("The Dirt")
    worker.set_state(wish["id"], "searching", "Haetaan", last_error="Ei osumaa")
    row = db.one("SELECT * FROM wishes WHERE id = ?", (wish["id"],))
    assert row["state"] == "searching"
    assert row["last_error"] == "Ei osumaa"

    worker.finish(wish["id"], {"track": {"id": 42, "artist": "Mirel Wagner", "title": "The Dirt"}})
    row = db.one("SELECT * FROM wishes WHERE id = ?", (wish["id"],))
    assert row["state"] == "done"
    assert row["track_id"] == 42
    assert row["last_error"] == ""
    assert row["progress"] == worker.PHASE_TEXT["done"]


def test_epaonnistuminen_kirjaa_syyn():
    wish = worker.create("The Dirt")
    worker.fail(wish["id"], "Kanava ei anna ääntä")
    row = db.one("SELECT * FROM wishes WHERE id = ?", (wish["id"],))
    assert row["state"] == "failed"
    assert row["last_error"] == "Kanava ei anna ääntä"


def _soi(channel_id: int, title: str, ikä: float, artist: str = "") -> None:
    import time

    db.execute(
        "INSERT INTO nowplaying (channel_id, raw, title, artist, updated_at) VALUES (?,?,?,?,?) "
        "ON CONFLICT(channel_id) DO UPDATE SET title=excluded.title, artist=excluded.artist, updated_at=excluded.updated_at",
        (channel_id, f"{artist} - {title}" if artist else title, title, artist, time.time() - ikä),
    )


def test_live_hit_loytaa_juuri_soivan(channel):
    wish = worker.create("Tahtisumu - Valonsade")
    _soi(channel["id"], "Valonsade", 5, artist="Tahtisumu")
    found = worker.live_hit(wish)
    assert found and found[0]["id"] == channel["id"]


def test_live_hit_jakaa_soittolistan_esittajan(channel):
    """Soittolista antaa yhden rivin: "esittäjä - kappale"."""
    wish = worker.create("Tahtisumu - Valonsade")
    db.execute(
        "INSERT INTO nowplaying (channel_id, raw, title, artist, updated_at) VALUES (?,?,?,?,?)",
        (channel["id"], "Tahtisumu - Valonsade", "Tahtisumu - Valonsade", "", __import__("time").time()),
    )
    found = worker.live_hit(wish)
    assert found and found[1]["title"] == "Valonsade"


def test_live_hit_ei_kayta_vanhaa_tietoa(channel):
    wish = worker.create("Tahtisumu - Valonsade")
    _soi(channel["id"], "Valonsade", 600)
    assert worker.live_hit(wish) is None


def test_radar_loytaa_soivan_kappaleen(channel):
    import time

    db.execute(
        "INSERT INTO nowplaying (channel_id, raw, title, artist, updated_at) VALUES (?,?,?,?,?)",
        (channel["id"], "x", "x", "x", time.time()),
    )

    class Tap:
        state = "live"

        def recent_meta(self, max_age=30):
            return {"title": "Sade - Smooth Operator", "artist": "", "song": "Sade - Smooth Operator"}

    worker.registry.taps[channel["id"]] = Tap()
    wish = worker.create("Sade - Smooth Operator")
    found = worker.radar(wish, wait_seconds=1)
    assert found and found["channel"]["id"] == channel["id"]
    assert found["hit"]["artist"] == "Sade"


def test_radar_palauttaa_none_aikarajalla(channel, monkeypatch):
    class Tap:
        state = "live"

        def recent_meta(self, max_age=30):
            return {"title": "Joku - Muu", "artist": ""}

    worker.registry.taps[channel["id"]] = Tap()
    monkeypatch.setattr(worker.time, "sleep", lambda s: None)
    assert worker.radar(worker.create("Sade - Smooth Operator"), wait_seconds=0.2) is None


def test_radar_lukee_myos_kirjatun_nyt_soi_rivin(channel):
    """Shazam ei tunnista joka kierroksella: kirjattu rivi kelpaa, kunnes biisi vaihtuu."""
    import time

    db.execute(
        "INSERT INTO nowplaying (channel_id, raw, title, artist, updated_at) VALUES (?,?,?,?,?)",
        (channel["id"], "x", "Sade - Smooth Operator", "", time.time()),
    )

    class Tap:
        state = "live"

        def recent_meta(self, max_age=30):
            return {}

    worker.registry.taps[channel["id"]] = Tap()
    found = worker.radar(worker.create("Sade - Smooth Operator"), wait_seconds=1)
    assert found and found["hit"]["title"] == "Smooth Operator"


def test_kanavan_nimi_ei_jaa_esittajaksi():
    now = __import__("time").time()
    db.execute("INSERT INTO channels (name, url, enabled, created_at) VALUES (?,?,1,?)",
               ("Kaaosradio", "http://x", now))
    wish = worker.create("Kaaosradio - 0kcal Aurora")
    assert wish["artist"] == ""
    assert wish["title"] == "0kcal Aurora"


def test_oikea_esittaja_sailyy():
    wish = worker.create("Metallica - Sad But True")
    assert wish["artist"] == "Metallica"
