"""Toiveen kulku ilman verkkoa: radio ensin, odotus ja nauhoitus."""
from __future__ import annotations

import time

import pytest

from radiopaja import capture, db, worker
from radiopaja.config import config


@pytest.fixture(autouse=True)
def asetukset(monkeypatch):
    monkeypatch.setitem(config._data, "auto_grab", True)
    monkeypatch.setitem(config._data, "auto_grab_cooldown_minutes", 40)
    monkeypatch.setitem(config._data, "engine", False)
    worker._last_grab.clear()


def _track() -> dict:
    return {"id": 11, "artist": "Mirel Wagner", "title": "The Dirt"}


def _row(wish_id: int) -> dict:
    return db.one("SELECT * FROM wishes WHERE id = ?", (wish_id,))


def _ei_nauhoitusta(*args, **kwargs):
    raise AssertionError("nauhoitusta ei pitäisi yrittää")


def test_onnistunut_nauhoitus_paattaa_toiveen(monkeypatch, channel):
    wish = worker.create("Mirel Wagner - The Dirt", channel_id=channel["id"])
    monkeypatch.setattr(capture, "attempt", lambda *a, **k: {"kind": "ok", "track": _track()})
    worker.run_wish(wish["id"])
    row = _row(wish["id"])
    assert row["state"] == "done"
    assert row["track_id"] == 11
    assert row["last_error"] == ""
    assert row["progress"] == worker.PHASE_TEXT["done"]


def test_kirjastosta_loytynyt_paattaa_toiveen(monkeypatch, channel):
    wish = worker.create("Mirel Wagner - The Dirt", channel_id=channel["id"])
    monkeypatch.setattr(capture, "attempt", lambda *a, **k: {"kind": "library", "track": _track()})
    worker.run_wish(wish["id"])
    row = _row(wish["id"])
    assert row["state"] == "done"
    assert row["track_id"] == 11


def test_kirjastossa_jo_oleva_ei_jaa_odottamaan(monkeypatch, channel):
    """Jo kirjastossa olevaa kappaletta ei jäädä kuuntelemaan radiosta tunneiksi."""
    track_id = db.execute(
        "INSERT INTO tracks (artist, title, rel_path, created_at) VALUES (?,?,?,?)",
        ("Mirel Wagner", "The Dirt", "tracks/x.m4a", 0),
    )
    monkeypatch.setattr(capture, "attempt", _ei_nauhoitusta)
    wish = worker.create("Mirel Wagner - The Dirt")
    worker.run_wish(wish["id"])
    row = _row(wish["id"])
    assert row["state"] == "done"
    assert row["track_id"] == track_id
    assert "kirjastosta" in row["progress"]


def test_ilman_osumaa_toive_jaa_odottamaan_radiosta(monkeypatch, channel):
    """Radiosta ei tärpännyt heti: toive ei lähde nettiin vaan jää kuuntelemaan."""
    wish = worker.create("Mirel Wagner - The Dirt", channel_id=channel["id"])
    monkeypatch.setattr(capture, "attempt", lambda *a, **k: {"kind": "nomatch", "error": "Ei osumaa"})
    worker.run_wish(wish["id"])
    row = _row(wish["id"])
    assert row["state"] == "waiting"
    assert row["last_error"] == "Ei osumaa"
    assert row["attempts"] == 1
    assert row["radio_until"] > time.time() + 23 * 3600  # oletus: vuorokausi radiolle


def test_ilman_nimettya_kanavaa_ei_kokeilla_sokkona(monkeypatch, channel):
    """Kanavia ei arvailla Shazam-kutsuilla: seuranta kertoo, kun kappale soi."""
    monkeypatch.setattr(capture, "attempt", _ei_nauhoitusta)
    wish = worker.create("Mirel Wagner - The Dirt")
    worker.run_wish(wish["id"])
    row = _row(wish["id"])
    assert row["state"] == "waiting"
    assert row["attempts"] == 0


def test_ei_kanavia_eika_latauslupaa_kirjaa_selkean_virheen():
    wish = worker.create("Mirel Wagner - The Dirt", allow_download=False)
    worker.run_wish(wish["id"])
    row = _row(wish["id"])
    assert row["state"] == "failed"
    assert "Ei käytössä olevia kanavia" in row["last_error"]


