"""HTTP-rajapinta: perusreitit ja virheelliset syötteet."""
from __future__ import annotations

from pathlib import Path

import pytest
from fastapi.testclient import TestClient

from radiopaja import api, db, library, radio
from radiopaja.recorder import registry


@pytest.fixture
def client(monkeypatch):
    monkeypatch.setattr(api.registry, "sync", lambda: None)
    with TestClient(api.app) as test_client:
        yield test_client


def test_terveys(client):
    assert client.get("/api/health").json()["ok"] is True


def test_etusivu_on_suomeksi(client):
    if not api.STATIC.exists():  # vienti ilman selainsivua: juuri ei palvele mitään
        assert client.get("/").status_code == 404
        return
    page = client.get("/").text
    assert "Radiopaja" in page
    assert "Toivo" in page or "toivo" in page


def test_kanavalista_ja_tila(client, channel):
    data = client.get("/api/channels").json()
    assert data["channels"][0]["name"] == "Testi"


def test_tuntematon_kanava_404(client):
    assert client.get("/api/channels/999/now").status_code == 404
    assert client.post("/api/channels/999/probe").status_code == 404
    assert client.delete("/api/channels/999").status_code == 404


def test_kanavan_lisays_vaatii_merkitsevan_osoitteen_ja_kaksoiskappale(client, channel):
    assert client.post("/api/channels", json={"name": "X", "url": "ftp://x"}).status_code == 400
    uusi = client.post("/api/channels", json={"url": "https://example.invalid/a.mp3"}).json()
    assert uusi["name"] == "a.mp3" and uusi["existing"] is False and uusi["renamed"] is False
    uudelleen = client.post("/api/channels", json={"url": "https://example.invalid/a.mp3"}).json()
    assert uudelleen["id"] == uusi["id"] and uudelleen["existing"] is True


def test_haku_merkitsee_jo_listalla_olevan_ja_saman_nimen(client, channel, monkeypatch):
    monkeypatch.setattr(radio, "search_stations", lambda term, limit=30, country="": [
        {"name": channel["name"], "url": channel["url"], "genre": "", "country": "FI"},
        {"name": channel["name"], "url": "https://example.invalid/b.mp3", "genre": "", "country": "FI"},
        {"name": "Muu", "url": "https://example.invalid/c.mp3", "genre": "", "country": "FI"},
    ])
    results = client.post("/api/channels/search", json={"term": "Testi"}).json()["results"]
    assert results[0]["added"] is True and not results[0]["same_name"]
    # nimikaimasta kerrotaan kanavan id, jotta erottaa sen duplikaatista
    assert results[1]["added"] is False and results[1]["same_name"] == channel["id"]
    assert results[2]["same_name"] is None


def test_kanavan_osoitteen_vaihto(client, channel):
    # osoite pitää olla http-alkuinen ja uniikki
    assert client.patch(f"/api/channels/{channel['id']}", json={"url": "ftp://x"}).status_code == 400
    toinen = client.post("/api/channels", json={"url": "https://example.invalid/toinen.mp3", "name": "Toinen kanava"}).json()
    duplikaatti = client.patch(f"/api/channels/{channel['id']}",
                               json={"url": "https://example.invalid/toinen.mp3"})
    assert duplikaatti.status_code == 409
    # ilmoitus nimeää kanavan, ei pelkkä id
    assert "Toinen kanava" in duplikaatti.json()["detail"]
    vastaus = client.patch(f"/api/channels/{channel['id']}",
                           json={"url": " https://example.invalid/uusi.mp3 "})
    assert vastaus.status_code == 200
    assert vastaus.json()["url"] == "https://example.invalid/uusi.mp3"
    assert vastaus.json()["id"] == channel["id"]
    assert toinen["url"] == "https://example.invalid/toinen.mp3"


