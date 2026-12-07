"""Kirjaston oikeudet (Deplex 0.20.1): mediamoottori lukee kirjastoa eri käyttäjänä.

Konttien umask oli 077 (avaintiedoston takia), jolloin jokainen tallennettu kappale oli 600 ja kansio 700:
Jellyfin ei saanut kappaleista kestoa eikä toistoa. Tallennus asettaa nyt oikeudet itse, ja käynnistys korjaa
kirjaston omat tiedostot (esim. tuodut kappaleet 600).
"""
from __future__ import annotations

import os
import stat

import pytest

from radiopaja import db, library, main, radio
from radiopaja.config import config


def _oikeudet(path) -> int:
    return stat.S_IMODE(os.lstat(path).st_mode)


@pytest.fixture
def tiukka_umask():
    vanha = os.umask(0o077)
    try:
        yield
    finally:
        os.umask(vanha)


def _raaka(tmp_path, nimi: str):
    p = tmp_path / nimi
    p.write_bytes(b"\x00" * 2048)
    return p


def test_tallennettu_kappale_on_muiden_luettavissa_umaskista_huolimatta(monkeypatch, tmp_path, tiukka_umask):
    juuri = tmp_path / "kirjasto"
    monkeypatch.setitem(config._data, "library_dir", str(juuri))
    monkeypatch.setitem(config._data, "quality_check", False)
    monkeypatch.setattr(library, "fetch_cover", lambda a, t: (b"", {}))
    monkeypatch.setattr(library, "write_tags", lambda path, meta: None)
    monkeypatch.setattr(radio, "audio_seconds", lambda path: 200.0)
    track = library.save_track(_raaka(tmp_path, "dl.m4a"), title="Kappale", artist="Esittäjä", source_kind="download")
    path = library.track_path(track)
    assert _oikeudet(path) == 0o644
    assert _oikeudet(path.parent) == 0o755
    assert _oikeudet(juuri.resolve()) & 0o755 == 0o755


def test_ffmpegin_luoma_tiedosto_saa_644(monkeypatch, tmp_path, tiukka_umask):
    """Pakkaus ffmpegillä (radioleike): tiedosto syntyy prosessin umaskilla."""
    juuri = tmp_path / "kirjasto"
    monkeypatch.setitem(config._data, "library_dir", str(juuri))
    monkeypatch.setitem(config._data, "quality_check", False)
    monkeypatch.setitem(config._data, "capture_format", "m4a")
    monkeypatch.setattr(library, "fetch_cover", lambda a, t: (b"", {}))
    monkeypatch.setattr(library, "write_tags", lambda path, meta: None)
    monkeypatch.setattr(radio, "audio_seconds", lambda path: 200.0)

    def ffmpeg(cmd, **kwargs):
        open(cmd[-1], "wb").write(b"pakattu")  # syntyy umaskilla 077 → 600

        class Tulos:
            returncode = 0
        return Tulos()

    monkeypatch.setattr(library.subprocess, "run", ffmpeg)
    track = library.save_track(_raaka(tmp_path, "radio.wav"), title="Leike", artist="Kanava", source_kind="radio")
    assert _oikeudet(library.track_path(track)) == 0o644


def test_kaynnistys_korjaa_omat_tiedostot_ja_kansiot(monkeypatch, tmp_path):
    juuri = tmp_path / "kirjasto"
    kansio = juuri / "Esittäjä"
    kansio.mkdir(parents=True)
    tuotu = kansio / "Vanha.m4a"
    tuotu.write_bytes(b"x")
    os.chmod(tuotu, 0o600)
    os.chmod(kansio, 0o700)
    hyva = juuri / "Hyvä.m4a"
    hyva.write_bytes(b"y")
    os.chmod(hyva, 0o644)
    linkki = juuri / "linkki.m4a"
    ulkona = tmp_path / "ulkona.m4a"
    ulkona.write_bytes(b"z")
    os.chmod(ulkona, 0o600)
    linkki.symlink_to(ulkona)
    monkeypatch.setitem(config._data, "library_dir", str(juuri))

    assert library.korjaa_oikeudet(config.library_dir) == 2
    assert _oikeudet(tuotu) == 0o644
    assert _oikeudet(kansio) == 0o755
    assert _oikeudet(hyva) == 0o644
    assert _oikeudet(ulkona) == 0o600, "symbolista linkkiä ei seurata"
    assert library.korjaa_oikeudet(config.library_dir) == 0, "toisella kerralla ei korjattavaa"


def test_kaynnistys_kirjaa_korjausten_maaran(monkeypatch, tmp_path):
    juuri = tmp_path / "kirjasto"
    juuri.mkdir()
    (juuri / "a.m4a").write_bytes(b"x")
    os.chmod(juuri / "a.m4a", 0o600)
    monkeypatch.setitem(config._data, "library_dir", str(juuri))
    main.korjaa_kirjaston_oikeudet()
    assert any("Kirjaston oikeudet korjattu: 1" in r["msg"] for r in db.logs(20))


def test_ilman_kirjastokansiota_ei_tehda_mitaan(monkeypatch):
    monkeypatch.setitem(config._data, "library_dir", None)
    assert library.korjaa_oikeudet(config.library_dir) == 0


def test_kontin_kaynnistys_ajaa_palvelun_umaskilla_022():
    """Dockerfile: umask 077 vain avaintiedostolle (alikuori), palvelu umaskilla 022."""
    dockerfile = (os.path.dirname(os.path.dirname(os.path.abspath(__file__))) + "/Dockerfile")
    if not os.path.exists(dockerfile):
        pytest.skip("Deplexin kontti (radio/Dockerfile); Radiopajan omassa repossa kontti on kontti/Dockerfile ilman umaskia")
    rivi = next(r for r in open(dockerfile, encoding="utf-8") if r.startswith("ENTRYPOINT"))
    assert "(umask 077 &&" in rivi and "umask 022 && exec python" in rivi, rivi
