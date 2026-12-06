"""Seurannan näytteet ja niiden siivous."""
from __future__ import annotations

import time

from radiopaja import audio, db, recorder
from radiopaja.config import config


def test_vanhat_naytteet_siivotaan_aika_ajoin(monkeypatch):
    monitor = recorder.Monitor()
    vanha = config.tmp_dir / "mon-1-vanha.wav"
    tuore = config.tmp_dir / "mon-1-tuore.wav"
    vanha.write_bytes(b"x")
    tuore.write_bytes(b"x")
    kolme_tuntia = time.time() - 3 * 3600
    import os

    os.utime(vanha, (kolme_tuntia, kolme_tuntia))

    monitor._sweep()
    assert not vanha.exists()
    assert tuore.exists()


def test_siivous_ei_toistu_joka_kierroksella():
    monitor = recorder.Monitor()
    vanha = config.tmp_dir / "mon-2-x.wav"
    vanha.write_bytes(b"x")
    monitor._sweep()
    assert monitor._swept > 0
    vanha.write_bytes(b"x")  # uusi tiedosto samalla nimellä
    monitor._sweep()  # äsken siivottu: ei uutta kierrosta
    assert vanha.exists()
    monitor._swept -= recorder.SWEEP_SECONDS + 1
    import os
    import time as _t

    kolme_tuntia = _t.time() - 3 * 3600
    os.utime(vanha, (kolme_tuntia, kolme_tuntia))
    monitor._sweep()
    assert not vanha.exists()


def test_sama_kappale_pitaa_nyt_soi_tiedon_tuoreena(monkeypatch, channel):
    """Toistuva tunnistus ei saa jättää vanhentunutta aikaleimaa."""
    monitor = recorder.Monitor()
    meta_key = {"title": "Sade - Smooth Operator", "artist": "Sade", "song": "Smooth Operator"}
    tallennetut = []

    class Tap:
        state = "live"
        buffer = None

        def __init__(self):
            self.newest = lambda: 0
            self.buffer = type("B", (), {"newest": staticmethod(lambda: 1_000_000.0),
                                         "oldest": staticmethod(lambda: 999_000.0),
                                         "slice": staticmethod(lambda a, b: b"\0" * 40_000)})()

        def _store_meta(self, meta, source="icy"):
            tallennetut.append(dict(meta))

    tap = Tap()
    monkeypatch.setattr(recorder.radio, "to_wav", lambda data, path, **kw: path.write_bytes(b"x"))
    monkeypatch.setattr(recorder, "recognize", lambda path: {"ok": True, **meta_key})
    monitor._sample(channel, tap, 12.0)
    monitor._sample(channel, tap, 12.0)
    assert len(tallennetut) == 2  # myös toinen tunnistus päivittää tiedon


def test_nayte_kirjoitetaan_monoina(monkeypatch, channel):
    """Tunnistusnäyte on mono 22 kHz: neljäsosa wav-koosta, Shazam tunnistaa silti."""
    monitor = recorder.Monitor()
    kutsut = []

    class Tap:
        state = "live"

        def __init__(self):
            self.buffer = type("B", (), {"newest": staticmethod(lambda: 1_000_000.0),
                                         "oldest": staticmethod(lambda: 999_000.0),
                                         "slice": staticmethod(lambda a, b: b"\0" * 40_000)})()

        def _store_meta(self, meta, source="icy"):
            pass

    monkeypatch.setattr(recorder.radio, "to_wav",
                        lambda data, path, **kw: kutsut.append(kw) or path.write_bytes(b"x"))
    monkeypatch.setattr(recorder, "recognize", lambda path: {"ok": True, "artist": "A", "title": "B"})
    monitor._sample(channel, Tap(), 12.0)
    assert kutsut == [{"channels": 1, "sample_rate": 22050}]