def test_osoitteen_vaihto_avaa_lukijan_uudelleen(client, channel, monkeypatch):
    from radiopaja import radio
    luotu = []

    class Tap:
        def __init__(self, row):
            luotu.append(row["url"])

        def start(self):
            pass

        def stop(self):
            pass

    monkeypatch.setattr(radio, "ChannelTap", Tap)
    monkeypatch.setattr(api.registry, "sync", lambda: None)

    def aja_sync():
        for row in api.db.rows("SELECT * FROM channels WHERE enabled = 1"):
            if row["id"] not in api.registry.taps:
                api.registry.taps[row["id"]] = Tap(row)
            api.registry.taps[row["id"]].start()

    api.registry.taps.clear()
    client.patch(f"/api/channels/{channel['id']}", json={"url": "https://example.invalid/uusi2.mp3"})
    aja_sync()
    assert "https://example.invalid/uusi2.mp3" in luotu
    # toinen kanava ei saa avata lukijaa uudelleen, jos osoite ei vaihtunut
    luotu.clear()
    client.patch(f"/api/channels/{channel['id']}", json={"name": "Uusi nimi"})
    aja_sync()
    assert luotu == []
    api.registry.taps.clear()


def test_tuntematon_toive_404(client):
    assert client.get("/api/wishes/999").status_code == 404
    assert client.post("/api/wishes/999/retry").status_code == 404
    assert client.delete("/api/wishes/999").status_code == 404


def test_tuntematon_kappale_404(client):
    assert client.get("/api/tracks/999/stream").status_code == 404
    assert client.get("/api/tracks/999/download").status_code == 404


def test_kansikuvan_puuttuminen_muistetaan_ja_palauttaa_404(client, monkeypatch):
    track_id = db.execute(
        "INSERT INTO tracks (artist, title, rel_path, source_kind, created_at) VALUES (?,?,?,?,?)",
        ("Ei", "Kuvaa", "tracks/ei-kuvaa.m4a", "download", 0),
    )
    kutsut = []
    monkeypatch.setattr(library, "fetch_cover", lambda a, t: (kutsut.append(1), (b"", {}))[1])
    assert client.get(f"/api/tracks/{track_id}/cover").status_code == 404
    assert client.get(f"/api/tracks/{track_id}/cover").status_code == 404
    # iTunes-haku tehdään vain kerran: toinen pyyntö luetaan muistista
    assert len(kutsut) == 1


def test_toive_lisaantyy_ja_nakyy_listalla(client, channel):
    created = client.post("/api/wishes", json={"query": "Mirel Wagner - The Dirt",
                                               "channel_id": channel["id"]}).json()
    assert created["title"] == "The Dirt"
    listed = client.get("/api/wishes").json()["wishes"]
    assert listed[0]["id"] == created["id"]


def test_tyhja_toive_antaa_virheen(client, channel):
    assert client.post("/api/wishes", json={"query": "  "}).status_code >= 400


def test_kanavan_tila_ja_nyt_soi(client, channel):
    now = client.get(f"/api/channels/{channel['id']}/now").json()
    assert now["channel_id"] == channel["id"]
    assert now["state"] in ("idle", "retrying", "live", "connecting")


def test_asetukset_ja_tilastot(client):
    assert "match_seconds" in client.get("/api/settings").json()
    stats = client.get("/api/stats").json()
    assert stats["tracks"] == 0
    assert stats["seconds"] == 0


def test_monitor_voidaan_kytkea(client):
    assert client.post("/api/monitor", json={"on": False}).json()["monitor"] is False
    assert client.post("/api/monitor", json={"on": True}).json()["monitor"] is True


def test_kirjasto_listaa_kappaleen_ja_tiedosto_aukeaa(client, channel, tmp_path, monkeypatch):
    # kopio sallitaan vain kotikansion alle: testissä "koti" on väliaikaiskansio
    monkeypatch.setattr(Path, "home", classmethod(lambda cls: tmp_path))
    from radiopaja import library

    raw = tmp_path / "raw.wav"
    raw.write_bytes(b"x" * 100)
    track = library.save_track(raw, title="The Dirt", artist="Mirel Wagner",
                               source_channel="Testi", source_kind="radio")
    listed = client.get("/api/tracks").json()["tracks"]
    assert listed[0]["title"] == "The Dirt"
    assert listed[0]["missing"] == 0
    assert client.get(f"/api/tracks/{track['id']}/download").status_code == 200
    # selaimet kysyvät ensin HEADin: sen pitää vastata samoin kuin GETin
    assert client.head(f"/api/tracks/{track['id']}/download").status_code == 200
    # suora kopio kansioon: selaimen omat lataukset eivät tallennu mihinkään
    kohde = tmp_path / "kopiot"
    kohde.mkdir()
    r = client.post(f"/api/tracks/{track['id']}/copy", params={"target": str(kohde)})
    assert r.status_code == 200
    kopio = Path(r.json()["path"])
    assert kopio.parent == kohde and kopio.exists()
    assert client.post(f"/api/tracks/{track['id']}/copy", params={"target": str(tmp_path / "ei")}).status_code == 400


