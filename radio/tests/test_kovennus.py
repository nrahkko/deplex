"""Rajapinnan kovennus: mitä palvelu ei saa tehdä, kun se näkyy muille kuin omalle koneelle."""
from __future__ import annotations

import pytest
from fastapi.testclient import TestClient

from radiopaja import api, db, lataus, verkko
from radiopaja.config import config


@pytest.fixture
def client(monkeypatch):
    monkeypatch.setattr(api.registry, "sync", lambda: None)
    with TestClient(api.app) as test_client:
        yield test_client


@pytest.fixture
def moottori(monkeypatch):
    monkeypatch.setitem(config._data, "engine", True)


def _kappale() -> int:
    path = config.track_dir / "koe.m4a"
    path.write_bytes(b"x" * 100)
    return db.execute(
        "INSERT INTO tracks (artist, title, rel_path, source_kind, created_at) VALUES (?,?,?,?,?)",
        ("Esittäjä", "Kappale", "tracks/koe.m4a", "radio", 0),
    )


def test_seurannan_tilan_lukeminen_ei_kytke_sita(client):
    ennen = client.get("/api/monitor").json()
    for _ in range(3):
        assert client.get("/api/monitor").json()["monitor"] == ennen["monitor"]
    assert ennen["mode"] == "demand" and ennen["listening"] is False


def test_kopiointi_vaatii_post_pyynnon(client):
    assert client.get(f"/api/tracks/{_kappale()}/copy").status_code == 405


def test_kopiointi_vain_kotikansion_alle(client, tmp_path):
    vastaus = client.post(f"/api/tracks/{_kappale()}/copy", params={"target": str(tmp_path)})
    assert vastaus.status_code == 400
    assert "kotikansion" in vastaus.json()["detail"]
    assert list(tmp_path.iterdir()) == []


def test_moottoritilassa_ei_kopiointia_palvelimen_levylle(client, moottori):
    assert client.post(f"/api/tracks/{_kappale()}/copy").status_code == 404


def test_tunnistus_ei_hyvaksy_polkuja(client):
    for nimi in ("../../etc/passwd", "ali/nayte.wav", "/etc/passwd", ".."):
        assert client.post("/api/recognize", json={"file": nimi}).status_code == 400, nimi
    assert client.post("/api/recognize", json={"file": "puuttuu.wav"}).status_code == 404


def test_kaynnistyksen_asetuksia_ei_muuteta_rajapinnasta(client):
    for avain, arvo in (("data_dir", "/tmp/muualle"), ("host", "0.0.0.0"), ("port", 1), ("engine", True),
                        ("ui", False)):
        vastaus = client.patch("/api/settings", json={avain: arvo})
        assert vastaus.status_code == 403, avain
        assert avain in vastaus.json()["detail"]
    # sama arvo kuin ennen kelpaa: lomake saa lähettää kaikki kenttänsä
    assert client.patch("/api/settings", json={"host": config.get("host"), "match_seconds": 12}).status_code == 200


def test_omalla_koneella_recorderin_osoitteen_saa_asettaa(client):
    assert client.patch("/api/settings", json={"radio_recorder_base": "http://recorder.local:4711"}).status_code == 200
    assert client.patch("/api/settings", json={"radio_recorder_base": None}).status_code == 200


def test_moottoritilassa_polut_ja_osoitteet_on_lukittu(client, moottori):
    assert client.patch("/api/settings", json={"radio_recorder_base": "http://10.0.0.1"}).status_code == 403
    assert client.patch("/api/settings", json={"download_dir": "/tmp/x"}).status_code == 403
    assert client.patch("/api/settings", json={"library_dir": "/tmp/y"}).status_code == 403
    assert client.patch("/api/settings", json={"match_seconds": 14}).status_code == 200
    assert client.patch("/api/settings", json={"match_seconds": 12}).status_code == 200


def test_uusien_asetusten_rajat(client):
    assert client.patch("/api/settings", json={"monitor_mode": "joskus"}).status_code == 400
    assert client.patch("/api/settings", json={"download_daily_limit": -1}).status_code == 400
    assert client.patch("/api/settings", json={"radio_wait_hours": 10_000}).status_code == 400
    ok = client.patch("/api/settings", json={"monitor_mode": "always", "download_daily_limit": 3,
                                             "radio_wait_hours": 6})
    assert ok.status_code == 200
    assert ok.json()["settings"]["download_daily_limit"] == 3
    client.patch("/api/settings", json={"monitor_mode": "demand", "download_daily_limit": 5,
                                        "radio_wait_hours": 24})


OSOITTEET = {
    "sisainen.example": "192.168.68.13", "mesh.example": "100.64.0.7", "oma.example": "127.0.0.1",
    "julkinen.example": "93.184.216.34", "linkki.example": "169.254.169.254",
}


@pytest.fixture
def nimipalvelu(monkeypatch):
    def haku(host, port, **kwargs):
        if host not in OSOITTEET:
            raise verkko.socket.gaierror("ei löydy")
        return [(2, 1, 6, "", (OSOITTEET[host], port))]

    monkeypatch.setattr(verkko.socket, "getaddrinfo", haku)