def test_seuranta_harventaa_naytteita_kun_kanavia_on_paljon(monkeypatch):
    """8 kanavaa ylittää Shazamin kiintiön: näytteitä otetaan harvemmin, ei jonoa."""
    from radiopaja import radio

    monitor = recorder.Monitor()
    tehdyt = []

    class Tap:
        state = "live"

    channels = []
    for i in range(8):
        cid = db.execute("INSERT INTO channels (name, url, created_at) VALUES (?,?,?)",
                         (f"K{i}", f"http://x{i}", 0))
        channels.append(cid)
        tap = Tap()
        tap.buffer = type("B", (), {"newest": staticmethod(lambda: 1_000.0),
                                    "oldest": staticmethod(lambda: 0.0)})()
        recorder.registry.taps[cid] = tap

    monkeypatch.setattr(monitor, "_sample", lambda c, t, w: tehdyt.append(c["id"]))
    monkeypatch.setattr(monitor, "_sweep", lambda: None)
    monkeypatch.setattr(audio, "pending", lambda: 0)
    monitor._tick()
    assert len(tehdyt) == recorder.MAX_INFLIGHT  # kerralla vain purskeen verran
    while len(tehdyt) < 8:  # kierrokset jatkuvat, kunnes kaikki on näytteistetty
        monitor._busy.clear()  # oikea _sample vapauttaisi kanavan itse
        monitor._tick()
    tehdyt.clear()
    monitor._busy.clear()
    monitor._tick()  # kaikki juuri näytteistetty: väli 165 s ei ole täynnä
    assert tehdyt == []


def test_rikkinainen_nayte_ei_kaada_seurantaa(monkeypatch, channel):
    """Kirjoitusvirhe kirjataan varoituksena ja kanava vapautetaan uutta yritystä varten."""
    from radiopaja import radio

    monitor = recorder.Monitor()

    class Tap:
        state = "live"
        buffer = type("B", (), {"newest": staticmethod(lambda: 1_000_000.0),
                                "slice": staticmethod(lambda a, b: b"\0" * 40_000)})()

    def räjähtää(data, path, **kw):
        raise radio.RadioError("WAV-kirjoitus epäonnistui: Header missing")

    monkeypatch.setattr(recorder.radio, "to_wav", räjähtää)
    monitor._busy.add(channel["id"])
    monitor._sample(channel, Tap(), 12.0)
    assert channel["id"] not in monitor._busy


def test_skannaus_saa_kayttaa_kiintion_yksin(monkeypatch):
    """Skannauksen ajaksi seuranta ei ota näytteitä, jotta skannaus ei odota jonoa."""
    monitor = recorder.Monitor()
    tehdyt = []
    monkeypatch.setattr(monitor, "_sample", lambda c, t, w: tehdyt.append(c))
    monkeypatch.setattr(monitor, "_sweep", lambda: None)
    monkeypatch.setattr(audio, "pending", lambda: 0)
    monitor.hold(60)
    monitor._tick()
    assert tehdyt == []


def test_yhtaa_aikaa_rajallinen_maara_naytteita(monkeypatch):
    """Käynnistyksessä kaikki kanavat eivät saa lähteä yhtä aikaa: jono kestäisi muuten."""
    from radiopaja import radio

    monitor = recorder.Monitor()
    tehdyt = []

    class Tap:
        state = "live"
        buffer = type("B", (), {"newest": staticmethod(lambda: 1_000.0),
                                "oldest": staticmethod(lambda: 0.0)})()

    for i in range(5):
        cid = db.execute("INSERT INTO channels (name, url, created_at) VALUES (?,?,?)",
                         (f"I{i}", f"http://i{i}", 0))
        recorder.registry.taps[cid] = Tap()

    monkeypatch.setattr(monitor, "_sweep", lambda: None)
    monkeypatch.setattr(audio, "pending", lambda: 0)
    monkeypatch.setattr(recorder.threading, "Thread",
                        lambda target, args, daemon: type("T", (), {"start": lambda self: tehdyt.append(args[0])})())
    monitor._tick()
    assert len(tehdyt) == recorder.MAX_INFLIGHT


def test_epaonnnistunut_kanava_saa_pidemman_naytteen(monkeypatch, channel):
    """Klassinen/puhe ei löydy 10 s näytteestä: parin yrityksen jälkeen näyte pitenee."""
    monitor = recorder.Monitor()
    pituudet = []
    monkeypatch.setattr(monitor, "_sample", lambda c, t, w: pituudet.append(w))
    monkeypatch.setattr(monitor, "_sweep", lambda: None)
    monkeypatch.setattr(audio, "pending", lambda: 0)
    tap = type("T", (), {"state": "live",
                        "buffer": type("B", (), {"newest": staticmethod(lambda: 1_000.0),
                                                 "oldest": staticmethod(lambda: 0.0)})()})()
    recorder.registry.taps[channel["id"]] = tap

    monitor._tick()
    assert pituudet == [pituudet[0]]
    assert pituudet[0] == float(recorder.config.get("match_seconds"))
    monitor._busy.clear()
    monitor._fails[channel["id"]] = recorder.FAILS_BEFORE_LONG
    monitor._last_sample.clear()
    monitor._tick()
    assert pituudet[-1] == recorder.LONG_WINDOW


