"""Live-radio ja opas (0.3): soittohistoria, opas, kuuntelupyyntö ja suoran lähetyksen välitys."""
from __future__ import annotations

import time

import pytest
from fastapi.testclient import TestClient

from radiopaja import api, db, historia, radio
from radiopaja.config import config


@pytest.fixture
def client(monkeypatch):
    monkeypatch.setattr(api.registry, "sync", lambda: None)
    with TestClient(api.app) as c:
        yield c


class Tap:
    def __init__(self, channel_id):
        self.channel_id = channel_id


def test_historia_kirjaa_kappaleet_ei_ohjelmia_eika_toistoa(channel):
    tap = Tap(channel["id"])
    historia.kirjaa(tap, {"title": "Aamulypsy", "song": "Aamulypsy"}, "icy")       # ohjelma: ei esittäjää
    historia.kirjaa(tap, {"title": "Sade - Smooth Operator", "artist": "Sade", "song": "Smooth Operator"}, "icy")
    historia.kirjaa(tap, {"title": "SADE - smooth operator", "artist": "SADE", "song": "smooth operator"}, "shazam")
    historia.kirjaa(tap, {"title": "A - B", "artist": "A", "song": "B"}, "shazam")
    rivit = db.rows("SELECT artist, title, source FROM soitot ORDER BY id")
    assert [(r["artist"], r["title"], r["source"]) for r in rivit] == [("Sade", "Smooth Operator", "icy"), ("A", "B", "shazam")]


def test_vanha_historia_siivotaan(channel, monkeypatch):
    monkeypatch.setitem(config._data, "history_days", 1)
    monkeypatch.setattr(historia, "_viimeksi_siivottu", 0.0)
    db.execute("INSERT INTO soitot (channel_id, artist, title, started_at) VALUES (?,?,?,?)", (channel["id"], "Vanha", "X", time.time() - 3 * 86400))
    historia.kirjaa(Tap(channel["id"]), {"artist": "Uusi", "song": "Y"}, "icy")
    assert [r["artist"] for r in db.rows("SELECT artist FROM soitot")] == ["Uusi"]


def test_kappaleen_vaihto_kulkee_historiaan_ja_toiveille(channel, monkeypatch):
    from radiopaja import main, worker

    saatu = []
    monkeypatch.setattr(worker, "on_now_playing", lambda tap, meta, source="": saatu.append(meta["song"]))
    main._kappale_vaihtui(Tap(channel["id"]), {"artist": "A", "song": "B"}, "icy")
    assert saatu == ["B"] and db.one("SELECT COUNT(*) n FROM soitot")["n"] == 1


def test_opas(client, channel):
    historia.kirjaa(Tap(channel["id"]), {"artist": "Eka", "song": "1"}, "icy")
    historia.kirjaa(Tap(channel["id"]), {"artist": "Toka", "song": "2"}, "shazam")
    db.execute("INSERT INTO nowplaying (channel_id, raw, title, artist, source, updated_at) VALUES (?,?,?,?,?,?)",
               (channel["id"], "Toka - 2", "2", "Toka", "shazam", time.time() - 30))
    pois = db.execute("INSERT INTO channels (name, url, enabled, created_at) VALUES ('Pois', 'http://x.invalid/p', 0, 0)")
    js = client.get("/api/guide?rows=5").json()
    assert [k["id"] for k in js["channels"]] == [channel["id"]]
    k = js["channels"][0]
    assert k["now"]["artist"] == "Toka" and 25 <= k["now"]["age"] <= 40
    assert [h["artist"] for h in k["history"]] == ["Toka", "Eka"]
    assert pois


def test_kuuntelupyynto(client):
    from radiopaja.recorder import demand

    demand.clear()
    assert client.post("/api/demand", json={"seconds": 99999}).json() == {"listening": True, "seconds": 900.0}
    assert demand.reason() == "opas"
    assert client.post("/api/demand", json={"seconds": "x"}).status_code == 400


class Lukija:
    avattu = []
    suljettu = []

    def __init__(self, url, want_meta=True):
        self.url = url

    def open(self):
        if "rikki" in self.url:
            raise radio.RadioError("ei vastaa")
        Lukija.avattu.append(self.url)

    def chunks(self):
        yield b"ID3", {}
        yield b"", {"title": "x"}
        yield b"abc", {}

    def content_type(self):
        return "audio/mpeg"

    def close(self):
        Lukija.suljettu.append(self.url)


def test_suora_lahetys_valitetaan_ilman_metatietoja(client, channel, monkeypatch):
    monkeypatch.setattr(radio, "StreamReader", Lukija)
    Lukija.avattu, Lukija.suljettu = [], []
    r = client.get(f"/api/channels/{channel['id']}/listen")
    assert r.status_code == 200 and r.content == b"ID3abc"
    assert r.headers["content-type"] == "audio/mpeg" and r.headers["cache-control"] == "no-store"
    assert Lukija.suljettu == [channel["url"]]
    assert api._kuuntelijoita == 0
    assert client.get("/api/channels/999/listen").status_code == 404


def test_kuuntelijoiden_raja_ja_rikkinainen_kanava(client, channel, monkeypatch):
    monkeypatch.setattr(radio, "StreamReader", Lukija)
    db.execute("UPDATE channels SET url = 'http://rikki.invalid/x' WHERE id = ?", (channel["id"],))
    assert client.get(f"/api/channels/{channel['id']}/listen").status_code == 502
    assert api._kuuntelijoita == 0
    monkeypatch.setattr(api, "_kuuntelijoita", 4)
    assert client.get(f"/api/channels/{channel['id']}/listen").status_code == 429


def test_virran_tyyppi():
    r = radio.StreamReader("https://x.invalid/playlist.m3u8")
    assert r.content_type() == "audio/aac"
    r = radio.StreamReader("https://x.invalid/stream")
    r.response = type("R", (), {"headers": {"content-type": "audio/aacp"}})()
    assert r.content_type() == "audio/aac"
    r.response = type("R", (), {"headers": {"content-type": "audio/mpeg"}})()
    assert r.content_type() == "audio/mpeg"
