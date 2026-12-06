"""Podcastit (0.3): syötteen luku, tilaus, uusimpien jaksojen lataus, vanhojen poisto, osoitteiden tarkistus."""
from __future__ import annotations

import pytest
from fastapi.testclient import TestClient

from radiopaja import api, db, podcastit
from radiopaja.config import config

RSS = b"""<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0" xmlns:itunes="http://www.itunes.com/dtds/podcast-1.0.dtd">
<channel>
  <title>Koepodcast</title>
  <itunes:author>Toimitus</itunes:author>
  <description>&lt;p&gt;Kuvaus &amp;amp; muuta&lt;/p&gt;</description>
  <itunes:image href="https://kuvat.example/kansi.jpg"/>
  <item><title>Jakso 1</title><guid>g1</guid><pubDate>Mon, 01 Dec 2026 10:00:00 +0200</pubDate>
    <itunes:duration>1:02:03</itunes:duration><enclosure url="https://cdn.example/1.mp3" type="audio/mpeg" length="5"/></item>
  <item><title>Jakso 3</title><guid>g3</guid><pubDate>Wed, 03 Dec 2026 10:00:00 +0200</pubDate>
    <itunes:duration>45:30</itunes:duration><enclosure url="https://cdn.example/3.mp3" type="audio/mpeg" length="5"/></item>
  <item><title>Jakso 2</title><guid>g2</guid><pubDate>Tue, 02 Dec 2026 10:00:00 +0200</pubDate>
    <itunes:duration>600</itunes:duration><enclosure url="https://cdn.example/2.mp3" type="audio/mpeg"/></item>
  <item><title>Ilman tiedostoa</title><guid>g0</guid></item>
</channel></rss>"""

ATOM = b"""<?xml version="1.0"?><feed xmlns="http://www.w3.org/2005/Atom"><title>Atom-podcast</title>
<entry><id>a1</id><title>A1</title><updated>2026-12-01T10:00:00Z</updated>
<link rel="enclosure" href="https://cdn.example/a1.m4a" type="audio/mp4" length="9"/></entry></feed>"""


class Vastaus:
    def __init__(self, data=b"", tyyppi="audio/mpeg"):
        self.content = data
        self.headers = {"content-type": tyyppi}

    def iter_content(self, n):
        yield self.content

    def close(self):
        pass


@pytest.fixture
def verkko(monkeypatch):
    haetut = []
    sisalto = {"https://syote.example/rss": (RSS, "application/rss+xml"), "https://kuvat.example/kansi.jpg": (b"JPG", "image/jpeg")}

    def hae(url, max_tavua, virta=False):
        haetut.append(url)
        if url in sisalto:
            return Vastaus(*sisalto[url])
        if url.startswith("https://cdn.example/"):
            return Vastaus(b"AUDIO-" + url.encode())
        raise podcastit.PodcastVirhe("Palvelin vastasi 404")

    monkeypatch.setattr(podcastit, "hae", hae)
    return {"haetut": haetut, "sisalto": sisalto}


@pytest.fixture
def client(monkeypatch, tmp_path):
    monkeypatch.setitem(config._data, "podcasts_dir", str(tmp_path / "podcastit"))
    monkeypatch.setattr(api.registry, "sync", lambda: None)
    with TestClient(api.app) as c:
        yield c


def test_rss_jasennys():
    tiedot, jaksot = podcastit.jasenna(RSS)
    assert tiedot == {"title": "Koepodcast", "author": "Toimitus", "description": "Kuvaus & muuta",
                      "image_url": "https://kuvat.example/kansi.jpg"}
    assert [j["title"] for j in jaksot] == ["Jakso 3", "Jakso 2", "Jakso 1"]
    assert [j["duration"] for j in jaksot] == [2730.0, 600.0, 3723.0]
    assert jaksot[0]["guid"] == "g3" and jaksot[0]["size"] == 5 and jaksot[1]["size"] == 0


def test_atom_jasennys():
    tiedot, jaksot = podcastit.jasenna(ATOM)
    assert tiedot["title"] == "Atom-podcast" and jaksot[0]["enclosure_url"] == "https://cdn.example/a1.m4a"


@pytest.mark.parametrize("roska", [b"<html><body>ei syote</body></html>", b"ei xml", b"<rss><channel></channel></rss>"])
def test_kelvoton_syote(roska):
    with pytest.raises(podcastit.PodcastVirhe):
        podcastit.jasenna(roska)