def test_kadonnut_tiedosto_merkitaan_listassa(client, tmp_path):
    from radiopaja import library

    raw = tmp_path / "raw.wav"
    raw.write_bytes(b"x" * 100)
    track = library.save_track(raw, title="Kadonnut", artist="Testi", source_kind="radio")
    library.track_path(track).unlink()
    rivi = client.get("/api/tracks").json()["tracks"][0]
    assert rivi["missing"] == 1
    assert client.get(f"/api/tracks/{track['id']}/stream").status_code == 404


def test_skannaus_kayttaa_seurannan_osumaa_ilman_uutta_kutsua(client, channel, monkeypatch):
    from radiopaja import radio

    tap = radio.ChannelTap(channel)
    tap.buffer.push(__import__("time").time(), b"x" * 40_000)
    tap._store_meta({"title": "Testiartisti - Testikappale"})
    monkeypatch.setitem(api.registry.taps, channel["id"], tap)

    def ei_kutsua(*args, **kwargs):
        raise AssertionError("seurannan osuma riittää")

    monkeypatch.setattr(api, "recognize_file", ei_kutsua)
    data = client.post("/api/scan").json()
    assert data["silent"] == []
    assert data["found"][0]["title"] == "Testikappale"
    assert data["found"][0]["artist"] == "Testiartisti"


def test_kanavan_nyt_soi_ikä_näkyy_rajapinnassa():
    """Vanhentunut nyt soi -tieto pitää voida erottaa tuoreesta käyttöliittymässä."""
    channel_id = db.execute("INSERT INTO channels (name, url, created_at) VALUES ('I','http://i',0)")
    tap = radio.ChannelTap({"id": channel_id, "name": "I", "url": "http://i"})
    tap._store_meta({"title": "A - B", "artist": "A", "song": "B"})
    registry.taps[channel_id] = tap
    try:
        channel = [c for c in api.list_channels()["channels"] if c["id"] == channel_id][0]
        assert channel["now_age"] is not None and channel["now_age"] < 5
        tap.meta_ts -= 3600
        db.execute("UPDATE nowplaying SET updated_at = ? WHERE channel_id = ?", (tap.meta_ts, channel_id))
        channel = [c for c in api.list_channels()["channels"] if c["id"] == channel_id][0]
        assert channel["now_age"] > 600
    finally:
        registry.taps.pop(channel_id, None)


def test_kirjattu_nyt_soi_na_kyy_vaikka_seurannan_muisti_on_tyhja():
    """Käynnistyksen jälkeen tieto ei saa kadota näkyvistä: se näytetään ikineen."""
    channel_id = db.execute("INSERT INTO channels (name, url, created_at) VALUES ('K','http://k',0)")
    db.execute("INSERT INTO nowplaying (channel_id, raw, title, artist, updated_at) VALUES (?,?,?,?,?)",
               (channel_id, "", "B", "A", 1_000.0))
    registry.taps.pop(channel_id, None)
    channel = [c for c in api.list_channels()["channels"] if c["id"] == channel_id][0]
    assert channel["now"]["title"] == "B" and channel["now_age"] > 600


def test_skannaus_erottaa_tunnistamattoman_kanavan_aanttömästä(client, channel, monkeypatch):
    """Käyttöliittymä kertoo eri sanoin, oliko ääntä vai ei."""
    from radiopaja import radio
    import time as _time

    tap = radio.ChannelTap(channel)
    tap.buffer.push(_time.time() - 30, b"x" * 40_000)
    tap.buffer.push(_time.time(), b"x" * 40_000)
    monkeypatch.setitem(api.registry.taps, channel["id"], tap)
    monkeypatch.setattr(api.radio, "to_wav", lambda data, path, **kw: 12.0)
    monkeypatch.setattr(api, "recognize_file", lambda path, priority=0: {"ok": False, "error": "Ei osumaa"})

    data = client.post("/api/scan").json()
    assert data["unmatched"] == [channel["name"]]
    assert data["silent"] == []
    assert data["found"] == []