def test_valmis_toive_ei_aja_uudelleen(monkeypatch, channel):
    wish = worker.create("Mirel Wagner - The Dirt", channel_id=channel["id"])
    worker.finish(wish["id"], {"track": _track()})
    monkeypatch.setattr(capture, "attempt", _ei_nauhoitusta)
    worker.run_wish(wish["id"])
    assert _row(wish["id"])["state"] == "done"


def test_kanava_valitaan_jos_toive_sen_nimeaa(monkeypatch, channel):
    wish = worker.create("Mirel Wagner - The Dirt", channel_id=channel["id"])
    kutsutut: list[int] = []

    def tallenna(title, artist, channel_id, **kwargs):
        kutsutut.append(channel_id)
        return {"kind": "ok", "track": _track()}

    monkeypatch.setattr(capture, "attempt", tallenna)
    worker.run_wish(wish["id"])
    assert kutsutut == [channel["id"]]


def test_nimetty_kanava_kokeillaan_vain_kerran(monkeypatch, channel):
    wish = worker.create("Mirel Wagner - The Dirt", channel_id=channel["id"])
    kutsut = []
    monkeypatch.setattr(capture, "attempt", lambda *a, **k: kutsut.append(1) or {"kind": "nomatch"})
    worker.run_wish(wish["id"])
    worker.run_wish(wish["id"])  # esim. jono ajaa toiveen uudelleen
    assert len(kutsut) == 1
    assert _row(wish["id"])["state"] == "waiting"


def _nyt_soi(channel: dict, artist: str, title: str, ika: float = 5.0) -> None:
    db.execute(
        "INSERT INTO nowplaying (channel_id, raw, title, artist, source, updated_at) VALUES (?,?,?,?,?,?)",
        (channel["id"], f"{artist} - {title}", title, artist, "icy", time.time() - ika),
    )


def test_juuri_soiva_kappale_nauhoitetaan_heti(monkeypatch, channel):
    _nyt_soi(channel, "Mirel Wagner", "The Dirt")
    kutsutut = []
    monkeypatch.setattr(capture, "attempt",
                        lambda title, artist, channel_id, **k: kutsutut.append(channel_id)
                        or {"kind": "ok", "track": _track()})
    wish = worker.create("Mirel Wagner - The Dirt")
    worker.run_wish(wish["id"])
    assert kutsutut == [channel["id"]]
    assert _row(wish["id"])["state"] == "done"


def test_sama_kappale_samalta_kanavalta_ei_laukea_jaahdytysaikana(monkeypatch, channel):
    """Epäonnistunut yritys ei toistu heti samalta kanavalta samalle kappaleelle."""
    _nyt_soi(channel, "Mirel Wagner", "The Dirt")
    kutsut = []
    monkeypatch.setattr(capture, "attempt", lambda *a, **k: kutsut.append(1) or {"kind": "nomatch"})
    for _ in range(2):
        wish = worker.create("Mirel Wagner - The Dirt")
        worker.run_wish(wish["id"])
        assert _row(wish["id"])["state"] == "waiting"
    assert len(kutsut) == 1


def _odottava(channel: dict, **kwargs) -> int:
    wish = worker.create("Mirel Wagner - The Dirt", **kwargs)
    worker.run_wish(wish["id"])
    assert _row(wish["id"])["state"] == "waiting"
    return wish["id"]


def _tap(channel: dict):
    return type("Tap", (), {"channel": channel})()


def test_soiva_kappale_laukaisee_nauhoituksen_odottavalle_toiveelle(monkeypatch, channel):
    wish_id = _odottava(channel)
    lisatyt = []
    monkeypatch.setattr(worker.wish_queue, "add_capture", lambda w, c: lisatyt.append((w, c)))
    worker.on_now_playing(_tap(channel), {"title": "Joku Muu - Toinen", "artist": "Joku Muu", "song": "Toinen"}, "icy")
    assert lisatyt == []
    worker.on_now_playing(
        _tap(channel), {"title": "Mirel Wagner - The Dirt", "artist": "Mirel Wagner", "song": "The Dirt"}, "icy")
    assert lisatyt == [(wish_id, channel["id"])]


