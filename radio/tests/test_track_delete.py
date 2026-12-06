"""Poistettu kappale ei saa jäädä roikkumaan toiveeseen tai soittolistaan."""
from __future__ import annotations

import time

import pytest
from fastapi.testclient import TestClient

from radiopaja import api, db


@pytest.fixture
def client(monkeypatch):
    monkeypatch.setattr(api.registry, "sync", lambda: None)
    with TestClient(api.app) as test_client:
        yield test_client


def test_poisto_nollaa_viittaukset(client):
    now = time.time()
    track_id = db.execute(
        "INSERT INTO tracks (artist, title, rel_path, source_kind, created_at) VALUES (?,?,?,?,?)",
        ("A", "B", "tracks/a.m4a", "download", now),
    )
    wish_id = db.execute(
        "INSERT INTO wishes (query, title, artist, state, track_id, created_at, updated_at) VALUES (?,?,?,?,?,?,?)",
        ("A - B", "B", "A", "done", track_id, now, now),
    )
    assert client.delete(f"/api/tracks/{track_id}").json()["ok"] is True
    assert db.one("SELECT * FROM wishes WHERE id = ?", (wish_id,))["track_id"] is None
    assert db.one("SELECT * FROM tracks WHERE id = ?", (track_id,)) is None