def test_kauimmin_naytteistamaton_kanava_menee_edelle(monkeypatch, channel):
    """Kerralla lähtee vain kaksi: listan loppupää ei saa jäädä nälkään."""
    from radiopaja import radio

    monitor = recorder.Monitor()
    tehdyt = []

    class Tap:
        state = "live"
        buffer = type("B", (), {"newest": staticmethod(lambda: 1_000.0),
                                "oldest": staticmethod(lambda: 0.0)})()

    recorder.registry.taps.clear()  # muiden testien lukijat pois tieltä
    kanavat = []
    for i in range(3):
        cid = db.execute("INSERT INTO channels (name, url, created_at) VALUES (?,?,?)",
                         (f"J{i}", f"http://j{i}", 0))
        kanavat.append(cid)
        recorder.registry.taps[cid] = Tap()

    monitor._last_sample[kanavat[0]] = 900.0  # äskettäin näytteistetty
    monitor._last_sample[kanavat[1]] = 500.0
    monkeypatch.setattr(monitor, "_sample", lambda c, t, w: tehdyt.append(c["id"]))
    monkeypatch.setattr(monitor, "_sweep", lambda: None)
    monkeypatch.setattr(audio, "pending", lambda: 0)
    monitor._tick()
    assert tehdyt == [kanavat[2], kanavat[1]]


def test_tunnistumaton_pitka_nayte_kirjataan_korkeintaan_kymmenen_minuutin_valien(monkeypatch, channel):
    """Puhekanavalla huti toistuu joka kierros: loki ei saa tulvia."""
    from radiopaja import radio

    kirjatut = []
    monkeypatch.setattr(db, "log", lambda level, msg: kirjatut.append(msg))
    monkeypatch.setattr(recorder, "recognize", lambda path: {"ok": False, "error": "Ei osumaa"})
    monkeypatch.setattr(radio, "to_wav", lambda data, path, **kw: 22.0)

    monitor = recorder.Monitor()
    tap = type("T", (), {"state": "live", "_store_meta": staticmethod(lambda m: None),
                        "buffer": type("B", (), {"newest": staticmethod(lambda: 10_000.0),
                                                 "slice": staticmethod(lambda a, b: b"\0" * 40_000)})()})()
    monitor._sample(channel, tap, recorder.LONGEST_WINDOW)
    monitor._sample(channel, tap, recorder.LONGEST_WINDOW)
    assert len(kirjatut) == 1


def test_puhekanavalla_nayte_pitenee_toiseen_kertaan(monkeypatch, channel):
    """Pelkkä 22 s ei riitä puheohjelmaan: pitkään epäonnistuva kanava saa 40 s."""
    monitor = recorder.Monitor()
    pituudet = []
    monkeypatch.setattr(monitor, "_sample", lambda c, t, w: pituudet.append(w))
    monkeypatch.setattr(monitor, "_sweep", lambda: None)
    monkeypatch.setattr(audio, "pending", lambda: 0)
    tap = type("T", (), {"state": "live",
                        "buffer": type("B", (), {"newest": staticmethod(lambda: 1_000.0),
                                                 "oldest": staticmethod(lambda: 0.0)})()})()
    recorder.registry.taps[channel["id"]] = tap

    monitor._fails[channel["id"]] = recorder.FAILS_BEFORE_LONGEST
    monitor._tick()
    assert pituudet == [recorder.LONGEST_WINDOW]


def test_nahtyjen_tunnistusten_muisti_siivoaa_vanhat(monkeypatch, channel):
    """Muisti ei kasva rajatta: retention-asetuksen ylittävät rivit poistuvat."""
    monitor = recorder.Monitor()
    vanha = time.time() - 90 * 86400
    monitor._seen[(channel["id"], "vanha")] = vanha
    monitor._seen[(channel["id"], "tuore")] = time.time()
    monkeypatch.setitem(config._data, "seen_retention_days", 60)
    monitor._swept = 0.0
    monitor._sweep()
    assert (channel["id"], "vanha") not in monitor._seen
    assert (channel["id"], "tuore") in monitor._seen