def test_shazamin_tunnistus_kelpaa_samoin(monkeypatch, channel):
    """Seurannan näytteestä tunnistettu kappale tulee samassa muodossa kuin kanavan oma tieto."""
    wish_id = _odottava(channel)
    lisatyt = []
    monkeypatch.setattr(worker.wish_queue, "add_capture", lambda w, c: lisatyt.append((w, c)))
    worker.on_now_playing(_tap(channel), {"title": "Mirel Wagner - The Dirt (Radio Edit)"}, "shazam")
    assert lisatyt == [(wish_id, channel["id"])]


def test_ei_automaattista_talteenottoa_jos_asetus_on_pois(monkeypatch, channel):
    _odottava(channel)
    monkeypatch.setitem(config._data, "auto_grab", False)
    lisatyt = []
    monkeypatch.setattr(worker.wish_queue, "add_capture", lambda w, c: lisatyt.append((w, c)))
    worker.on_now_playing(
        _tap(channel), {"title": "Mirel Wagner - The Dirt", "artist": "Mirel Wagner", "song": "The Dirt"}, "icy")
    assert lisatyt == []


def test_nauhoitus_valmistaa_odottavan_toiveen(monkeypatch, channel):
    wish_id = _odottava(channel)
    monkeypatch.setattr(capture, "attempt", lambda *a, **k: {"kind": "ok", "track": _track()})
    worker.run_capture(wish_id, channel["id"])
    assert _row(wish_id)["state"] == "done"


def test_vajaa_leike_palauttaa_toiveen_odottamaan(monkeypatch, channel):
    """Kesken jäänyt leike ei kelpaa: odotetaan seuraavaa soittokertaa."""
    wish_id = _odottava(channel)
    monkeypatch.setattr(capture, "attempt",
                        lambda *a, **k: {"kind": "partial", "error": "leike jäi vajaaksi (84 s, kappale 241 s)"})
    worker.run_capture(wish_id, channel["id"])
    row = _row(wish_id)
    assert row["state"] == "waiting"
    assert "vajaaksi" in row["last_error"]


def test_nauhoitusvirhe_ei_kaada_toivetta(monkeypatch, channel):
    wish_id = _odottava(channel)

    def rikki(*args, **kwargs):
        raise capture.CaptureError("Kanava ei anna ääntä (Testi)")

    monkeypatch.setattr(capture, "attempt", rikki)
    worker.run_capture(wish_id, channel["id"])
    row = _row(wish_id)
    assert row["state"] == "waiting"
    assert "ei anna ääntä" in row["last_error"]


def test_tarkistettava_leike_nakyy_valmiissa_toiveessa(monkeypatch, channel):
    wish_id = _odottava(channel)
    track = {**_track(), "review": "lyhyt leike (122 s, kappale 175 s)"}
    monkeypatch.setattr(capture, "attempt", lambda *a, **k: {"kind": "ok", "track": track})
    worker.run_capture(wish_id, channel["id"])
    row = _row(wish_id)
    assert row["state"] == "done"
    assert "tarkista" in row["progress"] and "122 s" in row["progress"]


def test_odotus_paattyy_ilman_latauslupaa_aikanaan(monkeypatch, channel):
    monkeypatch.setitem(config._data, "wish_max_days", 14)
    wish_id = _odottava(channel, allow_download=False)
    queue = worker.WishQueue()
    queue._tick_waiting()
    assert _row(wish_id)["state"] == "waiting"  # tuore toive jatkaa odottamista
    db.execute("UPDATE wishes SET started_at = ? WHERE id = ?", (time.time() - 15 * 86400, wish_id))
    queue._tick_waiting()
    row = _row(wish_id)
    assert row["state"] == "failed"
    assert "Ei soinut radiossa 14 vuorokaudessa" in row["last_error"]


def test_yrita_uudelleen_aloittaa_radio_odotuksen_alusta(channel, no_queue):
    wish_id = _odottava(channel)
    worker.fail(wish_id, "koe")
    db.execute("UPDATE wishes SET started_at = 1, radio_until = 1 WHERE id = ?", (wish_id,))
    worker.restart(wish_id)
    row = _row(wish_id)
    assert row["state"] == "queued" and row["last_error"] == ""
    assert row["radio_until"] > time.time() + 23 * 3600
    assert row["started_at"] > time.time() - 5
    assert wish_id in no_queue