def test_tilaus_lataa_uusimmat_ja_poistaa_vanhat(client, verkko, monkeypatch):
    monkeypatch.setitem(config._data, "podcast_keep", 2)
    r = client.post("/api/podcasts", json={"url": "https://syote.example/rss"})
    assert r.status_code == 200 and r.json()["title"] == "Koepodcast" and r.json()["existing"] is False
    pid = r.json()["id"]
    assert client.post("/api/podcasts", json={"url": "https://syote.example/rss"}).json()["existing"] is True
    podcastit.paivita(pid)
    jaksot = client.get(f"/api/podcasts/{pid}/episodes").json()["episodes"]
    assert [(j["title"], j["state"]) for j in jaksot] == [("Jakso 3", "ready"), ("Jakso 2", "ready"), ("Jakso 1", "new")]
    tiedostot = sorted(p.name for p in config.podcasts_dir.rglob("*.mp3"))
    assert len(tiedostot) == 2 and tiedostot[0].startswith("2026-12-02 Jakso 2")
    aani = client.get(f"/api/episodes/{jaksot[0]['id']}/audio")
    assert aani.status_code == 200 and aani.content == b"AUDIO-https://cdn.example/3.mp3"
    osa = client.get(f"/api/episodes/{jaksot[0]['id']}/audio", headers={"Range": "bytes=0-4"})
    assert osa.status_code == 206 and osa.content == b"AUDIO"
    assert client.get(f"/api/episodes/{jaksot[2]['id']}/audio").status_code == 404
    kansi = client.get(f"/api/podcasts/{pid}/cover")
    assert kansi.status_code == 200 and kansi.content == b"JPG" and kansi.headers["content-type"] == "image/jpeg"

    # uusi jakso syötteeseen: se ladataan ja vanhin ladattu poistetaan (pidetään 2)
    uusi = RSS.replace(b"<item><title>Jakso 1</title>", b"<item><title>Jakso 4</title><guid>g4</guid><pubDate>Thu, 04 Dec 2026 10:00:00 +0200</pubDate>"
                       b"<enclosure url=\"https://cdn.example/4.mp3\" type=\"audio/mpeg\"/></item><item><title>Jakso 1</title>")
    verkko["sisalto"]["https://syote.example/rss"] = (uusi, "application/rss+xml")
    podcastit.paivita(pid)
    tilat = {j["title"]: j["state"] for j in client.get(f"/api/podcasts/{pid}/episodes").json()["episodes"]}
    assert tilat == {"Jakso 4": "ready", "Jakso 3": "ready", "Jakso 2": "removed", "Jakso 1": "new"}
    assert len(list(config.podcasts_dir.rglob("*.mp3"))) == 2
    lista = client.get("/api/podcasts").json()["podcasts"]
    assert lista[0]["ready"] == 2 and lista[0]["keep"] == 2

    assert client.delete(f"/api/podcasts/{pid}").json() == {"ok": True}
    assert list(config.podcasts_dir.rglob("*.mp3")) == []
    assert db.one("SELECT COUNT(*) n FROM episodes")["n"] == 0


def test_ei_aanitiedostoa_ja_virheellinen_osoite(client, verkko, monkeypatch):
    assert client.post("/api/podcasts", json={"url": "ftp://x"}).status_code == 400
    assert client.post("/api/podcasts", json={"url": "https://puuttuu.example/rss"}).status_code == 400
    pid = client.post("/api/podcasts", json={"url": "https://syote.example/rss"}).json()["id"]
    alkuperainen = podcastit.hae
    monkeypatch.setattr(podcastit, "hae", lambda url, m, virta=False: Vastaus(b"<html>", "text/html") if "cdn" in url else alkuperainen(url, m, virta))
    podcastit.paivita(pid)
    j = client.get(f"/api/podcasts/{pid}/episodes").json()["episodes"][0]
    assert j["state"] == "failed" and "Ei äänitiedosto" in j["error"]


def test_uudelleenohjaus_sisaverkkoon_estetaan(monkeypatch):
    """Moottoritilassa jokainen osoite tarkistetaan, myös uudelleenohjauksen kohde."""
    monkeypatch.setitem(config._data, "engine", True)
    tarkistetut = []

    def osoitevirhe(url):
        tarkistetut.append(url)
        return "Osoite johtaa sisäverkkoon" if "192.168" in url else ""

    class Ohjaus:
        status_code = 302
        headers = {"location": "http://192.168.68.13/salaisuus"}

        def close(self):
            pass

    monkeypatch.setattr(podcastit.verkko, "osoitevirhe", osoitevirhe)
    monkeypatch.setattr(podcastit.requests, "get", lambda *a, **k: Ohjaus())
    with pytest.raises(podcastit.PodcastVirhe, match="sisäverkkoon"):
        podcastit.hae("https://julkinen.example/rss", 1000)
    assert tarkistetut == ["https://julkinen.example/rss", "http://192.168.68.13/salaisuus"]


def test_liian_suuri(monkeypatch):
    class Iso:
        status_code = 200
        headers = {"content-length": "999999"}

        def close(self):
            pass

    monkeypatch.setattr(podcastit.verkko, "osoitevirhe", lambda url: "")
    monkeypatch.setattr(podcastit.requests, "get", lambda *a, **k: Iso())
    with pytest.raises(podcastit.PodcastVirhe, match="liian suuri"):
        podcastit.hae("https://x.example/rss", 1000)


@pytest.mark.parametrize("raaka, sekunnit", [("90", 90.0), ("1:30", 90.0), ("1:00:01", 3601.0), ("", 0.0), ("puoli tuntia", 0.0)])
def test_kesto(raaka, sekunnit):
    assert podcastit.kesto(raaka) == sekunnit
