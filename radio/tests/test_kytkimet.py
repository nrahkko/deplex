"""0.4: nauhoituksen ja tunnistuksen kytkimet (Deplex: käyttäjä voi ottaa nauhoituksen pois).

Ilman nauhoitusta jäljelle jää live-radio, opas ja podcastit. Ilman Shazamia kanavan oma
kappaletieto (ICY) riittää, eikä seuranta ota näytteitä.
"""
from __future__ import annotations

import pytest
from fastapi.testclient import TestClient

from radiopaja import api, audio, db, recorder, worker
from radiopaja.config import config


@pytest.fixture
def client(monkeypatch):
    monkeypatch.setattr(api.registry, "sync", lambda: None)
    with TestClient(api.app) as test_client:
        yield test_client


@pytest.fixture
def ei_nauhoitusta(monkeypatch):
    monkeypatch.setitem(config._data, "recording", False)


@pytest.fixture
def ei_shazamia(monkeypatch):
    monkeypatch.setitem(config._data, "shazam", False)


def test_oletuksena_paalla(client):
    tila = client.get("/api/status").json()
    assert tila["recording"] is True and tila["shazam"] is True


def test_toive_kielletaan_ilman_nauhoitusta(client, ei_nauhoitusta, no_queue):
    vastaus = client.post("/api/wishes", json={"artist": "Esittäjä", "title": "Kappale"})
    assert vastaus.status_code == 403
    assert db.one("SELECT COUNT(*) n FROM wishes")["n"] == 0
    assert no_queue == []
    assert client.get("/api/status").json()["recording"] is False


def test_toiveen_muut_toiminnot_kielletaan(client, ei_nauhoitusta):
    wish_id = db.execute(
        "INSERT INTO wishes (query, title, artist, state, created_at, updated_at) VALUES ('a','a','b','waiting',0,0)"
    )
    for polku in ("retry", "download", "allow"):
        assert client.post(f"/api/wishes/{wish_id}/{polku}", json={}).status_code == 403, polku


def test_live_ja_podcastit_toimivat_ilman_nauhoitusta(client, ei_nauhoitusta):
    assert client.get("/api/guide").status_code == 200
    assert client.get("/api/channels").status_code == 200
    assert client.get("/api/podcasts").status_code == 200


def test_kappaleen_vaihto_ei_nauhoita_ilman_nauhoitusta(ei_nauhoitusta, channel, monkeypatch):
    db.execute(
        "INSERT INTO wishes (query, title, artist, state, created_at, updated_at) "
        "VALUES ('Esittäjä - Kappale','Kappale','Esittäjä','waiting',0,0)"
    )
    otetut: list = []
    monkeypatch.setattr(worker.wish_queue, "add_capture", lambda *a: otetut.append(a))

    class Tap:
        pass

    tap = Tap()
    tap.channel = channel
    worker.on_now_playing(tap, {"artist": "Esittäjä", "title": "Kappale"})
    assert otetut == []
    monkeypatch.setitem(config._data, "recording", True)
    worker.on_now_playing(tap, {"artist": "Esittäjä", "title": "Kappale"})
    assert len(otetut) == 1


def test_tunnistus_pois(ei_shazamia, tmp_path, monkeypatch):
    naytteet: list = []
    monkeypatch.setattr(audio._worker, "call", lambda *a: naytteet.append(a))
    nayte = tmp_path / "n.wav"
    nayte.write_bytes(b"RIFF")
    tulos = audio.recognize(nayte)
    assert tulos == {"ok": False, "error": audio.SHAZAM_POIS}
    assert naytteet == []


def test_seuranta_ei_ota_naytteita_ilman_shazamia(ei_shazamia, monkeypatch):
    kysytty: list = []
    monkeypatch.setattr(recorder.db, "rows", lambda *a, **k: kysytty.append(a) or [])
    recorder.monitor._tick()
    assert kysytty == []


def test_skannaus_ja_tutka_kielletaan_ilman_shazamia(client, ei_shazamia):
    assert client.post("/api/scan").status_code == 409
    assert client.get("/api/radar", params={"term": "Esittäjä - Kappale"}).status_code == 409


def test_ymparisto_voittaa(monkeypatch):
    monkeypatch.setenv("RADIOPAJA_RECORDING", "0")
    monkeypatch.setenv("RADIOPAJA_SHAZAM", "false")
    ymparisto = config._env()
    assert ymparisto["recording"] is False and ymparisto["shazam"] is False


def test_aloituskanavat_pois(monkeypatch):
    import radiopaja.main as m

    monkeypatch.setenv("RADIOPAJA_SEED", "0")
    # conftest korvaa seed_channelsin: kutsutaan alkuperäistä lähdekoodin funktiota
    import importlib

    tuore = importlib.reload(m)
    try:
        tuore.seed_channels()
        assert db.one("SELECT COUNT(*) n FROM channels")["n"] == 0
        monkeypatch.setenv("RADIOPAJA_SEED", "1")
        tuore.seed_channels()
        assert db.one("SELECT COUNT(*) n FROM channels")["n"] == len(tuore.SEED)
    finally:
        tuore.seed_channels = lambda: None


def test_live_pois(client, monkeypatch, channel):
    monkeypatch.setitem(config._data, "live", False)
    assert client.get("/api/guide").status_code == 403
    assert client.post("/api/demand", json={}).status_code == 403
    assert client.get(f"/api/channels/{channel['id']}/listen").status_code == 403
    tila = client.get("/api/status").json()
    assert tila["live"] is False and tila["podcast"] is True
    assert client.get("/api/podcasts").status_code == 200


def test_podcastit_pois(client, monkeypatch):
    monkeypatch.setitem(config._data, "podcast", False)
    assert client.get("/api/podcasts").status_code == 403
    assert client.post("/api/podcasts", json={"url": "https://example.org/feed.xml"}).status_code == 403
    assert client.get("/api/guide").status_code == 200
    assert client.get("/api/status").json()["podcast"] is False


def test_ymparisto_live_ja_podcast(monkeypatch):
    monkeypatch.setenv("RADIOPAJA_LIVE", "0")
    monkeypatch.setenv("RADIOPAJA_PODCAST", "0")
    ymparisto = config._env()
    assert ymparisto["live"] is False and ymparisto["podcast"] is False
