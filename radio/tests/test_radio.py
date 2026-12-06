"""Puskurin aikaleikat, ICY-metat ja kanavien järjestys toiveessa."""
from __future__ import annotations

import time
from pathlib import Path

import pytest

from radiopaja import db, radio, worker


def test_puskuri_leikkaa_aikaleiman_mukaan():
    buf = radio.StreamBuffer(keep_seconds=100)
    for i in range(10):
        buf.push(1000.0 + i, str(i).encode())
    assert buf.slice(1002.0, 1004.0) == b"234"
    assert buf.oldest() == 1000.0
    assert buf.newest() == 1009.0


def test_puskuri_unohtaa_vanhat():
    buf = radio.StreamBuffer(keep_seconds=5)
    for i in range(10):
        buf.push(1000.0 + i, b"x")
    assert buf.oldest() == 1004.0


def test_icy_meta_jasennetaan_utf8na():
    meta = radio.parse_icy_meta("StreamTitle='Ässät - Mi Amore';".encode("utf-8"))
    assert meta["artist"] == "Ässät"
    assert meta["song"] == "Mi Amore"


def test_icy_meta_ilman_esittajaa():
    meta = radio.parse_icy_meta("StreamTitle='Pelkkä nimi';".encode("utf-8"))
    assert meta["title"] == "Pelkkä nimi"
    assert "artist" not in meta


def test_icy_meta_tyhja():
    assert radio.parse_icy_meta(b"\x00\x00") == {}


def test_kanavatunnus_ja_kielietuliite_pois_otsikosta():
    assert radio.clean_meta_title("Musiikkia, nu spelas Lisa Ekdahl - Vem Vet") == "Lisa Ekdahl - Vem Vet"
    assert radio.clean_meta_title("Nu spelas: Kent - Dom andra") == "Kent - Dom andra"
    assert radio.clean_meta_title("[12:30] Egotrippi - Matkustin muistamaan") == "Egotrippi - Matkustin muistamaan"
    assert radio.clean_meta_title("Tavallinen - Biisi") == "Tavallinen - Biisi"
    # Sisuradion muoto: edellinen kappale, sitten "nu spelas" ja soiva kappale
    assert (
        radio.clean_meta_title("Metal Perkele!, nu spelas Confess | George Kollias - Slaughterhouse")
        == "George Kollias - Slaughterhouse"
    )
    assert radio.clean_meta_title("Albumi | Esittäjä - Kappale") == "Esittäjä - Kappale"
    assert radio.clean_meta_title("Pelkkä Albumi | Kappale ilman esittäjää") == "Pelkkä Albumi | Kappale ilman esittäjää"


def test_toive_suunnittelee_tuoreen_osuman_kanavan_ensin(channel):
    db.execute(
        "INSERT INTO channels (name, url, genre, country, priority, created_at) "
        "VALUES ('Toinen','http://example.invalid/y','pop','FI',90,0)"
    )
    other = db.one("SELECT * FROM channels ORDER BY priority DESC LIMIT 1")
    db.execute(
        "INSERT INTO nowplaying (channel_id, raw, title, artist, updated_at) VALUES (?,?,?,?,?)",
        (channel["id"], "Mirel Wagner - The Dirt", "The Dirt", "Mirel Wagner", time.time()),
    )
    plan = worker.channel_plan({"title": "The Dirt", "artist": "Mirel Wagner", "channel_id": other["id"]})
    assert plan[0]["id"] == channel["id"]


def test_vanha_nyt_soi_ei_ohita_toivottua_kanavaa(channel):
    db.execute(
        "INSERT INTO nowplaying (channel_id, raw, title, artist, updated_at) VALUES (?,?,?,?,?)",
        (channel["id"], "Väärä - Biisi", "Biisi", "Väärä", time.time() - 3600),
    )
    plan = worker.channel_plan({"title": "The Dirt", "artist": "Mirel Wagner", "channel_id": channel["id"]})
    assert plan[0]["id"] == channel["id"]


def test_poissuljetut_kanavat_eivat_tule_suunnitelmaan(channel):
    db.execute(
        "INSERT INTO channels (name, url, genre, country, priority, created_at) "
        "VALUES ('Toinen','http://example.invalid/y','pop','FI',90,0)"
    )
    plan = worker.channel_plan(None, {channel["id"]})
    assert channel["id"] not in [c["id"] for c in plan]