def test_skannaus_kirjaa_aanttomaksi_kanavan_jolla_ei_ole_puskuria(client, channel, monkeypatch):
    from radiopaja.recorder import registry as reg

    reg.taps.pop(channel["id"], None)
    data = client.post("/api/scan").json()
    assert channel["name"] in data["silent"]
    assert channel["name"] not in data["unmatched"]


def test_skannaus_jatkuu_vaikka_yhden_kanavan_nayte_ei_kirjoitu(client, channel, monkeypatch):
    """Rikkinäinen näyte ei saa kaataa koko skannausta (500)."""
    from radiopaja import radio
    import time as _time

    tap = radio.ChannelTap(channel)
    tap.buffer.push(_time.time() - 30, b"x" * 40_000)
    tap.buffer.push(_time.time(), b"x" * 40_000)
    monkeypatch.setitem(api.registry.taps, channel["id"], tap)

    def rikki(*args, **kwargs):
        raise radio.RadioError("rikki")

    monkeypatch.setattr(api.radio, "to_wav", rikki)
    response = client.post("/api/scan")
    assert response.status_code == 200
    assert channel["name"] in response.json()["unmatched"]


def test_skannauksen_eteneminen_nollataan(client):
    api.SKANNAUS_TILA.update(running=False, total=0, done=0, found=0, started=0.0)
    tila = client.get("/api/scan").json()
    assert tila["running"] is False
    assert tila["done"] == 0
    assert tila["total"] == 0


def test_skannaus_etenee_myos_hitaan_kanavan_aikana(client, monkeypatch):
    """Eteneminen päivittyy heti, kun kanava valmistuu — ei vasta hitaimman jälkeen."""
    import threading
    import time as _time

    hidas = db.execute("INSERT INTO channels (name, url, created_at) VALUES ('Hidas','http://h',0)")
    nopea = db.execute("INSERT INTO channels (name, url, created_at) VALUES ('Nopea','http://n',0)")
    for cid in (hidas, nopea):
        tap = radio.ChannelTap({"id": cid, "name": "x", "url": "http://x"})
        tap.buffer.push(_time.time() - 30, b"x" * 40_000)
        tap.buffer.push(_time.time(), b"x" * 40_000)
        registry.taps[cid] = tap
    monkeypatch.setattr(api.radio, "to_wav", lambda data, path, **kw: 12.0)

    def hidas_tunnistus(path, priority=0):
        # Shazam-kutsu kestää oikeasti sekunteja: hitain määrää koko skannauksen
        _time.sleep(1.0 if f"scan-{hidas}-" in str(path) else 0.2)
        return {"ok": False, "error": "Ei osumaa"}

    monkeypatch.setattr(api, "recognize_file", hidas_tunnistus)
    api.SKANNAUS_TILA.update(running=False, total=2, done=0, found=0, started=0.0)

    tulos = {}
    saie = threading.Thread(target=lambda: tulos.update(arvo=api.scan_now()))
    saie.start()
    nakynyt = []
    for _ in range(9):
        _time.sleep(0.1)
        nakynyt.append(api.SKANNAUS_TILA["done"])
    saie.join(timeout=20)
    # molemmat kanavat valmistuvat eri aikaan: laskuri ehtii näyttää ykköstä
    assert 1 in nakynyt, nakynyt
    assert api.SKANNAUS_TILA["done"] == 2
    assert tulos["arvo"]["unmatched"] != []


def test_asetusten_rajat_tarkistetaan(client):
    assert client.patch("/api/settings", json={"min_song_seconds": 500, "max_song_seconds": 480}).status_code == 400
    assert client.patch("/api/settings", json={"match_seconds": 0}).status_code == 400
    assert client.patch("/api/settings", json={"match_seconds": "kissa"}).status_code == 400
    response = client.patch("/api/settings", json={"match_seconds": 15})
    assert response.status_code == 200
    assert response.json()["settings"]["match_seconds"] == 15
    # pitkätkin kappaleet (esim. sinfonia) pitää voida rajata talteen
    response = client.patch("/api/settings", json={"min_song_seconds": 350, "max_song_seconds": 1500})
    assert response.status_code == 200
    assert response.json()["settings"]["min_song_seconds"] == 350