def test_moottoritilassa_kanava_ei_saa_johtaa_sisaverkkoon(client, moottori, nimipalvelu):
    for isanta in ("sisainen.example", "mesh.example", "oma.example", "linkki.example"):
        vastaus = client.post("/api/channels", json={"name": "X", "url": f"http://{isanta}:8000/virta"})
        assert vastaus.status_code == 400, isanta
        assert "sisäverkkoon" in vastaus.json()["detail"]
    assert client.post("/api/channels", json={"url": "http://tuntematon.example/v"}).status_code == 400
    assert client.post("/api/channels", json={"url": "http://kayttaja:salasana@julkinen.example/v"}).status_code == 400
    ok = client.post("/api/channels", json={"name": "Julkinen", "url": "http://julkinen.example:8000/virta"})
    assert ok.status_code == 200
    # osoitteen vaihto tarkistetaan samoin
    assert client.patch(f"/api/channels/{ok.json()['id']}",
                        json={"url": "http://sisainen.example/v"}).status_code == 400


def test_moottoritilassa_erikseen_sallittu_isanta_kelpaa(client, moottori, nimipalvelu, monkeypatch):
    monkeypatch.setitem(config._data, "allowed_hosts", "sisainen.example, toinen.example")
    assert client.post("/api/channels", json={"url": "http://sisainen.example:8000/oma"}).status_code == 200


def test_omalla_koneella_sisaverkon_kanava_kelpaa(client):
    assert client.post("/api/channels", json={"url": "http://192.168.1.10:8000/virta"}).status_code == 200


def test_avain_vaaditaan_kun_se_on_asetettu(client, monkeypatch, tmp_path):
    tiedosto = tmp_path / "avain"
    tiedosto.write_text("koeavain-123\n", encoding="utf-8")
    monkeypatch.setenv("RADIOPAJA_API_KEY_FILE", str(tiedosto))
    assert client.get("/api/status").status_code == 401
    assert client.get("/api/status", headers={"X-Radiopaja-Avain": "vaara"}).status_code == 401
    assert client.get("/api/status", headers={"X-Radiopaja-Avain": "koeavain-123"}).status_code == 200
    assert client.post("/api/wishes", json={"query": "A - B"}).status_code == 401
    assert client.get("/api/health").status_code == 200  # terveystarkistus ilman avainta


def test_lukukelvoton_avaintiedosto_sulkee_rajapinnan(client, monkeypatch, tmp_path):
    monkeypatch.setenv("RADIOPAJA_API_KEY_FILE", str(tmp_path / "puuttuu"))
    assert client.get("/api/status").status_code == 401
    assert client.get("/api/status", headers={"X-Radiopaja-Avain": ""}).status_code == 401


def test_moottoritilassa_ei_rajapinnan_ohjesivua(client, moottori):
    assert client.get("/api/docs").status_code == 404
    assert client.get("/openapi.json").status_code == 404


def test_selainsivun_voi_kytkea_pois(client, monkeypatch):
    assert client.get("/").status_code == (200 if api.STATIC.exists() else 404)
    monkeypatch.setitem(config._data, "ui", False)
    assert client.get("/").status_code == 404
    assert client.get("/static/index.html").status_code == 404
    assert client.get("/api/health").status_code == 200


def test_toiveen_latauslupa_ja_odotus_rajapinnasta(client, channel):
    toive = client.post("/api/wishes", json={"query": "Esittäjä - Kappale", "allow_download": False,
                                             "radio_wait_hours": 2, "origin": "media"}).json()
    assert toive["allow_download"] == 0 and toive["origin"] == "media"
    assert abs(toive["radio_until"] - toive["created_at"] - 7200) < 2
    sallittu = client.post(f"/api/wishes/{toive['id']}/allow", json={"allow": True}).json()
    assert sallittu["allow_download"] == 1
    assert client.post("/api/wishes", json={"query": "A - B", "radio_wait_hours": "kissa"}).status_code == 400
    assert client.post("/api/wishes", json={"query": "A - B", "radio_wait_hours": 9999}).status_code == 400
    assert client.post("/api/wishes/999/download").status_code == 404
    assert client.post("/api/wishes/999/allow", json={"allow": True}).status_code == 404


def test_nettihaku_heti_vaatii_luvan(client, channel):
    toive = client.post("/api/wishes", json={"query": "Esittäjä - Kappale", "allow_download": False}).json()
    assert client.post(f"/api/wishes/{toive['id']}/download").status_code == 403


def test_tila_kertoo_latausten_kiintion_ja_kuuntelun(client):
    tila = client.get("/api/status").json()
    assert tila["version"] == "0.6"
    assert tila["downloads"]["limit"] == 5 and tila["downloads"]["used"] == 0
    assert tila["listening"] is False and tila["engine"] is False
    # ilman nettihaun lisäosaa hakuja ei ole yhtään: toiveet odottavat radiota
    odotettu = 5 if lataus.installed() else 0
    assert tila["downloads"]["installed"] is lataus.installed()
    assert client.get("/api/wishes").json()["downloads"]["left"] == odotettu


def test_odottavan_toiveen_tilanne_lasketaan_listaan(client, channel):
    toive = client.post("/api/wishes", json={"query": "Esittäjä - Kappale"}).json()
    db.execute("UPDATE wishes SET state = 'waiting' WHERE id = ?", (toive["id"],))
    rivi = next(w for w in client.get("/api/wishes").json()["wishes"] if w["id"] == toive["id"])
    if lataus.installed():
        assert rivi["wait_text"].startswith("Haetaan netistä")
    else:
        assert rivi["wait_text"] == "Odottaa radiosta"