def test_hls_virta_luetaan_ffmpegilla_ja_metatieto_ohitetaan(monkeypatch):
    """m3u8-soittolista ei ole tavuvirta: audio tulee ffmpegin putkesta."""
    import io
    import subprocess

    from radiopaja import radio

    aloitukset = []

    class FakeProc:
        def __init__(self, args, **kwargs):
            aloitukset.append(args)
            self.stdout = io.BytesIO(b"\xff\xf1P\x80" * 10)
            self.killed = False

        def kill(self):
            self.killed = True

        def poll(self):
            return 0 if self.killed else None

        def wait(self, timeout=None):
            return 0

    monkeypatch.setattr(subprocess, "Popen", FakeProc)
    reader = radio.StreamReader("https://example.invalid/stream/playlist.m3u8")
    assert reader.hls is True
    reader.open()
    data = b"".join(chunk for chunk, _ in reader.chunks())
    assert data.startswith(b"\xff\xf1")
    assert "-f" in aloitukset[0] and "adts" in aloitukset[0]
    assert "https://example.invalid/stream/playlist.m3u8" in aloitukset[0]
    reader.close()
    assert reader._proc.killed is True


def test_tavuvirta_ei_kaynnista_ffmpegia():
    assert radio.StreamReader("https://example.invalid/live.mp3").hls is False


def test_hakuvirhe_ilman_merkkeja_ei_kaada_hakua(monkeypatch):
    """radio-browserin haku toimii myös ilman ääkkösiä UA:ssa (502-virhe)."""
    from radiopaja import radio

    nähdyt = []

    class FakeRes:
        def raise_for_status(self):
            return None

        def json(self):
            return [{"name": "Radio Rock", "url_resolved": "https://example.invalid/a"}]

    def fake_get(url, params=None, headers=None, timeout=None):
        nähdyt.append(headers["User-Agent"])
        return FakeRes()

    monkeypatch.setattr(radio.requests, "get", fake_get)
    tulos = radio.search_stations("radio rock", limit=1, country="FI")
    assert tulos[0]["name"] == "Radio Rock"
    assert all(ua.isascii() for ua in nähdyt)


def test_haku_taydentuu_genreosumoilla(monkeypatch):
    """Pelkkä nimihaku ei löydä jazzkanavaa, jonka nimi ei sisällä lajityyppiä."""
    from radiopaja import radio

    kutsut = []

    class FakeRes:
        def raise_for_status(self):
            return None

        def json(self):
            return []

    def fake_get(url, params=None, headers=None, timeout=None):
        kutsut.append(dict(params or {}))
        res = FakeRes()
        if "tagList" in (params or {}):
            res.json = lambda: [{"name": "Groove FM", "url_resolved": "https://example.invalid/groove",
                                 "country": "Finland", "tags": "jazz, soul"}]
        return res

    monkeypatch.setattr(radio.requests, "get", fake_get)
    tulos = radio.search_stations("jazz", limit=5, country="FI")
    assert [s["name"] for s in tulos] == ["Groove FM"]
    assert [k.get("name") or k.get("tagList") for k in kutsut] == ["jazz", "jazz"]


def test_nimiosuma_ei_toistu_genreosuman_peraan(monkeypatch):
    from radiopaja import radio

    class FakeRes:
        def raise_for_status(self):
            return None

        def json(self):
            return [{"name": "Radio Rock", "url_resolved": "https://example.invalid/rock"}]

    monkeypatch.setattr(radio.requests, "get", lambda *a, **k: FakeRes())
    tulos = radio.search_stations("rock", limit=5, country="FI")
    assert [s["url"] for s in tulos] == ["https://example.invalid/rock"]


def test_muoto_arvataan_tunnistetekstista():
    assert radio.guess_format(b"enc v1.00.VSMP3 enc v1.00\xff\xfb\xe4`") == "mp3"
    assert radio.guess_format(b"ID3\x04\x00") == "mp3"
    assert radio.guess_format(b"\xff\xfb\xe4`\x00") == "mp3"
    assert radio.guess_format(b"OggS\x00\x02") is None


def test_tyhja_audio_ei_kirjoita_wav(tmp_path):
    with pytest.raises(radio.RadioError):
        radio.to_wav(b"", tmp_path / "x.wav")


