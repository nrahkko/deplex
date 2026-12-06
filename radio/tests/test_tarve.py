"""Kuuntelu tarpeen mukaan: kanavat auki vain, kun jokin niitä tarvitsee."""
from __future__ import annotations

import time

import pytest

from radiopaja import audio, db, radio, recorder
from radiopaja.config import config


@pytest.fixture(autouse=True)
def tarpeen_mukaan(monkeypatch):
    monkeypatch.setitem(config._data, "monitor_mode", "demand")
    monkeypatch.setitem(config._data, "demand_linger_seconds", 0)
    monkeypatch.setitem(config._data, "icy_trust_seconds", 420)
    recorder.demand.clear()


class Lukija:
    """Kanavalukijan kaksoinen: kirjaa käynnistykset ja pysäytykset, ei verkkoa."""

    kaynnistetyt: list[int] = []
    pysaytetyt: list[int] = []

    def __init__(self, row: dict) -> None:
        self.row = row

    def start(self) -> None:
        Lukija.kaynnistetyt.append(self.row["id"])

    def stop(self) -> None:
        Lukija.pysaytetyt.append(self.row["id"])

    def halt(self) -> None:
        Lukija.pysaytetyt.append(self.row["id"])


@pytest.fixture
def rekisteri(monkeypatch):
    Lukija.kaynnistetyt, Lukija.pysaytetyt = [], []
    monkeypatch.setattr(radio, "ChannelTap", Lukija)
    return recorder.ChannelRegistry()  # oma rekisteri: oikea sync ilman verkkoa


def _toive(state: str) -> int:
    now = time.time()
    return db.execute(
        "INSERT INTO wishes (query, title, artist, state, created_at, updated_at) VALUES (?,?,?,?,?,?)",
        ("A - B", "B", "A", state, now, now),
    )


def test_ilman_tarvetta_kanavia_ei_kuunnella(rekisteri, channel):
    assert not recorder.demand.active()
    rekisteri.sync()
    assert rekisteri.taps == {}
    assert Lukija.kaynnistetyt == []


def test_odottava_toive_avaa_kanavat_ja_valmistuminen_sulkee_ne(rekisteri, channel):
    wish_id = _toive("waiting")
    assert recorder.demand.reason() == "toive"
    rekisteri.sync()
    assert list(rekisteri.taps) == [channel["id"]]
    assert Lukija.kaynnistetyt == [channel["id"]]

    db.execute("UPDATE wishes SET state = 'done' WHERE id = ?", (wish_id,))
    assert not recorder.demand.active()
    rekisteri.sync()
    assert rekisteri.taps == {}
    assert Lukija.pysaytetyt == [channel["id"]]


def test_kuuntelu_jatkuu_hetken_toiveen_valmistuttua(monkeypatch, channel):
    """Seuraava toive saa valmiin puskurin: kanavia ei avata ja suljeta vuorotellen."""
    monkeypatch.setitem(config._data, "demand_linger_seconds", 300)
    wish_id = _toive("waiting")
    assert recorder.demand.active()
    db.execute("UPDATE wishes SET state = 'done' WHERE id = ?", (wish_id,))
    assert recorder.demand.reason() == "toive"


def test_nettihaussa_oleva_toive_ei_pida_kanavia_auki(channel):
    _toive("downloading")
    _toive("failed")
    assert not recorder.demand.active()


def test_jatkuva_tila_kuuntelee_aina(monkeypatch, rekisteri, channel):
    monkeypatch.setitem(config._data, "monitor_mode", "always")
    assert recorder.demand.reason() == "jatkuva"
    rekisteri.sync()
    assert list(rekisteri.taps) == [channel["id"]]


def test_pyynto_pitaa_kuuntelun_paalla_maaraajan(channel):
    recorder.demand.lease(60, "skannaus")
    assert recorder.demand.reason() == "skannaus"
    recorder.demand.clear()
    assert not recorder.demand.active()


def test_pois_kytketty_kanava_ei_aukea(rekisteri, channel):
    db.execute("UPDATE channels SET enabled = 0 WHERE id = ?", (channel["id"],))
    _toive("waiting")
    rekisteri.sync()
    assert rekisteri.taps == {}


def _kaksoinen(lahde: str, meta: dict, ika: float = 5.0):
    return type("Tap", (), {
        "state": "live", "meta_source": lahde, "last_meta": meta, "meta_ts": time.time() - ika,
        "buffer": type("B", (), {"newest": staticmethod(lambda: 1_000.0),
                                 "oldest": staticmethod(lambda: 0.0)})(),
    })()


KAPPALE = {"title": "Sade - Smooth Operator", "artist": "Sade", "song": "Smooth Operator"}


