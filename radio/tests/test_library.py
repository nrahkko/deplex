"""Kirjaston sovituslogiikka ja nimen turvallistaminen."""
from radiopaja import library


def test_sama_kappale_ja_esittaja_osuu():
    ok, reason = library.matches_wish(
        {"title": "The Dirt", "artist": "Mirel Wagner"},
        {"title": "The Dirt", "artist": "Mirel Wagner"},
    )
    assert ok, reason


def test_eri_kappale_samalta_esittajalta_hylataan():
    ok, reason = library.matches_wish(
        {"title": "The Dirt", "artist": "Mirel Wagner"},
        {"title": "No Death", "artist": "Mirel Wagner"},
    )
    assert not ok, reason


def test_sama_kappale_vaaralta_esittajalta_hylataan():
    ok, reason = library.matches_wish(
        {"title": "The Dirt", "artist": "Mirel Wagner"},
        {"title": "The Dirt", "artist": "Joku Toinen"},
    )
    assert not ok, reason


def test_esittajakentta_kelpaa_vain_silloin_kun_toiveessa_sellaista_ei_ole():
    ok, _ = library.matches_wish({"title": "The Dirt"}, {"title": "The Dirt", "artist": "Kuka Vaan"})
    assert ok


def test_eraava_kirjoitusasu_hyvaksytaan():
    ok, reason = library.matches_wish(
        {"title": "Löydän sinut uudestaan", "artist": "Anna Puu"},
        {"title": "Loydan Sinut Uudestaan", "artist": "Anna Puu"},
    )
    assert ok, reason


def test_tyhja_osumma_ei_koskaan_osu():
    ok, _ = library.matches_wish({"title": "The Dirt", "artist": "Mirel Wagner"}, {})
    assert not ok


def test_turvallinen_tiedostonimi():
    assert library.safe_name("AC/DC: Back in Black?") == "AC-DC-Back in Black"
    assert library.safe_name("  väliä  ").strip() == "väliä"
    assert len(library.safe_name("x" * 300)) <= 120