def test_yle_aac_tunnistetaan_vaikka_leikkaus_ei_osu_kehykseen():
    # YleX lähettää AAC:ta ilman ID3-otsikkoa; puskurista leikattu ikkuna
    # alkaa kesken kehyksen, joten synkronointitavu on etsittävä.
    data = b"]\xd5$\xcc" * 8 + b"\xff\xf1P\x80" + b"\x00" * 40
    assert radio.guess_format(data) == "aac"


def test_adts_kehys_alusta_on_aac():
    assert radio.guess_format(b"\xff\xf9\x50\x80\x00") == "aac"


def test_rikkinainen_kehys_alussa_ei_kaada_kirjoitusta(tmp_path, monkeypatch):
    """Rikkinäinen kehys alussa ei kaada kirjoitusta: ffmpeg saa ohittaa roskan."""
    from radiopaja import radio

    kutsut = []

    def fake_run(args, **kwargs):
        kutsut.append(args)

        class Tulos:
            returncode = 0
            stderr = b""

        if "ffprobe" in args[0]:
            Tulos.stdout = b'{"format": {"duration": "12.0"}}'
        else:
            Path(args[-1]).write_bytes(b"wav")
        return Tulos()

    monkeypatch.setattr(radio.subprocess, "run", fake_run)
    assert radio.to_wav(b"\xff\xfb" + b"\0" * 8000, tmp_path / "x.wav") == 12.0
    assert "+discardcorrupt" in kutsut[0]


def test_tyhja_wav_tulkitaan_virheeksi(tmp_path, monkeypatch):
    import pytest

    from radiopaja import radio

    def fake_run(args, **kwargs):
        class Tulos:
            returncode = 0
            stderr = b"Header missing"

        Tulos.stdout = b'{"format": {}}'
        if args[0] != "ffprobe":
            Path(args[-1]).write_bytes(b"wav")
        return Tulos()

    monkeypatch.setattr(radio.subprocess, "run", fake_run)
    with pytest.raises(radio.RadioError):
        radio.to_wav(b"\xff\xfb" + b"\0" * 8000, tmp_path / "x.wav")


def test_vaara_muotovihje_kokeillaan_ilman_vihjetta(tmp_path, monkeypatch):
    """Jos arvattu muoto ei toimi, toinen yritys tehdään ilman -f-parametria."""
    from radiopaja import radio

    kutsut = []

    def fake_run(args, **kwargs):
        kutsut.append(args)

        class Tulos:
            returncode = 0
            stderr = b"[aac] channel element is not allocated"

        if args[0] == "ffprobe":
            Tulos.stdout = b'{"format": {"duration": "%s"}}' % (
                b"0.0" if len([a for a in kutsut if a[0] == "ffmpeg"]) == 1 else b"9.0"
            )
        else:
            Path(args[-1]).write_bytes(b"wav")
        return Tulos()

    monkeypatch.setattr(radio.subprocess, "run", fake_run)
    assert radio.to_wav(b"\xff\xf1" + b"\0" * 8000, tmp_path / "x.wav") == 9.0
    ffmpeg_kutsut = [k for k in kutsut if k[0] == "ffmpeg"]
    assert "-f" in ffmpeg_kutsut[0]
    assert "-f" not in ffmpeg_kutsut[1]


def test_vaara_muotovihje_korvataan_toisella_muodolla():
    """Satunnainen 0xFF ei saa kaataa kirjoitusta: väärä vihje ylitetään."""
    from radiopaja import radio
    from radiopaja.config import config

    out = config.tmp_dir / "vaara-vihje.wav"
    data = Path("/tmp/slice.mp3").read_bytes() if Path("/tmp/slice.mp3").exists() else b""
    if data:
        assert radio.to_wav(b"\xff\xfb\x00" + data, out, fmt="aac") > 0.2


def test_aac_synkki_voittaa_satunnaisen_ff_tavun():
    from radiopaja import radio

    assert radio.guess_format(b"\x11\xff\x22\xff\xf1\x50\x80") == "aac"


def test_html_entiteetit_ja_zerowidth_poistuvat_otsikosta():
    from radiopaja.radio import clean_meta_title

    assert clean_meta_title("MANADRIVE - Lunarian Host [[TT&#8203;") == "MANADRIVE - Lunarian Host [[TT"
    assert clean_meta_title("Man &amp; Woman - Hit&#8203;song") == "Man & Woman - Hitsong"
    assert clean_meta_title("A - B &nbsp; C") == "A - B C"
