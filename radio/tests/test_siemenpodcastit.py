"""0.6: esimerkkipodcastit ympäristöstä (RADIOPAJA_SEED_PODCASTS).

Kukin osoite lisätään vain kerran: ylläpitäjän poistamaa ei lisätä takaisin, ja uusi osoite lisätään.
Ilman podcasteja (RADIOPAJA_PODCAST=0) mitään ei lisätä.
"""
from __future__ import annotations

from radiopaja import db, main
from radiopaja.config import config

A = "https://esimerkki.test/a.xml"
B = "https://esimerkki.test/b.xml"


def _urlit():
    return [r["url"] for r in db.rows("SELECT url FROM podcasts ORDER BY id")]


def test_lisataan_kerran(monkeypatch):
    monkeypatch.setenv("RADIOPAJA_SEED_PODCASTS", A)
    main.seed_podcasts()
    main.seed_podcasts()
    assert _urlit() == [A]


def test_poistettua_ei_palauteta(monkeypatch):
    monkeypatch.setenv("RADIOPAJA_SEED_PODCASTS", A)
    main.seed_podcasts()
    db.execute("DELETE FROM podcasts WHERE url = ?", (A,))
    main.seed_podcasts()
    assert _urlit() == []


def test_uusi_osoite_lisataan(monkeypatch):
    monkeypatch.setenv("RADIOPAJA_SEED_PODCASTS", A)
    main.seed_podcasts()
    monkeypatch.setenv("RADIOPAJA_SEED_PODCASTS", f"{A}, {B} ftp://huono")
    main.seed_podcasts()
    assert _urlit() == [A, B]


def test_tyhja_ei_lisaa(monkeypatch):
    monkeypatch.setenv("RADIOPAJA_SEED_PODCASTS", "")
    main.seed_podcasts()
    assert _urlit() == []


def test_ei_ilman_podcasteja(monkeypatch):
    monkeypatch.setitem(config._data, "podcast", False)
    monkeypatch.setenv("RADIOPAJA_SEED_PODCASTS", A)
    main.seed_podcasts()
    assert _urlit() == []
    monkeypatch.setitem(config._data, "podcast", True)
    main.seed_podcasts()
    assert _urlit() == [A]


def test_kayttajan_oma_samalla_osoitteella(monkeypatch):
    db.execute("INSERT INTO podcasts (url, title, added_at) VALUES (?,?,?)", (A, "Oma", 1.0))
    monkeypatch.setenv("RADIOPAJA_SEED_PODCASTS", A)
    main.seed_podcasts()
    assert _urlit() == [A]
    assert db.one("SELECT title FROM podcasts")["title"] == "Oma"