def _tikki(monkeypatch, channel, tap) -> list[int]:
    monitor = recorder.Monitor()
    tehdyt: list[int] = []
    monkeypatch.setitem(recorder.registry.taps, channel["id"], tap)
    monkeypatch.setattr(monitor, "_sample", lambda c, t, w: tehdyt.append(c["id"]))
    monkeypatch.setattr(monitor, "_sweep", lambda: None)
    monkeypatch.setattr(audio, "pending", lambda: 0)
    monitor._tick()
    return tehdyt


def test_kanavan_oma_tieto_korvaa_shazam_naytteen(monkeypatch, channel):
    assert _tikki(monkeypatch, channel, _kaksoinen("icy", KAPPALE)) == []


def test_vanhentunut_kanavan_tieto_palauttaa_shazamin(monkeypatch, channel):
    assert _tikki(monkeypatch, channel, _kaksoinen("icy", KAPPALE, ika=1000)) == [channel["id"]]


def test_pelkka_ohjelman_nimi_ei_kelpaa_kanavan_tiedoksi(monkeypatch, channel):
    tap = _kaksoinen("icy", {"title": "Aamulypsy", "song": "Aamulypsy"})
    assert not recorder.icy_fresh(tap)
    assert _tikki(monkeypatch, channel, tap) == [channel["id"]]


def test_shazamin_tunnistus_ei_ole_kanavan_omaa_tietoa(monkeypatch, channel):
    assert _tikki(monkeypatch, channel, _kaksoinen("shazam", KAPPALE)) == [channel["id"]]


def test_asetuksella_shazam_kaikille_kanaville(monkeypatch, channel):
    monkeypatch.setitem(config._data, "icy_trust_seconds", 0)
    assert _tikki(monkeypatch, channel, _kaksoinen("icy", KAPPALE)) == [channel["id"]]


def _yksi_kierros(monkeypatch) -> list[int]:
    monitor = recorder.Monitor()
    kutsut: list[int] = []
    monkeypatch.setattr(monitor, "_tick", lambda: kutsut.append(1))
    monkeypatch.setattr(monitor, "_sweep", lambda: None)
    monkeypatch.setattr(monitor._stop, "wait", lambda seconds: monitor._stop.set())
    monitor._loop()
    return kutsut


def test_lepotilassa_seuranta_ei_ota_naytteita(monkeypatch, channel):
    assert _yksi_kierros(monkeypatch) == []


def test_avoin_toive_herattaa_seurannan(monkeypatch, channel):
    _toive("waiting")
    assert _yksi_kierros(monkeypatch) == [1]


def test_kappaleen_vaihtuminen_ilmoitetaan_kuuntelijalle(monkeypatch, channel):
    """Kanavan oma tieto laukaisee tarkistuksen heti, kun kappale vaihtuu, ei saman toistuessa."""
    saadut = []
    monkeypatch.setattr(radio, "on_title_change", lambda tap, meta, source: saadut.append((meta["title"], source)))
    tap = radio.ChannelTap(channel)
    tap._store_meta({"title": "Sade - Smooth Operator", "artist": "Sade", "song": "Smooth Operator"})
    tap._store_meta({"title": "Sade - Smooth Operator", "artist": "Sade", "song": "Smooth Operator"})
    tap._store_meta({"title": "A - B", "artist": "A", "song": "B"}, source="shazam")
    assert saadut == [("Sade - Smooth Operator", "icy"), ("A - B", "shazam")]


def test_kuuntelijan_virhe_ei_kaada_lukijaa(monkeypatch, channel):
    def rikki(tap, meta, source):
        raise RuntimeError("koe")

    monkeypatch.setattr(radio, "on_title_change", rikki)
    radio.ChannelTap(channel)._store_meta({"title": "A - B", "artist": "A", "song": "B"})
    assert db.one("SELECT title FROM nowplaying WHERE channel_id = ?", (channel["id"],))["title"] == "B"


def test_nyt_soi_kysely_ei_jata_kanavaa_kuunteluun(monkeypatch, channel):
    """Yhden kanavan kysely lukee virran alun eikä avaa pysyvää lukijaa."""

    class Lyhyt:
        def __init__(self, url):
            pass

        def open(self):
            pass

        def chunks(self):
            yield b"", {"title": "Sade - Smooth Operator", "artist": "Sade", "song": "Smooth Operator"}

        def close(self):
            pass

    monkeypatch.setattr(radio, "StreamReader", Lyhyt)
    recorder.registry.taps.pop(channel["id"], None)
    tulos = recorder.now_playing(channel["id"], force=True)
    assert tulos["ok"] and tulos["artist"] == "Sade"
    assert channel["id"] not in recorder.registry.taps
