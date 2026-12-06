"""Kirjasto: tiedostonimet, kirjastokansio ja radioleikkeen laatutarkistus."""
from __future__ import annotations

import pytest

from radiopaja import db, library, radio
from radiopaja.config import config


def test_piste_nimessa_ei_katkaise_tiedostonimea(tmp_path):
    base = tmp_path / library.safe_name("Becky G - POR EL CONTRARIO ft. Ángela Aguilar")
    assert library.unique_path(base, ".m4a").name == "Becky G-POR EL CONTRARIO ft. Ángela Aguilar.m4a"
    assert library.unique_path(tmp_path / library.safe_name("USHER, H.E.R. - Risk It All"), ".m4a").name \
        == "USHER, H.E.R.-Risk It All.m4a"


def test_olemassa_olevaa_tiedostoa_ei_korvata(tmp_path):
    base = tmp_path / "Esittäjä-Kappale"
    eka = library.unique_path(base, ".m4a")
    eka.write_bytes(b"eka")
    toka = library.unique_path(base, ".m4a")
    assert toka.name == "Esittäjä-Kappale (2).m4a"
    toka.write_bytes(b"toka")
    assert library.unique_path(base, ".m4a").name == "Esittäjä-Kappale (3).m4a"
    assert eka.read_bytes() == b"eka"


def test_ladattua_m4a_ta_ei_pakata_uudelleen(tmp_path, monkeypatch):
    def ei_ffmpegia(*args, **kwargs):
        raise AssertionError("valmista m4a:ta ei pakata toiseen kertaan")

    monkeypatch.setattr(library.subprocess, "run", ei_ffmpegia)
    raw = tmp_path / "dl.m4a"
    raw.write_bytes(b"m4a-sisalto")
    dest = library.encode(raw, tmp_path / "Esittäjä-Kappale ft. Toinen")
    assert dest.name == "Esittäjä-Kappale ft. Toinen.m4a"
    assert dest.read_bytes() == b"m4a-sisalto"


@pytest.mark.parametrize("sekunnit, lyhin, pisin, odotettu", [
    (19, 190, 190, "short"),     # Sea FM 13.11.: 19 s
    (84, 241, 241, "short"),     # YleX 13.11.: 84 s
    (122, 175, 175, "review"),   # 70 % kappaleesta: kelpaa, mutta tarkistettavaksi
    (175, 175, 175, "ok"),
    (210, 210, 314, "ok"),       # radio edit on lyhyempi kuin albumiversio
    (300, 210, 314, "ok"),
    (401, 314, 314, "review"),   # Radio Rock 4.12.: 401 s, kappale 314 s
    (0, 200, 200, "ok"),         # kestoa ei saatu mitattua
])
def test_leikkeen_keston_arvio(sekunnit, lyhin, pisin, odotettu):
    assert library.judge_length(sekunnit, lyhin, pisin)[0] == odotettu


def test_tuntemattoman_kappaleen_vajaa_leike(monkeypatch):
    monkeypatch.setitem(config._data, "min_song_seconds", 55)
    assert library.judge_length(30, 0)[0] == "short"
    assert library.judge_length(60, 0)[0] == "ok"


def _raaka(nimi: str) -> "library.Path":
    raw = config.tmp_dir / nimi
    raw.write_bytes(b"x" * 5000)
    return raw


def test_vajaa_radioleike_ei_paady_kirjastoon(monkeypatch):
    raw = _raaka("raw-vajaa.wav")
    monkeypatch.setattr(library, "fetch_cover",
                        lambda a, t: (b"", {"seconds": 241.0, "seconds_min": 241.0, "seconds_max": 241.0}))
    monkeypatch.setattr(radio, "audio_seconds", lambda path: 84.0)
    with pytest.raises(library.TooShort) as virhe:
        library.save_track(raw, title="Your Song", artist="Elton John", source_kind="radio")
    assert "84 s" in str(virhe.value) and "241 s" in str(virhe.value)
    assert not raw.exists()
    assert db.one("SELECT COUNT(*) n FROM tracks")["n"] == 0


def test_laatutarkistuksen_voi_kytkea_pois(monkeypatch):
    raw = _raaka("raw-lyhyt.wav")
    monkeypatch.setitem(config._data, "quality_check", False)
    monkeypatch.setitem(config._data, "capture_format", "wav")
    monkeypatch.setattr(library, "fetch_cover", lambda a, t: (b"", {"seconds": 241.0}))
    monkeypatch.setattr(library, "write_tags", lambda path, meta: None)
    monkeypatch.setattr(radio, "audio_seconds", lambda path: 84.0)
    track = library.save_track(raw, title="Your Song", artist="Elton John", source_kind="radio")
    assert track["id"] and track["review"] == ""


def test_kirjastokansio_jakaa_kappaleet_esittajittain(monkeypatch, tmp_path):
    """Yhteinen kirjastokansio (esim. mediapalvelimen musiikkikansio): Esittäjä/Kappale."""
    monkeypatch.setitem(config._data, "library_dir", str(tmp_path / "kirjasto"))
    monkeypatch.setattr(library, "fetch_cover", lambda a, t: (b"", {
        "album": "Levy", "year": "2020", "seconds": 200.0, "seconds_min": 200.0, "seconds_max": 200.0,
        "explicit": True}))
    monkeypatch.setattr(library, "write_tags", lambda path, meta: None)
    monkeypatch.setattr(radio, "audio_seconds", lambda path: 200.0)
    track = library.save_track(_raaka("dl-1.m4a"), title="Kappale ft. Toinen", artist="Esittäjä",
                               source_kind="download")
    path = library.track_path(track)
    assert path.parent == (tmp_path / "kirjasto" / "Esittäjä").resolve()
    assert path.name == "Esittäjä-Kappale ft. Toinen.m4a"
    assert track["album"] == "Levy" and track["year"] == "2020"
    assert track["explicit"] == 1 and track["ref_duration"] == 200.0

    # sama kappale toiseen kertaan ei korvaa ensimmäistä
    toinen = library.save_track(_raaka("dl-2.m4a"), title="Kappale ft. Toinen", artist="Esittäjä",
                                source_kind="download")
    assert library.track_path(toinen).name == "Esittäjä-Kappale ft. Toinen (2).m4a"
    assert path.exists()


def test_esittajan_nimi_ei_voi_ohjata_kansion_ulkopuolelle(monkeypatch, tmp_path):
    monkeypatch.setitem(config._data, "library_dir", str(tmp_path / "kirjasto"))
    base = library.target_base("../../etc", "passwd", "download")
    assert (tmp_path / "kirjasto").resolve() in base.resolve().parents


def test_tarkistettava_leike_merkitaan_kappaleeseen(monkeypatch):
    monkeypatch.setitem(config._data, "capture_format", "wav")
    monkeypatch.setattr(library, "fetch_cover",
                        lambda a, t: (b"", {"seconds": 175.0, "seconds_min": 175.0, "seconds_max": 175.0}))
    monkeypatch.setattr(library, "write_tags", lambda path, meta: None)
    monkeypatch.setattr(radio, "audio_seconds", lambda path: 122.0)
    track = library.save_track(_raaka("raw-lyhyehko.wav"), title="Don't Stop", artist="Foster the People",
                               source_kind="radio")
    assert "lyhyt leike (122 s, kappale 175 s)" == track["review"]
